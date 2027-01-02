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
/// Index-only triangle wireframe representation. Shared edge duplicates
/// are intentional (one line pair for each source triangle edge). Attributes
/// remain on the original geometry, and ranges refer to wire index elements.
#[derive(Clone, Debug, PartialEq)]
pub struct WireframeIndexData{
    pub indices:AttributeData,
    pub groups:Vec<GeometryGroup>,
    pub draw_range:DrawRange,
}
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
    /// Expand TRIANGLES into the r188 wireframe draw index stream. This is
    /// different from WireframeGeometry, which deduplicates geometric edges.
    /// No vertex/UV/normal/morph data is copied. Incomplete triangles and
    /// non-triangle-aligned groups/draw ranges are explicitly rejected.
    #[doc(alias="getWireframeAttribute")]
    pub fn wireframe_indices(&self)->Result<WireframeIndexData,AttributeError>{
        self.validate()?;
        let vertices=self.vertex_count()?;let count=self.index.as_ref().map_or(vertices,Vec::len);
        if !count.is_multiple_of(3)||!self.draw_range.start.is_multiple_of(3)||
            self.draw_range.count.is_some_and(|n|!n.is_multiple_of(3))||
            self.groups.iter().any(|g|!g.start.is_multiple_of(3)||!g.count.is_multiple_of(3)){return Err(AttributeError::InvalidLayout);}
        let size=count.checked_mul(2).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        let vertex=|i:usize|self.index.as_ref().map_or_else(||u32::try_from(i).map_err(|_|AttributeError::Limit),|ids|Ok(ids[i]));
        // Keep the fixed primitive-restart sentinel out of the index stream
        // as in the r188 WebGLGeometries source. No temporary u32 expansion
        // on the u16 path.
        let indices=if vertices<65_535{
            let mut result=Vec::with_capacity(size);
            for i in (0..count).step_by(3){
                let a=vertex(i)? as u16;let b=vertex(i+1)? as u16;let c=vertex(i+2)? as u16;
                result.extend([a,b,b,c,c,a]);
            }
            BufferAttribute::<u16>::new(result,1,false)?.into()
        }else{
            let mut result=Vec::with_capacity(size);
            for i in (0..count).step_by(3){
                let a=vertex(i)?;let b=vertex(i+1)?;let c=vertex(i+2)?;
                result.extend([a,b,b,c,c,a]);
            }
            BufferAttribute::<u32>::new(result,1,false)?.into()
        };
        let groups=self.groups.iter().map(|g|GeometryGroup{start:g.start*2,count:g.count*2,material_index:g.material_index}).collect();
        let draw_range=DrawRange{start:self.draw_range.start*2,count:self.draw_range.count.map(|n|n*2)};
        Ok(WireframeIndexData{indices,groups,draw_range})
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

impl AttributeData{
    pub fn mark_needs_update(&mut self)->Result<(),AttributeError>{
        match self{
            Self::F32(v)=>v.mark_needs_update(),Self::F64(v)=>v.mark_needs_update(),
            Self::U8(v)=>v.mark_needs_update(),Self::U16(v)=>v.mark_needs_update(),Self::U32(v)=>v.mark_needs_update(),
            Self::I8(v)=>v.mark_needs_update(),Self::I16(v)=>v.mark_needs_update(),Self::I32(v)=>v.mark_needs_update(),
            Self::F16(v)=>v.mark_needs_update(),Self::U8Clamped(v)=>v.mark_needs_update(),
        }
    }
}
fn read3(a:&AttributeData,i:usize)->Result<Vector3,AttributeError>{
    if a.item_size()!=3{return Err(AttributeError::InvalidLayout);}
    let v=Vector3::new(a.get_component(i,0)? as f32,a.get_component(i,1)? as f32,a.get_component(i,2)? as f32);
    if !v.is_finite(){return Err(AttributeError::InvalidValue);}Ok(v)
}
fn read2(a:&AttributeData,i:usize)->Result<Vector2,AttributeError>{
    if a.item_size()!=2{return Err(AttributeError::InvalidLayout);}
    let v=Vector2::new(a.get_component(i,0)? as f32,a.get_component(i,1)? as f32);
    if !v.is_finite(){return Err(AttributeError::InvalidValue);}Ok(v)
}
impl BufferGeometryData{
    pub fn get_attribute(&self,name:&str)->Option<&AttributeData>{self.attributes.get(name)}
    pub fn has_attribute(&self,name:&str)->bool{self.attributes.contains_key(name)}
    pub fn set_attribute(&mut self,name:impl Into<String>,attribute:impl Into<AttributeData>)->Result<&mut Self,AttributeError>{
        let name=name.into();if name.is_empty()||name.len()>1024||!self.attributes.contains_key(&name)&&self.attributes.len()>=MAX_ENTRIES{return Err(AttributeError::Limit);}
        self.attributes.insert(name,attribute.into());Ok(self)
    }
    pub fn delete_attribute(&mut self,name:&str)->Option<AttributeData>{self.attributes.remove(name)}
    pub fn set_index(&mut self,index:Option<Vec<u32>>)->Result<&mut Self,AttributeError>{
        if index.as_ref().is_some_and(|v|v.len()>MAX_SCALARS){return Err(AttributeError::Limit);}
        self.index=index;Ok(self)
    }
    pub fn add_group(&mut self,start:usize,count:usize,material_index:usize)->Result<&mut Self,AttributeError>{
        if self.groups.len()>=MAX_ENTRIES||start.checked_add(count).is_none(){return Err(AttributeError::Limit);}
        self.groups.push(GeometryGroup{start,count,material_index});Ok(self)
    }
    pub fn clear_groups(&mut self)->&mut Self{self.groups.clear();self}
    pub fn set_draw_range(&mut self,start:usize,count:Option<usize>)->Result<&mut Self,AttributeError>{
        if count.is_some_and(|n|start.checked_add(n).is_none()){return Err(AttributeError::Limit);}
        self.draw_range=DrawRange{start,count};Ok(self)
    }
    /// Conservative bounds include all authored morph position targets. For
    /// relative targets their displacement is added to the base position.
    pub fn compute_bounding_box(&self)->Result<crate::Box3,AttributeError>{
        self.validate()?;let p=self.attributes.get("position").ok_or(AttributeError::MissingPosition)?;
        let mut bounds=crate::Box3::default();
        for i in 0..p.count(){bounds.expand_by_point(read3(p,i)?);}
        if let Some(targets)=self.morph_attributes.get("position"){for t in targets{for i in 0..p.count(){
            let q=read3(t,i)?;let q=if self.morph_targets_relative{q+read3(p,i)?}else{q};bounds.expand_by_point(q);
        }}}
        Ok(bounds)
    }
    pub fn compute_bounding_sphere(&self)->Result<crate::Sphere,AttributeError>{
        let bounds=self.compute_bounding_box()?;if bounds.is_empty(){return Ok(crate::Sphere::default());}
        let center=bounds.center();let p=self.attributes.get("position").ok_or(AttributeError::MissingPosition)?;let mut radius=0.0f32;
        for i in 0..p.count(){radius=radius.max(center.distance_to(read3(p,i)?));}
        if let Some(targets)=self.morph_attributes.get("position"){for t in targets{for i in 0..p.count(){
            let q=read3(t,i)?;let q=if self.morph_targets_relative{q+read3(p,i)?}else{q};radius=radius.max(center.distance_to(q));
        }}}
        Ok(crate::Sphere::new(center,radius))
    }
    pub fn center(&mut self)->Result<&mut Self,AttributeError>{let b=self.compute_bounding_box()?;if b.is_empty(){return Ok(self);}self.apply_matrix4(crate::Matrix4::translation(b.center()*(-1.0)))}
    /// Apply an affine matrix to positions and inverse-transpose to normals.
    /// Relative morph positions are transformed as directions. Raw numeric
    /// type/normalization is preserved; unrepresentable writes return an error
    /// and the original geometry stays unchanged. Topology/index is preserved.
    pub fn apply_matrix4(&mut self,m:crate::Matrix4)->Result<&mut Self,AttributeError>{
        self.validate()?;let e=m.elements;
        if e.iter().any(|x|!x.is_finite())||e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0{return Err(AttributeError::InvalidValue);}
        let normal=if self.attributes.contains_key("normal")||self.morph_attributes.contains_key("normal"){Some(crate::Matrix3::normal_matrix(m).map_err(|_|AttributeError::InvalidValue)?)}else{None};
        fn transform(a:&mut AttributeData,name:&str,m:crate::Matrix4,n:Option<crate::Matrix3>,relative:bool)->Result<(),AttributeError>{
            let size=if name=="tangent"{4}else{3};if a.item_size()!=size{return Err(AttributeError::InvalidLayout);}
            let e=m.elements;let mirrored=name=="tangent"&&!relative&&m.determinant()<0.0;
            for i in 0..a.count(){
                let v=[a.get_component(i,0)?,a.get_component(i,1)?,a.get_component(i,2)?];
                let result=if name=="normal"{
                    let e=n.ok_or(AttributeError::InvalidValue)?.elements;
                    let v=std::array::from_fn::<_,3,_>(|r|f64::from(e[r])*v[0]+f64::from(e[3+r])*v[1]+f64::from(e[6+r])*v[2]);
                    let len=v.iter().map(|x|x*x).sum::<f64>().sqrt();if relative||len==0.0{v}else{v.map(|x|x/len)}
                }else{
                    let v=std::array::from_fn::<_,3,_>(|r|f64::from(e[r])*v[0]+f64::from(e[4+r])*v[1]+f64::from(e[8+r])*v[2]+if name=="position"&&!relative{f64::from(e[12+r])}else{0.0});
                    if name=="tangent"&&!relative{let len=v.iter().map(|x|x*x).sum::<f64>().sqrt();if len==0.0{v}else{v.map(|x|x/len)}}else{v}
                };
                for(c,x)in result.into_iter().enumerate(){a.set_component(i,c,x)?;}
                if mirrored{let w=a.get_component(i,3)?;a.set_component(i,3,-w)?;}
            }a.mark_needs_update()
        }
        let mut out=self.clone();
        for key in ["position","normal","tangent"]{
            if let Some(a)=out.attributes.get_mut(key){transform(a,key,m,normal,false)?;}
            if let Some(targets)=out.morph_attributes.get_mut(key){for a in targets{transform(a,key,m,normal,out.morph_targets_relative)?;}}
        }
        *self=out;Ok(self)
    }
    pub fn translate(&mut self,x:f32,y:f32,z:f32)->Result<&mut Self,AttributeError>{self.apply_matrix4(crate::Matrix4::translation(Vector3::new(x,y,z)))}
    pub fn scale(&mut self,x:f32,y:f32,z:f32)->Result<&mut Self,AttributeError>{self.apply_matrix4(crate::Matrix4::scale(Vector3::new(x,y,z)))}
    pub fn rotate_x(&mut self,a:f32)->Result<&mut Self,AttributeError>{self.apply_matrix4(crate::Matrix4::make_rotation_x(a))}
    pub fn rotate_y(&mut self,a:f32)->Result<&mut Self,AttributeError>{self.apply_matrix4(crate::Matrix4::make_rotation_y(a))}
    pub fn rotate_z(&mut self,a:f32)->Result<&mut Self,AttributeError>{self.apply_matrix4(crate::Matrix4::make_rotation_z(a))}
    fn triangle_indices(&self)->Result<Vec<u32>,AttributeError>{
        let n=self.vertex_count()?;let idx=self.index.clone().unwrap_or_else(||(0..n as u32).collect());
        if !idx.len().is_multiple_of(3){return Err(AttributeError::InvalidLayout);}Ok(idx)
    }
    /// Indexed or non-indexed smooth vertex normals, with area weighting.
    pub fn compute_vertex_normals(&mut self)->Result<&mut Self,AttributeError>{
        self.validate()?;let p=self.attributes.get("position").ok_or(AttributeError::MissingPosition)?;
        let idx=self.triangle_indices()?;let mut normals=vec![Vector3::ZERO;p.count()];
        for &[a,b,c] in idx.as_chunks::<3>().0{
            let[a,b,c]=[a,b,c].map(|i|i as usize);let n=(read3(p,b)?-read3(p,a)?).cross(read3(p,c)?-read3(p,a)?);
            if !n.is_finite(){return Err(AttributeError::InvalidValue);}for i in [a,b,c]{normals[i]=normals[i]+n;}
        }
        let data=normals.into_iter().flat_map(|v|v.normalized().to_array()).collect();
        self.attributes.insert("normal".into(),BufferAttribute::<f32>::new(data,3,false)?.into());Ok(self)
    }
    pub fn normalize_normals(&mut self)->Result<&mut Self,AttributeError>{
        let n=self.attributes.get("normal").ok_or(AttributeError::InvalidLayout)?;let mut out=n.clone();
        for i in 0..out.count(){let v=read3(&out,i)?.normalized();for(c,x)in v.to_array().into_iter().enumerate(){out.set_component(i,c,f64::from(x))?;}}
        out.mark_needs_update()?;self.attributes.insert("normal".into(),out);Ok(self)
    }
    /// Indexed tangent basis with Gram–Schmidt orthogonalization. Degenerate
    /// UV triangles are skipped; unusable per-vertex tangent basis errors.
    pub fn compute_tangents(&mut self)->Result<&mut Self,AttributeError>{
        self.validate()?;
        let p=self.attributes.get("position").ok_or(AttributeError::MissingPosition)?;
        let uv=self.attributes.get("uv").ok_or(AttributeError::InvalidLayout)?;
        let normals=self.attributes.get("normal").ok_or(AttributeError::InvalidLayout)?;
        let idx=self.triangle_indices()?;let n=p.count();let mut tangent=vec![Vector3::ZERO;n];let mut bitangent=vec![Vector3::ZERO;n];
        for &[a,b,c] in idx.as_chunks::<3>().0{
            let[a,b,c]=[a,b,c].map(|i|i as usize);
            let x=read3(p,b)?-read3(p,a)?;let y=read3(p,c)?-read3(p,a)?;
            let u=read2(uv,b)?;let v=read2(uv,c)?;let w=read2(uv,a)?;
            let (u1,v1,u2,v2)=(u.x-w.x,u.y-w.y,v.x-w.x,v.y-w.y);
            let d=u1*v2-u2*v1;if !d.is_finite()||d.abs()<1e-12{continue;}
            let t=(x*v2-y*v1)*(1.0/d);let bita=(y*u1-x*u2)*(1.0/d);
            for i in [a,b,c]{tangent[i]=tangent[i]+t;bitangent[i]=bitangent[i]+bita;}
        }
        let mut data=Vec::with_capacity(n*4);
        for i in 0..n{
            let normal=read3(normals,i)?.normalized();let t=(tangent[i]-normal*normal.dot(tangent[i])).normalized();
            if normal==Vector3::ZERO||t==Vector3::ZERO{return Err(AttributeError::InvalidValue);}
            let w=if normal.cross(t).dot(bitangent[i])<0.0{-1.0}else{1.0};data.extend([t.x,t.y,t.z,w]);
        }
        self.attributes.insert("tangent".into(),BufferAttribute::<f32>::new(data,4,false)?.into());Ok(self)
    }
}

impl BufferGeometryData{
    /// Convert one static typed geometry's material groups into ordinary owned
    /// triangle mesh children, respecting draw range. This is an explicit
    /// adapter for the legacy scene representation, not a GPU multi-draw.
    /// Each group compacts just its referenced vertices, preserving indexed
    /// order. Morph targets/unknown legacy attributes fail rather than disappear.
    pub fn to_material_group(&self,materials:&[crate::MeshStandardMaterial])->Result<crate::Group,AttributeError>{
        self.validate()?;
        if materials.is_empty()||!self.morph_attributes.is_empty()||self.attributes.keys().any(|k|!matches!(k.as_str(),"position"|"normal"|"uv"|"color")){return Err(AttributeError::UnsupportedLegacy);}
        let count=self.vertex_count()?;let index=self.index.clone().unwrap_or_else(||(0..count as u32).collect());
        let start=self.draw_range.start;let end=start+self.draw_range.count.unwrap_or(index.len()-start);
        if start>end||end>index.len()||!start.is_multiple_of(3)||!end.is_multiple_of(3){return Err(AttributeError::UnsupportedLegacy);}
        let all=[GeometryGroup{start:0,count:index.len(),material_index:0}];
        let groups=if self.groups.is_empty(){&all[..]}else{&self.groups};
        let mut result=crate::Group::new();let mut accumulated=0usize;
        for g in groups{
            let lo=start.max(g.start);let hi=end.min(g.start.checked_add(g.count).ok_or(AttributeError::Limit)?);
            if hi<=lo{continue;}if !lo.is_multiple_of(3)||!hi.is_multiple_of(3){return Err(AttributeError::UnsupportedLegacy);}
            let m=materials.get(g.material_index).ok_or(AttributeError::OutOfBounds)?;
            let mut order=Vec::new();let mut remap=std::collections::HashMap::<u32,u32>::new();let mut dst=Vec::with_capacity(hi-lo);
            for &source in &index[lo..hi]{
                let mapped=if let Some(&i)=remap.get(&source){i}else{
                    let i=u32::try_from(order.len()).map_err(|_|AttributeError::Limit)?;order.push(source);remap.insert(source,i);i
                };dst.push(mapped);
            }
            let scalars=self.attributes.values().try_fold(0usize,|acc,a|acc.checked_add(order.len().checked_mul(a.item_size())?)).ok_or(AttributeError::Limit)?;
            accumulated=accumulated.checked_add(scalars).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
            let attributes=self.attributes.iter().map(|(name,a)|Ok((name.clone(),a.gather(&order)?))).collect::<Result<GeometryAttributes,AttributeError>>()?;
            let sub=Self{attributes,index:Some(dst),groups:Vec::new(),morph_attributes:BTreeMap::new(),morph_targets_relative:false,draw_range:DrawRange::default()};
            result.add(crate::Mesh::new(sub.to_legacy()?,m.clone()));
        }
        Ok(result)
    }
}

impl<T:AttributeScalar> BufferAttribute<T>{
    pub fn get_x(&self,i:usize)->Result<f64,AttributeError>{self.get_component(i,0)}
    pub fn get_y(&self,i:usize)->Result<f64,AttributeError>{self.get_component(i,1)}
    pub fn get_z(&self,i:usize)->Result<f64,AttributeError>{self.get_component(i,2)}
    pub fn get_w(&self,i:usize)->Result<f64,AttributeError>{self.get_component(i,3)}
    pub fn set_x(&mut self,i:usize,x:f64)->Result<(),AttributeError>{self.set_component(i,0,x)}
    pub fn set_y(&mut self,i:usize,x:f64)->Result<(),AttributeError>{self.set_component(i,1,x)}
    pub fn set_z(&mut self,i:usize,x:f64)->Result<(),AttributeError>{self.set_component(i,2,x)}
    pub fn set_w(&mut self,i:usize,x:f64)->Result<(),AttributeError>{self.set_component(i,3,x)}
    fn set_prefix(&mut self,i:usize,values:&[f64])->Result<(),AttributeError>{
        if values.len()>self.item_size{return Err(AttributeError::OutOfBounds);}
        let start=self.offset(i,0)?;
        if values.len()<=4{let mut encoded=[self.array[start];4];for(i,&v)in values.iter().enumerate(){encoded[i]=T::encode(v,self.normalized)?;}self.array[start..start+values.len()].copy_from_slice(&encoded[..values.len()]);}
        else{let encoded=values.iter().map(|&v|T::encode(v,self.normalized)).collect::<Result<Vec<_>,_>>()?;self.array[start..start+values.len()].copy_from_slice(&encoded);}Ok(())
    }
    pub fn set_xy(&mut self,i:usize,x:f64,y:f64)->Result<(),AttributeError>{self.set_prefix(i,&[x,y])}
    pub fn set_xyz(&mut self,i:usize,x:f64,y:f64,z:f64)->Result<(),AttributeError>{self.set_prefix(i,&[x,y,z])}
    pub fn set_xyzw(&mut self,i:usize,x:f64,y:f64,z:f64,w:f64)->Result<(),AttributeError>{self.set_prefix(i,&[x,y,z,w])}
    pub fn copy_at<U:AttributeScalar>(&mut self,dst:usize,source:&BufferAttribute<U>,src:usize)->Result<(),AttributeError>{
        if source.item_size()!=self.item_size{return Err(AttributeError::InvalidLayout);}
        let values=(0..self.item_size).map(|i|source.get_component(src,i)).collect::<Result<Vec<_>,_>>()?;self.set_prefix(dst,&values)
    }
    /// Set raw underlying values at scalar offset, like typed-array set.
    pub fn set(&mut self,offset:usize,values:&[T])->Result<(),AttributeError>{
        let end=offset.checked_add(values.len()).filter(|&n|n<=self.array.len()).ok_or(AttributeError::OutOfBounds)?;self.array[offset..end].copy_from_slice(values);Ok(())
    }
    fn map_tuples(&mut self,min_size:usize,mut f:impl FnMut([f64;4])->Result<[f64;4],AttributeError>)->Result<&mut Self,AttributeError>{
        if self.item_size<min_size||self.item_size>4{return Err(AttributeError::InvalidLayout);}
        let mut out=self.clone();
        for i in 0..self.count(){
            let mut values=[0.0;4];for(c,x)in values.iter_mut().enumerate().take(self.item_size){*x=self.get_component(i,c)?;}let mapped=f(values)?;
            out.set_prefix(i,&mapped[..self.item_size])?;
        }
        out.mark_needs_update()?;*self=out;Ok(self)
    }
    pub fn apply_matrix3(&mut self,m:crate::Matrix3)->Result<&mut Self,AttributeError>{
        if !matches!(self.item_size,2|3){return Err(AttributeError::InvalidLayout);}
        let e=m.elements;let size=self.item_size;
        self.map_tuples(2,|v|{let z=if size==2{1.0}else{v[2]};Ok(std::array::from_fn(|r|if r<size{f64::from(e[r])*v[0]+f64::from(e[3+r])*v[1]+f64::from(e[6+r])*z}else{0.0}))})
    }
    pub fn apply_matrix4(&mut self,m:crate::Matrix4)->Result<&mut Self,AttributeError>{
        if !matches!(self.item_size,3|4){return Err(AttributeError::InvalidLayout);}
        let e=m.elements;let size=self.item_size;
        self.map_tuples(3,|v|{let w=if size==3{1.0}else{v[3]};let p:[f64;4]=std::array::from_fn(|r|f64::from(e[r])*v[0]+f64::from(e[4+r])*v[1]+f64::from(e[8+r])*v[2]+f64::from(e[12+r])*w);
            if size==3{if p[3]==0.0||!p[3].is_finite(){return Err(AttributeError::InvalidValue);}Ok([p[0]/p[3],p[1]/p[3],p[2]/p[3],1.0])}else{Ok(p)}
        })
    }
    pub fn apply_normal_matrix(&mut self,m:crate::Matrix3)->Result<&mut Self,AttributeError>{
        if self.item_size!=3{return Err(AttributeError::InvalidLayout);}
        let e=m.elements;self.map_tuples(3,|v|{
            let p:[f64;3]=std::array::from_fn(|r|f64::from(e[r])*v[0]+f64::from(e[3+r])*v[1]+f64::from(e[6+r])*v[2]);
            let len=p[0].hypot(p[1]).hypot(p[2]);if !len.is_finite(){return Err(AttributeError::InvalidValue);}Ok(if len==0.0{[0.0;4]}else{[p[0]/len,p[1]/len,p[2]/len,0.0]})
        })
    }
    pub fn transform_direction(&mut self,m:crate::Matrix4)->Result<&mut Self,AttributeError>{
        let mut n=crate::Matrix3::new();n.set_from_matrix4(m);self.apply_normal_matrix(n)
    }
}
impl InterleavedBufferAttribute{
    pub fn get_x<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>,i:usize)->Result<f64,AttributeError>{self.get_component(b,i,0)}
    pub fn get_y<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>,i:usize)->Result<f64,AttributeError>{self.get_component(b,i,1)}
    pub fn get_z<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>,i:usize)->Result<f64,AttributeError>{self.get_component(b,i,2)}
    pub fn get_w<T:AttributeScalar>(&self,b:&InterleavedBuffer<T>,i:usize)->Result<f64,AttributeError>{self.get_component(b,i,3)}
    pub fn set_x<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,v:f64)->Result<(),AttributeError>{self.set_component(b,i,0,v)}
    pub fn set_y<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,v:f64)->Result<(),AttributeError>{self.set_component(b,i,1,v)}
    pub fn set_z<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,v:f64)->Result<(),AttributeError>{self.set_component(b,i,2,v)}
    pub fn set_w<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,v:f64)->Result<(),AttributeError>{self.set_component(b,i,3,v)}
    /// Transform a detached packed view, then write only this attribute's
    /// components back. Neighboring interleaved fields are untouched.
    fn transform<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,f:impl FnOnce(&mut BufferAttribute<T>)->Result<(),AttributeError>)->Result<(),AttributeError>{
        let mut packed=self.deinterleave(b)?;f(&mut packed)?;
        if packed.count()!=b.count()||packed.item_size()!=self.item_size{return Err(AttributeError::InvalidLayout);}
        let mut replacement=b.clone();for (i,row) in packed.array().chunks_exact(self.item_size).enumerate(){let start=i*b.stride+self.offset;replacement.array[start..start+self.item_size].copy_from_slice(row);}
        replacement.mark_needs_update()?;*b=replacement;Ok(())
    }
    pub fn apply_matrix4<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,m:crate::Matrix4)->Result<(),AttributeError>{self.transform(b,|a|a.apply_matrix4(m).map(|_|()))}
    pub fn apply_normal_matrix<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,m:crate::Matrix3)->Result<(),AttributeError>{self.transform(b,|a|a.apply_normal_matrix(m).map(|_|()))}
    pub fn transform_direction<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,m:crate::Matrix4)->Result<(),AttributeError>{self.transform(b,|a|a.transform_direction(m).map(|_|()))}
}

/// Static morph deformation. Animation tracks and interpolation ownership are
/// separate from this pure geometry operation; the source geometry is immutable.
impl BufferGeometryData{
    pub fn morph_target_count(&self)->usize{self.morph_attributes.values().next().map_or(0,Vec::len)}
    /// Bake relative deltas or absolute target positions/values. Components are
    /// promoted to f64 during the accumulation and checked before f32 storage.
    /// Normals are normalized after blending; a degenerate normal is left zero
    /// rather than inventing a direction. Tangent handedness is preserved from
    /// the base attribute, and its xyz direction is normalized.
    /// Evaluate a single local-space authored attribute with static morph
    /// influences, without allocating or baking the entire geometry. Unlike
    /// baked normals/tangents, this returns the raw interpolated attribute.
    pub fn get_vertex_attribute(&self,name:&str,index:usize,weights:&[f32])->Result<Vec<f32>,AttributeError>{
        let base=self.attributes.get(name).ok_or(AttributeError::MissingPosition)?;
        if weights.len()!=self.morph_target_count()||weights.iter().any(|w|!w.is_finite()){return Err(AttributeError::CountMismatch);}
        let targets=self.morph_attributes.get(name);
        if let Some(targets)=targets{
            if targets.len()!=weights.len()||targets.iter().any(|t|t.item_size()!=base.item_size()||t.count()!=base.count()){return Err(AttributeError::CountMismatch);}
        }
        let mut result=Vec::with_capacity(base.item_size());
        for component in 0..base.item_size(){
            let original=base.get_component(index,component)?;let mut value=original;
            if let Some(targets)=targets{
                for(target,&weight)in targets.iter().zip(weights){
                    if weight!=0.0{
                        let q=target.get_component(index,component)?;value+=f64::from(weight)*if self.morph_targets_relative{q}else{q-original};
                    }
                }
            }
            let value=value as f32;if !value.is_finite(){return Err(AttributeError::InvalidValue);}result.push(value);
        }
        Ok(result)
    }
    pub fn get_vertex_position(&self,index:usize,weights:&[f32])->Result<Vector3,AttributeError>{
        let values=self.get_vertex_attribute("position",index,weights)?;
        match values.as_slice(){[x,y,z]=>Ok(Vector3::new(*x,*y,*z)),_=>Err(AttributeError::InvalidLayout)}
    }
    pub fn bake_morphs(&self,weights:&[f32])->Result<Self,AttributeError>{
        self.validate()?;
        if weights.len()!=self.morph_target_count()||weights.iter().any(|v|!v.is_finite()){return Err(AttributeError::CountMismatch);}
        if self.morph_attributes.is_empty(){return Ok(self.clone());}
        let mut out=self.clone();out.morph_attributes.clear();out.morph_targets_relative=false;
        if weights.iter().all(|w|*w==0.0){return Ok(out);}
        for(key,targets)in &self.morph_attributes{
            let base=self.attributes.get(key).ok_or(AttributeError::MissingPosition)?;
            let size=base.item_size();let count=base.count();
            if key=="normal"&&size!=3||key=="tangent"&&size!=4{return Err(AttributeError::InvalidLayout);}
            let mut raw=Vec::with_capacity(count.checked_mul(size).ok_or(AttributeError::Limit)?);
            for row in 0..count{
                let begin=raw.len();
                for col in 0..size{
                    let original=base.get_component(row,col)?;
                    let mut value=original;
                    if key!="tangent"||col<3{for(target,&weight)in targets.iter().zip(weights){
                        if weight==0.0{continue;}
                        let q=target.get_component(row,col)?;
                        value+=weight as f64*if self.morph_targets_relative{q}else{q-original};
                    }}
                    let value=value as f32;if !value.is_finite(){return Err(AttributeError::InvalidValue);}raw.push(value);
                }
                if key=="normal"||key=="tangent"{
                    let n=Vector3::new(raw[begin],raw[begin+1],raw[begin+2]).normalized();
                    raw[begin..begin+3].copy_from_slice(&n.to_array());
                }
            }
            out.set_attribute(key.clone(),BufferAttribute::<f32>::new(raw,size,false)?)?;
        }
        out.validate()?;Ok(out)
    }
}

impl<T:AttributeScalar> BufferAttribute<T>{
    /// Copy raw scalar storage from offset zero; no normalized conversion.
    #[doc(alias="copyArray")]
    pub fn copy_array(&mut self,values:&[T])->Result<(),AttributeError>{self.set(0,values)}
}
impl<T:AttributeScalar> InterleavedBuffer<T>{
    pub fn set(&mut self,offset:usize,values:&[T])->Result<(),AttributeError>{
        let end=offset.checked_add(values.len()).filter(|&n|n<=self.array.len()).ok_or(AttributeError::OutOfBounds)?;
        self.array[offset..end].copy_from_slice(values);Ok(())
    }
    pub fn copy_at(&mut self,dst:usize,source:&Self,src:usize)->Result<(),AttributeError>{
        if self.stride!=source.stride{return Err(AttributeError::CountMismatch);}
        if dst>=self.count()||src>=source.count(){return Err(AttributeError::OutOfBounds);}
        let a=dst*self.stride;let b=src*self.stride;
        self.array[a..a+self.stride].copy_from_slice(&source.array[b..b+self.stride]);Ok(())
    }
}
impl InterleavedBufferAttribute{
    fn write_prefix<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,item:usize,values:&[f64])->Result<(),AttributeError>{
        if values.len()>self.item_size||values.is_empty(){return Err(AttributeError::InvalidLayout);}
        let offset=self.component_offset(b,item,0)?;
        let encoded=values.iter().map(|&v|T::encode(v,self.normalized)).collect::<Result<Vec<_>,_>>()?;
        b.array[offset..offset+encoded.len()].copy_from_slice(&encoded);Ok(())
    }
    pub fn set_xy<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,x:f64,y:f64)->Result<(),AttributeError>{self.write_prefix(b,i,&[x,y])}
    pub fn set_xyz<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,x:f64,y:f64,z:f64)->Result<(),AttributeError>{self.write_prefix(b,i,&[x,y,z])}
    pub fn set_xyzw<T:AttributeScalar>(&self,b:&mut InterleavedBuffer<T>,i:usize,x:f64,y:f64,z:f64,w:f64)->Result<(),AttributeError>{self.write_prefix(b,i,&[x,y,z,w])}
}
impl BufferGeometryData{
    pub fn get_index(&self)->Option<&[u32]>{self.index.as_deref()}
    #[doc(alias="setFromPoints")]
    pub fn set_from_points(&mut self,points:&[Vector3])->Result<&mut Self,AttributeError>{
        let len=points.len().checked_mul(3).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        if points.iter().any(|v|!v.is_finite()){return Err(AttributeError::InvalidValue);}
        let mut values=Vec::with_capacity(len);for p in points{values.extend_from_slice(&p.to_array());}
        let mut next=self.clone();next.set_attribute("position",BufferAttribute::new(values,3,false)?)?;next.validate()?;
        *self=next;Ok(self)
    }
    #[doc(alias="applyQuaternion")]
    pub fn apply_quaternion(&mut self,q:crate::Quaternion)->Result<&mut Self,AttributeError>{self.rotate_quaternion(q)}
    pub fn rotate_quaternion(&mut self,q:crate::Quaternion)->Result<&mut Self,AttributeError>{
        if !q.to_array().iter().all(|v|v.is_finite())||q.dot(q)<=0.0{return Err(AttributeError::InvalidValue);}
        self.apply_matrix4(crate::Matrix4::rotation(q.normalized()))
    }
    pub fn look_at(&mut self,target:Vector3)->Result<&mut Self,AttributeError>{
        let mut object=crate::Object3D::new();object.look_at(target).map_err(|_|AttributeError::InvalidValue)?;
        let matrix=object.local_matrix().map_err(|_|AttributeError::InvalidValue)?;self.apply_matrix4(matrix)
    }
}
