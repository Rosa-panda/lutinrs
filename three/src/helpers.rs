//! Original Rust geometric helper constructors based on r188 src/helpers.
//! Each helper returns ordinary owned line primitives, so it can be reused
//! by authoring tools or a renderer without specialized helper state.
use crate::{Box3,Camera,Color,Group,LineBasicMaterial,LineGeometry,LineSegments,MathError,ObjectError,Plane,Sphere,Vector3};
use std::f32::consts::TAU;

fn segments(points:Vec<Vector3>,indices:Vec<u32>,color:Color)->Result<LineSegments,ObjectError>{
    LineSegments::new(LineGeometry{positions:points,indices},LineBasicMaterial::new(color))
}
fn pair(a:Vector3,b:Vector3,color:Color)->Result<LineSegments,ObjectError>{segments(vec![a,b],vec![0,1],color)}
fn box_edges(min:Vector3,max:Vector3,color:Color)->Result<LineSegments,ObjectError>{
    if !min.is_finite()||!max.is_finite()||min.x>=max.x||min.y>=max.y||min.z>=max.z{return Err(ObjectError::InvalidParameter);}
    let points=vec![
        Vector3::new(min.x,min.y,min.z),Vector3::new(max.x,min.y,min.z),Vector3::new(max.x,max.y,min.z),Vector3::new(min.x,max.y,min.z),
        Vector3::new(min.x,min.y,max.z),Vector3::new(max.x,min.y,max.z),Vector3::new(max.x,max.y,max.z),Vector3::new(min.x,max.y,max.z),
    ];
    segments(points,vec![0,1,1,2,2,3,3,0,4,5,5,6,6,7,7,4,0,4,1,5,2,6,3,7],color)
}
pub struct AxesHelper;
impl AxesHelper{
    /// X red, Y green and Z blue. All axes are individual colored line nodes.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(size:f32)->Result<Group,ObjectError>{
        if !size.is_finite()||size<=0.0{return Err(ObjectError::InvalidParameter);}
        let mut g=Group::new();
        for (axis,color) in [(Vector3::X,Color::linear(1.0,0.0,0.0)),(Vector3::Y,Color::linear(0.0,1.0,0.0)),(Vector3::Z,Color::linear(0.0,0.0,1.0))]{
            g.add(pair(Vector3::ZERO,axis*size,color)?);
        }
        Ok(g)
    }
}
pub struct GridHelper;
impl GridHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(size:f32,divisions:u32,center_color:impl Into<Color>,grid_color:impl Into<Color>)->Result<Group,ObjectError>{
        if !size.is_finite()||size<=0.0||divisions==0||divisions>4096{return Err(ObjectError::InvalidParameter);}
        let mut grid=Vec::new();let mut center=Vec::new();let half=size*0.5;
        for i in 0..=divisions{
            let p=size*i as f32/divisions as f32-half;
            let target=if 2*i==divisions{&mut center}else{&mut grid};
            target.extend([Vector3::new(-half,0.0,p),Vector3::new(half,0.0,p),Vector3::new(p,0.0,-half),Vector3::new(p,0.0,half)]);
        }
        let mut g=Group::new();
        for (points,color) in [(grid,grid_color.into()),(center,center_color.into())]{
            if !points.is_empty(){let indices=(0..points.len() as u32).collect();g.add(segments(points,indices,color)?);}
        }
        Ok(g)
    }
}
pub struct PolarGridHelper;
impl PolarGridHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(radius:f32,sectors:u32,rings:u32,divisions:u32,color1:impl Into<Color>,color2:impl Into<Color>)->Result<Group,ObjectError>{
        if !radius.is_finite()||radius<=0.0||sectors==0||sectors>4096||rings==0||divisions<3||u64::from(rings)*u64::from(divisions)>250000{return Err(ObjectError::InvalidParameter);}
        let colors=[color1.into(),color2.into()];let mut g=Group::new();let mut batches=[Vec::new(),Vec::new()];
        let at=|r:f32,t:f32|Vector3::new(r*t.cos(),0.0,r*t.sin());
        for i in 0..sectors {batches[(i%2)as usize].extend([Vector3::ZERO,at(radius,TAU*i as f32/sectors as f32)]);}
        for r in 1..=rings{let radius=radius*r as f32/rings as f32;for i in 0..divisions{
            batches[(r%2)as usize].extend([at(radius,TAU*i as f32/divisions as f32),at(radius,TAU*((i+1)%divisions)as f32/divisions as f32)]);
        }}
        for (points,color) in batches.into_iter().zip(colors){if !points.is_empty(){let indices=(0..points.len()as u32).collect();g.add(segments(points,indices,color)?);}}
        Ok(g)
    }
}
pub struct Box3Helper;
impl Box3Helper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(bounds:Box3,color:impl Into<Color>)->Result<LineSegments,ObjectError>{box_edges(bounds.min,bounds.max,color.into())}
}
pub struct BoxHelper;
impl BoxHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(points:&[Vector3],color:impl Into<Color>)->Result<LineSegments,ObjectError>{
        if points.is_empty()||points.iter().any(|p|!p.is_finite()){return Err(ObjectError::InvalidParameter);}
        Box3Helper::new(Box3::from_points(points),color)
    }
}
pub struct PlaneHelper;
impl PlaneHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(plane:Plane,size:f32,color:impl Into<Color>)->Result<LineSegments,ObjectError>{
        if !size.is_finite()||size<=0.0{return Err(ObjectError::InvalidParameter);}
        let p=plane.normalized()?;let n=p.normal;let center=n*(-p.constant);
        let u=n.cross(if n.y.abs()<0.9{Vector3::Y}else{Vector3::X}).normalized()*size*0.5;
        let v=n.cross(u).normalized()*size*0.5;
        segments(vec![center-u-v,center+u-v,center+u+v,center-u+v,center,center+n*size*0.5],vec![0,1,1,2,2,3,3,0,4,5],color.into())
    }
}
pub struct SphereHelper;
impl SphereHelper{
    /// Three orthogonal circles. This is an additional Rust helper.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(sphere:Sphere,segments_per_circle:u32,color:impl Into<Color>)->Result<LineSegments,ObjectError>{
        if !sphere.center.is_finite()||!sphere.radius.is_finite()||sphere.radius<=0.0||!(3..=4096).contains(&segments_per_circle){return Err(ObjectError::InvalidParameter);}
        let mut points=Vec::new();let mut indices=Vec::new();
        for (u,v) in [(Vector3::X,Vector3::Y),(Vector3::X,Vector3::Z),(Vector3::Y,Vector3::Z)]{
            let start=points.len()as u32;
            for i in 0..segments_per_circle{
                let(s,c)=(TAU*i as f32/segments_per_circle as f32).sin_cos();
                points.push(sphere.center+(u*c+v*s)*sphere.radius);
                indices.extend([start+i,start+(i+1)%segments_per_circle]);
            }
        }
        segments(points,indices,color.into())
    }
}
pub struct ArrowHelper;
impl ArrowHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(direction:Vector3,origin:Vector3,length:f32,color:impl Into<Color>,head_length:f32,head_width:f32)->Result<Group,ObjectError>{
        let d=direction.normalized();
        if d==Vector3::ZERO||!origin.is_finite()||!length.is_finite()||length<=0.0||!head_length.is_finite()||head_length<=0.0||head_length>length||!head_width.is_finite()||head_width<=0.0{return Err(ObjectError::InvalidParameter);}
        let c=color.into();let tip=origin+d*length;let base=tip-d*head_length;
        let u=d.cross(if d.y.abs()<0.9{Vector3::Y}else{Vector3::X}).normalized()*head_width*0.5;let v=d.cross(u).normalized()*head_width*0.5;
        let mut g=Group::new();if length>head_length{g.add(pair(origin,base,c)?);}
        g.add(segments(vec![tip,base+u,base-u,base+v,base-v],vec![0,1,0,2,0,3,0,4,1,3,3,2,2,4,4,1],c)?);Ok(g)
    }
}
pub struct CameraHelper;
impl CameraHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(camera:&Camera,color:impl Into<Color>)->Result<LineSegments,ObjectError>{
        let world=camera.world_matrix();let inverse=camera.projection_matrix.inverted()?;
        let mut points=Vec::with_capacity(8);
        for z in [if camera.clip_space==crate::ClipSpace::OpenGl{-1.0}else{0.0},1.0]{
            for (x,y) in [(-1.0,-1.0),(1.0,-1.0),(1.0,1.0),(-1.0,1.0)]{
                let p=inverse.transform_point(Vector3::new(x,y,z))?;points.push(world.transform_point(p)?);
            }
        }
        if points.iter().any(|p|!p.is_finite()){return Err(ObjectError::Math(MathError::InvalidParameter));}
        segments(points,vec![0,1,1,2,2,3,3,0,4,5,5,6,6,7,7,4,0,4,1,5,2,6,3,7],color.into())
    }
}

pub struct DirectionalLightHelper;
impl DirectionalLightHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(light:&crate::DirectionalLight,size:f32,color:Option<Color>)->Result<Group,ObjectError>{
        let d=(light.target-light.position).normalized();if d==Vector3::ZERO{return Err(ObjectError::InvalidParameter);}
        let c=color.unwrap_or(light.color);
        ArrowHelper::new(d,light.position,size,c,size*0.25,size*0.15)
    }
}
pub struct PointLightHelper;
impl PointLightHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(light:&crate::PointLight,size:f32,color:Option<Color>)->Result<LineSegments,ObjectError>{
        SphereHelper::new(Sphere::new(light.position,size),16,color.unwrap_or(light.color))
    }
}
pub struct HemisphereLightHelper;
impl HemisphereLightHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(light:&crate::HemisphereLight,size:f32)->Result<Group,ObjectError>{
        let direction=light.position.normalized();
        if direction==Vector3::ZERO||!size.is_finite()||size<=0.0{return Err(ObjectError::InvalidParameter);}
        let mut g=Group::new();g.add(pair(Vector3::ZERO,direction*size,light.color)?);g.add(pair(Vector3::ZERO,direction*(-size),light.ground_color)?);Ok(g)
    }
}
pub struct SpotLightHelper;
impl SpotLightHelper{
    #[allow(clippy::new_ret_no_self)]
    pub fn new(light:&crate::SpotLight,unbounded_display_length:f32,color:Option<Color>)->Result<LineSegments,ObjectError>{
        let d=(light.target-light.position).normalized();let length=if light.distance>0.0{light.distance}else{unbounded_display_length};
        if d==Vector3::ZERO||!length.is_finite()||length<=0.0||!light.angle.is_finite()||light.angle<=0.0||light.angle>=std::f32::consts::FRAC_PI_2{return Err(ObjectError::InvalidParameter);}
        let radius=length*light.angle.tan();let u=d.cross(if d.y.abs()<0.9{Vector3::Y}else{Vector3::X}).normalized();let v=d.cross(u);
        let center=light.position+d*length;let mut points=vec![light.position];let mut indices=Vec::new();
        let steps=32u32;for i in 0..steps{
            let(s,c)=(TAU*i as f32/steps as f32).sin_cos();points.push(center+(u*c+v*s)*radius);
            indices.extend([1+i,1+(i+1)%steps]);if i%8==0{indices.extend([0,i+1]);}
        }
        segments(points,indices,color.unwrap_or(light.color))
    }
}

fn vertex_direction_helper(
    geometry: &crate::BufferGeometryData,
    world: crate::Matrix4,
    size: f32,
    color: Color,
    tangent: bool,
) -> Result<LineSegments, ObjectError> {
    if !size.is_finite() || size <= 0.0 || !color.is_finite() {
        return Err(ObjectError::InvalidParameter);
    }
    let e = world.elements;
    if e.iter().any(|x| !x.is_finite()) ||
        e[3] != 0.0 || e[7] != 0.0 || e[11] != 0.0 || e[15] != 1.0 {
        return Err(ObjectError::InvalidParameter);
    }
    geometry.validate().map_err(|_| ObjectError::InvalidParameter)?;
    let p = geometry.get_attribute("position").ok_or(ObjectError::InvalidReference)?;
    let direction = geometry.get_attribute(if tangent { "tangent" } else { "normal" })
        .ok_or(ObjectError::InvalidReference)?;
    let n = p.count();
    if n > 250_000 { return Err(ObjectError::TooLarge); }
    if n == 0 || p.item_size() != 3 || direction.item_size() != (if tangent { 4 } else { 3 })
        || n != direction.count() {
        return Err(ObjectError::InvalidParameter);
    }
    let normal_matrix = if tangent { None } else { Some(crate::Matrix3::normal_matrix(world)?) };
    let xyz = |a: &crate::AttributeData, i| -> Result<Vector3, ObjectError> {
        let c = |k| a.get_component(i,k).map(|v| v as f32).map_err(|_| ObjectError::InvalidParameter);
        let v = Vector3::new(c(0)?,c(1)?,c(2)?);
        if v.is_finite() { Ok(v) } else { Err(ObjectError::InvalidParameter) }
    };
    let mut points = Vec::with_capacity(n*2);
    let mut indices = Vec::with_capacity(n*2);
    for i in 0..n {
        let origin = world.transform_point(xyz(p,i)?)?;
        let v = xyz(direction,i)?;
        let transformed = if let Some(m) = normal_matrix {
            m.transform_vector(v)
        } else {
            world.transform_direction(v)
        };
        let direction = transformed.normalized();
        let tip = origin + direction*size;
        // Degenerate line edges are not represented by LineGeometry. Reject
        // zero/underflow directions instead of silently dropping a vertex.
        if direction == Vector3::ZERO || !tip.is_finite() || tip == origin {
            return Err(ObjectError::InvalidParameter);
        }
        indices.extend([points.len() as u32,points.len() as u32+1]);
        points.extend([origin,tip]);
    }
    let mut material: crate::MeshStandardMaterial = LineBasicMaterial::new(color).into();
    material.options.tone_mapped = false;
    LineSegments::new(LineGeometry{positions:points,indices},material)
}

/// Snapshot authored vertex normal directions in world coordinates. As in
/// Three.js this visits every vertex attribute tuple, not indices/draw ranges.
pub struct VertexNormalsHelper;
impl VertexNormalsHelper {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(geometry:&crate::BufferGeometryData,world:crate::Matrix4,size:f32,color:impl Into<Color>)
        ->Result<LineSegments,ObjectError> {
        vertex_direction_helper(geometry,world,size,color.into(),false)
    }
    /// Rebuild a previous snapshot transactionally after a model change.
    pub fn update(helper:&mut LineSegments,geometry:&crate::BufferGeometryData,world:crate::Matrix4,size:f32)
        ->Result<(),ObjectError> {
        let next=Self::new(geometry,world,size,helper.material.color)?;
        let crate::LineSegments(next)=next;
        helper.geometry=next.geometry;
        helper.line_distances=next.line_distances;
        Ok(())
    }
}
/// Snapshot authored tangent XYZ directions (handedness W is not a direction).
/// A tangent uses the forward affine linear map, not the normal matrix.
pub struct VertexTangentsHelper;
impl VertexTangentsHelper {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(geometry:&crate::BufferGeometryData,world:crate::Matrix4,size:f32,color:impl Into<Color>)
        ->Result<LineSegments,ObjectError> {
        vertex_direction_helper(geometry,world,size,color.into(),true)
    }
    pub fn update(helper:&mut LineSegments,geometry:&crate::BufferGeometryData,world:crate::Matrix4,size:f32)
        ->Result<(),ObjectError> {
        let next=Self::new(geometry,world,size,helper.material.color)?;
        let crate::LineSegments(next)=next;
        helper.geometry=next.geometry;
        helper.line_distances=next.line_distances;
        Ok(())
    }
}
