//! Offline resource-only subset of r188 ObjectLoader.parseImages,
//! parseTextures and parseMaterials. Caller provides explicit native Three
//! JSON records; no Scene/object execution, external URL, file or network
//! resolution. Immutable owned resources and stable Arc identities are
//! exposed for existing callers to compose their own native scenes.
use crate::{
    json::{self,Json}, LocalJsonDocument, LocalJsonView, LoaderError, MaterialLoader,
    MeshStandardMaterial, Source, SourceData, TexelData, Texture, TextureAssetRecord,
    ThreeJsonError,
};
use std::{collections::BTreeMap,sync::Arc};

const MAX_JSON_BYTES:usize=16*1024*1024;
const MAX_RECORDS:usize=4096;
const MAX_SOURCE_BYTES:usize=64*1024*1024;
const MAX_ID_BYTES:usize=4096;

fn invalid()->LoaderError{LoaderError::Malformed{line:0}}
fn record_error(error:ThreeJsonError)->LoaderError{
    match error{
        ThreeJsonError::TooLarge=>LoaderError::Limit,
        ThreeJsonError::UnsupportedFeature(_)=>LoaderError::Unsupported{line:0},
        _=>invalid(),
    }
}
fn req<'a>(j:&'a Json,key:&str)->Result<&'a Json,LoaderError>{j.get(key).ok_or_else(invalid)}
fn id(j:&Json,key:&str)->Result<String,LoaderError>{
    let s=req(j,key)?.string()?;
    if s.is_empty()||s.len()>MAX_ID_BYTES{return Err(LoaderError::InvalidKey);}
    Ok(s.to_owned())
}
fn take_array(root:&mut BTreeMap<String,Json>,key:&str)->Result<Vec<Json>,LoaderError>{
    match root.remove(key){
        None=>Ok(Vec::new()),Some(Json::Array(values))=>Ok(values),_=>Err(invalid()),
    }
}
fn local_image_value(j:&Json)->Result<(),LoaderError>{
    match j{
        Json::String(s) if s.starts_with("data:image/png;base64,")||s.starts_with("data:image/jpeg;base64,")=>Ok(()),
        Json::String(_)=>Err(LoaderError::Unsupported{line:0}),
        Json::Object(fields)=>{
            if fields.keys().any(|k|!matches!(k.as_str(),"width"|"height"|"type"|"data")){return Err(LoaderError::Unsupported{line:0});}
            if req(j,"width")?.uint()?==0||req(j,"height")?.uint()?==0{return Err(invalid());}
            if !matches!(req(j,"type")?.string()?,"Uint8Array"|"Uint8ClampedArray"|"Uint16Array"|"Float32Array"){
                return Err(LoaderError::Unsupported{line:0});
            }
            req(j,"data")?.array()?;
            Ok(())
        }
        _=>Err(invalid()),
    }
}
fn check_image(j:&Json)->Result<(),LoaderError>{
    match req(j,"url")?{
        Json::Array(faces)=>{
            if faces.len()!=6{return Err(invalid());}
            for face in faces{local_image_value(face)?;}
            Ok(())
        }
        image=>local_image_value(image),
    }
}
fn image_bytes(image:&crate::TextureImage)->Result<usize,LoaderError>{
    match &image.data{
        TexelData::U8(v)=>Some(v.len()),
        TexelData::U16(v)=>v.len().checked_mul(2),
        TexelData::F32(v)=>v.len().checked_mul(4),
    }.ok_or(LoaderError::Limit)
}
fn source_bytes(source:&Source)->Result<usize,LoaderError>{
    match &source.data{
        SourceData::Image(image)=>image_bytes(image),
        SourceData::Cube(images)=>images.iter().try_fold(0usize,|n,image|n.checked_add(image_bytes(image)?).ok_or(LoaderError::Limit)),
        _=>Err(LoaderError::Unsupported{line:0}),
    }
}

/// Immutable local texture/material asset collection. Retained JSON source
/// and material records are passive authoring data; typed textures and
/// materials have been parsed by the existing native validators. Referenced
/// images share a native Source Arc by (image UUID, format), and textures
/// share an Arc by texture UUID. No global cache is installed.
#[derive(Debug)]
pub struct LocalAssetLibrary{
    metadata:Option<LocalJsonDocument>,
    images:BTreeMap<String,LocalJsonDocument>,
    image_ids:Vec<String>,
    texture_records:BTreeMap<String,TextureAssetRecord>,
    textures:BTreeMap<String,Arc<Texture>>,
    texture_ids:Vec<String>,
    material_records:BTreeMap<String,LocalJsonDocument>,
    materials:BTreeMap<String,Arc<MeshStandardMaterial>>,
    material_ids:Vec<String>,
}
impl LocalAssetLibrary{
    /// Parse a resource-only object with optional metadata, images,
    /// textures and materials arrays. Scene/object/geometries/animation
    /// payloads are outside this interface. No custom factories are invoked.
    pub fn parse(bytes:&[u8])->Result<Self,LoaderError>{
        if bytes.len()>MAX_JSON_BYTES{return Err(LoaderError::Limit);}
        let Json::Object(mut root)=json::parse(bytes)? else{return Err(invalid());};
        if root.keys().any(|k|!matches!(k.as_str(),"metadata"|"images"|"textures"|"materials")){
            return Err(LoaderError::Unsupported{line:0});
        }
        let metadata=match root.remove("metadata"){
            None=>None,Some(value@Json::Object(_))=>Some(LocalJsonDocument::from_native(value)),_=>return Err(invalid()),
        };
        let image_records=take_array(&mut root,"images")?;
        let texture_records=take_array(&mut root,"textures")?;
        let material_records=take_array(&mut root,"materials")?;
        if image_records.len().checked_add(texture_records.len()).and_then(|n|n.checked_add(material_records.len()))
            .filter(|&n|n<=MAX_RECORDS).is_none(){return Err(LoaderError::Limit);}
        let mut library=Self{
            metadata,images:BTreeMap::new(),image_ids:Vec::new(),texture_records:BTreeMap::new(),
            textures:BTreeMap::new(),texture_ids:Vec::new(),material_records:BTreeMap::new(),
            materials:BTreeMap::new(),material_ids:Vec::new(),
        };
        for record in image_records{
            // The source descriptor has no pixel format until referenced by
            // a texture. Unreferenced images remain validated local record
            // shapes, not decoded pixels.
            let name=id(&record,"uuid")?;
            check_image(&record)?;
            if library.images.contains_key(&name){return Err(invalid());}
            library.image_ids.push(name.clone());
            library.images.insert(name,LocalJsonDocument::from_native(record));
        }
        let mut cached_sources:BTreeMap<(String,usize),Arc<Source>>=BTreeMap::new();
        let mut decoded_bytes=0usize;
        for record in texture_records{
            let name=id(&record,"uuid")?;
            if library.texture_records.contains_key(&name){return Err(invalid());}
            let source_id=id(&record,"image")?;
            let format=crate::texture_json::pixel_format(&record).map_err(record_error)?;
            let key=(source_id.clone(),req(&record,"format")?.uint()?);
            let source=if let Some(cached)=cached_sources.get(&key){Arc::clone(cached)}else{
                let image=library.images.get(&source_id).ok_or_else(invalid)?;
                let (source,decoded_id)=Source::from_three_json_value(image.native(),format).map_err(record_error)?;
                if decoded_id!=source_id{return Err(invalid());}
                decoded_bytes=decoded_bytes.checked_add(source_bytes(&source)?).filter(|&n|n<=MAX_SOURCE_BYTES).ok_or(LoaderError::Limit)?;
                let source=Arc::new(source);
                cached_sources.insert(key,Arc::clone(&source));
                source
            };
            let entry=TextureAssetRecord::from_three_json_value(record,source,&source_id).map_err(record_error)?;
            if entry.uuid!=name{return Err(invalid());}
            // Descriptor clones retain the same owned Arc<Source>. The
            // material table will always get the same Arc<Texture> per ID.
            let texture=Arc::new(entry.texture.clone());
            library.texture_ids.push(name.clone());
            library.textures.insert(name.clone(),texture);
            library.texture_records.insert(name,entry);
        }
        for record in material_records{
            let name=id(&record,"uuid")?;
            if library.materials.contains_key(&name){return Err(invalid());}
            let kind=req(&record,"type")?.string()?;
            if matches!(kind,"ShaderMaterial"|"RawShaderMaterial"|"NodeMaterial"){
                return Err(LoaderError::Unsupported{line:0});
            }
            let mut text=String::new();
            crate::instanced_geometry_record::write_json(&record,&mut text,0).map_err(record_error)?;
            let material=MaterialLoader::new().parse_with_textures(text.as_bytes(),&library.textures)?;
            library.material_ids.push(name.clone());
            library.materials.insert(name.clone(),Arc::new(material));
            library.material_records.insert(name,LocalJsonDocument::from_native(record));
        }
        Ok(library)
    }

    pub fn image_ids(&self)->&[String]{&self.image_ids}
    pub fn texture_ids(&self)->&[String]{&self.texture_ids}
    pub fn material_ids(&self)->&[String]{&self.material_ids}
    pub fn metadata(&self)->Option<LocalJsonView<'_>>{self.metadata.as_ref().map(LocalJsonDocument::root)}
    pub fn image_record(&self,uuid:&str)->Option<LocalJsonView<'_>>{self.images.get(uuid).map(LocalJsonDocument::root)}
    pub fn texture_record(&self,uuid:&str)->Option<&TextureAssetRecord>{self.texture_records.get(uuid)}
    pub fn texture(&self,uuid:&str)->Option<&Arc<Texture>>{self.textures.get(uuid)}
    pub fn material_record(&self,uuid:&str)->Option<LocalJsonView<'_>>{self.material_records.get(uuid).map(LocalJsonDocument::root)}
    pub fn material(&self,uuid:&str)->Option<&Arc<MeshStandardMaterial>>{self.materials.get(uuid)}
    /// Feed directly to existing MaterialLoader/ObjectLoader explicit texture
    /// input without repeating image decode or losing shared texture identity.
    pub fn texture_table(&self)->&BTreeMap<String,Arc<Texture>>{&self.textures}
    pub fn material_table(&self)->&BTreeMap<String,Arc<MeshStandardMaterial>>{&self.materials}

    /// Write the immutable accepted local asset collection. Original passive
    /// source/material JSON is retained, while native TextureAssetRecord
    /// writes its validated descriptor plus userData. Authored array order
    /// and resource IDs remain intact; this is not byte-for-byte JSON identity.
    pub fn to_three_json(&self)->Result<String,ThreeJsonError>{
        let mut out=String::from("{");
        if let Some(meta)=&self.metadata{
            out.push_str("\"metadata\":");crate::instanced_geometry_record::write_json(meta.native(),&mut out,1)?;out.push(',');
        }
        out.push_str("\"images\":[");
        for(i,id)in self.image_ids.iter().enumerate(){
            if i!=0{out.push(',');}
            let image=self.images.get(id).ok_or(ThreeJsonError::Invalid)?;
            crate::instanced_geometry_record::write_json(image.native(),&mut out,2)?;
        }
        out.push_str("],\"textures\":[");
        for(i,id)in self.texture_ids.iter().enumerate(){
            if i!=0{out.push(',');}
            let texture=self.texture_records.get(id).ok_or(ThreeJsonError::Invalid)?;
            let record=texture.to_three_json()?;
            if out.len().checked_add(record.len()).is_none_or(|n|n>MAX_JSON_BYTES){return Err(ThreeJsonError::TooLarge);}
            out.push_str(&record);
        }
        out.push_str("],\"materials\":[");
        for(i,id)in self.material_ids.iter().enumerate(){
            if i!=0{out.push(',');}
            let material=self.material_records.get(id).ok_or(ThreeJsonError::Invalid)?;
            crate::instanced_geometry_record::write_json(material.native(),&mut out,2)?;
        }
        out.push_str("]}");
        if out.len()>MAX_JSON_BYTES{return Err(ThreeJsonError::TooLarge);}
        Ok(out)
    }
}

/// Explicit per-source native serialization choices and passive JSON metadata
/// for constructing a resource-only local library from owned Rust handles.
/// Absent source encodings use the original raw typed-array serializer.
#[derive(Debug,Default)]
pub struct LocalAssetExportOptions<'a>{
    pub source_encodings:BTreeMap<String,crate::ImageDataUrlEncoding>,
    pub texture_user_data:BTreeMap<String,&'a LocalJsonDocument>,
    pub metadata:Option<&'a LocalJsonDocument>,
}
fn export_id(id:&str)->Result<(),ThreeJsonError>{
    if id.is_empty()||id.len()>MAX_ID_BYTES{Err(ThreeJsonError::Invalid)}else{Ok(())}
}
fn append_local_record(out:&mut String,record:&str)->Result<(),ThreeJsonError>{
    if out.len().checked_add(record.len()).is_none_or(|n|n>MAX_JSON_BYTES){return Err(ThreeJsonError::TooLarge);}
    out.push_str(record);Ok(())
}
impl LocalAssetLibrary{
    /// Construct a local resource library from existing procedural Rust
    /// handles without losing their Arc identities. The raw source records
    /// are serialized/parsed as passive JSON once, but pixel arrays are not
    /// decoded into another native TextureImage. Static record validators
    /// remain active; textures/materials used by scenes retain the original
    /// supplied Arcs rather than normalized descriptor copies.
    ///
    /// Only raw source encoding is admitted here, so a lossy codec cannot
    /// make a stored image differ from the original in-memory samples.
    /// Ordinary static serialization (e.g. material hex colors) keeps its
    /// existing precision and format limits.
    pub fn from_native(
        sources:&BTreeMap<String,Arc<Source>>,
        textures:&BTreeMap<String,Arc<Texture>>,
        materials:&BTreeMap<String,Arc<MeshStandardMaterial>>,
        options:&LocalAssetExportOptions<'_>,
    )->Result<Self,ThreeJsonError>{
        if !options.source_encodings.is_empty(){
            return Err(ThreeJsonError::UnsupportedFeature("native library requires raw source records"));
        }
        let mut ids=std::collections::BTreeSet::new();
        for key in sources.keys().chain(textures.keys()).chain(materials.keys()){
            if !ids.insert(key.as_str()){return Err(ThreeJsonError::Invalid);}
        }
        let serialized=Self::export_native(sources,textures,materials,options)?;
        let Json::Object(mut root)=json::parse(serialized.as_bytes()).map_err(|_|ThreeJsonError::Invalid)? else{
            return Err(ThreeJsonError::Invalid);
        };
        let err=|e:LoaderError|match e{
            LoaderError::Limit=>ThreeJsonError::TooLarge,
            LoaderError::Unsupported{..}=>ThreeJsonError::UnsupportedFeature("native library record"),
            _=>ThreeJsonError::Invalid,
        };
        let metadata=match root.remove("metadata"){
            None=>None,Some(value@Json::Object(_))=>Some(LocalJsonDocument::from_native(value)),_=>return Err(ThreeJsonError::Invalid),
        };
        let image_records=take_array(&mut root,"images").map_err(err)?;
        let texture_records=take_array(&mut root,"textures").map_err(err)?;
        let material_records=take_array(&mut root,"materials").map_err(err)?;
        let mut library=Self{
            metadata,images:BTreeMap::new(),image_ids:Vec::new(),texture_records:BTreeMap::new(),
            textures:BTreeMap::new(),texture_ids:Vec::new(),material_records:BTreeMap::new(),
            materials:BTreeMap::new(),material_ids:Vec::new(),
        };
        for record in image_records{
            let name=id(&record,"uuid").map_err(err)?;
            check_image(&record).map_err(err)?;
            if !sources.contains_key(&name)||library.images.contains_key(&name){return Err(ThreeJsonError::Invalid);}
            library.image_ids.push(name.clone());
            library.images.insert(name,LocalJsonDocument::from_native(record));
        }
        for record in texture_records{
            let name=id(&record,"uuid").map_err(err)?;
            let source_id=id(&record,"image").map_err(err)?;
            let source=sources.get(&source_id).ok_or(ThreeJsonError::Invalid)?;
            let texture=textures.get(&name).ok_or(ThreeJsonError::Invalid)?;
            if !Arc::ptr_eq(source,&texture.source)||library.textures.contains_key(&name){return Err(ThreeJsonError::Invalid);}
            // Validate the authored descriptor with the already owned source;
            // no Source::from_three_json_value or codec decoding is involved.
            let mut entry=TextureAssetRecord::from_three_json_value(record,Arc::clone(source),&source_id)?;
            if entry.uuid!=name{return Err(ThreeJsonError::Invalid);}
            entry.texture=(**texture).clone();
            library.texture_ids.push(name.clone());
            library.texture_records.insert(name.clone(),entry);
            library.textures.insert(name,Arc::clone(texture));
        }
        for record in material_records{
            let name=id(&record,"uuid").map_err(err)?;
            let material=materials.get(&name).ok_or(ThreeJsonError::Invalid)?;
            if library.materials.contains_key(&name){return Err(ThreeJsonError::Invalid);}
            let kind=req(&record,"type").map_err(err)?.string().map_err(|_|ThreeJsonError::Invalid)?;
            if matches!(kind,"ShaderMaterial"|"RawShaderMaterial"|"NodeMaterial"){
                return Err(ThreeJsonError::UnsupportedFeature("native library material type"));
            }
            let mut text=String::new();
            crate::instanced_geometry_record::write_json(&record,&mut text,0)?;
            MaterialLoader::new().parse_with_textures(text.as_bytes(),&library.textures).map_err(err)?;
            library.material_ids.push(name.clone());
            library.material_records.insert(name.clone(),LocalJsonDocument::from_native(record));
            library.materials.insert(name,Arc::clone(material));
        }
        if library.images.len()!=sources.len()||library.textures.len()!=textures.len()||library.materials.len()!=materials.len(){
            return Err(ThreeJsonError::Invalid);
        }
        Ok(library)
    }

    /// Native construction counterpart of the resource-only parse method.
    /// The caller supplies explicit UUID tables; Arc identity determines
    /// both texture-to-source and material-to-texture associations. Texture
    /// and Source records remain independently encoded, with optional passive
    /// texture userData and library metadata. Deterministic order is by UUID.
    /// No external resources, scene execution, or dynamic material factories.
    pub fn export_native(
        sources:&BTreeMap<String,Arc<Source>>,
        textures:&BTreeMap<String,Arc<Texture>>,
        materials:&BTreeMap<String,Arc<MeshStandardMaterial>>,
        options:&LocalAssetExportOptions<'_>,
    )->Result<String,ThreeJsonError>{
        if sources.len().checked_add(textures.len()).and_then(|n|n.checked_add(materials.len()))
            .filter(|&n|n<=MAX_RECORDS).is_none(){return Err(ThreeJsonError::TooLarge);}
        if options.source_encodings.len()>MAX_RECORDS||options.texture_user_data.len()>MAX_RECORDS{
            return Err(ThreeJsonError::TooLarge);
        }
        for id in options.source_encodings.keys(){
            if !sources.contains_key(id){return Err(ThreeJsonError::Invalid);}
        }
        for (id,data) in &options.texture_user_data{
            if !textures.contains_key(id)||!matches!(data.native(),Json::Object(_)){return Err(ThreeJsonError::Invalid);}
        }

        let mut source_ids=std::collections::HashMap::<usize,&str>::with_capacity(sources.len());
        let mut source_total=0usize;
        for (id,source) in sources{
            export_id(id)?;
            let identity=Arc::as_ptr(source)as usize;
            if source_ids.insert(identity,id.as_str()).is_some(){
                return Err(ThreeJsonError::UnsupportedFeature("ambiguous native source UUID identity"));
            }
            let decoded=source_bytes(source).map_err(|error|match error{
                LoaderError::Limit=>ThreeJsonError::TooLarge,
                _=>ThreeJsonError::UnsupportedFeature("native export source kind"),
            })?;
            source_total=source_total.checked_add(decoded).filter(|&n|n<=MAX_SOURCE_BYTES).ok_or(ThreeJsonError::TooLarge)?;
        }
        // Prepare texture pointer UUID lookup only once for the entire
        // material table, rather than rescanning every texture per material.
        let texture_ids=crate::material_texture_record::registered_texture_ids(textures)?;

        let mut out=String::from("{");
        if let Some(meta)=options.metadata{
            if !matches!(meta.native(),Json::Object(_)){return Err(ThreeJsonError::Invalid);}
            out.push_str("\"metadata\":");crate::instanced_geometry_record::write_json(meta.native(),&mut out,1)?;out.push(',');
        }
        out.push_str("\"images\":[");
        for(i,(id,source))in sources.iter().enumerate(){
            if i!=0{out.push(',');}
            let record=if let Some(&encoding)=options.source_encodings.get(id){
                source.to_three_json_encoded(id,encoding)?
            }else{source.to_three_json(id)?};
            append_local_record(&mut out,&record)?;
        }
        out.push_str("],\"textures\":[");
        for(i,(id,texture))in textures.iter().enumerate(){
            if i!=0{out.push(',');}
            let identity=Arc::as_ptr(&texture.source)as usize;
            let source=source_ids.get(&identity).ok_or(ThreeJsonError::UnsupportedFeature("texture source not registered"))?;
            let mut record=texture.to_three_json(id,source)?;
            if let Some(data)=options.texture_user_data.get(id){
                if !record.ends_with('}'){return Err(ThreeJsonError::Invalid);}
                record.pop();record.push_str(",\"userData\":");
                crate::instanced_geometry_record::write_json(data.native(),&mut record,1)?;
                record.push('}');
                if record.len()>8*1024*1024{return Err(ThreeJsonError::TooLarge);}
            }
            append_local_record(&mut out,&record)?;
        }
        out.push_str("],\"materials\":[");
        for(i,(id,material))in materials.iter().enumerate(){
            if i!=0{out.push(',');}
            export_id(id)?;
            let record=material.to_three_json_record_with_texture_ids(id,&texture_ids)?;
            append_local_record(&mut out,&record)?;
        }
        out.push_str("]}");
        if out.len()>MAX_JSON_BYTES{return Err(ThreeJsonError::TooLarge);}
        Ok(out)
    }
}
