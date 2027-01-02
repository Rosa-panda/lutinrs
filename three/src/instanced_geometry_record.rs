//! Static per-instance attribute records, separate from vertex-rate geometry.
//! Reference: pinned r188 src/loaders/BufferGeometryLoader.js and
//! src/core/{InstancedBufferAttribute,InstancedInterleavedBuffer,
//! InstancedBufferGeometry}.js. Native storage owns unpacked typed attributes;
//! renderer upload/draw, morph animation and shared interleaved identity are
//! not part of this local JSON contract.
use crate::{
    json::{self, Json},
    AttributeData, BufferGeometryLoader, InstancedBufferGeometry, LoaderError,
    ThreeJsonError,
};
use std::{collections::BTreeMap, fmt::Write};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCALARS: usize = 16_777_216;
const MAX_ATTRIBUTES: usize = 256;
fn invalid() -> LoaderError { LoaderError::Malformed { line: 0 } }
fn object_mut(j: &mut Json) -> Result<&mut BTreeMap<String, Json>, LoaderError> {
    match j { Json::Object(map) => Ok(map), _ => Err(invalid()) }
}
fn data_mut(root: &mut Json) -> Result<&mut BTreeMap<String, Json>, LoaderError> {
    let map=object_mut(root)?;
    if map.contains_key("data") {
        object_mut(map.get_mut("data").ok_or_else(invalid)?)
    } else {
        Ok(map)
    }
}
fn attrs_mut(root: &mut Json) -> Result<&mut BTreeMap<String, Json>, LoaderError> {
    object_mut(data_mut(root)?.get_mut("attributes").ok_or_else(invalid)?)
}
fn req<'a>(j: &'a Json, key: &str) -> Result<&'a Json, LoaderError> {
    j.get(key).ok_or_else(invalid)
}

/// One native packed typed attribute read at a rate of mesh_per_attribute
/// consecutive instances per attribute row.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceAttributeRecord {
    pub data: AttributeData,
    pub mesh_per_attribute: usize,
}
impl InstanceAttributeRecord {
    pub fn new(data: AttributeData, mesh_per_attribute: usize) -> Result<Self, LoaderError> {
        let value=Self{data,mesh_per_attribute};
        value.capacity()?;
        Ok(value)
    }

    pub fn capacity(&self) -> Result<u32, LoaderError> {
        if self.mesh_per_attribute==0 || self.mesh_per_attribute>u32::MAX as usize {
            return Err(invalid());
        }
        let count=self.data.count().checked_mul(self.mesh_per_attribute).ok_or(LoaderError::Limit)?;
        u32::try_from(count).map_err(|_|LoaderError::Limit)
    }

    pub fn row_for_instance(&self,instance:u32) -> Result<usize, LoaderError> {
        if instance>=self.capacity()? { return Err(invalid()); }
        Ok(instance as usize/self.mesh_per_attribute)
    }

    pub fn to_three_json(&self) -> Result<String, ThreeJsonError> {
        self.capacity().map_err(|_|ThreeJsonError::Invalid)?;
        let ordinary=match &self.data {
            AttributeData::F32(v)=>v.to_three_json(), AttributeData::F64(v)=>v.to_three_json(),
            AttributeData::F16(v)=>v.to_three_json(), AttributeData::U8(v)=>v.to_three_json(),
            AttributeData::U8Clamped(v)=>v.to_three_json(), AttributeData::U16(v)=>v.to_three_json(),
            AttributeData::U32(v)=>v.to_three_json(), AttributeData::I8(v)=>v.to_three_json(),
            AttributeData::I16(v)=>v.to_three_json(), AttributeData::I32(v)=>v.to_three_json(),
        }?;
        let body=ordinary.strip_suffix('}').ok_or(ThreeJsonError::Invalid)?;
        Ok(format!("{body},\"isInstancedBufferAttribute\":true,\"meshPerAttribute\":{}}}",self.mesh_per_attribute))
    }
}

/// Native static JSON record with independent vertex- and instance-rate
/// channels. Interleaved source storage is intentionally unpacked, retaining
/// scalar type, normalization and usage, not source buffer sharing.
#[derive(Clone, Debug, PartialEq)]
pub struct InstancedGeometryRecord {
    pub geometry: InstancedBufferGeometry,
    pub instance_attributes: BTreeMap<String, InstanceAttributeRecord>,
}
impl InstancedGeometryRecord {
    pub fn new(geometry:InstancedBufferGeometry,instance_attributes:BTreeMap<String,InstanceAttributeRecord>) -> Result<Self, LoaderError> {
        let record=Self{geometry,instance_attributes};
        record.validate()?;
        Ok(record)
    }

    pub fn validate(&self)->Result<(),LoaderError>{
        self.geometry.geometry.validate().map_err(|_|invalid())?;
        let base=&self.geometry.geometry;
        if self.instance_attributes.len().checked_add(base.attributes.len()).filter(|&n|n<=MAX_ATTRIBUTES).is_none(){
            return Err(LoaderError::Limit);
        }
        let mut count=base.index.as_ref().map_or(0,Vec::len);
        for data in base.attributes.values().chain(base.morph_attributes.values().flatten()){
            count=count.checked_add(data.count().checked_mul(data.item_size()).ok_or(LoaderError::Limit)?).ok_or(LoaderError::Limit)?;
        }
        for (name,attribute) in &self.instance_attributes{
            if name.is_empty()||name.len()>4096||base.attributes.contains_key(name)||base.morph_attributes.contains_key(name){return Err(invalid());}
            attribute.capacity()?;
            count=count.checked_add(attribute.data.count().checked_mul(attribute.data.item_size()).ok_or(LoaderError::Limit)?).ok_or(LoaderError::Limit)?;
        }
        if count>MAX_SCALARS{return Err(LoaderError::Limit);}
        Ok(())
    }

    /// Min capacity across all instance-rate attributes, None when the
    /// geometry has no such attributes. This mirrors the source draw limit,
    /// without pretending that renderer-owned instance count is unbounded.
    pub fn available_instance_count(&self)->Result<Option<u32>,LoaderError>{
        let mut count=None;
        for a in self.instance_attributes.values(){
            let cap=a.capacity()?;
            count=Some(count.map_or(cap,|n:u32|n.min(cap)));
        }
        Ok(count)
    }

    pub fn effective_instance_count(&self)->Result<Option<u32>,LoaderError>{
        let available=self.available_instance_count()?;
        Ok(match (self.geometry.instance_count,available){
            (Some(n),Some(cap))=>Some(n.min(cap)),
            (n,None)|(None,n)=>n,
        })
    }

    /// Encodes all instance-rate channels as packed InstancedBufferAttribute
    /// records. Native unpacking of interleaved data makes a packed output
    /// lossless at the typed attribute row level, not at the JS identity level.
    pub fn to_three_json_record(&self,uuid:&str)->Result<String,ThreeJsonError>{
        self.validate().map_err(|_|ThreeJsonError::Invalid)?;
        let base=self.geometry.to_three_json_record(uuid)?;
        if base.len()>MAX_BYTES{return Err(ThreeJsonError::TooLarge);}
        let mut encoded_total=base.len();
        let mut root=json::parse(base.as_bytes()).map_err(|_|ThreeJsonError::Invalid)?;
        let attrs=attrs_mut(&mut root).map_err(|_|ThreeJsonError::Invalid)?;
        for (name,attribute) in &self.instance_attributes{
            let encoded=attribute.to_three_json()?;
            encoded_total=encoded_total.checked_add(encoded.len()).and_then(|n|n.checked_add(name.len())).filter(|&n|n<=MAX_BYTES).ok_or(ThreeJsonError::TooLarge)?;
            let item=json::parse(encoded.as_bytes()).map_err(|_|ThreeJsonError::Invalid)?;
            if attrs.insert(name.clone(),item).is_some(){return Err(ThreeJsonError::Invalid);}
        }
        let mut out=String::new();
        write_json(&root,&mut out,0)?;
        Ok(out)
    }
}

// Private serializer for the native, already-parsed asset record. No host
// handles or arbitrary runtime values; bounds are checked while writing.
pub(crate) fn write_json(j:&Json,out:&mut String,depth:usize)->Result<(),ThreeJsonError>{
    if depth>=128||out.len()>MAX_BYTES{return Err(ThreeJsonError::TooLarge);}
    match j{
        Json::Null=>out.push_str("null"),
        Json::Bool(b)=>out.push_str(if *b{"true"}else{"false"}),
        Json::Number(n)=>{if !n.is_finite(){return Err(ThreeJsonError::Invalid);}write!(out,"{n}").map_err(|_|ThreeJsonError::TooLarge)?;},
        Json::String(s)=>out.push_str(&crate::three_json::quote(s)),
        Json::Array(values)=>{
            out.push('[');for(i,v)in values.iter().enumerate(){if i!=0{out.push(',');}write_json(v,out,depth+1)?;}out.push(']');
        }
        Json::Object(values)=>{
            out.push('{');for(i,(name,v))in values.iter().enumerate(){if i!=0{out.push(',');}out.push_str(&crate::three_json::quote(name));out.push(':');write_json(v,out,depth+1)?;}out.push('}');
        }
    }
    if out.len()>MAX_BYTES{return Err(ThreeJsonError::TooLarge);}
    Ok(())
}

impl BufferGeometryLoader {
    /// Decode explicit r188 instance-rate packed and interleaved attributes,
    /// leaving vertex-rate validation on the existing ordinary loader path.
    pub fn parse_instanced_record(&self,bytes:&[u8])->Result<InstancedGeometryRecord,LoaderError>{
        if bytes.len()>MAX_BYTES{return Err(LoaderError::Limit);}
        let mut root=json::parse(bytes)?;
        let flag=root.get("isInstancedBufferGeometry").map(|v|v.boolean()).transpose()?.unwrap_or(false);
        if !flag&&root.get("type").and_then(|v|v.string().ok())!=Some("InstancedBufferGeometry"){return Err(invalid());}
        let count=match root.get("instanceCount"){None|Some(Json::Null)=>None,Some(v)=>Some(u32::try_from(v.uint()?).map_err(|_|LoaderError::Limit)?)};
        let entries=std::mem::take(attrs_mut(&mut root)?);
        if entries.len()>MAX_ATTRIBUTES{return Err(LoaderError::Limit);}
        let mut instance_attributes=BTreeMap::new();
        let mut vertex=BTreeMap::new();
        let mut remaining=MAX_SCALARS;
        let d=root.get("data").unwrap_or(&root);
        for(name,mut record)in entries{
            let direct=record.get("isInstancedBufferAttribute").map(|v|v.boolean()).transpose()?.unwrap_or(false);
            let interleaved=record.get("isInterleavedBufferAttribute").map(|v|v.boolean()).transpose()?.unwrap_or(false);
            if direct&&interleaved{return Err(invalid());}
            let interleaved_rate=if interleaved{
                let buffer=req(d,"interleavedBuffers")?.get(req(&record,"data")?.string()?).ok_or_else(invalid)?;
                buffer.get("isInstancedInterleavedBuffer").map(|v|v.boolean()).transpose()?.unwrap_or(false)
            }else{false};
            let value=if direct{
                let rate=record.get("meshPerAttribute").map(|v|v.uint()).transpose()?.unwrap_or(1);
                let map=object_mut(&mut record)?;
                map.remove("isInstancedBufferAttribute");map.remove("meshPerAttribute");
                let data=crate::loaders::attribute(&record)?;
                remaining=remaining.checked_sub(data.count().checked_mul(data.item_size()).ok_or(LoaderError::Limit)?).ok_or(LoaderError::Limit)?;
                InstanceAttributeRecord::new(data,rate)?
            }else if interleaved_rate{
                let (data,rate)=crate::buffer_json::decode_instanced_interleaved(d,&record,&mut remaining)?;
                InstanceAttributeRecord::new(data,rate)?
            }else{
                vertex.insert(name,record);continue;
            };
            instance_attributes.insert(name,value);
        }
        *attrs_mut(&mut root)?=vertex;
        let base=BufferGeometryLoader::parse_geometry_value(&root)?;
        let geometry=InstancedBufferGeometry::new(base,count).map_err(|_|invalid())?;
        InstancedGeometryRecord::new(geometry,instance_attributes)
    }
}
