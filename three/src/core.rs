//! Scene graph fundamentals and mesh ray queries.
use crate::{Box3,CameraNode,MathError,Matrix3,Matrix4,Node,Ray,Scene,Triangle,Vector2,Vector3,BufferGeometry,GeometryError};
use std::{error::Error,fmt};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Layers{pub mask:u32}
impl Default for Layers{fn default()->Self{Self{mask:1}}}
impl Layers{
    pub const fn new()->Self{Self{mask:1}}
    pub fn set(&mut self,channel:u8)->Result<(),MathError>{self.mask=1u32.checked_shl(u32::from(channel)).ok_or(MathError::InvalidParameter)?;Ok(())}
    pub fn enable(&mut self,channel:u8)->Result<(),MathError>{self.mask|=1u32.checked_shl(u32::from(channel)).ok_or(MathError::InvalidParameter)?;Ok(())}
    pub fn disable(&mut self,channel:u8)->Result<(),MathError>{self.mask&=!(1u32.checked_shl(u32::from(channel)).ok_or(MathError::InvalidParameter)?);Ok(())}
    pub fn toggle(&mut self,channel:u8)->Result<(),MathError>{self.mask^=1u32.checked_shl(u32::from(channel)).ok_or(MathError::InvalidParameter)?;Ok(())}
    pub fn enable_all(&mut self){self.mask=u32::MAX;}
    pub fn disable_all(&mut self){self.mask=0;}
    pub const fn test(self,other:Self)->bool{self.mask&other.mask!=0}
    pub fn is_enabled(self,channel:u8)->bool{1u32.checked_shl(u32::from(channel)).is_some_and(|bit|self.mask&bit!=0)}
}

/// Stable for the current scene structure; editing siblings changes index paths.
/// This deliberately avoids global shared mutable node IDs.
#[derive(Clone,Debug,Default,PartialEq,Eq,PartialOrd,Ord,Hash)]
pub struct NodePath(pub Vec<usize>);
impl Scene{
    pub fn node_at(&self,path:&NodePath)->Option<&Node>{
        let (first,rest)=path.0.split_first()?;let mut n=self.children.get(*first)?;
        for &index in rest{n=n.children().get(index)?;}Some(n)
    }
    pub fn node_at_mut(&mut self,path:&NodePath)->Option<&mut Node>{
        let (first,rest)=path.0.split_first()?;let mut n=self.children.get_mut(*first)?;
        for &index in rest{n=n.children_mut()?.get_mut(index)?;}Some(n)
    }
    pub fn world_matrix_at(&self,path:&NodePath)->Result<Matrix4,MathError>{
        let (first,rest)=path.0.split_first().ok_or(MathError::InvalidParameter)?;
        let mut n=self.children.get(*first).ok_or(MathError::InvalidParameter)?;
        let mut m=n.object().local_matrix()?;
        for &index in rest{
            n=n.children().get(index).ok_or(MathError::InvalidParameter)?;m.multiply(n.object().local_matrix()?);
        }
        Ok(m)
    }
    pub fn traverse(&self,mut visit:impl FnMut(&Node,&NodePath)){
        fn one(n:&Node,path:&mut NodePath,visit:&mut impl FnMut(&Node,&NodePath)){
            visit(n,path);
            if path.0.len()>=128{return;}
            for (i,c) in n.children().iter().enumerate(){path.0.push(i);one(c,path,visit);let _=path.0.pop();}
        }
        for (i,n) in self.children.iter().enumerate(){one(n,&mut NodePath(vec![i]),&mut visit);}
    }
    pub fn traverse_visible(&self,mut visit:impl FnMut(&Node,&NodePath)){
        fn one(n:&Node,path:&mut NodePath,visit:&mut impl FnMut(&Node,&NodePath)){
            if !n.object().visible{return;}visit(n,path);
            if path.0.len()>=128{return;}
            if let Node::Group(g)=n{for (i,c) in g.children.iter().enumerate(){path.0.push(i);one(c,path,visit);let _=path.0.pop();}}
        }
        for (i,n) in self.children.iter().enumerate(){one(n,&mut NodePath(vec![i]),&mut visit);}
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct Intersection{
    pub distance_to_ray:Option<f32>,
    pub distance:f32,pub point:Vector3,pub normal:Vector3,pub uv:Option<Vector2>,
    pub face_index:usize,pub object_name:String,pub path:NodePath,pub instance_id:Option<usize>,
}
#[derive(Clone,Debug,PartialEq)]
pub enum RaycastError{
    InvalidRay, TooLarge, Geometry(GeometryError), Math(MathError), UnsupportedFeature(&'static str),
}
impl From<GeometryError> for RaycastError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<MathError> for RaycastError{fn from(e:MathError)->Self{Self::Math(e)}}
impl fmt::Display for RaycastError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"raycast failed: {self:?}")}}
impl Error for RaycastError{}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Raycaster{
    pub ray:Ray,pub near:f32,pub far:f32,pub layers:Layers,
    /// Three's ray queries are independent from visibility; opt into visible-only.
    pub visible_only:bool,
    pub line_threshold:f32,
    pub point_threshold:f32,
}
impl Default for Raycaster{fn default()->Self{Self::new(Vector3::ZERO,Vector3::Z*(-1.0),0.0,f32::INFINITY)}}
impl Raycaster{
    pub fn new(origin:Vector3,direction:Vector3,near:f32,far:f32)->Self{Self{ray:Ray::new(origin,direction),near,far,layers:Layers::default(),visible_only:false,line_threshold:1.0,point_threshold:1.0}}
    pub fn set(&mut self,origin:Vector3,direction:Vector3){self.ray=Ray::new(origin,direction);}
    #[doc(alias="setFromCamera")]
    pub fn set_from_camera(&mut self,ndc:Vector2,camera:&CameraNode)->Result<(),MathError>{self.ray=camera.ray_from_ndc(ndc)?;Ok(())}
    /// Triangle-level queries through nested transforms, using local AABB
    /// broad phase. Results sort by distance; no skin/line/point raycasting yet.
    pub fn intersect_scene(&self,scene:&Scene)->Result<Vec<Intersection>,RaycastError>{
        if !self.ray.origin.is_finite()||!self.ray.direction.is_finite()||self.ray.direction==Vector3::ZERO||!self.near.is_finite()||self.near<0.0||self.far.is_nan()||self.far<self.near{return Err(RaycastError::InvalidRay);}
        let mut q=Query{caster:self,hits:Vec::new(),triangles:0};
        for (i,node) in scene.children.iter().enumerate(){q.visit(node,Matrix4::new(),&mut NodePath(vec![i]))?;}
        q.hits.sort_by(|a,b|a.distance.total_cmp(&b.distance).then(a.path.cmp(&b.path)).then(a.instance_id.cmp(&b.instance_id)).then(a.face_index.cmp(&b.face_index)));
        Ok(q.hits)
    }
}
struct Query<'a>{caster:&'a Raycaster,hits:Vec<Intersection>,triangles:usize}
impl Query<'_>{
    fn visit(&mut self,node:&Node,parent:Matrix4,path:&mut NodePath)->Result<(),RaycastError>{
        if path.0.len()>128{return Err(RaycastError::TooLarge);}
        let o=node.object();if self.caster.visible_only&&!o.visible{return Ok(());}
        let world=parent.multiplied(o.local_matrix()?);
        match node{
            Node::Group(g)=>{for(i,c)in g.children.iter().enumerate(){path.0.push(i);self.visit(c,world,path)?;let _=path.0.pop();}},
            Node::Mesh(m) if self.caster.layers.test(o.layers)=>self.mesh(&m.geometry,m.material.double_sided,world,&m.name,path,None)?,
            Node::Instanced(m) if self.caster.layers.test(o.layers)=>{
                for (i,instance) in m.instances.iter().enumerate(){if self.caster.visible_only&&!instance.visible{continue;}self.mesh(&m.geometry,m.material.double_sided,world.multiplied(instance.local_matrix()?),&m.name,path,Some(i))?;}
            }
            Node::Additional(extra)=>match extra.as_ref(){
                crate::AdditionalObject::Lod(lod)=>{
                    let index=if lod.auto_update{let p=world.transform_point(Vector3::ZERO)?;lod.levels.partition_point(|l|self.caster.ray.origin.distance_to(p)>=l.distance).saturating_sub(1)}else{lod.current_level};
                    if let Some(c)=lod.children.get(index){path.0.push(index);self.visit(c,world,path)?;let _=path.0.pop();}
                }
                crate::AdditionalObject::Clipping(group)=>{
                    let before=self.hits.len();
                    for (i,c) in group.children.iter().enumerate(){path.0.push(i);self.visit(c,world,path)?;let _=path.0.pop();}
                    if group.enabled&&!group.clipping_planes.is_empty(){
                        let inv=world.inverted()?;let mut j=before;
                        while j<self.hits.len(){if group.contains_point(inv.transform_point(self.hits[j].point)?){j+=1;}else{self.hits.swap_remove(j);}}
                    }
                }
                crate::AdditionalObject::Batched(batch) if self.caster.layers.test(o.layers)=>{
                    for (i,instance) in batch.instances.iter().enumerate(){if let Some(instance)=instance{
                        if self.caster.visible_only&&!instance.object.visible{continue;}
                        let g=batch.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(RaycastError::InvalidRay)?;
                        self.mesh(g,batch.material.double_sided,world.multiplied(instance.object.local_matrix()?),&batch.name,path,Some(i))?;
                    }}
                }
                crate::AdditionalObject::Line(line)|crate::AdditionalObject::LineLoop(line)|crate::AdditionalObject::LineSegments(line) if self.caster.layers.test(o.layers)=>self.line(line,world,path)?,
                crate::AdditionalObject::Points(points) if self.caster.layers.test(o.layers)=>self.points(points,world,path)?,
                crate::AdditionalObject::Sprite(_) if self.caster.layers.test(o.layers)=>return Err(RaycastError::UnsupportedFeature("sprite raycast requires camera-facing plane")),
                _=>{}
            }
            _=>{}
        }
        Ok(())
    }
    fn add_primitive_hit(&mut self,p:Vector3,t:f32,d:f32,name:&str,path:&NodePath,index:usize)->Result<(),RaycastError>{
        if t<self.caster.near||t>self.caster.far{return Ok(());}
        if self.hits.len()>=1_000_000{return Err(RaycastError::TooLarge);}
        self.hits.push(Intersection{distance_to_ray:Some(d),distance:t,point:p,normal:Vector3::ZERO,uv:None,face_index:index,object_name:name.to_owned(),path:path.clone(),instance_id:None});Ok(())
    }
    fn points(&mut self,points:&crate::Points,world:Matrix4,path:&NodePath)->Result<(),RaycastError>{
        points.geometry.validate().map_err(|_|RaycastError::InvalidRay)?;
        let threshold=self.caster.point_threshold;if !threshold.is_finite()||threshold<0.0{return Err(RaycastError::InvalidRay);}
        self.triangles=self.triangles.checked_add(points.geometry.positions.len()).filter(|&n|n<=2_000_000).ok_or(RaycastError::TooLarge)?;
        for (i,&p) in points.geometry.positions.iter().enumerate(){
            let p=world.transform_point(p)?;let t=(p-self.caster.ray.origin).dot(self.caster.ray.direction).max(0.0);
            let d=p.distance_to(self.caster.ray.at(t));if d<=threshold{self.add_primitive_hit(p,t,d,&points.name,path,i)?;}
        }Ok(())
    }
    fn line(&mut self,line:&crate::LineObject,world:Matrix4,path:&NodePath)->Result<(),RaycastError>{
        line.geometry.validate()?;let threshold=self.caster.line_threshold;if !threshold.is_finite()||threshold<0.0{return Err(RaycastError::InvalidRay);}
        self.triangles=self.triangles.checked_add(line.geometry.segment_count()).filter(|&n|n<=2_000_000).ok_or(RaycastError::TooLarge)?;
        let ray=self.caster.ray;
        for (i,&[a,b]) in line.geometry.indices.as_chunks::<2>().0.iter().enumerate(){
            let a=world.transform_point(line.geometry.positions[a as usize])?;let b=world.transform_point(line.geometry.positions[b as usize])?;
            let v=b-a;let w=ray.origin-a;let c=v.dot(v);if c==0.0{continue;}
            let bv=ray.direction.dot(v);let d=ray.direction.dot(w);let e=v.dot(w);
            let denom=c-bv*bv;
            let mut candidates=[0.0,1.0,(e/c).clamp(0.0,1.0),0.0];
            if denom>1e-12{candidates[3]=((e-bv*d)/denom).clamp(0.0,1.0);}
            let mut best=(f32::INFINITY,0.0,a);
            for u in candidates{let p=a+v*u;let t=(p-ray.origin).dot(ray.direction).max(0.0);let distance=p.distance_to(ray.at(t));if distance<best.0{best=(distance,t,p);}}
            if best.0<=threshold{self.add_primitive_hit(best.2,best.1,best.0,&line.name,path,i)?;}
        }Ok(())
    }
    fn mesh(&mut self,g:&BufferGeometry,double_sided:bool,world:Matrix4,name:&str,path:&NodePath,instance_id:Option<usize>)->Result<(),RaycastError>{
        g.validate()?;
        let count=g.indices.len()/3;self.triangles=self.triangles.checked_add(count).ok_or(RaycastError::TooLarge)?;
        if self.triangles>2_000_000{return Err(RaycastError::TooLarge);}
        let inv=world.inverted()?;
        let ray=Ray::new(inv.transform_point(self.caster.ray.origin)?,inv.transform_direction(self.caster.ray.direction));
        if let Some(b)=g.compute_bounding_box(){if ray.intersect_box(Box3::new(b.min,b.max)).is_none(){return Ok(());}}
        let normal_matrix=Matrix3::normal_matrix(world)?;
        for (face,&tri) in g.indices.as_chunks::<3>().0.iter().enumerate(){
            let [a,b,c]=tri.map(|i|i as usize);
            let triangle=Triangle::new(g.positions[a],g.positions[b],g.positions[c]);
            if let Some(hit)=ray.intersect_triangle(triangle,!double_sided){
                let point=world.transform_point(hit)?;let distance=point.distance_to(self.caster.ray.origin);
                if distance<self.caster.near||distance>self.caster.far{continue;}
                let Some(bary)=triangle.barycentric(hit)else{continue;};
                let n=if g.normals.is_empty(){triangle.normal()}else{(g.normals[a]*bary.x+g.normals[b]*bary.y+g.normals[c]*bary.z).normalized()};
                let normal=normal_matrix.transform_vector(n).normalized();
                let uv=(!g.uvs.is_empty()).then(||Vector2::new(g.uvs[a].x*bary.x+g.uvs[b].x*bary.y+g.uvs[c].x*bary.z,g.uvs[a].y*bary.x+g.uvs[b].y*bary.y+g.uvs[c].y*bary.z));
                if self.hits.len()>=1_000_000{return Err(RaycastError::TooLarge);}
                self.hits.push(Intersection{distance_to_ray:None,distance,point,normal,uv,face_index:face,object_name:name.to_owned(),path:path.clone(),instance_id});
            }
        }
        Ok(())
    }
}
