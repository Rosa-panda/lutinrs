//! Bounded local MagicaVoxel .vox model records (versions 150/200).
//! References: Three.js r188 examples/jsm/loaders/VOXLoader.js (3453d644)
//! and MagicaVoxel's RIFF-style file format specification (2016-10-18).
//! This is model-local SIZE/XYZI/RGBA data, not scene graph transforms,
//! materials, animation, mesh generation or access to any external asset.
use crate::{
    ColorSpace, Data3DTexture, Loader, LoaderError, PixelFormat, TexelData,
    TextureError, TextureFilter, TextureImage,
};
use std::{collections::BTreeSet,fmt};

const MAX_INPUT:usize=64*1024*1024;
const MAX_MODELS:usize=1024;
const MAX_CHUNKS:usize=8192;
const MAX_VOXELS:usize=16_777_216;
const MAX_DECLARED_VOLUME:usize=64*1024*1024;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum VoxError{
    Invalid,Truncated,Limit,Unsupported(&'static str),Texture(TextureError),
}
impl fmt::Display for VoxError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"VOX error: {self:?}")}}
impl std::error::Error for VoxError{}
impl From<TextureError> for VoxError{fn from(e:TextureError)->Self{Self::Texture(e)}}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct VoxVoxel{
    pub x:u8,pub y:u8,pub z:u8,
    /// MagicaVoxel palette index 1 through 255; zero is reserved for empty.
    pub color_index:u8,
}

/// RGBA bytes in MagicaVoxel index order, with index zero reserved transparent.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct VoxPalette{
    pub colors:[[u8;4];256],
}
impl Default for VoxPalette{
    fn default()->Self{
        // Standard format palette: descending six-step RGB cube excluding
        // black, then the ten intermediate intensities on R/G/B/gray ramps.
        // This reconstructs the public format table without a copied lookup.
        let mut colors=[[0u8;4];256];let mut at=1usize;
        let levels=[255,204,153,102,51,0];
        for r in levels{for g in levels{for b in levels{
            if r==0&&g==0&&b==0{continue;}
            colors[at]=[r,g,b,255];at+=1;
        }}}
        let ramp=[238,221,187,170,136,119,85,68,34,17];
        for channel in 0..3{for v in ramp{
            let mut rgba=[0,0,0,255];rgba[channel]=v;
            colors[at]=rgba;at+=1;
        }}
        for v in ramp{colors[at]=[v,v,v,255];at+=1;}
        Self{colors}
    }
}
impl VoxPalette{
    fn from_rgba(bytes:&[u8])->Result<Self,VoxError>{
        if bytes.len()!=1024{return Err(VoxError::Invalid);}
        let mut colors=[[0u8;4];256];
        for(i,p)in bytes.chunks_exact(4).take(255).enumerate(){colors[i+1].copy_from_slice(p);}
        Ok(Self{colors})
    }
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct VoxModel{
    /// Original local voxel coordinates; no Z-up to Y-up mesh rotation.
    pub size:[u32;3],
    pub voxels:Vec<VoxVoxel>,
}
fn volume(size:[u32;3])->Result<usize,VoxError>{
    if size.into_iter().any(|n|!(1..=256).contains(&n)){return Err(VoxError::Invalid);}
    size.into_iter().try_fold(1usize,|n,v|n.checked_mul(v as usize))
        .filter(|&n|n<=MAX_VOXELS).ok_or(VoxError::Limit)
}
impl VoxModel{
    pub fn new(size:[u32;3],voxels:Vec<VoxVoxel>)->Result<Self,VoxError>{
        let model=Self{size,voxels};model.validate()?;Ok(model)
    }
    fn index(&self,v:VoxVoxel)->Result<usize,VoxError>{
        if v.color_index==0||u32::from(v.x)>=self.size[0]||u32::from(v.y)>=self.size[1]||u32::from(v.z)>=self.size[2]{
            return Err(VoxError::Invalid);
        }
        let [x,y,_]=self.size.map(|n|n as usize);
        (v.z as usize).checked_mul(y).and_then(|n|n.checked_add(v.y as usize))
            .and_then(|n|n.checked_mul(x)).and_then(|n|n.checked_add(v.x as usize)).ok_or(VoxError::Limit)
    }
    pub fn validate(&self)->Result<(),VoxError>{
        let cells=volume(self.size)?;
        if self.voxels.len()>cells{return Err(VoxError::Invalid);}
        // One bit per voxel, not a full color buffer or hash table.
        let mut used=vec![0u8;cells.div_ceil(8)];
        for &v in &self.voxels{
            let i=self.index(v)?;
            let bit=1u8<<(i%8);
            if used[i/8]&bit!=0{return Err(VoxError::Invalid);}
            used[i/8]|=bit;
        }
        Ok(())
    }
    /// r188 buildData3DTexture counterpart: red occupancy, x fastest,
    /// then y, then z, empty=0 and occupied=255. Stays model-local.
    pub fn build_data_3d_texture(&self)->Result<Data3DTexture,VoxError>{
        self.validate()?;
        let mut data=vec![0u8;volume(self.size)?];
        for &v in &self.voxels{data[self.index(v)?]=255;}
        let [x,y,z]=self.size;
        let mut texture=Data3DTexture::new(TextureImage::new(x,y,z,PixelFormat::Red,TexelData::U8(data))?)?;
        texture.color_space=ColorSpace::NoColorSpace;
        texture.min_filter=TextureFilter::Nearest;
        texture.mag_filter=TextureFilter::Linear;
        texture.generate_mipmaps=false;
        texture.mark_needs_update()?;
        Ok(texture)
    }
    /// Native additional indexed-color volume; empty cells zero RGBA.
    /// Palette colors are encoded sRGB and alpha retained. Nearest sampling
    /// avoids accidentally blending distinct voxel palette colors.
    pub fn build_rgba_3d_texture(&self,palette:&VoxPalette)->Result<Data3DTexture,VoxError>{
        self.validate()?;
        let length=volume(self.size)?.checked_mul(4).ok_or(VoxError::Limit)?;
        let mut data=vec![0u8;length];
        for &v in &self.voxels{
            let at=self.index(v)?*4;
            data[at..at+4].copy_from_slice(&palette.colors[v.color_index as usize]);
        }
        let[x,y,z]=self.size;
        let mut texture=Data3DTexture::new(TextureImage::new(x,y,z,PixelFormat::Rgba,TexelData::U8(data))?)?;
        texture.color_space=ColorSpace::Srgb;
        texture.min_filter=TextureFilter::Nearest;texture.mag_filter=TextureFilter::Nearest;
        texture.generate_mipmaps=false;
        texture.mark_needs_update()?;
        Ok(texture)
    }
}

/// Authored local models in chunk order, not an evaluated scene graph.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct VoxDocument{
    pub version:u32,
    pub palette:VoxPalette,
    pub custom_palette:bool,
    pub pack_count:Option<usize>,
    pub models:Vec<VoxModel>,
    /// Chunk identifiers omitted by the local-model subset (including scene
    /// graph transforms/material metadata). No evaluated graph is implied.
    pub omitted_chunks:BTreeSet<[u8;4]>,
}

fn le32(bytes:&[u8],at:usize)->Result<u32,VoxError>{
    let raw=bytes.get(at..at.checked_add(4).ok_or(VoxError::Limit)?).ok_or(VoxError::Truncated)?;
    Ok(u32::from_le_bytes(raw.try_into().map_err(|_|VoxError::Truncated)?))
}
struct Chunk<'a>{id:[u8;4],body:&'a[u8],children:&'a[u8]}
fn chunk<'a>(bytes:&'a[u8],pos:&mut usize)->Result<Chunk<'a>,VoxError>{
    let start=*pos;let header_end=start.checked_add(12).ok_or(VoxError::Limit)?;
    let h=bytes.get(start..header_end).ok_or(VoxError::Truncated)?;
    let id=h[..4].try_into().map_err(|_|VoxError::Truncated)?;
    let body_end=header_end.checked_add(le32(h,4)?as usize).ok_or(VoxError::Limit)?;
    let end=body_end.checked_add(le32(h,8)?as usize).ok_or(VoxError::Limit)?;
    let body=bytes.get(header_end..body_end).ok_or(VoxError::Truncated)?;
    let children=bytes.get(body_end..end).ok_or(VoxError::Truncated)?;
    *pos=end;Ok(Chunk{id,body,children})
}

#[derive(Clone,Copy,Debug,Default)]
pub struct VOXLoader;
impl VOXLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<VoxDocument,VoxError>{
        if bytes.len()>MAX_INPUT{return Err(VoxError::Limit);}
        if bytes.get(..4)!=Some(b"VOX ".as_slice()){return Err(VoxError::Invalid);}
        let version=le32(bytes,4)?;
        if !matches!(version,150|200){return Err(VoxError::Unsupported("VOX version"));}
        let mut pos=8usize;let main=chunk(bytes,&mut pos)?;
        if &main.id!=b"MAIN"||!main.body.is_empty()||pos!=bytes.len(){return Err(VoxError::Invalid);}
        let mut doc=VoxDocument{version,palette:VoxPalette::default(),custom_palette:false,pack_count:None,models:Vec::new(),omitted_chunks:BTreeSet::new()};
        let mut at=0usize;let mut pending=None;let(mut chunks,mut cells,mut voxels)=(0usize,0usize,0usize);
        while at<main.children.len(){
            chunks+=1;if chunks>MAX_CHUNKS{return Err(VoxError::Limit);}
            let c=chunk(main.children,&mut at)?;
            match &c.id{
                b"PACK"=>{
                    if !c.children.is_empty()||c.body.len()!=4||doc.pack_count.is_some(){return Err(VoxError::Invalid);}
                    let count=le32(c.body,0)?as usize;
                    if count==0||count>MAX_MODELS{return Err(VoxError::Limit);}
                    doc.pack_count=Some(count);
                }
                b"SIZE"=>{
                    if !c.children.is_empty()||c.body.len()!=12||pending.is_some(){return Err(VoxError::Invalid);}
                    if doc.models.len()>=MAX_MODELS{return Err(VoxError::Limit);}
                    let size=[le32(c.body,0)?,le32(c.body,4)?,le32(c.body,8)?];
                    cells=cells.checked_add(volume(size)?).filter(|&n|n<=MAX_DECLARED_VOLUME).ok_or(VoxError::Limit)?;
                    pending=Some(size);
                }
                b"XYZI"=>{
                    if !c.children.is_empty(){return Err(VoxError::Invalid);}
                    let size=pending.take().ok_or(VoxError::Invalid)?;
                    let count=le32(c.body,0)?as usize;
                    if count>volume(size)?{return Err(VoxError::Invalid);}
                    let len=count.checked_mul(4).and_then(|n|n.checked_add(4)).ok_or(VoxError::Limit)?;
                    if c.body.len()!=len{return Err(VoxError::Invalid);}
                    voxels=voxels.checked_add(count).filter(|&n|n<=MAX_VOXELS).ok_or(VoxError::Limit)?;
                    let mut model=Vec::new();
                    model.try_reserve_exact(count).map_err(|_|VoxError::Limit)?;
                    for p in c.body[4..].chunks_exact(4){model.push(VoxVoxel{x:p[0],y:p[1],z:p[2],color_index:p[3]});}
                    doc.models.push(VoxModel::new(size,model)?);
                }
                b"RGBA"=>{
                    if !c.children.is_empty()||doc.custom_palette{return Err(VoxError::Invalid);}
                    doc.palette=VoxPalette::from_rgba(c.body)?;
                    doc.custom_palette=true;
                }
                // This extension explicitly remaps palette indices. Skipping
                // it would produce wrong color data, so reject it here.
                b"IMAP"=>return Err(VoxError::Unsupported("palette index remapping")),
                _=>{if !c.children.is_empty(){return Err(VoxError::Unsupported("nested VOX extension"));}doc.omitted_chunks.insert(c.id);}
            }
        }
        if pending.is_some()||doc.models.is_empty()||doc.pack_count.is_some_and(|n|n!=doc.models.len()){
            return Err(VoxError::Invalid);
        }
        Ok(doc)
    }
}
impl Loader for VOXLoader{
    type Output=VoxDocument;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        VOXLoader::parse(self,bytes).map_err(|e|match e{
            VoxError::Limit=>LoaderError::Limit,
            VoxError::Unsupported(_)=>LoaderError::Unsupported{line:0},
            _=>LoaderError::Malformed{line:0},
        })
    }
}

mod mesh;
