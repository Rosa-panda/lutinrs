//! Local-buffer TGA decoding, independent of browser and GPU.
//! References (original implementation): Truevision TGA File Format
//! Specification v2.0, January 1991, fields 1-8, 21-24, 28-32 and RLE section
//! https://raw.githubusercontent.com/DEAKSoftware/Truevision-TGA/master/truevision-tga.pdf
//! Three.js r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391
//! examples/jsm/loaders/TGALoader.js (public image type/orientation contract).
use crate::{ColorSpace,Loader,LoaderError,PixelFormat,Source,SourceData,TexelData,Texture,TextureError,TextureImage};
use std::fmt;

const MAX_PIXELS:usize=16_777_216;
const MAX_INPUT_BYTES:usize=128*1024*1024;
const MAX_DEVELOPER_TAGS:usize=4096;
const HEADER_BYTES:usize=18;
const FOOTER_BYTES:usize=26;
const FOOTER_SIGNATURE:&[u8]=b"TRUEVISION-XFILE.\0";

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum TgaError{Malformed,Truncated,TrailingData,Limit,Unsupported(&'static str),Texture(TextureError)}
impl fmt::Display for TgaError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"TGA error: {self:?}")}}
impl std::error::Error for TgaError{}
impl From<TextureError> for TgaError{fn from(e:TextureError)->Self{Self::Texture(e)}}
fn bytes_at(bytes:&[u8],start:usize,len:usize)->Result<&[u8],TgaError>{
    let end=start.checked_add(len).ok_or(TgaError::Limit)?;
    bytes.get(start..end).ok_or(TgaError::Truncated)
}
fn word(bytes:&[u8],start:usize)->Result<usize,TgaError>{
    let a=bytes_at(bytes,start,2)?;
    Ok(u16::from_le_bytes([a[0],a[1]]) as usize)
}
fn dword(bytes:&[u8],start:usize)->Result<usize,TgaError>{
    let a=bytes_at(bytes,start,4)?;
    usize::try_from(u32::from_le_bytes([a[0],a[1],a[2],a[3]])).map_err(|_|TgaError::Limit)
}
struct Cursor<'a>{bytes:&'a[u8],at:usize}
impl<'a> Cursor<'a>{
    fn take(&mut self,count:usize)->Result<&'a[u8],TgaError>{
        let bytes=bytes_at(self.bytes,self.at,count)?;
        self.at=self.at.checked_add(count).ok_or(TgaError::Limit)?;Ok(bytes)
    }
    fn byte(&mut self)->Result<u8,TgaError>{Ok(self.take(1)?[0])}
}
enum Pixels<'a>{
    Grey, Bgr, Bgra{alpha:bool},
    ColorMap{first:usize,len:usize,index_bytes:usize,palette:&'a[u8]},
}
impl Pixels<'_>{
    fn size(&self)->usize{match self{Self::Grey=>1,Self::Bgr=>3,Self::Bgra{..}=>4,Self::ColorMap{index_bytes,..}=>*index_bytes}}
    fn decode(&self,p:&[u8])->Result<[u8;4],TgaError>{
        Ok(match self{
            Self::Grey=>[p[0],p[0],p[0],255],
            Self::Bgr=>[p[2],p[1],p[0],255],
            Self::Bgra{alpha}=>[p[2],p[1],p[0],if *alpha{p[3]}else{255}],
            Self::ColorMap{first,len,index_bytes,palette}=>{
                let i=if *index_bytes==1{p[0] as usize}else{u16::from_le_bytes([p[0],p[1]]) as usize};
                let i=i.checked_sub(*first).filter(|&j|j<*len).ok_or(TgaError::Malformed)?;
                let at=i*3;[palette[at+2],palette[at+1],palette[at],255]
            }
        })
    }
}
struct FooterInfo{data_end:usize,attribute_type:Option<u8>}
/// Find the first metadata byte so a truncated pixel stream cannot read from
/// the TGA 2.0 extension, developer entries or footer. Only metadata offsets
/// and sizes are checked; author/gamma/correction data are not interpreted.
fn footer_info(bytes:&[u8],pixel_start:usize,height:usize,pixel_size:usize)->Result<FooterInfo,TgaError>{
    if bytes.len()<FOOTER_BYTES||!bytes.ends_with(FOOTER_SIGNATURE){
        return Ok(FooterInfo{data_end:bytes.len(),attribute_type:None})
    }
    let footer=bytes.len()-FOOTER_BYTES;
    if footer<pixel_start{return Err(TgaError::Truncated)}
    let mut end=footer;
    let extension=dword(bytes,footer)?;
    let developer=dword(bytes,footer+4)?;
    let mut attribute_type=None;
    // All referenced metadata must lie after the header/ID/palette and before
    // the footer. Track its earliest byte; the decoder never uses metadata as pixels.
    let mut bound=|offset:usize,len:usize|->Result<(),TgaError>{
        if offset<pixel_start{return Err(TgaError::Malformed)}
        if offset.checked_add(len).filter(|&n|n<=footer).is_none(){return Err(TgaError::Truncated)}
        end=end.min(offset);Ok(())
    };
    if extension!=0{
        bound(extension,2)?;
        let size=word(bytes,extension)?;
        if size<495{return Err(TgaError::Unsupported("TGA extension layout"))}
        bound(extension,size)?;
        let attr=bytes[extension+494];
        if attr>4{return Err(TgaError::Unsupported("TGA attribute type"))}
        if attr==4{return Err(TgaError::Unsupported("premultiplied TGA alpha"))}
        attribute_type=Some(attr);
        let correction=dword(bytes,extension+482)?;
        if correction!=0{bound(correction,2048)?;}
        let thumbnail=dword(bytes,extension+486)?;
        if thumbnail!=0{
            bound(thumbnail,2)?;
            let w=bytes[thumbnail] as usize;let h=bytes[thumbnail+1] as usize;
            let count=w.checked_mul(h).and_then(|n|n.checked_mul(pixel_size)).and_then(|n|n.checked_add(2)).ok_or(TgaError::Limit)?;
            bound(thumbnail,count)?;
        }
        let scan_lines=dword(bytes,extension+490)?;
        if scan_lines!=0{bound(scan_lines,height.checked_mul(4).ok_or(TgaError::Limit)?)?;}
    }
    if developer!=0{
        bound(developer,2)?;
        let entries=word(bytes,developer)?;
        if entries>MAX_DEVELOPER_TAGS{return Err(TgaError::Limit)}
        let size=entries.checked_mul(10).and_then(|n|n.checked_add(2)).ok_or(TgaError::Limit)?;
        bound(developer,size)?;
        for i in 0..entries{
            let at=developer+2+i*10;
            let offset=dword(bytes,at+2)?;let len=dword(bytes,at+6)?;
            if len!=0{bound(offset,len)?;}
        }
    }
    Ok(FooterInfo{data_end:end,attribute_type})
}

/// Decode one TGA 1.0/2.0 image to top-left, row-major RGBA8 storage.
///
/// Supported: 24/32-bit truecolor (types 2/10), 8-bit grayscale (3/11),
/// and 8/16-bit indices into 24-bit BGR palettes (1/9), raw or RLE.
/// All four descriptor origins are normalized. 32-bit truecolor accepts
/// either 8 declared alpha bits (retained) or no alpha bits (opaque).
/// TGA 2.0 alpha types 0/1 ignore alpha, 2/3 retain declared alpha.
/// Premultiplied alpha, interleaving, 16-bit truecolor, other palette layouts,
/// and non-pixel payload gaps are unsupported. The image ID is skipped,
/// display placement and color correction/gamma metadata are not applied.
/// RLE packets are decoded as a sequential stream (cross-row packets allowed
/// for compatibility), but may never exceed the declared total pixel count.
#[derive(Clone,Copy,Debug,Default)]
pub struct TGALoader;
impl TGALoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<TextureImage,TgaError>{
        if bytes.len()>MAX_INPUT_BYTES{return Err(TgaError::Limit)}
        let header=bytes_at(bytes,0,HEADER_BYTES)?;
        let id_len=header[0] as usize;
        let palette_type=header[1];
        let image_type=header[2];
        let palette_first=word(header,3)?;
        let palette_len=word(header,5)?;
        let palette_bits=header[7];
        let width=word(header,12)?;
        let height=word(header,14)?;
        let depth=header[16];
        let descriptor=header[17];
        if width==0||height==0{return Err(TgaError::Malformed)}
        let count=width.checked_mul(height).filter(|&n|n<=MAX_PIXELS).ok_or(TgaError::Limit)?;
        if (descriptor&0xc0)!=0{return Err(TgaError::Unsupported("interleaved TGA scan lines"))}
        let alpha_bits=descriptor&15;
        let rle=matches!(image_type,9|10|11);
        let indexed=matches!(image_type,1|9);
        let true_color=matches!(image_type,2|10);
        let gray=matches!(image_type,3|11);
        if !indexed&&!true_color&&!gray{return Err(TgaError::Unsupported("TGA image type"))}
        let palette_start=HEADER_BYTES.checked_add(id_len).ok_or(TgaError::Limit)?;
        // Require complete image ID bytes even when no palette is present.
        let _id=bytes_at(bytes,HEADER_BYTES,id_len)?;
        let mut palette_bytes=0usize;
        if indexed{
            if palette_type!=1||palette_len==0{return Err(TgaError::Malformed)}
            if palette_bits!=24||!matches!(depth,8|16)||alpha_bits!=0{return Err(TgaError::Unsupported("TGA palette/index layout"))}
            let max_entries=if depth==8{256}else{65536};
            if palette_first.checked_add(palette_len).filter(|&n|n<=max_entries).is_none(){return Err(TgaError::Malformed)}
            palette_bytes=palette_len.checked_mul(3).ok_or(TgaError::Limit)?;
        }else if palette_type!=0{
            return Err(TgaError::Unsupported("TGA color map on non-indexed image"))
        }
        let pixel_start=palette_start.checked_add(palette_bytes).ok_or(TgaError::Limit)?;
        let palette=bytes_at(bytes,palette_start,palette_bytes)?;
        if true_color{
            if !matches!(depth,24|32){return Err(TgaError::Unsupported("TGA truecolor bit depth"))}
            if (depth==24&&alpha_bits!=0)||(depth==32&&!matches!(alpha_bits,0|8)){return Err(TgaError::Unsupported("TGA alpha bit depth"))}
        }
        if gray&&(depth!=8||alpha_bits!=0){return Err(TgaError::Unsupported("TGA grayscale bit depth"))}
        let pixel_size=(depth/8) as usize;
        let info=footer_info(bytes,pixel_start,height,pixel_size)?;
        let mut preserve_alpha=true_color&&depth==32&&alpha_bits==8;
        if let Some(attr)=info.attribute_type{
            if matches!(attr,2|3)&&!preserve_alpha{return Err(TgaError::Unsupported("undeclared TGA alpha data"))}
            if attr<=1{preserve_alpha=false;}
        }
        let pixel=if indexed{
            Pixels::ColorMap{first:palette_first,len:palette_len,index_bytes:pixel_size,palette}
        }else if gray{Pixels::Grey}else if depth==24{Pixels::Bgr}else{Pixels::Bgra{alpha:preserve_alpha}};
        let data=bytes.get(pixel_start..info.data_end).ok_or(TgaError::Truncated)?;
        let minimum=if rle{
            // Every packet encodes at most 128 pixels, and has both a header
            // and at least one source pixel. Reject grossly truncated input
            // before allocating the decoded output.
            let packets=count/128+(count%128!=0) as usize;
            packets.checked_mul(1+pixel.size()).ok_or(TgaError::Limit)?
        }else{count.checked_mul(pixel.size()).ok_or(TgaError::Limit)?};
        if data.len()<minimum{return Err(TgaError::Truncated)}
        let rgba_len=count.checked_mul(4).ok_or(TgaError::Limit)?;
        let mut rgba=Vec::new();rgba.try_reserve_exact(rgba_len).map_err(|_|TgaError::Limit)?;rgba.resize(rgba_len,0);
        let top=(descriptor&0x20)!=0;
        let right=(descriptor&0x10)!=0;
        let mut cursor=Cursor{bytes:data,at:0};
        // Map each stream pixel to the canonical top-left output once.
        let mut emit=|index:usize,value:[u8;4]|{
            let row=index/width;let column=index%width;
            let y=if top{row}else{height-1-row};
            let x=if right{width-1-column}else{column};
            let dst=(y*width+x)*4;
            rgba[dst..dst+4].copy_from_slice(&value);
        };
        let mut written=0usize;
        while written<count{
            let (run,n)=if rle{
                let p=cursor.byte()?;((p&0x80)!=0,1+(p&0x7f) as usize)
            }else{(false,count-written)};
            if n>count-written{return Err(TgaError::Malformed)}
            if run{
                let value=pixel.decode(cursor.take(pixel.size())?)?;
                for i in written..written+n{emit(i,value);}
            }else{
                let size=pixel.size();
                let input=cursor.take(n.checked_mul(size).ok_or(TgaError::Limit)?)?;
                for(i,p)in input.chunks_exact(size).enumerate(){emit(written+i,pixel.decode(p)?);}
            }
            written+=n;
        }
        if cursor.at!=data.len(){return Err(TgaError::TrailingData)}
        Ok(TextureImage::new(width as u32,height as u32,1,PixelFormat::Rgba,TexelData::U8(rgba))?)
    }
    /// Use the crate's ordinary Texture defaults; raw TGA is not guaranteed
    /// sRGB-tagged. Set the intended color space explicitly with
    /// parse_texture_with_color_space when known.
    pub fn parse_texture(&self,bytes:&[u8])->Result<Texture,TgaError>{
        self.parse_texture_with_color_space(bytes,ColorSpace::LinearSrgb)
    }
    pub fn parse_texture_with_color_space(&self,bytes:&[u8],color_space:ColorSpace)->Result<Texture,TgaError>{
        let image=self.parse(bytes)?;
        let mut texture=Texture::new(Source::new(SourceData::Image(image)));
        texture.color_space=color_space;
        // Image rows are already top-left. The ordinary texture UV convention
        // uses flip_y=true to account for the UV bottom-left convention.
        texture.flip_y=true;
        Ok(texture)
    }
}
impl Loader for TGALoader{
    type Output=TextureImage;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        TGALoader::parse(self,bytes).map_err(|e|match e{
            TgaError::Limit|TgaError::Texture(TextureError::TooLarge)=>LoaderError::Limit,
            TgaError::Unsupported(_)=>LoaderError::Unsupported{line:0},
            _=>LoaderError::Malformed{line:0},
        })
    }
}
