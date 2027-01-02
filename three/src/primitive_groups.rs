//! Typed material-group adapters for the existing single-material primitives.
//! Public slot conventions: Three.js r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! src/geometries/{BoxGeometry,CylinderGeometry}.js.
//! Existing geometry construction and vertex/index/normal/UV order remain unchanged.
use crate::{AttributeError,BoxGeometry,BufferAttribute,BufferGeometry,BufferGeometryData,CylinderGeometry};

struct Part{material_index:usize,index_count:usize,vertex_count:usize}
fn grouped_data(g:BufferGeometry,parts:&[Part])->Result<BufferGeometryData,AttributeError>{
    g.validate()?;
    let mut data=BufferGeometryData::new();
    let(mut index_start,mut vertex_start)=(0usize,0usize);
    for part in parts{
        if part.index_count==0||part.index_count%3!=0||part.vertex_count==0{
            return Err(AttributeError::InvalidLayout)
        }
        let index_end=index_start.checked_add(part.index_count).ok_or(AttributeError::Limit)?;
        let vertex_end=vertex_start.checked_add(part.vertex_count).ok_or(AttributeError::Limit)?;
        let indices=g.indices.get(index_start..index_end).ok_or(AttributeError::InvalidLayout)?;
        if vertex_end>g.positions.len()||indices.iter().any(|&i|{
            let i=i as usize;i<vertex_start||i>=vertex_end
        }){return Err(AttributeError::InvalidLayout)}
        data.add_group(index_start,part.index_count,part.material_index)?;
        index_start=index_end;vertex_start=vertex_end;
    }
    if index_start!=g.indices.len()||vertex_start!=g.positions.len(){
        return Err(AttributeError::InvalidLayout)
    }
    // No triangulation or re-ordering: use packed f32 channels and the original index buffer.
    let BufferGeometry{positions,normals,uvs,colors,indices}=g;
    data.set_attribute("position",BufferAttribute::new(positions.into_iter().flat_map(|v|[v.x,v.y,v.z]).collect(),3,false)?)?;
    if !normals.is_empty(){
        data.set_attribute("normal",BufferAttribute::new(normals.into_iter().flat_map(|v|[v.x,v.y,v.z]).collect(),3,false)?)?;
    }
    if !uvs.is_empty(){
        data.set_attribute("uv",BufferAttribute::new(uvs.into_iter().flat_map(|v|[v.x,v.y]).collect(),2,false)?)?;
    }
    if !colors.is_empty(){
        data.set_attribute("color",BufferAttribute::new(colors.into_iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;
    }
    data.set_index(Some(indices))?;
    data.validate()?;Ok(data)
}

impl BoxGeometry{
    /// Construct one indexed, typed mesh with six contiguous material groups.
    /// Slots 0..5 are +X, -X, +Y, -Y, +Z, -Z, respectively. Each face has
    /// four local vertices and six indices using the original one-quad box.
    /// Use BufferGeometryData::to_material_group to obtain independent material
    /// meshes for the existing CPU studio/export path.
    pub fn try_new_grouped(width:f32,height:f32,depth:f32)->Result<BufferGeometryData,AttributeError>{
        let g:BufferGeometry=Self::try_new(width,height,depth)?.into();
        let parts:[Part;6]=std::array::from_fn(|material_index|Part{material_index,index_count:6,vertex_count:4});
        grouped_data(g,&parts)
    }
    pub fn new_grouped(width:f32,height:f32,depth:f32)->BufferGeometryData{
        Self::try_new_grouped(width,height,depth).expect("valid grouped box")
    }
}

impl CylinderGeometry{
    /// Construct one indexed, typed cylinder/frustum with side material slot 0,
    /// top slot 1 and bottom slot 2. Missing caps (open-ended or zero-radius)
    /// have no group; bottom keeps slot 2 even when the top is absent.
    /// Side rows at pointed ends omit one triangle per radial segment, exactly
    /// as the legacy primitive does. No changes to existing vertices or indices.
    pub fn try_new_grouped(
        radius_top:f32,radius_bottom:f32,height:f32,
        radial_segments:usize,height_segments:usize,open_ended:bool,
    )->Result<BufferGeometryData,AttributeError>{
        let g:BufferGeometry=Self::try_new(radius_top,radius_bottom,height,radial_segments,height_segments,open_ended)?.into();
        let stride=radial_segments.checked_add(1).ok_or(AttributeError::Limit)?;
        let rows=height_segments.checked_add(1).ok_or(AttributeError::Limit)?;
        let side_vertices=stride.checked_mul(rows).ok_or(AttributeError::Limit)?;
        let pointed=(radius_top==0.0) as usize+(radius_bottom==0.0) as usize;
        let triangles_per_segment=height_segments.checked_mul(2).and_then(|n|n.checked_sub(pointed)).ok_or(AttributeError::InvalidLayout)?;
        let side_indices=radial_segments.checked_mul(triangles_per_segment).and_then(|n|n.checked_mul(3)).ok_or(AttributeError::Limit)?;
        let mut parts=Vec::with_capacity(3);
        parts.push(Part{material_index:0,index_count:side_indices,vertex_count:side_vertices});
        if !open_ended{
            let cap_indices=radial_segments.checked_mul(3).ok_or(AttributeError::Limit)?;
            if radius_top>0.0{parts.push(Part{material_index:1,index_count:cap_indices,vertex_count:stride});}
            if radius_bottom>0.0{parts.push(Part{material_index:2,index_count:cap_indices,vertex_count:stride});}
        }
        grouped_data(g,&parts)
    }
    pub fn new_grouped(
        radius_top:f32,radius_bottom:f32,height:f32,
        radial_segments:usize,height_segments:usize,open_ended:bool,
    )->BufferGeometryData{
        Self::try_new_grouped(radius_top,radius_bottom,height,radial_segments,height_segments,open_ended).expect("valid grouped cylinder")
    }
}
