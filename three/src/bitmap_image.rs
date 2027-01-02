//! Native local decoded bitmap options. Reference: pinned r188
//! ImageBitmapLoader.js (46e0772a) setOptions, imageOrientation and
//! premultiplyAlpha applied to decoded data rather than GPU upload.
//! No browser bitmap, resize/filtering, async/abort or color-management host.
use crate::{
    EncodedImageFormat,EncodedImageLoader,Loader,LoaderError,PixelFormat,
    TexelData,TextureError,TextureImage,
};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum BitmapAlphaMode{
    /// Native decoder provides unassociated sample values.
    #[default]
    Straight,
    /// Multiply RGB by the explicit alpha sample in its native sample domain.
    /// No implicit sRGB-to-linear or linear-to-sRGB conversion.
    Premultiply,
}

/// A native-only bounded positive crop, in decoded source row coordinates.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct BitmapRegion{
    pub x:u32,pub y:u32,pub width:u32,pub height:u32,
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct BitmapOptions{
    pub flip_y:bool,
    pub alpha:BitmapAlphaMode,
    /// Crop before flipping rows. None retains the full decoded image.
    pub region:Option<BitmapRegion>,
}

fn crop_and_flip<T:Copy>(
    mut data:Vec<T>,source_width:usize,source_height:usize,channels:usize,
    region:BitmapRegion,flip_y:bool,
)->Result<Vec<T>,TextureError>{
    let width=region.width as usize;let height=region.height as usize;
    let row=width.checked_mul(channels).ok_or(TextureError::TooLarge)?;
    let out_len=row.checked_mul(height).ok_or(TextureError::TooLarge)?;
    if region.x!=0||region.y!=0||width!=source_width||height!=source_height{
        let mut out=Vec::new();
        out.try_reserve_exact(out_len).map_err(|_|TextureError::TooLarge)?;
        let stride=source_width.checked_mul(channels).ok_or(TextureError::TooLarge)?;
        let start_col=(region.x as usize).checked_mul(channels).ok_or(TextureError::TooLarge)?;
        for y in 0..height{
            let source_y=if flip_y{height-1-y}else{y};
            let start=(region.y as usize).checked_add(source_y)
                .and_then(|v|v.checked_mul(stride)).and_then(|v|v.checked_add(start_col)).ok_or(TextureError::TooLarge)?;
            let end=start.checked_add(row).ok_or(TextureError::TooLarge)?;
            out.extend_from_slice(data.get(start..end).ok_or(TextureError::InvalidData)?);
        }
        return Ok(out);
    }
    if flip_y{
        // In-place row pairs for a full bitmap, avoiding an extra copy.
        for y in 0..height/2{
            let bottom=(height-1-y)*row;
            let (first,last)=data.split_at_mut(bottom);
            first[y*row..y*row+row].swap_with_slice(&mut last[..row]);
        }
    }
    Ok(data)
}

impl BitmapOptions{
    /// Consume a native validated 2D image and apply explicit decoded-data
    /// orientation/crop and alpha association. Input alpha is straight.
    /// The caller should not subsequently request equivalent texture upload
    /// flip/premultiply operations; this function already changed the pixels.
    pub fn apply(self,image:TextureImage)->Result<TextureImage,TextureError>{
        image.validate()?;
        if image.depth!=1{return Err(TextureError::InvalidSize);}
        let region=self.region.unwrap_or(BitmapRegion{x:0,y:0,width:image.width,height:image.height});
        if region.width==0||region.height==0
            ||region.x.checked_add(region.width).is_none_or(|end|end>image.width)
            ||region.y.checked_add(region.height).is_none_or(|end|end>image.height)
        {return Err(TextureError::OutOfRange);}
        if self.alpha==BitmapAlphaMode::Premultiply&&!matches!(image.format,PixelFormat::Rgb|PixelFormat::Rgba|PixelFormat::Red){
            return Err(TextureError::UnsupportedFeature("bitmap alpha association requires RGB/RGBA or red without alpha"));
        }
        let premultiply=self.alpha==BitmapAlphaMode::Premultiply&&image.format==PixelFormat::Rgba;
        let channels=image.format.channels();
        let data=match image.data{
            TexelData::U8(data)=>{
                let mut data=crop_and_flip(data,image.width as usize,image.height as usize,channels,region,self.flip_y)?;
                if premultiply{
                    for p in data.chunks_exact_mut(4){
                        let alpha=u16::from(p[3]);
                        for c in &mut p[..3]{*c=((u16::from(*c)*alpha+127)/255)as u8;}
                    }
                }
                TexelData::U8(data)
            }
            TexelData::U16(data)=>{
                let mut data=crop_and_flip(data,image.width as usize,image.height as usize,channels,region,self.flip_y)?;
                if premultiply{
                    for p in data.chunks_exact_mut(4){
                        let alpha=u32::from(p[3]);
                        for c in &mut p[..3]{*c=((u32::from(*c)*alpha+32767)/65535)as u16;}
                    }
                }
                TexelData::U16(data)
            }
            TexelData::F32(data)=>{
                let mut data=crop_and_flip(data,image.width as usize,image.height as usize,channels,region,self.flip_y)?;
                if premultiply{
                    for p in data.chunks_exact_mut(4){
                        let alpha=p[3];
                        if !(0.0..=1.0).contains(&alpha){return Err(TextureError::InvalidData);}
                        for c in &mut p[..3]{*c*=alpha;}
                    }
                }
                TexelData::F32(data)
            }
        };
        TextureImage::new(region.width,region.height,1,image.format,data)
    }
}

impl EncodedImageLoader{
    pub fn parse_with_bitmap_options(
        &self,bytes:&[u8],options:BitmapOptions,
    )->Result<TextureImage,LoaderError>{
        options.apply(self.parse(bytes)?).map_err(|e|match e{
            TextureError::TooLarge=>LoaderError::Limit,
            TextureError::UnsupportedFeature(_)=>LoaderError::Unsupported{line:0},
            _=>LoaderError::Malformed{line:0},
        })
    }
}

/// A native encoded-byte bitmap loader whose set_options replaces the complete
/// option record, like r188. The older raw-layout ImageBitmapLoader alias is
/// kept intact. No host ColorSpaceConversion or implicit EXIF processing.
#[derive(Clone,Copy,Debug)]
pub struct EncodedBitmapLoader{
    pub format:EncodedImageFormat,
    pub options:BitmapOptions,
}
impl EncodedBitmapLoader{
    pub fn new(format:EncodedImageFormat)->Self{Self{format,options:BitmapOptions::default()}}
    #[doc(alias="setOptions")]
    pub fn set_options(&mut self,options:BitmapOptions)->&mut Self{self.options=options;self}
    pub fn parse(&self,bytes:&[u8])->Result<TextureImage,LoaderError>{
        EncodedImageLoader::new(self.format).parse_with_bitmap_options(bytes,self.options)
    }
}
impl Loader for EncodedBitmapLoader{
    type Output=TextureImage;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{EncodedBitmapLoader::parse(self,bytes)}
}
