//! Static authored geometry metadata adapter, independent of the native
//! runtime geometry representation. Source: Three.js r188
//! src/loaders/BufferGeometryLoader.js (7fb0d706): name/userData,
//! data.boundingSphere and legacy groups/drawcalls/offsets.
//! Authored bounds are passive metadata, never trusted runtime culling bounds.
use crate::{
    json::{self,Json},BufferGeometryData,BufferGeometryLoader,LoaderError,
    LocalJsonDocument,Sphere,ThreeJsonError,Vector3,
};
use std::collections::BTreeMap;

const MAX_METADATA_BYTES:usize=16*1024*1024;
const MAX_NAME:usize=4096;

fn invalid()->LoaderError{LoaderError::Malformed{line:0}}
fn object_mut(j:&mut Json)->Result<&mut BTreeMap<String,Json>,LoaderError>{
    match j{Json::Object(map)=>Ok(map),_=>Err(invalid())}
}
fn data_mut(root:&mut Json)->Result<&mut BTreeMap<String,Json>,LoaderError>{
    let map=object_mut(root)?;
    if map.contains_key("data"){object_mut(map.get_mut("data").ok_or_else(invalid)?)}else{Ok(map)}
}
fn text(j:&Json,key:&str)->Result<Option<String>,LoaderError>{
    let Some(value)=j.get(key)else{return Ok(None);};
    let value=value.string()?;
    if value.len()>MAX_NAME{return Err(LoaderError::Limit);}
    Ok(Some(value.to_owned()))
}
fn f32_value(j:&Json)->Result<f32,LoaderError>{
    let n=j.number()? as f32;
    if !n.is_finite(){return Err(LoaderError::NonFinite{line:0});}
    Ok(n)
}
fn authored_sphere(d:&Json)->Result<Option<Sphere>,LoaderError>{
    let Some(sphere)=d.get("boundingSphere")else{return Ok(None);};
    let center=sphere.get("center").ok_or_else(invalid)?.array()?;
    if center.len()!=3{return Err(invalid());}
    let center=Vector3::new(f32_value(&center[0])?,f32_value(&center[1])?,f32_value(&center[2])?);
    let radius=f32_value(sphere.get("radius").ok_or_else(invalid)?)?;
    // Negative finite radius can represent an authored empty sphere. This
    // record does not claim that the sphere encloses the geometry.
    Ok(Some(Sphere::new(center,radius)))
}

/// Ordinary native geometry plus optional passive authoring metadata.
/// No new fields or semantics are imposed on the existing BufferGeometryData.
#[derive(Debug)]
pub struct GeometryAssetRecord{
    pub geometry:BufferGeometryData,
    pub uuid:Option<String>,
    pub name:Option<String>,
    pub authored_bounding_sphere:Option<Sphere>,
    pub user_data:Option<LocalJsonDocument>,
}
impl GeometryAssetRecord{
    /// Recompute a native sphere from actual geometry data when needed.
    /// This intentionally does not consult authored_bounding_sphere.
    pub fn compute_bounding_sphere(&self)->Result<Sphere,crate::AttributeError>{
        self.geometry.compute_bounding_sphere()
    }

    /// Serialize an ordinary standalone BufferGeometry record, preserving
    /// authoring fields. The caller's fallback UUID is used only when the
    /// imported record did not contain one.
    pub fn to_three_json_record(&self,fallback_uuid:&str)->Result<String,ThreeJsonError>{
        if self.name.as_ref().is_some_and(|n|n.len()>MAX_NAME)
            ||self.uuid.as_ref().is_some_and(|id|id.is_empty()||id.len()>MAX_NAME)
        {return Err(ThreeJsonError::Invalid);}
        let uuid=self.uuid.as_deref().unwrap_or(fallback_uuid);
        let base=self.geometry.to_three_json_record(uuid)?;
        if base.len()>MAX_METADATA_BYTES{return Err(ThreeJsonError::TooLarge);}
        let mut root=json::parse(base.as_bytes()).map_err(|_|ThreeJsonError::Invalid)?;
        if let Some(name)=&self.name{
            object_mut(&mut root).map_err(|_|ThreeJsonError::Invalid)?.insert("name".into(),Json::String(name.clone()));
        }
        if let Some(sphere)=self.authored_bounding_sphere{
            if !sphere.center.is_finite()||!sphere.radius.is_finite(){return Err(ThreeJsonError::Invalid);}
            let center=Json::Array(vec![
                Json::Number(f64::from(sphere.center.x)),
                Json::Number(f64::from(sphere.center.y)),
                Json::Number(f64::from(sphere.center.z)),
            ]);
            let object=Json::Object(BTreeMap::from([
                ("center".into(),center),
                ("radius".into(),Json::Number(f64::from(sphere.radius))),
            ]));
            data_mut(&mut root).map_err(|_|ThreeJsonError::Invalid)?.insert("boundingSphere".into(),object);
        }
        let mut out=String::new();
        crate::instanced_geometry_record::write_json(&root,&mut out,0)?;
        if let Some(data)=&self.user_data{
            if !matches!(data.native(),Json::Object(_)){return Err(ThreeJsonError::Invalid);}
            if !out.ends_with('}'){return Err(ThreeJsonError::Invalid);}
            out.pop();
            out.push_str(",\"userData\":");
            crate::instanced_geometry_record::write_json(data.native(),&mut out,1)?;
            out.push('}');
        }
        if out.len()>MAX_METADATA_BYTES{return Err(ThreeJsonError::TooLarge);}
        Ok(out)
    }
}
impl BufferGeometryLoader{
    /// Preserve metadata of an ordinary BufferGeometry JSON record and parse
    /// the existing native geometry subset. Supported legacy groups are
    /// normalized using source precedence groups > drawcalls > offsets, with
    /// default materialIndex zero when omitted. Instanced record data should
    /// use parse_instanced_record instead.
    pub fn parse_asset_record(&self,bytes:&[u8])->Result<GeometryAssetRecord,LoaderError>{
        if bytes.len()>MAX_METADATA_BYTES{return Err(LoaderError::Limit);}
        let mut root=json::parse(bytes)?;
        if root.get("type").map(|v|v.string()).transpose()?.is_some_and(|s|s!="BufferGeometry")
            ||root.get("isInstancedBufferGeometry").is_some()||root.get("instanceCount").is_some()
        {return Err(LoaderError::Unsupported{line:0});}
        let uuid=text(&root,"uuid")?;
        if uuid.as_ref().is_some_and(|s|s.is_empty()){return Err(invalid());}
        let name=text(&root,"name")?;
        let authored_bounding_sphere=authored_sphere(root.get("data").unwrap_or(&root))?;
        let user_data=match object_mut(&mut root)?.remove("userData"){
            None=>None,
            Some(value@Json::Object(_))=>Some(LocalJsonDocument::from_native(value)),
            _=>return Err(invalid()),
        };
        let data=data_mut(&mut root)?;
        if !data.contains_key("groups"){
            if let Some(legacy)=data.remove("drawcalls").or_else(||data.remove("offsets")){
                data.insert("groups".into(),legacy);
            }
        }
        if let Some(groups)=data.get_mut("groups"){
            let Json::Array(groups)=groups else{return Err(invalid());};
            for group in groups{
                object_mut(group)?.entry("materialIndex".into()).or_insert(Json::Number(0.0));
            }
        }
        let geometry=BufferGeometryLoader::parse_geometry_value(&root)?;
        Ok(GeometryAssetRecord{geometry,uuid,name,authored_bounding_sphere,user_data})
    }
}
