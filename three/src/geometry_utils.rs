//! Owned typed equivalents of ordinary Three.js BufferGeometryUtils operations.
//! Source reference: r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! examples/jsm/utils/BufferGeometryUtils.js. Independent native implementation.
use crate::{AttributeData,AttributeError,BufferAttribute,BufferGeometryData,DrawRange,GeometryGroup};
use std::collections::{BTreeMap,HashMap};
const MAX_SCALARS:usize=16_777_216;
const MAX_GEOMETRIES:usize=1024;
/// Choose explicitly what happens to input groups during concatenation.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum GeometryMergeGroups{#[default]None,ByGeometry,PreserveMaterialIndices}
fn scalar_budget(n:usize,a:&AttributeData)->Result<usize,AttributeError>{
    n.checked_add(a.count().checked_mul(a.item_size()).ok_or(AttributeError::Limit)?).filter(|&v|v<=MAX_SCALARS).ok_or(AttributeError::Limit)
}
fn full_range(g:&BufferGeometryData)->Result<usize,AttributeError>{
    let count=g.index.as_ref().map_or(g.vertex_count()?,Vec::len);
    if g.draw_range.start!=0||g.draw_range.count.is_some_and(|n|n!=count){return Err(AttributeError::UnsupportedLegacy);}Ok(count)
}
/// Raw concatenation requires equal scalar representation, item size and
/// normalized flag. Newly owned output has clean update ranges and uses the
/// default upload usage, not a copied GPU state.
pub fn merge_attributes(attributes:&[&AttributeData])->Result<AttributeData,AttributeError>{
    let first=*attributes.first().ok_or(AttributeError::InvalidLayout)?;
    if attributes.len()>MAX_GEOMETRIES{return Err(AttributeError::Limit);}
    let mut total=0usize;for a in attributes{
        if a.item_size()!=first.item_size()||a.normalized()!=first.normalized(){return Err(AttributeError::InvalidLayout);}
        total=scalar_budget(total,a)?;
    }
    macro_rules! merge{($variant:ident)=>{
        {let mut v=Vec::new();v.try_reserve_exact(total).map_err(|_|AttributeError::Limit)?;
        for a in attributes{let AttributeData::$variant(a)=a else{return Err(AttributeError::InvalidLayout);};v.extend_from_slice(a.array());}
        AttributeData::$variant(BufferAttribute::new(v,first.item_size(),first.normalized())?)}
    }}
    Ok(match first{
        AttributeData::F32(_)=>merge!(F32),AttributeData::F64(_)=>merge!(F64),
        AttributeData::U8(_)=>merge!(U8),AttributeData::I8(_)=>merge!(I8),
        AttributeData::U16(_)=>merge!(U16),AttributeData::I16(_)=>merge!(I16),
        AttributeData::U32(_)=>merge!(U32),AttributeData::I32(_)=>merge!(I32),
        AttributeData::F16(_)=>merge!(F16),AttributeData::U8Clamped(_)=>merge!(U8Clamped),
    })
}
/// r188 convenience: no groups, or one material group per input geometry.
pub fn merge_geometries(geometries:&[&BufferGeometryData],use_groups:bool)->Result<BufferGeometryData,AttributeError>{
    merge_geometry_data(geometries,if use_groups{GeometryMergeGroups::ByGeometry}else{GeometryMergeGroups::None})
}
/// Preserve raw attribute types and morph target slots, and offset index and
/// group element ranges. Input draw ranges must cover the whole geometry.
pub fn merge_geometry_data(geometries:&[&BufferGeometryData],policy:GeometryMergeGroups)->Result<BufferGeometryData,AttributeError>{
    let first=*geometries.first().ok_or(AttributeError::InvalidLayout)?;
    if geometries.len()>MAX_GEOMETRIES{return Err(AttributeError::Limit);}
    let indexed=first.index.is_some();let mut scalar_count=0usize;let mut vertex_count=0usize;let mut index_count=0usize;
    for g in geometries{
        g.validate()?;let elements=full_range(g)?;
        if g.index.is_some()!=indexed||g.attributes.len()!=first.attributes.len()||g.morph_attributes.len()!=first.morph_attributes.len()||g.morph_targets_relative!=first.morph_targets_relative{
            return Err(AttributeError::InvalidLayout);
        }
        if policy==GeometryMergeGroups::PreserveMaterialIndices&&g.groups.is_empty()!=first.groups.is_empty(){return Err(AttributeError::InvalidLayout);}
        vertex_count=vertex_count.checked_add(g.vertex_count()?).filter(|&v|v<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        index_count=index_count.checked_add(elements).filter(|&v|v<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        for a in g.attributes.values().chain(g.morph_attributes.values().flatten()){scalar_count=scalar_budget(scalar_count,a)?;}
    }
    if indexed&&scalar_count.checked_add(index_count).filter(|&v|v<=MAX_SCALARS).is_none(){return Err(AttributeError::Limit);}
    let mut out=BufferGeometryData::new();out.morph_targets_relative=first.morph_targets_relative;
    for name in first.attributes.keys(){
        let attributes=geometries.iter().map(|g|g.attributes.get(name).ok_or(AttributeError::InvalidLayout)).collect::<Result<Vec<_>,_>>()?;
        out.set_attribute(name.clone(),merge_attributes(&attributes)?)?;
    }
    for (name,targets) in &first.morph_attributes{
        let lists=geometries.iter().map(|g|{
            let v=g.morph_attributes.get(name).ok_or(AttributeError::InvalidLayout)?;
            if v.len()!=targets.len(){return Err(AttributeError::InvalidLayout);}Ok(v)
        }).collect::<Result<Vec<_>,_>>()?;
        let mut merged=Vec::with_capacity(targets.len());for i in 0..targets.len(){merged.push(merge_attributes(&lists.iter().map(|v|&v[i]).collect::<Vec<_>>())?);}
        out.morph_attributes.insert(name.clone(),merged);
    }
    let mut indices=if indexed{Some(Vec::with_capacity(index_count))}else{None};
    let(mut v_offset,mut e_offset)=(0usize,0usize);
    for (slot,g) in geometries.iter().enumerate(){
        let n=full_range(g)?;
        if let Some(dst)=&mut indices{
            let offset=u32::try_from(v_offset).map_err(|_|AttributeError::Limit)?;
            for &v in g.index.as_ref().ok_or(AttributeError::InvalidLayout)?{dst.push(v.checked_add(offset).ok_or(AttributeError::Limit)?);}
        }
        match policy{
            GeometryMergeGroups::None=>{}
            GeometryMergeGroups::ByGeometry=>{out.add_group(e_offset,n,slot)?;}
            GeometryMergeGroups::PreserveMaterialIndices=>{
                for group in &g.groups{out.add_group(e_offset.checked_add(group.start).ok_or(AttributeError::Limit)?,group.count,group.material_index)?;}
            }
        }
        v_offset+=g.vertex_count()?;e_offset+=n;
    }
    out.set_index(indices)?;out.validate()?;Ok(out)
}
pub fn deep_clone_attribute(attribute:&AttributeData)->AttributeData{attribute.clone()}
pub fn remap_attribute(attribute:&AttributeData,indices:&[u32])->Result<AttributeData,AttributeError>{attribute.gather(indices)}
fn bytes(a:&AttributeData)->usize{
    macro_rules! size{($v:ident)=>{std::mem::size_of_val($v.array())}}
    match a{
        AttributeData::F32(v)=>size!(v),AttributeData::F64(v)=>size!(v),AttributeData::U8(v)=>size!(v),AttributeData::I8(v)=>size!(v),
        AttributeData::U16(v)=>size!(v),AttributeData::I16(v)=>size!(v),AttributeData::U32(v)=>size!(v),AttributeData::I32(v)=>size!(v),
        AttributeData::F16(v)=>size!(v),AttributeData::U8Clamped(v)=>size!(v),
    }
}
/// Owned payload bytes, excluding allocator capacity, object metadata and GPU
/// copies. Unlike the upstream estimate this includes owned morph buffers.
pub fn estimate_bytes_used(g:&BufferGeometryData)->Result<usize,AttributeError>{
    g.validate()?;let index=g.index.as_ref().map_or(0,|v|std::mem::size_of_val(v.as_slice()));
    g.attributes.values().chain(g.morph_attributes.values().flatten()).try_fold(index,|n,a|n.checked_add(bytes(a)).ok_or(AttributeError::Limit))
}
/// Deduplicate by tolerance grid using all vertex and morph scalar channels.
/// Including morph channels avoids destroying distinct authored morphs;
/// this deliberately tightens the upstream base-attribute-only key policy.
/// Raw tuples of the first referenced matching vertex are preserved.
pub fn merge_vertices(g:&BufferGeometryData,tolerance:f64)->Result<BufferGeometryData,AttributeError>{
    g.validate()?;
    if !tolerance.is_finite()||tolerance<=0.0{return Err(AttributeError::InvalidValue);}
    let tolerance=tolerance.max(f64::EPSILON);let multiplier=1.0/tolerance;
    let vertices=g.vertex_count()?;let source=g.index.clone().unwrap_or_else(||(0..vertices as u32).collect());
    let channels=g.attributes.values().chain(g.morph_attributes.values().flatten()).collect::<Vec<_>>();
    let stride=channels.iter().try_fold(0usize,|n,a|n.checked_add(a.item_size()).ok_or(AttributeError::Limit))?;
    if vertices.checked_mul(stride).filter(|&v|v<=MAX_SCALARS).is_none(){return Err(AttributeError::Limit);}
    let mut table=HashMap::<Vec<u64>,u32>::new();
    let mut remapped=vec![u32::MAX;vertices];let mut order=Vec::new();let mut indices=Vec::with_capacity(source.len());
    for i in source{
        let at=i as usize;let prior=remapped[at];
        if prior!=u32::MAX{indices.push(prior);continue;}
        let mut key=Vec::with_capacity(stride);
        for a in &channels{for c in 0..a.item_size(){
            let scaled=a.get_component(at,c)?*multiplier+0.5;
            if !scaled.is_finite(){return Err(AttributeError::InvalidValue);}
            let bucket=scaled.trunc();key.push(if bucket==0.0{0}else{bucket.to_bits()});
        }}
        let next=if let Some(&v)=table.get(&key){v}else{
            let v=u32::try_from(order.len()).map_err(|_|AttributeError::Limit)?;table.insert(key,v);order.push(i);v
        };
        remapped[at]=next;indices.push(next);
    }
    let attributes=g.attributes.iter().map(|(name,a)|Ok((name.clone(),a.gather(&order)?))).collect::<Result<BTreeMap<_,_>,AttributeError>>()?;
    let morph_attributes=g.morph_attributes.iter().map(|(name,targets)|Ok((name.clone(),targets.iter().map(|a|a.gather(&order)).collect::<Result<Vec<_>,_>>()?))).collect::<Result<BTreeMap<_,_>,AttributeError>>()?;
    let out=BufferGeometryData{attributes,index:Some(indices),groups:g.groups.clone(),morph_attributes,morph_targets_relative:g.morph_targets_relative,draw_range:g.draw_range};
    out.validate()?;Ok(out)
}
/// Sort complete triangle groups by material slot and coalesce same-slot
/// ranges. Uncovered elements or partial draw ranges are explicit errors.
pub fn merge_groups(g:&mut BufferGeometryData)->Result<(),AttributeError>{
    g.validate()?;if g.groups.is_empty(){return Ok(());}
    let count=full_range(g)?;if count%3!=0{return Err(AttributeError::UnsupportedLegacy);}
    let mut budget=count;for a in g.attributes.values().chain(g.morph_attributes.values().flatten()){budget=scalar_budget(budget,a)?;}
    let mut groups=g.groups.clone();groups.sort_unstable_by_key(|v|v.start);let mut end=0usize;
    for p in &groups{if p.start!=end||p.count%3!=0{return Err(AttributeError::InvalidLayout);}end=end.checked_add(p.count).ok_or(AttributeError::Limit)?;}
    if end!=count{return Err(AttributeError::InvalidLayout);}
    groups.sort_by_key(|v|(v.material_index,v.start));
    let index=g.index.clone().unwrap_or_else(||(0..count as u32).collect());
    let mut next=Vec::with_capacity(count);let mut merged=Vec::<GeometryGroup>::new();
    for p in groups{if p.count==0{continue;}let start=next.len();
        next.extend_from_slice(&index[p.start..p.start+p.count]);
        if let Some(last)=merged.last_mut(){if last.material_index==p.material_index{last.count+=p.count;continue;}}
        merged.push(GeometryGroup{start,count:p.count,material_index:p.material_index});
    }
    g.index=Some(next);g.groups=merged;Ok(())
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum TriangleDrawMode{#[default]Triangles,Strip,Fan}
/// Explicit strip/fan to triangle index conversion. Grouped/partial strips
/// require caller segmentation rather than dropping their material state.
pub fn to_triangles_draw_mode(g:&BufferGeometryData,mode:TriangleDrawMode)->Result<BufferGeometryData,AttributeError>{
    g.validate()?;let count=full_range(g)?;
    if mode==TriangleDrawMode::Triangles{return if count%3==0{Ok(g.clone())}else{Err(AttributeError::InvalidLayout)};}
    if !g.groups.is_empty()||count<3{return Err(AttributeError::UnsupportedLegacy);}
    let n=(count-2).checked_mul(3).filter(|&v|v<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
    let input=g.index.clone().unwrap_or_else(||(0..count as u32).collect());let mut out=Vec::with_capacity(n);
    for i in 0..count-2{
        match mode{TriangleDrawMode::Fan=>out.extend_from_slice(&[input[0],input[i+1],input[i+2]]),
            TriangleDrawMode::Strip if i%2==0=>out.extend_from_slice(&[input[i],input[i+1],input[i+2]]),
            TriangleDrawMode::Strip=>out.extend_from_slice(&[input[i+2],input[i+1],input[i]]),TriangleDrawMode::Triangles=>unreachable!()}
    }
    let mut result=g.clone();result.index=Some(out);result.draw_range=DrawRange::default();result.validate()?;Ok(result)
}

/// A single shared native interleaved allocation with independent named views.
/// All views have the same scalar type; unlike JS no shared mutable alias is
/// retained by the descriptor. Borrow the owner explicitly when editing.
#[derive(Clone,Debug,PartialEq)]
pub struct InterleavedAttributes<T:crate::AttributeScalar>{
    pub buffer:crate::InterleavedBuffer<T>,
    pub attributes:Vec<(String,crate::InterleavedBufferAttribute)>,
}
impl<T:crate::AttributeScalar> InterleavedAttributes<T>{
    /// Reorder complete shared records once, so all layout views remain
    /// synchronized; preserve usage and reset update state.
    pub fn remap(&self,indices:&[u32])->Result<Self,AttributeError>{
        if self.attributes.len()>MAX_GEOMETRIES{return Err(AttributeError::Limit);}
        let stride=self.buffer.stride();let n=indices.len().checked_mul(stride).filter(|&v|v<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        let mut data=Vec::with_capacity(n);for &i in indices{
            let at=(i as usize).checked_mul(stride).ok_or(AttributeError::Limit)?;
            let end=at.checked_add(stride).ok_or(AttributeError::Limit)?;
            data.extend_from_slice(self.buffer.array().get(at..end).ok_or(AttributeError::OutOfBounds)?);
        }
        let mut buffer=crate::InterleavedBuffer::new(data,stride)?;buffer.set_usage(self.buffer.usage());
        for (_,a) in &self.attributes{buffer.attribute(a.item_size(),a.offset(),a.normalized())?;}
        Ok(Self{buffer,attributes:self.attributes.clone()})
    }
    pub fn to_geometry_data(&self,index:Option<Vec<u32>>)->Result<BufferGeometryData,AttributeError>
        where BufferAttribute<T>:Into<AttributeData>{
        let mut g=BufferGeometryData::new();
        if self.attributes.len()>MAX_GEOMETRIES{return Err(AttributeError::Limit);}
        let mut budget=index.as_ref().map_or(0,Vec::len);for (_,view) in &self.attributes{
            budget=budget.checked_add(self.buffer.count().checked_mul(view.item_size()).ok_or(AttributeError::Limit)?).filter(|&n|n<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
        }
        for (name,view) in &self.attributes{
            if name.is_empty()||g.attributes.contains_key(name){return Err(AttributeError::InvalidLayout);}
            let mut attribute=view.deinterleave(&self.buffer)?;attribute.name=name.clone();g.set_attribute(name.clone(),attribute)?;
        }
        g.set_index(index)?;g.validate()?;Ok(g)
    }
}
/// Interleave equally sized packed attributes of a single scalar type.
/// Scalar normalization and names remain per view; input upload usage must
/// agree because the combined owner has one usage field.
pub fn interleave_attributes<T:crate::AttributeScalar>(attributes:&[(&str,&BufferAttribute<T>)])->Result<InterleavedAttributes<T>,AttributeError>{
    let (_,first)=attributes.first().ok_or(AttributeError::InvalidLayout)?;
    if attributes.len()>256{return Err(AttributeError::Limit);}
    let count=first.count();let usage=first.usage();let mut stride=0usize;
    let mut seen=std::collections::BTreeSet::new();
    for (name,a) in attributes{
        if name.is_empty()||name.len()>1024||!seen.insert(*name)||a.count()!=count||a.usage()!=usage{return Err(AttributeError::InvalidLayout);}
        stride=stride.checked_add(a.item_size()).filter(|&n|n<=256).ok_or(AttributeError::Limit)?;
    }
    let n=count.checked_mul(stride).filter(|&v|v<=MAX_SCALARS).ok_or(AttributeError::Limit)?;
    let mut raw=Vec::with_capacity(n);
    for i in 0..count{for (_,a) in attributes{let start=i*a.item_size();raw.extend_from_slice(&a.array()[start..start+a.item_size()]);}}
    let mut buffer=crate::InterleavedBuffer::new(raw,stride)?;buffer.set_usage(usage);let mut views=Vec::with_capacity(attributes.len());
    let mut offset=0;
    for (name,a) in attributes{views.push(((*name).to_owned(),buffer.attribute(a.item_size(),offset,a.normalized())?));offset+=a.item_size();}
    Ok(InterleavedAttributes{buffer,attributes:views})
}
pub fn deinterleave_attribute<T:crate::AttributeScalar>(buffer:&crate::InterleavedBuffer<T>,attribute:crate::InterleavedBufferAttribute)->Result<BufferAttribute<T>,AttributeError>{attribute.deinterleave(buffer)}
/// Convert the crate's explicit shared-layout owner into the packed native
/// geometry representation, retaining original scalars and optional topology.
pub fn deinterleave_geometry<T:crate::AttributeScalar>(attributes:&InterleavedAttributes<T>,indices:Option<Vec<u32>>)->Result<BufferGeometryData,AttributeError>
    where BufferAttribute<T>:Into<AttributeData>{attributes.to_geometry_data(indices)}
/// Pure static morph evaluation; skinned matrices/animation belong to the
/// separate animation stage. All authored channels use the existing typed bake.
pub fn compute_morphed_attributes(g:&BufferGeometryData,weights:&[f32])->Result<BufferGeometryData,AttributeError>{g.bake_morphs(weights)}

fn norm(v:[f64;3])->Result<[f64;3],AttributeError>{
    let m=v.iter().fold(0.0f64,|a,&b|a.max(b.abs()));
    if !m.is_finite()||m==0.0{return Err(AttributeError::InvalidValue);}
    let q=v.map(|x|x/m);let length=(q[0]*q[0]+q[1]*q[1]+q[2]*q[2]).sqrt();
    Ok(q.map(|x|x/length))
}
/// Generate piecewise smooth normals on a nonindexed triangle copy. Shared
/// quantized positions form incidence buckets, then each face averages only
/// compatible neighboring unit normals. Work is bounded even for high-valence
/// coincident positions. Degenerate triangles and existing tangents/normal
/// morphs are errors rather than leaving stale dependent attributes.
pub fn to_creased_normals(g:&BufferGeometryData,crease_angle:f64,tolerance:f64)->Result<BufferGeometryData,AttributeError>{
    if !crease_angle.is_finite()||!(0.0..=std::f64::consts::PI).contains(&crease_angle)||!tolerance.is_finite()||tolerance<=0.0{return Err(AttributeError::InvalidValue);}
    g.validate()?;let count=full_range(g)?;
    if count==0||count%3!=0||count>1_000_000||g.attributes.contains_key("tangent")||g.morph_attributes.contains_key("normal"){return Err(AttributeError::UnsupportedLegacy);}
    let mut out=g.to_non_indexed()?;let positions=out.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
    if positions.count()!=count{return Err(AttributeError::CountMismatch);}
    let mut p=Vec::with_capacity(count);
    for i in 0..count{p.push([positions.get_component(i,0)?,positions.get_component(i,1)?,positions.get_component(i,2)?]);}
    let mut face_normals=Vec::with_capacity(count/3);
    for t in p.chunks_exact(3){
        let a=std::array::from_fn::<_,3,_>(|i|t[1][i]-t[0][i]);
        let b=std::array::from_fn::<_,3,_>(|i|t[2][i]-t[0][i]);
        if a.iter().chain(&b).any(|v|!v.is_finite()){return Err(AttributeError::InvalidValue);}
        let scale=a.iter().chain(&b).fold(0.0f64,|m,&v|m.max(v.abs()));
        if scale==0.0{return Err(AttributeError::InvalidValue);}
        let a=a.map(|v|v/scale);let b=b.map(|v|v/scale);
        face_normals.push(norm([a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]])?);
    }
    let multiplier=(1.0+1e-10)/tolerance.max(f64::EPSILON);
    let mut map=HashMap::<[u64;3],usize>::new();let mut buckets=Vec::<Vec<usize>>::new();let mut ids=Vec::with_capacity(count);
    for (i,v) in p.into_iter().enumerate(){
        let q=v.map(|x|(x*multiplier).trunc());if q.iter().any(|x|!x.is_finite()){return Err(AttributeError::InvalidValue);}
        let key=q.map(|x|if x==0.0{0}else{x.to_bits()});
        let id=if let Some(&id)=map.get(&key){id}else{let id=buckets.len();map.insert(key,id);buckets.push(Vec::new());id};
        ids.push(id);buckets[id].push(i/3);
    }
    let mut work=0usize;
    for b in &buckets{work=work.checked_add(b.len().checked_mul(b.len()).ok_or(AttributeError::Limit)?).filter(|&n|n<=64_000_000).ok_or(AttributeError::Limit)?;}
    let limit=crease_angle.cos();let mut normals=Vec::with_capacity(count*3);
    for (i,&id) in ids.iter().enumerate(){
        let own=face_normals[i/3];let mut sum=[0.0;3];
        for &face in &buckets[id]{
            let n=face_normals[face];let dot=own[0]*n[0]+own[1]*n[1]+own[2]*n[2];
            if face==i/3||dot>limit{for k in 0..3{sum[k]+=n[k];}}
        }
        let n=norm(sum).unwrap_or(own);normals.extend_from_slice(&[n[0] as f32,n[1] as f32,n[2] as f32]);
    }
    out.set_attribute("normal",BufferAttribute::new(normals,3,false)?)?;out.validate()?;Ok(out)
}

/// Explicit caller-supplied tangent solver boundary. Inputs are packed
/// nonindexed triangles in the authored coordinate system. A solver returns
/// one tangent xyz and ±1 handedness per corner. The native angle-weighted
/// solver below is not a claim of exact MikkTSpace equivalence.
pub trait TangentSpaceGenerator{
    fn generate(&self,positions:&[[f32;3]],normals:&[[f32;3]],uvs:&[[f32;2]])->Result<Vec<[f32;4]>,AttributeError>;
}
#[derive(Clone,Copy,Debug,Default)]
pub struct AngleWeightedTangentSpace;
fn dot3(a:[f64;3],b:[f64;3])->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross3(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn sub3(a:[f64;3],b:[f64;3])->[f64;3]{std::array::from_fn(|i|a[i]-b[i])}
fn plane3(a:[f64;3],n:[f64;3])->[f64;3]{let d=dot3(a,n);std::array::from_fn(|i|a[i]-d*n[i])}
impl TangentSpaceGenerator for AngleWeightedTangentSpace{
    fn generate(&self,positions:&[[f32;3]],normals:&[[f32;3]],uvs:&[[f32;2]])->Result<Vec<[f32;4]>,AttributeError>{
        let count=positions.len();
        if count==0||count%3!=0||count>1_000_000||normals.len()!=count||uvs.len()!=count{return Err(AttributeError::InvalidLayout);}
        if positions.iter().flatten().chain(normals.iter().flatten()).chain(uvs.iter().flatten()).any(|x|!x.is_finite()){return Err(AttributeError::InvalidValue);}
        let mut groups=HashMap::<[u32;9],usize>::new();
        let mut sums=Vec::<([f64;3],[f64;3])>::new();let mut ids=Vec::with_capacity(count);let mut unit_normals=Vec::with_capacity(count);
        for i in (0..count).step_by(3){
            let p=std::array::from_fn::<_,3,_>(|k|positions[i+k].map(f64::from));
            let uv=std::array::from_fn::<_,3,_>(|k|uvs[i+k].map(f64::from));
            let a=sub3(p[1],p[0]);let b=sub3(p[2],p[0]);
            let du=[uv[1][0]-uv[0][0],uv[1][1]-uv[0][1]];let dv=[uv[2][0]-uv[0][0],uv[2][1]-uv[0][1]];
            let determinant=du[0]*dv[1]-du[1]*dv[0];let det_scale=(du[0]*dv[1]).abs()+(du[1]*dv[0]).abs();
            if det_scale==0.0||determinant.abs()<=det_scale*1e-12||norm(cross3(a,b)).is_err(){return Err(AttributeError::InvalidValue);}
            let sign=determinant.signum();
            let tangent=norm(std::array::from_fn(|k|sign*(a[k]*dv[1]-b[k]*du[1])))?;
            let bitangent=norm(std::array::from_fn(|k|sign*(b[k]*du[0]-a[k]*dv[0])))?;
            for j in 0..3{
                let index=i+j;let n=norm(normals[index].map(f64::from))?;
                let t=norm(plane3(tangent,n))?;let b=norm(plane3(bitangent,n))?;
                let e1=norm(sub3(p[(j+1)%3],p[j]))?;let e2=norm(sub3(p[(j+2)%3],p[j]))?;
                let angle=dot3(e1,e2).clamp(-1.0,1.0).acos();
                // Retain actual UV/normal seams and split mirrored orientations.
                // This key is deliberately independent of source index identity.
                let mut key=[0u32;9];let mut k=0usize;
                for &v in positions[index].iter().chain(normals[index].iter()).chain(uvs[index].iter()){
                    key[k]=if v==0.0{0}else{v.to_bits()};k+=1;
                }
                key[8]=if sign<0.0{1}else{0};
                let id=if let Some(&id)=groups.get(&key){id}else{let id=sums.len();groups.insert(key,id);sums.push(([0.0;3],[0.0;3]));id};
                let (sum_t,sum_b)=&mut sums[id];for k in 0..3{sum_t[k]+=t[k]*angle;sum_b[k]+=b[k]*angle;}
                ids.push(id);unit_normals.push(n);
            }
        }
        let mut output=Vec::with_capacity(count);
        for (i,&id) in ids.iter().enumerate(){
            let n=unit_normals[i];let (sum_t,sum_b)=sums[id];let t=norm(plane3(sum_t,n))?;
            let handedness=dot3(cross3(n,t),sum_b);
            if !handedness.is_finite()||handedness==0.0{return Err(AttributeError::InvalidValue);}
            output.push([t[0]as f32,t[1]as f32,t[2]as f32,handedness.signum()as f32]);
        }
        Ok(output)
    }
}
/// Apply a checked caller tangent solver in nonindexed corner order,
/// preserving geometry groups and authored normal scalar precision. No
/// built-in external solver is loaded. The caller selects the sign convention.
pub fn compute_tangent_space_with(g:&BufferGeometryData,solver:&impl TangentSpaceGenerator,negate_sign:bool)->Result<BufferGeometryData,AttributeError>{
    compute_tangent_space_for_uv(g,solver,"uv",negate_sign)
}
/// Compute corner tangents for an explicitly selected texture coordinate attribute.
pub fn compute_tangent_space_for_uv(g:&BufferGeometryData,solver:&impl TangentSpaceGenerator,uv_attribute:&str,negate_sign:bool)->Result<BufferGeometryData,AttributeError>{
    g.validate()?;let count=full_range(g)?;
    if count==0||count%3!=0||count>1_000_000||["position","normal",uv_attribute,"tangent"].iter().any(|k|g.morph_attributes.contains_key(*k)){return Err(AttributeError::UnsupportedLegacy);}
    let mut out=g.to_non_indexed()?;
    let p=out.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
    let n=out.get_attribute("normal").ok_or(AttributeError::InvalidLayout)?;
    let uv=out.get_attribute(uv_attribute).ok_or(AttributeError::InvalidLayout)?;
    if p.item_size()!=3||n.item_size()!=3||uv.item_size()!=2{return Err(AttributeError::InvalidLayout);}
    fn tuples<const N:usize>(a:&AttributeData)->Result<Vec<[f32;N]>,AttributeError>{
        let mut out=Vec::with_capacity(a.count());for i in 0..a.count(){let mut v=[0.0;N];
            for (j,x) in v.iter_mut().enumerate(){*x=a.get_component(i,j)? as f32;if !x.is_finite(){return Err(AttributeError::InvalidValue);}}
            out.push(v);
        }Ok(out)
    }
    let positions=tuples::<3>(p)?;let normals=tuples::<3>(n)?;let uvs=tuples::<2>(uv)?;
    let mut tangents=solver.generate(&positions,&normals,&uvs)?;
    if tangents.len()!=count{return Err(AttributeError::CountMismatch);}
    for (i,t) in tangents.iter_mut().enumerate(){
        if t.iter().any(|x|!x.is_finite())||t[3].abs()!=1.0{return Err(AttributeError::InvalidValue);}
        let xyz=[t[0]as f64,t[1]as f64,t[2]as f64];let normal=norm(normals[i].map(f64::from))?;
        if (dot3(xyz,xyz)-1.0).abs()>1e-3||dot3(xyz,normal).abs()>1e-3{return Err(AttributeError::InvalidValue);}
        if negate_sign{t[3]= -t[3];}
    }
    let tangent=match n{
        AttributeData::I8(a) if a.normalized()=>AttributeData::I8(BufferAttribute::new(tangents.iter().flatten().map(|&x|(x.clamp(-1.0,1.0)*127.0).round()as i8).collect(),4,true)?),
        AttributeData::I16(a) if a.normalized()=>AttributeData::I16(BufferAttribute::new(tangents.iter().flatten().map(|&x|(x.clamp(-1.0,1.0)*32767.0).round()as i16).collect(),4,true)?),
        _=>AttributeData::F32(BufferAttribute::new(tangents.into_iter().flatten().collect(),4,false)?),
    };
    out.set_attribute("tangent",tangent)?;out.validate()?;Ok(out)
}
/// Native angle-weighted corner tangent solver. The output uses the standard
/// reconstructed bitangent sign cross(normal,tangent)*w; no implicit flip.
pub fn compute_corner_tangents(g:&BufferGeometryData)->Result<BufferGeometryData,AttributeError>{compute_tangent_space_with(g,&AngleWeightedTangentSpace,false)}
/// Adapter for a caller's actual MikkTSpace implementation. This function's
/// signature does not certify any supplied solver as MikkTSpace, and the
/// native built-in angle-weighted solver remains a distinct algorithm.
pub fn compute_mikk_tspace_tangents(g:&BufferGeometryData,mikk:&impl TangentSpaceGenerator,negate_sign:bool)->Result<BufferGeometryData,AttributeError>{compute_tangent_space_with(g,mikk,negate_sign)}

/// Native triangle-only Mikkelsen rule implementation. No opaque GPU or external
/// solver is used. Sign handling remains explicit and the selected UV attribute
/// must correspond to the material normal texture. Strictly rejects singular
/// tangent bases rather than claiming compatibility on every degenerate input.
pub fn compute_mikk_triangle_tangents(g:&BufferGeometryData,uv_attribute:&str,negate_sign:bool,options:crate::MikkTriangleTangentSpace)->Result<BufferGeometryData,AttributeError>{
    compute_tangent_space_for_uv(g,&options,uv_attribute,negate_sign)
}

/// Explicit material-aware normal-map tangent generation for ordinary typed
/// triangle meshes. Every triangle belongs to a single material/UV channel.
/// Tangents are output in the unchanged corner and material-group order;
/// charts using different UV sets are evaluated independently.
///
/// `fallback_uv_channel` is used for materials without a normal texture.
/// Normal and clearcoat normal maps with different sets cannot share a single
/// TANGENT attribute and are rejected. Texture transforms are not baked into
/// the UVs here; the renderer/asset format handles their sampling transform.
/// The caller chooses the handedness convention explicitly.
pub fn compute_material_mikk_triangle_tangents(
    mesh:&crate::TypedMesh,fallback_uv_channel:u8,negate_sign:bool,
    options:crate::MikkTriangleTangentSpace,
)->Result<BufferGeometryData,AttributeError>{
    let g=&mesh.geometry;g.validate()?;let count=full_range(g)?;
    if count==0||count%3!=0||count>1_000_000||fallback_uv_channel>3||mesh.materials.is_empty(){return Err(AttributeError::InvalidLayout);}
    if ["position","normal","tangent"].iter().any(|k|g.morph_attributes.contains_key(*k)){return Err(AttributeError::UnsupportedLegacy);}
    let channel=|index:usize|->Result<u8,AttributeError>{
        let m=mesh.materials.get(index).ok_or(AttributeError::OutOfBounds)?;
        if m.maps.normal_map.is_some()&&m.normal_map_type!=crate::NormalMapType::TangentSpace{return Err(AttributeError::UnsupportedLegacy);}
        let a=m.maps.normal_map.as_ref().map(|t|t.channel);let b=m.maps.clearcoat_normal_map.as_ref().map(|t|t.channel);
        if a.is_some()&&b.is_some()&&a!=b{return Err(AttributeError::UnsupportedLegacy);}
        let c=a.or(b).unwrap_or(fallback_uv_channel);if c>3{return Err(AttributeError::UnsupportedLegacy);}Ok(c)
    };
    let mut channels=vec![None;count/3];
    if g.groups.is_empty(){
        if mesh.materials.len()!=1{return Err(AttributeError::InvalidLayout);}
        channels.fill(Some(channel(0)?));
    }else{
        for group in &g.groups{
            if group.start%3!=0||group.count%3!=0{return Err(AttributeError::InvalidLayout);}
            let ch=channel(group.material_index)?;
            for c in &mut channels[group.start/3..(group.start+group.count)/3]{if c.replace(ch).is_some(){return Err(AttributeError::InvalidLayout);}}
        }
    }
    let mut bins:[Vec<u32>;4]=std::array::from_fn(|_|Vec::new());
    for (i,c) in channels.into_iter().enumerate(){
        let c=c.ok_or(AttributeError::InvalidLayout)? as usize;
        bins[c].extend([3*i as u32,3*i as u32+1,3*i as u32+2]);
    }
    let uv_name=["uv","uv1","uv2","uv3"];
    let mut out=g.to_non_indexed()?;
    let positions=out.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
    let normals=out.get_attribute("normal").ok_or(AttributeError::InvalidLayout)?;
    if positions.item_size()!=3||normals.item_size()!=3{return Err(AttributeError::InvalidLayout);}
    let mut tangents=vec![[0.0;4];count];
    fn tuple<const N:usize>(a:&AttributeData,i:usize)->Result<[f32;N],AttributeError>{
        let mut out=[0.0;N];for (j,v) in out.iter_mut().enumerate(){*v=a.get_component(i,j)? as f32;if !v.is_finite(){return Err(AttributeError::InvalidValue);}}Ok(out)
    }
    for (ch,indices) in bins.iter().enumerate(){
        if indices.is_empty(){continue;}let name=uv_name[ch];
        if out.morph_attributes.contains_key(name){return Err(AttributeError::UnsupportedLegacy);}
        let uv=out.get_attribute(name).ok_or(AttributeError::InvalidLayout)?;
        if uv.item_size()!=2{return Err(AttributeError::InvalidLayout);}
        let mut p=Vec::with_capacity(indices.len());let mut n=Vec::with_capacity(indices.len());let mut u=Vec::with_capacity(indices.len());
        for &i in indices{let i=i as usize;p.push(tuple::<3>(positions,i)?);n.push(tuple::<3>(normals,i)?);u.push(tuple::<2>(uv,i)?);}
        let computed=options.generate(&p,&n,&u)?;
        if computed.len()!=indices.len(){return Err(AttributeError::CountMismatch);}
        for (local,(&original,mut t)) in indices.iter().zip(computed).enumerate(){
            let xyz=[t[0]as f64,t[1]as f64,t[2]as f64];let normal=norm(n[local].map(f64::from))?;
            if t.iter().any(|x|!x.is_finite())||t[3].abs()!=1.0||(dot3(xyz,xyz)-1.0).abs()>1e-3||dot3(xyz,normal).abs()>1e-3{return Err(AttributeError::InvalidValue);}
            if negate_sign{t[3]= -t[3];}tangents[original as usize]=t;
        }
    }
    let tangent=match normals{
        AttributeData::I8(a) if a.normalized()=>AttributeData::I8(BufferAttribute::new(tangents.iter().flatten().map(|&x|(x.clamp(-1.0,1.0)*127.0).round()as i8).collect(),4,true)?),
        AttributeData::I16(a) if a.normalized()=>AttributeData::I16(BufferAttribute::new(tangents.iter().flatten().map(|&x|(x.clamp(-1.0,1.0)*32767.0).round()as i16).collect(),4,true)?),
        _=>AttributeData::F32(BufferAttribute::new(tangents.into_iter().flatten().collect(),4,false)?),
    };
    out.set_attribute("tangent",tangent)?;out.validate()?;Ok(out)
}
