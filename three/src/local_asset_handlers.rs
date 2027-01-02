//! Typed caller-owned local asset parser routing. Reference: pinned r188
//! src/loaders/LoadingManager.js addHandler/removeHandler/getHandler, and
//! MaterialLoader.registerMaterial/ObjectLoader.registerGeometry.
//! No path/URL resolution, regex execution, embedded scripts, or network I/O;
//! only the caller's explicitly installed Rust parser sees caller-supplied bytes.
use crate::{
    json::{self,Json}, BufferGeometryData, BufferGeometryLoader, Loader, LoaderError,
    LoadingEvent, LoadingManager, MaterialLoader, MaterialPatch, MeshStandardMaterial,
    Texture,
};
use std::{collections::BTreeMap,fmt,sync::Arc};

const MAX_KEY_BYTES:usize=4096;
const MAX_LOCAL_INPUT:usize=256*1024*1024;
const MAX_HANDLERS:usize=256;

fn check_key(key:&str)->Result<(),LoaderError>{
    if key.is_empty()||key.len()>MAX_KEY_BYTES{return Err(LoaderError::InvalidKey);}
    Ok(())
}
fn check_bytes(bytes:&[u8])->Result<(),LoaderError>{
    if bytes.len()>MAX_LOCAL_INPUT{return Err(LoaderError::Limit);}
    Ok(())
}

/// Match against an opaque, caller-supplied identifier, not a resolved path.
/// Native suffix matching replaces JavaScript RegExp execution.
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum LocalAssetMatch{
    Exact(String),
    Suffix{suffix:String,ascii_case_insensitive:bool},
}
impl LocalAssetMatch{
    fn validate(&self)->Result<(),LoaderError>{
        match self{Self::Exact(v)=>check_key(v),Self::Suffix{suffix,..}=>check_key(suffix)}
    }
    fn matches(&self,key:&str)->bool{
        match self{
            Self::Exact(v)=>v==key,
            Self::Suffix{suffix,ascii_case_insensitive:false}=>key.ends_with(suffix),
            Self::Suffix{suffix,ascii_case_insensitive:true}=>{
                key.as_bytes().len().checked_sub(suffix.len())
                    .and_then(|n|key.as_bytes().get(n..))
                    .is_some_and(|tail|tail.eq_ignore_ascii_case(suffix.as_bytes()))
            }
        }
    }
}

/// Opaque registration handle, valid only within the owning registry.
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct LocalAssetHandlerId(u64);

type LocalParser<T>=Box<dyn Fn(&[u8])->Result<T,LoaderError>+Send+Sync+'static>;
struct Entry<T>{id:LocalAssetHandlerId,matcher:LocalAssetMatch,parse:LocalParser<T>}

/// First-match local parser registry. All handlers produce a single statically
/// known output T; heterogeneous JavaScript Loader instances are not silently
/// erased into unrelated result types.
pub struct LocalAssetHandlerRegistry<T>{
    entries:Vec<Entry<T>>,
    next:u64,
}
impl<T> fmt::Debug for LocalAssetHandlerRegistry<T>{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
        f.debug_struct("LocalAssetHandlerRegistry").field("len",&self.entries.len()).finish()
    }
}
impl<T> Default for LocalAssetHandlerRegistry<T>{
    fn default()->Self{Self{entries:Vec::new(),next:0}}
}
impl<T> LocalAssetHandlerRegistry<T>{
    pub fn new()->Self{Self::default()}
    pub fn len(&self)->usize{self.entries.len()}
    pub fn is_empty(&self)->bool{self.entries.is_empty()}

    #[doc(alias="addHandler")]
    pub fn add_handler<L>(&mut self,matcher:LocalAssetMatch,loader:L)->Result<LocalAssetHandlerId,LoaderError>
    where L:Loader<Output=T>+Send+Sync+'static{
        self.add_parser(matcher,move |bytes|loader.parse(bytes))
    }
    pub fn add_parser<F>(&mut self,matcher:LocalAssetMatch,parser:F)->Result<LocalAssetHandlerId,LoaderError>
    where F:Fn(&[u8])->Result<T,LoaderError>+Send+Sync+'static{
        matcher.validate()?;
        if self.entries.len()>=MAX_HANDLERS{return Err(LoaderError::Limit);}
        let next=self.next.checked_add(1).ok_or(LoaderError::Limit)?;
        let id=LocalAssetHandlerId(next);
        self.entries.push(Entry{id,matcher,parse:Box::new(parser)});
        self.next=next;
        Ok(id)
    }

    #[doc(alias="removeHandler")]
    pub fn remove_handler(&mut self,id:LocalAssetHandlerId)->bool{
        if let Some(index)=self.entries.iter().position(|e|e.id==id){
            self.entries.remove(index);true
        }else{false}
    }
    pub fn clear(&mut self)->&mut Self{self.entries.clear();self}

    #[doc(alias="getHandler")]
    pub fn get_handler(&self,key:&str)->Result<Option<LocalAssetHandlerId>,LoaderError>{
        check_key(key)?;
        Ok(self.entries.iter().find(|e|e.matcher.matches(key)).map(|e|e.id))
    }
    /// Exact class-name lookup for native standalone typed JSON records.
    /// Suffix registrations do not participate in class dispatch.
    pub fn get_exact_handler(&self,name:&str)->Result<Option<LocalAssetHandlerId>,LoaderError>{
        check_key(name)?;
        Ok(self.entries.iter().find(|e|matches!(&e.matcher,LocalAssetMatch::Exact(v) if v==name)).map(|e|e.id))
    }
    pub fn parse(&self,id:LocalAssetHandlerId,bytes:&[u8])->Result<T,LoaderError>{
        check_bytes(bytes)?;
        let e=self.entries.iter().find(|e|e.id==id).ok_or(LoaderError::InvalidKey)?;
        (e.parse)(bytes)
    }

    pub fn parse_for_key(&self,key:&str,bytes:&[u8])->Result<T,LoaderError>{
        let id=self.get_handler(key)?.ok_or(LoaderError::Unsupported{line:0})?;
        self.parse(id,bytes)
    }

    /// Route explicit local bytes through an existing manager lifecycle.
    /// An absent handler or failed parser produces a single terminal error
    /// event, rather than silently resolving an external resource.
    pub fn load_for_key(
        &self,manager:&mut LoadingManager,key:&str,bytes:&[u8],mut on_event:impl FnMut(&LoadingEvent)
    )->Result<T,LoaderError>{
        let size=Some(bytes.len());
        let(ticket,start)=manager.item_start(key,size)?;
        on_event(&start);
        let result=self.parse_for_key(key,bytes);
        let terminal=match &result{
            Ok(_)=>manager.item_end(ticket,size)?,
            Err(error)=>manager.item_error(ticket,error.clone(),size)?,
        };
        on_event(&terminal);
        result
    }
}

fn type_name(j:&Json)->Result<&str,LoaderError>{
    let name=j.get("type").ok_or(LoaderError::Malformed{line:0})?.string()?;
    check_key(name)?;
    Ok(name)
}

impl MaterialLoader{
    /// Native standalone material record registration: explicitly installed
    /// exact-class factories return the existing typed native material
    /// descriptor. If none is installed, use ordinary built-in parsing.
    /// Factories capture any application-provided texture data themselves;
    /// the explicit texture table applies to the built-in fallback.
    pub fn parse_with_registered_types(
        &self,bytes:&[u8],textures:&BTreeMap<String,Arc<Texture>>,
        registry:&LocalAssetHandlerRegistry<MeshStandardMaterial>,
    )->Result<MeshStandardMaterial,LoaderError>{
        check_bytes(bytes)?;
        let doc=json::parse(bytes)?;
        if let Some(id)=registry.get_exact_handler(type_name(&doc)?)?{
            let mut material=registry.parse(id,bytes)?;
            material.set_values(MaterialPatch::default()).map_err(|_|LoaderError::Malformed{line:0})?;
            Ok(material)
        }else{
            self.parse_with_textures(bytes,textures)
        }
    }
}

impl BufferGeometryLoader{
    /// Static constructor-record dispatch; exact registered types resolve
    /// to validated BufferGeometryData. Ordinary named geometry records use
    /// the existing built-in decoder. Does not install dynamic constructors
    /// into ObjectLoader scene execution or the runtime renderer.
    pub fn parse_record_with_registered_types(
        &self,bytes:&[u8],registry:&LocalAssetHandlerRegistry<BufferGeometryData>,
    )->Result<BufferGeometryData,LoaderError>{
        check_bytes(bytes)?;
        let doc=json::parse(bytes)?;
        let data=if let Some(id)=registry.get_exact_handler(type_name(&doc)?)?{
            registry.parse(id,bytes)?
        }else{
            crate::loaders::parse_geometry_record(&doc)?
        };
        data.validate().map_err(|_|LoaderError::Malformed{line:0})?;
        Ok(data)
    }
}
