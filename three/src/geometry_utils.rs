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
