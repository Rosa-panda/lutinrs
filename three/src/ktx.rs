//! Local KTX 1 container parser, original std-only implementation.
//! Reference Khronos KTX 1.0 spec:
//! https://registry.khronos.org/KTX/specs/1.0/ktxspec.v1.html
//! and pinned Three.js r188 examples/jsm/loaders/KTXLoader.js.
//! No GPU upload, external resource access, or KTX2/Basis transcoding.
use crate::{ColorSpace,CompressedMip,PixelFormat,Source,SourceData,TexelData,Texture,TextureError,TextureFilter,TextureImage,TextureMapping,TextureMipChain,TextureMipKind};
use std::{collections::BTreeMap,fmt};
const MAGIC:[u8;12]=[0xab,0x4b,0x54,0x58,0x20,0x31,0x31,0xbb,0x0d,0x0a,0x1a,0x0a];
const MAX_BYTES:usize=256*1024*1024;
const MAX_METADATA:usize=4*1024*1024;
const MAX_DIMENSION:u32=32768;
const MAX_LAYERS:u32=2048;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum KtxError{Invalid,Truncated,TooLarge,Unsupported(&'static str),Texture(TextureError)}
impl fmt::Display for KtxError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"KTX error: {self:?}")}}
impl std::error::Error for KtxError{}
impl From<TextureError> for KtxError{fn from(e:TextureError)->Self{Self::Texture(e)}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum KtxKind{Texture2D,Array2D{layers:u32},Cube,Volume{depth:u32}}
impl KtxKind{
    fn depth_at(self,level:usize)->u32{match self{Self::Texture2D=>1,Self::Cube=>6,Self::Array2D{layers}=>layers,Self::Volume{depth}=>(depth>>level.min(31)).max(1)}}
    fn mip_kind(self)->TextureMipKind{match self{Self::Texture2D=>TextureMipKind::Image,Self::Array2D{..}=>TextureMipKind::Array,Self::Cube=>TextureMipKind::Cube,Self::Volume{..}=>TextureMipKind::Volume}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum KtxFormat{
    R8,Rg8,Rgb8,Rgba8,Srgb8,Srgba8,
    Bc1Rgb,Bc1Rgba,Bc1RgbSrgb,Bc1RgbaSrgb,Bc2,Bc2Srgb,Bc3,Bc3Srgb,Bc4,Bc5,
    Etc1,Etc2Rgb,Etc2Srgb,Etc2Punch,Etc2PunchSrgb,Etc2Rgba,Etc2RgbaSrgb,EacR11,EacRg11,
    Astc{block_width:u8,block_height:u8,srgb:bool},Pvrtc2Rgb,Pvrtc2Rgba,Pvrtc4Rgb,Pvrtc4Rgba,
}
#[derive(Clone,Copy)]
struct Info{pixel:PixelFormat,space:ColorSpace,block:[u32;2],bytes:usize,min_blocks:u32,compressed:bool}
impl KtxFormat{
    fn info(self)->Result<Info,KtxError>{
        use KtxFormat::*;use PixelFormat::*;use ColorSpace::*;
        let raw=|pixel:PixelFormat,space|Info{pixel,space,block:[1,1],bytes:pixel.channels(),min_blocks:1,compressed:false};
        let compressed=|pixel,space,block,bytes,min_blocks|Info{pixel,space,block,bytes,min_blocks,compressed:true};
        Ok(match self{
            R8=>raw(Red,LinearSrgb),Rg8=>raw(RedGreen,LinearSrgb),Rgb8=>raw(Rgb,LinearSrgb),Rgba8=>raw(Rgba,LinearSrgb),Srgb8=>raw(Rgb,Srgb),Srgba8=>raw(Rgba,Srgb),
            Bc1Rgb|Etc1|Etc2Rgb=>compressed(Rgb,LinearSrgb,[4,4],8,1),
            Bc1RgbSrgb|Etc2Srgb=>compressed(Rgb,Srgb,[4,4],8,1),
            Bc1Rgba|Etc2Punch=>compressed(Rgba,LinearSrgb,[4,4],8,1),
            Bc1RgbaSrgb|Etc2PunchSrgb=>compressed(Rgba,Srgb,[4,4],8,1),
            Bc2|Bc3|Etc2Rgba=>compressed(Rgba,LinearSrgb,[4,4],16,1),
            Bc2Srgb|Bc3Srgb|Etc2RgbaSrgb=>compressed(Rgba,Srgb,[4,4],16,1),
            Bc4|EacR11=>compressed(Red,LinearSrgb,[4,4],8,1),
            Bc5|EacRg11=>compressed(RedGreen,LinearSrgb,[4,4],16,1),
            Astc{block_width,block_height,srgb}=>{
                if !ASTC.contains(&(block_width,block_height)){return Err(KtxError::Unsupported("ASTC block format"));}
                compressed(Rgba,if srgb{Srgb}else{LinearSrgb},[block_width as u32,block_height as u32],16,1)
            }
            Pvrtc2Rgb=>compressed(Rgb,LinearSrgb,[8,4],8,2),Pvrtc2Rgba=>compressed(Rgba,LinearSrgb,[8,4],8,2),
            Pvrtc4Rgb=>compressed(Rgb,LinearSrgb,[4,4],8,2),Pvrtc4Rgba=>compressed(Rgba,LinearSrgb,[4,4],8,2),
        })
    }
    fn from_gl(id:u32)->Result<Self,KtxError>{
        use KtxFormat::*;
        Ok(match id{
            0x8229=>R8,0x822b=>Rg8,0x8051=>Rgb8,0x8058=>Rgba8,0x8c41=>Srgb8,0x8c43=>Srgba8,
            0x83f0=>Bc1Rgb,0x83f1=>Bc1Rgba,0x8c4c=>Bc1RgbSrgb,0x8c4d=>Bc1RgbaSrgb,
            0x83f2=>Bc2,0x8c4e=>Bc2Srgb,0x83f3=>Bc3,0x8c4f=>Bc3Srgb,0x8dbb=>Bc4,0x8dbd=>Bc5,
            0x8d64=>Etc1,0x9274=>Etc2Rgb,0x9275=>Etc2Srgb,0x9276=>Etc2Punch,0x9277=>Etc2PunchSrgb,0x9278=>Etc2Rgba,0x9279=>Etc2RgbaSrgb,0x9270=>EacR11,0x9272=>EacRg11,
            0x8c00=>Pvrtc4Rgb,0x8c01=>Pvrtc2Rgb,0x8c02=>Pvrtc4Rgba,0x8c03=>Pvrtc2Rgba,
            0x93b0..=0x93bd|0x93d0..=0x93dd=>{
                let srgb=id>=0x93d0;let i=(id-if srgb{0x93d0}else{0x93b0})as usize;
                let (block_width,block_height)=ASTC[i];Astc{block_width,block_height,srgb}
            }
            _=>return Err(KtxError::Unsupported("KTX1 internal format")),
        })
    }
    pub fn compressed_name(self)->Result<String,KtxError>{
        use KtxFormat::*;
        Ok(match self{
            Bc1Rgb=>"BC1-RGB",Bc1Rgba=>"BC1",Bc1RgbSrgb=>"BC1-RGB-SRGB",Bc1RgbaSrgb=>"BC1-SRGB",Bc2=>"BC2",Bc2Srgb=>"BC2-SRGB",Bc3=>"BC3",Bc3Srgb=>"BC3-SRGB",Bc4=>"BC4",Bc5=>"BC5",
            Etc1=>"ETC1-RGB",Etc2Rgb=>"ETC2-RGB",Etc2Srgb=>"ETC2-RGB-SRGB",Etc2Punch=>"ETC2-PUNCHTHROUGH",Etc2PunchSrgb=>"ETC2-PUNCHTHROUGH-SRGB",Etc2Rgba=>"ETC2-RGBA",Etc2RgbaSrgb=>"ETC2-RGBA-SRGB",EacR11=>"EAC-R11",EacRg11=>"EAC-RG11",
            Pvrtc2Rgb=>"PVRTC1-RGB-2BPP",Pvrtc2Rgba=>"PVRTC1-RGBA-2BPP",Pvrtc4Rgb=>"PVRTC1-RGB-4BPP",Pvrtc4Rgba=>"PVRTC1-RGBA-4BPP",
            Astc{block_width,block_height,srgb}=>{self.info()?;return Ok(format!("ASTC-{block_width}x{block_height}{}",if srgb{"-SRGB"}else{""}));}
            _=>return Err(KtxError::Unsupported("not compressed KTX1 format")),
        }.to_owned())
    }
    pub fn color_space(self)->Result<ColorSpace,KtxError>{Ok(self.info()?.space)}
}
const ASTC:[(u8,u8);14]=[(4,4),(5,4),(5,5),(6,5),(6,6),(8,5),(8,6),(8,8),(10,5),(10,6),(10,8),(10,10),(12,10),(12,12)];
fn align4(n:usize)->Result<usize,KtxError>{n.checked_add(3).map(|v|v&!3).ok_or(KtxError::TooLarge)}
fn gl_base(p:PixelFormat)->u32{match p{PixelFormat::Red=>0x1903,PixelFormat::RedGreen=>0x8227,PixelFormat::Rgb=>0x1907,PixelFormat::Rgba=>0x1908,PixelFormat::Depth=>0x1902}}
fn level_size(info:Info,w:u32,h:u32,depth:u32,padded:bool)->Result<usize,KtxError>{
    let bytes=if info.compressed{
        let bx=w.div_ceil(info.block[0]).max(info.min_blocks)as usize;let by=h.div_ceil(info.block[1]).max(info.min_blocks)as usize;
        bx.checked_mul(by).and_then(|n|n.checked_mul(info.bytes)).ok_or(KtxError::TooLarge)?
    }else{
        let row=(w as usize).checked_mul(info.bytes).ok_or(KtxError::TooLarge)?;
        let row=if padded{align4(row)?}else{row};row.checked_mul(h as usize).ok_or(KtxError::TooLarge)?
    };
    bytes.checked_mul(depth as usize).filter(|&n|n<=MAX_BYTES).ok_or(KtxError::TooLarge)
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct KtxLevel{pub width:u32,pub height:u32,pub depth:u32,pub data:Vec<u8>}
/// Authored mip levels in face/slice-major order, then the next level.
/// Raw U8 rows have file padding removed; block bytes remain opaque.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct KtxData{
    pub width:u32,pub height:u32,pub kind:KtxKind,pub format:KtxFormat,pub levels:Vec<KtxLevel>,
    pub metadata:BTreeMap<String,Vec<u8>>,pub generate_mipmaps:bool,
}
impl KtxData{
    pub fn orientation(&self)->Option<&str>{
        let bytes=self.metadata.get("KTXorientation")?;
        std::str::from_utf8(bytes.strip_suffix(&[0]).unwrap_or(bytes)).ok()
    }
    pub fn validate(&self)->Result<(),KtxError>{
        let info=self.format.info()?;
        if self.width==0||self.height==0||self.width>MAX_DIMENSION||self.height>MAX_DIMENSION{return Err(KtxError::Invalid);}
        let depth=self.kind.depth_at(0);if depth==0||depth>MAX_LAYERS{return Err(KtxError::TooLarge);}
        if self.kind==KtxKind::Cube&&self.width!=self.height{return Err(KtxError::Invalid);}
        if info.compressed&&matches!(self.kind,KtxKind::Volume{..}){return Err(KtxError::Unsupported("compressed KTX1 volume"));}
        if matches!(self.format,KtxFormat::Pvrtc2Rgb|KtxFormat::Pvrtc2Rgba|KtxFormat::Pvrtc4Rgb|KtxFormat::Pvrtc4Rgba)&&(!self.width.is_power_of_two()||!self.height.is_power_of_two()){return Err(KtxError::Unsupported("non-power-of-two PVRTC1"));}
        let max=self.width.max(self.height).max(if matches!(self.kind,KtxKind::Volume{..}){depth}else{1});let full=(u32::BITS-max.leading_zeros())as usize;
        if self.levels.is_empty()||self.levels.len()>full||self.levels.len()>32||self.generate_mipmaps&&(info.compressed||self.levels.len()!=1){return Err(KtxError::Invalid);}
        let mut budget=0usize;
        for (i,l) in self.levels.iter().enumerate(){
            let w=(self.width>>i).max(1);let h=(self.height>>i).max(1);let depth=self.kind.depth_at(i);
            if l.width!=w||l.height!=h||l.depth!=depth||l.data.len()!=level_size(info,w,h,depth,false)?{return Err(KtxError::Invalid);}
            budget=budget.checked_add(l.data.len()).filter(|&n|n<=MAX_BYTES).ok_or(KtxError::TooLarge)?;
        }Ok(())
    }
    pub fn decode_level(&self,index:usize)->Result<TextureImage,KtxError>{
        self.validate()?;let info=self.format.info()?;let l=self.levels.get(index).ok_or(KtxError::Invalid)?;
        if info.compressed{
            let mip=CompressedMip{width:l.width,height:l.height,depth:l.depth,data:l.data.clone()};Ok(mip.decode_bc(&self.format.compressed_name()?)?)
        }else{Ok(TextureImage::new(l.width,l.height,l.depth,info.pixel,TexelData::U8(l.data.clone()))?)}
    }
    /// Compressed resource descriptor retaining every authored mip. Formats
    /// outside the BC CPU decoder remain typed opaque GPU data.
    pub fn into_compressed_texture(self)->Result<Texture,KtxError>{
        self.validate()?;let format=self.format.compressed_name()?;let color_space=self.format.color_space()?;let kind=self.kind;
        let levels=self.levels.into_iter().map(|l|CompressedMip{width:l.width,height:l.height,depth:l.depth,data:l.data}).collect::<Vec<_>>();
        let min_filter=if levels.len()>1{TextureFilter::LinearMipmapLinear}else{TextureFilter::Linear};
        let mut texture=Texture::new(Source::new(SourceData::Compressed{format,mips:levels}));
        texture.color_space=color_space;texture.flip_y=false;texture.generate_mipmaps=false;texture.min_filter=min_filter;
        if kind==KtxKind::Cube{texture.mapping=TextureMapping::CubeReflection;}Ok(texture)
    }
    /// Explicit one-level CPU texture; does not pretend to retain the mip chain.
    pub fn to_base_texture(&self)->Result<Texture,KtxError>{let image=self.decode_level(0)?;self.texture_from_level(&image)}
    fn texture_from_level(&self,image:&TextureImage)->Result<Texture,KtxError>{
        let source=match self.kind{
            KtxKind::Texture2D=>SourceData::Image(image.clone()),
            KtxKind::Array2D{..}=>SourceData::Array(image.clone()),
            KtxKind::Volume{..}=>SourceData::Volume(image.clone()),
            KtxKind::Cube=>{
                let TexelData::U8(raw)=&image.data else{return Err(KtxError::Unsupported("KTX cube scalar storage"));};
                let size=(image.width as usize).checked_mul(image.height as usize).and_then(|n|n.checked_mul(image.format.channels())).ok_or(KtxError::TooLarge)?;
                if raw.len()!=size.checked_mul(6).ok_or(KtxError::TooLarge)?{return Err(KtxError::Invalid);}
                let faces:Vec<_>=raw.chunks_exact(size).map(|data|TextureImage::new(image.width,image.height,1,image.format,TexelData::U8(data.to_vec()))).collect::<Result<_,_>>()?;
                SourceData::Cube(faces.into_boxed_slice().try_into().map_err(|_|KtxError::Invalid)?)
            }
        };
        let mut texture=Texture::new(Source::new(source));texture.flip_y=false;texture.color_space=self.format.color_space()?;texture.generate_mipmaps=self.generate_mipmaps;texture.min_filter=TextureFilter::Linear;
        if self.kind==KtxKind::Cube{texture.mapping=TextureMapping::CubeReflection;}Ok(texture)
    }
    pub fn to_cpu_mip_chain(&self)->Result<TextureMipChain,KtxError>{
        self.validate()?;let mut levels=Vec::with_capacity(self.levels.len());let mut bytes=0usize;
        for i in 0..self.levels.len(){let l=&self.levels[i];let maximum=(l.width as usize).checked_mul(l.height as usize).and_then(|n|n.checked_mul(l.depth as usize)).and_then(|n|n.checked_mul(4)).ok_or(KtxError::TooLarge)?;
            bytes=bytes.checked_add(maximum).filter(|&n|n<=MAX_BYTES).ok_or(KtxError::TooLarge)?;levels.push(self.decode_level(i)?);}
        let sampler=self.texture_from_level(&levels[0])?;
        Ok(TextureMipChain::from_authored_levels(levels,sampler,self.kind.mip_kind())?)
    }
}
struct Reader<'a>{bytes:&'a[u8],at:usize,little:bool}
impl<'a> Reader<'a>{
    fn take(&mut self,n:usize)->Result<&'a[u8],KtxError>{let end=self.at.checked_add(n).ok_or(KtxError::TooLarge)?;let out=self.bytes.get(self.at..end).ok_or(KtxError::Truncated)?;self.at=end;Ok(out)}
    fn word(&mut self)->Result<u32,KtxError>{let a:[u8;4]=self.take(4)?.try_into().map_err(|_|KtxError::Truncated)?;Ok(if self.little{u32::from_le_bytes(a)}else{u32::from_be_bytes(a)})}
    fn pad(&mut self,n:usize)->Result<(),KtxError>{let padding=align4(n)?-n;if self.take(padding)?.iter().any(|&v|v!=0){return Err(KtxError::Invalid);}Ok(())}
}
#[derive(Clone,Copy,Debug,Default)]
pub struct KTXLoader;
impl KTXLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<KtxData,KtxError>{self.parse_with_mipmaps(bytes,true)}
    pub fn parse_with_mipmaps(&self,bytes:&[u8],load_mipmaps:bool)->Result<KtxData,KtxError>{
        if bytes.len()>MAX_BYTES{return Err(KtxError::TooLarge);}
        if bytes.get(..12)!=Some(MAGIC.as_slice()){return Err(KtxError::Invalid);}
        let mut reader=Reader{bytes,at:12,little:true};
        reader.little=match reader.take(4)?{[1,2,3,4]=>true,[4,3,2,1]=>false,_=>return Err(KtxError::Invalid)};
        let ty=reader.word()?;let size=reader.word()?;let gl_format=reader.word()?;let format=KtxFormat::from_gl(reader.word()?)?;let base=reader.word()?;
        let info=format.info()?;
        if base!=gl_base(info.pixel)||size!=1||(if info.compressed{ty!=0||gl_format!=0}else{ty!=0x1401||gl_format!=base}){return Err(KtxError::Unsupported("KTX1 texel type/base format"));}
        let width=reader.word()?;let height=reader.word()?;let depth=reader.word()?;let layers=reader.word()?;let faces=reader.word()?;let mips=reader.word()?;let meta_bytes=reader.word()? as usize;
        if width==0||height==0||width>MAX_DIMENSION||height>MAX_DIMENSION||depth>MAX_LAYERS||layers>MAX_LAYERS||meta_bytes>MAX_METADATA{return Err(KtxError::TooLarge);}
        let kind=match (depth,layers,faces){
            (0,0,1)=>KtxKind::Texture2D,(0,0,6) if width==height=>KtxKind::Cube,
            (0,l,1) if l>0=>KtxKind::Array2D{layers:l},
            (d,0,1) if d>0&&!info.compressed=>KtxKind::Volume{depth:d},
            _=>return Err(KtxError::Unsupported("KTX1 texture dimensions/faces")),
        };
        let max=width.max(height).max(depth);let full=(u32::BITS-max.leading_zeros())as usize;
        let count=mips.max(1)as usize;if count>full||count>32{return Err(KtxError::Invalid);}
        let meta_end=reader.at.checked_add(meta_bytes).filter(|&end|end<=bytes.len()).ok_or(KtxError::Truncated)?;
        let mut metadata=BTreeMap::new();while reader.at<meta_end{
            if metadata.len()>=4096{return Err(KtxError::TooLarge);}
            let n=reader.word()? as usize;if n==0||reader.at.checked_add(align4(n)?).filter(|&end|end<=meta_end).is_none(){return Err(KtxError::Invalid);}
            let record=reader.take(n)?;let zero=record.iter().position(|&v|v==0).ok_or(KtxError::Invalid)?;
            let key=std::str::from_utf8(&record[..zero]).map_err(|_|KtxError::Invalid)?;
            if key.is_empty()||key.len()>4096||metadata.insert(key.to_owned(),record[zero+1..].to_vec()).is_some(){return Err(KtxError::Invalid);}
            reader.pad(n)?;
        }
        if reader.at!=meta_end{return Err(KtxError::Invalid);}
        let mut levels=Vec::with_capacity(if load_mipmaps{count}else{1});let mut consumed=0usize;
        for i in 0..count{
            let w=(width>>i).max(1);let h=(height>>i).max(1);let z=kind.depth_at(i);
            let slice_count=if kind==KtxKind::Cube{6}else{1};let per_depth=if slice_count==6{1}else{z};
            let n=reader.word()? as usize;let expected=level_size(info,w,h,per_depth,true)?;
            if n!=expected{return Err(KtxError::Invalid);}
            let total=level_size(info,w,h,z,false)?;consumed=consumed.checked_add(total).filter(|&n|n<=MAX_BYTES).ok_or(KtxError::TooLarge)?;
            let keep=i==0||load_mipmaps;let mut data=if keep{Vec::with_capacity(total)}else{Vec::new()};
            for _ in 0..slice_count{
                let raw=reader.take(n)?;
                if keep{
                    if info.compressed{data.extend_from_slice(raw);}else{
                        let row=(w as usize).checked_mul(info.bytes).ok_or(KtxError::TooLarge)?;let stride=align4(row)?;
                        for padded in raw.chunks_exact(stride){data.extend_from_slice(&padded[..row]);}
                    }
                }
                if slice_count==6{reader.pad(n)?;}
            }
            reader.pad(n.checked_mul(slice_count).ok_or(KtxError::TooLarge)?)?;
            if keep{levels.push(KtxLevel{width:w,height:h,depth:z,data});}
        }
        if reader.at!=bytes.len(){return Err(KtxError::Invalid);}
        let data=KtxData{width,height,kind,format,levels,metadata,generate_mipmaps:mips==0&&!info.compressed};data.validate()?;Ok(data)
    }
}
impl crate::Loader for KTXLoader{
    type Output=KtxData;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,crate::LoaderError>{
        KTXLoader::parse(self,bytes).map_err(|error|match error{KtxError::TooLarge=>crate::LoaderError::Limit,KtxError::Unsupported(_)=>crate::LoaderError::Unsupported{line:0},_=>crate::LoaderError::Malformed{line:0}})
    }
}
