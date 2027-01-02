//! Original local OpenEXR scanline image parser.
//! https://openexr.com/en/latest/OpenEXRFileLayout.html
//! Compared with pinned Three.js r188 EXRLoader for ZIP/RLE byte reconstruction.
//! Single-part scanline or one-level tile image, full-resolution UINT/HALF/FLOAT channels.
//! No implicit I/O, multilevel/deep data, DWA or external codecs.
use crate::{AttributeScalar,Float16,Loader,LoaderError,PixelFormat,TexelData,TextureError,TextureImage};
use std::{collections::BTreeMap,fmt};
const MAX_BYTES:usize=128*1024*1024;
const MAX_HEADER:usize=4*1024*1024;
const MAX_PIXELS:usize=4_194_304;
const MAX_SAMPLES:usize=16_777_216;
const MAX_CHANNELS:usize=32;
const MAX_CHUNKS:usize=262_144;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum ExrError{Invalid,Truncated,Limit,Unsupported(&'static str),Texture(TextureError)}
impl fmt::Display for ExrError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"EXR error: {self:?}")}}
impl std::error::Error for ExrError{}
impl From<TextureError> for ExrError{fn from(v:TextureError)->Self{Self::Texture(v)}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ExrCompression{None,Rle,Zips,Zip,Piz,Pxr24,B44,B44a}
impl ExrCompression{
    fn rows(self)->usize{match self{Self::Zip|Self::Pxr24=>16,Self::Piz|Self::B44|Self::B44a=>32,_=>1}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ExrLineOrder{IncreasingY,DecreasingY,RandomY}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ExrStorage{Scanline,Tiles{tile_width:usize,tile_height:usize,round_up:bool}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ExrWindow{pub min:[i32;2],pub max:[i32;2]}
impl ExrWindow{
    pub fn dimensions(self)->Result<[usize;2],ExrError>{
        let w=self.max[0]as i64-self.min[0]as i64+1;let h=self.max[1]as i64-self.min[1]as i64+1;
        if w<=0||h<=0{return Err(ExrError::Invalid);}
        Ok([usize::try_from(w).map_err(|_|ExrError::Limit)?,usize::try_from(h).map_err(|_|ExrError::Limit)?])
    }
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ExrAttribute{pub type_name:String,pub bytes:Vec<u8>}
#[derive(Clone,Debug,PartialEq)]
pub enum ExrChannelData{Uint(Vec<u32>),Half(Vec<u16>),Float(Vec<f32>)}
impl ExrChannelData{
    pub fn len(&self)->usize{match self{Self::Uint(v)=>v.len(),Self::Half(v)=>v.len(),Self::Float(v)=>v.len()}}
    pub fn is_empty(&self)->bool{self.len()==0}
    fn scalar_bytes(&self)->usize{match self{Self::Half(_)=>2,_=>4}}
    pub fn sample_f32(&self,i:usize)->Result<f32,ExrError>{
        let v=match self{
            Self::Uint(v)=>{let i=*v.get(i).ok_or(ExrError::Invalid)?;let v=i as f32;if v as f64!=i as f64{return Err(ExrError::Unsupported("EXR uint texture precision"));}v}
            Self::Half(v)=>Float16(*v.get(i).ok_or(ExrError::Invalid)?).decode(false)as f32,
            Self::Float(v)=>*v.get(i).ok_or(ExrError::Invalid)?,
        };
        if !v.is_finite(){return Err(ExrError::Unsupported("nonfinite EXR texture sample"));}Ok(v)
    }
    fn put(&mut self,i:usize,raw:&[u8])->Result<(),ExrError>{
        match self{
            Self::Uint(v)=>{*v.get_mut(i).ok_or(ExrError::Invalid)?=u32::from_le_bytes(raw.try_into().map_err(|_|ExrError::Truncated)?);}
            Self::Half(v)=>{*v.get_mut(i).ok_or(ExrError::Invalid)?=u16::from_le_bytes(raw.try_into().map_err(|_|ExrError::Truncated)?);}
            Self::Float(v)=>{*v.get_mut(i).ok_or(ExrError::Invalid)?=f32::from_le_bytes(raw.try_into().map_err(|_|ExrError::Truncated)?);}
        }Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct ExrChannel{pub name:String,pub perceptually_linear:bool,pub data:ExrChannelData}
#[derive(Clone,Debug,PartialEq)]
pub struct ExrImage{
    pub data_window:ExrWindow,pub display_window:ExrWindow,pub line_order:ExrLineOrder,pub compression:ExrCompression,pub storage:ExrStorage,
    pub channels:Vec<ExrChannel>,pub attributes:BTreeMap<String,ExrAttribute>,
}
impl ExrImage{
    pub fn channel(&self,name:&str)->Option<&ExrChannel>{self.channels.iter().find(|c|c.name==name)}
    /// Default ordinary RGB(A) or Y(A) projection. Data-window origin and
    /// additional named channels remain available in this original record.
    pub fn to_texture_rgba(&self)->Result<TextureImage,ExrError>{
        let names=if ["R","G","B"].iter().all(|n|self.channel(n).is_some()){["R","G","B"]}
            else if self.channel("Y").is_some(){["Y","Y","Y"]}else{return Err(ExrError::Unsupported("EXR RGB/Y channel selection"));};
        self.to_texture_channels(names,self.channel("A").map(|_|"A"))
    }
    /// Explicit r188-style ordinary channel format projection to native
    /// finite F32 data. RGB(A) -> Red/RG selects R/G. Y -> RG duplicates Y.
    /// Existing RGBA projection is retained for ordinary channels, including
    /// the native Y+A convention. The r188 luminance/chroma conversion is
    /// outside this explicit format method (raw named channels remain usable).
    pub fn to_texture_format(&self,format:PixelFormat)->Result<TextureImage,ExrError>{
        if ["Y","RY","BY"].iter().all(|n|self.channel(n).is_some()){
            return Err(ExrError::Unsupported("EXR luminance/chroma conversion"));
        }
        if format==PixelFormat::Rgba{return self.to_texture_rgba();}
        let (r,g)=if ["R","G","B"].iter().all(|n|self.channel(n).is_some()){("R","G")}
            else if self.channel("Y").is_some(){("Y","Y")}
            else{return Err(ExrError::Unsupported("EXR RGB/Y channel selection"));};
        match format{
            PixelFormat::Red=>self.to_texture_red(r),
            PixelFormat::RedGreen=>self.to_texture_rg(r,g),
            _=>Err(ExrError::Unsupported("EXR output texture format")),
        }
    }
    /// Select one actual named channel without color conversion.
    pub fn to_texture_red(&self,channel:&str)->Result<TextureImage,ExrError>{
        self.to_scalar_texture(&[channel],PixelFormat::Red)
    }
    /// Select two actual named channels (including repeated names), without
    /// synthesizing missing data or treating the second channel as alpha.
    pub fn to_texture_rg(&self,red:&str,green:&str)->Result<TextureImage,ExrError>{
        self.to_scalar_texture(&[red,green],PixelFormat::RedGreen)
    }
    fn to_scalar_texture(&self,names:&[&str],format:PixelFormat)->Result<TextureImage,ExrError>{
        let [w,h]=self.data_window.dimensions()?;
        let pixels=w.checked_mul(h).filter(|&n|n<=MAX_PIXELS).ok_or(ExrError::Limit)?;
        let channels=names.iter().map(|n|self.channel(n).map(|c|&c.data).ok_or(ExrError::Invalid)).collect::<Result<Vec<_>,_>>()?;
        if channels.len()!=format.channels()||channels.iter().any(|v|v.len()!=pixels){return Err(ExrError::Invalid);}
        let len=pixels.checked_mul(channels.len()).filter(|&n|n<=MAX_SAMPLES).ok_or(ExrError::Limit)?;
        let mut out=Vec::new();out.try_reserve_exact(len).map_err(|_|ExrError::Limit)?;
        for i in 0..pixels{for channel in &channels{out.push(channel.sample_f32(i)?);}}
        Ok(TextureImage::new(u32::try_from(w).map_err(|_|ExrError::Limit)?,u32::try_from(h).map_err(|_|ExrError::Limit)?,1,format,TexelData::F32(out))?)
    }
    /// Explicit projection of three channels and optional alpha. Output is
    /// finite RGBA F32 sample data, no display-window padding, gamut transform
    /// or alpha unpremultiplication. Original raw channels preserve all bits.
    pub fn to_texture_channels(&self,rgb:[&str;3],alpha:Option<&str>)->Result<TextureImage,ExrError>{
        let [w,h]=self.data_window.dimensions()?;
        let pixels=w.checked_mul(h).filter(|&n|n<=MAX_PIXELS).ok_or(ExrError::Limit)?;
        let r=&self.channel(rgb[0]).ok_or(ExrError::Invalid)?.data;
        let g=&self.channel(rgb[1]).ok_or(ExrError::Invalid)?.data;
        let b=&self.channel(rgb[2]).ok_or(ExrError::Invalid)?.data;
        let a=alpha.map(|n|self.channel(n).map(|c|&c.data).ok_or(ExrError::Invalid)).transpose()?;
        if [r,g,b].into_iter().chain(a).any(|v|v.len()!=pixels){return Err(ExrError::Invalid);}
        let mut out=Vec::with_capacity(pixels*4);for i in 0..pixels{
            out.extend_from_slice(&[r.sample_f32(i)?,g.sample_f32(i)?,b.sample_f32(i)?,if let Some(a)=a{a.sample_f32(i)?}else{1.0}]);
        }
        Ok(TextureImage::new(u32::try_from(w).map_err(|_|ExrError::Limit)?,u32::try_from(h).map_err(|_|ExrError::Limit)?,1,PixelFormat::Rgba,TexelData::F32(out))?)
    }
}
struct Reader<'a>{bytes:&'a[u8],at:usize}
impl<'a> Reader<'a>{
    fn take(&mut self,n:usize)->Result<&'a[u8],ExrError>{let end=self.at.checked_add(n).ok_or(ExrError::Limit)?;let out=self.bytes.get(self.at..end).ok_or(ExrError::Truncated)?;self.at=end;Ok(out)}
    fn u8(&mut self)->Result<u8,ExrError>{Ok(self.take(1)?[0])}
    fn u32(&mut self)->Result<u32,ExrError>{Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_|ExrError::Truncated)?))}
    fn u64(&mut self)->Result<u64,ExrError>{Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_|ExrError::Truncated)?))}
    fn i32(&mut self)->Result<i32,ExrError>{Ok(self.u32()?as i32)}
    fn name(&mut self,max:usize)->Result<&'a str,ExrError>{
        let rest=self.bytes.get(self.at..).ok_or(ExrError::Truncated)?;
        let len=rest.get(..rest.len().min(max+1)).ok_or(ExrError::Truncated)?.iter().position(|&v|v==0).ok_or(ExrError::Invalid)?;
        let name=std::str::from_utf8(self.take(len)?).map_err(|_|ExrError::Invalid)?;
        self.take(1)?;Ok(name)
    }
}
fn attr<'a>(map:&'a BTreeMap<String,ExrAttribute>,key:&str,ty:&str)->Result<&'a[u8],ExrError>{
    let v=map.get(key).ok_or(ExrError::Invalid)?;if v.type_name!=ty{return Err(ExrError::Invalid);}Ok(&v.bytes)
}
fn window(bytes:&[u8])->Result<ExrWindow,ExrError>{
    if bytes.len()!=16{return Err(ExrError::Invalid);}
    let mut r=Reader{bytes,at:0};let v=ExrWindow{min:[r.i32()?,r.i32()?],max:[r.i32()?,r.i32()?]};v.dimensions()?;Ok(v)
}
fn channels(bytes:&[u8],max_name:usize,pixels:usize)->Result<Vec<ExrChannel>,ExrError>{
    let mut r=Reader{bytes,at:0};let mut out=Vec::<ExrChannel>::new();
    loop{
        let name=r.name(max_name)?;if name.is_empty(){break;}
        if out.len()>=MAX_CHANNELS||pixels.checked_mul(out.len()+1).filter(|&n|n<=MAX_SAMPLES).is_none(){return Err(ExrError::Limit);}
        if out.last().is_some_and(|c|c.name.as_str()>=name){return Err(ExrError::Invalid);}
        let pixel_type=r.i32()?;let linear=r.u8()?;
        if linear>1||r.take(3)?!=[0,0,0]||r.i32()?!=1||r.i32()?!=1{return Err(ExrError::Unsupported("EXR channel layout/sampling"));}
        let data=match pixel_type{0=>ExrChannelData::Uint(vec![0;pixels]),1=>ExrChannelData::Half(vec![0;pixels]),2=>ExrChannelData::Float(vec![0.0;pixels]),_=>return Err(ExrError::Unsupported("EXR pixel type"))};
        out.push(ExrChannel{name:name.to_owned(),perceptually_linear:linear!=0,data});
    }
    if out.is_empty()||r.at!=bytes.len(){return Err(ExrError::Invalid);}Ok(out)
}
fn rle(raw:&[u8],expected:usize)->Result<Vec<u8>,ExrError>{
    let mut at=0;let mut out=Vec::with_capacity(expected);
    while at<raw.len(){
        let tag=raw[at]as i8;at+=1;
        if tag<0{
            let count=tag.unsigned_abs()as usize;let end=at.checked_add(count).ok_or(ExrError::Limit)?;
            if out.len().checked_add(count).filter(|&n|n<=expected).is_none(){return Err(ExrError::Invalid);}
            out.extend_from_slice(raw.get(at..end).ok_or(ExrError::Truncated)?);at=end;
        }else{
            let count=tag as usize+1;let end=out.len().checked_add(count).filter(|&n|n<=expected).ok_or(ExrError::Invalid)?;
            let v=*raw.get(at).ok_or(ExrError::Truncated)?;at+=1;out.resize(end,v);
        }
    }
    if out.len()!=expected{return Err(ExrError::Invalid);}Ok(out)
}
fn undo_preprocess(mut output:Vec<u8>)->Vec<u8>{
    for i in 1..output.len(){output[i]=output[i-1].wrapping_add(output[i]).wrapping_sub(128);}
    let half=output.len().div_ceil(2);let mut out=Vec::with_capacity(output.len());
    for i in 0..output.len(){out.push(output[if i%2==0{i/2}else{half+i/2}]);}out
}

// PXR24 scanline/channel-local differential byte planes.
// Reference OpenEXR v3.2.4 ImfPxr24Compressor.cpp, pinned r188 EXRLoader.
// FLOAT stores rounded upper 24 bits; HALF and UINT keep their original words.
fn decode_pxr24(raw:&[u8],channels:&[ExrChannel],width:usize,rows:usize,expected:usize)->Result<Vec<u8>,ExrError>{
    let plane_bytes=|channel:&ExrChannel|match &channel.data{ExrChannelData::Half(_)=>2,ExrChannelData::Float(_)=>3,ExrChannelData::Uint(_)=>4};
    let row=channels.iter().try_fold(0usize,|n,c|n.checked_add(width.checked_mul(plane_bytes(c))?)).ok_or(ExrError::Limit)?;
    let packed=row.checked_mul(rows).ok_or(ExrError::Limit)?;
    let unpacked=crate::png_decode::inflate(raw,packed)?;
    let mut reader=Reader{bytes:&unpacked,at:0};let mut out=Vec::with_capacity(expected);
    for _ in 0..rows{for channel in channels{
        let count=plane_bytes(channel);let bytes=reader.take(width.checked_mul(count).ok_or(ExrError::Limit)?)?;
        let mut previous=0u32;
        for x in 0..width{
            let mut difference=0u32;for k in 0..count{difference=(difference<<8)|bytes[k*width+x]as u32;}
            previous=previous.wrapping_add(difference);
            match &channel.data{
                ExrChannelData::Half(_)=>out.extend_from_slice(&(previous as u16).to_le_bytes()),
                ExrChannelData::Float(_)=>out.extend_from_slice(&(previous<<8).to_le_bytes()),
                ExrChannelData::Uint(_)=>out.extend_from_slice(&previous.to_le_bytes()),
            }
        }
    }}
    if reader.at!=unpacked.len()||out.len()!=expected{return Err(ExrError::Invalid);}Ok(out)
}


// B44/B44A ordered HALF magnitudes and 6-bit biased deltas in a 4×4
// block. Reference OpenEXR v3.2.4 ImfB44Compressor.cpp/b44ExpLogTable.cpp.
fn half_unorder(value:u16)->u16{if value&0x8000!=0{value&0x7fff}else{!value}}
fn b44_log(bits:u16)->Result<u16,ExrError>{
    let v=Float16(bits).decode(false);
    if !v.is_finite()||v<0.0{return Ok(0);}
    if v==0.0{return Ok(0xfc00);}
    Ok(Float16::encode(8.0*v.ln(),false).map_err(|_|ExrError::Invalid)?.0)
}
fn read6(bytes:&[u8],bit:&mut usize)->Result<u32,ExrError>{
    let mut n=0;for _ in 0..6{
        let byte=*bytes.get(*bit/8).ok_or(ExrError::Truncated)?;
        n=(n<<1)|((byte>>(7-*bit%8))&1)as u32;*bit+=1;
    }Ok(n)
}
fn b44_block(reader:&mut Reader<'_>,flat_allowed:bool,linear:bool)->Result<[u16;16],ExrError>{
    let head=reader.take(3)?;let first=u16::from_be_bytes([head[0],head[1]]);
    let shift=head[2]>>2;
    let mut values=[0u16;16];
    if shift>=13{
        // Canonical encoder's flat tag; noncanonical reserved tags are not
        // guessed to be valid compressed blocks.
        if !flat_allowed||head[2]!=0xfc{return Err(ExrError::Invalid);}
        values.fill(first);
    }else{
        let rest=reader.take(11)?;let mut bytes=[0u8;14];bytes[..3].copy_from_slice(head);bytes[3..].copy_from_slice(rest);
        values[0]=first;let mut bit=22usize;
        // Prediction tree first descends the left edge, then progresses
        // across columns using the preceding column's same row.
        for x in 0..4{for y in 0..4{
            if x==0&&y==0{continue;}
            let i=y*4+x;let previous=if x==0{i-4}else{i-1};
            let delta=(read6(&bytes,&mut bit)?as i32-32)*(1i32<<shift);
            values[i]=values[previous].wrapping_add(delta as u16);
        }}
        if bit!=112{return Err(ExrError::Invalid);}
    }
    for value in &mut values{
        *value=half_unorder(*value);if linear{*value=b44_log(*value)?;}
    }Ok(values)
}
fn decode_b44(raw:&[u8],channels:&[ExrChannel],width:usize,rows:usize,expected:usize,flat_allowed:bool)->Result<Vec<u8>,ExrError>{
    let stride=channels.iter().try_fold(0usize,|n,c|n.checked_add(width.checked_mul(c.data.scalar_bytes())?)).ok_or(ExrError::Limit)?;
    if stride.checked_mul(rows)!=Some(expected){return Err(ExrError::Invalid);}
    let mut out=vec![0u8;expected];let mut reader=Reader{bytes:raw,at:0};let mut channel_offset=0usize;
    for channel in channels{
        let row_bytes=width.checked_mul(channel.data.scalar_bytes()).ok_or(ExrError::Limit)?;
        if matches!(&channel.data,ExrChannelData::Half(_)){
            for by in (0..rows).step_by(4){for bx in (0..width).step_by(4){
                let block=b44_block(&mut reader,flat_allowed,channel.perceptually_linear)?;
                for dy in 0..(rows-by).min(4){for dx in 0..(width-bx).min(4){
                    let at=(by+dy)*stride+channel_offset+(bx+dx)*2;
                    out.get_mut(at..at+2).ok_or(ExrError::Invalid)?.copy_from_slice(&block[dy*4+dx].to_le_bytes());
                }}
            }}
        }else{
            // Non-HALF channels in compressed B44 chunks retain raw words,
            // but are arranged channel-major, not raw scanline order.
            for y in 0..rows{
                let dst=y*stride+channel_offset;out.get_mut(dst..dst+row_bytes).ok_or(ExrError::Invalid)?.copy_from_slice(reader.take(row_bytes)?);
            }
        }
        channel_offset=channel_offset.checked_add(row_bytes).ok_or(ExrError::Limit)?;
    }
    if reader.at!=raw.len()||channel_offset!=stride{return Err(ExrError::Invalid);}Ok(out)
}


// OpenEXR PIZ: bitmap value compaction, reversed canonical Huffman and
// hierarchical 14/16-bit integer wavelet. Original bounded implementation,
// compared to official OpenEXR v3.2.4 ImfHuf/ImfWav/ImfPizCompressor.
struct PizBits<'a>{data:&'a[u8],position:usize,limit:usize}
impl PizBits<'_>{
    fn read(&mut self,count:usize)->Result<u64,ExrError>{
        if count>58||self.position.checked_add(count).filter(|&n|n<=self.limit).is_none(){return Err(ExrError::Truncated);}
        let mut result=0u64;for _ in 0..count{
            let b=*self.data.get(self.position/8).ok_or(ExrError::Truncated)?;
            result=(result<<1)|((b>>(7-self.position%8))&1)as u64;self.position+=1;
        }Ok(result)
    }
}
fn piz_huffman(bytes:&[u8],words:usize)->Result<Vec<u16>,ExrError>{
    let mut r=Reader{bytes,at:0};
    let min=r.u32()?as usize;let repeat=r.u32()?as usize;let table_size=r.u32()?as usize;let n_bits=r.u32()?as usize;
    if r.u32()?!=0||min>repeat||repeat>65536||table_size==0||n_bits==0{return Err(ExrError::Invalid);}
    let table=r.take(table_size)?;let coded=r.take(n_bits.div_ceil(8))?;
    if r.at!=bytes.len(){return Err(ExrError::Invalid);}
    let mut bits=PizBits{data:table,position:0,limit:table.len().checked_mul(8).ok_or(ExrError::Limit)?};
    let symbols=repeat-min+1;let mut lengths=Vec::with_capacity(symbols);
    while lengths.len()<symbols{
        let value=bits.read(6)?as usize;
        if value<=58{lengths.push(value);}
        else{
            let run=if value==63{bits.read(8)?as usize+6}else{value-59+2};
            let end=lengths.len().checked_add(run).filter(|&n|n<=symbols).ok_or(ExrError::Invalid)?;lengths.resize(end,0);
        }
    }
    if bits.position.div_ceil(8)!=table_size||lengths.last()==Some(&0){return Err(ExrError::Invalid);}
    if bits.read(bits.limit-bits.position)?!=0{return Err(ExrError::Invalid);}
    let mut ordered:Vec<Vec<u32>>=(0..59).map(|_|Vec::new()).collect();
    for (i,&length) in lengths.iter().enumerate(){if length!=0{ordered[length].push((i+min)as u32);}}
    // PIZ assigns canonical intervals longest-first, unlike conventional
    // ascending-length JPEG. Verify their prefix regions do not overlap.
    let mut first=[0u64;59];let mut code=0u64;let mut ranges=Vec::new();
    for length in (1..=58).rev(){
        first[length]=code;let count=ordered[length].len()as u64;
        let end=code.checked_add(count).ok_or(ExrError::Invalid)?;
        if end>1u64<<length{return Err(ExrError::Invalid);}
        if count>0{ranges.push((code<<(58-length),end<<(58-length)));}
        code=end>>1;
    }
    ranges.sort_unstable();if ranges.windows(2).any(|v|v[0].1>v[1].0){return Err(ExrError::Invalid);}
    let mut data=PizBits{data:coded,position:0,limit:n_bits};let mut out=Vec::<u16>::with_capacity(words);
    while data.position<n_bits{
        let mut c=0u64;let mut symbol=None;
        for length in 1..=58{
            c=(c<<1)|data.read(1)?;
            if c>=first[length]{
                let i=c-first[length];if i<ordered[length].len()as u64{symbol=Some(ordered[length][i as usize]);break;}
            }
        }
        let symbol=symbol.ok_or(ExrError::Invalid)?;
        if symbol==repeat as u32{
            let count=data.read(8)?as usize;let last=*out.last().ok_or(ExrError::Invalid)?;
            if count==0||out.len().checked_add(count).filter(|&n|n<=words).is_none(){return Err(ExrError::Invalid);}
            out.resize(out.len()+count,last);
        }else{
            if symbol>65535||out.len()>=words{return Err(ExrError::Invalid);}out.push(symbol as u16);
        }
    }
    if out.len()!=words{return Err(ExrError::Invalid);}
    let mut pad=PizBits{data:coded,position:n_bits,limit:coded.len()*8};
    if pad.read(pad.limit-pad.position)?!=0{return Err(ExrError::Invalid);}
    Ok(out)
}
fn piz_pair(low:u16,high:u16,small:bool)->(u16,u16){
    if small{
        let l=low as i16 as i32;let h=high as i16 as i32;
        let a=l+(h&1)+(h>>1);(a as u16,(a-h)as u16)
    }else{
        let b=low.wrapping_sub(high>>1);let a=high.wrapping_add(b).wrapping_sub(0x8000);(a,b)
    }
}
fn piz_wavelet(plane:&mut[u16],width:usize,height:usize,words_per_pixel:usize,word:usize,small:bool)->Result<(),ExrError>{
    if width==0||height==0||word>=words_per_pixel||width.checked_mul(height).and_then(|n|n.checked_mul(words_per_pixel))!=Some(plane.len()){return Err(ExrError::Invalid);}
    let min=width.min(height);let mut span=1usize;
    while span<=min/2{span*=2;}
    let index=|x:usize,y:usize|(y*width+x)*words_per_pixel+word;
    while span>=2{
        let half=span/2;let full_cols=width/span;let full_rows=height/span;
        // Reconstruct 2D blocks at this dyadic scale, followed by the
        // unmatched one-dimensional row and column at the right/bottom edge.
        for row in 0..full_rows{
            let y=row*span;
            for col in 0..full_cols{
                let x=col*span;let a=index(x,y);let b=index(x+half,y);let c=index(x,y+half);let d=index(x+half,y+half);
                let (l0,l1)=piz_pair(plane[a],plane[c],small);let (r0,r1)=piz_pair(plane[b],plane[d],small);
                let (v0,v1)=piz_pair(l0,r0,small);let (v2,v3)=piz_pair(l1,r1,small);
                plane[a]=v0;plane[b]=v1;plane[c]=v2;plane[d]=v3;
            }
            if width%span>=half{
                let x=full_cols*span;let a=index(x,y);let b=index(x,y+half);
                let (v0,v1)=piz_pair(plane[a],plane[b],small);plane[a]=v0;plane[b]=v1;
            }
        }
        if height%span>=half{
            let y=full_rows*span;
            for col in 0..full_cols{
                let x=col*span;let a=index(x,y);let b=index(x+half,y);
                let (v0,v1)=piz_pair(plane[a],plane[b],small);plane[a]=v0;plane[b]=v1;
            }
        }
        span=half;
    }Ok(())
}
fn decode_piz(raw:&[u8],channels:&[ExrChannel],width:usize,rows:usize,expected:usize)->Result<Vec<u8>,ExrError>{
    if expected%2!=0{return Err(ExrError::Invalid);}
    let mut reader=Reader{bytes:raw,at:0};
    fn word(r:&mut Reader<'_>)->Result<u16,ExrError>{Ok(u16::from_le_bytes(r.take(2)?.try_into().map_err(|_|ExrError::Truncated)?))}
    let min=word(&mut reader)?as usize;let max=word(&mut reader)?as usize;
    if min>=8192||max>=8192{return Err(ExrError::Invalid);}
    let mut bitmap=[0u8;8192];
    if min<=max{bitmap[min..=max].copy_from_slice(reader.take(max-min+1)?);}
    if bitmap[0]&1!=0{return Err(ExrError::Invalid);}
    let mut lut=Vec::<u16>::new();lut.push(0);
    for i in 1..65536{if bitmap[i/8]&(1<<(i%8))!=0{lut.push(i as u16);}}
    let length=reader.u32()?as usize;let compressed=reader.take(length)?;
    if reader.at!=raw.len(){return Err(ExrError::Invalid);}
    let mut values=piz_huffman(compressed,expected/2)?;
    let small=lut.len()-1<(1<<14);let mut offsets=Vec::with_capacity(channels.len());let mut at=0usize;
    for channel in channels{
        let words=channel.data.scalar_bytes()/2;let count=width.checked_mul(rows).and_then(|n|n.checked_mul(words)).ok_or(ExrError::Limit)?;
        let end=at.checked_add(count).ok_or(ExrError::Limit)?;let plane=values.get_mut(at..end).ok_or(ExrError::Invalid)?;
        for word in 0..words{piz_wavelet(plane,width,rows,words,word,small)?;}
        for v in plane{*v=*lut.get(*v as usize).ok_or(ExrError::Invalid)?;}
        offsets.push((at,width*words));at=end;
    }
    if at!=values.len(){return Err(ExrError::Invalid);}
    let mut out=Vec::with_capacity(expected);
    for y in 0..rows{for &(offset,stride) in &offsets{
        let start=offset+y*stride;for &word in &values[start..start+stride]{out.extend_from_slice(&word.to_le_bytes());}
    }}
    if out.len()!=expected{return Err(ExrError::Invalid);}Ok(out)
}

#[derive(Clone,Copy,Debug,Default)]
pub struct EXRLoader;
impl EXRLoader{
    pub fn new()->Self{Self}
    /// Decode the existing raw-channel subset, then project its ordinary
    /// RGB/Y channels to the requested native format without host/GPU data.
    pub fn parse_texture_format(&self,bytes:&[u8],format:PixelFormat)->Result<TextureImage,ExrError>{
        self.parse(bytes)?.to_texture_format(format)
    }
    pub fn parse(&self,bytes:&[u8])->Result<ExrImage,ExrError>{
        if bytes.len()>MAX_BYTES{return Err(ExrError::Limit);}
        let mut reader=Reader{bytes,at:0};if reader.u32()?!=20000630{return Err(ExrError::Invalid);}
        let version=reader.u32()?;
        if version&0xff!=2||version&!0x6ff!=0{return Err(ExrError::Unsupported("EXR version/deep/multipart flags"));}
        let tiled=version&0x200!=0;
        let max_name=if version&0x400!=0{255}else{31};
        let mut attributes=BTreeMap::new();
        loop{
            let name=reader.name(max_name)?;if name.is_empty(){break;}
            if attributes.len()>=1024{return Err(ExrError::Limit);}
            let ty=reader.name(max_name)?;if ty.is_empty(){return Err(ExrError::Invalid);}
            let size=reader.u32()?as usize;
            if reader.at.checked_add(size).filter(|&n|n<=MAX_HEADER).is_none(){return Err(ExrError::Limit);}
            let value=reader.take(size)?.to_vec();
            if attributes.insert(name.to_owned(),ExrAttribute{type_name:ty.to_owned(),bytes:value}).is_some(){return Err(ExrError::Invalid);}
        }
        if reader.at>MAX_HEADER{return Err(ExrError::Limit);}
        let data_window=window(attr(&attributes,"dataWindow","box2i")?)?;let display_window=window(attr(&attributes,"displayWindow","box2i")?)?;
        let [width,height]=data_window.dimensions()?;
        let pixels=width.checked_mul(height).filter(|&n|n<=MAX_PIXELS&&width<=8192&&height<=8192).ok_or(ExrError::Limit)?;
        let compression=match attr(&attributes,"compression","compression")?{[0]=>ExrCompression::None,[1]=>ExrCompression::Rle,[2]=>ExrCompression::Zips,[3]=>ExrCompression::Zip,[4]=>ExrCompression::Piz,[5]=>ExrCompression::Pxr24,[6]=>ExrCompression::B44,[7]=>ExrCompression::B44a,_=>return Err(ExrError::Unsupported("EXR compression"))};
        let line_order=match attr(&attributes,"lineOrder","lineOrder")?{[0]=>ExrLineOrder::IncreasingY,[1]=>ExrLineOrder::DecreasingY,[2] if tiled=>ExrLineOrder::RandomY,_=>return Err(ExrError::Unsupported("EXR line order"))};
        for key in ["pixelAspectRatio","screenWindowWidth"]{
            let b=attr(&attributes,key,"float")?;let v=f32::from_le_bytes(b.try_into().map_err(|_|ExrError::Invalid)?);
            if !v.is_finite()||v<=0.0{return Err(ExrError::Invalid);}
        }
        let center=attr(&attributes,"screenWindowCenter","v2f")?;
        if center.len()!=8||center.chunks_exact(4).any(|v|!f32::from_le_bytes(v.try_into().unwrap_or([0;4])).is_finite()){return Err(ExrError::Invalid);}
        if let Some(ty)=attributes.get("type"){
            let expected=if tiled{b"tiledimage".as_slice()}else{b"scanlineimage".as_slice()};
            if ty.type_name!="string"||ty.bytes.as_slice()!=expected{return Err(ExrError::Unsupported("EXR part type"));}
        }
        let storage=if tiled{
            let tile=attr(&attributes,"tiles","tiledesc")?;if tile.len()!=9{return Err(ExrError::Invalid);}
            let mut r=Reader{bytes:tile,at:0};let w=r.u32()?as usize;let h=r.u32()?as usize;let mode=r.u8()?;
            if w==0||h==0||w>8192||h>8192{return Err(ExrError::Limit);}
            if mode!=0&&mode!=0x10{return Err(ExrError::Unsupported("EXR mipmap/ripmap tile levels"));}
            ExrStorage::Tiles{tile_width:w,tile_height:h,round_up:mode==0x10}
        }else{ExrStorage::Scanline};
        let mut channels=channels(attr(&attributes,"channels","chlist")?,max_name,pixels)?;
        let rows=compression.rows();
        let chunks=match storage{
            ExrStorage::Scanline=>height.div_ceil(rows),
            ExrStorage::Tiles{tile_width,tile_height,..}=>width.div_ceil(tile_width).checked_mul(height.div_ceil(tile_height)).ok_or(ExrError::Limit)?,
        };
        if chunks>MAX_CHUNKS{return Err(ExrError::Limit);}
        if let Some(c)=attributes.get("chunkCount"){if c.type_name!="int"||c.bytes.len()!=4||i32::from_le_bytes(c.bytes.as_slice().try_into().map_err(|_|ExrError::Invalid)?)!=chunks as i32{return Err(ExrError::Invalid);}}
        let mut offsets=Vec::with_capacity(chunks);for _ in 0..chunks{offsets.push(usize::try_from(reader.u64()?).map_err(|_|ExrError::Limit)?);}
        let header_end=reader.at;let bytes_per_pixel=channels.iter().map(|c|c.data.scalar_bytes()).sum::<usize>();
        let mut spans=Vec::with_capacity(chunks);
        for (i,&offset) in offsets.iter().enumerate(){
            if offset<header_end||offset>=bytes.len(){return Err(ExrError::Invalid);}
            let mut chunk=Reader{bytes,at:offset};
            let (x0,y0,chunk_width,line_count)=match storage{
                ExrStorage::Scanline=>{
                    let y=chunk.i32()?;let expected_y=data_window.min[1]as i64+(i*rows)as i64;
                    if y as i64!=expected_y{return Err(ExrError::Invalid);}
                    if i>0&&(match line_order{ExrLineOrder::IncreasingY=>offset<=offsets[i-1],ExrLineOrder::DecreasingY=>offset>=offsets[i-1],ExrLineOrder::RandomY=>true}){return Err(ExrError::Invalid);}
                    (0,i*rows,width,(height-i*rows).min(rows))
                }
                ExrStorage::Tiles{tile_width,tile_height,..}=>{
                    let tx=chunk.i32()?;let ty=chunk.i32()?;let lx=chunk.i32()?;let ly=chunk.i32()?;
                    let cols=width.div_ceil(tile_width);let x=i%cols;let y=i/cols;
                    if tx!=x as i32||ty!=y as i32||lx!=0||ly!=0{return Err(ExrError::Invalid);}
                    let x0=x*tile_width;let y0=y*tile_height;
                    (x0,y0,(width-x0).min(tile_width),(height-y0).min(tile_height))
                }
            };
            let size=chunk.i32()?;if size<=0{return Err(ExrError::Invalid);}
            let size=size as usize;let expected=chunk_width.checked_mul(line_count).and_then(|n|n.checked_mul(bytes_per_pixel)).ok_or(ExrError::Limit)?;
            if size>expected||compression==ExrCompression::None&&size!=expected{return Err(ExrError::Invalid);}
            let raw=chunk.take(size)?;spans.push((offset,chunk.at));
            let unpacked;let data=if size==expected{raw}else{
                unpacked=match compression{
                    ExrCompression::Rle=>undo_preprocess(rle(raw,expected)?),
                    ExrCompression::Zip|ExrCompression::Zips=>undo_preprocess(crate::png_decode::inflate(raw,expected)?),
                    ExrCompression::Piz=>decode_piz(raw,&channels,chunk_width,line_count,expected)?,
                    ExrCompression::Pxr24=>decode_pxr24(raw,&channels,chunk_width,line_count,expected)?,
                    ExrCompression::B44|ExrCompression::B44a=>decode_b44(raw,&channels,chunk_width,line_count,expected,compression==ExrCompression::B44a)?,
                    ExrCompression::None=>return Err(ExrError::Invalid),
                };
                &unpacked[..]
            };
            let mut scan=Reader{bytes:data,at:0};
            for j in 0..line_count{let dst=(y0+j)*width+x0;
                for channel in &mut channels{
                    let size=channel.data.scalar_bytes();let src=scan.take(chunk_width*size)?;
                    for (x,v) in src.chunks_exact(size).enumerate(){channel.data.put(dst+x,v)?;}
                }
            }
            if scan.at!=data.len(){return Err(ExrError::Invalid);}
        }
        spans.sort_unstable();let mut end=header_end;
        for (start,next) in spans{if start!=end{return Err(ExrError::Invalid);}end=next;}
        if end!=bytes.len(){return Err(ExrError::Invalid);}
        Ok(ExrImage{data_window,display_window,line_order,compression,storage,channels,attributes})
    }
}
impl Loader for EXRLoader{
    type Output=ExrImage;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{EXRLoader::parse(self,bytes).map_err(|e|match e{ExrError::Limit|ExrError::Texture(TextureError::TooLarge)=>LoaderError::Limit,ExrError::Unsupported(_)=>LoaderError::Unsupported{line:0},_=>LoaderError::Malformed{line:0}})}
}
pub fn decode_exr_texture(bytes:&[u8])->Result<TextureImage,ExrError>{EXRLoader::new().parse(bytes)?.to_texture_rgba()}
