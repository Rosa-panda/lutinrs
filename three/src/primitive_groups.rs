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
        Self::with_angles_grouped(radius_top,radius_bottom,height,radial_segments,height_segments,open_ended,0.0,std::f32::consts::TAU)
    }
    pub fn new_grouped(
        radius_top:f32,radius_bottom:f32,height:f32,
        radial_segments:usize,height_segments:usize,open_ended:bool,
    )->BufferGeometryData{
        Self::try_new_grouped(radius_top,radius_bottom,height,radial_segments,height_segments,open_ended).expect("valid grouped cylinder")
    }
}

// The three distinct grid shapes repeat twice each, in the legacy face order.
fn grid_part(material_index:usize,u:usize,v:usize)->Result<Part,AttributeError>{
    let index_count=u.checked_mul(v).and_then(|n|n.checked_mul(6)).ok_or(AttributeError::Limit)?;
    let vertex_count=u.checked_add(1).and_then(|a|v.checked_add(1).and_then(|b|a.checked_mul(b))).ok_or(AttributeError::Limit)?;
    Ok(Part{material_index,index_count,vertex_count})
}
impl BoxGeometry{
    /// Subdivided counterpart to try_new_grouped. Each face receives its own
    /// material slot: +X,-X,+Y,-Y,+Z,-Z. A face with u by v subdivisions
    /// has (u+1)*(v+1) vertices and 6*u*v indices.
    /// Geometry is exactly the existing with_segments output, including at
    /// subdivision counts (1,1,1); no substitution of the legacy constructor.
    pub fn with_segments_grouped(
        width:f32,height:f32,depth:f32,
        width_segments:usize,height_segments:usize,depth_segments:usize,
    )->Result<BufferGeometryData,AttributeError>{
        let g:BufferGeometry=Self::with_segments(width,height,depth,width_segments,height_segments,depth_segments)?.into();
        let parts=[
            grid_part(0,depth_segments,height_segments)?,
            grid_part(1,depth_segments,height_segments)?,
            grid_part(2,width_segments,depth_segments)?,
            grid_part(3,width_segments,depth_segments)?,
            grid_part(4,width_segments,height_segments)?,
            grid_part(5,width_segments,height_segments)?,
        ];
        grouped_data(g,&parts)
    }
}

// One center per cap triangle followed by the complete ring including its seam.
fn cylinder_grouped_data(
    g:BufferGeometry,pointed_top:bool,pointed_bottom:bool,
    radial_segments:usize,height_segments:usize,open_ended:bool,
)->Result<BufferGeometryData,AttributeError>{
    let stride=radial_segments.checked_add(1).ok_or(AttributeError::Limit)?;
    let rows=height_segments.checked_add(1).ok_or(AttributeError::Limit)?;
    let side_vertices=stride.checked_mul(rows).ok_or(AttributeError::Limit)?;
    let pointed=(pointed_top as usize)+(pointed_bottom as usize);
    let triangles_per_segment=height_segments.checked_mul(2).and_then(|n|n.checked_sub(pointed)).ok_or(AttributeError::InvalidLayout)?;
    let side_indices=radial_segments.checked_mul(triangles_per_segment).and_then(|n|n.checked_mul(3)).ok_or(AttributeError::Limit)?;
    let mut parts=Vec::with_capacity(3);
    parts.push(Part{material_index:0,index_count:side_indices,vertex_count:side_vertices});
    if !open_ended{
        let cap_indices=radial_segments.checked_mul(3).ok_or(AttributeError::Limit)?;
        let cap_vertices=stride.checked_add(radial_segments).ok_or(AttributeError::Limit)?;
        if !pointed_top{parts.push(Part{material_index:1,index_count:cap_indices,vertex_count:cap_vertices});}
        if !pointed_bottom{parts.push(Part{material_index:2,index_count:cap_indices,vertex_count:cap_vertices});}
    }
    grouped_data(g,&parts)
}
impl CylinderGeometry{
    /// Grouped counterpart to with_angles. Angles are radians, with positive
    /// sweep length <= TAU and caller-selected start angle. Material slot 0
    /// is the curved side, slot 1 the top sector and slot 2 the bottom sector.
    /// Missing caps have no group and never shift the remaining slots.
    /// Does not generate radial cut walls on a partial sweep; these are open
    /// boundaries just as in the existing angled primitive. Even a full angle
    /// uses with_angles' extra cap arc endpoint and original vertex/index data.
    #[allow(clippy::too_many_arguments)]
    pub fn with_angles_grouped(
        radius_top:f32,radius_bottom:f32,height:f32,
        radial_segments:usize,height_segments:usize,open_ended:bool,
        theta_start:f32,theta_length:f32,
    )->Result<BufferGeometryData,AttributeError>{
        let g:BufferGeometry=Self::with_angles(radius_top,radius_bottom,height,radial_segments,height_segments,open_ended,theta_start,theta_length)?.into();
        cylinder_grouped_data(g,radius_top==0.0,radius_bottom==0.0,radial_segments,height_segments,open_ended)
    }
}

impl crate::ConeGeometry {
    /// As in r188, the underside keeps the cylinder's material slot 2.
    pub fn try_new_grouped(
        radius: f32, height: f32, radial_segments: usize, height_segments: usize, open_ended: bool,
    ) -> Result<BufferGeometryData, AttributeError> {
        let g = Self::try_new(radius, height, radial_segments, height_segments, open_ended)?;
        cylinder_grouped_data(g.into(), true, false, radial_segments, height_segments, open_ended)
    }
}
