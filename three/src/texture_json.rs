//! Bounded native static r188 TextureSource and Texture local records.
//! Ref: pinned src/textures/{TextureSource,Texture}.js and src/constants.js.
//! Never resolves URLs, platform resources, GPU state, or unsupported formats.
use crate::{json::{self,Json},three_json::quote,ColorSpace,ImageDataUrlEncoding,ImageUtils,PixelFormat,Source,SourceData,TexelData,Texture,TextureError,TextureFilter,TextureImage,TextureMapping,ThreeJsonError as E,Vector2,Wrapping};
use std::{fmt::Write as _,sync::Arc};
const MAX_SCALARS:usize=200_000;
const MAX_BYTES:usize=8*1024*1024;
fn field<'a>(j:&'a Json,k:&str)->Result<&'a Json,E>{j.get(k).ok_or(E::Invalid)}
fn string<'a>(j:&'a Json,k:&str)->Result<&'a str,E>{field(j,k)?.string().map_err(|_|E::Invalid)}
fn uint(j:&Json,k:&str)->Result<usize,E>{field(j,k)?.uint().map_err(|_|E::Invalid)}
fn bool_field(j:&Json,k:&str,default:bool)->Result<bool,E>{j.get(k).map(|v|v.boolean().map_err(|_|E::Invalid)).transpose().map(|v|v.unwrap_or(default))}
fn f32_value(v:&Json)->Result<f32,E>{let n=v.number().map_err(|_|E::Invalid)? as f32;if !n.is_finite(){return Err(E::Invalid);}Ok(n)}
fn vector(j:&Json,k:&str)->Result<Vector2,E>{let v=field(j,k)?.array().map_err(|_|E::Invalid)?;if v.len()!=2{return Err(E::Invalid);}Ok(Vector2::new(f32_value(&v[0])?,f32_value(&v[1])?))}
fn id(s:&str)->Result<(),E>{if s.is_empty()||s.len()>4096{Err(E::Invalid)}else{Ok(())}}
fn parse(bytes:&[u8])->Result<Json,E>{if bytes.len()>MAX_BYTES{return Err(E::TooLarge);}json::parse(bytes).map_err(|_|E::Invalid)}
fn scalar_count(data:&TexelData)->usize{match data{TexelData::U8(v)=>v.len(),TexelData::U16(v)=>v.len(),TexelData::F32(v)=>v.len()}}
fn data_type(data:&TexelData)->(usize,&'static str){match data{TexelData::U8(_)=>(1009,"Uint8Array"),TexelData::U16(_)=>(1012,"Uint16Array"),TexelData::F32(_)=>(1015,"Float32Array")}}
fn image_record(image:&TextureImage,budget:&mut usize)->Result<String,E>{
    image.validate().map_err(|_|E::Invalid)?;
    if image.depth!=1{return Err(E::UnsupportedFeature("native image JSON does not preserve depth"));}
    let n=scalar_count(&image.data);*budget=budget.checked_add(n).filter(|&n|n<=MAX_SCALARS).ok_or(E::TooLarge)?;
    let mut out=format!("{{\"width\":{},\"height\":{},\"type\":{},\"data\":[",image.width,image.height,quote(data_type(&image.data).1));
    fn write_values<T:std::fmt::Display>(out:&mut String,values:&[T])->Result<(),E>{
        for(i,v)in values.iter().enumerate(){if i!=0{out.push(',');}write!(out,"{v}").map_err(|_|E::TooLarge)?;if out.len()>MAX_BYTES{return Err(E::TooLarge);}}Ok(())
    }
    match &image.data{TexelData::U8(v)=>write_values(&mut out,v)?,TexelData::U16(v)=>write_values(&mut out,v)?,TexelData::F32(v)=>write_values(&mut out,v)?};
    out.push_str("]}");Ok(out)
}
fn decode_image(j:&Json,format:PixelFormat,budget:&mut usize)->Result<TextureImage,E>{
    // Only locally supplied typed data objects. Remote URL and HTML data
    // strings are deliberately not converted or loaded.
    for k in j.object().map_err(|_|E::UnsupportedFeature("nonlocal image record"))?.keys(){if !matches!(k.as_str(),"width"|"height"|"type"|"data"){return Err(E::UnsupportedFeature("additional native image fields"));}}
    let w=u32::try_from(uint(j,"width")?).map_err(|_|E::TooLarge)?;let h=u32::try_from(uint(j,"height")?).map_err(|_|E::TooLarge)?;
    let n=(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(format.channels())).filter(|&n|n<=MAX_SCALARS).ok_or(E::TooLarge)?;
    *budget=budget.checked_add(n).filter(|&n|n<=MAX_SCALARS).ok_or(E::TooLarge)?;
    let vals=field(j,"data")?.array().map_err(|_|E::Invalid)?;if vals.len()!=n{return Err(E::Invalid);}
    let data=match string(j,"type")?{
        "Uint8Array"|"Uint8ClampedArray"=>TexelData::U8(vals.iter().map(|v|u8::try_from(v.uint().map_err(|_|E::Invalid)?).map_err(|_|E::Invalid)).collect::<Result<Vec<_>,_>>()?),
        "Uint16Array"=>TexelData::U16(vals.iter().map(|v|u16::try_from(v.uint().map_err(|_|E::Invalid)?).map_err(|_|E::Invalid)).collect::<Result<Vec<_>,_>>()?),
        "Float32Array"=>TexelData::F32(vals.iter().map(f32_value).collect::<Result<Vec<_>,_>>()?),
        _=>return Err(E::UnsupportedFeature("texture source scalar kind")),
    };
    TextureImage::new(w,h,1,format,data).map_err(|_|E::Invalid)
}
// Inline encoded images remain raw samples. Only add opaque alpha, remove
// alpha if fully opaque, or extract Red from an actual grayscale image.
const MAX_INLINE_DECODED_BYTES:usize=64*1024*1024;
fn conform_components<T:Copy+PartialEq>(
    values:Vec<T>,from:PixelFormat,to:PixelFormat,opaque:T,
)->Result<Vec<T>,E>{
    if from==to{return Ok(values);}
    if !matches!(from,PixelFormat::Rgb|PixelFormat::Rgba)
        ||!matches!(to,PixelFormat::Red|PixelFormat::Rgb|PixelFormat::Rgba){
        return Err(E::UnsupportedFeature("inline image component layout"));
    }
    let src=from.channels();let dst=to.channels();
    let count=values.len().checked_div(src).and_then(|n|n.checked_mul(dst)).ok_or(E::TooLarge)?;
    let mut out=Vec::new();out.try_reserve_exact(count).map_err(|_|E::TooLarge)?;
    for p in values.chunks_exact(src){
        let alpha=if src==4{p[3]}else{opaque};
        if dst<4&&alpha!=opaque{return Err(E::UnsupportedFeature("inline image has nonopaque alpha"));}
        match to{
            PixelFormat::Red=>{
                if p[0]!=p[1]||p[0]!=p[2]{return Err(E::UnsupportedFeature("inline image is not grayscale"));}
                out.push(p[0]);
            }
            PixelFormat::Rgb=>out.extend_from_slice(&p[..3]),
            PixelFormat::Rgba=>out.extend_from_slice(&[p[0],p[1],p[2],alpha]),
            _=>return Err(E::Invalid),
        }
    }
    Ok(out)
}
fn texture_error(e:TextureError)->E{match e{
    TextureError::TooLarge=>E::TooLarge,
    TextureError::UnsupportedFeature(feature)=>E::UnsupportedFeature(feature),
    _=>E::Invalid,
}}
fn decode_source_image(j:&Json,format:PixelFormat,raw_budget:&mut usize,decoded_budget:&mut usize)->Result<TextureImage,E>{
    let image=if let Json::String(uri)=j{
        let decoded=ImageUtils::decode_data_url(uri).map_err(texture_error)?;
        let sample_bytes=match &decoded.data{TexelData::U8(_)=>1,TexelData::U16(_)=>2,TexelData::F32(_)=>return Err(E::UnsupportedFeature("floating inline image samples"))};
        let output=(decoded.width as usize).checked_mul(decoded.height as usize)
            .and_then(|v|v.checked_mul(format.channels())).and_then(|v|v.checked_mul(sample_bytes)).ok_or(E::TooLarge)?;
        *decoded_budget=decoded_budget.checked_add(output).filter(|&n|n<=MAX_INLINE_DECODED_BYTES).ok_or(E::TooLarge)?;
        let data=match decoded.data{
            TexelData::U8(v)=>TexelData::U8(conform_components(v,decoded.format,format,255)?),
            TexelData::U16(v)=>TexelData::U16(conform_components(v,decoded.format,format,65535)?),
            TexelData::F32(_)=>return Err(E::UnsupportedFeature("floating inline image samples")),
        };
        TextureImage::new(decoded.width,decoded.height,1,format,data).map_err(texture_error)?
    }else{
        let image=decode_image(j,format,raw_budget)?;
        let bytes=match &image.data{TexelData::U8(v)=>Some(v.len()),TexelData::U16(v)=>v.len().checked_mul(2),TexelData::F32(v)=>v.len().checked_mul(4)}.ok_or(E::TooLarge)?;
        *decoded_budget=decoded_budget.checked_add(bytes).filter(|&n|n<=MAX_INLINE_DECODED_BYTES).ok_or(E::TooLarge)?;
        image
    };
    Ok(image)
}
impl Source{
    /// Explicit inline PNG/JPEG counterpart to r188 serializeImage for an
    /// owned native 2D image or six cube faces. The ordinary raw-array JSON
    /// method remains the default. JPEG is caller-chosen lossy encoding;
    /// nonopaque alpha and non-U8 source require explicit prior conversion.
    pub fn to_three_json_encoded(&self,uuid:&str,encoding:ImageDataUrlEncoding)->Result<String,E>{
        id(uuid)?;let mut budget=0usize;
        let mut encoded=|image:&TextureImage|->Result<String,E>{
            let uri=ImageUtils::get_data_url(image,encoding).map_err(texture_error)?;
            budget=budget.checked_add(uri.len()).and_then(|n|n.checked_add(2)).filter(|&n|n<=MAX_BYTES).ok_or(E::TooLarge)?;
            Ok(quote(&uri))
        };
        let url=match &self.data{
            SourceData::Image(image)=>encoded(image)?,
            SourceData::Cube(faces)=>{
                self.get_size().map_err(texture_error)?;
                let values=faces.iter().map(&mut encoded).collect::<Result<Vec<_>,_>>()?;
                format!("[{}]",values.join(","))
            },
            _=>return Err(E::UnsupportedFeature("inline native array/volume/compressed/external source")),
        };
        let result=format!("{{\"uuid\":{},\"url\":{}}}",quote(uuid),url);
        if result.len()>MAX_BYTES{return Err(E::TooLarge);}
        Ok(result)
    }

    /// Static raw 2D image/cube record; format is carried by each Texture.
    pub fn to_three_json(&self,uuid:&str)->Result<String,E>{
        id(uuid)?;let mut budget=0usize;
        let url=match &self.data{
            SourceData::Image(i)=>image_record(i,&mut budget)?,
            SourceData::Cube(faces)=>{self.get_size().map_err(|_|E::Invalid)?;let values=faces.iter().map(|i|image_record(i,&mut budget)).collect::<Result<Vec<_>,_>>()?;format!("[{}]",values.join(","))},
            _=>return Err(E::UnsupportedFeature("native texture source JSON for array/volume/compressed/external resource")),
        };
        let result=format!("{{\"uuid\":{},\"url\":{}}}",quote(uuid),url);if result.len()>MAX_BYTES{return Err(E::TooLarge);}Ok(result)
    }
    pub fn from_three_json(bytes:&[u8],format:PixelFormat)->Result<(Self,String),E>{let j=parse(bytes)?;Self::from_three_json_value(&j,format)}
    pub(crate) fn from_three_json_value(j:&Json,format:PixelFormat)->Result<(Self,String),E>{
        let uuid=string(j,"uuid")?;id(uuid)?;let url=field(j,"url")?;let(mut raw_budget,mut decoded_budget)=(0usize,0usize);
        let data=if let Json::Array(faces)=url{
            if faces.len()!=6{return Err(E::Invalid);}
            let images=faces.iter().map(|j|decode_source_image(j,format,&mut raw_budget,&mut decoded_budget)).collect::<Result<Vec<_>,_>>()?;
            let faces:Box<[TextureImage;6]>=images.into_boxed_slice().try_into().map_err(|_|E::Invalid)?;
            SourceData::Cube(faces)
        }else{SourceData::Image(decode_source_image(url,format,&mut raw_budget,&mut decoded_budget)?)};
        let source=Self::new(data);source.get_size().map_err(|_|E::Invalid)?;Ok((source,uuid.to_owned()))
    }
}
fn format_id(v:PixelFormat)->usize{match v{PixelFormat::Rgb=>1022,PixelFormat::Rgba=>1023,PixelFormat::Depth=>1026,PixelFormat::Red=>1028,PixelFormat::RedGreen=>1030}}
pub(crate) fn pixel_format(j:&Json)->Result<PixelFormat,E>{match uint(j,"format")?{1022=>Ok(PixelFormat::Rgb),1023=>Ok(PixelFormat::Rgba),1026=>Ok(PixelFormat::Depth),1028=>Ok(PixelFormat::Red),1030=>Ok(PixelFormat::RedGreen),_=>Err(E::UnsupportedFeature("texture format"))}}
fn mapping_id(v:TextureMapping)->Result<usize,E>{match v{TextureMapping::Uv=>Ok(300),TextureMapping::CubeReflection=>Ok(301),TextureMapping::CubeRefraction=>Ok(302),TextureMapping::EquirectangularReflection=>Ok(303),TextureMapping::EquirectangularRefraction=>Ok(304),TextureMapping::CubeUvReflection=>Err(E::UnsupportedFeature("CubeUV mapping in r188 texture JSON"))}}
fn mapping(v:usize)->Result<TextureMapping,E>{match v{300=>Ok(TextureMapping::Uv),301=>Ok(TextureMapping::CubeReflection),302=>Ok(TextureMapping::CubeRefraction),303=>Ok(TextureMapping::EquirectangularReflection),304=>Ok(TextureMapping::EquirectangularRefraction),_=>Err(E::UnsupportedFeature("texture mapping"))}}
fn wrap_id(v:Wrapping)->usize{match v{Wrapping::Repeat=>1000,Wrapping::ClampToEdge=>1001,Wrapping::MirroredRepeat=>1002}}
fn wrap(v:usize)->Result<Wrapping,E>{match v{1000=>Ok(Wrapping::Repeat),1001=>Ok(Wrapping::ClampToEdge),1002=>Ok(Wrapping::MirroredRepeat),_=>Err(E::UnsupportedFeature("texture wrap"))}}
fn filter_id(v:TextureFilter)->usize{match v{TextureFilter::Nearest=>1003,TextureFilter::NearestMipmapNearest=>1004,TextureFilter::NearestMipmapLinear=>1005,TextureFilter::Linear=>1006,TextureFilter::LinearMipmapNearest=>1007,TextureFilter::LinearMipmapLinear=>1008}}
fn filter(v:usize)->Result<TextureFilter,E>{match v{1003=>Ok(TextureFilter::Nearest),1004=>Ok(TextureFilter::NearestMipmapNearest),1005=>Ok(TextureFilter::NearestMipmapLinear),1006=>Ok(TextureFilter::Linear),1007=>Ok(TextureFilter::LinearMipmapNearest),1008=>Ok(TextureFilter::LinearMipmapLinear),_=>Err(E::UnsupportedFeature("texture filter"))}}
fn space_id(v:ColorSpace)->Result<&'static str,E>{match v{ColorSpace::NoColorSpace=>Ok(""),ColorSpace::Srgb=>Ok("srgb"),ColorSpace::LinearSrgb=>Ok("srgb-linear"),_=>Err(E::UnsupportedFeature("native serialized texture color space"))}}
fn space(v:&str)->Result<ColorSpace,E>{match v{""=>Ok(ColorSpace::NoColorSpace),"srgb"=>Ok(ColorSpace::Srgb),"srgb-linear"=>Ok(ColorSpace::LinearSrgb),_=>Err(E::UnsupportedFeature("texture color space"))}}
fn format_and_type(source:&Source)->Result<(PixelFormat,usize),E>{
    let first=match &source.data{SourceData::Image(i)=>i,SourceData::Cube(faces)=>{source.get_size().map_err(|_|E::Invalid)?;let first=&faces[0];if faces.iter().any(|f|data_type(&f.data).0!=data_type(&first.data).0){return Err(E::Invalid);}first},_=>return Err(E::UnsupportedFeature("texture JSON source kind"))};
    first.validate().map_err(|_|E::Invalid)?;if first.depth!=1{return Err(E::UnsupportedFeature("texture source depth"));}
    Ok((first.format,data_type(&first.data).0))
}
impl Texture{
    /// Writes a descriptor referencing a separately authored Source UUID.
    /// Native matrix override and wrapR are not represented by r188's record.
    pub fn to_three_json(&self,uuid:&str,source_uuid:&str)->Result<String,E>{
        id(uuid)?;id(source_uuid)?;if self.name.len()>4096{return Err(E::TooLarge);}
        if !self.matrix_auto_update||self.wrap_r!=Wrapping::ClampToEdge{return Err(E::UnsupportedFeature("native texture matrix override/wrapR"));}
        if self.channel>3||self.anisotropy==0||!self.offset.is_finite()||!self.center.is_finite()||!self.repeat.is_finite()||!self.rotation.is_finite()||!matches!(self.mag_filter,TextureFilter::Linear|TextureFilter::Nearest){return Err(E::Invalid);}
        let (format,ty)=format_and_type(&self.source)?;
        Ok(format!(concat!("{{\"metadata\":{{\"version\":4.7,\"type\":\"Texture\",\"generator\":\"Texture.toJSON\"}},",
            "\"uuid\":{},\"name\":{},\"image\":{},\"mapping\":{},\"channel\":{},\"repeat\":[{},{}],\"offset\":[{},{}],\"center\":[{},{}],\"rotation\":{},",
            "\"wrap\":[{},{}],\"format\":{},\"internalFormat\":null,\"type\":{},\"normalized\":false,\"colorSpace\":{},",
            "\"minFilter\":{},\"magFilter\":{},\"anisotropy\":{},\"flipY\":{},\"generateMipmaps\":{},\"mipmapsAutoUpdate\":true,\"premultiplyAlpha\":{},\"unpackAlignment\":1}}"),
            quote(uuid),quote(&self.name),quote(source_uuid),mapping_id(self.mapping)?,self.channel,self.repeat.x,self.repeat.y,self.offset.x,self.offset.y,self.center.x,self.center.y,self.rotation,
            wrap_id(self.wrap_s),wrap_id(self.wrap_t),format_id(format),ty,quote(space_id(self.color_space)?),filter_id(self.min_filter),filter_id(self.mag_filter),self.anisotropy,self.flip_y,self.generate_mipmaps,self.premultiply_alpha))
    }
    pub fn from_three_json(bytes:&[u8],source:Arc<Source>,source_uuid:&str)->Result<(Self,String),E>{let j=parse(bytes)?;Self::from_three_json_value(&j,source,source_uuid)}
    pub(crate) fn from_three_json_value(j:&Json,source:Arc<Source>,source_uuid:&str)->Result<(Self,String),E>{
        for key in j.object().map_err(|_|E::Invalid)?.keys(){
            if !matches!(key.as_str(),"metadata"|"uuid"|"name"|"image"|"mapping"|"channel"|"repeat"|"offset"|"center"|"rotation"|"wrap"|"format"|"internalFormat"|"type"|"normalized"|"colorSpace"|"minFilter"|"magFilter"|"anisotropy"|"flipY"|"generateMipmaps"|"mipmapsAutoUpdate"|"premultiplyAlpha"|"unpackAlignment"|"userData"){return Err(E::UnsupportedFeature("texture record field"));}
        }
        let uuid=string(j,"uuid")?;id(uuid)?;id(source_uuid)?;if string(j,"image")?!=source_uuid{return Err(E::Invalid);}
        if j.get("internalFormat").is_some_and(|v|!matches!(v,Json::Null))||bool_field(j,"normalized",false)?||!bool_field(j,"mipmapsAutoUpdate",true)?||j.get("userData").is_some_and(|v|v.object().is_err()||v.object().is_ok_and(|o|!o.is_empty())){return Err(E::UnsupportedFeature("native texture backend or userData state"));}
        let (format,ty)=format_and_type(&source)?;
        if pixel_format(j)?!=format||uint(j,"type")?!=ty{return Err(E::Invalid);}
        let alignment=j.get("unpackAlignment").map(|v|v.uint().map_err(|_|E::Invalid)).transpose()?.unwrap_or(4);
        if !matches!(alignment,1|2|4|8){return Err(E::Invalid);}
        // Vec storage in the native source is always tightly packed. Reject
        // a declared row alignment requiring implicit padding that is absent.
        let [w,_,_]=source.get_size().map_err(|_|E::Invalid)?;
        let bytes_per_scalar=match ty{1009=>1,1012=>2,1015=>4,_=>return Err(E::Invalid)};
        let row_bytes=(w as usize).checked_mul(format.channels()).and_then(|v|v.checked_mul(bytes_per_scalar)).ok_or(E::TooLarge)?;
        if row_bytes%alignment!=0{return Err(E::UnsupportedFeature("native texture padded row alignment"));}
        let mut t=Texture::from_source(source);
        t.name=j.get("name").map(|v|v.string().map_err(|_|E::Invalid)).transpose()?.unwrap_or("").to_owned();
        if t.name.len()>4096{return Err(E::TooLarge);}
        t.mapping=mapping(uint(j,"mapping")?)?;t.channel=u8::try_from(uint(j,"channel")?).map_err(|_|E::Invalid)?;
        t.repeat=vector(j,"repeat")?;t.offset=vector(j,"offset")?;t.center=vector(j,"center")?;t.rotation=f32_value(field(j,"rotation")?)?;
        let wraps=field(j,"wrap")?.array().map_err(|_|E::Invalid)?;if wraps.len()!=2{return Err(E::Invalid);}
        t.wrap_s=wrap(wraps[0].uint().map_err(|_|E::Invalid)?)?;t.wrap_t=wrap(wraps[1].uint().map_err(|_|E::Invalid)?)?;
        t.min_filter=filter(uint(j,"minFilter")?)?;t.mag_filter=filter(uint(j,"magFilter")?)?;t.anisotropy=u8::try_from(uint(j,"anisotropy")?).map_err(|_|E::Invalid)?;
        t.color_space=space(string(j,"colorSpace")?)?;t.flip_y=bool_field(j,"flipY",true)?;t.generate_mipmaps=bool_field(j,"generateMipmaps",true)?;t.premultiply_alpha=bool_field(j,"premultiplyAlpha",false)?;
        if t.channel>3||t.anisotropy==0||!matches!(t.mag_filter,TextureFilter::Linear|TextureFilter::Nearest){return Err(E::Invalid);}
        t.update_matrix().map_err(|_|E::Invalid)?;Ok((t,uuid.to_owned()))
    }
}
