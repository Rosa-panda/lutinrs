//! Local ordinary EXR scanline writer: NONE, RLE, ZIPS or ZIP.
//! OpenEXR File Layout and pinned r188 EXRExporter source contracts.
//! Static caller-provided image data only; no render-target readback.
use crate::{ExrAttribute,ExrChannel,ExrChannelData,ExrCompression,ExrError,ExrImage,ExrLineOrder,ExrStorage,ExrWindow,Float16,AttributeScalar,PixelFormat,TextureImage};
use std::collections::BTreeMap;
const MAX_BYTES:usize=128*1024*1024;
const MAX_PIXELS:usize=4_194_304;
const MAX_SAMPLES:usize=16_777_216;
const MAX_HEADER:usize=4*1024*1024;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum ExrOutputType{#[default]Half,Float}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ExrExportOptions{pub compression:ExrCompression,pub line_order:ExrLineOrder,pub output_type:ExrOutputType,pub origin:[i32;2]}
impl Default for ExrExportOptions{fn default()->Self{Self{compression:ExrCompression::Zip,line_order:ExrLineOrder::IncreasingY,output_type:ExrOutputType::Half,origin:[0,0]}}}
fn attribute(ty:&str,bytes:Vec<u8>)->ExrAttribute{ExrAttribute{type_name:ty.to_owned(),bytes}}
fn name_ok(n:&str)->bool{!n.is_empty()&&n.len()<=255&&n.is_ascii()&&!n.as_bytes().contains(&0)}
fn window_bytes(w:ExrWindow)->Vec<u8>{w.min.into_iter().chain(w.max).flat_map(i32::to_le_bytes).collect()}
fn header_attribute(out:&mut Vec<u8>,name:&str,a:&ExrAttribute)->Result<(),ExrError>{
    if !name_ok(name)||!name_ok(&a.type_name){return Err(ExrError::Invalid);}
    let size=name.len().checked_add(a.type_name.len()).and_then(|n|n.checked_add(a.bytes.len())).and_then(|n|n.checked_add(6)).ok_or(ExrError::Limit)?;
    if out.len().checked_add(size).filter(|&n|n<=MAX_HEADER).is_none(){return Err(ExrError::Limit);}
    out.extend_from_slice(name.as_bytes());out.push(0);out.extend_from_slice(a.type_name.as_bytes());out.push(0);
    out.extend_from_slice(&u32::try_from(a.bytes.len()).map_err(|_|ExrError::Limit)?.to_le_bytes());out.extend_from_slice(&a.bytes);Ok(())
}
fn scalar_size(data:&ExrChannelData)->usize{if matches!(data,ExrChannelData::Half(_)){2}else{4}}
fn sample_type(data:&ExrChannelData)->i32{match data{ExrChannelData::Uint(_)=>0,ExrChannelData::Half(_)=>1,ExrChannelData::Float(_)=>2}}
fn append_row(out:&mut Vec<u8>,data:&ExrChannelData,start:usize,width:usize)->Result<(),ExrError>{
    let end=start.checked_add(width).ok_or(ExrError::Limit)?;
    match data{
        ExrChannelData::Uint(v)=>for &word in v.get(start..end).ok_or(ExrError::Invalid)?{out.extend_from_slice(&word.to_le_bytes());},
        ExrChannelData::Half(v)=>for &word in v.get(start..end).ok_or(ExrError::Invalid)?{out.extend_from_slice(&word.to_le_bytes());},
        ExrChannelData::Float(v)=>for &word in v.get(start..end).ok_or(ExrError::Invalid)?{out.extend_from_slice(&word.to_bits().to_le_bytes());},
    }Ok(())
}
fn preprocess(raw:&[u8])->Vec<u8>{
    let mut out=Vec::with_capacity(raw.len());out.extend(raw.iter().step_by(2).copied());out.extend(raw.iter().skip(1).step_by(2).copied());
    for i in (1..out.len()).rev(){out[i]=out[i].wrapping_sub(out[i-1]).wrapping_add(128);}
    out
}
fn run(raw:&[u8],at:usize)->usize{
    let mut n=1;while n<128&&at+n<raw.len()&&raw[at+n]==raw[at]{n+=1;}n
}
fn rle(raw:&[u8])->Vec<u8>{
    let mut out=Vec::new();let mut at=0usize;
    while at<raw.len(){
        let repeat=run(raw,at);
        if repeat>=3{out.push((repeat-1)as u8);out.push(raw[at]);at+=repeat;continue;}
        let start=at;at+=repeat;
        while at<raw.len()&&at-start<127{
            let n=run(raw,at);if n>=3{break;}
            at+=n.min(127-(at-start));
        }
        let count=at-start;out.push((-(count as i8))as u8);out.extend_from_slice(&raw[start..at]);
    }out
}
fn pack(raw:Vec<u8>,compression:ExrCompression)->Result<Vec<u8>,ExrError>{
    if compression==ExrCompression::None{return Ok(raw);}
    let prepared=preprocess(&raw);
    let compressed=match compression{
        ExrCompression::Rle=>rle(&prepared),
        ExrCompression::Zip|ExrCompression::Zips=>crate::zlib_encode::encode_zlib(&prepared)?,
        _=>return Err(ExrError::Unsupported("EXR export compression")),
    };
    // The format's normal raw-block fallback keeps compression metadata
    // while writing exact original data when compression is not smaller.
    Ok(if compressed.len()<raw.len(){compressed}else{raw})
}
#[derive(Clone,Copy,Debug,Default)]
pub struct EXRExporter;
impl EXRExporter{
    pub fn new()->Self{Self}
    /// Write finite caller-owned sample data as linear-scene sample numbers.
    /// RGB/RGBA or a single Red channel as Y; no implicit color conversion.
    pub fn parse(&self,image:&TextureImage,options:ExrExportOptions)->Result<Vec<u8>,ExrError>{
        image.validate()?;
        if image.depth!=1||!matches!(image.format,PixelFormat::Red|PixelFormat::Rgb|PixelFormat::Rgba){return Err(ExrError::Unsupported("EXR export texture format"));}
        let (w,h)=(image.width as usize,image.height as usize);
        let pixels=w.checked_mul(h).filter(|&n|n>0&&n<=MAX_PIXELS&&w<=8192&&h<=8192).ok_or(ExrError::Limit)?;
        let selectors:&[(&str,usize)]=match image.format{PixelFormat::Red=>&[("Y",0)],PixelFormat::Rgb=>&[("B",2),("G",1),("R",0)],PixelFormat::Rgba=>&[("A",3),("B",2),("G",1),("R",0)],_=>return Err(ExrError::Unsupported("EXR export format"))};
        let mut channels=selectors.iter().map(|(name,_)|ExrChannel{name:(*name).to_owned(),perceptually_linear:false,data:match options.output_type{
            ExrOutputType::Half=>ExrChannelData::Half(Vec::with_capacity(pixels)),ExrOutputType::Float=>ExrChannelData::Float(Vec::with_capacity(pixels)),
        }}).collect::<Vec<_>>();
        for y in 0..h{for x in 0..w{
            let rgba=image.texel(x as u32,y as u32,0)?;
            for (channel,&(_,i)) in channels.iter_mut().zip(selectors){
                match &mut channel.data{
                    ExrChannelData::Half(v)=>v.push(Float16::encode(rgba[i]as f64,false).map_err(|_|ExrError::Unsupported("EXR half output range"))?.0),
                    ExrChannelData::Float(v)=>v.push(rgba[i]),
                    ExrChannelData::Uint(_)=>return Err(ExrError::Invalid),
                }
            }
        }}
        let window=ExrWindow{min:options.origin,max:[options.origin[0].checked_add(w as i32-1).ok_or(ExrError::Limit)?,options.origin[1].checked_add(h as i32-1).ok_or(ExrError::Limit)?]};
        let record=ExrImage{data_window:window,display_window:window,line_order:options.line_order,compression:options.compression,storage:ExrStorage::Scanline,channels,attributes:BTreeMap::new()};
        self.parse_image(&record,options.compression,options.line_order)
    }
    /// Write original raw channel words, including arbitrary named channels,
    /// data/display windows, and bounded opaque header metadata. No numeric
    /// changes to raw channel values; PIZ/B44/DWA/PXR24 encoding is not supplied.
    pub fn parse_image(&self,image:&ExrImage,compression:ExrCompression,line_order:ExrLineOrder)->Result<Vec<u8>,ExrError>{
        if image.storage!=ExrStorage::Scanline||line_order==ExrLineOrder::RandomY{return Err(ExrError::Unsupported("EXR scanline-only export"));}
        let code=match compression{ExrCompression::None=>0,ExrCompression::Rle=>1,ExrCompression::Zips=>2,ExrCompression::Zip=>3,_=>return Err(ExrError::Unsupported("EXR export compression"))};
        let [width,height]=image.data_window.dimensions()?;image.display_window.dimensions()?;
        let pixels=width.checked_mul(height).filter(|&n|n<=MAX_PIXELS&&width<=8192&&height<=8192).ok_or(ExrError::Limit)?;
        if image.channels.is_empty()||image.channels.len()>32||pixels.checked_mul(image.channels.len()).filter(|&n|n<=MAX_SAMPLES).is_none(){return Err(ExrError::Limit);}
        let mut channels=image.channels.iter().collect::<Vec<_>>();channels.sort_by(|a,b|a.name.cmp(&b.name));
        if channels.windows(2).any(|c|c[0].name==c[1].name)||channels.iter().any(|c|!name_ok(&c.name)||c.data.len()!=pixels){return Err(ExrError::Invalid);}
        let row_bytes=channels.iter().try_fold(0usize,|n,c|n.checked_add(width.checked_mul(scalar_size(&c.data))?)).ok_or(ExrError::Limit)?;
        let mut channel_list=Vec::new();let mut long_names=false;
        for c in &channels{
            long_names|=c.name.len()>31;channel_list.extend_from_slice(c.name.as_bytes());channel_list.push(0);
            channel_list.extend_from_slice(&sample_type(&c.data).to_le_bytes());channel_list.extend_from_slice(&[u8::from(c.perceptually_linear),0,0,0]);
            channel_list.extend_from_slice(&1i32.to_le_bytes());channel_list.extend_from_slice(&1i32.to_le_bytes());
        }
        channel_list.push(0);
        if image.attributes.len()>1024{return Err(ExrError::Limit);}
        let mut bytes=0usize;for (name,a) in &image.attributes{
            if !name_ok(name)||!name_ok(&a.type_name){return Err(ExrError::Invalid);}
            bytes=bytes.checked_add(name.len()+a.type_name.len()).and_then(|n|n.checked_add(a.bytes.len())).filter(|&n|n<=MAX_HEADER).ok_or(ExrError::Limit)?;
        }
        let mut attrs=image.attributes.clone();
        attrs.insert("channels".to_owned(),attribute("chlist",channel_list));
        attrs.insert("compression".to_owned(),attribute("compression",vec![code]));
        attrs.insert("lineOrder".to_owned(),attribute("lineOrder",vec![if line_order==ExrLineOrder::IncreasingY{0}else{1}]));
        attrs.insert("dataWindow".to_owned(),attribute("box2i",window_bytes(image.data_window)));
        attrs.insert("displayWindow".to_owned(),attribute("box2i",window_bytes(image.display_window)));
        attrs.entry("pixelAspectRatio".to_owned()).or_insert_with(||attribute("float",1.0f32.to_le_bytes().to_vec()));
        attrs.entry("screenWindowWidth".to_owned()).or_insert_with(||attribute("float",1.0f32.to_le_bytes().to_vec()));
        attrs.entry("screenWindowCenter".to_owned()).or_insert_with(||attribute("v2f",vec![0;8]));
        for key in ["pixelAspectRatio","screenWindowWidth"]{
            let a=attrs.get(key).ok_or(ExrError::Invalid)?;
            if a.type_name!="float"{return Err(ExrError::Invalid);}
            let v=f32::from_le_bytes(a.bytes.as_slice().try_into().map_err(|_|ExrError::Invalid)?);if !v.is_finite()||v<=0.0{return Err(ExrError::Invalid);}
        }
        let center=attrs.get("screenWindowCenter").ok_or(ExrError::Invalid)?;
        if center.type_name!="v2f"||center.bytes.len()!=8||center.bytes.chunks_exact(4).any(|p|!f32::from_le_bytes(p.try_into().unwrap_or([0;4])).is_finite()){return Err(ExrError::Invalid);}
        if attrs.contains_key("tiles"){return Err(ExrError::Unsupported("EXR tiled export metadata"));}
        if let Some(a)=attrs.get("type"){if a.type_name!="string"||a.bytes.as_slice()!=b"scanlineimage".as_slice(){return Err(ExrError::Unsupported("EXR part metadata"));}}
        let rows=if compression==ExrCompression::Zip{16}else{1};let chunks=height.div_ceil(rows);
        if attrs.contains_key("chunkCount"){attrs.insert("chunkCount".to_owned(),attribute("int",(chunks as i32).to_le_bytes().to_vec()));}
        if attrs.len()>1024{return Err(ExrError::Limit);}
        for (name,a) in &attrs{long_names|=name.len()>31||a.type_name.len()>31;}
        let mut out=Vec::new();out.extend_from_slice(&20000630u32.to_le_bytes());
        out.extend_from_slice(&(2u32|if long_names{0x400}else{0}).to_le_bytes());
        for (name,a) in &attrs{header_attribute(&mut out,name,a)?;}
        if out.len()>=MAX_HEADER{return Err(ExrError::Limit);}out.push(0);
        let offset_table=out.len();out.resize(offset_table.checked_add(chunks*8).ok_or(ExrError::Limit)?,0);
        for slot in 0..chunks{
            let index=if line_order==ExrLineOrder::IncreasingY{slot}else{chunks-1-slot};
            let offset=out.len()as u64;let at=offset_table+index*8;out[at..at+8].copy_from_slice(&offset.to_le_bytes());
            let start=index*rows;let n=(height-start).min(rows);
            let mut raw=Vec::with_capacity(row_bytes.checked_mul(n).ok_or(ExrError::Limit)?);
            for y in start..start+n{for c in &channels{append_row(&mut raw,&c.data,y*width,width)?;}}
            if raw.len()!=row_bytes*n{return Err(ExrError::Invalid);}
            let encoded=pack(raw,compression)?;
            if out.len().checked_add(encoded.len()+8).filter(|&v|v<=MAX_BYTES).is_none(){return Err(ExrError::Limit);}
            let y=image.data_window.min[1].checked_add(start as i32).ok_or(ExrError::Limit)?;
            out.extend_from_slice(&y.to_le_bytes());out.extend_from_slice(&i32::try_from(encoded.len()).map_err(|_|ExrError::Limit)?.to_le_bytes());out.extend(encoded);
        }Ok(out)
    }
}
pub fn encode_exr_texture(image:&TextureImage,options:ExrExportOptions)->Result<Vec<u8>,ExrError>{EXRExporter::new().parse(image,options)}
