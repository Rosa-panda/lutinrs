//! Local STL typed color conventions, compared with r188 STLLoader.
//! Binary Materialise Magics color can be distinguished by a COLOR=RGBA
//! header; VisCAM/SolidView's reversed bit ordering must be selected explicitly.
use crate::{BufferAttribute,BufferGeometryData,Color,ColorManagement,ColorSpace,LoaderError,STLLoader,StlSolidRange,Vector3};
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum StlNormalPolicy{#[default]Geometric,PreserveAuthored}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum StlColorMode{#[default]AutoMagics,StrictPlain,VisCam}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum StlFormat{Ascii,Binary}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct StlReadOptions{pub normal_policy:StlNormalPolicy,pub color_mode:StlColorMode,pub viscam_default_color:Color}
impl Default for StlReadOptions{fn default()->Self{Self{normal_policy:StlNormalPolicy::Geometric,color_mode:StlColorMode::AutoMagics,viscam_default_color:Color::WHITE}}}
#[derive(Clone,Debug,PartialEq)]
pub struct StlTypedData{
    pub geometry:BufferGeometryData,pub format:StlFormat,pub solids:Vec<StlSolidRange>,
    pub binary_header:Option<[u8;80]>,pub alpha:Option<f32>,pub has_colors:bool,
}
const MAX_BYTES:usize=256*1024*1024;
const MAX_VERTICES:usize=1_000_000;
fn malformed()->LoaderError{LoaderError::Malformed{line:0}}
fn finite_vec(bytes:&[u8],at:usize)->Result<Vector3,LoaderError>{
    let part=|i|->Result<f32,LoaderError>{
        let x=f32::from_le_bytes(bytes.get(i..i+4).ok_or_else(malformed)?.try_into().map_err(|_|malformed())?);
        if !x.is_finite(){return Err(LoaderError::NonFinite{line:0});}Ok(x)
    };Ok(Vector3::new(part(at)?,part(at+4)?,part(at+8)?))
}
fn normal(p:[Vector3;3])->Result<Vector3,LoaderError>{
    let p=p.map(|v|v.to_array().map(f64::from));let u:[f64;3]=std::array::from_fn(|i|p[1][i]-p[0][i]);let v:[f64;3]=std::array::from_fn(|i|p[2][i]-p[0][i]);
    let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];let len=n[0].hypot(n[1]).hypot(n[2]);
    if !len.is_finite()||len==0.0{return Err(malformed());}
    Ok(Vector3::new((n[0]/len)as f32,(n[1]/len)as f32,(n[2]/len)as f32))
}
fn srgb(rgb:[f32;3])->Color{ColorManagement::convert(Color::linear(rgb[0],rgb[1],rgb[2]),ColorSpace::Srgb,ColorSpace::LinearSrgb)}
impl STLLoader{
    /// Recognize binary by exact facet count before ASCII (binary header
    /// may itself start with "solid"). Returns native nonindexed attributes.
    /// Original strict uncolored binary and grouped ASCII APIs are unchanged.
    pub fn parse_typed(&self,bytes:&[u8],options:StlReadOptions)->Result<StlTypedData,LoaderError>{
        if bytes.len()>MAX_BYTES{return Err(LoaderError::Limit);}
        if let Some(b)=bytes.get(80..84){
            let count=u32::from_le_bytes(b.try_into().map_err(|_|malformed())?)as usize;
            if count.checked_mul(50).and_then(|n|n.checked_add(84))==Some(bytes.len()){
                return binary(bytes,count,options);
            }
        }
        let doc=self.parse_ascii_grouped_with_normals(bytes,options.normal_policy)?;
        let solids=doc.solids.clone();let geometry=doc.into_geometry_data()?.to_non_indexed().map_err(|_|malformed())?;
        Ok(StlTypedData{geometry,format:StlFormat::Ascii,solids,binary_header:None,alpha:None,has_colors:false})
    }
}
fn binary(bytes:&[u8],count:usize,options:StlReadOptions)->Result<StlTypedData,LoaderError>{
    let vertices=count.checked_mul(3).filter(|&n|n>0&&n<=MAX_VERTICES).ok_or(LoaderError::Limit)?;
    let header:[u8;80]=bytes[..80].try_into().map_err(|_|malformed())?;
    let mut magics=None;
    for i in 0..=70{if &header[i..i+6]==b"COLOR="{
        let value:[u8;4]=header[i+6..i+10].try_into().map_err(|_|malformed())?;
        if magics.is_some_and(|v|v!=value){return Err(malformed());}magics=Some(value);
    }}
    let (color,alpha)=match options.color_mode{
        StlColorMode::AutoMagics=>(magics.map(|v|srgb([f32::from(v[0])/255.0,f32::from(v[1])/255.0,f32::from(v[2])/255.0])),magics.map(|v|f32::from(v[3])/255.0)),
        StlColorMode::StrictPlain=>{if magics.is_some(){return Err(LoaderError::Unsupported{line:0});}(None,None)},
        StlColorMode::VisCam=>{
            if magics.is_some()||options.viscam_default_color.to_array().iter().any(|v|!(0.0..=1.0).contains(v)){return Err(LoaderError::Unsupported{line:0});}
            (Some(options.viscam_default_color),Some(1.0))
        }
    };
    let mut p=Vec::<f32>::with_capacity(vertices*3);let mut n=Vec::<f32>::with_capacity(vertices*3);
    let mut colors=if color.is_some(){Vec::with_capacity(vertices*4)}else{Vec::new()};
    for facet in bytes[84..].chunks_exact(50){
        let stored=finite_vec(facet,0)?;
        let points=[finite_vec(facet,12)?,finite_vec(facet,24)?,finite_vec(facet,36)?];
        let norm=match options.normal_policy{StlNormalPolicy::Geometric=>normal(points)?,StlNormalPolicy::PreserveAuthored=>stored};
        let attr=u16::from_le_bytes([facet[48],facet[49]]);
        let face_color=if let Some(default)=color{
            let r=f32::from(attr&31)/31.0;let g=f32::from((attr>>5)&31)/31.0;let b=f32::from((attr>>10)&31)/31.0;
            Some(match options.color_mode{
                StlColorMode::AutoMagics=>if attr&0x8000!=0{default}else{srgb([r,g,b])},
                StlColorMode::VisCam=>if attr&0x8000==0{default}else{srgb([b,g,r])},
                StlColorMode::StrictPlain=>unreachable!(),
            })
        }else{
            if attr!=0{return Err(LoaderError::Unsupported{line:0});}None
        };
        for point in points{
            p.extend(point.to_array());n.extend(norm.to_array());
            if let Some(c)=face_color{colors.extend([c.r,c.g,c.b,alpha.unwrap_or(1.0)]);}
        }
    }
    let mut geometry=BufferGeometryData::new();
    geometry.set_attribute("position",BufferAttribute::new(p,3,false).map_err(|_|malformed())?).map_err(|_|malformed())?;
    geometry.set_attribute("normal",BufferAttribute::new(n,3,false).map_err(|_|malformed())?).map_err(|_|malformed())?;
    let has_colors=color.is_some();if has_colors{geometry.set_attribute("color",BufferAttribute::new(colors,4,false).map_err(|_|malformed())?).map_err(|_|malformed())?;}
    geometry.validate().map_err(|_|malformed())?;
    Ok(StlTypedData{geometry,format:StlFormat::Binary,solids:Vec::new(),binary_header:Some(header),alpha,has_colors})
}
