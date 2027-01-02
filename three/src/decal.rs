//! Static oriented-box decal projection on ordinary authored triangles.
//! Source comparison: Three.js r188 examples/jsm/geometries/DecalGeometry.js.
//! Independent Sutherland-Hodgman polygon clipping with bounded output.
use crate::{BufferGeometry,Color,Euler,GeometryError,MathError,Matrix3,Matrix4,Mesh,Quaternion,Vector2,Vector3};
use std::{fmt,ops::Deref};
type P=[f64;3];
const MAX_TRIANGLES:usize=1_000_000;
const MAX_OUTPUT_VERTICES:usize=4_000_000;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum DecalError{InvalidParameter,Limit,Precision,Geometry(GeometryError),Math(MathError)}
impl fmt::Display for DecalError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"decal error: {self:?}")}}
impl std::error::Error for DecalError{}
impl From<GeometryError> for DecalError{fn from(v:GeometryError)->Self{Self::Geometry(v)}}
impl From<MathError> for DecalError{fn from(v:MathError)->Self{Self::Math(v)}}
fn p(v:Vector3)->P{[v.x as f64,v.y as f64,v.z as f64]}
fn v3(v:P)->Result<Vector3,DecalError>{
    let out=Vector3::new(v[0]as f32,v[1]as f32,v[2]as f32);
    if !out.is_finite(){return Err(DecalError::Precision);}Ok(out)
}
fn sub(a:P,b:P)->P{std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn transform(m:Matrix4,v:P)->Result<P,DecalError>{
    let e=m.elements.map(f64::from);
    let out=[e[0]*v[0]+e[4]*v[1]+e[8]*v[2]+e[12],e[1]*v[0]+e[5]*v[1]+e[9]*v[2]+e[13],e[2]*v[0]+e[6]*v[1]+e[10]*v[2]+e[14]];
    if out.iter().any(|x|!x.is_finite()){return Err(DecalError::Precision);}Ok(out)
}
fn affine(m:Matrix4)->Result<(),DecalError>{
    let e=m.elements;
    if e.iter().any(|x|!x.is_finite())||e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0{return Err(DecalError::InvalidParameter);}Ok(())
}
#[derive(Clone,Copy)]
struct Vertex{point:P,normal:Option<P>,color:Option<P>}
impl Vertex{
    fn blend(self,b:Self,t:f64)->Result<Self,DecalError>{
        fn interpolate(a:P,b:P,t:f64)->P{std::array::from_fn(|i|a[i]*(1.0-t)+b[i]*t)}
        let opt=|a:Option<P>,b:Option<P>|->Result<Option<P>,DecalError>{
            match (a,b){(Some(a),Some(b))=>Ok(Some(interpolate(a,b,t))),(None,None)=>Ok(None),_=>Err(DecalError::InvalidParameter)}
        };
        Ok(Self{point:interpolate(self.point,b.point,t),normal:opt(self.normal,b.normal)?,color:opt(self.color,b.color)?})
    }
}
fn clip(poly:&[Vertex],axis:usize,sign:f64,extent:f64)->Result<Vec<Vertex>,DecalError>{
    if poly.is_empty(){return Ok(Vec::new());}
    let mut out=Vec::with_capacity(poly.len()+1);let mut a=*poly.last().ok_or(DecalError::InvalidParameter)?;
    let mut da=sign*a.point[axis]-extent;
    for &b in poly{
        let db=sign*b.point[axis]-extent;
        if (da<=0.0)!=(db<=0.0){
            let denom=da-db;if denom==0.0||!denom.is_finite(){return Err(DecalError::Precision);}
            let mut x=a.blend(b,(da/denom).clamp(0.0,1.0))?;x.point[axis]=sign*extent;
            if out.last().is_none_or(|v:&Vertex|v.point!=x.point){out.push(x);}
        }
        if db<=0.0&&out.last().is_none_or(|v:&Vertex|v.point!=b.point){out.push(b);}
        a=b;da=db;
    }
    if out.len()>1&&out[0].point==out[out.len()-1].point{out.pop();}
    if out.len()>12{return Err(DecalError::Limit);}Ok(out)
}
/// Output is a world-space mesh with projector-generated UV coordinates.
/// A nonintersecting box returns None, never an invalid fake triangle mesh.
/// The caller controls material and polygon offset to avoid z-fighting.
#[derive(Clone,Debug,PartialEq)]
pub struct DecalGeometry(BufferGeometry);
impl DecalGeometry{
    /// Root/local mesh transform convenience. For a parented mesh provide
    /// its composed matrix explicitly using with_world_matrix.
    pub fn new(mesh:&Mesh,position:Vector3,orientation:Euler,size:Vector3)->Result<Option<Self>,DecalError>{
        Self::with_world_matrix(&mesh.geometry,mesh.object.local_matrix()?,position,Quaternion::from_euler(orientation),size)
    }
    pub fn with_world_matrix(source:&BufferGeometry,world:Matrix4,position:Vector3,orientation:Quaternion,size:Vector3)->Result<Option<Self>,DecalError>{
        source.validate()?;affine(world)?;
        if !position.is_finite()||!size.is_finite()||size.x<=0.0||size.y<=0.0||size.z<=0.0||orientation.to_array().iter().any(|v|!v.is_finite())||!orientation.dot(orientation).is_finite()||orientation.dot(orientation)==0.0{return Err(DecalError::InvalidParameter);}
        if source.indices.len()/3>MAX_TRIANGLES{return Err(DecalError::Limit);}
        let projector=Matrix4::from_trs(position,orientation.normalized(),Vector3::ONE);affine(projector)?;
        let inverse_rotation=orientation.normalized().conjugated();
        let inverse=Matrix4::rotation(inverse_rotation);affine(inverse)?;
        let normal_matrix=if source.normals.is_empty(){None}else{Some(Matrix3::normal_matrix(world)?)};
        let determinant=world.determinant_affine()?;if !determinant.is_finite()||determinant==0.0{return Err(DecalError::Precision);}let mirrored=determinant<0.0;let half=p(size).map(|v|v*0.5);
        let mut out=BufferGeometry::new();
        for triangle in source.indices.chunks_exact(3){
            let mut poly=Vec::with_capacity(3);let ids=if mirrored{[triangle[0],triangle[2],triangle[1]]}else{[triangle[0],triangle[1],triangle[2]]};
            for id in ids{
                let i=id as usize;
                let world_point=transform(world,p(source.positions[i]))?;let point=transform(inverse,sub(world_point,p(position)))?;
                let normal=if let Some(n)=normal_matrix{let v=n.transform_vector(source.normals[i]).normalized();if v==Vector3::ZERO||!v.is_finite(){return Err(DecalError::Precision);}Some(p(v))}else{None};
                let color=source.colors.get(i).map(|c|[c.r as f64,c.g as f64,c.b as f64]);
                poly.push(Vertex{point,normal,color});
            }
            for (axis,extent) in half.into_iter().enumerate(){for sign in [1.0,-1.0]{poly=clip(&poly,axis,sign,extent)?;if poly.len()<3{break;}}if poly.len()<3{break;}}
            if poly.len()<3{continue;}
            for j in 1..poly.len()-1{
                let vertices=[poly[0],poly[j],poly[j+1]];
                let a=transform(projector,vertices[0].point)?;let b=transform(projector,vertices[1].point)?;let c=transform(projector,vertices[2].point)?;
                let world_positions=[v3(a)?,v3(b)?,v3(c)?];
                // Skip zero-area clipping fragments, including ones that
                // collapse when represented by native f32 positions.
                let area=cross(sub(p(world_positions[1]),p(world_positions[0])),sub(p(world_positions[2]),p(world_positions[0])));
                if dot(area,area)==0.0{continue;}
                if out.positions.len().checked_add(3).filter(|&n|n<=MAX_OUTPUT_VERTICES).is_none(){return Err(DecalError::Limit);}
                for (vertex,point) in vertices.into_iter().zip(world_positions){
                    out.indices.push(out.positions.len()as u32);out.positions.push(point);
                    out.uvs.push(Vector2::new((0.5+vertex.point[0]/size.x as f64).clamp(0.0,1.0)as f32,(0.5+vertex.point[1]/size.y as f64).clamp(0.0,1.0)as f32));
                    if let Some(normal)=vertex.normal{let n=v3(normal)?.normalized();if n==Vector3::ZERO{return Err(DecalError::Precision);}out.normals.push(n);}
                    if let Some(c)=vertex.color{let v=v3(c)?;out.colors.push(Color::linear(v.x,v.y,v.z));}
                }
            }
        }
        if out.indices.is_empty(){return Ok(None);}
        out.validate()?;Ok(Some(Self(out)))
    }
    pub fn into_geometry(self)->BufferGeometry{self.0}
}
impl Deref for DecalGeometry{type Target=BufferGeometry;fn deref(&self)->&Self::Target{&self.0}}
impl From<DecalGeometry> for BufferGeometry{fn from(v:DecalGeometry)->Self{v.0}}
