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
    Ok(out)
}
fn attribute(j:&crate::json::Json)->Result<crate::AttributeData,LoaderError>{
    if j.get("isInterleavedBufferAttribute").is_some()||j.get("data").is_some(){return Err(LoaderError::Unsupported{line:0});}
    Ok(match required_json(j,"type")?.string()?{
        "Float32Array"=>raw_attr::<f32>(j)?.into(),"Float64Array"=>raw_attr::<f64>(j)?.into(),
        "Uint8Array"=>raw_attr::<u8>(j)?.into(),"Uint16Array"=>raw_attr::<u16>(j)?.into(),"Uint32Array"=>raw_attr::<u32>(j)?.into(),
        "Int8Array"=>raw_attr::<i8>(j)?.into(),"Int16Array"=>raw_attr::<i16>(j)?.into(),"Int32Array"=>raw_attr::<i32>(j)?.into(),
        "Uint8ClampedArray"=>{
            let size=required_json(j,"itemSize")?.uint()?;
            let normalized=j.get("normalized").map(|v|v.boolean()).transpose()?.unwrap_or(false);
            let data=required_json(j,"array")?.array()?;
            if data.len()>16_777_216{return Err(LoaderError::Limit);}
            let values=data.iter().map(|v|{let n=v.uint()?;Ok(crate::Uint8Clamped(u8::try_from(n).map_err(|_|LoaderError::Malformed{line:0})?))}).collect::<Result<Vec<_>,LoaderError>>()?;
            crate::BufferAttribute::new(values,size,normalized).map_err(|_|LoaderError::Malformed{line:0})?.into()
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
        let d=root.get("data").unwrap_or(root);
        if d.get("interleavedBuffers").is_some()||d.get("arrayBuffers").is_some()||d.get("indirect").is_some(){return Err(LoaderError::Unsupported{line:0});}
        let mut out=crate::BufferGeometryData::new();
        for (name,a) in required_json(d,"attributes")?.object()?{out.attributes.insert(name.clone(),attribute(a)?);}
        if let Some(index)=d.get("index"){
            let kind=required_json(index,"type")?.string()?;
            if !matches!(kind,"Uint16Array"|"Uint32Array"|"Uint8Array"){return Err(LoaderError::Unsupported{line:0});}
            let cap=match kind{"Uint8Array"=>u8::MAX as usize,"Uint16Array"=>u16::MAX as usize,_=>u32::MAX as usize};
            let values=required_json(index,"array")?.array()?;
            if values.len()>16_777_216{return Err(LoaderError::Limit);}
            out.index=Some(values.iter().map(|x|{let n=x.uint()?;if n>cap{return Err(LoaderError::Malformed{line:0});}Ok(n as u32)}).collect::<Result<Vec<_>,_>>()?);
        }
        if let Some(groups)=d.get("groups"){for g in groups.array()?{out.groups.push(crate::GeometryGroup{start:required_json(g,"start")?.uint()?,count:required_json(g,"count")?.uint()?,material_index:required_json(g,"materialIndex")?.uint()?});}}
        if let Some(morph)=d.get("morphAttributes"){for (key,attrs) in morph.object()?{out.morph_attributes.insert(key.clone(),attrs.array()?.iter().map(attribute).collect::<Result<Vec<_>,_>>()?);}}
        out.morph_targets_relative=d.get("morphTargetsRelative").map(|v|v.boolean()).transpose()?.unwrap_or(false);
        if let Some(range)=d.get("drawRange"){out.draw_range=crate::DrawRange{start:required_json(range,"start")?.uint()?,count:Some(required_json(range,"count")?.uint()?)};}
        out.validate().map_err(|_|LoaderError::Malformed{line:0})?;Ok(out)
    }
}
impl Loader for BufferGeometryLoader{type Output=crate::BufferGeometryData;fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{BufferGeometryLoader::parse(self,bytes)}}

#[derive(Clone,Copy,Debug,Default)]
pub struct MaterialLoader;
impl MaterialLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<crate::MeshStandardMaterial,LoaderError>{check_bytes(bytes)?;Self::parse_value(&crate::json::parse(bytes)?)}
    fn parse_value(j:&crate::json::Json)->Result<crate::MeshStandardMaterial,LoaderError>{
        use crate::MaterialModel as M;
        let number=|name:&str,def:f32|->Result<f32,LoaderError>{let value=j.get(name).map(|n|n.number()).transpose()?.unwrap_or(f64::from(def)) as f32;if !value.is_finite(){return Err(LoaderError::NonFinite{line:0});}Ok(value)};
        let boolean=|name:&str,def:bool|->Result<bool,LoaderError>{Ok(j.get(name).map(|v|v.boolean()).transpose()?.unwrap_or(def))};
        let color=|name:&str,default:crate::Color|->Result<crate::Color,LoaderError>{if let Some(v)=j.get(name){let n=v.uint()?;if n>0xffffff{return Err(LoaderError::Malformed{line:0});}Ok(crate::Color::hex(n as u32))}else{Ok(default)}};
        let model=match required_json(j,"type")?.string()?{
            "MeshStandardMaterial"=>M::Standard,"MeshPhysicalMaterial"=>M::Physical,"MeshBasicMaterial"=>M::Basic,"MeshLambertMaterial"=>M::Lambert,
            "MeshPhongMaterial"=>M::Phong{specular:color("specular",crate::Color::hex(0x111111))?,shininess:number("shininess",30.0)?},
            "MeshToonMaterial"=>M::Toon{steps:3},"MeshNormalMaterial"=>M::Normal,"MeshMatcapMaterial"=>M::Matcap,
            "LineBasicMaterial"=>M::LineBasic{linewidth:number("linewidth",1.0)?},
            "LineDashedMaterial"=>M::LineDashed{linewidth:number("linewidth",1.0)?,scale:number("scale",1.0)?,dash_size:number("dashSize",3.0)?,gap_size:number("gapSize",1.0)?},
            "PointsMaterial"=>M::Points{size:number("size",1.0)?,size_attenuation:boolean("sizeAttenuation",true)?},
            "SpriteMaterial"=>M::Sprite{rotation:number("rotation",0.0)?,size_attenuation:boolean("sizeAttenuation",true)?},
            _=>return Err(LoaderError::Unsupported{line:0}),
        };
        for key in j.object()?.keys(){if !matches!(key.as_str(),"metadata"|"uuid"|"type"|"name"|"color"|"normalScale"|"clearcoatNormalScale"|"aoMapIntensity"|"ior"|"transmission"|"thickness"|"attenuationDistance"|"attenuationColor"|"sheen"|"sheenColor"|"sheenRoughness"|"iridescence"|"iridescenceIOR"|"iridescenceThicknessRange"|"anisotropy"|"anisotropyRotation"|"specularIntensity"|"specularColor"|"dispersion"|"roughness"|"metalness"|"emissive"|"emissiveIntensity"|"opacity"|"transparent"|"vertexColors"|"flatShading"|"side"|"alphaTest"|"visible"|"fog"|"toneMapped"|"clearcoat"|"clearcoatRoughness"|"specular"|"shininess"|"linewidth"|"scale"|"dashSize"|"gapSize"|"size"|"sizeAttenuation"|"rotation"){return Err(LoaderError::Unsupported{line:0});}}
        let mut m=crate::MeshStandardMaterial{model,color:color("color",crate::Color::WHITE)?,roughness:number("roughness",1.0)?,metalness:number("metalness",0.0)?,emissive:color("emissive",crate::Color::BLACK)?,emissive_intensity:number("emissiveIntensity",1.0)?,opacity:number("opacity",1.0)?,transparent:boolean("transparent",false)?,vertex_colors:boolean("vertexColors",false)?,flat_shading:boolean("flatShading",false)?,clearcoat:number("clearcoat",0.0)?,clearcoat_roughness:number("clearcoatRoughness",0.0)?,..Default::default()};
        if let Some(name)=j.get("name"){m.name=name.string()?.to_owned();}
        let vec2=|name:&str,default:[f32;2]|->Result<[f32;2],LoaderError>{let Some(value)=j.get(name)else{return Ok(default);};let a=value.array()?;if a.len()!=2{return Err(LoaderError::Malformed{line:0});}let v=[a[0].number()?as f32,a[1].number()?as f32];if v.iter().any(|x|!x.is_finite()){return Err(LoaderError::NonFinite{line:0});}Ok(v)};
        let[x,y]=vec2("normalScale",[1.0;2])?;m.normal_scale=Vector2::new(x,y);let[x,y]=vec2("clearcoatNormalScale",[1.0;2])?;m.clearcoat_normal_scale=Vector2::new(x,y);m.ao_map_intensity=number("aoMapIntensity",1.0)?;
        let p=&mut m.physical;p.ior=number("ior",p.ior)?;p.transmission=number("transmission",p.transmission)?;p.thickness=number("thickness",p.thickness)?;
        if j.get("attenuationDistance").is_some(){p.attenuation_distance=number("attenuationDistance",p.attenuation_distance)?;}
        p.attenuation_color=color("attenuationColor",p.attenuation_color)?;p.sheen=number("sheen",p.sheen)?;p.sheen_color=color("sheenColor",p.sheen_color)?;p.sheen_roughness=number("sheenRoughness",p.sheen_roughness)?;p.iridescence=number("iridescence",p.iridescence)?;p.iridescence_ior=number("iridescenceIOR",p.iridescence_ior)?;p.iridescence_thickness_range=vec2("iridescenceThicknessRange",p.iridescence_thickness_range)?;p.anisotropy=number("anisotropy",p.anisotropy)?;p.anisotropy_rotation=number("anisotropyRotation",p.anisotropy_rotation)?;p.specular_intensity=number("specularIntensity",p.specular_intensity)?;p.specular_color=color("specularColor",p.specular_color)?;p.dispersion=number("dispersion",p.dispersion)?;p.validate().map_err(|_|LoaderError::Malformed{line:0})?;
        m.options.side=match j.get("side").map(|v|v.uint()).transpose()?.unwrap_or(0){0=>crate::MaterialSide::Front,1=>crate::MaterialSide::Back,2=>crate::MaterialSide::Double,_=>return Err(LoaderError::Malformed{line:0})};
        m.double_sided=m.options.side==crate::MaterialSide::Double;m.options.alpha_test=number("alphaTest",0.0)?;m.options.visible=boolean("visible",true)?;m.options.fog=boolean("fog",true)?;m.options.tone_mapped=boolean("toneMapped",true)?;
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
    pub fn parse(&self,bytes:&[u8])->Result<Scene,LoaderError>{
        check_bytes(bytes)?;let doc=crate::json::parse(bytes)?;
        for name in ["images","textures","animations","skeletons"]{if doc.get(name).is_some_and(|a|a.array().is_err()||a.array().is_ok_and(|v|!v.is_empty())){return Err(LoaderError::Unsupported{line:0});}}
        let mut geometry=BTreeMap::new();let mut mats=BTreeMap::new();
        if let Some(geometries)=doc.get("geometries"){for g in geometries.array()?{
            let id=required_json(g,"uuid")?.string()?.to_owned();check_key(&id)?;
            let value=BufferGeometryLoader::parse_value(g)?.to_legacy().map_err(|_|LoaderError::Unsupported{line:0})?;
            if geometry.insert(id,value).is_some(){return Err(LoaderError::Malformed{line:0});}
        }}
        if let Some(materials)=doc.get("materials"){for m in materials.array()?{
            let id=required_json(m,"uuid")?.string()?.to_owned();check_key(&id)?;
            if mats.insert(id,MaterialLoader::parse_value(m)?).is_some(){return Err(LoaderError::Malformed{line:0});}
        }}
        fn floats<const N:usize>(j:&crate::json::Json)->Result<[f32;N],LoaderError>{
            let a=j.array()?;if a.len()!=N{return Err(LoaderError::Malformed{line:0});}
            let mut out=[0.0;N];for (v,x) in out.iter_mut().zip(a){*v=x.number()? as f32;if !v.is_finite(){return Err(LoaderError::NonFinite{line:0});}}Ok(out)
        }
        fn object(j:&crate::json::Json)->Result<crate::Object3D,LoaderError>{
            for key in j.object()?.keys(){
                if !matches!(key.as_str(),"uuid"|"type"|"name"|"matrix"|"matrixAutoUpdate"|"visible"|"layers"|"castShadow"|"receiveShadow"|"renderOrder"|"up"|"userData"|"children"|"geometry"|"material"|"background"){return Err(LoaderError::Unsupported{line:0});}
            }
            let mut o=crate::Object3D::new();
            if let Some(n)=j.get("name"){o.name=n.string()?.to_owned();}
            if let Some(matrix)=j.get("matrix"){o.matrix=crate::Matrix4::from_array(floats(matrix)?);o.matrix_auto_update=false;}
            if let Some(visible)=j.get("visible"){o.visible=visible.boolean()?;}
            if let Some(layers)=j.get("layers"){o.layers.mask=layers.uint()? as u32;}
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
        fn walk(j:&crate::json::Json,geometry:&BTreeMap<String,BufferGeometry>,mats:&BTreeMap<String,crate::MeshStandardMaterial>,depth:usize,budget:&mut usize)->Result<crate::Node,LoaderError>{
            if depth>=128{return Err(LoaderError::Limit);}*budget=budget.checked_add(1).filter(|&n|n<=4_000_000).ok_or(LoaderError::Limit)?;
            let kind=required_json(j,"type")?.string()?;
            let o=object(j)?;let children=j.get("children").map(|x|x.array()).transpose()?.unwrap_or(&[]);
            let mut group=crate::Group::new();group.object=o.clone();
            match kind{
                "Mesh"=>{
                    let g=geometry.get(required_json(j,"geometry")?.string()?).ok_or(LoaderError::Malformed{line:0})?;
                    let m=mats.get(required_json(j,"material")?.string()?).ok_or(LoaderError::Malformed{line:0})?;
                    *budget=budget.checked_add(g.positions.len()).filter(|&n|n<=4_000_000).ok_or(LoaderError::Limit)?;
                    let mut mesh=crate::Mesh::new(g.clone(),m.clone());
                    if children.is_empty(){mesh.object=o;return Ok(mesh.into());}
                    group.add(mesh);
                }
                "Scene"|"Group"|"Object3D"=>{},
                _=>return Err(LoaderError::Unsupported{line:0}),
            }
            for child in children{group.add(walk(child,geometry,mats,depth+1,budget)?);}
            Ok(group.into())
        }
        let root=required_json(&doc,"object")?;let mut scene=Scene::new();
        if let Some(background)=root.get("background"){let color=background.uint()?;if color>0xffffff{return Err(LoaderError::Malformed{line:0});}scene.background=Some(crate::Color::hex(color as u32));}
        if root.get("environment").is_some()||root.get("fog").is_some(){return Err(LoaderError::Unsupported{line:0});}
        let mut budget=0;scene.add(walk(root,&geometry,&mats,0,&mut budget)?);Ok(scene)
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
