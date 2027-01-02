//! CPU-side owned attribute storage; independent of any GPU API.
//! Contract references: Three.js r188 (ef8cc6431ec0caea30aa9326dcf5d55d83f77391), src/core/{BufferAttribute,BufferGeometry,InterleavedBuffer,InterleavedBufferAttribute,InstancedBufferAttribute,InstancedInterleavedBuffer}.js.
use crate::{BufferGeometry, Color, GeometryError, Vector2, Vector3};
use std::{collections::BTreeMap, fmt};

const MAX_SCALARS: usize = 16_777_216;
const MAX_ITEM_SIZE: usize = 256;
const MAX_ENTRIES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttributeError { InvalidLayout, OutOfBounds, InvalidValue, Limit, MissingPosition, CountMismatch, UnsupportedLegacy, Geometry(GeometryError) }
impl fmt::Display for AttributeError { fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result { write!(f,"attribute error: {self:?}") } }
impl std::error::Error for AttributeError {}
impl From<GeometryError> for AttributeError { fn from(e:GeometryError)->Self { Self::Geometry(e) } }

/// Numeric storage with explicit normalized interpretation. Integer writes reject out-of-range
/// values; normalized integer writes quantize to nearest (ties toward positive infinity).
/// Unnormalized fractional integer writes fail rather than truncate/wrap. Float storage ignores normalization.
pub trait AttributeScalar: Copy + fmt::Debug + PartialEq {
    fn decode(self, normalized:bool)->f64;
    fn encode(value:f64, normalized:bool)->Result<Self,AttributeError>;
}
macro_rules! int_scalar { ($t:ty, $signed:expr) => {
    impl AttributeScalar for $t {
        fn decode(self,normalized:bool)->f64 {
            let v=self as f64;
            if normalized {(v/(<$t>::MAX as f64)).max(if $signed {-1.0} else {0.0})} else {v}
        }
        fn encode(v:f64,normalized:bool)->Result<Self,AttributeError> {
            if !v.is_finite() {return Err(AttributeError::InvalidValue)}
            let v=if normalized {
                let min=if $signed {-1.0} else {0.0};
                if v<min || v>1.0 {return Err(AttributeError::InvalidValue)}
                (v*(<$t>::MAX as f64)+0.5).floor()
            } else {v};
            if v < <$t>::MIN as f64 || v > <$t>::MAX as f64 || v.fract()!=0.0 {return Err(AttributeError::InvalidValue)}
            Ok(v as $t)
        }
    }
}; }
int_scalar!(u8,false); int_scalar!(u16,false); int_scalar!(u32,false);
int_scalar!(i8,true); int_scalar!(i16,true); int_scalar!(i32,true);
macro_rules! float_scalar { ($t:ty) => {
    impl AttributeScalar for $t {
        fn decode(self,_:bool)->f64 {self as f64}
        fn encode(v:f64,_:bool)->Result<Self,AttributeError> {
            let out=v as $t;
            if out.is_finite() {Ok(out)} else {Err(AttributeError::InvalidValue)}
        }
    }
}; }
float_scalar!(f32); float_scalar!(f64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BufferUsage { #[default] Static, Dynamic, Stream }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateRange { pub start:usize, pub count:usize }
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct UpdateState { usage:BufferUsage, ranges:Vec<UpdateRange>, version:u64 }
impl UpdateState {
    fn add(&mut self,start:usize,count:usize,len:usize)->Result<(),AttributeError> {
        if start.checked_add(count).filter(|&end|end<=len).is_none(){return Err(AttributeError::OutOfBounds)}
        if self.ranges.len()>=MAX_ENTRIES {return Err(AttributeError::Limit)}
        self.ranges.push(UpdateRange{start,count}); Ok(())
    }
    fn touch(&mut self)->Result<(),AttributeError> { self.version=self.version.checked_add(1).ok_or(AttributeError::Limit)?; Ok(()) }
}
fn layout(len:usize,width:usize)->Result<(),AttributeError> {
    if len>MAX_SCALARS {return Err(AttributeError::Limit)}
    if width==0 || width>MAX_ITEM_SIZE || len%width!=0 {return Err(AttributeError::InvalidLayout)}
    Ok(())
}
fn alloc<T>(n:usize)->Result<Vec<T>,AttributeError> {
    if n>MAX_SCALARS {return Err(AttributeError::Limit)}
    let mut v=Vec::new(); v.try_reserve_exact(n).map_err(|_|AttributeError::Limit)?; Ok(v)
}
fn product(a:usize,b:usize)->Result<usize,AttributeError>{a.checked_mul(b).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)}
macro_rules! update_methods { () => {
    pub fn usage(&self)->BufferUsage {self.state.usage}
    pub fn set_usage(&mut self,usage:BufferUsage){self.state.usage=usage;}
    /// Ranges are measured in scalar elements, not vertices or bytes.
    pub fn add_update_range(&mut self,start:usize,count:usize)->Result<(),AttributeError>{self.state.add(start,count,self.array.len())}
    pub fn clear_update_ranges(&mut self){self.state.ranges.clear();}
    pub fn update_ranges(&self)->&[UpdateRange]{&self.state.ranges}
    pub fn version(&self)->u64{self.state.version}
    /// Explicit notification, independent of edits to CPU-side values.
    pub fn mark_needs_update(&mut self)->Result<(),AttributeError>{self.state.touch()}
}; }

#[derive(Clone, Debug, PartialEq)]
pub struct BufferAttribute<T:AttributeScalar> { array:Vec<T>, item_size:usize, normalized:bool, pub name:String, state:UpdateState }
impl<T:AttributeScalar> BufferAttribute<T> {
    pub fn new(array:Vec<T>,item_size:usize,normalized:bool)->Result<Self,AttributeError>{
        layout(array.len(),item_size)?;
        Ok(Self{array,item_size,normalized,name:String::new(),state:UpdateState::default()})
    }
    pub fn array(&self)->&[T]{&self.array}
    pub fn array_mut(&mut self)->&mut[T]{&mut self.array}
    pub fn item_size(&self)->usize{self.item_size}
    pub fn normalized(&self)->bool{self.normalized}
    pub fn count(&self)->usize{self.array.len()/self.item_size}
    fn offset(&self,item:usize,component:usize)->Result<usize,AttributeError>{
        if item>=self.count() || component>=self.item_size {return Err(AttributeError::OutOfBounds)}
        Ok(item*self.item_size+component)
    }
    pub fn get_component(&self,item:usize,component:usize)->Result<f64,AttributeError>{Ok(self.array[self.offset(item,component)?].decode(self.normalized))}
    pub fn set_component(&mut self,item:usize,component:usize,value:f64)->Result<(),AttributeError>{
        let offset=self.offset(item,component)?; self.array[offset]=T::encode(value,self.normalized)?; Ok(())
    }
    /// Copy an exact raw tuple, preserving integer representation.
    pub fn set_item(&mut self,item:usize,values:&[T])->Result<(),AttributeError>{
        let start=self.offset(item,0)?;
        if values.len()!=self.item_size{return Err(AttributeError::InvalidLayout)}
        self.array[start..start+self.item_size].copy_from_slice(values); Ok(())
    }
    pub fn get_item(&self,item:usize)->Result<&[T],AttributeError>{let start=self.offset(item,0)?;Ok(&self.array[start..start+self.item_size])}
    pub fn gather(&self,indices:&[u32])->Result<Self,AttributeError>{
        let mut array=alloc(product(indices.len(),self.item_size)?)?;
        for &i in indices {array.extend_from_slice(self.get_item(i as usize)?);}
        let mut out=Self::new(array,self.item_size,self.normalized)?;
        out.name=self.name.clone(); out.set_usage(self.usage()); Ok(out)
    }
    update_methods!();
}

/// Heterogeneous packed attribute data. Each variant owns its original numeric representation.
macro_rules! attribute_data { ($($variant:ident:$t:ty),+) => {
    #[derive(Clone, Debug, PartialEq)]
    pub enum AttributeData { $($variant(BufferAttribute<$t>)),+ }
    $(impl From<BufferAttribute<$t>> for AttributeData {fn from(v:BufferAttribute<$t>)->Self{Self::$variant(v)}})+
    impl AttributeData {
        pub fn item_size(&self)->usize {match self{$(Self::$variant(v)=>v.item_size()),+}}
        pub fn count(&self)->usize {match self{$(Self::$variant(v)=>v.count()),+}}
        pub fn normalized(&self)->bool {match self{$(Self::$variant(v)=>v.normalized()),+}}
        pub fn get_component(&self,item:usize,component:usize)->Result<f64,AttributeError>{match self{$(Self::$variant(v)=>v.get_component(item,component)),+}}
        pub fn set_component(&mut self,item:usize,component:usize,x:f64)->Result<(),AttributeError>{match self{$(Self::$variant(v)=>v.set_component(item,component,x)),+}}
        pub fn gather(&self,index:&[u32])->Result<Self,AttributeError>{match self{$(Self::$variant(v)=>Ok(Self::$variant(v.gather(index)?))),+}}
        fn all_finite(&self)->bool{match self{$(Self::$variant(v)=>v.array().iter().all(|x|x.decode(false).is_finite())),+}}
    }
}; }
/// IEEE 754 binary16 storage. Decoding preserves signed zero and subnormals;
/// encoding rejects non-finite/out-of-range values, like other safe attributes.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Float16(pub u16);
impl AttributeScalar for Float16{
    fn decode(self,_:bool)->f64{
        let sign=if self.0&0x8000!=0{-1.0}else{1.0};let exp=(self.0>>10)&31;let frac=self.0&1023;
        if exp==31{return if frac==0{sign*f64::INFINITY}else{f64::NAN};}
        if exp==0{sign*f64::from(frac)*2f64.powi(-24)}else{sign*(1.0+f64::from(frac)/1024.0)*2f64.powi(i32::from(exp)-15)}
    }
    fn encode(value:f64,_:bool)->Result<Self,AttributeError>{
        if !value.is_finite()||value.abs()>65504.0{return Err(AttributeError::InvalidValue);}
        let sign=if value.is_sign_negative(){0x8000}else{0};let v=value.abs();
        if v<2f64.powi(-14){return Ok(Self(sign| (v*2f64.powi(24)).round_ties_even() as u16));}
        let mut e=v.log2().floor() as i32;
        // Correct log2's possible boundary rounding before quantizing.
        if v<2f64.powi(e){e-=1;}else if v>=2f64.powi(e+1){e+=1;}
        let mut m=(v*2f64.powi(10-e)).round_ties_even()as u16;
        if m==2048{e+=1;m=1024;}
        Ok(Self(sign|((e+15)as u16)<<10|(m-1024)))
    }
}
/// Byte storage with saturating and ties-to-even conversion when unnormalized.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Uint8Clamped(pub u8);
impl AttributeScalar for Uint8Clamped{
    fn decode(self,normalized:bool)->f64{self.0.decode(normalized)}
    fn encode(value:f64,normalized:bool)->Result<Self,AttributeError>{
        if !value.is_finite(){return Err(AttributeError::InvalidValue);}
        let v=if normalized{value*255.0}else{value};Ok(Self(v.clamp(0.0,255.0).round_ties_even() as u8))
    }
}
attribute_data!(F32:f32,F64:f64,U8:u8,U16:u16,U32:u32,I8:i8,I16:i16,I32:i32,F16:Float16,U8Clamped:Uint8Clamped);
pub type Float32BufferAttribute=BufferAttribute<f32>;
pub type Float16BufferAttribute=BufferAttribute<Float16>;
pub type Uint32BufferAttribute=BufferAttribute<u32>;
pub type Int32BufferAttribute=BufferAttribute<i32>;
pub type Uint16BufferAttribute=BufferAttribute<u16>;
pub type Int16BufferAttribute=BufferAttribute<i16>;
pub type Uint8BufferAttribute=BufferAttribute<u8>;
pub type Int8BufferAttribute=BufferAttribute<i8>;
pub type Uint8ClampedBufferAttribute=BufferAttribute<Uint8Clamped>;

#[derive(Clone, Debug, PartialEq)]
pub struct InterleavedBuffer<T:AttributeScalar>{array:Vec<T>,stride:usize,state:UpdateState}
impl<T:AttributeScalar> InterleavedBuffer<T>{
    pub fn new(array:Vec<T>,stride:usize)->Result<Self,AttributeError>{layout(array.len(),stride)?;Ok(Self{array,stride,state:UpdateState::default()})}
    pub fn stride(&self)->usize{self.stride}
    pub fn count(&self)->usize{self.array.len()/self.stride}
    pub fn array(&self)->&[T]{&self.array}
    pub fn array_mut(&mut self)->&mut[T]{&mut self.array}
    pub fn attribute(&self,item_size:usize,offset:usize,normalized:bool)->Result<InterleavedBufferAttribute,AttributeError>{
        let a=InterleavedBufferAttribute{item_size,offset,normalized};a.validate(self)?;Ok(a)
    }
    update_methods!();
}
/// Copyable layout descriptor. Access takes a borrow of the owner explicitly, so
/// several layouts can address one allocation without aliasing mutable references.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterleavedBufferAttribute{item_size:usize,offset:usize,normalized:bool}
impl InterleavedBufferAttribute{
    pub fn item_size(&self)->usize{self.item_size}
    pub fn offset(&self)->usize{self.offset}
    pub fn normalized(&self)->bool{self.normalized}
    fn validate<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>)->Result<(),AttributeError>{
        if self.item_size==0 || self.offset.checked_add(self.item_size).filter(|&end|end<=b.stride()).is_none(){return Err(AttributeError::InvalidLayout)} Ok(())
    }
    fn component_offset<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>,item:usize,c:usize)->Result<usize,AttributeError>{
        self.validate(b)?;
        if item>=b.count() || c>=self.item_size{return Err(AttributeError::OutOfBounds)}
        Ok(item*b.stride+self.offset+c)
    }
    pub fn get_component<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>,item:usize,c:usize)->Result<f64,AttributeError>{Ok(b.array[self.component_offset(b,item,c)?].decode(self.normalized))}
    pub fn set_component<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,item:usize,c:usize,x:f64)->Result<(),AttributeError>{
        let offset=self.component_offset(b,item,c)?;b.array[offset]=T::encode(x,self.normalized)?;Ok(())
    }
    /// Extract packed, original scalar values (not normalized float copies).
    pub fn deinterleave<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>)->Result<BufferAttribute<T>,AttributeError>{
        self.validate(b)?;
        let mut array=alloc(product(b.count(),self.item_size)?)?;
        for tuple in b.array.chunks_exact(b.stride){array.extend_from_slice(&tuple[self.offset..self.offset+self.item_size]);}
        let mut out=BufferAttribute::new(array,self.item_size,self.normalized)?;out.set_usage(b.usage());Ok(out)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstancedBufferAttribute<T:AttributeScalar>{pub attribute:BufferAttribute<T>,mesh_per_attribute:usize}
impl<T:AttributeScalar> InstancedBufferAttribute<T>{
    pub fn new(attribute:BufferAttribute<T>,mesh_per_attribute:usize)->Result<Self,AttributeError>{
        if mesh_per_attribute==0{return Err(AttributeError::InvalidLayout)}
        Ok(Self{attribute,mesh_per_attribute})
    }
    pub fn mesh_per_attribute(&self)->usize{self.mesh_per_attribute}
    pub fn get_component(&self,instance:usize,component:usize)->Result<f64,AttributeError>{self.attribute.get_component(instance/self.mesh_per_attribute,component)}
    pub fn set_component(&mut self,instance:usize,component:usize,value:f64)->Result<(),AttributeError>{self.attribute.set_component(instance/self.mesh_per_attribute,component,value)}
}
#[derive(Clone, Debug, PartialEq)]
pub struct InstancedInterleavedBuffer<T:AttributeScalar>{pub buffer:InterleavedBuffer<T>,mesh_per_attribute:usize}
impl<T:AttributeScalar> InstancedInterleavedBuffer<T>{
    pub fn new(buffer:InterleavedBuffer<T>,mesh_per_attribute:usize)->Result<Self,AttributeError>{
        if mesh_per_attribute==0{return Err(AttributeError::InvalidLayout)}
        Ok(Self{buffer,mesh_per_attribute})
    }
    pub fn mesh_per_attribute(&self)->usize{self.mesh_per_attribute}
    pub fn get_component(&self,a:InterleavedBufferAttribute,instance:usize,component:usize)->Result<f64,AttributeError>{a.get_component(&self.buffer,instance/self.mesh_per_attribute,component)}
    pub fn set_component(&mut self,a:InterleavedBufferAttribute,instance:usize,component:usize,value:f64)->Result<(),AttributeError>{a.set_component(&mut self.buffer,instance/self.mesh_per_attribute,component,value)}
}

pub type GeometryAttributes=BTreeMap<String,AttributeData>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeometryGroup{pub start:usize,pub count:usize,pub material_index:usize}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawRange{pub start:usize,pub count:Option<usize>}
/// A CPU vertex stream. Groups and draw range refer to index elements when indexed,
/// otherwise vertices. This container is independent from the legacy triangle mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BufferGeometryData{
    pub attributes:GeometryAttributes,
    pub index:Option<Vec<u32>>,
    pub groups:Vec<GeometryGroup>,
    pub morph_attributes:BTreeMap<String,Vec<AttributeData>>,
    pub morph_targets_relative:bool,
    pub draw_range:DrawRange,
}
impl BufferGeometryData{
    pub fn new()->Self{Self::default()}
    pub fn vertex_count(&self)->Result<usize,AttributeError>{Ok(self.attributes.get("position").ok_or(AttributeError::MissingPosition)?.count())}
    /// Checks shape/finite data, index bounds, attribute cardinality, morph target
    /// cardinality and range bounds. Does not impose a primitive topology.
    pub fn validate(&self)->Result<(),AttributeError>{
        if self.attributes.len()>MAX_ENTRIES || self.morph_attributes.len()>MAX_ENTRIES || self.groups.len()>MAX_ENTRIES {return Err(AttributeError::Limit)}
        let p=self.attributes.get("position").ok_or(AttributeError::MissingPosition)?;
        if p.item_size()!=3 {return Err(AttributeError::InvalidLayout)}
        let vertices=p.count(); let mut total=self.index.as_ref().map_or(0,Vec::len);
        if total>MAX_SCALARS{return Err(AttributeError::Limit)}
        let mut budget=|a:&AttributeData|->Result<(),AttributeError>{
            if a.count()!=vertices{return Err(AttributeError::CountMismatch)}
            total=total.checked_add(product(a.count(),a.item_size())?).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
            if !a.all_finite(){return Err(AttributeError::InvalidValue)} Ok(())
        };
        for a in self.attributes.values(){budget(a)?;}
        let mut target_count=None;
        let mut entries=self.attributes.len();
        for (key,list) in &self.morph_attributes {
            let base=self.attributes.get(key).ok_or(AttributeError::InvalidLayout)?;
            entries=entries.checked_add(list.len()).filter(|&n|n<=MAX_ENTRIES).ok_or(AttributeError::Limit)?;
            if target_count.is_some_and(|n|n!=list.len()){return Err(AttributeError::CountMismatch)} target_count=Some(list.len());
            for a in list {if a.item_size()!=base.item_size(){return Err(AttributeError::InvalidLayout)} budget(a)?;}
        }
        let elements=if let Some(indices)=&self.index{
            if indices.iter().any(|&i|i as usize>=vertices){return Err(AttributeError::OutOfBounds)} indices.len()
        }else{vertices};
        if self.draw_range.start>elements || self.draw_range.count.is_some_and(|n|n>elements-self.draw_range.start){return Err(AttributeError::OutOfBounds)}
        for g in &self.groups{if g.start>elements || g.count>elements-g.start{return Err(AttributeError::OutOfBounds)}}
        // Groups may have gaps, but cannot overlap in this CPU representation.
        let mut ranges:Vec<_>=self.groups.iter().filter(|g|g.count>0).map(|g|(g.start,g.start+g.count)).collect();
        ranges.sort_unstable();if ranges.windows(2).any(|w|w[0].1>w[1].0){return Err(AttributeError::InvalidLayout)}
        Ok(())
    }
    /// Expand indexed vertex and morph tuples in index order, preserving numeric type,
    /// original raw values, normalization, groups and draw range. Update state starts clean.
    pub fn to_non_indexed(&self)->Result<Self,AttributeError>{
        self.validate()?;let Some(index)=&self.index else{return Ok(self.clone())};
        let mut total=0usize;
        for a in self.attributes.values().chain(self.morph_attributes.values().flatten()) {
            total=total.checked_add(product(index.len(),a.item_size())?).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        }
        let attributes=self.attributes.iter().map(|(k,a)|Ok((k.clone(),a.gather(index)?))).collect::<Result<GeometryAttributes,AttributeError>>()?;
        let morph_attributes=self.morph_attributes.iter().map(|(k,list)| {
            let expanded=list.iter().map(|a|a.gather(index)).collect::<Result<Vec<_>,_>>()?;
            Ok((k.clone(),expanded))
        }).collect::<Result<BTreeMap<_,_>,AttributeError>>()?;
        Ok(Self{attributes,index:None,groups:self.groups.clone(),morph_attributes,morph_targets_relative:self.morph_targets_relative,draw_range:self.draw_range})
    }
    /// Preserve triangle coordinates and supported attribute values exactly. Rejects extra
    /// vertex channels, morphs, groups, partial draws, non-triangles and f64->f32 precision
    /// loss. Raw scalar representation, authoring names and GPU usage metadata are not
    /// part of the legacy scene format. Output is validated using the legacy mesh contract.
    pub fn to_legacy(&self)->Result<BufferGeometry,AttributeError>{
        self.validate()?;
        if !self.groups.is_empty() || !self.morph_attributes.is_empty() || self.attributes.keys().any(|k|!matches!(k.as_str(),"position"|"normal"|"uv"|"color")){return Err(AttributeError::UnsupportedLegacy)}
        let n=self.vertex_count()?;let elements=self.index.as_ref().map_or(n,Vec::len);
        if elements%3!=0 || self.draw_range.start!=0 || self.draw_range.count.is_some_and(|c|c!=elements){return Err(AttributeError::UnsupportedLegacy)}
        fn f32_exact(a:&AttributeData,i:usize,c:usize)->Result<f32,AttributeError>{
            let x=a.get_component(i,c)?;let y=x as f32;
            if !y.is_finite() || y as f64!=x {return Err(AttributeError::UnsupportedLegacy)} Ok(y)
        }
        fn read<const N:usize,T>(a:Option<&AttributeData>,mut make:impl FnMut([f32;N])->T)->Result<Vec<T>,AttributeError>{
            let Some(a)=a else{return Ok(Vec::new())};if a.item_size()!=N{return Err(AttributeError::UnsupportedLegacy)}
            let mut out=alloc(a.count())?;
            for i in 0..a.count(){let mut tuple=[0.0;N];for (c,x) in tuple.iter_mut().enumerate(){*x=f32_exact(a,i,c)?;}out.push(make(tuple));}
            Ok(out)
        }
        let positions=read(self.attributes.get("position"),|[x,y,z]|Vector3::new(x,y,z))?;
        let normals=read(self.attributes.get("normal"),|[x,y,z]|Vector3::new(x,y,z))?;
        let uvs=read(self.attributes.get("uv"),|[x,y]|Vector2::new(x,y))?;
        let colors=read(self.attributes.get("color"),|[r,g,b]|Color::linear(r,g,b))?;
        let indices=match &self.index{Some(i)=>i.clone(),None=>(0..n as u32).collect()};
        let mesh=BufferGeometry{positions,normals,uvs,colors,indices};mesh.validate()?;Ok(mesh)
    }
}

/// Instance geometry keeps its base geometry and an independent draw count.
/// Interleaved instance attributes can be stored with InstancedInterleavedBuffer.
/// GPU draw submission remains renderer-owned.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct InstancedBufferGeometry{pub geometry:BufferGeometryData,pub instance_count:Option<u32>}
impl InstancedBufferGeometry{
    pub fn new(geometry:BufferGeometryData,instance_count:Option<u32>)->Result<Self,AttributeError>{geometry.validate()?;Ok(Self{geometry,instance_count})}
    pub fn effective_instance_count(&self,available:u32)->u32{self.instance_count.map_or(available,|n|n.min(available))}
}
