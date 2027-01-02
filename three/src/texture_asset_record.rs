//! Standalone native Texture authoring record. Source reference: pinned r188
//! src/textures/Texture.js (3a7a2397), toJSON includes texture userData and
//! explicit Source UUID. Passive metadata is not a renderer descriptor,
//! script hook, or resource resolution mechanism.
use crate::{
    json::{self,Json}, LocalJsonDocument, Source, Texture, ThreeJsonError,
};
use std::sync::Arc;

const MAX_BYTES:usize=8*1024*1024;

/// A native typed Texture plus original authored resource IDs and passive
/// JSON user metadata. The existing Texture runtime struct is unchanged.
/// Existing texture format/type/backend compatibility checks remain active.
#[derive(Debug)]
pub struct TextureAssetRecord{
    pub texture:Texture,
    pub uuid:String,
    pub source_uuid:String,
    pub user_data:Option<LocalJsonDocument>,
}
impl TextureAssetRecord{
    /// Parse a standalone Texture descriptor referencing an explicitly
    /// supplied owned Source. The Source is never fetched; arbitrary JSON
    /// userData is only retained as an immutable local object.
    pub fn from_three_json(
        bytes:&[u8],source:Arc<Source>,source_uuid:&str,
    )->Result<Self,ThreeJsonError>{
        if bytes.len()>MAX_BYTES{return Err(ThreeJsonError::TooLarge);}
        let root=json::parse(bytes).map_err(|_|ThreeJsonError::Invalid)?;
        Self::from_three_json_value(root,source,source_uuid)
    }

    pub(crate) fn from_three_json_value(
        mut root:Json,source:Arc<Source>,source_uuid:&str,
    )->Result<Self,ThreeJsonError>{
        let Json::Object(fields)=&mut root else{return Err(ThreeJsonError::Invalid);};
        let user_data=match fields.remove("userData"){
            None=>None,
            Some(value@Json::Object(_))=>Some(LocalJsonDocument::from_native(value)),
            _=>return Err(ThreeJsonError::Invalid),
        };
        let (texture,uuid)=Texture::from_three_json_value(&root,source,source_uuid)?;
        Ok(Self{texture,uuid,source_uuid:source_uuid.to_owned(),user_data})
    }

    /// Serialize the current ordinary native descriptor and preserve the
    /// original UUID/source reference and optional passive userData object.
    /// This does not encode or replace the separately owned Source.
    pub fn to_three_json(&self)->Result<String,ThreeJsonError>{
        let mut text=self.texture.to_three_json(&self.uuid,&self.source_uuid)?;
        if let Some(data)=&self.user_data{
            if !matches!(data.native(),Json::Object(_))||!text.ends_with('}'){return Err(ThreeJsonError::Invalid);}
            text.pop();
            text.push_str(",\"userData\":");
            crate::instanced_geometry_record::write_json(data.native(),&mut text,1)?;
            text.push('}');
        }
        if text.len()>MAX_BYTES{return Err(ThreeJsonError::TooLarge);}
        Ok(text)
    }
}
