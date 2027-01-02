//! Native r188 attribute records and bounded local interleaved decoding.
//! References pinned src/core/{BufferAttribute,InterleavedBuffer,
//! InterleavedBufferAttribute,InstancedBufferAttribute,InstancedBufferGeometry}.
//! Shared ArrayBuffer records contain canonical little-endian u32 words;
//! native BufferGeometryData owns packed attribute arrays after decoding.
use crate::{json::Json,three_json::quote,AttributeData,AttributeScalar,BufferAttribute,BufferUsage,Float16,InstancedBufferAttribute,InstancedBufferGeometry,InstancedInterleavedBuffer,InterleavedBuffer,InterleavedBufferAttribute,LoaderError,ThreeJsonError as E,Uint8Clamped};
use std::fmt::Write;
const MAX_SCALARS:usize=750_000;
const MAX_BYTES:usize=16*1024*1024;
fn usage(v:BufferUsage)->usize{match v{BufferUsage::Static=>35044,BufferUsage::Dynamic=>35048,BufferUsage::Stream=>35040}}
pub(crate) fn read_usage(v:Option<&Json>)->Result<BufferUsage,LoaderError>{
    match v.map(|v|v.uint()).transpose()?.unwrap_or(35044){35044=>Ok(BufferUsage::Static),35048=>Ok(BufferUsage::Dynamic),35040=>Ok(BufferUsage::Stream),_=>Err(LoaderError::Unsupported{line:0})}
}
/// Explicit ordinary storage scalar codec for native Three geometry records.
pub trait BufferJsonScalar:AttributeScalar{
    const TYPED_ARRAY:&'static str;
    const BYTE_WIDTH:usize;
    fn append_le(self,out:&mut Vec<u8>);
    fn read_le(bytes:&[u8])->Option<Self>;
}
macro_rules! number_scalar{($($ty:ty,$name:literal),+$(,)?)=>{$(
    impl BufferJsonScalar for $ty{
        const TYPED_ARRAY:&'static str=$name;
        const BYTE_WIDTH:usize=std::mem::size_of::<Self>();
        fn append_le(self,out:&mut Vec<u8>){out.extend_from_slice(&self.to_le_bytes());}
        fn read_le(bytes:&[u8])->Option<Self>{Some(Self::from_le_bytes(bytes.try_into().ok()?))}
    }
)+};}
number_scalar!(u8,"Uint8Array",i8,"Int8Array",u16,"Uint16Array",i16,"Int16Array",u32,"Uint32Array",i32,"Int32Array",f32,"Float32Array",f64,"Float64Array");
impl BufferJsonScalar for Uint8Clamped{
    const TYPED_ARRAY:&'static str="Uint8ClampedArray";const BYTE_WIDTH:usize=1;
    fn append_le(self,out:&mut Vec<u8>){out.push(self.0);}
    fn read_le(bytes:&[u8])->Option<Self>{if bytes.len()==1{Some(Self(bytes[0]))}else{None}}
}
impl BufferJsonScalar for Float16{
    const TYPED_ARRAY:&'static str="Float16Array";const BYTE_WIDTH:usize=2;
    fn append_le(self,out:&mut Vec<u8>){out.extend_from_slice(&self.0.to_le_bytes());}
    fn read_le(bytes:&[u8])->Option<Self>{Some(Self(u16::from_le_bytes(bytes.try_into().ok()?)))}
}
fn id(v:&str)->Result<(),E>{if v.is_empty()||v.len()>4096{Err(E::Invalid)}else{Ok(())}}
fn packed_record<T:BufferJsonScalar>(a:&BufferAttribute<T>,extra:&str)->Result<String,E>{
    if a.array().len()>MAX_SCALARS||a.name.len()>4096{return Err(E::TooLarge);}
    let mut s=format!("{{\"itemSize\":{},\"type\":{},\"array\":[",a.item_size(),quote(T::TYPED_ARRAY));
    for(i,v)in a.array().iter().copied().enumerate(){
        let value=v.decode(false);if !value.is_finite(){return Err(E::Invalid);}if i!=0{s.push(',');}
        write!(&mut s,"{value:e}").map_err(|_|E::TooLarge)?;
        if s.len()>MAX_BYTES{return Err(E::TooLarge);}
    }
    write!(&mut s,"],\"normalized\":{},\"name\":{},\"usage\":{},\"gpuType\":1015{extra}}}",a.normalized(),quote(&a.name),usage(a.usage())).map_err(|_|E::TooLarge)?;
    Ok(s)
}
impl<T:BufferJsonScalar> BufferAttribute<T>{
    pub fn to_three_json(&self)->Result<String,E>{packed_record(self,"")}
}
impl<T:BufferJsonScalar> InstancedBufferAttribute<T>{
    pub fn to_three_json(&self)->Result<String,E>{packed_record(&self.attribute,&format!(",\"isInstancedBufferAttribute\":true,\"meshPerAttribute\":{}",self.mesh_per_attribute()))}
}
/// ObjectLoader-compatible external record pieces. The caller installs
/// array_words under array_key in arrayBuffers, buffer_json under buffer_uuid
/// in interleavedBuffers, and attribute records separately.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct InterleavedJsonRecord{pub buffer_uuid:String,pub array_key:String,pub buffer_json:String,pub array_words:Vec<u32>}
fn interleaved<T:BufferJsonScalar>(b:&InterleavedBuffer<T>,buffer_uuid:&str,array_key:&str,extra:&str)->Result<InterleavedJsonRecord,E>{
    id(buffer_uuid)?;id(array_key)?;let n=b.array().len();
    if n>MAX_SCALARS||T::BYTE_WIDTH==0||T::BYTE_WIDTH>8{return Err(E::TooLarge);}
    let bytes=n.checked_mul(T::BYTE_WIDTH).filter(|&n|n<=MAX_BYTES).ok_or(E::TooLarge)?;
    // Upstream serializes a Uint32Array view of the exact array bytes. Never
    // introduce padded trailing elements or change the logical stride.
    if bytes%4!=0{return Err(E::UnsupportedFeature("interleaved source byte length not divisible by four"));}
    let mut raw=Vec::with_capacity(bytes);
    for value in b.array().iter().copied(){if !value.decode(false).is_finite(){return Err(E::Invalid);}value.append_le(&mut raw);}
    if raw.len()!=bytes{return Err(E::Invalid);}
    let words=raw.chunks_exact(4).map(|p|u32::from_le_bytes([p[0],p[1],p[2],p[3]])).collect();
    let buffer_json=format!("{{\"uuid\":{},\"buffer\":{},\"type\":{},\"stride\":{},\"usage\":{}{extra}}}",quote(buffer_uuid),quote(array_key),quote(T::TYPED_ARRAY),b.stride(),usage(b.usage()));
    Ok(InterleavedJsonRecord{buffer_uuid:buffer_uuid.to_owned(),array_key:array_key.to_owned(),buffer_json,array_words:words})
}
impl<T:BufferJsonScalar> InterleavedBuffer<T>{
    pub fn to_three_json(&self,buffer_uuid:&str,array_key:&str)->Result<InterleavedJsonRecord,E>{interleaved(self,buffer_uuid,array_key,"")}
}
impl<T:BufferJsonScalar> InstancedInterleavedBuffer<T>{
    pub fn to_three_json(&self,buffer_uuid:&str,array_key:&str)->Result<InterleavedJsonRecord,E>{
        interleaved(&self.buffer,buffer_uuid,array_key,&format!(",\"isInstancedInterleavedBuffer\":true,\"meshPerAttribute\":{}",self.mesh_per_attribute()))
    }
}
impl InterleavedBufferAttribute{
    pub fn to_three_json(&self,buffer_uuid:&str)->Result<String,E>{
        id(buffer_uuid)?;Ok(format!("{{\"isInterleavedBufferAttribute\":true,\"itemSize\":{},\"data\":{},\"offset\":{},\"normalized\":{}}}",self.item_size(),quote(buffer_uuid),self.offset(),self.normalized()))
    }
}
impl InstancedBufferGeometry{
    pub fn to_three_json_record(&self,uuid:&str)->Result<String,E>{
        let json=self.geometry.to_three_json_record(uuid)?;
        let mut json=json;
        let marker="\"type\":\"BufferGeometry\"";
        let at=json.rfind(marker).ok_or(E::Invalid)?;
        json.replace_range(at..at+marker.len(),"\"type\":\"InstancedBufferGeometry\"");
        let body=json.strip_suffix('}').ok_or(E::Invalid)?;
        let count=self.instance_count.map(|v|v.to_string()).unwrap_or_else(||"null".into());
        Ok(format!("{body},\"instanceCount\":{count},\"isInstancedBufferGeometry\":true}}"))
    }
}
fn required<'a>(j:&'a Json,key:&str)->Result<&'a Json,LoaderError>{j.get(key).ok_or(LoaderError::Malformed{line:0})}
fn extract<T:BufferJsonScalar>(raw:&[u8],stride:usize,offset:usize,size:usize,normalized:bool,usage:BufferUsage,remaining:&mut usize)->Result<BufferAttribute<T>,LoaderError>{
    let width=T::BYTE_WIDTH;let row=stride.checked_mul(width).filter(|&n|n>0).ok_or(LoaderError::Limit)?;
    if raw.len()%row!=0||offset.checked_add(size).filter(|&n|n<=stride).is_none()||size==0{return Err(LoaderError::Malformed{line:0});}
    let count=raw.len()/row;
    let n=count.checked_mul(size).ok_or(LoaderError::Limit)?;*remaining=remaining.checked_sub(n).ok_or(LoaderError::Limit)?;
    let mut out=Vec::new();out.try_reserve_exact(n).map_err(|_|LoaderError::Limit)?;
    for bytes in raw.chunks_exact(row){
        for chunk in bytes[offset*width..(offset+size)*width].chunks_exact(width){
            let v=T::read_le(chunk).ok_or(LoaderError::Malformed{line:0})?;
            if !v.decode(false).is_finite(){return Err(LoaderError::NonFinite{line:0});}out.push(v);
        }
    }
    let mut result=BufferAttribute::new(out,size,normalized).map_err(|_|LoaderError::Malformed{line:0})?;result.set_usage(usage);Ok(result)
}
pub(crate) fn decode_interleaved(d:&Json,a:&Json,remaining:&mut usize)->Result<AttributeData,LoaderError>{
    decode_interleaved_inner(d,a,remaining,false).map(|(data,_)|data)
}
pub(crate) fn decode_instanced_interleaved(d:&Json,a:&Json,remaining:&mut usize)->Result<(AttributeData,usize),LoaderError>{
    decode_interleaved_inner(d,a,remaining,true)
}
fn decode_interleaved_inner(d:&Json,a:&Json,remaining:&mut usize,instance_rate:bool)->Result<(AttributeData,usize),LoaderError>{
    if a.get("isInstancedBufferAttribute").is_some()||!required(a,"isInterleavedBufferAttribute")?.boolean()?{return Err(LoaderError::Unsupported{line:0});}
    let uuid=required(a,"data")?.string()?;
    let b=required(d,"interleavedBuffers")?.get(uuid).ok_or(LoaderError::Malformed{line:0})?;
    let rate=if instance_rate{
        if !required(b,"isInstancedInterleavedBuffer")?.boolean()?{return Err(LoaderError::Malformed{line:0});}
        b.get("meshPerAttribute").map(|v|v.uint()).transpose()?.unwrap_or(1)
    }else{
        if b.get("isInstancedInterleavedBuffer").is_some()||b.get("meshPerAttribute").is_some(){return Err(LoaderError::Unsupported{line:0});}1
    };
    if rate==0{return Err(LoaderError::Malformed{line:0});}
    let key=required(b,"buffer")?.string()?;
    let arr=required(d,"arrayBuffers")?.get(key).ok_or(LoaderError::Malformed{line:0})?.array()?;
    let bytes=arr.len().checked_mul(4).filter(|&n|n<=MAX_BYTES).ok_or(LoaderError::Limit)?;
    // Charge repeated reference expansion work as well as the packed output.
    *remaining=remaining.checked_sub(arr.len()).ok_or(LoaderError::Limit)?;
    let mut raw=Vec::new();raw.try_reserve_exact(bytes).map_err(|_|LoaderError::Limit)?;
    for w in arr{let word=u32::try_from(w.uint()?).map_err(|_|LoaderError::Malformed{line:0})?;raw.extend_from_slice(&word.to_le_bytes());}
    let stride=required(b,"stride")?.uint()?;let offset=required(a,"offset")?.uint()?;let size=required(a,"itemSize")?.uint()?;
    let norm=a.get("normalized").map(|v|v.boolean()).transpose()?.unwrap_or(false);let u=read_usage(b.get("usage"))?;
    macro_rules! extract_as{($t:ty)=>{extract::<$t>(&raw,stride,offset,size,norm,u,remaining)?.into()};}
    let attribute=match required(b,"type")?.string()?{
        "Uint8Array"=>extract_as!(u8),"Uint8ClampedArray"=>extract_as!(Uint8Clamped),"Int8Array"=>extract_as!(i8),
        "Uint16Array"=>extract_as!(u16),"Int16Array"=>extract_as!(i16),"Uint32Array"=>extract_as!(u32),"Int32Array"=>extract_as!(i32),
        "Float16Array"=>extract_as!(Float16),"Float32Array"=>extract_as!(f32),"Float64Array"=>extract_as!(f64),
        _=>return Err(LoaderError::Unsupported{line:0}),
    };
    Ok((attribute,rate))
}
