//! Local KTX 1 container parser, original std-only implementation.
//! Reference Khronos KTX 1.0 spec:
//! https://registry.khronos.org/KTX/specs/1.0/ktxspec.v1.html
//! and pinned Three.js r188 examples/jsm/loaders/KTXLoader.js.
//! No GPU upload, external resource access, or Basis transcoding.
//! KTX2 explicit VkFormat with no outer compression or Zlib is supported below.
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

/// Original local KTX2 parser for explicit, single-plane Vulkan formats.
/// https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html
/// No Zstd, Basis, YUV, transcode, or GPU upload.
const MAGIC2:[u8;12]=[0xab,0x4b,0x54,0x58,0x20,0x32,0x30,0xbb,0x0d,0x0a,0x1a,0x0a];
impl KtxFormat {
    fn from_vk(id:u32)->Result<Self,KtxError>{
        use KtxFormat::*;
        Ok(match id{
            9=>R8,16=>Rg8,23=>Rgb8,29=>Srgb8,37=>Rgba8,43=>Srgba8,
            131=>Bc1Rgb,132=>Bc1RgbSrgb,133=>Bc1Rgba,134=>Bc1RgbaSrgb,
            135=>Bc2,136=>Bc2Srgb,137=>Bc3,138=>Bc3Srgb,139=>Bc4,141=>Bc5,
            147=>Etc2Rgb,148=>Etc2Srgb,149=>Etc2Punch,150=>Etc2PunchSrgb,151=>Etc2Rgba,152=>Etc2RgbaSrgb,153=>EacR11,155=>EacRg11,
            157..=184=>{let (block_width,block_height)=ASTC[((id-157)/2) as usize];Astc{block_width,block_height,srgb:id%2==0}}
            _=>return Err(KtxError::Unsupported("KTX2 VkFormat")),
        })
    }
    fn dfd_model(self)->u8{
        use KtxFormat::*;
        match self{
            R8|Rg8|Rgb8|Rgba8|Srgb8|Srgba8=>1,
            Bc1Rgb|Bc1RgbSrgb|Bc1Rgba|Bc1RgbaSrgb=>128,
            Bc2|Bc2Srgb=>129,Bc3|Bc3Srgb=>130,Bc4=>131,Bc5=>132,
            Etc1=>160,Etc2Rgb|Etc2Srgb|Etc2Punch|Etc2PunchSrgb|Etc2Rgba|Etc2RgbaSrgb|EacR11|EacRg11=>161,
            Astc{..}=>162,Pvrtc2Rgb|Pvrtc2Rgba|Pvrtc4Rgb|Pvrtc4Rgba=>164,
        }
    }
}
fn at_u16(bytes:&[u8],at:usize)->Result<u16,KtxError>{let b=bytes.get(at..at+2).ok_or(KtxError::Truncated)?;Ok(u16::from_le_bytes(b.try_into().map_err(|_|KtxError::Truncated)?))}
fn at_u32(bytes:&[u8],at:usize)->Result<u32,KtxError>{let b=bytes.get(at..at+4).ok_or(KtxError::Truncated)?;Ok(u32::from_le_bytes(b.try_into().map_err(|_|KtxError::Truncated)?))}
fn at_u64(bytes:&[u8],at:usize)->Result<u64,KtxError>{let b=bytes.get(at..at+8).ok_or(KtxError::Truncated)?;Ok(u64::from_le_bytes(b.try_into().map_err(|_|KtxError::Truncated)?))}
fn bounded_usize(v:u64)->Result<usize,KtxError>{usize::try_from(v).ok().filter(|&n|n<=MAX_BYTES).ok_or(KtxError::TooLarge)}
fn ktx2_dfd(bytes:&[u8],format:KtxFormat)->Result<(),KtxError>{
    let info=format.info()?;
    if bytes.len()<44||at_u32(bytes,0)? as usize!=bytes.len(){return Err(KtxError::Invalid);}
    // One Khronos basic descriptor, version 1.3. Additional models, planes,
    // qualifiers or color spaces are deliberately outside this conversion.
    let n=at_u16(bytes,10)? as usize;
    if at_u32(bytes,4)?!=0||at_u16(bytes,8)?!=2||n<40||n%16!=8||n.checked_add(4)!=Some(bytes.len()){
        return Err(KtxError::Unsupported("KTX2 DFD descriptor"));
    }
    if bytes[12]!=format.dfd_model()||bytes[13]>1||bytes[14]!=(if info.space==ColorSpace::Srgb{2}else{1})||bytes[15]!=0{
        return Err(KtxError::Unsupported("KTX2 DFD color space/model or alpha"));
    }
    if bytes[16]as u32+1!=info.block[0]||bytes[17]as u32+1!=info.block[1]||bytes[18..20]!=[0,0]||bytes[20]as usize!=info.bytes||bytes[21..28].iter().any(|&b|b!=0){
        return Err(KtxError::Invalid);
    }
    let samples=&bytes[28..];
    if !info.compressed&&samples.len()!=info.bytes*16{return Err(KtxError::Invalid);}
    for (i,sample) in samples.chunks_exact(16).enumerate(){
        let offset=at_u16(sample,0)? as usize;let length=sample[2] as usize+1;
        if offset.checked_add(length).filter(|&n|n<=info.bytes*8).is_none(){return Err(KtxError::Invalid);}
        if !info.compressed{
            let channel=if i==3{15}else{i as u8};
            if offset!=i*8||length!=8||(sample[3]&15)!=channel||(sample[3]&0xe0)!=0||
                sample[4..8]!=[0,0,0,0]||at_u32(sample,8)?!=0||at_u32(sample,12)?!=255{
                return Err(KtxError::Unsupported("KTX2 raw DFD sample layout"));
            }
        }
    }Ok(())
}
fn ktx2_metadata(bytes:&[u8])->Result<BTreeMap<String,Vec<u8>>,KtxError>{
    if bytes.len()>MAX_METADATA{return Err(KtxError::TooLarge);}
    let mut reader=Reader{bytes,at:0,little:true};let mut map=BTreeMap::new();
    while reader.at<bytes.len(){
        if map.len()>=4096{return Err(KtxError::TooLarge);}
        let n=reader.word()? as usize;let record=reader.take(n)?;
        let zero=record.iter().position(|&b|b==0).ok_or(KtxError::Invalid)?;
        let key=std::str::from_utf8(&record[..zero]).map_err(|_|KtxError::Invalid)?;
        if key.is_empty()||key.len()>4096||map.insert(key.to_owned(),record[zero+1..].to_vec()).is_some(){return Err(KtxError::Invalid);}
        reader.pad(n)?;
    }
    if let Some(swizzle)=map.get("KTXswizzle"){if swizzle.strip_suffix(&[0]).unwrap_or(swizzle)!=b"rgba"{return Err(KtxError::Unsupported("KTX2 swizzle"));}}
    Ok(map)
}
/// Parsed KTX2 source with data-format descriptor preserved verbatim.
/// The common KtxData retains mip bytes in level-index order. Orientation metadata
/// is retained rather than reorienting texels. Compressed block content is opaque
/// except for the existing BC decoder.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Ktx2Data{pub vk_format:u32,pub dfd:Vec<u8>,pub texture:KtxData,pub supercompression:Ktx2Supercompression}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Ktx2Supercompression{None,Zlib}
impl Ktx2Data{
    pub fn into_compressed_texture(self)->Result<Texture,KtxError>{self.texture.into_compressed_texture()}
    pub fn to_base_texture(&self)->Result<Texture,KtxError>{self.texture.to_base_texture()}
    pub fn to_cpu_mip_chain(&self)->Result<TextureMipChain,KtxError>{self.texture.to_cpu_mip_chain()}
}
#[derive(Clone,Copy,Debug,Default)]
pub struct KTX2Loader;
impl KTX2Loader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<Ktx2Data,KtxError>{
        if bytes.len()>MAX_BYTES{return Err(KtxError::TooLarge);}
        if bytes.get(..12)!=Some(MAGIC2.as_slice()){return Err(KtxError::Invalid);}
        if bytes.len()<80{return Err(KtxError::Truncated);}
        let vk_format=at_u32(bytes,12)?;let size=at_u32(bytes,16)?;
        let width=at_u32(bytes,20)?;let height=at_u32(bytes,24)?;let depth=at_u32(bytes,28)?;
        let layers=at_u32(bytes,32)?;let faces=at_u32(bytes,36)?;let mips=at_u32(bytes,40)?;
        let supercompression=match at_u32(bytes,44)?{0=>Ktx2Supercompression::None,3=>Ktx2Supercompression::Zlib,_=>return Err(KtxError::Unsupported("KTX2 supercompression/transcoding"))};
        let format=KtxFormat::from_vk(vk_format)?;let info=format.info()?;
        if size!=1{return Err(KtxError::Unsupported("KTX2 scalar type size"));}
        if width==0||width>MAX_DIMENSION||height>MAX_DIMENSION||depth>MAX_LAYERS||layers>MAX_LAYERS{return Err(KtxError::TooLarge);}
        if height==0{return Err(KtxError::Unsupported("KTX2 1D textures"));}
        let kind=match (depth,layers,faces){
            (0,0,1)=>KtxKind::Texture2D,(0,0,6) if width==height=>KtxKind::Cube,
            (0,l,1) if l>0=>KtxKind::Array2D{layers:l},
            (d,0,1) if d>0&&!info.compressed=>KtxKind::Volume{depth:d},
            _=>return Err(KtxError::Unsupported("KTX2 texture dimensions/faces")),
        };
        let count=mips.max(1) as usize;let full=(u32::BITS-width.max(height).max(depth).leading_zeros())as usize;
        if count>full||count>32||mips==0&&info.compressed{return Err(KtxError::Invalid);}
        let header_end=80+count*24;if header_end>bytes.len(){return Err(KtxError::Truncated);}
        let dfd_offset=at_u32(bytes,48)? as usize;let dfd_size=at_u32(bytes,52)? as usize;
        let kv_offset=at_u32(bytes,56)? as usize;let kv_size=at_u32(bytes,60)? as usize;
        if at_u64(bytes,64)?!=0||at_u64(bytes,72)?!=0{return Err(KtxError::Invalid);}
        if dfd_size>MAX_METADATA||kv_size>MAX_METADATA{return Err(KtxError::TooLarge);}
        let dfd_end=dfd_offset.checked_add(dfd_size).ok_or(KtxError::TooLarge)?;
        if dfd_offset!=header_end||dfd_end>bytes.len(){return Err(KtxError::Invalid);}
        let dfd=&bytes[dfd_offset..dfd_end];ktx2_dfd(dfd,format)?;
        let (metadata,data_start)=if kv_size==0{
            if kv_offset!=0{return Err(KtxError::Invalid);}(BTreeMap::new(),dfd_end)
        }else{
            let kv_end=kv_offset.checked_add(kv_size).ok_or(KtxError::TooLarge)?;
            if kv_offset!=dfd_end||kv_end>bytes.len(){return Err(KtxError::Invalid);}
            (ktx2_metadata(&bytes[kv_offset..kv_end])?,kv_end)
        };
        // KTX2 texels are tightly packed by layer/face/slice. The file
        // carries the smallest mip first; outer Zlib streams align to one byte.
        let gcd4=if info.bytes%4==0{4}else if info.bytes%2==0{2}else{1};let alignment=if supercompression==Ktx2Supercompression::None{info.bytes/gcd4*4}else{1};
        let mut records=Vec::with_capacity(count);let mut total=0usize;
        for i in 0..count{
            let at=80+i*24;let offset=bounded_usize(at_u64(bytes,at)?)?;let size=bounded_usize(at_u64(bytes,at+8)?)?;
            let unpacked=bounded_usize(at_u64(bytes,at+16)?)?;
            let w=(width>>i).max(1);let h=(height>>i).max(1);let z=kind.depth_at(i);
            if size==0||unpacked!=level_size(info,w,h,z,false)?||supercompression==Ktx2Supercompression::None&&size!=unpacked||offset%alignment!=0||offset<data_start{return Err(KtxError::Invalid);}
            let end=offset.checked_add(size).filter(|&v|v<=bytes.len()).ok_or(KtxError::Truncated)?;
            total=total.checked_add(unpacked).filter(|&v|v<=MAX_BYTES).ok_or(KtxError::TooLarge)?;
            records.push((offset,end,w,h,z,unpacked));
        }
        let mut end=data_start;
        for &(start,next,_,_,_,_) in records.iter().rev(){
            let padding=(alignment-end%alignment)%alignment;
            if end.checked_add(padding)!=Some(start)||bytes.get(end..start).ok_or(KtxError::Truncated)?.iter().any(|&b|b!=0){return Err(KtxError::Invalid);}
            end=next;
        }
        if end!=bytes.len(){return Err(KtxError::Invalid);}
        let mut levels=Vec::with_capacity(count);for (start,end,width,height,depth,unpacked) in records{
            let data=if supercompression==Ktx2Supercompression::Zlib{
                crate::png_decode::inflate(&bytes[start..end],unpacked).map_err(|e|if e==TextureError::TooLarge{KtxError::TooLarge}else{KtxError::Texture(e)})?
            }else{bytes[start..end].to_vec()};
            levels.push(KtxLevel{width,height,depth,data});
        }
        let texture=KtxData{width,height,kind,format,levels,metadata,generate_mipmaps:mips==0};texture.validate()?;
        Ok(Ktx2Data{vk_format,dfd:dfd.to_vec(),texture,supercompression})
    }
}
impl crate::Loader for KTX2Loader{
    type Output=Ktx2Data;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,crate::LoaderError>{
        KTX2Loader::parse(self,bytes).map_err(|error|match error{KtxError::TooLarge=>crate::LoaderError::Limit,KtxError::Unsupported(_)=>crate::LoaderError::Unsupported{line:0},_=>crate::LoaderError::Malformed{line:0}})
    }
}

/// Local static KTX2 writer for explicit unsigned-byte data textures.
/// Compared with pinned r188 KTX2Exporter.js and the Khronos KTX2 header,
/// DFD and level layout. No GPU readback, transcode, or supercompression.
#[derive(Clone,Copy,Debug,Default)]
pub struct KTX2Exporter;
impl KTX2Exporter{
    pub fn new()->Self{Self}
    /// Export a base 2D or 3D data source, with no implicit mip generation.
    /// Embedded texels are written as-is; transforms/sampler state do not
    /// become texture data. Reject ambiguous flip/premultiplication flags.
    pub fn parse(&self,texture:&Texture)->Result<Vec<u8>,KtxError>{
        if texture.flip_y||texture.premultiply_alpha{return Err(KtxError::Unsupported("KTX2 explicit raw orientation/alpha"));}
        let (image,kind)=match &texture.source.data{
            SourceData::Image(image)=>(image,KtxKind::Texture2D),
            SourceData::Volume(image)=>(image,KtxKind::Volume{depth:image.depth}),
            _=>return Err(KtxError::Unsupported("KTX2 exporter requires local 2D/3D data")),
        };
        self.parse_levels(std::slice::from_ref(image),texture.color_space,kind)
    }
    /// Export caller-provided image data directly. Depth greater than one
    /// selects a volume; use parse_levels to explicitly encode a depth-one
    /// 3D texture. Texture bytes are tightly packed and unmodified.
    pub fn parse_image(&self,image:&TextureImage,space:ColorSpace)->Result<Vec<u8>,KtxError>{
        let kind=if image.depth==1{KtxKind::Texture2D}else{KtxKind::Volume{depth:image.depth}};
        self.parse_levels(std::slice::from_ref(image),space,kind)
    }
    /// Authored mip levels in increasing level index. KTX2's file order is
    /// smallest mip first, with LCM(4,texel bytes) alignment per level.
    pub fn parse_levels(&self,levels:&[TextureImage],space:ColorSpace,kind:KtxKind)->Result<Vec<u8>,KtxError>{
        let first=levels.first().ok_or(KtxError::Invalid)?;
        if first.width==0||first.height==0||first.width>MAX_DIMENSION||first.height>MAX_DIMENSION{return Err(KtxError::TooLarge);}
        let depth=match kind{
            KtxKind::Texture2D if first.depth==1=>0,
            KtxKind::Volume{depth} if depth>0&&depth<=MAX_LAYERS&&depth==first.depth=>depth,
            _=>return Err(KtxError::Unsupported("KTX2 exporter texture kind")),
        };
        let (vk,format)=match (first.format,space){
            (PixelFormat::Red,ColorSpace::NoColorSpace|ColorSpace::LinearSrgb)=>(9u32,KtxFormat::R8),
            (PixelFormat::RedGreen,ColorSpace::NoColorSpace|ColorSpace::LinearSrgb)=>(16,KtxFormat::Rg8),
            (PixelFormat::Rgb,ColorSpace::NoColorSpace|ColorSpace::LinearSrgb)=>(23,KtxFormat::Rgb8),
            (PixelFormat::Rgb,ColorSpace::Srgb)=>(29,KtxFormat::Srgb8),
            (PixelFormat::Rgba,ColorSpace::NoColorSpace|ColorSpace::LinearSrgb)=>(37,KtxFormat::Rgba8),
            (PixelFormat::Rgba,ColorSpace::Srgb)=>(43,KtxFormat::Srgba8),
            _=>return Err(KtxError::Unsupported("KTX2 exporter raw pixel/color format")),
        };
        let info=format.info()?;let count=levels.len();
        let max=first.width.max(first.height).max(depth);
        let full=(u32::BITS-max.leading_zeros()) as usize;
        if count>full||count>32{return Err(KtxError::Invalid);}
        let mut raw=Vec::<&[u8]>::with_capacity(count);
        for (i,level) in levels.iter().enumerate(){
            level.validate()?;
            if level.format!=first.format||level.width!=(first.width>>i).max(1)||level.height!=(first.height>>i).max(1)||level.depth!=kind.depth_at(i){return Err(KtxError::Invalid);}
            let TexelData::U8(bytes)=&level.data else{return Err(KtxError::Unsupported("KTX2 exporter unsigned-byte storage only"));};
            if bytes.len()!=level_size(info,level.width,level.height,level.depth,false)?{return Err(KtxError::Invalid);}
            raw.push(bytes);
        }
        let channels=info.bytes;
        let mut dfd=Vec::with_capacity(28+16*channels);
        let block_size=(24+16*channels) as u16;
        dfd.extend(u32::from(block_size+4).to_le_bytes());
        dfd.extend(0u32.to_le_bytes()); // Khronos vendor, basic descriptor
        dfd.extend(2u16.to_le_bytes());dfd.extend(block_size.to_le_bytes());
        let srgb=space==ColorSpace::Srgb;
        dfd.extend([1,if space==ColorSpace::NoColorSpace{0}else{1},if srgb{2}else{1},0]);
        dfd.extend([0,0,0,0]); // one-texel blocks, dimension minus one
        dfd.extend([channels as u8,0,0,0,0,0,0,0]); // one plane
        for i in 0..channels{
            let channel=if i==3{15 | (if srgb{0x10}else{0})}else{i as u8};
            dfd.extend(((i*8) as u16).to_le_bytes());dfd.extend([7,channel]);
            dfd.extend([0,0,0,0]);dfd.extend(0u32.to_le_bytes());dfd.extend(255u32.to_le_bytes());
        }
        // The existing admitted basic DFD validator defines the exact
        // local format contract; constructing bytes does not bypass it.
        ktx2_dfd(&dfd,format)?;
        let writer=b"KTXwriter\0lutinrs-three\0";
        let mut kv=Vec::new();kv.extend((writer.len() as u32).to_le_bytes());kv.extend(writer);
        kv.resize(align4(kv.len())?,0);
        let dfd_offset=80usize.checked_add(count.checked_mul(24).ok_or(KtxError::TooLarge)?).ok_or(KtxError::TooLarge)?;
        let kv_offset=dfd_offset.checked_add(dfd.len()).ok_or(KtxError::TooLarge)?;
        let start=kv_offset.checked_add(kv.len()).ok_or(KtxError::TooLarge)?;
        let gcd4=if channels%4==0{4}else if channels%2==0{2}else{1};
        let alignment=channels/gcd4*4;
        let mut offsets=vec![0usize;count];let mut end=start;
        for i in (0..count).rev(){
            let pad=(alignment-end%alignment)%alignment;
            let offset=end.checked_add(pad).ok_or(KtxError::TooLarge)?;
            offsets[i]=offset;
            end=offset.checked_add(raw[i].len()).filter(|&v|v<=MAX_BYTES).ok_or(KtxError::TooLarge)?;
        }
        let mut out=Vec::new();out.try_reserve_exact(end).map_err(|_|KtxError::TooLarge)?;
        out.extend(MAGIC2);
        for value in [vk,1,first.width,first.height,depth,0,1,count as u32,0,dfd_offset as u32,dfd.len() as u32,kv_offset as u32,kv.len() as u32]{out.extend(value.to_le_bytes());}
        out.extend(0u64.to_le_bytes());out.extend(0u64.to_le_bytes()); // no SGD
        for (i,bytes) in raw.iter().enumerate(){
            out.extend((offsets[i] as u64).to_le_bytes());
            out.extend((bytes.len() as u64).to_le_bytes());out.extend((bytes.len() as u64).to_le_bytes());
        }
        out.extend(dfd);out.extend(kv);
        for i in (0..count).rev(){out.resize(offsets[i],0);out.extend_from_slice(raw[i]);}
        if out.len()!=end{return Err(KtxError::Invalid);}
        Ok(out)
    }
}
