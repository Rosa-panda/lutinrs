//! Local, bounded Type C IES LM-63 photometric distribution ingestion.
//! Angular samples are non-color scalar data; no external TILT files are opened.
use crate::{ColorSpace,DataTexture,PixelFormat,TexelData,Texture,TextureError,TextureFilter,TextureImage,Wrapping};
use std::{error::Error,fmt};

const MAX_INPUT:usize=32*1024*1024;
const MAX_HEADER:usize=256*1024;
const MAX_ANGLES:usize=4096;
const MAX_VALUES:usize=1_048_576;
/// Matches r188 layout: 180 columns, including both endpoints of [0,180].
pub const IES_TILT_SAMPLES:usize=180;
/// One row for rotational symmetry; otherwise one row per integer twist degree.
pub const IES_TWIST_SAMPLES:usize=360;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum IesError {
    Limit, InvalidUtf8, Malformed, NonFinite, InvalidPhotometry,
    Unsupported(&'static str), Texture(TextureError),
}
impl fmt::Display for IesError {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"IES profile error: {self:?}")}
}
impl Error for IesError {}
impl From<TextureError> for IesError{fn from(e:TextureError)->Self{Self::Texture(e)}}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum IesVersion { Lm63_1991,Lm63_1995,Lm63_2002 }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum IesHorizontalSymmetry { Rotational,Quadrant,HalfPlane,LegacyQuarterTurnHalfPlane,Full }
/// Numeric metadata retained from the source. Length units: 1 feet, 2 meters.
/// Width, length and height may be signed per LM-63 luminous-opening conventions.
#[derive(Clone,Debug,PartialEq)]
pub struct IesMetadata {
    pub version:IesVersion,
    pub lamps:u32,
    pub lumens_per_lamp:f64,
    pub candela_multiplier:f64,
    pub dimensions:[f64;3],
    pub units:u8,
    pub ballast_factor:f64,
    /// Ballast-lamp photometric factor in the older format; reserved 1 in 1995/2002.
    pub legacy_lamp_factor:f64,
    pub input_watts:f64,
}
/// Immutable measured angular data; values stored as absolute adjusted candelas,
/// not arbitrary renderer intensities. Measured rows follow horizontal angle order.
#[derive(Clone,Debug,PartialEq)]
pub struct IesProfile {
    metadata:IesMetadata,
    symmetry:IesHorizontalSymmetry,
    tilt:Vec<f64>,
    twist:Vec<f64>,
    candela:Vec<f64>,
    peak:f64,
}
impl IesProfile {
    pub fn metadata(&self)->&IesMetadata{&self.metadata}
    pub fn symmetry(&self)->IesHorizontalSymmetry{self.symmetry}
    pub fn vertical_angles(&self)->&[f64]{&self.tilt}
    pub fn horizontal_angles(&self)->&[f64]{&self.twist}
    pub fn candela_values(&self)->&[f64]{&self.candela}
    pub fn peak_candela(&self)->f64{self.peak}
    /// Sample Type C angles in degrees, tilt from the nadir. Finite twist wraps.
    /// No extrapolation: unmeasured hemisphere and out-of-range tilt return zero.
    pub fn sample_candela(&self,tilt_degrees:f64,twist_degrees:f64)->Result<f64,IesError>{
        if !tilt_degrees.is_finite()||!twist_degrees.is_finite(){return Err(IesError::NonFinite);}
        if tilt_degrees<self.tilt[0]||tilt_degrees>self.tilt[self.tilt.len()-1]{return Ok(0.0);}
        let angle=twist_degrees.rem_euclid(360.0);
        let angle=match self.symmetry{
            IesHorizontalSymmetry::Rotational=>0.0,
            IesHorizontalSymmetry::Quadrant=>{
                let a=angle.rem_euclid(180.0);a.min(180.0-a)
            },
            IesHorizontalSymmetry::HalfPlane=>angle.min(360.0-angle),
            IesHorizontalSymmetry::LegacyQuarterTurnHalfPlane=>{
                if angle<90.0{180.0-angle}else if angle>270.0{540.0-angle}else{angle}
            },
            IesHorizontalSymmetry::Full=>angle,
        };
        let (a,b,t)=bracket(&self.tilt,tilt_degrees);
        let (c,d,u)=bracket(&self.twist,angle);
        let n=self.tilt.len();
        let row=|i:usize|blend(self.candela[i*n+a],self.candela[i*n+b],t);
        Ok(blend(row(c),row(d),u))
    }
    pub fn sample_normalized(&self,tilt_degrees:f64,twist_degrees:f64)->Result<f64,IesError>{
        let c=self.sample_candela(tilt_degrees,twist_degrees)?;
        Ok(if self.peak==0.0{0.0}else{(c/self.peak).clamp(0.0,1.0)})
    }
    /// Build r188-inspired Red/F32 angular map without half-float bit reinterpretation.
    /// X indexes tilt = x*180/179; Y indexes twist = y degrees. A rotationally
    /// symmetric profile has one row. Scalar values are peak-normalized.
    pub fn to_image(&self)->Result<TextureImage,IesError>{
        let rows=if self.symmetry==IesHorizontalSymmetry::Rotational{1}else{IES_TWIST_SAMPLES};
        let mut samples=Vec::with_capacity(IES_TILT_SAMPLES*rows);
        for y in 0..rows {
            for x in 0..IES_TILT_SAMPLES {
                samples.push(self.sample_normalized((x as f64)*180.0/((IES_TILT_SAMPLES-1)as f64),y as f64)? as f32);
            }
        }
        Ok(TextureImage::new(IES_TILT_SAMPLES as u32,rows as u32,1,PixelFormat::Red,TexelData::F32(samples))?)
    }
    pub fn to_texture(&self)->Result<Texture,IesError>{
        let mut data=DataTexture::new(self.to_image()?)?;
        data.color_space=ColorSpace::NoColorSpace;
        data.min_filter=TextureFilter::Linear;
        data.mag_filter=TextureFilter::Linear;
        data.wrap_s=Wrapping::ClampToEdge;
        data.wrap_t=Wrapping::Repeat;
        data.mark_needs_update()?;
        Ok(data.into())
    }
}
// Convex combination avoids overflow from subtraction of oppositely signed values;
// all stored photometric values are nonnegative.
fn blend(a:f64,b:f64,t:f64)->f64{if t==0.0{a}else if t==1.0{b}else{a+(b-a)*t}}
fn bracket(values:&[f64],at:f64)->(usize,usize,f64){
    if values.len()==1||at<=values[0]{return (0,0,0.0);}
    let last=values.len()-1;
    if at>=values[last]{return (last,last,0.0);}
    let upper=values.partition_point(|&v|v<=at);
    let low=upper-1;
    (low,upper,(at-values[low])/(values[upper]-values[low]))
}
struct Tokens<'a>{inner:Box<dyn Iterator<Item=&'a str>+'a>}
impl<'a> Tokens<'a>{
    fn new(text:&'a str)->Self{
        Self{inner:Box::new(text.split(|c:char|c.is_ascii_whitespace()||c==',').filter(|s|!s.is_empty()))}
    }
    fn token(&mut self)->Result<&'a str,IesError>{
        let token=self.inner.next().ok_or(IesError::Malformed)?;
        if token.len()>128{return Err(IesError::Limit);}Ok(token)
    }
    fn int(&mut self)->Result<u32,IesError>{self.token()?.parse().map_err(|_|IesError::Malformed)}
    fn real(&mut self)->Result<f64,IesError>{
        let value=self.token()?.parse::<f64>().map_err(|_|IesError::Malformed)?;
        if !value.is_finite(){return Err(IesError::NonFinite);}Ok(value)
    }
    fn list(&mut self,count:usize)->Result<Vec<f64>,IesError>{
        let mut out=Vec::with_capacity(count);for _ in 0..count{out.push(self.real()?);}Ok(out)
    }
}
fn increasing(v:&[f64])->bool{v.windows(2).all(|p|p[0]<p[1])}

/// Strict local parser for the 1991, 1995 and 2002 Type C formats.
/// Supports TILT=NONE only; header labels are not interpreted as executable
/// instructions, paths or luminaire orientation. No lighting solver or file I/O.
#[derive(Clone,Copy,Debug,Default)]
pub struct IESLoader;
impl IESLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<Texture,IesError>{self.parse_profile(bytes)?.to_texture()}
    pub fn parse_profile(&self,bytes:&[u8])->Result<IesProfile,IesError>{
        if bytes.len()>MAX_INPUT{return Err(IesError::Limit);}
        let text=std::str::from_utf8(bytes).map_err(|_|IesError::InvalidUtf8)?;
        self.parse_text(text)
    }
    pub fn parse_text(&self,text:&str)->Result<IesProfile,IesError>{
        if text.len()>MAX_INPUT{return Err(IesError::Limit);}
        let text=text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut lines=text.split_inclusive('\n');
        let first=lines.next().ok_or(IesError::Malformed)?;
        let version=match first.trim(){
            "IESNA91"=>IesVersion::Lm63_1991,
            "IESNA:LM-63-1995"=>IesVersion::Lm63_1995,
            "IESNA:LM-63-2002"=>IesVersion::Lm63_2002,
            _=>return Err(IesError::Unsupported("LM-63 format version")),
        };
        let mut offset=first.len();
        let mut found=false;
        for line in lines {
            offset=offset.checked_add(line.len()).ok_or(IesError::Limit)?;
            if offset>MAX_HEADER{return Err(IesError::Limit);}
            let line=line.trim();
            if let Some(tilt)=line.strip_prefix("TILT="){
                if tilt.trim()!="NONE"{return Err(IesError::Unsupported("included or external TILT"));}
                found=true;break;
            }
        }
        if !found{return Err(IesError::Malformed);}
        let mut tokens=Tokens::new(&text[offset..]);
        let lamps=tokens.int()?;
        let lumens=tokens.real()?;
        let multiplier=tokens.real()?;
        let nv=tokens.int()? as usize;
        let nh=tokens.int()? as usize;
        let kind=tokens.int()?;
        let units=tokens.int()?;
        let dimensions=[tokens.real()?,tokens.real()?,tokens.real()?];
        let ballast=tokens.real()?;
        let factor=tokens.real()?;
        let watts=tokens.real()?;
        if kind!=1{return Err(IesError::Unsupported("Type A/B or unknown photometry"));}
        if !matches!(units,1|2)||lamps==0||(lumens<0.0&&lumens != -1.0)||multiplier<0.0||ballast<0.0||factor<0.0||watts<0.0{
            return Err(IesError::InvalidPhotometry);
        }
        if version!=IesVersion::Lm63_1991&&factor!=1.0{
            return Err(IesError::Unsupported("non-unit reserved lamp factor"));
        }
        if nv<2||nh==0{return Err(IesError::InvalidPhotometry);}
        if nv>MAX_ANGLES||nh>MAX_ANGLES{return Err(IesError::Limit);}
        let count=nv.checked_mul(nh).filter(|&n|n<=MAX_VALUES).ok_or(IesError::Limit)?;
        let tilt=tokens.list(nv)?;
        let twist=tokens.list(nh)?;
        if !increasing(&tilt)||!increasing(&twist){return Err(IesError::InvalidPhotometry);}
        let (v0,v1)=(tilt[0],tilt[nv-1]);
        if !((v0==0.0&&(v1==90.0||v1==180.0))||(v0==90.0&&v1==180.0)){
            return Err(IesError::Unsupported("nonstandard Type C vertical coverage"));
        }
        let (h0,h1)=(twist[0],twist[nh-1]);
        let symmetry=if nh==1&&h0==0.0{IesHorizontalSymmetry::Rotational}
            else if h0==0.0&&h1==90.0{IesHorizontalSymmetry::Quadrant}
            else if h0==0.0&&h1==180.0{IesHorizontalSymmetry::HalfPlane}
            else if h0==0.0&&h1==360.0{IesHorizontalSymmetry::Full}
            else if h0==90.0&&h1==270.0&&version!=IesVersion::Lm63_2002{IesHorizontalSymmetry::LegacyQuarterTurnHalfPlane}
            else{return Err(IesError::Unsupported("nonstandard or incomplete Type C horizontal coverage"));};
        let mut candela=tokens.list(count)?;
        if tokens.inner.next().is_some(){return Err(IesError::Malformed);}
        let scale=multiplier*ballast*factor;
        if !scale.is_finite()||(scale==0.0&&multiplier>0.0&&ballast>0.0&&factor>0.0){return Err(IesError::InvalidPhotometry);}
        let mut peak=0.0_f64;
        for value in &mut candela {
            if *value<0.0{return Err(IesError::InvalidPhotometry);}
            let adjusted=*value*scale;
            if !adjusted.is_finite()||(adjusted==0.0&&*value>0.0&&scale>0.0){return Err(IesError::InvalidPhotometry);}
            *value=adjusted;peak=peak.max(adjusted);
        }
        if symmetry==IesHorizontalSymmetry::Full{
            // First and last rows denote the same plane. Reject a material seam
            // disagreement; copy the first endpoint across roundoff-only differences.
            for j in 0..nv{
                let k=(nh-1)*nv+j;
                let a=candela[j];let b=candela[k];
                if (a-b).abs()>a.max(b)*1.0e-6{return Err(IesError::InvalidPhotometry);}
                candela[k]=a;
            }
            peak=candela.iter().copied().fold(0.0_f64,f64::max);
        }
        Ok(IesProfile{metadata:IesMetadata{version,lamps,lumens_per_lamp:lumens,candela_multiplier:multiplier,dimensions,units:units as u8,ballast_factor:ballast,legacy_lamp_factor:factor,input_watts:watts},symmetry,tilt,twist,candela,peak})
    }
}
impl crate::Loader for IESLoader{
    type Output=Texture;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,crate::LoaderError>{
        IESLoader::parse(self,bytes).map_err(|error|match error{
            IesError::Limit=>crate::LoaderError::Limit,
            IesError::InvalidUtf8=>crate::LoaderError::InvalidUtf8,
            IesError::NonFinite=>crate::LoaderError::NonFinite{line:0},
            IesError::Unsupported(_)=>crate::LoaderError::Unsupported{line:0},
            _=>crate::LoaderError::Malformed{line:0},
        })
    }
}

