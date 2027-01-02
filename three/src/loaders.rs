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
    pub fn parse(&self,bytes:&[u8])->Result<Scene,LoaderError>{
        check_bytes(bytes)?;Ok(import_glb(bytes)?)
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
