//! CPU texture data and sampler contracts. GPU/browser resources remain typed
//! external descriptors, never silently sampled as black or empty textures.
use crate::{Color,ColorManagement,ColorSpace,Vector2,Vector3};
use std::{collections::BTreeSet,error::Error,fmt,sync::Arc,ops::{Deref,DerefMut}};
const MAX_TEXELS:usize=16_777_216;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum TextureError{InvalidSize,InvalidData,OutOfRange,TooLarge,UnsupportedFeature(&'static str)}
impl fmt::Display for TextureError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"texture error: {self:?}")}}
impl Error for TextureError{}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Wrapping{#[default] ClampToEdge,Repeat,MirroredRepeat}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum TextureFilter{Nearest,#[default] Linear,NearestMipmapNearest,NearestMipmapLinear,LinearMipmapNearest,LinearMipmapLinear}
impl TextureFilter{
    pub fn is_mipmapped(self)->bool{!matches!(self,Self::Nearest|Self::Linear)}
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum TextureMapping{#[default] Uv,CubeReflection,CubeRefraction,EquirectangularReflection,EquirectangularRefraction,CubeUvReflection}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum PixelFormat{Red,RedGreen,Rgb,#[default] Rgba,Depth}
impl PixelFormat{pub fn channels(self)->usize{match self{Self::Red|Self::Depth=>1,Self::RedGreen=>2,Self::Rgb=>3,Self::Rgba=>4}}}
#[derive(Clone,Debug,PartialEq)]
pub enum TexelData{U8(Vec<u8>),U16(Vec<u16>),F32(Vec<f32>)}
impl TexelData{
    fn len(&self)->usize{match self{Self::U8(v)=>v.len(),Self::U16(v)=>v.len(),Self::F32(v)=>v.len()}}
    fn component(&self,i:usize)->f32{match self{Self::U8(v)=>f32::from(v[i])/255.0,Self::U16(v)=>f32::from(v[i])/65535.0,Self::F32(v)=>v[i]}}
    fn finite(&self)->bool{match self{Self::F32(v)=>v.iter().all(|x|x.is_finite()),_=>true}}
}
#[derive(Clone,Debug,PartialEq)]
pub struct TextureImage{pub width:u32,pub height:u32,pub depth:u32,pub format:PixelFormat,pub data:TexelData}
impl TextureImage{
    pub fn new(width:u32,height:u32,depth:u32,format:PixelFormat,data:TexelData)->Result<Self,TextureError>{let image=Self{width,height,depth,format,data};image.validate()?;Ok(image)}
    pub fn validate(&self)->Result<(),TextureError>{
        self.validate_layout()?;
        if !self.data.finite(){return Err(TextureError::InvalidData);}Ok(())
    }
    fn validate_layout(&self)->Result<(),TextureError>{
        if self.width==0||self.height==0||self.depth==0{return Err(TextureError::InvalidSize);}
        let count=(self.width as usize).checked_mul(self.height as usize).and_then(|n|n.checked_mul(self.depth as usize)).filter(|&n|n<=MAX_TEXELS).ok_or(TextureError::TooLarge)?;
        if count.checked_mul(self.format.channels()).ok_or(TextureError::TooLarge)?!=self.data.len(){return Err(TextureError::InvalidData);}Ok(())
    }
    pub fn texel(&self,x:u32,y:u32,z:u32)->Result<[f32;4],TextureError>{
        // Image fields are public; validate layout before direct indexing.
        if x>=self.width||y>=self.height||z>=self.depth{return Err(TextureError::OutOfRange);}
        let n=self.format.channels();
        let start=(z as usize).checked_mul(self.height as usize).and_then(|v|v.checked_add(y as usize)).and_then(|v|v.checked_mul(self.width as usize)).and_then(|v|v.checked_add(x as usize)).and_then(|v|v.checked_mul(n)).ok_or(TextureError::TooLarge)?;
        if start.checked_add(n).is_none_or(|end|end>self.data.len()){return Err(TextureError::InvalidData);}
        let mut rgba=[0.0,0.0,0.0,1.0];
        for (i,v) in rgba.iter_mut().enumerate().take(n){*v=self.data.component(start+i);}
        if self.format==PixelFormat::Depth{rgba[1]=rgba[0];rgba[2]=rgba[0];}
        if rgba.iter().any(|x|!x.is_finite()){return Err(TextureError::InvalidData);}Ok(rgba)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct CompressedMip{pub width:u32,pub height:u32,pub depth:u32,pub data:Vec<u8>}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ExternalTextureKind{Canvas,Html,Video,VideoFrame,Framebuffer,GpuExternal}
#[derive(Clone,Debug,PartialEq)]
pub enum SourceData{
    Image(TextureImage), Array(TextureImage), Volume(TextureImage),
    Cube(Box<[TextureImage;6]>),
    Compressed{format:String,mips:Vec<CompressedMip>},
    External{kind:ExternalTextureKind,width:u32,height:u32},
}
#[derive(Clone,Debug,PartialEq)]
pub struct Source{pub data:SourceData,pub version:u64}
impl Source{
    pub fn new(data:SourceData)->Self{Self{data,version:0}}
    /// Native base-level dimensions. Cube width/height are per face; six
    /// independently described faces do not become a volume depth of six.
    #[doc(alias = "getSize")]
    pub fn get_size(&self)->Result<[u32;3],TextureError>{
        let size=match &self.data{
            SourceData::Image(i)|SourceData::Array(i)|SourceData::Volume(i)=>{i.validate_layout()?;[i.width,i.height,i.depth]},
            SourceData::Cube(faces)=>{
                let first=&faces[0];
                if first.width!=first.height||first.depth!=1||faces.iter().any(|f|f.width!=first.width||f.height!=first.height||f.depth!=1||f.format!=first.format){return Err(TextureError::InvalidSize);}
                for f in faces.iter(){f.validate_layout()?;}
                [first.width,first.height,1]
            }
            SourceData::Compressed{mips,..}=>{let mip=mips.first().ok_or(TextureError::InvalidSize)?;[mip.width,mip.height,mip.depth]},
            SourceData::External{width,height,..}=>[*width,*height,1],
        };
        if size.contains(&0){return Err(TextureError::InvalidSize);}Ok(size)
    }
    pub fn mark_needs_update(&mut self)->Result<(),TextureError>{self.version=self.version.checked_add(1).ok_or(TextureError::TooLarge)?;Ok(())}
}
#[derive(Clone,Debug,PartialEq)]
pub struct Texture{
    pub name:String,pub source:Arc<Source>,pub mapping:TextureMapping,
    pub wrap_s:Wrapping,pub wrap_t:Wrapping,pub wrap_r:Wrapping,
    pub mag_filter:TextureFilter,pub min_filter:TextureFilter,pub anisotropy:u8,
    pub offset:Vector2,pub repeat:Vector2,pub center:Vector2,pub rotation:f32,
    pub channel:u8,pub matrix:crate::Matrix3,pub matrix_auto_update:bool,
    pub color_space:ColorSpace,pub flip_y:bool,pub generate_mipmaps:bool,pub premultiply_alpha:bool,
    pub version:u64,
    pub update_ranges:Vec<crate::UpdateRange>,
    /// Pending array-layer update descriptors. CPU metadata only; native
    /// GPU upload/consumption is a separate renderer-stage concern.
    pub layer_updates:BTreeSet<u32>,
}
/// Typed partial texture descriptor update. New source clears stale upload
/// ranges; GPU allocation and upload remain separate renderer concerns.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct TexturePatch{
    pub name:Option<String>,
    pub source:Option<Arc<Source>>,
    pub mapping:Option<TextureMapping>,
    pub wrap_s:Option<Wrapping>,
    pub wrap_t:Option<Wrapping>,
    pub wrap_r:Option<Wrapping>,
    pub mag_filter:Option<TextureFilter>,
    pub min_filter:Option<TextureFilter>,
    pub anisotropy:Option<u8>,
    pub offset:Option<Vector2>,
    pub repeat:Option<Vector2>,
    pub center:Option<Vector2>,
    pub rotation:Option<f32>,
    pub channel:Option<u8>,
    pub matrix:Option<crate::Matrix3>,
    pub matrix_auto_update:Option<bool>,
    pub color_space:Option<ColorSpace>,
    pub flip_y:Option<bool>,
    pub generate_mipmaps:Option<bool>,
    pub premultiply_alpha:Option<bool>,
}
impl Texture{
    #[doc(alias="setValues")]
    pub fn set_values(&mut self,patch:TexturePatch)->Result<&mut Self,TextureError>{
        let mut next=self.clone();
        if let Some(v)=patch.name{next.name=v;}
        if let Some(v)=patch.source{next.source=v;next.update_ranges.clear();next.layer_updates.clear();}
        if let Some(v)=patch.mapping{next.mapping=v;}
        if let Some(v)=patch.wrap_s{next.wrap_s=v;}
        if let Some(v)=patch.wrap_t{next.wrap_t=v;}
        if let Some(v)=patch.wrap_r{next.wrap_r=v;}
        if let Some(v)=patch.mag_filter{next.mag_filter=v;}
        if let Some(v)=patch.min_filter{next.min_filter=v;}
        if let Some(v)=patch.anisotropy{next.anisotropy=v;}
        if let Some(v)=patch.offset{next.offset=v;}
        if let Some(v)=patch.repeat{next.repeat=v;}
        if let Some(v)=patch.center{next.center=v;}
        if let Some(v)=patch.rotation{next.rotation=v;}
        if let Some(v)=patch.channel{next.channel=v;}
        if let Some(v)=patch.matrix{next.matrix=v;}
        if let Some(v)=patch.matrix_auto_update{next.matrix_auto_update=v;}
        if let Some(v)=patch.color_space{next.color_space=v;}
        if let Some(v)=patch.flip_y{next.flip_y=v;}
        if let Some(v)=patch.generate_mipmaps{next.generate_mipmaps=v;}
        if let Some(v)=patch.premultiply_alpha{next.premultiply_alpha=v;}
        if next.name.len()>4096||next.channel>3||next.anisotropy==0||!next.offset.is_finite()||!next.repeat.is_finite()||!next.center.is_finite()||!next.rotation.is_finite()||next.matrix.elements.iter().any(|v|!v.is_finite()){return Err(TextureError::InvalidData);}
        if !matches!(next.mag_filter,TextureFilter::Nearest|TextureFilter::Linear){return Err(TextureError::InvalidData);}
        next.source.get_size()?;
        *self=next;Ok(self)
    }
    pub fn new(source:Source)->Self{Self::from_source(Arc::new(source))}
    pub fn from_source(source:Arc<Source>)->Self{
        Self{name:String::new(),source,mapping:TextureMapping::Uv,wrap_s:Wrapping::ClampToEdge,wrap_t:Wrapping::ClampToEdge,wrap_r:Wrapping::ClampToEdge,mag_filter:TextureFilter::Linear,min_filter:TextureFilter::LinearMipmapLinear,anisotropy:1,offset:Vector2::default(),repeat:Vector2::new(1.0,1.0),center:Vector2::default(),rotation:0.0,channel:0,matrix:crate::Matrix3::new(),matrix_auto_update:true,color_space:ColorSpace::LinearSrgb,flip_y:true,generate_mipmaps:true,premultiply_alpha:false,version:0,update_ranges:Vec::new(),layer_updates:BTreeSet::new()}
    }
    pub fn replace_source(&mut self,source:Source){self.source=Arc::new(source);self.update_ranges.clear();self.layer_updates.clear();}
    pub fn mark_needs_update(&mut self)->Result<(),TextureError>{self.version=self.version.checked_add(1).ok_or(TextureError::TooLarge)?;Ok(())}
    /// Native authoring transform with r188 mapping, wrap, and flip ordering.
    #[doc(alias="transformUv")]
    pub fn transform_uv(&self,uv:Vector2)->Result<Vector2,TextureError>{
        if !uv.is_finite(){return Err(TextureError::InvalidData);}
        if self.mapping!=TextureMapping::Uv{return Ok(uv);}
        let p=self.uv_matrix()?.transform_vector(Vector3::new(uv.x,uv.y,1.0));
        let x=if (0.0..=1.0).contains(&p.x){p.x}else{wrapped(p.x,self.wrap_s)?};
        let y=if (0.0..=1.0).contains(&p.y){p.y}else{wrapped(p.y,self.wrap_t)?};
        let result=Vector2::new(x,if self.flip_y{1.0-y}else{y});
        if !result.is_finite(){return Err(TextureError::InvalidData);}Ok(result)
    }
    /// Continuous transform for sampling across repeating texel seams.
    pub fn transform_uv_unwrapped(&self,uv:Vector2)->Result<Vector2,TextureError>{
        if !uv.is_finite(){return Err(TextureError::InvalidData);}
        let m=self.uv_matrix()?;
        let p=m.transform_vector(Vector3::new(uv.x,uv.y,1.0));let p=Vector2::new(p.x,if self.flip_y{1.0-p.y}else{p.y});
        if !p.is_finite(){return Err(TextureError::InvalidData);}Ok(p)
    }
    fn color(&self,rgba:[f32;4])->[f32;4]{
        let c=ColorManagement::convert(Color::linear(rgba[0],rgba[1],rgba[2]),self.color_space,ColorSpace::LinearSrgb);
        let a=rgba[3];if self.premultiply_alpha{[c.r*a,c.g*a,c.b*a,a]}else{[c.r,c.g,c.b,a]}
    }
    fn sample_image(&self,img:&TextureImage,uv:Vector2,layer:u32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        img.validate_layout()?;
        // Explicit mip levels are not synthesized by this CPU sampler.
        match filter{
            TextureFilter::Nearest|TextureFilter::Linear=>{},
            _=>return Err(TextureError::UnsupportedFeature("mipmap sampling")),
        }
        if layer>=img.depth{return Err(TextureError::OutOfRange);}
        if filter==TextureFilter::Nearest{
            let x=coordinate(uv.x,img.width,self.wrap_s)?;let y=coordinate(uv.y,img.height,self.wrap_t)?;
            return Ok(self.color(img.texel(x,y,layer)?));
        }
        let (x0,x1,tx)=linear_coordinates(uv.x,img.width,self.wrap_s)?;
        let (y0,y1,ty)=linear_coordinates(uv.y,img.height,self.wrap_t)?;
        let a=self.color(img.texel(x0,y0,layer)?);let b=self.color(img.texel(x1,y0,layer)?);
        let c=self.color(img.texel(x0,y1,layer)?);let d=self.color(img.texel(x1,y1,layer)?);
        Ok(std::array::from_fn(|i|{let top=a[i]+(b[i]-a[i])*tx;let bottom=c[i]+(d[i]-c[i])*tx;top+(bottom-top)*ty}))
    }
    /// Sample the base image with the requested nearest/linear filter. Color
    /// samples are converted to linear sRGB before interpolation.
    pub fn sample(&self,uv:Vector2,filter:TextureFilter)->Result<[f32;4],TextureError>{
        let uv=self.transform_uv_unwrapped(uv)?;
        match &self.source.data{SourceData::Image(img)=>self.sample_image(img,uv,0,filter),_=>Err(TextureError::UnsupportedFeature("non-2D texture sampling"))}
    }
    /// Estimate isotropic texture footprint from **unwrapped authored UV**
    /// derivatives per screen pixel. Apply only the linear UV transform,
    /// not offset, wrapping or repeated-seam discontinuities. Return
    /// log2 of the longest texel-space gradient; negative means magnified.
    pub fn lod_from_gradients(&self,dx:Vector2,dy:Vector2)->Result<f32,TextureError>{
        let SourceData::Image(img)=&self.source.data else{return Err(TextureError::UnsupportedFeature("2D gradient sampling"));};
        self.gradient_lod(img.width,img.height,dx,dy)
    }
    fn gradient_lod(&self,width:u32,height:u32,dx:Vector2,dy:Vector2)->Result<f32,TextureError>{
        if width==0||height==0||!dx.is_finite()||!dy.is_finite(){return Err(TextureError::InvalidData);}
        let e=self.uv_matrix()?.elements.map(f64::from);
        let footprint=|d:Vector2|{
            let x=f64::from(d.x);let y=f64::from(d.y);
            let u=(e[0]*x+e[3]*y)*f64::from(width);
            let v=(e[1]*x+e[4]*y)*f64::from(height);
            // flipY changes only the sign of v; the isotropic length
            // is unaffected. Do not differentiate wrap/clamp.
            u.hypot(v)
        };
        let rho=footprint(dx).max(footprint(dy));
        if !rho.is_finite(){return Err(TextureError::InvalidData);}
        Ok(rho.max(f64::from(f32::MIN_POSITIVE)).log2()as f32)
    }
    /// Base-level gradient sampling for explicitly nonmip min filters.
    /// For actual mip minification use TextureMipChain::sample_grad.
    pub fn sample_grad(&self,uv:Vector2,dx:Vector2,dy:Vector2)->Result<[f32;4],TextureError>{
        let lod=self.lod_from_gradients(dx,dy)?;
        let filter=if lod<=0.0{self.mag_filter}else{self.min_filter};
        if filter.is_mipmapped(){return Err(TextureError::UnsupportedFeature("gradient minification requires mip levels"));}
        self.sample(uv,filter)
    }
    pub fn sample_layer(&self,uv:Vector2,layer:u32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        let uv=self.transform_uv_unwrapped(uv)?;
        match &self.source.data{SourceData::Array(img)=>self.sample_image(img,uv,layer,filter),_=>Err(TextureError::UnsupportedFeature("not a texture array"))}
    }
    pub fn sample_volume(&self,p:Vector3,filter:TextureFilter)->Result<[f32;4],TextureError>{
        let SourceData::Volume(img)=&self.source.data else{return Err(TextureError::UnsupportedFeature("not a volume texture"));};
        let uv=self.transform_uv_unwrapped(Vector2::new(p.x,p.y))?;
        if filter==TextureFilter::Nearest{return self.sample_image(img,uv,coordinate(p.z,img.depth,self.wrap_r)?,filter);}
        if filter!=TextureFilter::Linear{return Err(TextureError::UnsupportedFeature("volume mipmap sampling"));}
        let (z0,z1,t)=linear_coordinates(p.z,img.depth,self.wrap_r)?;
        let a=self.sample_image(img,uv,z0,filter)?;let b=self.sample_image(img,uv,z1,filter)?;
        Ok(std::array::from_fn(|i|a[i]+(b[i]-a[i])*t))
    }
    /// +X,-X,+Y,-Y,+Z,-Z cube face convention. Base-level sampling only.
    pub fn sample_cube(&self,direction:Vector3,filter:TextureFilter)->Result<[f32;4],TextureError>{
        let SourceData::Cube(faces)=&self.source.data else{return Err(TextureError::UnsupportedFeature("not a cube texture"));};
        if !direction.is_finite()||direction==Vector3::ZERO{return Err(TextureError::InvalidData);}
        let (x,y,z)=(direction.x,direction.y,direction.z);
        let (i,u,v,d)=if x.abs()>=y.abs()&&x.abs()>=z.abs(){if x>0.0{(0,-z,-y,x)}else{(1,z,-y,-x)}}else if y.abs()>=z.abs(){if y>0.0{(2,x,z,y)}else{(3,x,-z,-y)}}else if z>0.0{(4,x,-y,z)}else{(5,-x,-y,-z)};
        self.sample_image(&faces[i],Vector2::new(u/d*0.5+0.5,v/d*0.5+0.5),0,filter)
    }
}
fn wrapped(value:f32,wrap:Wrapping)->Result<f32,TextureError>{
    if !value.is_finite(){return Err(TextureError::InvalidData);}
    Ok(match wrap{Wrapping::ClampToEdge=>value.clamp(0.0,1.0),Wrapping::Repeat=>value.rem_euclid(1.0),Wrapping::MirroredRepeat=>{let v=value.rem_euclid(2.0);if v<=1.0{v}else{2.0-v}}})
}
fn coordinate(value:f32,size:u32,wrap:Wrapping)->Result<u32,TextureError>{
    if size==0{return Err(TextureError::InvalidSize);}Ok(((wrapped(value,wrap)?*size as f32).floor()as u32).min(size-1))
}
fn linear_coordinates(value:f32,size:u32,wrap:Wrapping)->Result<(u32,u32,f32),TextureError>{
    if size==0{return Err(TextureError::InvalidSize);}
    let p=wrapped(value,wrap)?*size as f32-0.5;let lo=p.floor()as i64;let n=i64::from(size);
    let index=|i:i64|->u32{(match wrap{Wrapping::ClampToEdge=>i.clamp(0,n-1),Wrapping::Repeat=>i.rem_euclid(n),Wrapping::MirroredRepeat=>{let i=i.rem_euclid(2*n);if i<n{i}else{2*n-1-i}}})as u32};
    Ok((index(lo),index(lo+1),p-p.floor()))
}
macro_rules! texture_type{
    ($name:ident)=>{
        #[derive(Clone,Debug,PartialEq)] pub struct $name(pub Texture);
        impl Deref for $name{type Target=Texture;fn deref(&self)->&Texture{&self.0}}
        impl DerefMut for $name{fn deref_mut(&mut self)->&mut Texture{&mut self.0}}
        impl From<$name> for Texture{fn from(v:$name)->Self{v.0}}
    };
}
texture_type!(DataTexture);
impl DataTexture{pub fn new(image:TextureImage)->Result<Self,TextureError>{image.validate()?;if image.depth!=1{return Err(TextureError::InvalidSize);}let mut t=Texture::new(Source::new(SourceData::Image(image)));t.flip_y=false;t.min_filter=TextureFilter::Nearest;t.mag_filter=TextureFilter::Nearest;t.generate_mipmaps=false;Ok(Self(t))}}
texture_type!(DataArrayTexture);
impl DataArrayTexture{pub fn new(image:TextureImage)->Result<Self,TextureError>{image.validate()?;let mut t=Texture::new(Source::new(SourceData::Array(image)));t.flip_y=false;t.generate_mipmaps=false;Ok(Self(t))}}
impl DataArrayTexture{
    /// Mark a real array layer dirty. Duplicate marks are idempotent;
    /// no native transfer or whole-texture update is performed here.
    #[doc(alias="addLayerUpdate")]
    pub fn add_layer_update(&mut self,layer:u32)->Result<&mut Self,TextureError>{
        let SourceData::Array(image)=&self.source.data else{return Err(TextureError::InvalidData);};
        if layer>=image.depth{return Err(TextureError::OutOfRange);}
        self.layer_updates.insert(layer);Ok(self)
    }
    #[doc(alias="clearLayerUpdates")]
    pub fn clear_layer_updates(&mut self)->&mut Self{self.layer_updates.clear();self}
    pub fn pending_layer_updates(&self)->&BTreeSet<u32>{&self.layer_updates}
}
texture_type!(Data3DTexture);
impl Data3DTexture{pub fn new(image:TextureImage)->Result<Self,TextureError>{image.validate()?;let mut t=Texture::new(Source::new(SourceData::Volume(image)));t.flip_y=false;t.generate_mipmaps=false;Ok(Self(t))}}
texture_type!(CubeTexture);
impl CubeTexture{pub fn new(faces:[TextureImage;6])->Result<Self,TextureError>{let size=faces[0].width;for f in &faces{f.validate()?;if f.width!=size||f.height!=size||f.depth!=1{return Err(TextureError::InvalidSize);}}let mut t=Texture::new(Source::new(SourceData::Cube(Box::new(faces))));t.flip_y=false;t.mapping=TextureMapping::CubeReflection;Ok(Self(t))}}
texture_type!(DepthTexture);
impl DepthTexture{pub fn new(width:u32,height:u32)->Result<Self,TextureError>{let count=(width as usize).checked_mul(height as usize).filter(|&n|n<=MAX_TEXELS).ok_or(TextureError::TooLarge)?;let image=TextureImage::new(width,height,1,PixelFormat::Depth,TexelData::F32(vec![1.0;count]))?;let mut t=Texture::new(Source::new(SourceData::Image(image)));t.flip_y=false;t.generate_mipmaps=false;Ok(Self(t))}}
texture_type!(CompressedTexture);
impl CompressedTexture{pub fn new(format:impl Into<String>,mips:Vec<CompressedMip>)->Result<Self,TextureError>{if mips.is_empty()||mips.len()>32||mips.iter().any(|m|m.width==0||m.height==0||m.depth==0){return Err(TextureError::InvalidSize);}let total=mips.iter().try_fold(0usize,|n,m|n.checked_add(m.data.len())).ok_or(TextureError::TooLarge)?;if total>256*1024*1024{return Err(TextureError::TooLarge);}Ok(Self(Texture::new(Source::new(SourceData::Compressed{format:format.into(),mips}))))}}
texture_type!(CompressedArrayTexture);
impl CompressedArrayTexture{pub fn new(format:impl Into<String>,mips:Vec<CompressedMip>)->Result<Self,TextureError>{Ok(Self(CompressedTexture::new(format,mips)?.0))}}
impl CompressedArrayTexture{
    /// The layer count is invariant across compressed array mip levels.
    /// Reject ambiguous source descriptors before recording a layer update.
    #[doc(alias="addLayerUpdate")]
    pub fn add_layer_update(&mut self,layer:u32)->Result<&mut Self,TextureError>{
        let SourceData::Compressed{mips,..}=&self.source.data else{return Err(TextureError::InvalidData);};
        let depth=mips.first().ok_or(TextureError::InvalidData)?.depth;
        if depth==0||mips.iter().any(|m|m.depth!=depth){return Err(TextureError::InvalidData);}
        if layer>=depth{return Err(TextureError::OutOfRange);}
        self.layer_updates.insert(layer);Ok(self)
    }
    #[doc(alias="clearLayerUpdates")]
    pub fn clear_layer_updates(&mut self)->&mut Self{self.layer_updates.clear();self}
    pub fn pending_layer_updates(&self)->&BTreeSet<u32>{&self.layer_updates}
}
texture_type!(CompressedCubeTexture);
impl CompressedCubeTexture{pub fn new(format:impl Into<String>,mips:Vec<CompressedMip>)->Result<Self,TextureError>{if mips.iter().any(|m|m.depth!=6){return Err(TextureError::InvalidSize);}Ok(Self(CompressedTexture::new(format,mips)?.0))}}
macro_rules! external_texture{
    ($name:ident,$kind:ident)=>{
        texture_type!($name);
        impl $name{
            /// A portable descriptor for a caller-provided external source.
            /// CPU sampling is unsupported until the caller replaces it with
            /// an owned image source. No browser or GPU handles are accessed.
            pub fn new(width:u32,height:u32)->Result<Self,TextureError>{
                if width==0||height==0{return Err(TextureError::InvalidSize);}
                Ok(Self(Texture::new(Source::new(SourceData::External{kind:ExternalTextureKind::$kind,width,height}))))
            }
        }
    };
}
external_texture!(CanvasTexture,Canvas);
external_texture!(HTMLTexture,Html);
external_texture!(VideoTexture,Video);
external_texture!(VideoFrameTexture,VideoFrame);
external_texture!(FramebufferTexture,Framebuffer);
external_texture!(ExternalTexture,GpuExternal);

texture_type!(CubeDepthTexture);
// Six independently owned depth faces, with the same bounded CPU sampler
// as CubeTexture. GPU comparison sampling is renderer-stage functionality.
impl CubeDepthTexture{
    pub fn new(size:u32)->Result<Self,TextureError>{
        let count=(size as usize).checked_mul(size as usize).filter(|&n|n>0&&n<=MAX_TEXELS/6).ok_or(TextureError::TooLarge)?;
        let face=TextureImage::new(size,size,1,PixelFormat::Depth,TexelData::F32(vec![1.0;count]))?;
        let mut texture=CubeTexture::new(std::array::from_fn(|_|face.clone()))?.0;
        texture.generate_mipmaps=false;texture.min_filter=TextureFilter::Nearest;texture.mag_filter=TextureFilter::Nearest;Ok(Self(texture))
    }
}
/// Source is the r188 name; explicit alias for consumers who prefer the
/// qualified Rust name.
pub type TextureSource=Source;

impl Texture{
    /// Directional sampling of an authored equirectangular or cube texture.
    /// Direction is mapped with the r188 +Y convention. Refraction mapping
    /// changes the incoming direction calculation upstream, not this sampler.
    pub fn sample_direction(&self,direction:Vector3,filter:TextureFilter)->Result<[f32;4],TextureError>{
        let d=direction.normalized();if d==Vector3::ZERO||!d.is_finite(){return Err(TextureError::InvalidData);}
        match self.mapping{
            TextureMapping::CubeReflection|TextureMapping::CubeRefraction=>self.sample_cube(d,filter),
            TextureMapping::EquirectangularReflection|TextureMapping::EquirectangularRefraction=>{
                let u=d.z.atan2(d.x)/std::f32::consts::TAU+0.5;
                let v=d.y.clamp(-1.0,1.0).asin()/std::f32::consts::PI+0.5;
                self.sample(Vector2::new(u,v),filter)
            }
            _=>Err(TextureError::UnsupportedFeature("directional sampling mapping")),
        }
    }
    /// Generate an explicit linear-sRGB 2D mip chain. Odd input dimensions use
    /// integer proportional pixel bins so the final row/column is not lost.
    /// No cube seam filtering, GPU derivative estimation or PMREM claim.
    pub fn generate_mip_chain(&self)->Result<TextureMipChain,TextureError>{
        let (kind,width,height,depth)=match &self.source.data{
            SourceData::Image(img)=>(TextureMipKind::Image,img.width,img.height,img.depth),
            SourceData::Array(img)=>(TextureMipKind::Array,img.width,img.height,img.depth),
            SourceData::Volume(img)=>(TextureMipKind::Volume,img.width,img.height,img.depth),
            SourceData::Cube(faces)=>(TextureMipKind::Cube,faces[0].width,faces[0].height,6),
            _=>return Err(TextureError::UnsupportedFeature("mip generation requires decoded texels")),
        };
        let pixels=(width as usize).checked_mul(height as usize).and_then(|n|n.checked_mul(depth as usize)).filter(|&n|n<=MAX_TEXELS/2).ok_or(TextureError::TooLarge)?;
        if width==0||height==0||depth==0{return Err(TextureError::InvalidSize);}
        let mut values=Vec::with_capacity(pixels*4);
        match &self.source.data{
            SourceData::Image(img)|SourceData::Array(img)|SourceData::Volume(img)=>{
                img.validate()?;if kind==TextureMipKind::Image&&img.depth!=1{return Err(TextureError::InvalidSize);}
                for z in 0..depth{for y in 0..height{for x in 0..width{values.extend(self.color(img.texel(x,y,z)?));}}}
            }
            SourceData::Cube(faces)=>{
                if width!=height{return Err(TextureError::InvalidSize);}
                for face in faces.iter(){face.validate()?;if face.width!=width||face.height!=height||face.depth!=1{return Err(TextureError::InvalidSize);}
                    for y in 0..height{for x in 0..width{values.extend(self.color(face.texel(x,y,0)?));}}
                }
            }
            _=>unreachable!(),
        }
        let first=TextureImage::new(width,height,depth,PixelFormat::Rgba,TexelData::F32(values))?;
        let mut levels=vec![first];
        let mut total=pixels;
        while levels.last().is_some_and(|v|v.width>1||v.height>1||kind==TextureMipKind::Volume&&v.depth>1){
            let prev=levels.last().ok_or(TextureError::InvalidData)?;
            let width=(prev.width/2).max(1);let height=(prev.height/2).max(1);
            let depth=if kind==TextureMipKind::Volume{(prev.depth/2).max(1)}else{prev.depth};
            let count=(width as usize).checked_mul(height as usize).and_then(|n|n.checked_mul(depth as usize)).ok_or(TextureError::TooLarge)?;
            total=total.checked_add(count).filter(|&n|n<=MAX_TEXELS).ok_or(TextureError::TooLarge)?;
            let mut values=Vec::with_capacity(count*4);
            let range=|i:u32,old:u32,new:u32|->(u32,u32){((u64::from(i)*u64::from(old)/u64::from(new))as u32,(u64::from(i+1)*u64::from(old)/u64::from(new))as u32)};
            for z in 0..depth{for y in 0..height{for x in 0..width{
                let (x0,x1)=range(x,prev.width,width);let (y0,y1)=range(y,prev.height,height);
                let (z0,z1)=range(z,prev.depth,depth);
                let mut sum=[0.0f64;4];
                for pz in z0..z1{for py in y0..y1{for px in x0..x1{
                    for(i,v)in prev.texel(px,py,pz)?.into_iter().enumerate(){sum[i]+=f64::from(v);}
                }}}
                let n=f64::from(x1-x0)*f64::from(y1-y0)*f64::from(z1-z0);
                values.extend(sum.map(|v|(v/n)as f32));
            }}}
            levels.push(TextureImage::new(width,height,depth,PixelFormat::Rgba,TexelData::F32(values))?);
        }
        let mut sampler=self.clone();
        sampler.source=Arc::new(Source::new(SourceData::Image(TextureImage::new(1,1,1,PixelFormat::Rgba,TexelData::U8(vec![0;4]))?)));
        sampler.color_space=ColorSpace::LinearSrgb;sampler.premultiply_alpha=false;sampler.update_ranges.clear();
        Ok(TextureMipChain{levels,sampler,kind})
    }
}
/// CPU preview pyramid containing *only* levels 1..n; level 0 remains
/// in the caller's original decoded texture. This avoids a full-resolution
/// RGBA-f32 duplicate while retaining linear-color filtering of lower levels.
pub(crate) struct MinifiedTextureChain{
    base:Texture,sampler:Texture,levels:Vec<TextureImage>,
}
impl Texture{
    pub(crate) fn minified_texels(&self)->Result<usize,TextureError>{
        let SourceData::Image(img)=&self.source.data else{return Err(TextureError::UnsupportedFeature("2D minification requires decoded image"));};
        if img.width==0||img.height==0||img.depth!=1{return Err(TextureError::InvalidSize);}
        let(mut width,mut height)=(img.width,img.height);
        let mut total=0usize;
        while width>1||height>1{
            width=(width/2).max(1);height=(height/2).max(1);
            let count=(width as usize).checked_mul(height as usize).ok_or(TextureError::TooLarge)?;
            total=total.checked_add(count).filter(|&n|n<=MAX_TEXELS).ok_or(TextureError::TooLarge)?;
        }
        Ok(total)
    }
    pub(crate) fn generate_minified_chain(&self)->Result<MinifiedTextureChain,TextureError>{
        self.minified_texels()?;
        let SourceData::Image(base)=&self.source.data else{return Err(TextureError::UnsupportedFeature("2D minification requires decoded image"));};
        base.validate()?;
        let mut levels:Vec<TextureImage>=Vec::new();
        while levels.last().unwrap_or(base).width>1||levels.last().unwrap_or(base).height>1{
            let from_base=levels.is_empty();
            let prev=levels.last().unwrap_or(base);
            let width=(prev.width/2).max(1);let height=(prev.height/2).max(1);
            let count=(width as usize).checked_mul(height as usize).ok_or(TextureError::TooLarge)?;
            let mut pixels=Vec::with_capacity(count.checked_mul(4).ok_or(TextureError::TooLarge)?);
            let range=|i:u32,old:u32,new:u32|->(u32,u32){
                ((u64::from(i)*u64::from(old)/u64::from(new))as u32,
                (u64::from(i+1)*u64::from(old)/u64::from(new))as u32)
            };
            // First lower level reads source texels directly, converting
            // color/premultiplication exactly once before accumulation.
            // Later levels already hold linear RGBA and need no conversion.
            for y in 0..height{for x in 0..width{
                let(x0,x1)=range(x,prev.width,width);let(y0,y1)=range(y,prev.height,height);
                let mut sum=[0.0f64;4];
                for py in y0..y1{for px in x0..x1{
                    let raw=prev.texel(px,py,0)?;
                    let rgba=if from_base{self.color(raw)}else{raw};
                    for(i,v)in rgba.into_iter().enumerate(){sum[i]+=f64::from(v);}
                }}
                let n=f64::from(x1-x0)*f64::from(y1-y0);
                pixels.extend(sum.map(|v|(v/n)as f32));
            }}
            levels.push(TextureImage::new(width,height,1,PixelFormat::Rgba,TexelData::F32(pixels))?);
        }
        let mut sampler=self.clone();sampler.color_space=ColorSpace::LinearSrgb;
        sampler.premultiply_alpha=false;sampler.update_ranges.clear();
        Ok(MinifiedTextureChain{base:self.clone(),sampler,levels})
    }
}
impl MinifiedTextureChain{
    pub(crate) fn sample(&self,uv:Vector2,lod:f32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        if !lod.is_finite(){return Err(TextureError::InvalidData);}
        let SourceData::Image(base)=&self.base.source.data else{return Err(TextureError::InvalidData);};
        let uv=self.base.transform_uv_unwrapped(uv)?;
        let lod=lod.clamp(0.0,self.levels.len()as f32);
        let (within,lo,hi,t)=match filter{
            TextureFilter::Nearest=>(TextureFilter::Nearest,0,0,0.0),
            TextureFilter::Linear=>(TextureFilter::Linear,0,0,0.0),
            TextureFilter::NearestMipmapNearest=>(TextureFilter::Nearest,lod.round()as usize,lod.round()as usize,0.0),
            TextureFilter::LinearMipmapNearest=>(TextureFilter::Linear,lod.round()as usize,lod.round()as usize,0.0),
            TextureFilter::NearestMipmapLinear=>(TextureFilter::Nearest,lod.floor()as usize,lod.ceil()as usize,lod.fract()),
            TextureFilter::LinearMipmapLinear=>(TextureFilter::Linear,lod.floor()as usize,lod.ceil()as usize,lod.fract()),
        };
        let sample=|level:usize|->Result<[f32;4],TextureError>{
            if level==0{self.base.sample_image(base,uv,0,within)}
            else{self.sampler.sample_image(self.levels.get(level-1).ok_or(TextureError::OutOfRange)?,uv,0,within)}
        };
        let a=sample(lo)?;if lo==hi{return Ok(a);}let b=sample(hi)?;
        Ok(std::array::from_fn(|i|a[i]+(b[i]-a[i])*t))
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TextureMipKind{Image,Array,Volume,Cube}
#[derive(Clone,Debug,PartialEq)]
pub struct TextureMipChain{pub levels:Vec<TextureImage>,sampler:Texture,pub kind:TextureMipKind}
impl TextureMipChain{
    pub(crate) fn from_authored_levels(levels:Vec<TextureImage>,mut sampler:Texture,kind:TextureMipKind)->Result<Self,TextureError>{
        let first=levels.first().ok_or(TextureError::InvalidSize)?;
        if levels.len()>32||matches!(kind,TextureMipKind::Image)&&first.depth!=1||matches!(kind,TextureMipKind::Cube)&&(first.depth!=6||first.width!=first.height){return Err(TextureError::InvalidSize);}
        let mut dims=[first.width,first.height,first.depth];let mut budget=0usize;
        for (i,level) in levels.iter().enumerate(){
            level.validate()?;
            if level.width!=dims[0]||level.height!=dims[1]||level.depth!=dims[2]||level.format!=first.format{return Err(TextureError::InvalidSize);}
            if i>0&&levels[i-1].width==1&&levels[i-1].height==1&&(kind!=TextureMipKind::Volume||levels[i-1].depth==1){return Err(TextureError::InvalidSize);}
            budget=budget.checked_add(level.data.len()).filter(|&n|n<=64*1024*1024).ok_or(TextureError::TooLarge)?;
            dims[0]=(dims[0]/2).max(1);dims[1]=(dims[1]/2).max(1);if kind==TextureMipKind::Volume{dims[2]=(dims[2]/2).max(1);}
        }
        sampler.update_ranges.clear();Ok(Self{levels,sampler,kind})
    }
    fn filtered(&self,lod:f32,filter:TextureFilter,mut sample:impl FnMut(&TextureImage,TextureFilter)->Result<[f32;4],TextureError>)->Result<[f32;4],TextureError>{
        if self.levels.is_empty()||!lod.is_finite(){return Err(TextureError::InvalidData);}
        let max=(self.levels.len()-1)as f32;let lod=lod.clamp(0.0,max);
        let(base,lo,hi,t)=match filter{
            TextureFilter::Nearest=>(TextureFilter::Nearest,0,0,0.0),TextureFilter::Linear=>(TextureFilter::Linear,0,0,0.0),
            TextureFilter::NearestMipmapNearest=>(TextureFilter::Nearest,lod.round()as usize,lod.round()as usize,0.0),
            TextureFilter::LinearMipmapNearest=>(TextureFilter::Linear,lod.round()as usize,lod.round()as usize,0.0),
            TextureFilter::NearestMipmapLinear=>(TextureFilter::Nearest,lod.floor()as usize,lod.ceil()as usize,lod.fract()),
            TextureFilter::LinearMipmapLinear=>(TextureFilter::Linear,lod.floor()as usize,lod.ceil()as usize,lod.fract()),
        };
        let a=sample(&self.levels[lo],base)?;if lo==hi{return Ok(a);}
        let b=sample(&self.levels[hi],base)?;Ok(std::array::from_fn(|i|a[i]+(b[i]-a[i])*t))
    }
    pub fn sample(&self,uv:Vector2,lod:f32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        if self.kind!=TextureMipKind::Image{return Err(TextureError::UnsupportedFeature("not a 2D mip chain"));}
        let uv=self.sampler.transform_uv_unwrapped(uv)?;
        self.filtered(lod,filter,|img,k|self.sampler.sample_image(img,uv,0,k))
    }
    /// Select the authored min/mag filter from a real screen footprint.
    /// The existing chain supplies nearest-level or trilinear sampling;
    /// anisotropic footprints still select one isotropic LOD.
    pub fn sample_grad(&self,uv:Vector2,dx:Vector2,dy:Vector2)->Result<[f32;4],TextureError>{
        if self.kind!=TextureMipKind::Image{return Err(TextureError::UnsupportedFeature("not a 2D mip chain"));}
        let base=self.levels.first().ok_or(TextureError::InvalidData)?;
        let lod=self.sampler.gradient_lod(base.width,base.height,dx,dy)?;
        let filter=if lod<=0.0{
            if self.sampler.mag_filter.is_mipmapped(){return Err(TextureError::InvalidData);}
            self.sampler.mag_filter
        }else{self.sampler.min_filter};
        self.sample(uv,lod,filter)
    }
    pub fn sample_layer(&self,uv:Vector2,layer:u32,lod:f32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        if self.kind!=TextureMipKind::Array{return Err(TextureError::UnsupportedFeature("not an array mip chain"));}
        let uv=self.sampler.transform_uv_unwrapped(uv)?;
        self.filtered(lod,filter,|img,k|self.sampler.sample_image(img,uv,layer,k))
    }
    pub fn sample_volume(&self,p:Vector3,lod:f32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        if self.kind!=TextureMipKind::Volume{return Err(TextureError::UnsupportedFeature("not a volume mip chain"));}
        let uv=self.sampler.transform_uv_unwrapped(Vector2::new(p.x,p.y))?;
        self.filtered(lod,filter,|img,k|{
            if k==TextureFilter::Nearest{return self.sampler.sample_image(img,uv,coordinate(p.z,img.depth,self.sampler.wrap_r)?,k);}
            let(z0,z1,t)=linear_coordinates(p.z,img.depth,self.sampler.wrap_r)?;
            let a=self.sampler.sample_image(img,uv,z0,k)?;let b=self.sampler.sample_image(img,uv,z1,k)?;
            Ok(std::array::from_fn(|i|a[i]+(b[i]-a[i])*t))
        })
    }
    /// Cubemap levels average each face independently. Cross-face seamless
    /// filtering and prefiltered environment convolution are distinct features.
    pub fn sample_cube(&self,p:Vector3,lod:f32,filter:TextureFilter)->Result<[f32;4],TextureError>{
        if self.kind!=TextureMipKind::Cube||!p.is_finite()||p==Vector3::ZERO{return Err(TextureError::InvalidData);}
        let(x,y,z)=(p.x,p.y,p.z);
        let(i,u,v,d)=if x.abs()>=y.abs()&&x.abs()>=z.abs(){if x>0.0{(0,-z,-y,x)}else{(1,z,-y,-x)}}else if y.abs()>=z.abs(){if y>0.0{(2,x,z,y)}else{(3,x,-z,-y)}}else if z>0.0{(4,x,-y,z)}else{(5,-x,-y,-z)};
        let uv=Vector2::new(u/d*0.5+0.5,v/d*0.5+0.5);
        self.filtered(lod,filter,|img,k|self.sampler.sample_image(img,uv,i,k))
    }
}

impl Texture{
    pub fn uv_matrix(&self)->Result<crate::Matrix3,TextureError>{
        if !self.matrix_auto_update{let e=self.matrix.elements;if e.into_iter().any(|x|!x.is_finite())||e[2]!=0.0||e[5]!=0.0||e[8]!=1.0{return Err(TextureError::InvalidData);}return Ok(self.matrix);}
        if !self.offset.is_finite()||!self.repeat.is_finite()||!self.center.is_finite()||!self.rotation.is_finite(){return Err(TextureError::InvalidData);}
        let mut m=crate::Matrix3::new();m.set_uv_transform(self.offset,self.repeat,self.rotation,self.center);Ok(m)
    }
    pub fn update_matrix(&mut self)->Result<(),TextureError>{
        if !self.offset.is_finite()||!self.repeat.is_finite()||!self.center.is_finite()||!self.rotation.is_finite(){return Err(TextureError::InvalidData);}
        self.matrix.set_uv_transform(self.offset,self.repeat,self.rotation,self.center);Ok(())
    }
    /// Wrapped UV result for authoring/inspection. Ordinary sampler keeps
    /// wrap decisions through texel interpolation (including repeat seams).
    pub fn transform_uv_wrapped(&self,uv:Vector2)->Result<Vector2,TextureError>{
        self.transform_uv(uv)
    }
}

impl Texture{
    /// Record caller-authored decoded source scalar ranges; no GPU upload is
    /// performed. Cube/mip/opaque backend resources need their own descriptors.
    pub fn add_update_range(&mut self,start:usize,count:usize)->Result<(),TextureError>{
        let len=match &self.source.data{SourceData::Image(img)|SourceData::Array(img)|SourceData::Volume(img)=>{img.validate_layout()?;img.data.len()},_=>return Err(TextureError::UnsupportedFeature("texture update range source"))};
        if start.checked_add(count).filter(|&n|n<=len).is_none(){return Err(TextureError::OutOfRange);}
        if self.update_ranges.len()>=1024{return Err(TextureError::TooLarge);}
        self.update_ranges.push(crate::UpdateRange{start,count});Ok(())
    }
    pub fn clear_update_ranges(&mut self){self.update_ranges.clear();}
}
