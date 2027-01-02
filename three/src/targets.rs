//! Portable render-target descriptions and checked CPU-owned attachment data.
//! GPU target allocation/upload and WebGL/WebGPU device semantics remain
//! renderer-stage tasks; this module never accesses a graphics context.
use crate::{PixelFormat,TextureImage,TexelData,TextureError,Texture,Source,SourceData,TextureFilter};
use std::ops::{Deref,DerefMut};

const MAX_PIXELS:usize=16_777_216;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct TargetOptions{pub count:u8,pub depth_buffer:bool,pub stencil_buffer:bool,pub samples:u8,pub format:PixelFormat}
impl Default for TargetOptions{fn default()->Self{Self{count:1,depth_buffer:true,stencil_buffer:false,samples:0,format:PixelFormat::Rgba}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct PixelRect{pub x:u32,pub y:u32,pub width:u32,pub height:u32}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TargetKind{Image2D,Array,Volume,Cube}
#[derive(Clone,Debug,PartialEq)]
pub struct RenderTarget{
    pub width:u32,pub height:u32,pub depth:u32,pub kind:TargetKind,pub options:TargetOptions,
    pub viewport:PixelRect,pub scissor:PixelRect,pub scissor_test:bool,
    pub textures:Vec<Texture>,pub depth_texture:Option<Texture>,pub version:u64,
}
impl RenderTarget{
    pub fn new(width:u32,height:u32,options:TargetOptions)->Result<Self,TextureError>{Self::with_kind(width,height,1,TargetKind::Image2D,options)}
    fn with_kind(width:u32,height:u32,depth:u32,kind:TargetKind,options:TargetOptions)->Result<Self,TextureError>{
        if width==0||height==0||depth==0||options.count==0||options.count>8||options.format==PixelFormat::Depth{return Err(TextureError::InvalidSize);}
        if options.samples!=0 || options.stencil_buffer{return Err(TextureError::UnsupportedFeature("CPU multisample/stencil attachment"));}
        if kind==TargetKind::Cube&&(width!=height||depth!=6){return Err(TextureError::InvalidSize);}
        let total=(width as usize).checked_mul(height as usize).and_then(|n|n.checked_mul(depth as usize)).ok_or(TextureError::TooLarge)?;
        let components=total.checked_mul(options.format.channels()).and_then(|n|n.checked_mul(options.count as usize)).and_then(|n|n.checked_add(if options.depth_buffer{total.checked_mul(4)?}else{0})).filter(|&n|n<=MAX_PIXELS*4).ok_or(TextureError::TooLarge)?;
        let _=components;
        let make=|format:PixelFormat,depth_attachment:bool|->Result<Texture,TextureError>{
            let layer=if kind==TargetKind::Cube{1}else{depth};
            let count=(width as usize)*(height as usize)*(layer as usize)*format.channels();
            let data=if depth_attachment{TexelData::F32(vec![1.0;count])}else{TexelData::U8(vec![0;count])};
            let image=TextureImage::new(width,height,layer,format,data)?;
            let src=match kind{TargetKind::Image2D=>SourceData::Image(image),TargetKind::Array=>SourceData::Array(image),TargetKind::Volume=>SourceData::Volume(image),TargetKind::Cube=>SourceData::Cube(Box::new(std::array::from_fn(|_|image.clone())))};
            let mut t=Texture::new(Source::new(src));t.flip_y=false;t.generate_mipmaps=false;t.min_filter=TextureFilter::Nearest;t.mag_filter=TextureFilter::Nearest;Ok(t)
        };
        let textures=(0..options.count).map(|_|make(options.format,false)).collect::<Result<Vec<_>,_>>()?;
        let depth_texture=if options.depth_buffer{Some(make(PixelFormat::Depth,true)?)}else{None};
        let rect=PixelRect{x:0,y:0,width,height};Ok(Self{width,height,depth,kind,options,viewport:rect,scissor:rect,scissor_test:false,textures,depth_texture,version:0})
    }
    pub fn set_size(&mut self,width:u32,height:u32,depth:u32)->Result<(),TextureError>{
        if self.width==width&&self.height==height&&self.depth==depth{return Ok(());}
        if self.kind==TargetKind::Image2D&&depth!=1{return Err(TextureError::InvalidSize);}
        let next=self.version.checked_add(1).ok_or(TextureError::TooLarge)?;
        let mut replacement=Self::with_kind(width,height,depth,self.kind,self.options)?;replacement.version=next;replacement.scissor_test=self.scissor_test;*self=replacement;Ok(())
    }
    pub fn set_viewport(&mut self,rect:PixelRect)->Result<(),TextureError>{self.check_rect(rect)?;self.viewport=rect;Ok(())}
    pub fn set_scissor(&mut self,rect:PixelRect)->Result<(),TextureError>{self.check_rect(rect)?;self.scissor=rect;Ok(())}
    fn check_rect(&self,r:PixelRect)->Result<(),TextureError>{if r.width==0||r.height==0||r.x.checked_add(r.width).is_none_or(|n|n>self.width)||r.y.checked_add(r.height).is_none_or(|n|n>self.height){Err(TextureError::OutOfRange)}else{Ok(())}}
    pub fn texture(&self)->Option<&Texture>{self.textures.first()}
}
macro_rules! target {($name:ident,$kind:ident)=>{
    #[derive(Clone,Debug,PartialEq)]pub struct $name(pub RenderTarget);
    impl Deref for $name{type Target=RenderTarget;fn deref(&self)->&RenderTarget{&self.0}}
    impl DerefMut for $name{fn deref_mut(&mut self)->&mut RenderTarget{&mut self.0}}
    impl $name{pub fn new(width:u32,height:u32,depth:u32,options:TargetOptions)->Result<Self,TextureError>{Ok(Self(RenderTarget::with_kind(width,height,depth,TargetKind::$kind,options)?))}}
};}
target!(RenderTarget3D,Volume);
target!(ArrayRenderTarget,Array);
#[derive(Clone,Debug,PartialEq)]pub struct CubeRenderTarget(pub RenderTarget);
impl Deref for CubeRenderTarget{type Target=RenderTarget;fn deref(&self)->&RenderTarget{&self.0}}
impl DerefMut for CubeRenderTarget{fn deref_mut(&mut self)->&mut RenderTarget{&mut self.0}}
impl CubeRenderTarget{pub fn new(size:u32,options:TargetOptions)->Result<Self,TextureError>{Ok(Self(RenderTarget::with_kind(size,size,6,TargetKind::Cube,options)?))}}
