//! Static counterpart of r188 ImageUtils.getDataURL. Encodes caller-owned
//! pixels through existing native codecs and returns an inline string only;
//! there are no browser canvas, file, URL resolution, or network operations.
use crate::{
    encode_jpeg_gray8, encode_jpeg_rgb8, encode_jpeg_rgba8,
    encode_png_rgba8_compressed, decode_png_texture, decode_jpeg_texture, ImportError, ImageUtils, JpegEncodeOptions, PixelFormat,
    TexelData, TextureError, TextureImage,
};

const MAX_DATA_URL: usize = 64 * 1024 * 1024;
const MAX_RGBA_BYTES: usize = 32 * 1024 * 1024;
const DIGITS:&[u8;64]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Native local image encoding choice. PNG's sRGB flag describes the supplied
/// sample bytes, it does not perform a transfer-function conversion. JPEG
/// requires encoded color samples; alpha must already be fully opaque.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ImageDataUrlEncoding {
    Png { srgb: bool },
    Jpeg(JpegEncodeOptions),
}

impl Default for ImageDataUrlEncoding {
    fn default()->Self{Self::Png{srgb:true}}
}

impl ImageUtils {
    /// Decode only explicitly inline canonical base64 PNG/JPEG image data.
    /// This method never resolves or fetches an external URL; native decoders
    /// retain their own profile/size limits and raw sample semantics.
    pub fn decode_data_url(uri:&str)->Result<TextureImage,TextureError>{
        if uri.len()>MAX_DATA_URL{return Err(TextureError::TooLarge);}
        let (prefix,png)=if uri.starts_with("data:image/png;base64,"){("data:image/png;base64,",true)}
            else if uri.starts_with("data:image/jpeg;base64,"){("data:image/jpeg;base64,",false)}
            else{return Err(TextureError::UnsupportedFeature("only inline PNG/JPEG data URL"));};
        let bytes=crate::import::decode_embedded(uri,prefix).map_err(|e|match e{
            ImportError::TooLarge=>TextureError::TooLarge,_=>TextureError::InvalidData,
        })?;
        if png{decode_png_texture(&bytes)}else{decode_jpeg_texture(&bytes)}
    }

    /// Generate an inline image data URL from native 2D red(grayscale), RGB
    /// or RGBA U8 pixels. No implicit HDR quantization, color-space conversion,
    /// image orientation changes or JPEG alpha compositing.
    #[doc(alias="getDataURL")]
    pub fn get_data_url(image:&TextureImage,encoding:ImageDataUrlEncoding)->Result<String,TextureError>{
        image.validate()?;
        if image.depth!=1{return Err(TextureError::InvalidSize);}
        let TexelData::U8(data)=&image.data else{
            return Err(TextureError::UnsupportedFeature("data URL requires explicit U8 image quantization"));
        };
        if !matches!(image.format,PixelFormat::Red|PixelFormat::Rgb|PixelFormat::Rgba){
            return Err(TextureError::UnsupportedFeature("data URL requires grayscale/RGB/RGBA"));
        }
        let (prefix,bytes)=match encoding{
            ImageDataUrlEncoding::Png{srgb}=>{
                let rgba_len=(image.width as usize).checked_mul(image.height as usize)
                    .and_then(|n|n.checked_mul(4)).filter(|&n|n<=MAX_RGBA_BYTES)
                    .ok_or(TextureError::TooLarge)?;
                let mut storage=Vec::new();
                let rgba=if image.format==PixelFormat::Rgba{data.as_slice()}else{
                    storage.try_reserve_exact(rgba_len).map_err(|_|TextureError::TooLarge)?;
                    match image.format{
                        PixelFormat::Red=>for &v in data{storage.extend_from_slice(&[v,v,v,255]);},
                        PixelFormat::Rgb=>for p in data.chunks_exact(3){storage.extend_from_slice(&[p[0],p[1],p[2],255]);},
                        _=>return Err(TextureError::InvalidData),
                    }
                    storage.as_slice()
                };
                ("data:image/png;base64,",encode_png_rgba8_compressed(image.width,image.height,rgba,srgb)?)
            }
            ImageDataUrlEncoding::Jpeg(options)=>{
                if data.len()>MAX_RGBA_BYTES{return Err(TextureError::TooLarge);}
                let bytes=match image.format{
                    PixelFormat::Red=>encode_jpeg_gray8(image.width,image.height,data,options)?,
                    PixelFormat::Rgb=>encode_jpeg_rgb8(image.width,image.height,data,options)?,
                    PixelFormat::Rgba=>{
                        if data.chunks_exact(4).any(|p|p[3]!=255){
                            return Err(TextureError::UnsupportedFeature("JPEG alpha compositing must be explicit"));
                        }
                        encode_jpeg_rgba8(image.width,image.height,data,options)?
                    }
                    _=>return Err(TextureError::InvalidData),
                };
                ("data:image/jpeg;base64,",bytes)
            }
        };
        inline_base64(prefix,&bytes)
    }
}

fn inline_base64(prefix:&str,bytes:&[u8])->Result<String,TextureError>{
    let encoded=bytes.len().checked_add(2).and_then(|n|n.checked_div(3))
        .and_then(|n|n.checked_mul(4)).ok_or(TextureError::TooLarge)?;
    let total=prefix.len().checked_add(encoded).filter(|&n|n<=MAX_DATA_URL).ok_or(TextureError::TooLarge)?;
    let mut text=Vec::<u8>::new();
    text.try_reserve_exact(total).map_err(|_|TextureError::TooLarge)?;
    text.extend_from_slice(prefix.as_bytes());
    for p in bytes.chunks(3){
        let a=p[0];let b=p.get(1).copied().unwrap_or(0);let c=p.get(2).copied().unwrap_or(0);
        text.push(DIGITS[(a>>2)as usize]);
        text.push(DIGITS[(((a&3)<<4)|(b>>4))as usize]);
        text.push(if p.len()>1{DIGITS[(((b&15)<<2)|(c>>6))as usize]}else{b'='});
        text.push(if p.len()>2{DIGITS[(c&63)as usize]}else{b'='});
    }
    String::from_utf8(text).map_err(|_|TextureError::InvalidData)
}
