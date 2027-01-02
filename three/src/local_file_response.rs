//! Local native FileLoader response kinds. Reference: Three.js r188
//! src/loaders/FileLoader.js (329989c1) setResponseType for arraybuffer/text/
//! JSON. No DOM, Blob host object, MIME charset negotiation, path/URL fetch,
//! or execution of parsed content. The old raw FileLoader remains unchanged.
use crate::{
    json::{self,Json},FileLoader,ImportError,Loader,LoaderError,LoaderUtils,UtilsError,
};
use std::sync::Arc;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum FileResponseType{
    /// Original native raw-byte behavior, not a browser response stream.
    #[default]
    Bytes,
    Utf8Text,
    Json,
}

#[derive(Debug)]
pub enum LocalFileResponse{
    Bytes(Arc<[u8]>),
    Text(String),
    Json(LocalJsonDocument),
}

/// Read-only wrapper around the existing bounded native static JSON tree.
/// No second parser or script engine.
#[derive(Debug)]
pub struct LocalJsonDocument{root:Json}
impl LocalJsonDocument{
    pub fn root(&self)->LocalJsonView<'_>{LocalJsonView{value:&self.root}}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum LocalJsonKind{Null,Bool,Number,String,Array,Object}

/// Borrowed read-only JSON value. Neither strings nor object names are
/// interpreted as instructions, identifiers or external resources.
#[derive(Clone,Copy,Debug)]
pub struct LocalJsonView<'a>{value:&'a Json}
impl<'a> LocalJsonView<'a>{
    pub fn kind(self)->LocalJsonKind{
        match self.value{
            Json::Null=>LocalJsonKind::Null,Json::Bool(_)=>LocalJsonKind::Bool,
            Json::Number(_)=>LocalJsonKind::Number,Json::String(_)=>LocalJsonKind::String,
            Json::Array(_)=>LocalJsonKind::Array,Json::Object(_)=>LocalJsonKind::Object,
        }
    }
    pub fn get(self,key:&str)->Option<Self>{self.value.get(key).map(|value|Self{value})}
    pub fn at(self,index:usize)->Option<Self>{
        match self.value{Json::Array(values)=>values.get(index).map(|value|Self{value}),_=>None}
    }
    pub fn len(self)->Option<usize>{
        match self.value{Json::Array(values)=>Some(values.len()),Json::Object(values)=>Some(values.len()),_=>None}
    }
    pub fn is_empty(self)->Option<bool>{self.len().map(|n|n==0)}
    pub fn as_text(self)->Option<&'a str>{match self.value{Json::String(s)=>Some(s.as_str()),_=>None}}
    pub fn as_bool(self)->Option<bool>{match self.value{Json::Bool(b)=>Some(*b),_=>None}}
    pub fn as_number(self)->Option<f64>{match self.value{Json::Number(n)=>Some(*n),_=>None}}
    pub fn keys(self)->Option<impl ExactSizeIterator<Item=&'a str>+'a>{
        match self.value{Json::Object(values)=>Some(values.keys().map(String::as_str)),_=>None}
    }
}

fn decode_text(bytes:&[u8])->Result<&str,LoaderError>{
    LoaderUtils::decode_text(bytes).map_err(|e|match e{
        UtilsError::Limit=>LoaderError::Limit,
        UtilsError::InvalidUtf8=>LoaderError::InvalidUtf8,
        _=>LoaderError::Malformed{line:0},
    })
}
impl FileLoader{
    /// Explicit local response interpretation. Raw byte responses retain the
    /// existing native cap. UTF-8 and JSON use the existing stricter 64 MiB
    /// bounds, initial BOM handling and JSON depth/value limits.
    pub fn parse_response(&self,bytes:&[u8],kind:FileResponseType)->Result<LocalFileResponse,LoaderError>{
        match kind{
            FileResponseType::Bytes=>Ok(LocalFileResponse::Bytes(self.parse(bytes)?)),
            FileResponseType::Utf8Text=>Ok(LocalFileResponse::Text(decode_text(bytes)?.to_owned())),
            FileResponseType::Json=>{
                let text=decode_text(bytes)?;
                let root=json::parse(text.as_bytes()).map_err(|e|match e{
                    ImportError::TooLarge=>LoaderError::Limit,
                    _=>LoaderError::Import(e),
                })?;
                Ok(LocalFileResponse::Json(LocalJsonDocument{root}))
            }
        }
    }
}

/// Explicit typed local loader for existing LoadingManager events and cache
/// operations. The default response is raw Bytes to preserve native behavior;
/// browser FileLoader's default is text.
#[derive(Clone,Copy,Debug,Default)]
pub struct FileResponseLoader{pub response_type:FileResponseType}
impl FileResponseLoader{
    pub fn new(response_type:FileResponseType)->Self{Self{response_type}}
    #[doc(alias="setResponseType")]
    pub fn set_response_type(&mut self,kind:FileResponseType)->&mut Self{
        self.response_type=kind;self
    }
    pub fn parse(&self,bytes:&[u8])->Result<LocalFileResponse,LoaderError>{
        FileLoader::new().parse_response(bytes,self.response_type)
    }
}
impl Loader for FileResponseLoader{
    type Output=LocalFileResponse;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{FileResponseLoader::parse(self,bytes)}
}

impl LocalJsonDocument{
    pub(crate) fn from_native(root:Json)->Self{Self{root}}
    pub(crate) fn native(&self)->&Json{&self.root}
}
