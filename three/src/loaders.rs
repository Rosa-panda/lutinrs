//! Local-buffer-only asset loading. No implicit file or network access.
//! Contract references: Three.js r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! src/loaders/{Loader,LoadingManager,Cache}.js and examples/jsm/loaders/{GLTFLoader,OBJLoader,STLLoader}.js.
//! This Rust subset uses explicit owned managers/caches and synchronous parsing.
use crate::{import_glb,BufferGeometry,GeometryError,ImportError,Scene,Vector2,Vector3};
use std::{collections::BTreeMap,fmt,sync::Arc};

const MAX_BYTES:usize=256*1024*1024;
const MAX_KEY_BYTES:usize=4096;
const MAX_PENDING:usize=4096;
const MAX_CACHED:usize=4096;
const MAX_VERTICES:usize=1_000_000;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum LoaderError{
    Limit, InvalidKey, UnknownTicket, MissingCachedAsset, InvalidUtf8,
    Malformed{line:usize}, Unsupported{line:usize}, NonFinite{line:usize},
    Geometry(GeometryError), Import(ImportError),
}
impl fmt::Display for LoaderError{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"asset loading error: {self:?}")}
}
impl std::error::Error for LoaderError{}
impl From<GeometryError> for LoaderError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<ImportError> for LoaderError{fn from(e:ImportError)->Self{Self::Import(e)}}
fn check_key(key:&str)->Result<(),LoaderError>{
    if key.is_empty()||key.len()>MAX_KEY_BYTES{return Err(LoaderError::InvalidKey)}Ok(())
}
fn check_bytes(bytes:&[u8])->Result<(),LoaderError>{
    if bytes.len()>MAX_BYTES{return Err(LoaderError::Limit)}Ok(())
}

/// A bounded caller-owned cache of immutable raw bytes. Entries are explicitly
/// installed; keys are opaque local identifiers and are never resolved as paths.
/// This cache is disabled by default and never creates a global mutable singleton.
#[derive(Clone,Debug)]
pub struct Cache{ pub enabled:bool, entries:BTreeMap<String,Arc<[u8]>>, used:usize, limit:usize }
impl Default for Cache{fn default()->Self{Self{enabled:false,entries:BTreeMap::new(),used:0,limit:MAX_BYTES}}}
impl Cache{
    pub fn new()->Self{Self::default()}
    pub fn with_byte_limit(limit:usize)->Result<Self,LoaderError>{
        if limit>MAX_BYTES{return Err(LoaderError::Limit)}
        Ok(Self{limit,..Self::default()})
    }
    pub fn len(&self)->usize{self.entries.len()}
    pub fn is_empty(&self)->bool{self.entries.is_empty()}
    /// Total bytes referenced by current entries, not process heap usage (external Arc clones can retain bytes).
    pub fn bytes(&self)->usize{self.used}
    pub fn add(&mut self,key:&str,bytes:Arc<[u8]>)->Result<(),LoaderError>{
        if !self.enabled{return Ok(())}
        check_key(key)?;
        let old=self.entries.get(key).map(|v|v.len());
        if old.is_none()&&self.entries.len()>=MAX_CACHED{return Err(LoaderError::Limit)}
        let used=(self.used-old.unwrap_or(0)).checked_add(bytes.len()).filter(|&n|n<=self.limit).ok_or(LoaderError::Limit)?;
        self.entries.insert(key.into(),bytes);self.used=used;Ok(())
    }
    pub fn get(&self,key:&str)->Option<Arc<[u8]>>{
        if self.enabled{self.entries.get(key).cloned()}else{None}
    }
    pub fn remove(&mut self,key:&str)->Option<Arc<[u8]>>{
        let old=self.entries.remove(key)?;
        self.used-=old.len();Some(old)
    }
    pub fn clear(&mut self){self.entries.clear();self.used=0;}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct LoadingTicket(u64);
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct LoadingProgress{pub started:u64,pub completed:u64,pub failed:u64}
impl LoadingProgress{
    pub fn in_flight(self)->u64{self.started.saturating_sub(self.completed)}
    /// All items have reached a terminal success or failure; not an assertion of success.
    pub fn is_idle(self)->bool{self.started==self.completed}
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum LoadingEventKind{Started,Finished,Failed(LoaderError)}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct LoadingEvent{
    pub key:String,
    pub progress:LoadingProgress,
    pub kind:LoadingEventKind,
    /// Size of the supplied byte buffer, if known. Not a transfer-rate estimate.
    pub input_bytes:Option<usize>,
}
/// Counts item lifecycle transitions, including failures as completed items.
/// A ticket must be ended exactly once. A manager can track overlapping manually
/// begun items; ordinary loaders call start/end synchronously.
#[derive(Debug,Default)]
pub struct LoadingManager{
    progress:LoadingProgress,
    next:u64,
    pending:BTreeMap<u64,String>,
}
impl LoadingManager{
    pub fn new()->Self{Self::default()}
    pub fn progress(&self)->LoadingProgress{self.progress}
    pub fn item_start(&mut self,key:&str,bytes:Option<usize>)->Result<(LoadingTicket,LoadingEvent),LoaderError>{
        check_key(key)?;
        if self.pending.len()>=MAX_PENDING{return Err(LoaderError::Limit)}
        let next=self.next.checked_add(1).ok_or(LoaderError::Limit)?;
        let total=self.progress.started.checked_add(1).ok_or(LoaderError::Limit)?;
        self.next=next;self.progress.started=total;self.pending.insert(next,key.to_owned());
        Ok((LoadingTicket(next),LoadingEvent{key:key.into(),progress:self.progress,kind:LoadingEventKind::Started,input_bytes:bytes}))
    }
    fn finish(&mut self,ticket:LoadingTicket,kind:LoadingEventKind,bytes:Option<usize>)->Result<LoadingEvent,LoaderError>{
        let key=self.pending.remove(&ticket.0).ok_or(LoaderError::UnknownTicket)?;
        self.progress.completed+=1;
        if matches!(&kind,LoadingEventKind::Failed(_)){self.progress.failed+=1;}
        Ok(LoadingEvent{key,progress:self.progress,kind,input_bytes:bytes})
    }
    pub fn item_end(&mut self,ticket:LoadingTicket,bytes:Option<usize>)->Result<LoadingEvent,LoaderError>{
        self.finish(ticket,LoadingEventKind::Finished,bytes)
    }
    /// Error and terminal transition are combined, so progress cannot get stuck
    /// after a parse failure. Do not call item_end again for this ticket.
    pub fn item_error(&mut self,ticket:LoadingTicket,error:LoaderError,bytes:Option<usize>)->Result<LoadingEvent,LoaderError>{
        self.finish(ticket,LoadingEventKind::Failed(error),bytes)
    }
    /// Reset cumulative counts only when no items are pending. Ticket numbers
    /// are not reset, preventing a stale ticket from matching a subsequent item.
    pub fn reset_progress(&mut self)->Result<(),LoaderError>{
        if !self.pending.is_empty(){return Err(LoaderError::Limit)}
        self.progress=LoadingProgress::default();Ok(())
    }
}
/// Concrete asset parsers implement this trait. A documented load operation
/// receives bytes explicitly and emits one start and one terminal event.
pub trait Loader{
    type Output;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>;
    fn load(&self,manager:&mut LoadingManager,key:&str,bytes:&[u8],mut on_event:impl FnMut(&LoadingEvent))->Result<Self::Output,LoaderError>{
        let size=Some(bytes.len());
        let(ticket,start)=manager.item_start(key,size)?;
        on_event(&start);
        let result=check_bytes(bytes).and_then(|_|self.parse(bytes));
        let event=match &result{
            Ok(_)=>manager.item_end(ticket,size)?,
            Err(error)=>manager.item_error(ticket,error.clone(),size)?,
        };
        on_event(&event);result
    }
    fn load_cached(&self,manager:&mut LoadingManager,cache:&Cache,key:&str,mut on_event:impl FnMut(&LoadingEvent))->Result<Self::Output,LoaderError>{
        if let Some(bytes)=cache.get(key){return self.load(manager,key,&bytes,on_event)}
        let(ticket,start)=manager.item_start(key,None)?;
        on_event(&start);
        let err=LoaderError::MissingCachedAsset;
        on_event(&manager.item_error(ticket,err.clone(),None)?);
        Err(err)
    }
}
/// Raw immutable local buffer loader. Parsing makes an owned byte copy.
#[derive(Clone,Copy,Debug,Default)]
pub struct FileLoader;
impl FileLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<Arc<[u8]>,LoaderError>{
        check_bytes(bytes)?;Ok(Arc::from(bytes))
    }
}
impl Loader for FileLoader{
    type Output=Arc<[u8]>;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{FileLoader::parse(self,bytes)}
    /// Cache hits share existing bytes rather than copying them.
    fn load_cached(&self,manager:&mut LoadingManager,cache:&Cache,key:&str,mut on_event:impl FnMut(&LoadingEvent))->Result<Self::Output,LoaderError>{
        let bytes=cache.get(key);let size=bytes.as_ref().map(|b|b.len());
        let(ticket,start)=manager.item_start(key,size)?;on_event(&start);
        match bytes{
            Some(bytes)=>{on_event(&manager.item_end(ticket,size)?);Ok(bytes)}
            None=>{let err=LoaderError::MissingCachedAsset;on_event(&manager.item_error(ticket,err.clone(),None)?);Err(err)}
        }
    }
}

/// Parse a static GLB using this crate's existing validated import contract.
/// Text glTF, resolving external resources, animation/texture/extension support
/// are not added by this wrapper; consult the GLB importer for its subset.
#[derive(Clone,Copy,Debug,Default)]
pub struct GLTFLoader;
impl GLTFLoader{
    pub fn new()->Self{Self}
    pub fn parse_json_with_buffers(&self,bytes:&[u8],buffers:&[Option<&[u8]>])->Result<Scene,LoaderError>{check_bytes(bytes)?;Ok(crate::import_gltf_json(bytes,buffers)?)}
    pub fn parse_glb_with_images(&self,bytes:&[u8],images:&[Option<crate::GltfImageInput<'_>>])->Result<Scene,LoaderError>{check_bytes(bytes)?;Ok(crate::import_glb_with_images(bytes,images)?)}
    pub fn parse_json_with_resources(&self,bytes:&[u8],buffers:&[Option<&[u8]>],images:&[Option<crate::GltfImageInput<'_>>])->Result<Scene,LoaderError>{
        check_bytes(bytes)?;Ok(crate::import_gltf_json_with_resources(bytes,buffers,images)?)
    }
    pub fn parse(&self,bytes:&[u8])->Result<Scene,LoaderError>{
        check_bytes(bytes)?;if bytes.starts_with(b"glTF"){Ok(import_glb(bytes)?)}else{Ok(crate::import_gltf_json(bytes,&[])?) }
    }
}
impl Loader for GLTFLoader{
    type Output=Scene;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{GLTFLoader::parse(self,bytes)}
}

fn number(s:Option<&str>,line:usize)->Result<f32,LoaderError>{
    let n=s.ok_or(LoaderError::Malformed{line})?.parse::<f32>().map_err(|_|LoaderError::Malformed{line})?;
    if !n.is_finite(){return Err(LoaderError::NonFinite{line})}Ok(n)
}
fn finite_unit(v:[f64;3],line:usize)->Result<Vector3,LoaderError>{
    let n=(v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt();
    if !n.is_finite()||n==0.0{return Err(LoaderError::Malformed{line})}
    Ok(Vector3::new((v[0]/n) as f32,(v[1]/n) as f32,(v[2]/n) as f32))
}
fn unit(v:Vector3,line:usize)->Result<Vector3,LoaderError>{finite_unit([v.x as f64,v.y as f64,v.z as f64],line)}
fn triangle_normal(p:[Vector3;3],line:usize)->Result<Vector3,LoaderError>{
    let diff=|a:Vector3,b:Vector3|[a.x as f64-b.x as f64,a.y as f64-b.y as f64,a.z as f64-b.z as f64];
    let a=diff(p[1],p[0]);let b=diff(p[2],p[0]);
    finite_unit([a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]],line)
}
fn obj_index(s:&str,len:usize,line:usize)->Result<usize,LoaderError>{
    let i=s.parse::<i64>().map_err(|_|LoaderError::Malformed{line})?;
    let i=if i>0{i-1}else if i<0{(len as i64).checked_add(i).ok_or(LoaderError::Malformed{line})?}else{return Err(LoaderError::Malformed{line})};
    if i<0||i>=len as i64{return Err(LoaderError::Malformed{line})}Ok(i as usize)
}
#[derive(Clone,Copy)]
struct ObjCorner{position:usize,uv:Option<usize>,normal:Option<usize>}
fn obj_corner(s:&str,p:usize,u:usize,n:usize,line:usize)->Result<ObjCorner,LoaderError>{
    let mut fields=s.split('/');
    let position=obj_index(fields.next().ok_or(LoaderError::Malformed{line})?,p,line)?;
    let uv=match fields.next(){Some(x) if !x.is_empty()=>Some(obj_index(x,u,line)?),_=>None};
    let normal=match fields.next(){Some(x) if !x.is_empty()=>Some(obj_index(x,n,line)?),_=>None};
    if fields.next().is_some(){return Err(LoaderError::Malformed{line})}
    Ok(ObjCorner{position,uv,normal})
}
/// Geometry-only subset of Wavefront OBJ: v/vt/vn, triangular faces, positive
/// and negative indices. Explicit normals are normalized, otherwise flat normals
/// are generated. All faces must consistently include or omit UVs. Object and
/// group labels are flattened; material directives, smoothing other than off,
/// polygon triangulation, vertex colors, lines and points are not supported.
#[derive(Clone,Copy,Debug,Default)]
pub struct OBJLoader;
impl OBJLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<BufferGeometry,LoaderError>{
        check_bytes(bytes)?;
        let src=std::str::from_utf8(bytes).map_err(|_|LoaderError::InvalidUtf8)?;
        let(mut positions,mut uvs,mut normals)=(Vec::<Vector3>::new(),Vec::<Vector2>::new(),Vec::<Vector3>::new());
        let mut out=BufferGeometry::new();
        let(mut with_uv,mut with_normal)=(None,None);
        for(line0,raw)in src.lines().enumerate(){
            let line=line0+1;let raw=raw.split('#').next().unwrap_or("");
            // Bound per-line processing even on a very large malformed face/directive.
            if raw.len()>64*1024{return Err(LoaderError::Limit)}
            let mut w=raw.split_whitespace();let Some(tag)=w.next()else{continue};
            match tag{
                "v"=>{
                    if positions.len()>=MAX_VERTICES{return Err(LoaderError::Limit)}
                    let v=Vector3::new(number(w.next(),line)?,number(w.next(),line)?,number(w.next(),line)?);
                    if w.next().is_some(){return Err(LoaderError::Unsupported{line})}
                    positions.push(v);
                }
                "vt"=>{
                    if uvs.len()>=MAX_VERTICES{return Err(LoaderError::Limit)}
                    let v=Vector2::new(number(w.next(),line)?,number(w.next(),line)?);
                    if w.next().is_some(){return Err(LoaderError::Unsupported{line})}
                    uvs.push(v);
                }
                "vn"=>{
                    if normals.len()>=MAX_VERTICES{return Err(LoaderError::Limit)}
                    let v=Vector3::new(number(w.next(),line)?,number(w.next(),line)?,number(w.next(),line)?);
                    if w.next().is_some(){return Err(LoaderError::Unsupported{line})}
                    normals.push(unit(v,line)?);
                }
                "f"=>{
                    if out.positions.len()>MAX_VERTICES-3{return Err(LoaderError::Limit)}
                    let mut next=||obj_corner(w.next().ok_or(LoaderError::Malformed{line})?,positions.len(),uvs.len(),normals.len(),line);
                    let corners=[next()?,next()?,next()?];
                    if w.next().is_some(){return Err(LoaderError::Unsupported{line})}
                    let face_p=corners.map(|c|positions[c.position]);
                    let flat=triangle_normal(face_p,line)?;
                    for c in corners{
                        let has_uv=c.uv.is_some();let has_normal=c.normal.is_some();
                        if with_uv.is_some_and(|v|v!=has_uv)||with_normal.is_some_and(|v|v!=has_normal){return Err(LoaderError::Unsupported{line})}
                        with_uv=Some(has_uv);with_normal=Some(has_normal);
                        out.indices.push(out.positions.len() as u32);out.positions.push(positions[c.position]);
                        if let Some(i)=c.uv{out.uvs.push(uvs[i]);}
                        out.normals.push(c.normal.map_or(flat,|i|normals[i]));
                    }
                }
                "o"|"g"=>{} // Geometry-only output; labels deliberately not retained.
                "s"=>{if !matches!(w.next(),Some("off"|"0"))||w.next().is_some(){return Err(LoaderError::Unsupported{line})}}
                _=>return Err(LoaderError::Unsupported{line}),
            }
        }
        out.validate()?;Ok(out)
    }
}
impl Loader for OBJLoader{
    type Output=BufferGeometry;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{OBJLoader::parse(self,bytes)}
}

/// Binary STL subset. Trusts authored winding and computes each flat normal
/// from its vertices; stored normals are checked for finiteness but not used.
/// ASCII STL, vendor color/attribute payloads and malformed/trailing data are
/// rejected. Output is independent triangle vertices in model-local units.
#[derive(Clone,Copy,Debug,Default)]
pub struct STLLoader;
impl STLLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<BufferGeometry,LoaderError>{
        check_bytes(bytes)?;
        let malformed=LoaderError::Malformed{line:0};
        if bytes.len()<84{return Err(if bytes.starts_with(b"solid"){LoaderError::Unsupported{line:0}}else{malformed})}
        let count=u32::from_le_bytes(bytes[80..84].try_into().map_err(|_|malformed.clone())?) as usize;
        let length=count.checked_mul(50).and_then(|n|n.checked_add(84));
        if length!=Some(bytes.len()){return Err(if bytes.starts_with(b"solid"){LoaderError::Unsupported{line:0}}else{malformed})}
        if count>MAX_VERTICES/3{return Err(LoaderError::Limit)}
        let mut out=BufferGeometry::new();
        let n=count*3;
        out.positions.try_reserve_exact(n).map_err(|_|LoaderError::Limit)?;
        out.normals.try_reserve_exact(n).map_err(|_|LoaderError::Limit)?;
        out.indices.try_reserve_exact(n).map_err(|_|LoaderError::Limit)?;
        for facet in bytes[84..].chunks_exact(50){
            if facet[48]!=0||facet[49]!=0{return Err(LoaderError::Unsupported{line:0})}
            let vec_at=|offset:usize|->Result<Vector3,LoaderError>{
                let value=|i:usize|->Result<f32,LoaderError>{
                    let v=f32::from_le_bytes(facet[i..i+4].try_into().map_err(|_|LoaderError::Malformed{line:0})?);
                    if !v.is_finite(){return Err(LoaderError::NonFinite{line:0})}Ok(v)
                };
                Ok(Vector3::new(value(offset)?,value(offset+4)?,value(offset+8)?))
            };
            let _stored_normal=vec_at(0)?;
            let p=[vec_at(12)?,vec_at(24)?,vec_at(36)?];
            let normal=triangle_normal(p,0)?;
            for v in p{out.indices.push(out.positions.len() as u32);out.positions.push(v);out.normals.push(normal);}
        }
        out.validate()?;Ok(out)
    }
}
impl Loader for STLLoader{
    type Output=BufferGeometry;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{STLLoader::parse(self,bytes)}
}

// Three.js local geometry JSON, using typed raw scalar storage. Only explicit
// embedded numeric arrays are accepted; compressed/external descriptors fail.
fn required_json<'a>(j:&'a crate::json::Json,key:&str)->Result<&'a crate::json::Json,LoaderError>{
    j.get(key).ok_or(LoaderError::Import(ImportError::InvalidJson))
}
fn raw_attr<T:crate::AttributeScalar>(j:&crate::json::Json)->Result<crate::BufferAttribute<T>,LoaderError>{
    let count=required_json(j,"itemSize")?.uint()?;
    let normalized=j.get("normalized").map(|v|v.boolean()).transpose()?.unwrap_or(false);
    let values=required_json(j,"array")?.array()?;
    if values.len()>16_777_216{return Err(LoaderError::Limit);}
    let data=values.iter().map(|v|T::encode(v.number()?,false).map_err(|_|LoaderError::Malformed{line:0})).collect::<Result<Vec<_>,_>>()?;
    let mut out=crate::BufferAttribute::new(data,count,normalized).map_err(|_|LoaderError::Malformed{line:0})?;
    if let Some(name)=j.get("name"){out.name=name.string()?.to_owned();}
    out.set_usage(crate::buffer_json::read_usage(j.get("usage"))?);
    Ok(out)
}
pub(crate) fn attribute(j:&crate::json::Json)->Result<crate::AttributeData,LoaderError>{
    if j.get("gpuType").map(|v|v.uint()).transpose()?.is_some_and(|n|n!=1015){return Err(LoaderError::Unsupported{line:0});}
    if j.get("isInterleavedBufferAttribute").is_some()||j.get("data").is_some()||j.get("isInstancedBufferAttribute").is_some()||j.get("meshPerAttribute").is_some(){return Err(LoaderError::Unsupported{line:0});}
    Ok(match required_json(j,"type")?.string()?{
        "Float16Array"=>raw_attr::<crate::Float16>(j)?.into(),"Float32Array"=>raw_attr::<f32>(j)?.into(),"Float64Array"=>raw_attr::<f64>(j)?.into(),
        "Uint8Array"=>raw_attr::<u8>(j)?.into(),"Uint16Array"=>raw_attr::<u16>(j)?.into(),"Uint32Array"=>raw_attr::<u32>(j)?.into(),
        "Int8Array"=>raw_attr::<i8>(j)?.into(),"Int16Array"=>raw_attr::<i16>(j)?.into(),"Int32Array"=>raw_attr::<i32>(j)?.into(),
        "Uint8ClampedArray"=>{
            let size=required_json(j,"itemSize")?.uint()?;
            let normalized=j.get("normalized").map(|v|v.boolean()).transpose()?.unwrap_or(false);
            let data=required_json(j,"array")?.array()?;
            if data.len()>16_777_216{return Err(LoaderError::Limit);}
            let values=data.iter().map(|v|{let n=v.uint()?;Ok(crate::Uint8Clamped(u8::try_from(n).map_err(|_|LoaderError::Malformed{line:0})?))}).collect::<Result<Vec<_>,LoaderError>>()?;
            let mut a=crate::BufferAttribute::new(values,size,normalized).map_err(|_|LoaderError::Malformed{line:0})?;
            a.set_usage(crate::buffer_json::read_usage(j.get("usage"))?);
            if let Some(name)=j.get("name"){a.name=name.string()?.to_owned();}
            a.into()
        },
        _=>return Err(LoaderError::Unsupported{line:0}),
    })
}
#[derive(Clone,Copy,Debug,Default)]
pub struct BufferGeometryLoader;
impl BufferGeometryLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<crate::BufferGeometryData,LoaderError>{check_bytes(bytes)?;Self::parse_value(&crate::json::parse(bytes)?)}
    fn parse_value(root:&crate::json::Json)->Result<crate::BufferGeometryData,LoaderError>{
        if root.get("isInstancedBufferGeometry").is_some()||root.get("instanceCount").is_some()||root.get("type").and_then(|v|v.string().ok())==Some("InstancedBufferGeometry"){return Err(LoaderError::Unsupported{line:0});}
        Self::parse_geometry_value(root)
    }
    /// Parse a standalone raw BufferAttribute JSON record without requiring a
    /// geometry or a position attribute. Interleaved references require the
    /// containing geometry's buffer table and are deliberately not resolved.
    pub fn parse_attribute(&self,bytes:&[u8])->Result<crate::AttributeData,LoaderError>{
        check_bytes(bytes)?;let value=crate::json::parse(bytes)?;
        if value.get("isInterleavedBufferAttribute").is_some(){return Err(LoaderError::Unsupported{line:0});}
        attribute(&value)
    }
    /// Instanced geometry descriptor with ordinary vertex-rate attributes.
    /// Per-instance attribute records cannot be flattened into vertex data.
    pub fn parse_instanced(&self,bytes:&[u8])->Result<crate::InstancedBufferGeometry,LoaderError>{
        check_bytes(bytes)?;let root=crate::json::parse(bytes)?;
        if !root.get("isInstancedBufferGeometry").map(|v|v.boolean()).transpose()?.unwrap_or(false)&&root.get("type").and_then(|v|v.string().ok())!=Some("InstancedBufferGeometry"){return Err(LoaderError::Malformed{line:0});}
        let count=match root.get("instanceCount"){None|Some(crate::json::Json::Null)=>None,Some(v)=>Some(u32::try_from(v.uint()?).map_err(|_|LoaderError::Limit)?)};
        let data=Self::parse_geometry_value(&root)?;
        crate::InstancedBufferGeometry::new(data,count).map_err(record_attribute_error)
    }
    pub(crate) fn parse_geometry_value(root:&crate::json::Json)->Result<crate::BufferGeometryData,LoaderError>{
        let d=root.get("data").unwrap_or(root);
        if d.get("indirect").is_some(){return Err(LoaderError::Unsupported{line:0});}
        let mut out=crate::BufferGeometryData::new();
        let mut remaining=16_777_216usize;
        let mut read=|a:&crate::json::Json|->Result<crate::AttributeData,LoaderError>{
            if a.get("isInterleavedBufferAttribute").is_some(){return crate::buffer_json::decode_interleaved(d,a,&mut remaining);}
            let v=attribute(a)?;let n=v.item_size().checked_mul(v.count()).ok_or(LoaderError::Limit)?;
            remaining=remaining.checked_sub(n).ok_or(LoaderError::Limit)?;Ok(v)
        };
        for (name,a) in required_json(d,"attributes")?.object()?{out.attributes.insert(name.clone(),read(a)?);}
        if let Some(index)=d.get("index"){
            let kind=required_json(index,"type")?.string()?;
            if !matches!(kind,"Uint16Array"|"Uint32Array"|"Uint8Array"){return Err(LoaderError::Unsupported{line:0});}
            let cap=match kind{"Uint8Array"=>u8::MAX as usize,"Uint16Array"=>u16::MAX as usize,_=>u32::MAX as usize};
            let values=required_json(index,"array")?.array()?;
            if values.len()>16_777_216{return Err(LoaderError::Limit);}
            out.index=Some(values.iter().map(|x|{let n=x.uint()?;if n>cap{return Err(LoaderError::Malformed{line:0});}Ok(n as u32)}).collect::<Result<Vec<_>,_>>()?);
        }
        if let Some(groups)=d.get("groups"){for g in groups.array()?{out.groups.push(crate::GeometryGroup{start:required_json(g,"start")?.uint()?,count:required_json(g,"count")?.uint()?,material_index:required_json(g,"materialIndex")?.uint()?});}}
        if let Some(morph)=d.get("morphAttributes"){for (key,attrs) in morph.object()?{out.morph_attributes.insert(key.clone(),attrs.array()?.iter().map(&mut read).collect::<Result<Vec<_>,_>>()?);}}
        out.morph_targets_relative=d.get("morphTargetsRelative").map(|v|v.boolean()).transpose()?.unwrap_or(false);
        if let Some(range)=d.get("drawRange"){out.draw_range=crate::DrawRange{start:required_json(range,"start")?.uint()?,count:Some(required_json(range,"count")?.uint()?)};}
        out.validate().map_err(|_|LoaderError::Malformed{line:0})?;Ok(out)
    }
}
impl Loader for BufferGeometryLoader{type Output=crate::BufferGeometryData;fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{BufferGeometryLoader::parse(self,bytes)}}

/// Shared bounded JSON object metadata parser for static material records.
pub(crate) fn parse_material_user_data(data:&crate::json::Json,exclude:Option<&str>)->Result<BTreeMap<String,crate::MaterialUserValue>,LoaderError>{
    fn metadata(value:&crate::json::Json,depth:usize,nodes:&mut usize,bytes:&mut usize)->Result<crate::MaterialUserValue,LoaderError>{
        use crate::{json::Json as J,MaterialUserValue as U};
        if depth>32{return Err(LoaderError::Limit);}
        *nodes=nodes.checked_add(1).filter(|&n|n<=65_536).ok_or(LoaderError::Limit)?;
        Ok(match value{
            J::Null=>U::Null,J::Bool(v)=>U::Bool(*v),J::Number(v)=>U::Number(*v),
            J::String(v)=>{*bytes=bytes.checked_add(v.len()).filter(|&n|n<=1024*1024).ok_or(LoaderError::Limit)?;U::String(v.clone())},
            J::Array(values)=>U::Array(values.iter().map(|v|metadata(v,depth+1,nodes,bytes)).collect::<Result<Vec<_>,_>>()?),
            J::Object(values)=>{
                let mut out=BTreeMap::new();
                for(key,value)in values{
                    if key.len()>4096{return Err(LoaderError::Limit);}
                    *bytes=bytes.checked_add(key.len()).filter(|&n|n<=1024*1024).ok_or(LoaderError::Limit)?;
                    out.insert(key.clone(),metadata(value,depth+1,nodes,bytes)?);
                }U::Object(out)
            }
        })
    }
    let mut nodes=1usize;let mut bytes=0usize;let mut out=BTreeMap::new();
    for(key,value)in data.object()?{
        if exclude==Some(key.as_str()){continue;}
        if key.len()>4096{return Err(LoaderError::Limit);}
        bytes=bytes.checked_add(key.len()).filter(|&n|n<=1024*1024).ok_or(LoaderError::Limit)?;
        out.insert(key.clone(),metadata(value,1,&mut nodes,&mut bytes)?);
    }
    crate::MaterialOptions::validate_user_data(&out).map_err(|_|LoaderError::Malformed{line:0})?;
    Ok(out)
}

#[derive(Clone,Copy,Debug,Default)]
pub struct MaterialLoader;
impl MaterialLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<crate::MeshStandardMaterial,LoaderError>{check_bytes(bytes)?;Self::parse_value(&crate::json::parse(bytes)?)}
    fn parse_value(j:&crate::json::Json)->Result<crate::MeshStandardMaterial,LoaderError>{Self::parse_value_with_textures(j,&BTreeMap::new())}
    pub fn parse_with_textures(&self,bytes:&[u8],textures:&BTreeMap<String,Arc<crate::Texture>>)->Result<crate::MeshStandardMaterial,LoaderError>{
        check_bytes(bytes)?;Self::parse_value_with_textures(&crate::json::parse(bytes)?,textures)
    }
    fn parse_value_with_textures(j:&crate::json::Json,textures:&BTreeMap<String,Arc<crate::Texture>>)->Result<crate::MeshStandardMaterial,LoaderError>{
        use crate::MaterialModel as M;
        let number=|name:&str,def:f32|->Result<f32,LoaderError>{let value=j.get(name).map(|n|n.number()).transpose()?.unwrap_or(f64::from(def)) as f32;if !value.is_finite(){return Err(LoaderError::NonFinite{line:0});}Ok(value)};
        let boolean=|name:&str,def:bool|->Result<bool,LoaderError>{Ok(j.get(name).map(|v|v.boolean()).transpose()?.unwrap_or(def))};
        let color=|name:&str,default:crate::Color|->Result<crate::Color,LoaderError>{if let Some(v)=j.get(name){let n=v.uint()?;if n>0xffffff{return Err(LoaderError::Malformed{line:0});}Ok(crate::Color::hex(n as u32))}else{Ok(default)}};
        let kind=required_json(j,"type")?.string()?;
        let uint=|name:&str,def:usize|->Result<usize,LoaderError>{Ok(j.get(name).map(|v|v.uint()).transpose()?.unwrap_or(def))};
        let read_array=|name:&str,def:[f32;3]|->Result<[f32;3],LoaderError>{let Some(v)=j.get(name)else{return Ok(def);};let a=v.array()?;if a.len()!=3{return Err(LoaderError::Malformed{line:0});}let out=[a[0].number()?as f32,a[1].number()?as f32,a[2].number()?as f32];if out.iter().any(|v|!v.is_finite()){return Err(LoaderError::NonFinite{line:0});}Ok(out)};
        let model=match kind{
            "MeshStandardMaterial"=>M::Standard,"MeshPhysicalMaterial"=>M::Physical,"MeshBasicMaterial"=>M::Basic,"MeshLambertMaterial"=>M::Lambert,
            "MeshPhongMaterial"=>M::Phong{specular:color("specular",crate::Color::hex(0x111111))?,shininess:number("shininess",30.0)?},
            "MeshToonMaterial"=>M::Toon{steps:3},"MeshNormalMaterial"=>M::Normal,"MeshMatcapMaterial"=>M::Matcap,
            "MeshDepthMaterial"=>M::Depth{packing:match uint("depthPacking",3200)?{3200=>crate::DepthPacking::Basic,3201=>crate::DepthPacking::Rgba,3202=>crate::DepthPacking::Rgb,3203=>crate::DepthPacking::Rg,_=>return Err(LoaderError::Malformed{line:0})}},
            "MeshDistanceMaterial"=>M::Distance{reference:Vector3::from_array(read_array("referencePosition",[0.0;3])?),near:number("nearDistance",1.0)?,far:number("farDistance",1000.0)?},
            "ShadowMaterial"=>M::Shadow,
            "ShaderMaterial"|"RawShaderMaterial"=>{
                let mut shader=crate::ShaderParameters::default();
                let text=|key:&str|->Result<String,LoaderError>{let Some(v)=j.get(key)else{return Ok(String::new());};let v=v.string()?;if v.len()>1024*1024{return Err(LoaderError::Limit);}Ok(v.to_owned())};
                shader.vertex_shader=text("vertexShader")?;shader.fragment_shader=text("fragmentShader")?;
                shader.glsl_version=j.get("glslVersion").and_then(|v|if matches!(v,crate::json::Json::Null){None}else{Some(v)}).map(|v|v.string().map(ToOwned::to_owned)).transpose()?;
                shader.lights=boolean("lights",false)?;shader.clipping=boolean("clipping",false)?;
                if let Some(defines)=j.get("defines"){let entries=defines.object()?;if entries.len()>4096{return Err(LoaderError::Limit);}
                    for(key,value)in entries{
                        check_key(key)?;let value=match value{crate::json::Json::String(s)=>s.clone(),crate::json::Json::Number(n)=>n.to_string(),crate::json::Json::Bool(v)=>v.to_string(),_=>return Err(LoaderError::Unsupported{line:0})};
                        if value.len()>4096{return Err(LoaderError::Limit);}shader.defines.insert(key.clone(),value);
                    }
                }
                if let Some(uniforms)=j.get("uniforms"){let entries=uniforms.object()?;if entries.len()>4096{return Err(LoaderError::Limit);}
                    for(key,uniform)in entries{
                        check_key(key)?;let v=required_json(uniform,"value")?;
                        let kind=uniform.get("type").map(|t|t.string()).transpose()?.unwrap_or("");
                        let float=|v:&crate::json::Json|->Result<f32,LoaderError>{let f=v.number()?as f32;if !f.is_finite(){return Err(LoaderError::NonFinite{line:0});}Ok(f)};
                        fn arr<const N:usize>(j:&crate::json::Json)->Result<[f32;N],LoaderError>{
                            let a=j.array()?;if a.len()!=N{return Err(LoaderError::Malformed{line:0});}
                            let mut out=[0.0;N];for(i,v)in a.iter().enumerate(){out[i]=v.number()?as f32;if !out[i].is_finite(){return Err(LoaderError::NonFinite{line:0});}}Ok(out)
                        }
                        use crate::UniformValue as U;
                        let value=match kind{
                            "t"=>{let id=v.string()?;U::Texture(textures.get(id).cloned().ok_or(LoaderError::Malformed{line:0})?)},
                            "c"=>{let n=v.uint()?;if n>0xffffff{return Err(LoaderError::Malformed{line:0});}U::Color(crate::Color::hex(n as u32))},
                            "v2"=>U::Vector2(crate::Vector2::from_array(arr(v)?)),
                            "v3"=>U::Vector3(crate::Vector3::from_array(arr(v)?)),
                            "v4"=>U::Vector4(crate::Vector4::from_array(arr(v)?)),
                            "m3"=>U::Matrix3(crate::Matrix3::from_array(arr(v)?)),
                            "m4"=>U::Matrix4(crate::Matrix4::from_array(arr(v)?)),
                            "f"=>U::Float(float(v)?),
                            "i"=>{let n=v.number()?;if n.fract()!=0.0||n<i32::MIN as f64||n>i32::MAX as f64{return Err(LoaderError::Malformed{line:0});}U::Int(n as i32)},
                            "b"=>U::Bool(v.boolean()?),
                            ""=>match v{crate::json::Json::Bool(b)=>U::Bool(*b),crate::json::Json::Number(_)=>U::Float(float(v)?),crate::json::Json::Array(a)=>{
                                if a.len()>65_536{return Err(LoaderError::Limit);}U::FloatArray(a.iter().map(float).collect::<Result<Vec<_>,_>>()?)},_=>return Err(LoaderError::Unsupported{line:0})},
                            _=>return Err(LoaderError::Unsupported{line:0}),
                        };shader.uniforms.insert(key.clone(),value);
                    }
                }
                if kind=="ShaderMaterial"{M::Shader(Box::new(shader))}else{M::RawShader(Box::new(shader))}
            },
            "LineBasicMaterial"=>M::LineBasic{linewidth:number("linewidth",1.0)?},
            "LineDashedMaterial"=>M::LineDashed{linewidth:number("linewidth",1.0)?,scale:number("scale",1.0)?,dash_size:number("dashSize",3.0)?,gap_size:number("gapSize",1.0)?},
            "PointsMaterial"=>M::Points{size:number("size",1.0)?,size_attenuation:boolean("sizeAttenuation",true)?},
            "SpriteMaterial"=>M::Sprite{rotation:number("rotation",0.0)?,size_attenuation:boolean("sizeAttenuation",true)?},
            _=>return Err(LoaderError::Unsupported{line:0}),
        };
        for key in j.object()?.keys(){if !matches!(key.as_str(),"metadata"|"uuid"|"type"|"name"|"color"|"normalScale"|"clearcoatNormalScale"|"aoMapIntensity"|"lightMapIntensity"|"envMapIntensity"|"bumpScale"|"displacementScale"|"displacementBias"|"normalMapType"|"envMapRotation"|"wireframeLinecap"|"wireframeLinejoin"|"ior"|"reflectivity"|"transmission"|"thickness"|"attenuationDistance"|"attenuationColor"|"sheen"|"sheenColor"|"sheenRoughness"|"iridescence"|"iridescenceIOR"|"iridescenceThicknessRange"|"iridescenceThicknessMinimum"|"iridescenceThicknessMaximum"|"anisotropy"|"anisotropyRotation"|"specularIntensity"|"specularColor"|"dispersion"|"diffuseRoughness"|"retroreflectivity"|"roughness"|"metalness"|"emissive"|"emissiveIntensity"|"opacity"|"transparent"|"vertexColors"|"flatShading"|"side"|"alphaTest"|"visible"|"fog"|"toneMapped"|"clearcoat"|"clearcoatRoughness"|"specular"|"shininess"|"linewidth"|"scale"|"dashSize"|"gapSize"|"size"|"sizeAttenuation"|"rotation"|"depthPacking"|"referencePosition"|"nearDistance"|"farDistance"|"map"|"alphaMap"|"lightMap"|"aoMap"|"emissiveMap"|"bumpMap"|"normalMap"|"displacementMap"|"specularMap"|"roughnessMap"|"metalnessMap"|"envMap"|"gradientMap"|"matcap"|"clearcoatMap"|"clearcoatRoughnessMap"|"clearcoatNormalMap"|"transmissionMap"|"thicknessMap"|"sheenColorMap"|"sheenRoughnessMap"|"diffuseRoughnessMap"|"iridescenceMap"|"iridescenceThicknessMap"|"anisotropyMap"|"specularIntensityMap"|"specularColorMap"|"blending"|"blendSrc"|"blendDst"|"blendEquation"|"blendSrcAlpha"|"blendDstAlpha"|"blendEquationAlpha"|"blendColor"|"blendAlpha"|"shadowSide"|"allowOverride"|"precision"|"userData"|"depthFunc"|"depthTest"|"depthWrite"|"colorWrite"|"alphaHash"|"premultipliedAlpha"|"alphaToCoverage"|"forceSinglePass"|"wireframe"|"wireframeLinewidth"|"dithering"|"polygonOffset"|"polygonOffsetFactor"|"polygonOffsetUnits"|"stencilWrite"|"stencilFunc"|"stencilRef"|"stencilWriteMask"|"stencilFuncMask"|"stencilFail"|"stencilZFail"|"stencilZPass"|"clipIntersection"|"clipShadows"|"vertexShader"|"fragmentShader"|"glslVersion"|"defines"|"uniforms"|"lights"|"clipping"){return Err(LoaderError::Unsupported{line:0});}}
        let mut m=crate::MeshStandardMaterial{model,color:color("color",if kind=="ShadowMaterial"{crate::Color::BLACK}else{crate::Color::WHITE})?,roughness:number("roughness",1.0)?,metalness:number("metalness",0.0)?,emissive:color("emissive",crate::Color::BLACK)?,emissive_intensity:number("emissiveIntensity",1.0)?,opacity:number("opacity",1.0)?,transparent:boolean("transparent",matches!(kind,"ShadowMaterial"|"SpriteMaterial"))?,vertex_colors:boolean("vertexColors",false)?,flat_shading:boolean("flatShading",false)?,clearcoat:number("clearcoat",0.0)?,clearcoat_roughness:number("clearcoatRoughness",0.0)?,..Default::default()};
        if let Some(name)=j.get("name"){m.name=name.string()?.to_owned();}
        let vec2=|name:&str,default:[f32;2]|->Result<[f32;2],LoaderError>{let Some(value)=j.get(name)else{return Ok(default);};let a=value.array()?;if a.len()!=2{return Err(LoaderError::Malformed{line:0});}let v=[a[0].number()?as f32,a[1].number()?as f32];if v.iter().any(|x|!x.is_finite()){return Err(LoaderError::NonFinite{line:0});}Ok(v)};
        let[x,y]=vec2("normalScale",[1.0;2])?;m.normal_scale=Vector2::new(x,y);let[x,y]=vec2("clearcoatNormalScale",[1.0;2])?;m.clearcoat_normal_scale=Vector2::new(x,y);m.ao_map_intensity=number("aoMapIntensity",1.0)?;
        m.light_map_intensity=number("lightMapIntensity",1.0)?;m.env_map_intensity=number("envMapIntensity",1.0)?;
        m.bump_scale=number("bumpScale",1.0)?;m.displacement_scale=number("displacementScale",1.0)?;m.displacement_bias=number("displacementBias",0.0)?;
        if m.light_map_intensity<0.0||m.env_map_intensity<0.0{return Err(LoaderError::Malformed{line:0});}
        m.normal_map_type=match uint("normalMapType",0)?{0=>crate::NormalMapType::TangentSpace,1=>crate::NormalMapType::ObjectSpace,_=>return Err(LoaderError::Unsupported{line:0})};
        if let Some(value)=j.get("envMapRotation"){
            let a=value.array()?;if a.len()!=4{return Err(LoaderError::Malformed{line:0});}
            let order=match a[3].string()?{"XYZ"=>crate::EulerOrder::XYZ,"XZY"=>crate::EulerOrder::XZY,"YXZ"=>crate::EulerOrder::YXZ,"YZX"=>crate::EulerOrder::YZX,"ZXY"=>crate::EulerOrder::ZXY,"ZYX"=>crate::EulerOrder::ZYX,_=>return Err(LoaderError::Unsupported{line:0})};
            m.env_map_rotation=crate::OrderedEuler::new(record_f32(&a[0])?,record_f32(&a[1])?,record_f32(&a[2])?,order);
        }
        let p=&mut m.physical;p.ior=number("ior",p.ior)?;
        if j.get("ior").is_none()&&j.get("reflectivity").is_some(){let reflectivity=number("reflectivity",0.5)?;p.set_reflectivity(reflectivity).map_err(|_|LoaderError::Malformed{line:0})?;}
        p.transmission=number("transmission",p.transmission)?;p.thickness=number("thickness",p.thickness)?;
        if j.get("attenuationDistance").is_some(){p.attenuation_distance=number("attenuationDistance",p.attenuation_distance)?;}
        p.attenuation_color=color("attenuationColor",p.attenuation_color)?;p.sheen=number("sheen",p.sheen)?;p.sheen_color=color("sheenColor",p.sheen_color)?;p.sheen_roughness=number("sheenRoughness",p.sheen_roughness)?;p.iridescence=number("iridescence",p.iridescence)?;p.iridescence_ior=number("iridescenceIOR",p.iridescence_ior)?;p.iridescence_thickness_range=[number("iridescenceThicknessMinimum",p.iridescence_thickness_range[0])?,number("iridescenceThicknessMaximum",p.iridescence_thickness_range[1])?];p.iridescence_thickness_range=vec2("iridescenceThicknessRange",p.iridescence_thickness_range)?;p.anisotropy=number("anisotropy",p.anisotropy)?;p.anisotropy_rotation=number("anisotropyRotation",p.anisotropy_rotation)?;p.specular_intensity=number("specularIntensity",p.specular_intensity)?;p.specular_color=color("specularColor",p.specular_color)?;p.dispersion=number("dispersion",p.dispersion)?;p.diffuse_roughness=number("diffuseRoughness",p.diffuse_roughness)?;p.retroreflectivity=number("retroreflectivity",p.retroreflectivity)?;p.validate().map_err(|_|LoaderError::Malformed{line:0})?;
        m.options.side=match j.get("side").map(|v|v.uint()).transpose()?.unwrap_or(0){0=>crate::MaterialSide::Front,1=>crate::MaterialSide::Back,2=>crate::MaterialSide::Double,_=>return Err(LoaderError::Malformed{line:0})};
        m.double_sided=m.options.side==crate::MaterialSide::Double;m.options.alpha_test=number("alphaTest",0.0)?;m.options.visible=boolean("visible",true)?;m.options.fog=boolean("fog",true)?;m.options.tone_mapped=boolean("toneMapped",true)?;
        m.options.blending=match uint("blending",1)?{0=>crate::Blending::None,1=>crate::Blending::Normal,2=>crate::Blending::Additive,3=>crate::Blending::Subtractive,4=>crate::Blending::Multiply,5=>crate::Blending::Custom,_=>return Err(LoaderError::Malformed{line:0})};
        let blend=|v|->Result<crate::BlendFactor,LoaderError>{Ok(match v{200=>crate::BlendFactor::Zero,201=>crate::BlendFactor::One,202=>crate::BlendFactor::SrcColor,203=>crate::BlendFactor::OneMinusSrcColor,204=>crate::BlendFactor::SrcAlpha,205=>crate::BlendFactor::OneMinusSrcAlpha,206=>crate::BlendFactor::DstAlpha,207=>crate::BlendFactor::OneMinusDstAlpha,208=>crate::BlendFactor::DstColor,209=>crate::BlendFactor::OneMinusDstColor,210=>crate::BlendFactor::SrcAlphaSaturate,211=>crate::BlendFactor::ConstantColor,212=>crate::BlendFactor::OneMinusConstantColor,213=>crate::BlendFactor::ConstantAlpha,214=>crate::BlendFactor::OneMinusConstantAlpha,_=>return Err(LoaderError::Unsupported{line:0})})};
        m.options.blend_src=blend(uint("blendSrc",204)?)?;m.options.blend_dst=blend(uint("blendDst",205)?)?;
        let equation=|v|->Result<crate::BlendEquation,LoaderError>{Ok(match v{100=>crate::BlendEquation::Add,101=>crate::BlendEquation::Subtract,102=>crate::BlendEquation::ReverseSubtract,103=>crate::BlendEquation::Min,104=>crate::BlendEquation::Max,_=>return Err(LoaderError::Malformed{line:0})})};
        m.options.blend_equation=equation(uint("blendEquation",100)?)?;
        let optional_uint=|name:&str|->Result<Option<usize>,LoaderError>{
            match j.get(name){None|Some(crate::json::Json::Null)=>Ok(None),Some(value)=>Ok(Some(value.uint()?))}
        };
        m.options.blend_src_alpha=optional_uint("blendSrcAlpha")?.map(blend).transpose()?;
        m.options.blend_dst_alpha=optional_uint("blendDstAlpha")?.map(blend).transpose()?;
        m.options.blend_equation_alpha=optional_uint("blendEquationAlpha")?.map(equation).transpose()?;
        m.options.blend_color=color("blendColor",crate::Color::BLACK)?;
        m.options.blend_alpha=number("blendAlpha",0.0)?;
        m.options.shadow_side=match j.get("shadowSide"){
            None|Some(crate::json::Json::Null)=>None,
            Some(v)=>Some(match v.uint()?{0=>crate::MaterialSide::Front,1=>crate::MaterialSide::Back,2=>crate::MaterialSide::Double,_=>return Err(LoaderError::Malformed{line:0})}),
        };
        m.options.allow_override=boolean("allowOverride",true)?;
        m.options.precision=match j.get("precision"){
            None|Some(crate::json::Json::Null)=>None,
            Some(v)=>Some(match v.string()?{"lowp"=>crate::ShaderPrecision::Low,"mediump"=>crate::ShaderPrecision::Medium,"highp"=>crate::ShaderPrecision::High,_=>return Err(LoaderError::Unsupported{line:0})}),
        };
        if let Some(data)=j.get("userData"){
            m.options.set_user_data(parse_material_user_data(data,None)?).map_err(|_|LoaderError::Malformed{line:0})?;
        }
        m.options.depth_func=match uint("depthFunc",3)?{0=>crate::DepthFunction::Never,1=>crate::DepthFunction::Always,2=>crate::DepthFunction::Less,3=>crate::DepthFunction::LessEqual,4=>crate::DepthFunction::Equal,5=>crate::DepthFunction::GreaterEqual,6=>crate::DepthFunction::Greater,7=>crate::DepthFunction::NotEqual,_=>return Err(LoaderError::Malformed{line:0})};
        m.options.depth_test=boolean("depthTest",true)?;m.options.depth_write=boolean("depthWrite",true)?;m.options.color_write=boolean("colorWrite",true)?;
        m.options.alpha_hash=boolean("alphaHash",false)?;m.options.premultiplied_alpha=boolean("premultipliedAlpha",false)?;
        m.options.alpha_to_coverage=boolean("alphaToCoverage",false)?;
        m.options.force_single_pass=boolean("forceSinglePass",matches!(kind,"ShaderMaterial"|"RawShaderMaterial"))?;
        m.options.wireframe=boolean("wireframe",false)?;m.options.wireframe_linewidth=number("wireframeLinewidth",1.0)?;
        if let Some(value)=j.get("wireframeLinecap"){m.options.wireframe_linecap=match value.string()?{"butt"=>crate::WireframeCap::Butt,"round"=>crate::WireframeCap::Round,"square"=>crate::WireframeCap::Square,_=>return Err(LoaderError::Unsupported{line:0})};}
        if let Some(value)=j.get("wireframeLinejoin"){m.options.wireframe_linejoin=match value.string()?{"round"=>crate::WireframeJoin::Round,"bevel"=>crate::WireframeJoin::Bevel,"miter"=>crate::WireframeJoin::Miter,_=>return Err(LoaderError::Unsupported{line:0})};}
m.options.dithering=boolean("dithering",false)?;
        m.options.polygon_offset=boolean("polygonOffset",false)?;m.options.polygon_offset_factor=number("polygonOffsetFactor",0.0)?;m.options.polygon_offset_units=number("polygonOffsetUnits",0.0)?;
        m.options.stencil_write=boolean("stencilWrite",false)?;
        m.options.stencil_func=match uint("stencilFunc",519)?{512=>crate::DepthFunction::Never,513=>crate::DepthFunction::Less,514=>crate::DepthFunction::Equal,515=>crate::DepthFunction::LessEqual,516=>crate::DepthFunction::Greater,517=>crate::DepthFunction::NotEqual,518=>crate::DepthFunction::GreaterEqual,519=>crate::DepthFunction::Always,_=>return Err(LoaderError::Malformed{line:0})};
        let word=|key,default|->Result<u32,LoaderError>{u32::try_from(uint(key,default)?).map_err(|_|LoaderError::Malformed{line:0})};
        m.options.stencil_ref=word("stencilRef",0)?;m.options.stencil_write_mask=word("stencilWriteMask",255)?;m.options.stencil_func_mask=word("stencilFuncMask",255)?;
        let stencil=|v|->Result<crate::StencilOperation,LoaderError>{Ok(match v{7680=>crate::StencilOperation::Keep,0=>crate::StencilOperation::Zero,7681=>crate::StencilOperation::Replace,7682=>crate::StencilOperation::Increment,7683=>crate::StencilOperation::Decrement,34055=>crate::StencilOperation::IncrementWrap,34056=>crate::StencilOperation::DecrementWrap,5386=>crate::StencilOperation::Invert,_=>return Err(LoaderError::Malformed{line:0})})};
        m.options.stencil_fail=stencil(uint("stencilFail",7680)?)?;m.options.stencil_z_fail=stencil(uint("stencilZFail",7680)?)?;m.options.stencil_z_pass=stencil(uint("stencilZPass",7680)?)?;
        m.options.clip_intersection=boolean("clipIntersection",false)?;m.options.clip_shadows=boolean("clipShadows",false)?;
        for(key,slot)in [
            ("map",&mut m.maps.map),("alphaMap",&mut m.maps.alpha_map),("lightMap",&mut m.maps.light_map),("aoMap",&mut m.maps.ao_map),
            ("emissiveMap",&mut m.maps.emissive_map),("bumpMap",&mut m.maps.bump_map),("normalMap",&mut m.maps.normal_map),("displacementMap",&mut m.maps.displacement_map),
            ("specularMap",&mut m.maps.specular_map),("roughnessMap",&mut m.maps.roughness_map),("metalnessMap",&mut m.maps.metalness_map),("envMap",&mut m.maps.env_map),
            ("gradientMap",&mut m.maps.gradient_map),("matcap",&mut m.maps.matcap),("clearcoatMap",&mut m.maps.clearcoat_map),("clearcoatRoughnessMap",&mut m.maps.clearcoat_roughness_map),
            ("clearcoatNormalMap",&mut m.maps.clearcoat_normal_map),("transmissionMap",&mut m.maps.transmission_map),("thicknessMap",&mut m.maps.thickness_map),("sheenColorMap",&mut m.maps.sheen_color_map),
            ("sheenRoughnessMap",&mut m.maps.sheen_roughness_map),("diffuseRoughnessMap",&mut m.maps.diffuse_roughness_map),("iridescenceMap",&mut m.maps.iridescence_map),("iridescenceThicknessMap",&mut m.maps.iridescence_thickness_map),
            ("anisotropyMap",&mut m.maps.anisotropy_map),("specularIntensityMap",&mut m.maps.specular_intensity_map),("specularColorMap",&mut m.maps.specular_color_map),
        ]{if let Some(id)=j.get(key){let id=id.string()?;*slot=Some(textures.get(id).cloned().ok_or(LoaderError::Malformed{line:0})?);}}
        if [m.roughness,m.metalness,m.opacity,m.clearcoat,m.clearcoat_roughness,m.options.alpha_test,m.ao_map_intensity].into_iter().any(|v|!(0.0..=1.0).contains(&v)){return Err(LoaderError::Malformed{line:0});}
        Ok(m)
    }
}
impl Loader for MaterialLoader{type Output=crate::MeshStandardMaterial;fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{MaterialLoader::parse(self,bytes)}}

/// Read a local Three.js JSON document containing explicitly embedded
/// BufferGeometry data, ordinary single-material Mesh/Group and Scene nodes.
/// Primitive constructor records, external resources, animation, skin and
/// other types report Unsupported rather than instantiate a false equivalent.
#[derive(Clone,Copy,Debug,Default)]
pub struct ObjectLoader;
impl ObjectLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<Scene,LoaderError>{self.parse_with_textures(bytes,&BTreeMap::new())}
    /// Caller-provided Texture values override embedded static raw records.
    /// Unprovided UUIDs may resolve bounded local typed image/cube arrays;
    /// no image URI is opened.
    pub fn parse_with_textures(&self,bytes:&[u8],textures:&BTreeMap<String,Arc<crate::Texture>>)->Result<Scene,LoaderError>{
        self.parse_with_resource_tables(bytes,textures,&BTreeMap::new())
    }
    /// Reuse an explicitly supplied, already parsed immutable resource
    /// library across independent static scene documents. Texture Arcs are
    /// shared; material values remain independently owned by scene nodes.
    /// The supplied typed UUID tables are authoritative (same-type embedded
    /// records with these IDs are not decoded again). Duplicate declarations
    /// in one document are still rejected. No external resources are opened.
    pub fn parse_with_asset_library(&self,bytes:&[u8],library:&crate::LocalAssetLibrary)->Result<Scene,LoaderError>{
        self.parse_with_resource_tables(bytes,library.texture_table(),library.material_table())
    }
    fn parse_with_resource_tables(&self,bytes:&[u8],textures:&BTreeMap<String,Arc<crate::Texture>>,
        materials:&BTreeMap<String,Arc<crate::MeshStandardMaterial>>)->Result<Scene,LoaderError>{
        check_bytes(bytes)?;let doc=crate::json::parse(bytes)?;
        for name in ["animations","skeletons"]{if doc.get(name).is_some_and(|a|a.array().is_err()||a.array().is_ok_and(|v|!v.is_empty())){return Err(LoaderError::Unsupported{line:0});}}
        let mut images=BTreeMap::new();
        if let Some(entries)=doc.get("images"){
            let entries=entries.array()?;if entries.len()>4096{return Err(LoaderError::Limit);}
            for image in entries{let uuid=required_json(image,"uuid")?.string()?;check_key(uuid)?;if images.insert(uuid,image).is_some(){return Err(LoaderError::Malformed{line:0});}}
        }
        let mut local_textures=(*textures).clone();
        let mut local_sources:BTreeMap<(&str,usize),Arc<crate::Source>>=BTreeMap::new();
        let mut seen_textures=std::collections::BTreeSet::new();
        if let Some(entries)=doc.get("textures"){
            let entries=entries.array()?;if entries.len()>4096{return Err(LoaderError::Limit);}
            for record in entries{
                let uuid=required_json(record,"uuid")?.string()?;check_key(uuid)?;
                if !seen_textures.insert(uuid){return Err(LoaderError::Malformed{line:0});}
                if local_textures.contains_key(uuid){continue;}
                let image_id=required_json(record,"image")?.string()?;
                let key=(image_id,required_json(record,"format")?.uint()?);
                let source=if let Some(value)=local_sources.get(&key){value.clone()}else{
                    let image=images.get(image_id).ok_or(LoaderError::Malformed{line:0})?;
                    let format=crate::texture_json::pixel_format(record).map_err(shape_record_error)?;
                    let (source,decoded_id)=crate::Source::from_three_json_value(image,format).map_err(shape_record_error)?;
                    if decoded_id!=image_id{return Err(LoaderError::Malformed{line:0});}
                    let source=Arc::new(source);local_sources.insert(key,source.clone());source
                };
                let (texture,decoded_id)=crate::Texture::from_three_json_value(record,source,image_id).map_err(shape_record_error)?;
                if decoded_id!=uuid{return Err(LoaderError::Malformed{line:0});}
                local_textures.insert(uuid.to_owned(),Arc::new(texture));
            }
        }
        let textures=&local_textures;
        let mut shapes=BTreeMap::new();
        if let Some(records)=doc.get("shapes"){
            let records=records.array()?;if records.len()>4096{return Err(LoaderError::Limit);}
            for record in records {
                let (shape,id)=crate::Shape::from_three_json_value(record).map_err(shape_record_error)?;
                check_key(&id)?;if shapes.insert(id,shape).is_some(){return Err(LoaderError::Malformed{line:0});}
            }
        }
        let mut geometry=BTreeMap::new();let mut mats=materials.clone();
        if let Some(geometries)=doc.get("geometries"){for g in geometries.array()?{
            let id=required_json(g,"uuid")?.string()?.to_owned();check_key(&id)?;
            let value=match required_json(g,"type")?.string()? {
                "ShapeGeometry"|"ExtrudeGeometry"=>parse_shape_geometry_record(g,&shapes)?,
                _=>parse_geometry_record(g)?,
            };
            if geometry.insert(id,value).is_some(){return Err(LoaderError::Malformed{line:0});}
        }}
        let mut seen_materials=std::collections::BTreeSet::new();
        if let Some(materials)=doc.get("materials"){for m in materials.array()?{
            let id=required_json(m,"uuid")?.string()?.to_owned();check_key(&id)?;
            if !seen_materials.insert(id.clone()){return Err(LoaderError::Malformed{line:0});}
            if mats.contains_key(&id){continue;}
            let value=Arc::new(MaterialLoader::parse_value_with_textures(m,textures)?);
            mats.insert(id,value);
        }}
        fn floats<const N:usize>(j:&crate::json::Json)->Result<[f32;N],LoaderError>{
            let a=j.array()?;if a.len()!=N{return Err(LoaderError::Malformed{line:0});}
            let mut out=[0.0;N];for (v,x) in out.iter_mut().zip(a){*v=x.number()? as f32;if !v.is_finite(){return Err(LoaderError::NonFinite{line:0});}}Ok(out)
        }
        fn object(j:&crate::json::Json)->Result<crate::Object3D,LoaderError>{
            for key in j.object()?.keys(){
                if !matches!(key.as_str(),"uuid"|"type"|"name"|"matrix"|"matrixAutoUpdate"|"position"|"rotation"|"quaternion"|"scale"|"pivot"|"visible"|"layers"|"castShadow"|"receiveShadow"|"renderOrder"|"up"|"userData"|"children"|"geometry"|"material"|"background"|"environment"|"backgroundBlurriness"|"backgroundIntensity"|"backgroundRotation"|"environmentIntensity"|"environmentRotation"|"fog"|"morphTargetInfluences"|"morphTargetDictionary"|"fov"|"zoom"|"near"|"far"|"aspect"|"focus"|"filmGauge"|"filmOffset"|"view"|"left"|"right"|"top"|"bottom"|"color"|"intensity"|"groundColor"|"distance"|"decay"|"angle"|"penumbra"|"width"|"height"|"target"|"center"|"levels"|"autoUpdate"|"transition"|"shadow"|"sh"){return Err(LoaderError::Unsupported{line:0});}
            }
            let mut o=crate::Object3D::new();
            if let Some(n)=j.get("name"){o.name=n.string()?.to_owned();}
            if let Some(pivot)=j.get("pivot"){let [x,y,z]=floats(pivot)?;o.set_pivot(Some(Vector3::new(x,y,z))).map_err(|_|LoaderError::Malformed{line:0})?;}
            if let Some(matrix)=j.get("matrix"){
                o.matrix=crate::Matrix4::from_array(floats(matrix)?);o.matrix_auto_update=false;
                // Preserve a manual imported affine matrix unless auto mode
                // is explicitly requested, or a source pivot needs its
                // editable TRS recovered. Shear remains authoritative matrix.
                let auto=j.get("matrixAutoUpdate").map(|v|v.boolean()).transpose()?.unwrap_or(o.pivot.is_some());
                if auto{if let Ok((p,q,scale))=o.matrix.decompose(){
                    if let Ok(position)=o.authored_position_from_matrix(o.matrix,p){
                        o.position=position;o.rotation=crate::Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);o.scale=scale;
                        let reconstructed=o.composed_matrix();
                        if reconstructed.elements.iter().zip(o.matrix.elements).all(|(&a,b)|a.is_finite()&&(a-b).abs()<=1e-6*a.abs().max(b.abs()).max(1.0)){o.matrix_auto_update=true;}
                    }
                }}
            }else{
                if let Some(p)=j.get("position"){let [x,y,z]=floats(p)?;o.position=Vector3::new(x,y,z);}
                if let Some(scale)=j.get("scale"){let [x,y,z]=floats(scale)?;o.scale=Vector3::new(x,y,z);}
                if let Some(q)=j.get("quaternion"){let [x,y,z,w]=floats(q)?;let q=crate::Quaternion{x,y,z,w};if !q.dot(q).is_finite(){return Err(LoaderError::Malformed{line:0});}o.set_rotation_from_quaternion(q).map_err(|_|LoaderError::Malformed{line:0})?;}
                else if let Some(r)=j.get("rotation"){
                    let r=r.array()?;if !(3..=4).contains(&r.len()){return Err(LoaderError::Malformed{line:0});}
                    let [x,y,z]=[r[0].number()? as f32,r[1].number()? as f32,r[2].number()? as f32];
                    let order=match r.get(3).map(|v|v.string()).transpose()?.unwrap_or("XYZ"){
                        "XYZ"=>crate::EulerOrder::XYZ,"XZY"=>crate::EulerOrder::XZY,"YXZ"=>crate::EulerOrder::YXZ,
                        "YZX"=>crate::EulerOrder::YZX,"ZXY"=>crate::EulerOrder::ZXY,"ZYX"=>crate::EulerOrder::ZYX,
                        _=>return Err(LoaderError::Malformed{line:0}),
                    };
                    o.set_rotation_from_ordered_euler(crate::OrderedEuler::new(x,y,z,order)).map_err(|_|LoaderError::Malformed{line:0})?;
                }
                o.update_matrix();o.local_matrix().map_err(|_|LoaderError::Malformed{line:0})?;
            }
            if let Some(visible)=j.get("visible"){o.visible=visible.boolean()?;}
            if let Some(layers)=j.get("layers"){o.layers.mask=u32::try_from(layers.uint()?).map_err(|_|LoaderError::Malformed{line:0})?;}
            if let Some(c)=j.get("castShadow"){o.cast_shadow=c.boolean()?;}
            if let Some(c)=j.get("receiveShadow"){o.receive_shadow=c.boolean()?;}
            if let Some(order)=j.get("renderOrder"){
                let n=order.number()?;if n.fract()!=0.0||n<i32::MIN as f64||n>i32::MAX as f64{return Err(LoaderError::Malformed{line:0});}o.render_order=n as i32;
            }
            if let Some(up)=j.get("up"){let [x,y,z]=floats(up)?;o.up=Vector3::new(x,y,z);}
            if let Some(data)=j.get("userData"){for (key,value) in data.object()?{o.user_data.insert(key.clone(),value.string()?.to_owned());}}
            // In r188 JSON, object matrix is column-major. Affine only.
            let e=o.matrix.elements;if e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{return Err(LoaderError::Unsupported{line:0});}
            Ok(o)
        }
        fn number(j:&crate::json::Json,key:&str,default:f32)->Result<f32,LoaderError>{
            let n=j.get(key).map(|v|v.number()).transpose()?.unwrap_or(default as f64)as f32;
            if !n.is_finite(){return Err(LoaderError::NonFinite{line:0});}Ok(n)
        }
        fn color(j:&crate::json::Json,key:&str,default:crate::Color)->Result<crate::Color,LoaderError>{
            let Some(v)=j.get(key)else{return Ok(default);};let n=v.uint()?;
            if n>0xffffff{return Err(LoaderError::Malformed{line:0});}Ok(crate::Color::hex(n as u32))
        }
        fn offset(j:&crate::json::Json)->Result<Option<crate::ViewOffset>,LoaderError>{
            let Some(v)=j.get("view")else{return Ok(None);};
            if v.get("enabled").map(|x|x.boolean()).transpose()?.unwrap_or(true)==false{return Ok(None);}
            let read=|key|->Result<u32,LoaderError>{u32::try_from(required_json(v,key)?.uint()?).map_err(|_|LoaderError::Malformed{line:0})};
            let out=crate::ViewOffset{full_width:read("fullWidth")?,full_height:read("fullHeight")?,offset_x:read("offsetX")?,offset_y:read("offsetY")?,width:read("width")?,height:read("height")?};
            out.validate().map_err(|_|LoaderError::Malformed{line:0})?;Ok(Some(out))
        }
        fn material_list(j:&crate::json::Json,mats:&BTreeMap<String,Arc<crate::MeshStandardMaterial>>)->Result<(Vec<crate::MeshStandardMaterial>,bool),LoaderError>{
            let value=required_json(j,"material")?;
            let find=|id:&str|mats.get(id).map(|value|(**value).clone()).ok_or(LoaderError::Malformed{line:0});
            if let Ok(id)=value.string(){return Ok((vec![find(id)?],false));}
            let ids=value.array()?;if ids.is_empty()||ids.len()>4096{return Err(LoaderError::Malformed{line:0});}
            Ok((ids.iter().map(|id|find(id.string()?)).collect::<Result<_,_>>()?,true))
        }
        fn charge(data:&crate::BufferGeometryData,budget:&mut usize)->Result<(),LoaderError>{
            let mut count=data.index.as_ref().map_or(0,Vec::len);
            for a in data.attributes.values().chain(data.morph_attributes.values().flatten()){
                count=count.checked_add(a.count().checked_mul(a.item_size()).ok_or(LoaderError::Limit)?).ok_or(LoaderError::Limit)?;
            }
            *budget=budget.checked_add(count).filter(|&n|n<=16_777_216).ok_or(LoaderError::Limit)?;Ok(())
        }
        // Collect UUID world positions for light target references. This reads
        // only the authored local JSON hierarchy; no external lookup.
        fn targets(j:&crate::json::Json,parent:crate::Matrix4,depth:usize,map:&mut BTreeMap<String,Vector3>)->Result<(),LoaderError>{
            if depth>=128||map.len()>100_000{return Err(LoaderError::Limit);}
            let o=object(j)?;let world=parent.multiplied(o.local_matrix().map_err(|_|LoaderError::Malformed{line:0})?);
            if let Some(id)=j.get("uuid"){let id=id.string()?;check_key(id)?;let point=world.transform_point(Vector3::ZERO).map_err(|_|LoaderError::Malformed{line:0})?;
                if map.insert(id.to_owned(),point).is_some(){return Err(LoaderError::Malformed{line:0});}}
            if let Some(children)=j.get("children"){for child in children.array()?{targets(child,world,depth+1,map)?;}}
            Ok(())
        }
        fn walk(j:&crate::json::Json,geometry:&BTreeMap<String,crate::BufferGeometryData>,mats:&BTreeMap<String,Arc<crate::MeshStandardMaterial>>,depth:usize,budget:&mut usize,parent:crate::Matrix4,target_positions:&BTreeMap<String,Vector3>)->Result<crate::Node,LoaderError>{
            if depth>=128{return Err(LoaderError::Limit);}*budget=budget.checked_add(1).filter(|&n|n<=16_777_216).ok_or(LoaderError::Limit)?;
            let kind=required_json(j,"type")?.string()?;
            if (depth!=0||kind!="Scene")&&["backgroundBlurriness","backgroundIntensity","backgroundRotation","environmentIntensity","environmentRotation"].iter().any(|key|j.get(key).is_some()){return Err(LoaderError::Unsupported{line:0});}
            let o=object(j)?;let world=parent.multiplied(o.local_matrix().map_err(|_|LoaderError::Malformed{line:0})?);
            let children=j.get("children").map(|x|x.array()).transpose()?.unwrap_or(&[]);
            if kind=="LOD"{
                let levels=required_json(j,"levels")?.array()?;
                if levels.len()!=children.len()||levels.len()>4096{return Err(LoaderError::Unsupported{line:0});}
                let mut by_id=BTreeMap::new();
                for child in children{let id=required_json(child,"uuid")?.string()?;if by_id.insert(id,child).is_some(){return Err(LoaderError::Malformed{line:0});}}
                let mut lod=crate::Lod::new();lod.object=o;
                lod.auto_update=j.get("autoUpdate").map(|v|v.boolean()).transpose()?.unwrap_or(true);
                lod.transition=j.get("transition").map(|v|v.boolean()).transpose()?.unwrap_or(false);
                let mut previous=0.0f32;
                for record in levels{
                    for key in record.object()?.keys(){if !matches!(key.as_str(),"object"|"distance"|"hysteresis"){return Err(LoaderError::Unsupported{line:0});}}
                    let id=required_json(record,"object")?.string()?;let child=by_id.remove(id).ok_or(LoaderError::Malformed{line:0})?;
                    let distance=number(record,"distance",0.0)?;let hysteresis=number(record,"hysteresis",0.0)?;
                    if distance<previous{return Err(LoaderError::Malformed{line:0});}previous=distance;
                    let node=walk(child,geometry,mats,depth+1,budget,world,target_positions)?;
                    lod.add_level(node,distance,hysteresis).map_err(|_|LoaderError::Malformed{line:0})?;
                }
                if !by_id.is_empty(){return Err(LoaderError::Unsupported{line:0});}
                lod.current_level=lod.children.iter().position(|n|n.object().visible).unwrap_or(0);
                // Transition progress is runtime camera state, not serialized
                // in upstream level records. An explicit update recomputes it.
                lod.transition_progress=0.0;
                return Ok(lod.into());
            }
            if j.get("levels").is_some()||j.get("autoUpdate").is_some()||j.get("transition").is_some(){return Err(LoaderError::Unsupported{line:0});}
            if j.get("shadow").is_some()&&!matches!(kind,"DirectionalLight"|"SpotLight"|"PointLight"){return Err(LoaderError::Unsupported{line:0});}
            let drawable:Option<crate::Node>=match kind{
                "Mesh"=>{
                    let g=geometry.get(required_json(j,"geometry")?.string()?).ok_or(LoaderError::Malformed{line:0})?;
                    charge(g,budget)?;
                    let (materials,multi)=material_list(j,mats)?;
                    let mut data=g.clone();
                    if !multi{data.groups.clear();}
                    if multi&&data.groups.is_empty(){return Err(LoaderError::Malformed{line:0});}
                    if !multi&&j.get("morphTargetInfluences").is_none()&&j.get("morphTargetDictionary").is_none(){
                        if let Ok(g)=data.to_legacy(){Some(crate::Mesh::new(g,materials[0].clone()).into())}
                        else{Some(crate::TypedMesh::new(data,materials).map_err(|_|LoaderError::Malformed{line:0})?.into())}
                    }else{
                        let mut mesh=crate::TypedMesh::new(data,materials).map_err(|_|LoaderError::Malformed{line:0})?;
                        if let Some(weights)=j.get("morphTargetInfluences"){
                            let values=weights.array()?.iter().map(|v|Ok::<_,LoaderError>(v.number()? as f32)).collect::<Result<Vec<_>,_>>()?;
                            mesh.set_morph_weights(&values).map_err(|_|LoaderError::Malformed{line:0})?;
                        }
                        if let Some(names)=j.get("morphTargetDictionary"){
                            let mut names_out=mesh.morph_target_names.clone();let mut occupied=std::collections::BTreeSet::new();
                            for(name,index)in names.object()?{let index=index.uint()?;if !occupied.insert(index){return Err(LoaderError::Malformed{line:0});}*names_out.get_mut(index).ok_or(LoaderError::Malformed{line:0})?=name.clone();}
                            mesh.set_morph_target_names(&names_out).map_err(|_|LoaderError::Malformed{line:0})?;
                        }
                        Some(mesh.into())
                    }
                }
                "Line"|"LineLoop"|"LineSegments"|"Points"=>{
                    let g=geometry.get(required_json(j,"geometry")?.string()?).ok_or(LoaderError::Malformed{line:0})?;
                    let(materials,multi)=material_list(j,mats)?;if multi{return Err(LoaderError::Unsupported{line:0});}
                    let mat=materials.into_iter().next().ok_or(LoaderError::Malformed{line:0})?;
                    charge(g,budget)?;
                    if !g.groups.is_empty()||!g.morph_attributes.is_empty(){return Err(LoaderError::Unsupported{line:0});}
                    if kind=="Points"{
                        let points=crate::TypedPoints::new(g.clone(),mat).map_err(|_|LoaderError::Malformed{line:0})?;
                        Some(points.to_points().map_err(|_|LoaderError::Malformed{line:0})?.into())
                    }else{
                        let topology=match kind{"LineSegments"=>crate::LineTopology::Segments,"LineLoop"=>crate::LineTopology::Loop,_=>crate::LineTopology::Strip};
                        let line=crate::TypedLine::new(g.clone(),mat,topology).map_err(|_|LoaderError::Malformed{line:0})?;
                        Some(line.to_node().map_err(|_|LoaderError::Malformed{line:0})?)
                    }
                }
                "Sprite"=>{
                    let(materials,multi)=material_list(j,mats)?;if multi{return Err(LoaderError::Unsupported{line:0});}
                    let mut sprite=crate::Sprite::new(materials.into_iter().next().ok_or(LoaderError::Malformed{line:0})?);
                    if let Some(center)=j.get("center"){let[x,y]=floats(center)?;sprite.center=Vector2::new(x,y);}
                    Some(sprite.into())
                }
                "PerspectiveCamera"=>{
                    let mut camera=crate::PerspectiveCamera::try_new(number(j,"fov",50.0)?,number(j,"aspect",1.0)?,number(j,"near",0.1)?,number(j,"far",2000.0)?).map_err(|_|LoaderError::Malformed{line:0})?;
                    camera.zoom=number(j,"zoom",1.0)?;camera.focus=number(j,"focus",10.0)?;camera.film_gauge=number(j,"filmGauge",35.0)?;camera.film_offset=number(j,"filmOffset",0.0)?;camera.view=offset(j)?;
                    camera.update_projection_matrix().map_err(|_|LoaderError::Malformed{line:0})?;Some(camera.into())
                }
                "OrthographicCamera"=>{
                    let mut camera=crate::OrthographicCamera::try_new(number(j,"left",-1.0)?,number(j,"right",1.0)?,number(j,"top",1.0)?,number(j,"bottom",-1.0)?,number(j,"near",0.1)?,number(j,"far",2000.0)?).map_err(|_|LoaderError::Malformed{line:0})?;
                    camera.zoom=number(j,"zoom",1.0)?;camera.view=offset(j)?;camera.update_projection_matrix().map_err(|_|LoaderError::Malformed{line:0})?;Some(camera.into())
                }
                "LightProbe"=>{
                    if j.get("shadow").is_some()||j.get("target").is_some(){return Err(LoaderError::Unsupported{line:0});}
                    let raw:[f32;27]=floats(required_json(j,"sh")?)?;
                    let coefficients=std::array::from_fn(|i|Vector3::new(raw[i*3],raw[i*3+1],raw[i*3+2]));
                    let intensity=number(j,"intensity",1.0)?;
                    if intensity<0.0{return Err(LoaderError::Malformed{line:0});}
                    let probe=crate::LightProbe::new(crate::SphericalHarmonics3{coefficients},intensity);
                    Some(probe.into())
                }
                "AmbientLight"|"DirectionalLight"|"HemisphereLight"|"PointLight"|"SpotLight"|"RectAreaLight"=>{
                    let light_kind=match kind{"AmbientLight"=>crate::LightKind::Ambient,"DirectionalLight"=>crate::LightKind::Directional,"HemisphereLight"=>crate::LightKind::Hemisphere,"PointLight"=>crate::LightKind::Point,"SpotLight"=>crate::LightKind::Spot,_=>crate::LightKind::RectArea};
                    let mut light=crate::Light::new(light_kind,color(j,"color",crate::Color::WHITE)?,number(j,"intensity",1.0)?);
                    light.ground_color=color(j,"groundColor",crate::Color::BLACK)?;light.distance=number(j,"distance",0.0)?;light.decay=number(j,"decay",2.0)?;light.angle=number(j,"angle",std::f32::consts::FRAC_PI_3)?;light.penumbra=number(j,"penumbra",0.0)?;
                    light.area_size=Vector2::new(number(j,"width",10.0)?,number(j,"height",10.0)?);light.cast_shadow=o.cast_shadow;
                    if let Some(shadow)=j.get("shadow"){
                        if !matches!(light_kind,crate::LightKind::Directional|crate::LightKind::Spot|crate::LightKind::Point){return Err(LoaderError::Unsupported{line:0});}
                        for key in shadow.object()?.keys(){if !matches!(key.as_str(),"intensity"|"bias"|"normalBias"|"radius"|"mapSize"|"blurSamples"|"mapType"|"autoUpdate"|"focus"|"aspect"|"camera"){return Err(LoaderError::Unsupported{line:0});}}
                        let p=&mut light.shadow_parameters;
                        p.intensity=number(shadow,"intensity",p.intensity)?;p.bias=number(shadow,"bias",p.bias)?;p.normal_bias=number(shadow,"normalBias",p.normal_bias)?;p.radius=number(shadow,"radius",p.radius)?;
                        p.auto_update=shadow.get("autoUpdate").map(|v|v.boolean()).transpose()?.unwrap_or(true);
                        if let Some(value)=shadow.get("mapSize"){let a=value.array()?;if a.len()!=2{return Err(LoaderError::Malformed{line:0});}p.map_size=[u32::try_from(a[0].uint()?).map_err(|_|LoaderError::Limit)?,u32::try_from(a[1].uint()?).map_err(|_|LoaderError::Limit)?];}
                        if let Some(value)=shadow.get("blurSamples"){p.blur_samples=u32::try_from(value.uint()?).map_err(|_|LoaderError::Limit)?;}
                        if let Some(value)=shadow.get("mapType"){p.map_type=crate::ShadowMapType::from_three_id(u32::try_from(value.uint()?).map_err(|_|LoaderError::Limit)?).map_err(|_|LoaderError::Unsupported{line:0})?;}
                        p.validate().map_err(|_|LoaderError::Malformed{line:0})?;
                        if light_kind==crate::LightKind::Spot{
                            light.spot_focus=number(shadow,"focus",1.0)?;
                            light.spot_aspect=shadow.get("aspect").filter(|v|!matches!(v,crate::json::Json::Null)).map(record_f32).transpose()?;
                        }else if shadow.get("focus").is_some()||shadow.get("aspect").is_some(){return Err(LoaderError::Unsupported{line:0});}
                        if let Some(camera)=shadow.get("camera"){
                            let c=walk(camera,geometry,mats,depth+1,budget,crate::Matrix4::new(),target_positions)?;
                            if let crate::Node::Camera(c)=c{light.shadow_camera=Some(c);}else{return Err(LoaderError::Malformed{line:0});}
                        }
                        light.validate_spot_projection().map_err(|_|LoaderError::Malformed{line:0})?;
                    }
                    if let Some(target)=j.get("target"){let point=target_positions.get(target.string()?).ok_or(LoaderError::Malformed{line:0})?;
                        light.target=parent.inverted().and_then(|m|m.transform_point(*point)).map_err(|_|LoaderError::Malformed{line:0})?;}
                    if light.intensity<0.0||light.distance<0.0||light.decay<0.0||light.angle<=0.0||!(0.0..=1.0).contains(&light.penumbra)||light.area_size.x<=0.0||light.area_size.y<=0.0{return Err(LoaderError::Malformed{line:0});}
                    Some(crate::Node::Light(light))
                }
                "Scene"|"Group"|"Object3D"=>None,
                _=>return Err(LoaderError::Unsupported{line:0}),
            };
            if let Some(mut node)=drawable{
                if children.is_empty(){*node.object_mut()=o;return Ok(node);}
                // A transform group retains the drawable and original children
                // with identity-local drawable; camera/light-specific target
                // references involving children are not silently rebased.
                if matches!(&node,crate::Node::Camera(_)|crate::Node::Light(_)){return Err(LoaderError::Unsupported{line:0});}
                let mut group=crate::Group::new();group.object=o.clone();node.object_mut().name=o.name.clone();group.add(node);
                for child in children{group.add(walk(child,geometry,mats,depth+1,budget,world,target_positions)?);}return Ok(group.into());
            }
            let mut group=crate::Group::new();group.object=o;for child in children{group.add(walk(child,geometry,mats,depth+1,budget,world,target_positions)?);}Ok(group.into())
        }
        let root=required_json(&doc,"object")?;let mut scene=Scene::new();
        if let Some(background)=root.get("background"){
            if let Ok(color)=background.uint(){if color>0xffffff{return Err(LoaderError::Malformed{line:0});}scene.background=Some(crate::Color::hex(color as u32));}
            else{scene.background_texture=Some(textures.get(background.string()?).cloned().ok_or(LoaderError::Malformed{line:0})?);}
        }
        if let Some(environment)=root.get("environment"){scene.environment=Some(textures.get(environment.string()?).cloned().ok_or(LoaderError::Malformed{line:0})?);}
        // Scene metadata is stored independently of resource and render state.
        fn scene_rotation(value:Option<&crate::json::Json>)->Result<crate::Euler,LoaderError>{
            let Some(value)=value else{return Ok(crate::Euler::default());};
            let a=value.array()?;if a.len()!=4{return Err(LoaderError::Malformed{line:0});}
            if a[3].string()?!="XYZ"{return Err(LoaderError::Unsupported{line:0});}
            Ok(crate::Euler::new(record_f32(&a[0])?,record_f32(&a[1])?,record_f32(&a[2])?))
        }
        scene.background_blurriness=number(root,"backgroundBlurriness",0.0)?;
        scene.background_intensity=number(root,"backgroundIntensity",1.0)?;
        scene.environment_intensity=number(root,"environmentIntensity",1.0)?;
        if !(0.0..=1.0).contains(&scene.background_blurriness)||scene.background_intensity<0.0||scene.environment_intensity<0.0{
            return Err(LoaderError::Malformed{line:0});
        }
        scene.background_rotation=scene_rotation(root.get("backgroundRotation"))?;
        scene.environment_rotation=scene_rotation(root.get("environmentRotation"))?;
        if let Some(fog)=root.get("fog"){
            let c=color(fog,"color",crate::Color::WHITE)?;
            scene.fog=Some(match required_json(fog,"type")?.string()?{
                "Fog"=>crate::FogMode::Linear(crate::Fog::new(c,number(fog,"near",1.0)?,number(fog,"far",1000.0)?)),
                "FogExp2"=>crate::FogMode::Exponential(crate::FogExp2::new(c,number(fog,"density",0.00025)?)),
                _=>return Err(LoaderError::Unsupported{line:0}),
            });
        }
        let mut target_positions=BTreeMap::new();targets(root,crate::Matrix4::new(),0,&mut target_positions)?;
        let mut budget=0;scene.add(walk(root,&geometry,&mats,0,&mut budget,crate::Matrix4::new(),&target_positions)?);Ok(scene)
    }
}
impl Loader for ObjectLoader{type Output=Scene;fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{ObjectLoader::parse(self,bytes)}}

/// Raw local pixel layout. A decoder at the application boundary supplies
/// dimensions and format; this crate does not guess image/file codecs.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct RawImageLayout{pub width:u32,pub height:u32,pub depth:u32,pub format:crate::PixelFormat}
impl RawImageLayout{
    pub fn parse(self,bytes:&[u8])->Result<crate::TextureImage,LoaderError>{
        check_bytes(bytes)?;
        let required=(self.width as usize).checked_mul(self.height as usize).and_then(|n|n.checked_mul(self.depth as usize)).filter(|&n|n>0&&n<=16_777_216).and_then(|n|n.checked_mul(self.format.channels())).ok_or(LoaderError::Limit)?;
        if required!=bytes.len(){return Err(LoaderError::Malformed{line:0});}
        crate::TextureImage::new(self.width,self.height,self.depth,self.format,crate::TexelData::U8(bytes.to_vec())).map_err(|_|LoaderError::Malformed{line:0})
    }
}
#[derive(Clone,Copy,Debug)]
pub struct ImageLoader{pub layout:RawImageLayout}
impl ImageLoader{pub fn new(layout:RawImageLayout)->Self{Self{layout}}}
impl Loader for ImageLoader{type Output=crate::TextureImage;fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{self.layout.parse(bytes)}}
/// Rust raw-buffer equivalent of ImageBitmapLoader. No browser bitmap handles,
/// color conversion or image codec is implicitly invoked.
pub type ImageBitmapLoader=ImageLoader;
#[derive(Clone,Copy,Debug)]pub struct TextureLoader{pub layout:RawImageLayout,pub color_space:crate::ColorSpace}
impl TextureLoader{pub fn new(layout:RawImageLayout,color_space:crate::ColorSpace)->Self{Self{layout,color_space}}}
impl Loader for TextureLoader{
    type Output=crate::Texture;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        if self.layout.depth!=1{return Err(LoaderError::Unsupported{line:0});}
        let mut t=crate::Texture::new(crate::Source::new(crate::SourceData::Image(self.layout.parse(bytes)?)));t.color_space=self.color_space;Ok(t)
    }
}
#[derive(Clone,Copy,Debug)]pub struct DataTextureLoader{pub layout:RawImageLayout}
impl DataTextureLoader{pub fn new(layout:RawImageLayout)->Self{Self{layout}}}
impl Loader for DataTextureLoader{
    type Output=crate::DataTexture;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{crate::DataTexture::new(self.layout.parse(bytes)?).map_err(|_|LoaderError::Malformed{line:0})}
}
#[derive(Clone,Copy,Debug)]pub struct CubeTextureLoader{pub layout:RawImageLayout,pub color_space:crate::ColorSpace}
impl CubeTextureLoader{
    pub fn new(layout:RawImageLayout,color_space:crate::ColorSpace)->Self{Self{layout,color_space}}
    pub fn parse_faces(&self,faces:[&[u8];6])->Result<crate::CubeTexture,LoaderError>{
        if self.layout.width!=self.layout.height||self.layout.depth!=1{return Err(LoaderError::Malformed{line:0});}
        let total=faces.iter().try_fold(0usize,|n,f|n.checked_add(f.len())).filter(|&n|n<=MAX_BYTES).ok_or(LoaderError::Limit)?;let _=total;
        let mut out=Vec::with_capacity(6);for face in faces{out.push(self.layout.parse(face)?);}
        let images:[crate::TextureImage;6]=out.try_into().map_err(|_|LoaderError::Malformed{line:0})?;
        let mut texture=crate::CubeTexture::new(images).map_err(|_|LoaderError::Malformed{line:0})?;texture.color_space=self.color_space;Ok(texture)
    }
}
impl Loader for CubeTextureLoader{
    type Output=crate::CubeTexture;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        if !bytes.len().is_multiple_of(6){return Err(LoaderError::Malformed{line:0});}
        let n=bytes.len()/6;self.parse_faces(std::array::from_fn(|i|&bytes[i*n..(i+1)*n]))
    }
}
#[derive(Clone,Debug)]pub struct CompressedTextureLoader{pub format:String,pub mip_layout:Vec<(u32,u32,u32,usize)>}
impl CompressedTextureLoader{
    pub fn new(format:impl Into<String>,mip_layout:Vec<(u32,u32,u32,usize)>)->Self{Self{format:format.into(),mip_layout}}
}
impl Loader for CompressedTextureLoader{
    type Output=crate::CompressedTexture;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{
        check_bytes(bytes)?;
        if self.format.is_empty()||self.mip_layout.is_empty()||self.mip_layout.len()>32{return Err(LoaderError::Malformed{line:0});}
        let mut offset=0usize;let mut mips=Vec::new();
        for &(width,height,depth,len) in &self.mip_layout{
            if len==0{return Err(LoaderError::Malformed{line:0});}
            let end=offset.checked_add(len).ok_or(LoaderError::Limit)?;
            let data=bytes.get(offset..end).ok_or(LoaderError::Malformed{line:0})?.to_vec();
            mips.push(crate::CompressedMip{width,height,depth,data});offset=end;
        }
        if offset!=bytes.len(){return Err(LoaderError::Malformed{line:0});}
        crate::CompressedTexture::new(self.format.clone(),mips).map_err(|_|LoaderError::Malformed{line:0})
    }
}

#[derive(Clone,Copy,Debug,Default)]pub struct PngImageLoader;
impl PngImageLoader{pub fn new()->Self{Self}}
impl Loader for PngImageLoader{
    type Output=crate::TextureImage;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{check_bytes(bytes)?;crate::decode_png_texture(bytes).map_err(|_|LoaderError::Malformed{line:0})}
}
impl ImageLoader{
    pub fn parse_png(&self,bytes:&[u8])->Result<crate::TextureImage,LoaderError>{
        let image=PngImageLoader.parse(bytes)?;
        if image.width!=self.layout.width||image.height!=self.layout.height||image.depth!=self.layout.depth||image.format!=self.layout.format{return Err(LoaderError::Malformed{line:0});}Ok(image)
    }
}
impl TextureLoader{
    pub fn parse_png(&self,bytes:&[u8])->Result<crate::Texture,LoaderError>{
        let image=ImageLoader::new(self.layout).parse_png(bytes)?;
        if image.depth!=1{return Err(LoaderError::Unsupported{line:0});}
        let mut t=crate::Texture::new(crate::Source::new(crate::SourceData::Image(image)));t.color_space=self.color_space;Ok(t)
    }
}
impl DataTextureLoader{
    pub fn parse_png(&self,bytes:&[u8])->Result<crate::DataTexture,LoaderError>{
        let image=ImageLoader::new(self.layout).parse_png(bytes)?;
        crate::DataTexture::new(image).map_err(|_|LoaderError::Malformed{line:0})
    }
}
impl CubeTextureLoader{
    pub fn parse_png_faces(&self,faces:[&[u8];6])->Result<crate::CubeTexture,LoaderError>{
        let loader=ImageLoader::new(self.layout);let mut data=Vec::with_capacity(6);let mut total=0usize;
        for face in faces{let image=loader.parse_png(face)?;total=total.checked_add(image.width as usize*image.height as usize*image.format.channels()).filter(|&n|n<=MAX_BYTES).ok_or(LoaderError::Limit)?;data.push(image);}
        let faces:[crate::TextureImage;6]=data.try_into().map_err(|_|LoaderError::Malformed{line:0})?;
        let mut t=crate::CubeTexture::new(faces).map_err(|_|LoaderError::Malformed{line:0})?;t.color_space=self.color_space;Ok(t)
    }
}

// Native Three.js r188 constructor records. Parameters are top-level camelCase
// fields, as consumed by ObjectLoader.parseGeometries and each class's fromJSON.
// Reference: ef8cc6431ec0caea30aa9326dcf5d55d83f77391 src/loaders/ObjectLoader.js,
// src/geometries/{Box,Plane,Sphere,Circle,Ring,Cylinder,Cone,Torus,Capsule,
// Tetrahedron,Octahedron,Icosahedron,Dodecahedron,TorusKnot,Lathe,Polyhedron}Geometry.js.
// Reconstruct with the crate's existing bounded constructors; this is not
// bit-identical to JavaScript tessellation, especially seams and UV conventions.

fn record_attribute_error(error:crate::AttributeError)->LoaderError{
    match error{
        crate::AttributeError::Limit=>LoaderError::Limit,
        crate::AttributeError::Geometry(e)=>LoaderError::Geometry(e),
        crate::AttributeError::UnsupportedLegacy=>LoaderError::Unsupported{line:0},
        _=>LoaderError::Malformed{line:0},
    }
}
fn record_f32(value:&crate::json::Json)->Result<f32,LoaderError>{
    let n=value.number()? as f32;
    if !n.is_finite(){return Err(LoaderError::NonFinite{line:0})}Ok(n)
}
fn record_typed(geometry:impl Into<crate::BufferGeometry>)->Result<crate::BufferGeometryData,LoaderError>{
    use crate::{BufferGeometry,BufferGeometryData,BufferAttribute};
    let g=geometry.into();g.validate()?;
    let BufferGeometry{positions,normals,uvs,colors,indices}=g;
    let mut out=BufferGeometryData::new();
    let a=BufferAttribute::new(positions.into_iter().flat_map(|v|[v.x,v.y,v.z]).collect(),3,false).map_err(record_attribute_error)?;
    out.set_attribute("position",a).map_err(record_attribute_error)?;
    if !normals.is_empty(){
        let a=BufferAttribute::new(normals.into_iter().flat_map(|v|[v.x,v.y,v.z]).collect(),3,false).map_err(record_attribute_error)?;
        out.set_attribute("normal",a).map_err(record_attribute_error)?;
    }
    if !uvs.is_empty(){
        let a=BufferAttribute::new(uvs.into_iter().flat_map(|v|[v.x,v.y]).collect(),2,false).map_err(record_attribute_error)?;
        out.set_attribute("uv",a).map_err(record_attribute_error)?;
    }
    if !colors.is_empty(){
        let a=BufferAttribute::new(colors.into_iter().flat_map(|v|v.to_array()).collect(),3,false).map_err(record_attribute_error)?;
        out.set_attribute("color",a).map_err(record_attribute_error)?;
    }
    out.set_index(Some(indices)).map_err(record_attribute_error)?;
    out.validate().map_err(record_attribute_error)?;Ok(out)
}
fn record_fields(j:&crate::json::Json,fields:&[&str])->Result<(),LoaderError>{
    for key in j.object()?.keys(){
        if !matches!(key.as_str(),"type"|"metadata"|"uuid"|"name"|"userData")&&!fields.contains(&key.as_str()){
            return Err(LoaderError::Unsupported{line:0})
        }
    }
    // These fields describe record identity, not geometry parameters. The
    // containing ObjectLoader is responsible for UUID lookup and naming.
    if let Some(value)=j.get("uuid"){value.string()?;}
    if let Some(value)=j.get("name"){value.string()?;}
    if let Some(value)=j.get("metadata"){value.object()?;}
    // BufferGeometryData has no arbitrary userData channel. Refuse dropping it.
    if let Some(value)=j.get("userData"){if !value.object()?.is_empty(){return Err(LoaderError::Unsupported{line:0})}}
    Ok(())
}
fn record_lathe_points(j:&crate::json::Json)->Result<Vec<crate::Vector2>,LoaderError>{
    let Some(value)=j.get("points") else{
        return Ok(vec![crate::Vector2::new(0.0,-0.5),crate::Vector2::new(0.5,0.0),crate::Vector2::new(0.0,0.5)])
    };
    let points=value.array()?;
    if points.len()>1_000_000{return Err(LoaderError::Limit)}
    points.iter().map(|p|{
        if p.object()?.len()!=2{return Err(LoaderError::Malformed{line:0})}
        Ok(crate::Vector2::new(record_f32(required_json(p,"x")?)?,record_f32(required_json(p,"y")?)?))
    }).collect()
}
fn record_polyhedron(j:&crate::json::Json)->Result<(Vec<crate::Vector3>,Vec<u32>),LoaderError>{
    // Native defaults are empty arrays, which cannot produce the crate's
    // supported closed polyhedron. Require authored data rather than a fallback.
    let vertices=required_json(j,"vertices")?.array()?;
    let indices=required_json(j,"indices")?.array()?;
    if vertices.len()>3_000_000||indices.len()>1_000_000{return Err(LoaderError::Limit)}
    if vertices.is_empty()||indices.is_empty()||vertices.len()%3!=0||indices.len()%3!=0{
        return Err(LoaderError::Malformed{line:0})
    }
    let points=vertices.chunks_exact(3).map(|p|{
        Ok(crate::Vector3::new(record_f32(&p[0])?,record_f32(&p[1])?,record_f32(&p[2])?))
    }).collect::<Result<Vec<_>,LoaderError>>()?;
    let indices=indices.iter().map(|i|u32::try_from(i.uint()?).map_err(|_|LoaderError::Malformed{line:0})).collect::<Result<Vec<_>,LoaderError>>()?;
    Ok((points,indices))
}

fn shape_record_error(error:crate::ThreeJsonError)->LoaderError{
    match error{
        crate::ThreeJsonError::TooLarge=>LoaderError::Limit,
        crate::ThreeJsonError::UnsupportedFeature(_)=>LoaderError::Unsupported{line:0},
        crate::ThreeJsonError::Geometry(e)=>LoaderError::Geometry(e),
        crate::ThreeJsonError::Attribute(e)=>record_attribute_error(e),
        _=>LoaderError::Malformed{line:0},
    }
}
/// Resolves local Shape UUID resources. Native curve sweep and custom UV
/// callbacks are unsupported by the straight extruder and must not disappear.
fn parse_shape_geometry_record(j:&crate::json::Json,shapes:&BTreeMap<String,crate::Shape>)->Result<crate::BufferGeometryData,LoaderError>{
    let ids=required_json(j,"shapes")?.array()?;
    if ids.is_empty()||ids.len()>256{return Err(LoaderError::Limit);}
    let selected=ids.iter().map(|id|shapes.get(id.string()?).cloned().ok_or(LoaderError::Malformed{line:0})).collect::<Result<Vec<_>,_>>()?;
    match required_json(j,"type")?.string()?{
        "ShapeGeometry"=>{
            record_fields(j,&["shapes","curveSegments"])?;
            let segments=j.get("curveSegments").map(|v|v.uint()).transpose()?.unwrap_or(12);
            crate::ShapeGeometry::try_from_shapes_grouped(&selected,segments).map_err(record_attribute_error)
        }
        "ExtrudeGeometry"=>{
            record_fields(j,&["shapes","options"])?;
            let mut opt=crate::ExtrudeOptions{depth:1.0,curve_segments:12,bevel_enabled:true,bevel_size:0.1,bevel_thickness:0.2,bevel_segments:3,steps:1,bevel_offset:0.0};
            let mut curve_path=None;
            if let Some(options)=j.get("options"){
                for field in options.object()?.keys(){
                    if !matches!(field.as_str(),"curveSegments"|"depth"|"steps"|"bevelEnabled"|"bevelThickness"|"bevelSize"|"bevelOffset"|"bevelSegments"|"extrudePath"){return Err(LoaderError::Unsupported{line:0});}
                }
                let num=|name:&str,default:f32|->Result<f32,LoaderError>{Ok(options.get(name).map(record_f32).transpose()?.unwrap_or(default))};
                let count=|name:&str,default:usize|->Result<usize,LoaderError>{Ok(options.get(name).map(|v|v.uint()).transpose()?.unwrap_or(default))};
                opt.depth=num("depth",opt.depth)?;opt.steps=count("steps",opt.steps)?;opt.curve_segments=count("curveSegments",opt.curve_segments)?;
                opt.bevel_enabled=options.get("bevelEnabled").map(|v|v.boolean()).transpose()?.unwrap_or(opt.bevel_enabled);
                opt.bevel_thickness=num("bevelThickness",opt.bevel_thickness)?;opt.bevel_size=num("bevelSize",opt.bevel_thickness-0.1)?;
                opt.bevel_offset=num("bevelOffset",opt.bevel_offset)?;opt.bevel_segments=count("bevelSegments",opt.bevel_segments)?;
                if let Some(path)=options.get("extrudePath"){curve_path=Some(crate::CurveRecord3::from_three_json_value(path).map_err(shape_record_error)?);}
            }
            // r188 path extrusion ignores depth and disables bevel; native
            // open-sweep support retains the cap and side material groups.
            if let Some(path)=curve_path{
                crate::ExtrudeGeometry::try_from_shapes_curve_grouped(&selected,&path,opt.steps,opt.curve_segments).map_err(record_attribute_error)
            }else{crate::ExtrudeGeometry::try_from_shapes_grouped(&selected,opt).map_err(record_attribute_error)}
        }
        _=>Err(LoaderError::Unsupported{line:0}),
    }
}
/// Parse a single native Three.js ordinary primitive geometry record or a raw
/// BufferGeometry record. Defaults are r188 constructor defaults; Rust integer
/// segment/detail parameters are checked, not floored. Unknown classes and
/// unsupported parameters fail instead of silently substituting a primitive.
pub(crate) fn parse_geometry_record(j:&crate::json::Json)->Result<crate::BufferGeometryData,crate::LoaderError>{
    use crate::{
        BoxGeometry,PlaneGeometry,SphereGeometry,CircleGeometry,RingGeometry,CylinderGeometry,
        TorusGeometry,CapsuleGeometry,TetrahedronGeometry,OctahedronGeometry,IcosahedronGeometry,
        DodecahedronGeometry,TorusKnotGeometry,LatheGeometry,PolyhedronGeometry,
    };
    use std::f32::consts::{PI,TAU};
    let kind=required_json(j,"type")?.string()?;
    let num=|name:&str,def:f32|->Result<f32,LoaderError>{j.get(name).map(record_f32).transpose().map(|n|n.unwrap_or(def))};
    let integer=|name:&str,def:usize|->Result<usize,LoaderError>{Ok(j.get(name).map(|n|n.uint()).transpose()?.unwrap_or(def))};
    let boolean=|name:&str,def:bool|->Result<bool,LoaderError>{Ok(j.get(name).map(|n|n.boolean()).transpose()?.unwrap_or(def))};
    match kind{
        "BufferGeometry"=>{
            // Current raw loader still performs its attribute/index/group and
            // unsupported interleaved/indirect checks. Native constructor
            // records cannot sneak a raw data payload into a different class.
            record_fields(j,&["data","attributes","index","groups","morphAttributes","morphTargetsRelative","drawRange"])?;
            BufferGeometryLoader::parse_value(j)
        }
        "BoxGeometry"=>{
            record_fields(j,&["width","height","depth","widthSegments","heightSegments","depthSegments"])?;
            BoxGeometry::with_segments_grouped(num("width",1.0)?,num("height",1.0)?,num("depth",1.0)?,
                integer("widthSegments",1)?,integer("heightSegments",1)?,integer("depthSegments",1)?)
                .map_err(record_attribute_error)
        }
        "PlaneGeometry"=>{
            record_fields(j,&["width","height","widthSegments","heightSegments"])?;
            record_typed(PlaneGeometry::with_segments(num("width",1.0)?,num("height",1.0)?,
                integer("widthSegments",1)?,integer("heightSegments",1)?)?)
        }
        "SphereGeometry"=>{
            record_fields(j,&["radius","widthSegments","heightSegments","phiStart","phiLength","thetaStart","thetaLength"])?;
            record_typed(SphereGeometry::with_angles(num("radius",1.0)?,integer("widthSegments",32)?,integer("heightSegments",16)?,
                num("phiStart",0.0)?,num("phiLength",TAU)?,num("thetaStart",0.0)?,num("thetaLength",PI)?)?)
        }
        "CircleGeometry"=>{
            record_fields(j,&["radius","segments","thetaStart","thetaLength"])?;
            record_typed(CircleGeometry::with_angles(num("radius",1.0)?,integer("segments",32)?,
                num("thetaStart",0.0)?,num("thetaLength",TAU)?)?)
        }
        "RingGeometry"=>{
            record_fields(j,&["innerRadius","outerRadius","thetaSegments","phiSegments","thetaStart","thetaLength"])?;
            record_typed(RingGeometry::with_angles(num("innerRadius",0.5)?,num("outerRadius",1.0)?,
                integer("thetaSegments",32)?,integer("phiSegments",1)?,num("thetaStart",0.0)?,num("thetaLength",TAU)?)?)
        }
        "CylinderGeometry"=>{
            record_fields(j,&["radiusTop","radiusBottom","height","radialSegments","heightSegments","openEnded","thetaStart","thetaLength"])?;
            CylinderGeometry::with_angles_grouped(num("radiusTop",1.0)?,num("radiusBottom",1.0)?,num("height",1.0)?,
                integer("radialSegments",32)?,integer("heightSegments",1)?,boolean("openEnded",false)?,
                num("thetaStart",0.0)?,num("thetaLength",TAU)?).map_err(record_attribute_error)
        }
        "ConeGeometry"=>{
            record_fields(j,&["radius","height","radialSegments","heightSegments","openEnded","thetaStart","thetaLength"])?;
            // Cone's native constructor delegates to the cylinder with top radius 0.
            // Preserve side slot 0 and bottom slot 2; slot 1 is absent.
            CylinderGeometry::with_angles_grouped(0.0,num("radius",1.0)?,num("height",1.0)?,
                integer("radialSegments",32)?,integer("heightSegments",1)?,boolean("openEnded",false)?,
                num("thetaStart",0.0)?,num("thetaLength",TAU)?).map_err(record_attribute_error)
        }
        "TubeGeometry"=>{
            record_fields(j,&["path","tubularSegments","radius","radialSegments","closed"])?;
            let path=crate::CurveRecord3::from_three_json_value(required_json(j,"path")?).map_err(shape_record_error)?;
            record_typed(crate::TubeGeometry::try_from_curve(&path,integer("tubularSegments",64)?,num("radius",1.0)?,integer("radialSegments",8)?,boolean("closed",false)?)?)
        }
        "TorusGeometry"=>{
            record_fields(j,&["radius","tube","radialSegments","tubularSegments","arc","thetaStart","thetaLength"])?;
            record_typed(TorusGeometry::with_angles(num("radius",1.0)?,num("tube",0.4)?,integer("radialSegments",12)?,
                integer("tubularSegments",48)?,num("arc",TAU)?,num("thetaStart",0.0)?,num("thetaLength",TAU)?)?)
        }
        "CapsuleGeometry"=>{
            // r188 renamed the straight section parameter height, not total tip-to-tip length.
            record_fields(j,&["radius","height","capSegments","radialSegments","heightSegments"])?;
            record_typed(CapsuleGeometry::with_height_segments(num("radius",1.0)?,num("height",1.0)?,
                integer("capSegments",4)?,integer("radialSegments",8)?,integer("heightSegments",1)?)?)
        }
        "TetrahedronGeometry"=>{
            record_fields(j,&["radius","detail"])?;
            record_typed(TetrahedronGeometry::with_three_detail(num("radius",1.0)?,integer("detail",0)?)?)
        }
        "OctahedronGeometry"=>{
            record_fields(j,&["radius","detail"])?;
            record_typed(OctahedronGeometry::with_three_detail(num("radius",1.0)?,integer("detail",0)?)?)
        }
        "IcosahedronGeometry"=>{
            record_fields(j,&["radius","detail"])?;
            record_typed(IcosahedronGeometry::with_three_detail(num("radius",1.0)?,integer("detail",0)?)?)
        }
        "DodecahedronGeometry"=>{
            record_fields(j,&["radius","detail"])?;
            record_typed(DodecahedronGeometry::with_three_detail(num("radius",1.0)?,integer("detail",0)?)?)
        }
        "TorusKnotGeometry"=>{
            record_fields(j,&["radius","tube","tubularSegments","radialSegments","p","q"])?;
            record_typed(TorusKnotGeometry::try_new(num("radius",1.0)?,num("tube",0.4)?,
                integer("tubularSegments",64)?,integer("radialSegments",8)?,integer("p",2)?,integer("q",3)?)?)
        }
        "LatheGeometry"=>{
            record_fields(j,&["points","segments","phiStart","phiLength"])?;
            let points=record_lathe_points(j)?;
            record_typed(LatheGeometry::try_new(&points,integer("segments",12)?,num("phiStart",0.0)?,num("phiLength",TAU)?)?)
        }
        "PolyhedronGeometry"=>{
            record_fields(j,&["vertices","indices","radius","detail"])?;
            let (vertices,indices)=record_polyhedron(j)?;
            record_typed(PolyhedronGeometry::try_new(&vertices,&indices,num("radius",1.0)?,integer("detail",0)?)?)
        }
        _=>Err(LoaderError::Unsupported{line:0}),
    }
}

impl GLTFLoader {
    /// Names in authored variant order, for caller choice by explicit index.
    pub fn material_variant_names(&self,bytes:&[u8])->Result<Vec<String>,LoaderError>{
        check_bytes(bytes)?;
        Ok(if bytes.starts_with(b"glTF"){crate::glb_material_variant_names(bytes)?}
            else{crate::gltf_json_material_variant_names(bytes)?})
    }
    pub fn parse_glb_variant(&self,bytes:&[u8],variant:usize,images:&[Option<crate::GltfImageInput<'_>>])->Result<Scene,LoaderError>{
        check_bytes(bytes)?;Ok(crate::import_glb_with_material_variant_and_images(bytes,variant,images)?)
    }
    pub fn parse_json_variant(&self,bytes:&[u8],variant:usize,buffers:&[Option<&[u8]>],images:&[Option<crate::GltfImageInput<'_>>])->Result<Scene,LoaderError>{
        check_bytes(bytes)?;Ok(crate::import_gltf_json_with_material_variant(bytes,variant,buffers,images)?)
    }
}

impl GLTFLoader {
    /// Pinned r188 draft material conventions are never enabled by parse().
    pub fn parse_glb_r188_material_extensions(&self,bytes:&[u8],images:&[Option<crate::GltfImageInput<'_>>],variant:Option<usize>)->Result<Scene,LoaderError>{
        check_bytes(bytes)?;Ok(crate::import_glb_with_r188_material_extensions(bytes,images,variant)?)
    }
    pub fn parse_json_r188_material_extensions(&self,bytes:&[u8],buffers:&[Option<&[u8]>],images:&[Option<crate::GltfImageInput<'_>>],variant:Option<usize>)->Result<Scene,LoaderError>{
        check_bytes(bytes)?;Ok(crate::import_gltf_json_with_r188_material_extensions(bytes,buffers,images,variant)?)
    }
}
