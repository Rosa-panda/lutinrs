//! Bounded local Radiance RGBE (.hdr) decoding. Source contract comparison:
//! Three.js r188 examples/jsm/loaders/HDRLoader.js; Radiance RGBE scanline format.
//! No external decoder, implicit path/URI access, or renderer dependency.
use crate::{ColorSpace,Loader,LoaderError,PixelFormat,Source,SourceData,TexelData,Texture,TextureFilter,TextureImage,TextureMapping,Wrapping};

const MAX_PIXELS:usize=8_388_608;
const MAX_BYTES:usize=256*1024*1024;
const MAX_HEADER:usize=64*1024;
#[derive(Clone,Copy,Debug,Default)]
pub struct HDRLoader;
pub type RGBELoader=HDRLoader;
#[derive(Clone,Copy)]
struct Axis{axis:u8,positive:bool,count:usize}
impl Axis{
    fn parse(token:&str,count:&str)->Result<Self,LoaderError>{
        let bytes=token.as_bytes();if bytes.len()!=2||!matches!(bytes[0],b'+'|b'-')||!matches!(bytes[1],b'X'|b'Y'){return Err(LoaderError::Malformed{line:0});}
        let count=count.parse::<usize>().map_err(|_|LoaderError::Malformed{line:0})?;
        if count==0||count>MAX_PIXELS{return Err(LoaderError::Limit);}
        Ok(Self{axis:bytes[1],positive:bytes[0]==b'+',count})
    }
    fn coordinate(self,i:usize)->usize{
        // Canonical image row 0 is top and column 0 is left.
        if self.axis==b'X'&&self.positive||self.axis==b'Y'&&!self.positive{i}else{self.count-1-i}
    }
}
fn line<'a>(bytes:&'a[u8],at:&mut usize)->Result<&'a str,LoaderError>{
    let start=*at;
    if start>=bytes.len()||start>=MAX_HEADER{return Err(LoaderError::Malformed{line:0});}
    let tail=&bytes[start..bytes.len().min(MAX_HEADER)];
    let n=tail.iter().position(|&v|v==b'\n').ok_or(LoaderError::Malformed{line:0})?;
    if n>4096{return Err(LoaderError::Limit);}
    *at=start+n+1;
    let raw=&tail[..n];let raw=raw.strip_suffix(b"\r").unwrap_or(raw);
    std::str::from_utf8(raw).map_err(|_|LoaderError::InvalidUtf8)
}
fn take<'a>(bytes:&'a[u8],at:&mut usize,n:usize)->Result<&'a[u8],LoaderError>{
    let end=at.checked_add(n).ok_or(LoaderError::Limit)?;let v=bytes.get(*at..end).ok_or(LoaderError::Malformed{line:0})?;*at=end;Ok(v)
}
fn is_scanline_header(bytes:&[u8],at:usize,width:usize)->bool{
    if !(8..=32767).contains(&width){return false;}
    bytes.get(at..at+4).is_some_and(|h|h[0]==2&&h[1]==2&&h[2]&128==0&&((h[2]as usize)<<8|h[3]as usize)==width)
}
fn decode_scanline(bytes:&[u8],at:&mut usize,width:usize,row:&mut [[u8;4]])->Result<(),LoaderError>{
    if !is_scanline_header(bytes,*at,width){return Err(LoaderError::Malformed{line:0});}let _=take(bytes,at,4)?;
    for channel in 0..4{
        let mut x=0usize;
        while x<width{
            let code=take(bytes,at,1)?[0];
            if code==0{return Err(LoaderError::Malformed{line:0});}
            if code>128{
                let count=(code-128)as usize;let value=take(bytes,at,1)?[0];
                let end=x.checked_add(count).filter(|&v|v<=width).ok_or(LoaderError::Malformed{line:0})?;
                for p in &mut row[x..end]{p[channel]=value;}x=end;
            }else{
                let count=code as usize;let end=x.checked_add(count).filter(|&v|v<=width).ok_or(LoaderError::Malformed{line:0})?;
                let values=take(bytes,at,count)?;for(p,&value)in row[x..end].iter_mut().zip(values){p[channel]=value;}x=end;
            }
        }
    }Ok(())
}
fn rgba(v:[u8;4])->[f32;4]{
    if v[3]==0{return [0.0,0.0,0.0,1.0];}
    let scale=2.0f32.powi(i32::from(v[3])-136);
    [f32::from(v[0])*scale,f32::from(v[1])*scale,f32::from(v[2])*scale,1.0]
}
impl HDRLoader{
    pub fn new()->Self{Self}
    /// Decode into canonical top-left RGB radiance + alpha one, linear sRGB.
    /// Both scanline axis orders and signs are accepted. Supports modern
    /// component-plane RLE and legacy RGBE runs. Header exposure/gamma
    /// metadata is not applied to the radiance, matching the raw RGBE model.
    pub fn parse(&self,bytes:&[u8])->Result<TextureImage,LoaderError>{
        if bytes.len()>MAX_BYTES{return Err(LoaderError::Limit);}
        let mut at=0usize;
        let magic=line(bytes,&mut at)?;
        if !magic.starts_with("#?"){return Err(LoaderError::Malformed{line:1});}
        let mut format=false;
        loop{
            let h=line(bytes,&mut at)?;
            if h.is_empty(){break;}
            if let Some(value)=h.strip_prefix("FORMAT="){
                if format||value.trim()!="32-bit_rle_rgbe"{return Err(LoaderError::Unsupported{line:0});}format=true;
            }
        }
        if !format{return Err(LoaderError::Malformed{line:0});}
        let resolution=line(bytes,&mut at)?;
        let fields=resolution.split_whitespace().collect::<Vec<_>>();
        if fields.len()!=4{return Err(LoaderError::Malformed{line:0});}
        let major=Axis::parse(fields[0],fields[1])?;let minor=Axis::parse(fields[2],fields[3])?;
        if major.axis==minor.axis{return Err(LoaderError::Malformed{line:0});}
        let(width,height)=if major.axis==b'Y'{(minor.count,major.count)}else{(major.count,minor.count)};
        let count=width.checked_mul(height).filter(|&n|n<=MAX_PIXELS).ok_or(LoaderError::Limit)?;
        let mut data=vec![0.0f32;count*4];
        let mut store=|index:usize,pixel:[u8;4]|{
            let a=major.coordinate(index/minor.count);let b=minor.coordinate(index%minor.count);
            let(x,y)=if major.axis==b'Y'{(b,a)}else{(a,b)};
            let i=(y*width+x)*4;data[i..i+4].copy_from_slice(&rgba(pixel));
        };
        if is_scanline_header(bytes,at,minor.count){
            let mut row=vec![[0u8;4];minor.count];
            for major_index in 0..major.count{
                decode_scanline(bytes,&mut at,minor.count,&mut row)?;
                for(i,&p)in row.iter().enumerate(){store(major_index*minor.count+i,p);}
            }
        }else{
            // Legacy RGBE: a (1,1,1,n) marker repeats the previous pixel;
            // successive markers add higher-order bytes to the run length.
            let mut prev=None;let mut shift=0u32;let mut index=0usize;let mut markers=0usize;
            while index<count{
                let p:[u8;4]=take(bytes,&mut at,4)?.try_into().map_err(|_|LoaderError::Malformed{line:0})?;
                if p[0..3]==[1,1,1]{
                    let value=prev.ok_or(LoaderError::Malformed{line:0})?;
                    let n=(p[3]as usize).checked_shl(shift).ok_or(LoaderError::Limit)?;
                    let end=index.checked_add(n).filter(|&v|v<=count).ok_or(LoaderError::Malformed{line:0})?;
                    for i in index..end{store(i,value);}index=end;
                    shift=shift.checked_add(8).ok_or(LoaderError::Limit)?;markers+=1;if markers>4{return Err(LoaderError::Limit);}
                }else{
                    store(index,p);index+=1;prev=Some(p);shift=0;markers=0;
                }
            }
        }
        // Radiance has no trailing pixel payload in this subset.
        if at!=bytes.len(){return Err(LoaderError::Malformed{line:0});}
        TextureImage::new(width as u32,height as u32,1,PixelFormat::Rgba,TexelData::F32(data)).map_err(|_|LoaderError::Malformed{line:0})
    }
    pub fn parse_texture(&self,bytes:&[u8])->Result<Texture,LoaderError>{
        let mut texture=Texture::new(Source::new(SourceData::Image(self.parse(bytes)?)));
        texture.color_space=ColorSpace::LinearSrgb;texture.flip_y=true;
        texture.mag_filter=TextureFilter::Linear;texture.min_filter=TextureFilter::Linear;texture.generate_mipmaps=false;
        Ok(texture)
    }
    pub fn parse_environment(&self,bytes:&[u8])->Result<Texture,LoaderError>{
        let mut texture=self.parse_texture(bytes)?;texture.mapping=TextureMapping::EquirectangularReflection;
        texture.wrap_s=Wrapping::Repeat;Ok(texture)
    }
}
impl Loader for HDRLoader{type Output=TextureImage;fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{HDRLoader::parse(self,bytes)}}
