//! Local 3D lookup-table authoring. No URL or file-system loading.
//! Source conventions compared to pinned Three.js r188 LUTCubeLoader.js and
//! LUT3dlLoader.js; strict record counts and explicit native storage.
use crate::{ColorSpace,Loader,LoaderError,PixelFormat,Source,SourceData,TexelData,Texture,TextureError,TextureFilter,TextureImage,Vector3};

const MAX_SIZE:usize=128;
const MAX_INPUT:usize=128*1024*1024;
/// Explicit choice of byte quantization or finite float output preservation.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum LutStorage{#[default]UnsignedByte,Float32}
#[derive(Clone,Debug,PartialEq)]
pub struct Lut3D{
    title:Option<String>,
    size:u32,
    domain_min:Vector3,
    domain_max:Vector3,
    // Red-fastest, then green, then blue. The optional grid is normalized to
    // the declared input domain and is retained for native nonuniform sampling.
    grid:Option<Vec<f32>>,
    image:TextureImage,
}
impl Lut3D{
    pub fn title(&self)->Option<&str>{self.title.as_deref()}
    pub fn size(&self)->u32{self.size}
    pub fn domain_min(&self)->Vector3{self.domain_min}
    pub fn domain_max(&self)->Vector3{self.domain_max}
    pub fn grid(&self)->Option<&[f32]>{self.grid.as_deref()}
    pub fn image(&self)->&TextureImage{&self.image}
    /// Input values are clamped to the declared LUT domain. Interpolation is
    /// performed by channel, in the file's own numeric encoding (not sRGB conversion).
    pub fn sample(&self,input:Vector3)->Result<Vector3,TextureError>{
        if !input.is_finite(){return Err(TextureError::InvalidData);}
        let axis=|value:f32,lo:f32,hi:f32|{
            let t=((value as f64-lo as f64)/(hi as f64-lo as f64)).clamp(0.0,1.0);
            if let Some(grid)=&self.grid{
                let i=grid.partition_point(|&x|(x as f64)<=t).saturating_sub(1).min(grid.len()-2);
                (i as u32,i as u32+1,((t-grid[i]as f64)/(grid[i+1]as f64-grid[i]as f64)).clamp(0.0,1.0) as f32)
            }else{
                let p=t*(self.size-1)as f64;let i=(p.floor()as u32).min(self.size-2);(i,i+1,(p-i as f64)as f32)
            }
        };
        let x=axis(input.x,self.domain_min.x,self.domain_max.x);let y=axis(input.y,self.domain_min.y,self.domain_max.y);let z=axis(input.z,self.domain_min.z,self.domain_max.z);
        let mut out=[0.0f64;3];
        for (i,wx) in [(x.0,1.0-x.2),(x.1,x.2)]{for (j,wy) in [(y.0,1.0-y.2),(y.1,y.2)]{for (k,wz) in [(z.0,1.0-z.2),(z.1,z.2)]{
            let rgba=self.image.texel(i,j,k)?;let weight=wx as f64*wy as f64*wz as f64;
            for c in 0..3{out[c]+=rgba[c]as f64*weight;}
        }}}
        let v=Vector3::new(out[0] as f32,out[1] as f32,out[2] as f32);
        if !v.is_finite(){return Err(TextureError::InvalidData);}Ok(v)
    }
    /// Only a uniform grid can be used by a conventional normalized 3D sampler
    /// without additional domain remapping. Nonuniform LUTs retain CPU sampling.
    pub fn to_texture_3d(&self)->Result<Texture,TextureError>{
        if let Some(grid)=&self.grid{
            let max=(grid.len()-1)as f32;
            if grid.iter().enumerate().any(|(i,&v)|(v-i as f32/max).abs()>1e-6){return Err(TextureError::UnsupportedFeature("nonuniform LUT texture grid"));}
        }
        let mut t=Texture::new(Source::new(SourceData::Volume(self.image.clone())));
        t.name=self.title.clone().unwrap_or_default();t.flip_y=false;t.color_space=ColorSpace::LinearSrgb;
        t.mag_filter=TextureFilter::Linear;t.min_filter=TextureFilter::Linear;t.generate_mipmaps=false;
        Ok(t)
    }
}
fn limit_size(size:usize)->Result<usize,LoaderError>{
    if !(2..=MAX_SIZE).contains(&size){return Err(LoaderError::Limit);}
    Ok(size*size*size)
}
fn fields3(line:&str,number:usize)->Result<[f32;3],LoaderError>{
    let mut values=line.split_whitespace();let mut out=[0.0;3];
    for x in &mut out{*x=values.next().ok_or(LoaderError::Malformed{line:number})?.parse::<f32>().map_err(|_|LoaderError::Malformed{line:number})?;if !x.is_finite(){return Err(LoaderError::NonFinite{line:number});}}
    if values.next().is_some(){return Err(LoaderError::Malformed{line:number});}Ok(out)
}
fn lines(input:&[u8])->Result<impl Iterator<Item=(usize,&str)>,LoaderError>{
    if input.len()>MAX_INPUT{return Err(LoaderError::Limit);}
    let text=std::str::from_utf8(input).map_err(|_|LoaderError::InvalidUtf8)?;
    Ok(text.lines().enumerate().filter_map(|(i,line)|{
        // Preserve comment characters within a quoted TITLE string.
        let mut quoted=false;let mut end=line.len();for (j,c) in line.char_indices(){if c=='"'{quoted=!quoted;}else if c=='#'&&!quoted{end=j;break;}}
        let s=line[..end].trim();if s.is_empty(){None}else{Some((i+1,s))}
    }))
}
fn image(size:usize,storage:LutStorage,values:Vec<[f32;3]>)->Result<TextureImage,LoaderError>{
    let expected=limit_size(size)?;
    if values.len()!=expected{return Err(LoaderError::Malformed{line:0});}
    let data=match storage{
        LutStorage::Float32=>{let mut out=Vec::with_capacity(expected*4);for v in values{out.extend_from_slice(&[v[0],v[1],v[2],1.0]);}TexelData::F32(out)}
        LutStorage::UnsignedByte=>{let mut out=Vec::with_capacity(expected*4);for v in values{
            // Reject nonrepresentable native byte values. Callers needing HDR
            // or excursions outside [0,1] choose Float32 instead of wrapping.
            if v.iter().any(|x|!(0.0..=1.0).contains(x)){return Err(LoaderError::Unsupported{line:0});}
            out.extend_from_slice(&[(v[0]*255.0)as u8,(v[1]*255.0)as u8,(v[2]*255.0)as u8,255]);
        }TexelData::U8(out)}
    };
    TextureImage::new(size as u32,size as u32,size as u32,PixelFormat::Rgba,data).map_err(|_|LoaderError::Malformed{line:0})
}
#[derive(Clone,Copy,Debug,Default)]
pub struct LUTCubeLoader{pub storage:LutStorage}
impl LUTCubeLoader{
    pub fn new()->Self{Self::default()}
    #[doc(alias="setType")]
    pub fn set_type(&mut self,storage:LutStorage)->&mut Self{self.storage=storage;self}
    pub fn parse(&self,input:&[u8])->Result<Lut3D,LoaderError>{
        let mut title=None;let mut size=None;let mut min=None;let mut max=None;let mut values=Vec::new();
        for (number,line) in lines(input)?{
            let mut split=line.splitn(2,char::is_whitespace);let key=split.next().unwrap_or("");let rest=split.next().unwrap_or("").trim();
            if !values.is_empty()&&matches!(key,"TITLE"|"LUT_3D_SIZE"|"DOMAIN_MIN"|"DOMAIN_MAX"){return Err(LoaderError::Malformed{line:number});}
            match key{
                "TITLE"=>{
                    if title.is_some()||rest.len()<2||rest.len()>4098||!rest.starts_with('"')||!rest.ends_with('"')||rest[1..rest.len()-1].contains('"'){return Err(LoaderError::Malformed{line:number});}
                    title=Some(rest[1..rest.len()-1].to_owned());
                }
                "LUT_3D_SIZE"=>{
                    if size.is_some(){return Err(LoaderError::Malformed{line:number});}
                    let n=rest.parse::<usize>().map_err(|_|LoaderError::Malformed{line:number})?;let count=limit_size(n)?;size=Some(n);values=Vec::with_capacity(count);
                }
                "DOMAIN_MIN"|"DOMAIN_MAX"=>{
                    let a=fields3(rest,number)?;let v=Vector3::new(a[0],a[1],a[2]);let target=if key=="DOMAIN_MIN"{&mut min}else{&mut max};
                    if target.replace(v).is_some(){return Err(LoaderError::Malformed{line:number});}
                }
                "LUT_1D_SIZE"|"LUT_1D_INPUT_RANGE"|"LUT_3D_INPUT_RANGE"=>return Err(LoaderError::Unsupported{line:number}),
                _=>{
                    let n=size.ok_or(LoaderError::Malformed{line:number})?;
                    if values.len()>=limit_size(n)?{return Err(LoaderError::Malformed{line:number});}
                    values.push(fields3(line,number)?);
                }
            }
        }
        let size=size.ok_or(LoaderError::Malformed{line:0})?;
        let domain_min=min.unwrap_or(Vector3::new(0.0,0.0,0.0));let domain_max=max.unwrap_or(Vector3::new(1.0,1.0,1.0));
        if domain_min.x>=domain_max.x||domain_min.y>=domain_max.y||domain_min.z>=domain_max.z{return Err(LoaderError::Malformed{line:0});}
        Ok(Lut3D{title,size:size as u32,domain_min,domain_max,grid:None,image:image(size,self.storage,values)?})
    }
}
impl Loader for LUTCubeLoader{
    type Output=Lut3D;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{LUTCubeLoader::parse(self,bytes)}
}
#[derive(Clone,Copy,Debug,Default)]
pub struct LUT3dlLoader{pub storage:LutStorage}
impl LUT3dlLoader{
    pub fn new()->Self{Self::default()}
    #[doc(alias="setType")]
    pub fn set_type(&mut self,storage:LutStorage)->&mut Self{self.storage=storage;self}
    /// Integer grid-line 3DL variant, with blue fastest in source records.
    /// Mesh-format extensions and mixed header dialects are explicitly unsupported.
    pub fn parse(&self,input:&[u8])->Result<Lut3D,LoaderError>{
        let mut lines=lines(input)?;let (line,grid_line)=lines.next().ok_or(LoaderError::Malformed{line:0})?;
        let mut grid=Vec::new();for v in grid_line.split_whitespace(){
            if grid.len()>=MAX_SIZE{return Err(LoaderError::Limit);}
            grid.push(v.parse::<u32>().map_err(|_|LoaderError::Unsupported{line})?);
        }
        let size=grid.len();let count=limit_size(size)?;let last=*grid.last().ok_or(LoaderError::Malformed{line})?;
        if grid[0]!=0||last==0||last>65535||grid.windows(2).any(|p|p[0]>=p[1]){return Err(LoaderError::Unsupported{line});}
        let grid=grid.into_iter().map(|v|v as f32/last as f32).collect();
        let mut values=vec![[0.0;3];count];let mut max_value=0u32;let mut index=0usize;
        for (line,record) in lines{
            if index>=count{return Err(LoaderError::Malformed{line});}
            let mut fields=record.split_whitespace();let mut v=[0.0;3];
            for x in &mut v{
                let raw=fields.next().ok_or(LoaderError::Malformed{line})?.parse::<u32>().map_err(|_|LoaderError::Malformed{line})?;
                if raw>65535{return Err(LoaderError::Unsupported{line});}
                max_value=max_value.max(raw);*x=raw as f32;
            }
            if fields.next().is_some(){return Err(LoaderError::Malformed{line});}
            let b=index%size;let g=index/size%size;let r=index/(size*size);values[(b*size+g)*size+r]=v;index+=1;
        }
        if index!=count{return Err(LoaderError::Malformed{line:0});}
        // Infer smallest unsigned depth containing the observed maximum; unlike
        // log2(max), this also represents maxima exactly equal to a power of two.
        let bits=(u32::BITS-max_value.leading_zeros()).max(1);let denominator=((1u32<<bits)-1)as f32;
        for v in &mut values{for x in v{*x/=denominator;}}
        Ok(Lut3D{title:None,size:size as u32,domain_min:Vector3::new(0.0,0.0,0.0),domain_max:Vector3::new(1.0,1.0,1.0),grid:Some(grid),image:image(size,self.storage,values)?})
    }
}
impl Loader for LUT3dlLoader{
    type Output=Lut3D;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{LUT3dlLoader::parse(self,bytes)}
}
