//! Bounded DDS block-compressed data loading. No decompression or GPU upload.
//! Reference: Microsoft DDS Programming Guide, DDS_HEADER, DDS_HEADER_DXT10,
//! and cube layout; Three.js r188 public DDSLoader subset.
//! https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dx-graphics-dds-pguide
//! https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-header
//! https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-header-dxt10
//! https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-file-layout-for-cubic-environment-maps
//! https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/loaders/DDSLoader.js
use crate::{ColorSpace,CompressedArrayTexture,CompressedCubeTexture,CompressedMip,CompressedTexture,Loader,LoaderError,TextureError,TextureFilter,TextureMapping};
use std::fmt;

const LEGACY_HEADER:usize=128;
const DX10_HEADER:usize=148;
const MAX_PAYLOAD:usize=256*1024*1024;
const MAX_DIMENSION:u32=32768;
const MAX_LAYERS:u32=2048;
const MAX_MIPS:usize=32;

const DDSD_DEPTH:u32=0x800000;
const DDPF_FOURCC:u32=0x4;
const DDSCAPS2_CUBEMAP:u32=0x200;
const DDSCAPS2_CUBEMAP_ALL_FACES:u32=0xfc00;
const DDSCAPS2_VOLUME:u32=0x200000;
const DX10_TEXTURE2D:u32=3;
const DX10_TEXTURECUBE:u32=4;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum DdsError{
    Truncated,Malformed,IncompleteCube,TrailingData,Limit,Unsupported(&'static str),Texture(TextureError),
}
impl fmt::Display for DdsError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"DDS error: {self:?}")}}
impl std::error::Error for DdsError{}
impl From<TextureError> for DdsError{fn from(e:TextureError)->Self{Self::Texture(e)}}
fn slice(bytes:&[u8],start:usize,len:usize)->Result<&[u8],DdsError>{
    let end=start.checked_add(len).ok_or(DdsError::Limit)?;
    bytes.get(start..end).ok_or(DdsError::Truncated)
}
fn u32_at(bytes:&[u8],start:usize)->Result<u32,DdsError>{
    let a=slice(bytes,start,4)?;
    Ok(u32::from_le_bytes([a[0],a[1],a[2],a[3]]))
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DdsFormat{Bc1,Bc1Srgb,Bc2,Bc2Srgb,Bc3,Bc3Srgb,Bc4,Bc5}
impl DdsFormat{
    /// Exact canonical string stored in the crate's compressed source.
    /// Unsigned BC4/BC5 only; signed/typeless formats are unsupported.
    pub const fn as_str(self)->&'static str{
        match self{
            Self::Bc1=>"BC1",Self::Bc1Srgb=>"BC1-SRGB",Self::Bc2=>"BC2",Self::Bc2Srgb=>"BC2-SRGB",
            Self::Bc3=>"BC3",Self::Bc3Srgb=>"BC3-SRGB",Self::Bc4=>"BC4",Self::Bc5=>"BC5",
        }
    }
    pub const fn block_bytes(self)->usize{
        match self{Self::Bc1|Self::Bc1Srgb|Self::Bc4=>8,_=>16}
    }
    pub const fn color_space(self)->ColorSpace{
        match self{Self::Bc1Srgb|Self::Bc2Srgb|Self::Bc3Srgb=>ColorSpace::Srgb,_=>ColorSpace::LinearSrgb}
    }
    fn from_dxgi(n:u32)->Result<Self,DdsError>{
        // Official DXGI_FORMAT enumerants; explicit UNORM and UNORM_SRGB only.
        Ok(match n{
            71=>Self::Bc1,72=>Self::Bc1Srgb,74=>Self::Bc2,75=>Self::Bc2Srgb,77=>Self::Bc3,78=>Self::Bc3Srgb,
            80=>Self::Bc4,83=>Self::Bc5,
            70|73|76|79|82=>return Err(DdsError::Unsupported("typeless block compression")),
            81|84=>return Err(DdsError::Unsupported("signed BC4/BC5")),
            _=>return Err(DdsError::Unsupported("DXGI format")),
        })
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DdsKind{Texture2D,Array2D{layers:u32},Cubemap}
impl DdsKind{
    pub const fn layer_count(self)->u32{
        match self{Self::Texture2D=>1,Self::Array2D{layers}=>layers,Self::Cubemap=>6}
    }
}
/// Authored alpha metadata; compressed blocks remain uninterpreted.
/// Opaque does not rewrite blocks, and Unknown does not invent a transparency policy.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DdsAlphaMode{Unknown,Straight,Opaque}

/// One parsed DDS resource. Each mip level stores contiguous slices of
/// block-compressed bytes in layer/face-major order, then the next mip level.
/// Cubemap order is +X, -X, +Y, -Y, +Z, -Z, with no reorientation;
/// DDS uses per-face full chains on disk, which are repacked here.
/// A mip's depth is exactly kind.layer_count(), not a shrinking volume depth.
#[derive(Clone,Debug,PartialEq)]
pub struct DdsData{
    pub width:u32,pub height:u32,pub format:DdsFormat,pub kind:DdsKind,
    pub alpha_mode:DdsAlphaMode,pub mips:Vec<CompressedMip>,
}
fn dimension_check(width:u32,height:u32,kind:DdsKind)->Result<(),DdsError>{
    if width==0||height==0{return Err(DdsError::Malformed)}
    if width>MAX_DIMENSION||height>MAX_DIMENSION{return Err(DdsError::Limit)}
    if kind.layer_count()==0{return Err(DdsError::Malformed)}
    if kind.layer_count()>MAX_LAYERS{return Err(DdsError::Limit)}
    if kind==DdsKind::Cubemap&&width!=height{return Err(DdsError::Malformed)}
    Ok(())
}
fn full_mip_count(width:u32,height:u32)->usize{
    (u32::BITS-width.max(height).leading_zeros()) as usize
}
fn block_size(width:u32,height:u32,format:DdsFormat)->Result<usize,DdsError>{
    let w=width as usize;let h=height as usize;
    let bx=w/4+(w%4!=0) as usize;
    let by=h/4+(h%4!=0) as usize;
    bx.checked_mul(by).and_then(|n|n.checked_mul(format.block_bytes())).ok_or(DdsError::Limit)
}
impl DdsData{
    pub fn mip_count(&self)->usize{self.mips.len()}
    /// Recheck public fields before moving data into a texture descriptor.
    pub fn validate(&self)->Result<(),DdsError>{
        dimension_check(self.width,self.height,self.kind)?;
        if self.mips.is_empty()||self.mips.len()>full_mip_count(self.width,self.height){return Err(DdsError::Malformed)}
        if self.mips.len()>MAX_MIPS{return Err(DdsError::Limit)}
        let mut total=0usize;let(mut w,mut h)=(self.width,self.height);
        let layers=self.kind.layer_count();
        for level in &self.mips{
            let size=block_size(w,h,self.format)?.checked_mul(layers as usize).ok_or(DdsError::Limit)?;
            if level.width!=w||level.height!=h||level.depth!=layers||level.data.len()!=size{return Err(DdsError::Malformed)}
            total=total.checked_add(size).filter(|&n|n<=MAX_PAYLOAD).ok_or(DdsError::Limit)?;
            w=(w/2).max(1);h=(h/2).max(1);
        }
        Ok(())
    }
    /// Borrow one full compressed face/layer from a mip level.
    pub fn layer(&self,mip:usize,layer:u32)->Result<&[u8],DdsError>{
        let m=self.mips.get(mip).ok_or(DdsError::Malformed)?;
        if layer>=m.depth||m.depth!=self.kind.layer_count()||m.width==0||m.height==0{return Err(DdsError::Malformed)}
        let size=block_size(m.width,m.height,self.format)?;
        let total=size.checked_mul(m.depth as usize).ok_or(DdsError::Limit)?;
        if total!=m.data.len(){return Err(DdsError::Malformed)}
        slice(&m.data,size.checked_mul(layer as usize).ok_or(DdsError::Limit)?,size)
    }
    /// Construct a typed compressed texture descriptor, preserving every byte.
    /// No mip synthesis, no block decompression, no platform handles.
    pub fn into_texture(self)->Result<DdsTexture,DdsError>{
        self.validate()?;
        let name=self.format.as_str();let color=self.format.color_space();
        let min=if self.mips.len()>1{TextureFilter::LinearMipmapLinear}else{TextureFilter::Linear};
        let data=self.mips;
        macro_rules! configure{($tex:ident,$mapping:expr)=>{
            $tex.color_space=color;$tex.flip_y=false;$tex.generate_mipmaps=false;
            $tex.mag_filter=TextureFilter::Linear;$tex.min_filter=min;$tex.mapping=$mapping;
        };}
        match self.kind{
            DdsKind::Texture2D=>{
                let mut t=CompressedTexture::new(name,data)?;
                configure!(t,TextureMapping::Uv);Ok(DdsTexture::Texture2D(t))
            }
            DdsKind::Array2D{..}=>{
                let mut t=CompressedArrayTexture::new(name,data)?;
                configure!(t,TextureMapping::Uv);Ok(DdsTexture::Array2D(t))
            }
            DdsKind::Cubemap=>{
                let mut t=CompressedCubeTexture::new(name,data)?;
                configure!(t,TextureMapping::CubeReflection);Ok(DdsTexture::Cubemap(t))
            }
        }
    }
}
#[derive(Clone,Debug,PartialEq)]
pub enum DdsTexture{Texture2D(CompressedTexture),Array2D(CompressedArrayTexture),Cubemap(CompressedCubeTexture)}
fn legacy_cube(caps2:u32)->Result<bool,DdsError>{
    let declared=(caps2&DDSCAPS2_CUBEMAP)!=0;
    let faces=caps2&DDSCAPS2_CUBEMAP_ALL_FACES;
    if declared&&faces!=DDSCAPS2_CUBEMAP_ALL_FACES{return Err(DdsError::IncompleteCube)}
    if !declared&&faces!=0{return Err(DdsError::IncompleteCube)}
    Ok(declared)
}

/// Read legacy DXT1/3/5 (BC1/2/3), ATI1/ATI2 and BC4U/BC5U (unsigned
/// BC4/5), or DX10 BC1-5 UNORM with BC1-3 SRGB variants. Accept 2D
/// textures, complete square legacy/DX10 cubes, and DX10 2D arrays.
/// Reject incomplete cubes, cube arrays, volumes, uncompressed data, signed
/// or typeless BC formats, premultiplied/custom alpha and unsupported FOURCCs.
/// Mip dimensions derive from the base dimensions with floor-halving to >=1.
/// DDS pitch and ordinary caps flags are advisory (as in Microsoft's reader
/// compatibility guidance); block byte counts are derived, never trusted from
/// the header. Exact tightly-packed payload length required, no padding/trailers.
#[derive(Clone,Copy,Debug,Default)]
pub struct DDSLoader;
impl DDSLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<DdsData,DdsError>{
        if bytes.len()>MAX_PAYLOAD+DX10_HEADER{return Err(DdsError::Limit)}
        let header=slice(bytes,0,LEGACY_HEADER)?;
        if &header[..4]!=b"DDS "||u32_at(header,4)?!=124||u32_at(header,76)?!=32{return Err(DdsError::Malformed)}
        let flags=u32_at(header,8)?;
        let height=u32_at(header,12)?;let width=u32_at(header,16)?;
        let depth=u32_at(header,24)?;
        let declared_mips=u32_at(header,28)?;
        let pixel_flags=u32_at(header,80)?;
        let caps2=u32_at(header,112)?;
        if flags&DDSD_DEPTH!=0||caps2&DDSCAPS2_VOLUME!=0||depth>1{return Err(DdsError::Unsupported("DDS volume textures"))}
        if pixel_flags&DDPF_FOURCC==0{return Err(DdsError::Unsupported("uncompressed DDS"))}
        let fourcc=&header[84..88];
        let (format,kind,alpha_mode,offset)=if fourcc==b"DX10"{
            let dx=slice(bytes,LEGACY_HEADER,20)?;
            let format=DdsFormat::from_dxgi(u32_at(dx,0)?)?;
            if u32_at(dx,4)?!=DX10_TEXTURE2D{return Err(DdsError::Unsupported("DX10 non-2D texture"))}
            let misc=u32_at(dx,8)?;let size=u32_at(dx,12)?;let alpha=u32_at(dx,16)?;
            if misc&!DX10_TEXTURECUBE!=0{return Err(DdsError::Unsupported("DX10 miscellaneous resource flags"))}
            if size==0{return Err(DdsError::Malformed)}
            let alpha_mode=match alpha{
                0=>DdsAlphaMode::Unknown,1=>DdsAlphaMode::Straight,3=>DdsAlphaMode::Opaque,
                2=>return Err(DdsError::Unsupported("premultiplied DDS alpha")),
                _=>return Err(DdsError::Unsupported("DX10 alpha mode")),
            };
            let legacy=legacy_cube(caps2)?;
            let cube=misc&DX10_TEXTURECUBE!=0;
            if legacy&&!cube{return Err(DdsError::Malformed)}
            let kind=if cube{
                // DX10 array size counts cubes, not faces. Some DX10 writers
                // omit the legacy cube flags; the full six-face payload is
                // still required by the DX10 metadata.
                if size!=1{return Err(DdsError::Unsupported("DX10 cube array"))}
                DdsKind::Cubemap
            }else if size==1{DdsKind::Texture2D}else{DdsKind::Array2D{layers:size}};
            (format,kind,alpha_mode,DX10_HEADER)
        }else{
            let (format,alpha)=match fourcc{
                b"DXT1"=>(DdsFormat::Bc1,DdsAlphaMode::Unknown),
                b"DXT3"=>(DdsFormat::Bc2,DdsAlphaMode::Straight),
                b"DXT5"=>(DdsFormat::Bc3,DdsAlphaMode::Straight),
                b"ATI1"|b"BC4U"=>(DdsFormat::Bc4,DdsAlphaMode::Opaque),
                b"ATI2"|b"BC5U"=>(DdsFormat::Bc5,DdsAlphaMode::Opaque),
                b"DXT2"|b"DXT4"=>return Err(DdsError::Unsupported("premultiplied DXT")),
                b"BC4S"|b"BC5S"=>return Err(DdsError::Unsupported("signed BC4/BC5")),
                _=>return Err(DdsError::Unsupported("DDS FOURCC")),
            };
            let kind=if legacy_cube(caps2)?{DdsKind::Cubemap}else{DdsKind::Texture2D};
            (format,kind,alpha,LEGACY_HEADER)
        };
        dimension_check(width,height,kind)?;
        // Some writers omit DDSD_MIPMAPCOUNT but fill the count. Use the
        // declared nonzero count, then demand exact payload completeness.
        let mip_count=declared_mips.max(1) as usize;
        if mip_count>MAX_MIPS||mip_count>full_mip_count(width,height){return Err(DdsError::Malformed)}
        let layers=kind.layer_count() as usize;
        let mut layout=Vec::with_capacity(mip_count);
        let mut stride=0usize;let(mut w,mut h)=(width,height);
        for _ in 0..mip_count{
            let len=block_size(w,h,format)?;
            layout.push((w,h,stride,len));
            stride=stride.checked_add(len).ok_or(DdsError::Limit)?;
            w=(w/2).max(1);h=(h/2).max(1);
        }
        let total=stride.checked_mul(layers).filter(|&n|n<=MAX_PAYLOAD).ok_or(DdsError::Limit)?;
        let end=offset.checked_add(total).ok_or(DdsError::Limit)?;
        if bytes.len()<end{return Err(DdsError::Truncated)}
        if bytes.len()>end{return Err(DdsError::TrailingData)}
        let mut mips=Vec::with_capacity(mip_count);
        for (w,h,level_offset,len) in layout{
            let n=len.checked_mul(layers).ok_or(DdsError::Limit)?;
            let mut data=Vec::new();data.try_reserve_exact(n).map_err(|_|DdsError::Limit)?;
            for layer in 0..layers{
                let at=layer.checked_mul(stride).and_then(|n|offset.checked_add(n)).and_then(|n|n.checked_add(level_offset)).ok_or(DdsError::Limit)?;
                data.extend_from_slice(slice(bytes,at,len)?);
            }
            mips.push(CompressedMip{width:w,height:h,depth:kind.layer_count(),data});
        }
        let resource=DdsData{width,height,format,kind,alpha_mode,mips};
        resource.validate()?;Ok(resource)
    }
    pub fn parse_texture(&self,bytes:&[u8])->Result<DdsTexture,DdsError>{
        self.parse(bytes)?.into_texture()
    }
}
impl Loader for DDSLoader{
    type Output=DdsData;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        DDSLoader::parse(self,bytes).map_err(|e|match e{
            DdsError::Limit|DdsError::Texture(TextureError::TooLarge)=>LoaderError::Limit,
            DdsError::Unsupported(_)=>LoaderError::Unsupported{line:0},
            _=>LoaderError::Malformed{line:0},
        })
    }
}

impl DdsData{
    /// Decode a selected unsigned BC level, retaining layer/face-major order.
    /// This preserves encoded alpha rather than rewriting based on the DDS
    /// alpha-mode hint. The hint remains available on DdsData.
    pub fn decode_mip(&self,level:usize)->Result<crate::TextureImage,DdsError>{
        self.validate()?;
        Ok(self.mips.get(level).ok_or(DdsError::Malformed)?.decode_bc(self.format.as_str())?)
    }
}
impl DdsTexture{
    /// Explicit decoded CPU level, using the typed dimensionality.
    pub fn decode_mip(&self,level:usize)->Result<crate::Texture,DdsError>{
        Ok(match self{
            Self::Texture2D(t)=>t.decode_bc_mip(level,crate::TextureMipKind::Image)?,
            Self::Array2D(t)=>t.decode_bc_mip(level,crate::TextureMipKind::Array)?,
            Self::Cubemap(t)=>t.decode_bc_mip(level,crate::TextureMipKind::Cube)?,
        })
    }
}
