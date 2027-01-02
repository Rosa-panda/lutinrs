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
            for (i,c) in n.children().iter().enumerate(){path.0.push(i);one(c,path,visit);let _=path.0.pop();}
        }
        for (i,n) in self.children.iter().enumerate(){one(n,&mut NodePath(vec![i]),&mut visit);}
    }
}
impl Scene{
    fn children_for_edit(&mut self,parent:&NodePath)->Result<&mut Vec<Node>,MathError>{
        if parent.0.is_empty(){return Ok(&mut self.children);}
        match self.node_at_mut(parent).ok_or(MathError::InvalidParameter)?{
            Node::Group(g)=>Ok(&mut g.children),
            Node::Additional(a)=>match a.as_mut(){crate::AdditionalObject::Clipping(g)=>Ok(&mut g.children),_=>Err(MathError::UnsupportedFeature("structured child editing; use object-specific API"))},
            _=>Err(MathError::InvalidParameter),
        }
    }
    fn check_edit_parent(&self,parent:&NodePath)->Result<(),MathError>{
        if parent.0.is_empty(){return Ok(());}
        match self.node_at(parent).ok_or(MathError::InvalidParameter)?{
            Node::Group(_)=>Ok(()),Node::Additional(a) if matches!(a.as_ref(),crate::AdditionalObject::Clipping(_))=>Ok(()),
            _=>Err(MathError::UnsupportedFeature("structured child editing; use object-specific API")),
        }
    }
    pub fn find_path(&self,name:&str)->Option<NodePath>{self.find_path_by(|node|node.object().name==name)}
    pub fn find_path_by(&self,mut predicate:impl FnMut(&Node)->bool)->Option<NodePath>{
        fn one(node:&Node,path:&mut NodePath,predicate:&mut impl FnMut(&Node)->bool)->bool{
            if predicate(node){return true;}if path.0.len()>=128{return false;}
            for (i,child) in node.children().iter().enumerate(){
                path.0.push(i);if one(child,path,predicate){return true;}let _=path.0.pop();
            }false
        }
        let mut path=NodePath(Vec::new());
        for(i,node)in self.children.iter().enumerate(){path.0.push(i);if one(node,&mut path,&mut predicate){return Some(path);}let _=path.0.pop();}
        None
    }
    pub fn find_paths_by(&self,mut predicate:impl FnMut(&Node)->bool)->Vec<NodePath>{
        let mut found=Vec::new();self.traverse(|node,path|{if predicate(node){found.push(path.clone());}});found
    }
    /// Visit immediate parent first, then its ancestors; report invalid path.
    pub fn traverse_ancestors(&self,path:&NodePath,mut visit:impl FnMut(&Node,&NodePath))->Result<(),MathError>{
        if self.node_at(path).is_none(){return Err(MathError::InvalidParameter);}
        let mut p=path.clone();while p.0.len()>1{p.0.pop();let node=self.node_at(&p).ok_or(MathError::InvalidParameter)?;visit(node,&p);}Ok(())
    }
    pub fn clear_children(&mut self,parent:&NodePath)->Result<Vec<Node>,MathError>{
        Ok(std::mem::take(self.children_for_edit(parent)?))
    }
    pub fn intersects_frustum_at(&self,path:&NodePath,frustum:crate::Frustum,precise:bool)->Result<bool,MathError>{
        Ok(frustum.intersects_box(self.bounding_box_at(path,precise,false)?))
    }
    /// Rotate a node about its world-space origin under an arbitrary affine
    /// parent. Preserve shear exactly in native manual matrix mode.
    pub fn rotate_on_world_axis_at(&mut self,path:&NodePath,axis:Vector3,angle:f32)->Result<(),MathError>{
        let (_,parent)=path.0.split_last().ok_or(MathError::InvalidParameter)?;
        let parent_matrix=if parent.is_empty(){Matrix4::new()}else{self.world_matrix_at(&NodePath(parent.to_vec()))?};
        let world=self.world_matrix_at(path)?;let origin=world.transform_point(Vector3::ZERO)?;
        let rotation=Matrix4::rotation(crate::Quaternion::from_axis_angle(axis,angle)?);
        let around=Matrix4::translation(origin).multiplied(rotation).multiplied(Matrix4::translation(origin*(-1.0)));
        let mut local=parent_matrix.inverted()?.multiplied(around.multiplied(world));let e=&mut local.elements;
        if e.iter().any(|v|!v.is_finite())||e[3].abs()>1e-5||e[7].abs()>1e-5||e[11].abs()>1e-5||(e[15]-1.0).abs()>1e-5{return Err(MathError::InvalidParameter);}
        e[3]=0.0;e[7]=0.0;e[11]=0.0;e[15]=1.0;
        let node=self.node_at_mut(path).ok_or(MathError::InvalidParameter)?.object_mut();
        if let Ok((p,q,s))=local.decompose(){node.position=node.authored_position_from_matrix(local,p).unwrap_or(p);node.rotation=crate::Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);node.scale=s;}
        node.matrix=local;node.matrix_auto_update=false;Ok(())
    }
    pub fn local_to_world(&self,path:&NodePath,p:Vector3)->Result<Vector3,MathError>{self.world_matrix_at(path)?.transform_point(p)}
    pub fn world_to_local(&self,path:&NodePath,p:Vector3)->Result<Vector3,MathError>{self.world_matrix_at(path)?.inverted()?.transform_point(p)}
    pub fn world_position(&self,path:&NodePath)->Result<Vector3,MathError>{self.local_to_world(path,Vector3::ZERO)}
    pub fn world_quaternion(&self,path:&NodePath)->Result<crate::Quaternion,MathError>{let(_,q,_)=self.world_matrix_at(path)?.decompose()?;Ok(q)}
    pub fn world_scale(&self,path:&NodePath)->Result<Vector3,MathError>{let(_,_,s)=self.world_matrix_at(path)?.decompose()?;Ok(s)}
    /// +Z for ordinary objects; -Z for the camera subclass.
    pub fn world_direction(&self,path:&NodePath)->Result<Vector3,MathError>{
        let node=self.node_at(path).ok_or(MathError::InvalidParameter)?;
        let forward=if matches!(node,Node::Camera(_)){Vector3::Z*(-1.0)}else{Vector3::Z};
        Ok(self.world_matrix_at(path)?.transform_direction(forward).normalized())
    }
    /// Remove an ordinary group/scene child via its current path. LOD levels
    /// require their own object-specific mutation to maintain paired metadata.
    pub fn detach(&mut self,path:&NodePath)->Result<Node,MathError>{
        let (&index,parent)=path.0.split_last().ok_or(MathError::InvalidParameter)?;
        let children=self.children_for_edit(&NodePath(parent.to_vec()))?;
        if index>=children.len(){return Err(MathError::InvalidParameter);}Ok(children.remove(index))
    }
    pub fn insert_child(&mut self,parent:&NodePath,node:impl Into<Node>)->Result<NodePath,MathError>{
        if parent.0.len()>=128{return Err(MathError::InvalidParameter);}
        let children=self.children_for_edit(parent)?;let index=children.len();children.push(node.into());
        let mut path=parent.clone();path.0.push(index);Ok(path)
    }
    /// Ownership-preserving reparent operation. Preserve the pre-edit world
    /// affine matrix even for non-TRS combinations (manual matrix mode). Paths
    /// are index based, thus returned new path replaces the old source path.
    pub fn attach_preserving_world(&mut self,source:&NodePath,destination_parent:&NodePath)->Result<NodePath,MathError>{
        if source.0.is_empty()||destination_parent.0.starts_with(&source.0)||destination_parent.0.len()>=128{return Err(MathError::InvalidParameter);}
        let (&index,parent)=source.0.split_last().ok_or(MathError::InvalidParameter)?;
        let parent=NodePath(parent.to_vec());self.check_edit_parent(&parent)?;self.check_edit_parent(destination_parent)?;
        let source_world=self.world_matrix_at(source)?;
        let destination_world=if destination_parent.0.is_empty(){Matrix4::new()}else{self.world_matrix_at(destination_parent)?};
        let local=destination_world.inverted()?.multiplied(source_world);let e=local.elements;
        if !e.into_iter().all(f32::is_finite)||e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{return Err(MathError::InvalidParameter);}
        // Removing source shifts a destination sibling or one of its ancestors.
        let mut destination=destination_parent.clone();
        if destination.0.starts_with(&parent.0)&&destination.0.get(parent.0.len()).is_some_and(|&i|i>index){destination.0[parent.0.len()]-=1;}
        let mut node=self.detach(source)?;
        let obj=node.object_mut();obj.matrix=local;obj.matrix_auto_update=false;
        if let Ok((p,q,s))=local.decompose(){obj.position=obj.authored_position_from_matrix(local,p).unwrap_or(p);obj.rotation=crate::Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);obj.scale=s;}
        self.insert_child(&destination,node)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct Intersection{
    pub distance_to_ray:Option<f32>,
    pub distance:f32,pub point:Vector3,pub normal:Vector3,pub uv:Option<Vector2>,pub uv1:Option<Vector2>,
    pub face_index:usize,pub object_name:String,pub path:NodePath,pub instance_id:Option<usize>,pub primitive_id:Option<usize>,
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
pub struct RayCameraFrame{pub world:Matrix4,pub view:Matrix4,pub perspective:bool}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Raycaster{
    pub ray:Ray,pub near:f32,pub far:f32,pub layers:Layers,
    /// Three's ray queries are independent from visibility; opt into visible-only.
    pub visible_only:bool,
    pub line_threshold:f32,
    pub point_threshold:f32,
    pub camera_frame:Option<RayCameraFrame>,
}
impl Default for Raycaster{fn default()->Self{Self::new(Vector3::ZERO,Vector3::Z*(-1.0),0.0,f32::INFINITY)}}
impl Raycaster{
    pub fn new(origin:Vector3,direction:Vector3,near:f32,far:f32)->Self{Self{ray:Ray::new(origin,direction),near,far,layers:Layers::default(),visible_only:false,line_threshold:1.0,point_threshold:1.0,camera_frame:None}}
    pub fn set(&mut self,origin:Vector3,direction:Vector3){self.ray=Ray::new(origin,direction);self.camera_frame=None;}
    #[doc(alias="setFromCamera")]
    pub fn set_from_camera(&mut self,ndc:Vector2,camera:&CameraNode)->Result<(),MathError>{
        let ray=camera.ray_from_ndc(ndc)?;let world=camera.camera().world_matrix();let view=camera.camera().view_matrix()?;
        self.ray=ray;self.camera_frame=Some(RayCameraFrame{world,view,perspective:matches!(camera,CameraNode::Perspective(_))});Ok(())
    }
    /// Set a camera ray from a nested camera in the owned Scene.
    pub fn set_from_scene_camera(&mut self,ndc:Vector2,scene:&Scene,path:&NodePath)->Result<(),MathError>{
        let node=scene.node_at(path).ok_or(MathError::InvalidParameter)?;
        let Node::Camera(camera)=node else{return Err(MathError::InvalidParameter);};
        let world=scene.world_matrix_at(path)?;let view=world.inverted()?;
        let ray=camera.ray_from_ndc_with_world(ndc,world)?;
        self.ray=ray;self.camera_frame=Some(RayCameraFrame{world,view,perspective:matches!(camera.as_ref(),CameraNode::Perspective(_))});Ok(())
    }
    /// Triangle/line/point/camera-sprite queries through owned transforms.
    pub fn intersect_scene(&self,scene:&Scene)->Result<Vec<Intersection>,RaycastError>{self.intersect_objects(&scene.children,true)}
    pub fn intersect_object(&self,node:&Node,recursive:bool)->Result<Vec<Intersection>,RaycastError>{self.intersect_objects(std::slice::from_ref(node),recursive)}
    fn validate_ray(&self)->Result<(),RaycastError>{
        if !self.ray.origin.is_finite()||!self.ray.direction.is_finite()||self.ray.direction==Vector3::ZERO||(self.ray.direction.length()-1.0).abs()>1e-4||!self.near.is_finite()||self.near<0.0||self.far.is_nan()||self.far<self.near{return Err(RaycastError::InvalidRay);}Ok(())
    }
    pub fn intersect_objects(&self,nodes:&[Node],recursive:bool)->Result<Vec<Intersection>,RaycastError>{
        self.validate_ray()?;
        let mut q=Query{caster:self,hits:Vec::new(),triangles:0,mesh_checks:0,geometry_work:0,recursive};
        for(i,node)in nodes.iter().enumerate(){q.visit(node,Matrix4::new(),&mut NodePath(vec![i]))?;}
        Ok(q.into_sorted_hits())
    }
    /// Query a native typed instanced mesh directly, without expanding its
    /// owned group or cloning the shared attribute arrays. Parent matrix is
    /// the caller's full transform above the batch object. Zero-weight poses
    /// reuse one prepared index/bounds view; nonzero morphs are baked one at
    /// a time under the geometry work budget.
    pub fn intersect_typed_instanced(&self,mesh:&crate::TypedInstancedMesh,parent:Matrix4)->Result<Vec<Intersection>,RaycastError>{
        self.validate_ray()?;
        if mesh.instances.len()>100_000||mesh.materials.is_empty()||mesh.materials.len()>4096{return Err(RaycastError::TooLarge);}
        if self.visible_only&&!mesh.visible||!self.layers.test(mesh.layers){return Ok(Vec::new());}
        let world=parent.multiplied(mesh.object.local_matrix()?);
        let mut q=Query{caster:self,hits:Vec::new(),triangles:0,mesh_checks:0,geometry_work:0,recursive:false};
        q.typed_instanced_mesh(mesh,world,&NodePath(vec![0]))?;
        Ok(q.into_sorted_hits())
    }
}
struct TypedRayGeometry<'a>{data:&'a crate::BufferGeometryData,indices:std::borrow::Cow<'a,[u32]>,lo:usize,hi:usize,bounds:Box3}
struct Query<'a>{caster:&'a Raycaster,hits:Vec<Intersection>,triangles:usize,mesh_checks:usize,geometry_work:usize,recursive:bool}
impl Query<'_>{
    fn into_sorted_hits(mut self)->Vec<Intersection>{
        self.hits.sort_by(|a,b|a.distance.total_cmp(&b.distance).then(a.path.cmp(&b.path)).then(a.instance_id.cmp(&b.instance_id)).then(a.primitive_id.cmp(&b.primitive_id)).then(a.face_index.cmp(&b.face_index)));self.hits
    }
    fn visit(&mut self,node:&Node,parent:Matrix4,path:&mut NodePath)->Result<(),RaycastError>{
        if path.0.len()>128{return Err(RaycastError::TooLarge);}
        let o=node.object();if self.caster.visible_only&&!o.visible{return Ok(());}
        let world=parent.multiplied(o.local_matrix()?);
        match node{
            Node::Group(g) if self.recursive=>{for(i,c)in g.children.iter().enumerate(){path.0.push(i);self.visit(c,world,path)?;let _=path.0.pop();}},
            Node::Mesh(m) if self.caster.layers.test(o.layers)=>self.mesh(&m.geometry,&m.material,world,&m.name,path,None)?,
            Node::Instanced(m) if self.caster.layers.test(o.layers)=>{
                if m.instances.len()>100_000{return Err(RaycastError::TooLarge);}
                let mut bounds=None;
                for (i,instance) in m.instances.iter().enumerate(){
                    if self.caster.visible_only&&!instance.visible{continue;}
                    let bounds=if let Some(b)=bounds{b}else{let b=self.prepare_mesh(&m.geometry)?;bounds=Some(b);b};
                    self.mesh_with_bounds(&m.geometry,&m.material,bounds,world.multiplied(instance.local_matrix()?),&m.name,path,Some(i))?;
                }
            }
            Node::Additional(extra)=>match extra.as_ref(){
                crate::AdditionalObject::TypedMesh(m) if self.caster.layers.test(o.layers)=>{
                    self.typed_mesh(m,world,path)?;
                }
                crate::AdditionalObject::TypedInstanced(m) if self.caster.layers.test(o.layers)=>self.typed_instanced_mesh(m,world,path)?,
                crate::AdditionalObject::MultiMesh(m) if self.caster.layers.test(o.layers)=>{
                    for (i,p) in m.primitives.iter().enumerate(){let start=self.hits.len();self.mesh(&p.geometry,&p.material,world,&m.name,path,None)?;for hit in &mut self.hits[start..]{hit.primitive_id=Some(i);}}
                }
                crate::AdditionalObject::Lod(lod)=>{
                    if lod.levels.is_empty()&&lod.children.is_empty(){return Ok(());}
                    let p=world.transform_point(Vector3::ZERO)?;
                    let (index,_)=lod.selection_for_distance(self.caster.ray.origin.distance_to(p)).map_err(|_|RaycastError::InvalidRay)?;
                    if let Some(c)=lod.children.get(index){path.0.push(index);self.visit(c,world,path)?;let _=path.0.pop();}
                }
                crate::AdditionalObject::Clipping(group) if self.recursive=>{
                    let before=self.hits.len();
                    for (i,c) in group.children.iter().enumerate(){path.0.push(i);self.visit(c,world,path)?;let _=path.0.pop();}
                    if group.enabled&&!group.clipping_planes.is_empty(){
                        let inv=world.inverted()?;let mut j=before;
                        while j<self.hits.len(){if group.contains_point(inv.transform_point(self.hits[j].point)?){j+=1;}else{self.hits.swap_remove(j);}}
                    }
                }
                crate::AdditionalObject::Batched(batch) if self.caster.layers.test(o.layers)=>{
                    if batch.instances.len()>100_000||batch.geometries.len()>100_000{return Err(RaycastError::TooLarge);}
                    let mut cached=vec![None;batch.geometries.len()];
                    for (i,instance) in batch.instances.iter().enumerate(){if let Some(instance)=instance{
                        if self.caster.visible_only&&!instance.object.visible{continue;}
                        let g=batch.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(RaycastError::InvalidRay)?;
                        let bounds=if let Some(b)=cached[instance.geometry_id]{b}else{let b=self.prepare_mesh(g)?;cached[instance.geometry_id]=Some(b);b};
                        self.mesh_with_bounds(g,&batch.material,bounds,world.multiplied(instance.object.local_matrix()?),&batch.name,path,Some(i))?;
                    }}
                }
                crate::AdditionalObject::Line(line)|crate::AdditionalObject::LineLoop(line)|crate::AdditionalObject::LineSegments(line) if self.caster.layers.test(o.layers)=>self.line(line,world,path)?,
                crate::AdditionalObject::Points(points) if self.caster.layers.test(o.layers)=>self.points(points,world,path)?,
                crate::AdditionalObject::Sprite(sprite) if self.caster.layers.test(o.layers)=>self.sprite(sprite,world,path)?,
                _=>{}
            }
            _=>{}
        }
        Ok(())
    }
    fn add_primitive_hit(&mut self,p:Vector3,t:f32,d:f32,name:&str,path:&NodePath,index:usize)->Result<(),RaycastError>{
        if t<self.caster.near||t>self.caster.far{return Ok(());}
        if self.hits.len()>=1_000_000{return Err(RaycastError::TooLarge);}
        self.hits.push(Intersection{distance_to_ray:Some(d),distance:t,point:p,normal:Vector3::ZERO,uv:None,uv1:None,face_index:index,object_name:name.to_owned(),path:path.clone(),instance_id:None,primitive_id:None});Ok(())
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
    fn sprite(&mut self,sprite:&crate::Sprite,world:Matrix4,path:&NodePath)->Result<(),RaycastError>{
        let frame=self.caster.camera_frame.ok_or(RaycastError::UnsupportedFeature("sprite raycast requires camera frame"))?;
        let position=world.transform_point(Vector3::ZERO)?;let[a,b,_]=world.extract_basis();
        let attenuation=match sprite.material.model{crate::MaterialModel::Sprite{size_attenuation,..}=>size_attenuation,_=>return Err(RaycastError::InvalidRay)};
        let scale=if frame.perspective&&!attenuation{(-frame.view.transform_point(position)?.z).max(0.0)}else{1.0};
        if scale==0.0{return Ok(());}
        let right=frame.world.transform_direction(Vector3::X).normalized();let up=frame.world.transform_direction(Vector3::Y).normalized();
        let g=sprite.billboard_geometry(position,right,up,Vector2::new(a.length()*scale,b.length()*scale)).map_err(|_|RaycastError::InvalidRay)?;
        // A billboard has two triangles but one logical sprite hit; exact
        // shared diagonal points should not generate duplicate intersections.
        let mut mat=sprite.material.clone();mat.double_sided=true;
        let start=self.hits.len();self.mesh(&g,&mat,Matrix4::new(),&sprite.name,path,None)?;
        if self.hits.len()>start+1{self.hits[start..].sort_by(|a,b|a.distance.total_cmp(&b.distance));self.hits.truncate(start+1);}
        Ok(())
    }
    fn typed_instanced_mesh(&mut self,mesh:&crate::TypedInstancedMesh,world:Matrix4,path:&NodePath)->Result<(),RaycastError>{
        if mesh.instances.len()>100_000||mesh.materials.is_empty()||mesh.materials.len()>4096{return Err(RaycastError::TooLarge);}
        let mut rest=None;let targets=mesh.geometry.morph_target_count();
        for (id,instance) in mesh.instances.iter().enumerate(){
            if self.caster.visible_only&&!instance.visible{continue;}
            let transform=world.multiplied(instance.local_matrix()?);
            let weights=mesh.morph_weights.get(&id);
            if weights.is_some_and(|w|w.len()!=targets||w.iter().any(|v|!v.is_finite())){return Err(RaycastError::UnsupportedFeature("invalid instance morph weights"));}
            if let Some(weights)=weights.filter(|w|w.iter().any(|v|*v!=0.0)){
                self.charge_typed_geometry(&mesh.geometry)?;
                let baked=mesh.geometry.bake_morphs(weights).map_err(|_|RaycastError::UnsupportedFeature("invalid instance morph pose"))?;
                let prepared=self.prepare_typed_geometry(&baked)?;
                self.intersect_typed_prepared(&prepared,&mesh.materials,transform,&mesh.name,path,Some(id))?;
            }else{
                if rest.is_none(){rest=Some(self.prepare_typed_geometry(&mesh.geometry)?);}
                self.intersect_typed_prepared(rest.as_ref().ok_or(RaycastError::InvalidRay)?,&mesh.materials,transform,&mesh.name,path,Some(id))?;
            }
        }
        Ok(())
    }
    fn typed_mesh(&mut self,m:&crate::TypedMesh,world:Matrix4,path:&NodePath)->Result<(),RaycastError>{
        let baked;
        let data=if m.geometry.morph_attributes.is_empty(){&m.geometry}else{self.charge_typed_geometry(&m.geometry)?;baked=m.baked_geometry().map_err(|_|RaycastError::UnsupportedFeature("invalid morph weights"))?;&baked};
        let prepared=self.prepare_typed_geometry(data)?;
        self.intersect_typed_prepared(&prepared,&m.materials,world,&m.name,path,None)
    }
    fn charge_typed_geometry(&mut self,data:&crate::BufferGeometryData)->Result<(),RaycastError>{
        let mut cost=data.index.as_ref().map_or(0,Vec::len);
        for a in data.attributes.values().chain(data.morph_attributes.values().flatten()){
            cost=cost.checked_add(a.count().checked_mul(a.item_size()).ok_or(RaycastError::TooLarge)?).ok_or(RaycastError::TooLarge)?;
        }
        self.geometry_work=self.geometry_work.checked_add(cost).filter(|&n|n<=32_000_000).ok_or(RaycastError::TooLarge)?;Ok(())
    }
    fn prepare_typed_geometry<'g>(&mut self,data:&'g crate::BufferGeometryData)->Result<TypedRayGeometry<'g>,RaycastError>{
        self.charge_typed_geometry(data)?;
        data.validate().map_err(|_|RaycastError::UnsupportedFeature("invalid typed attributes"))?;
        let n=data.vertex_count().map_err(|_|RaycastError::TooLarge)?;if n>1_000_000{return Err(RaycastError::TooLarge);}
        let indices=if let Some(index)=&data.index{std::borrow::Cow::Borrowed(index.as_slice())}else{std::borrow::Cow::Owned((0..n as u32).collect::<Vec<_>>())};
        let lo=data.draw_range.start;let hi=lo.checked_add(data.draw_range.count.unwrap_or(indices.len().saturating_sub(lo))).ok_or(RaycastError::TooLarge)?;
        if hi>indices.len()||lo>hi||lo%3!=0||hi%3!=0{return Err(RaycastError::UnsupportedFeature("invalid triangle draw range"));}
        let bounds=data.compute_bounding_box().map_err(|_|RaycastError::UnsupportedFeature("invalid typed bounds"))?;
        Ok(TypedRayGeometry{data,indices,lo,hi,bounds})
    }
    fn intersect_typed_prepared(&mut self,prepared:&TypedRayGeometry<'_>,materials:&[crate::MeshStandardMaterial],world:Matrix4,name:&str,path:&NodePath,instance_id:Option<usize>)->Result<(),RaycastError>{
        self.mesh_checks=self.mesh_checks.checked_add(1).filter(|&n|n<=1_000_000).ok_or(RaycastError::TooLarge)?;
        let data=prepared.data;let indices=&prepared.indices;let lo=prepared.lo;let hi=prepared.hi;
        let inv=world.inverted()?;
        let ray=Ray::new(inv.transform_point(self.caster.ray.origin)?,inv.transform_direction(self.caster.ray.direction));
        if ray.intersect_box(prepared.bounds).is_none(){return Ok(());}
        let normal_matrix=Matrix3::normal_matrix(world)?;
        let default=[crate::GeometryGroup{start:0,count:indices.len(),material_index:0}];
        let groups=if data.groups.is_empty(){&default[..]}else{data.groups.as_slice()};
        fn tuple<const N:usize>(a:&crate::AttributeData,i:usize)->Result<[f32;N],RaycastError>{
            if a.item_size()!=N{return Err(RaycastError::UnsupportedFeature("invalid typed attribute size"));}
            let mut values=[0.0;N];for(c,v)in values.iter_mut().enumerate(){
                *v=a.get_component(i,c).map_err(|_|RaycastError::UnsupportedFeature("typed attribute index"))? as f32;
                if !v.is_finite(){return Err(RaycastError::Math(MathError::NonFinite));}
            }Ok(values)
        }
        let position=data.attributes.get("position").ok_or(RaycastError::UnsupportedFeature("missing position"))?;
        let normal=data.attributes.get("normal");
        for (group_id,group) in groups.iter().enumerate(){
            let start=lo.max(group.start);let end=hi.min(group.start.checked_add(group.count).ok_or(RaycastError::TooLarge)?);
            if end<=start{continue;}if start%3!=0||end%3!=0{return Err(RaycastError::UnsupportedFeature("invalid triangle group"));}
            self.triangles=self.triangles.checked_add((end-start)/3).filter(|&n|n<=2_000_000).ok_or(RaycastError::TooLarge)?;
            let material=materials.get(group.material_index).ok_or(RaycastError::UnsupportedFeature("invalid material slot"))?;
            let side=if material.double_sided{crate::MaterialSide::Double}else{material.options.side};
            for (offset,tri) in indices[start..end].chunks_exact(3).enumerate(){
                let [a,b,c]=[tri[0] as usize,tri[1] as usize,tri[2] as usize];
                let p=|i|->Result<Vector3,RaycastError>{let [x,y,z]=tuple(position,i)?;Ok(Vector3::new(x,y,z))};
                let triangle=Triangle::new(p(a)?,p(b)?,p(c)?);
                let tested=if side==crate::MaterialSide::Back{Triangle::new(triangle.a,triangle.c,triangle.b)}else{triangle};
                let Some(hit)=ray.intersect_triangle(tested,side!=crate::MaterialSide::Double)else{continue;};
                let point=world.transform_point(hit)?;let distance=point.distance_to(self.caster.ray.origin);
                if distance<self.caster.near||distance>self.caster.far{continue;}
                let Some(bary)=triangle.barycentric(hit)else{continue;};
                let weights=[bary.x,bary.y,bary.z];
                let n=if let Some(normal)=normal{
                    let mut n=Vector3::ZERO;for(i,w)in [a,b,c].into_iter().zip(weights){let [x,y,z]=tuple(normal,i)?;n=n+Vector3::new(x,y,z)*w;}n.normalized()
                }else{triangle.normal()};
                let interp=|name:&str|->Result<Option<Vector2>,RaycastError>{
                    let Some(uv)=data.attributes.get(name)else{return Ok(None);};
                    let mut val=Vector2::default();for(i,w)in [a,b,c].into_iter().zip(weights){let [x,y]=tuple(uv,i)?;val=val+Vector2::new(x,y)*w;}Ok(Some(val))
                };
                if self.hits.len()>=1_000_000{return Err(RaycastError::TooLarge);}
                self.hits.push(Intersection{distance_to_ray:None,distance,point,normal:normal_matrix.transform_vector(n).normalized(),uv:interp("uv")?,uv1:interp("uv1")?,face_index:start/3+offset,object_name:name.to_owned(),path:path.clone(),instance_id,primitive_id:Some(group_id)});
            }
        }Ok(())
    }
    fn mesh(&mut self,g:&BufferGeometry,material:&crate::MeshStandardMaterial,world:Matrix4,name:&str,path:&NodePath,instance_id:Option<usize>)->Result<(),RaycastError>{
        let bounds=self.prepare_mesh(g)?;
        self.mesh_with_bounds(g,material,bounds,world,name,path,instance_id)
    }
    fn prepare_mesh(&mut self,g:&BufferGeometry)->Result<Option<Box3>,RaycastError>{
        // Separate geometry validation/position-bounds budget from actual
        // candidate triangle intersection work; shared instances reuse this.
        let cost=[g.positions.len(),g.normals.len(),g.uvs.len(),g.colors.len(),g.indices.len()].into_iter().try_fold(0usize,usize::checked_add).ok_or(RaycastError::TooLarge)?;
        self.geometry_work=self.geometry_work.checked_add(cost).filter(|&n|n<=32_000_000).ok_or(RaycastError::TooLarge)?;
        g.validate()?;
        Ok(g.compute_bounding_box().map(|b|Box3::new(b.min,b.max)))
    }
    fn mesh_with_bounds(&mut self,g:&BufferGeometry,material:&crate::MeshStandardMaterial,bounds:Option<Box3>,world:Matrix4,name:&str,path:&NodePath,instance_id:Option<usize>)->Result<(),RaycastError>{
        self.mesh_checks=self.mesh_checks.checked_add(1).filter(|&n|n<=1_000_000).ok_or(RaycastError::TooLarge)?;
        let inv=world.inverted()?;
        let ray=Ray::new(inv.transform_point(self.caster.ray.origin)?,inv.transform_direction(self.caster.ray.direction));
        if let Some(b)=bounds{if ray.intersect_box(b).is_none(){return Ok(());}}
        let count=g.indices.len()/3;self.triangles=self.triangles.checked_add(count).filter(|&n|n<=2_000_000).ok_or(RaycastError::TooLarge)?;
        let normal_matrix=Matrix3::normal_matrix(world)?;
        for (face,&tri) in g.indices.as_chunks::<3>().0.iter().enumerate(){
            let [a,b,c]=tri.map(|i|i as usize);
            let triangle=Triangle::new(g.positions[a],g.positions[b],g.positions[c]);
            let side=if material.double_sided{crate::MaterialSide::Double}else{material.options.side};
            let tested=if side==crate::MaterialSide::Back{Triangle::new(triangle.a,triangle.c,triangle.b)}else{triangle};
            if let Some(hit)=ray.intersect_triangle(tested,side!=crate::MaterialSide::Double){
                let point=world.transform_point(hit)?;let distance=point.distance_to(self.caster.ray.origin);
                if distance<self.caster.near||distance>self.caster.far{continue;}
                let Some(bary)=triangle.barycentric(hit)else{continue;};
                let n=if g.normals.is_empty(){triangle.normal()}else{(g.normals[a]*bary.x+g.normals[b]*bary.y+g.normals[c]*bary.z).normalized()};
                let normal=normal_matrix.transform_vector(n).normalized();
                let uv=(!g.uvs.is_empty()).then(||Vector2::new(g.uvs[a].x*bary.x+g.uvs[b].x*bary.y+g.uvs[c].x*bary.z,g.uvs[a].y*bary.x+g.uvs[b].y*bary.y+g.uvs[c].y*bary.z));
                if self.hits.len()>=1_000_000{return Err(RaycastError::TooLarge);}
                self.hits.push(Intersection{distance_to_ray:None,distance,point,normal,uv,uv1:None,face_index:face,object_name:name.to_owned(),path:path.clone(),instance_id,primitive_id:None});
            }
        }
        Ok(())
    }
}

impl Scene{
    /// Scene-wide world bounds, including all LOD levels unless visible_only
    /// is chosen. Precise mode transforms actual positions; coarse mode
    /// transforms local axis-aligned boxes. Cameras/lights have no geometry.
    pub fn bounding_box(&self,precise:bool,visible_only:bool)->Result<Box3,MathError>{
        let mut bounds=Box3::default();let mut budget=0usize;
        for node in &self.children{node_bounds(node,Matrix4::new(),precise,visible_only,0,&mut budget,&mut bounds)?;}
        Ok(bounds)
    }
    pub fn bounding_box_at(&self,path:&NodePath,precise:bool,visible_only:bool)->Result<Box3,MathError>{
        let node=self.node_at(path).ok_or(MathError::InvalidParameter)?;
        let (_,parent)=path.0.split_last().ok_or(MathError::InvalidParameter)?;
        let matrix=if parent.is_empty(){Matrix4::new()}else{self.world_matrix_at(&NodePath(parent.to_vec()))?};
        let mut bounds=Box3::default();let mut budget=0usize;
        node_bounds(node,matrix,precise,visible_only,0,&mut budget,&mut bounds)?;Ok(bounds)
    }
}
fn position_bounds(points:&[Vector3],world:Matrix4,precise:bool,budget:&mut usize,out:&mut Box3)->Result<(),MathError>{
    if points.is_empty(){return Ok(());}
    if precise{
        *budget=budget.checked_add(points.len()).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;
        for &point in points{out.expand_by_point(world.transform_point(point)?);}
    }else{
        if points.iter().any(|p|!p.is_finite()){return Err(MathError::NonFinite);}
        *budget=budget.checked_add(points.len()).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;
        out.union(Box3::from_points(points).transformed(world)?);
    }Ok(())
}
fn node_bounds(node:&Node,parent:Matrix4,precise:bool,visible:bool,depth:usize,budget:&mut usize,out:&mut Box3)->Result<(),MathError>{
    if depth>=128{return Err(MathError::InvalidParameter);}
    let object=node.object();if visible&&!object.visible{return Ok(());}
    let world=parent.multiplied(object.local_matrix()?);
    match node{
        Node::Mesh(m)=>position_bounds(&m.geometry.positions,world,precise,budget,out)?,
        Node::Instanced(m)=>{
            let local=if precise{None}else{*budget=budget.checked_add(m.geometry.positions.len()).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;if m.geometry.positions.iter().any(|p|!p.is_finite()){return Err(MathError::NonFinite);}Some(Box3::from_points(&m.geometry.positions))};
            for i in &m.instances{if visible&&!i.visible{continue;}let transform=world.multiplied(i.local_matrix()?);if let Some(b)=local{out.union(b.transformed(transform)?);}else{position_bounds(&m.geometry.positions,transform,true,budget,out)?;}}
        },
        Node::Additional(a)=>match a.as_ref(){
            crate::AdditionalObject::MultiMesh(m)=>for p in &m.primitives{position_bounds(&p.geometry.positions,world,precise,budget,out)?;},
            crate::AdditionalObject::TypedInstanced(m)=>{
                if m.instances.len()>100_000{return Err(MathError::InvalidParameter);}
                m.geometry.validate().map_err(|_|MathError::InvalidParameter)?;
                let n=m.geometry.vertex_count().map_err(|_|MathError::InvalidParameter)?;let targets=m.geometry.morph_target_count();
                let mut rest_box=None;
                for(id,instance)in m.instances.iter().enumerate(){
                    if visible&&!instance.visible{continue;}
                    let transform=world.multiplied(instance.local_matrix()?);
                    let weights=m.morph_weights.get(&id);
                    if weights.is_some_and(|w|w.len()!=targets||w.iter().any(|v|!v.is_finite())){return Err(MathError::InvalidParameter);}
                    let posed=weights.filter(|w|w.iter().any(|v|*v!=0.0));
                    if !precise&&posed.is_none(){
                        let b=if let Some(b)=rest_box{b}else{
                            *budget=budget.checked_add(n).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;
                            let b=m.geometry.compute_bounding_box().map_err(|_|MathError::InvalidParameter)?;rest_box=Some(b);b
                        };
                        out.union(b.transformed(transform)?);continue;
                    }
                    let cost=n.checked_mul(if posed.is_some(){targets+1}else{1}).ok_or(MathError::InvalidParameter)?;
                    *budget=budget.checked_add(cost).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;
                    let baked;let data=if let Some(weights)=posed{baked=m.geometry.bake_morphs(weights).map_err(|_|MathError::InvalidParameter)?;&baked}else{m.geometry.as_ref()};
                    if precise{
                        let a=data.get_attribute("position").ok_or(MathError::InvalidParameter)?;
                        for i in 0..n{let p=Vector3::from_buffer_attribute(a,i)?;out.expand_by_point(transform.transform_point(p)?);}
                    }else{out.union(data.compute_bounding_box().map_err(|_|MathError::InvalidParameter)?.transformed(transform)?);}
                }
            },
            crate::AdditionalObject::TypedMesh(m)=>{
                let n=m.geometry.vertex_count().map_err(|_|MathError::InvalidParameter)?;let targets=m.geometry.morph_target_count();
                let cost=n.checked_mul(targets+1).ok_or(MathError::InvalidParameter)?;*budget=budget.checked_add(cost).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;
                let baked;let data=if targets==0{&m.geometry}else{baked=m.baked_geometry().map_err(|_|MathError::InvalidParameter)?;&baked};
                if precise{
                    let a=data.attributes.get("position").ok_or(MathError::InvalidParameter)?;
                    for i in 0..n{let get=|c|a.get_component(i,c).map(|v|v as f32).map_err(|_|MathError::InvalidParameter);out.expand_by_point(world.transform_point(Vector3::new(get(0)?,get(1)?,get(2)?))?);}
                }else{out.union(data.compute_bounding_box().map_err(|_|MathError::InvalidParameter)?.transformed(world)?);}

            }
            crate::AdditionalObject::Batched(m)=>{
                let mut local=std::collections::HashMap::new();
                for i in m.instances.iter().flatten(){if visible&&!i.object.visible{continue;}let g=m.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(MathError::InvalidParameter)?;let transform=world.multiplied(i.object.local_matrix()?);
                    if precise{position_bounds(&g.positions,transform,true,budget,out)?;}else{
                        let b=if let Some(&b)=local.get(&i.geometry_id){b}else{*budget=budget.checked_add(g.positions.len()).filter(|&n|n<=8_000_000).ok_or(MathError::InvalidParameter)?;if g.positions.iter().any(|p|!p.is_finite()){return Err(MathError::NonFinite);}let b=Box3::from_points(&g.positions);local.insert(i.geometry_id,b);b};out.union(b.transformed(transform)?);
                    }
                }
            }
            crate::AdditionalObject::Lod(lod) if visible=>{if let Some(node)=lod.selected(){node_bounds(node,world,precise,visible,depth+1,budget,out)?;}return Ok(());}
            crate::AdditionalObject::Line(l)|crate::AdditionalObject::LineLoop(l)|crate::AdditionalObject::LineSegments(l)=>position_bounds(&l.geometry.positions,world,precise,budget,out)?,
            crate::AdditionalObject::Points(p)=>position_bounds(&p.geometry.positions,world,precise,budget,out)?,
            crate::AdditionalObject::Sprite(s)=>{
                // Arbitrary camera billboard orientation: conservative sphere
                // around pivot, using maximum horizontal/vertical extent.
                let [a,b,_]=world.extract_basis();let x=s.center.x.abs().max((1.0-s.center.x).abs())*a.length();let y=s.center.y.abs().max((1.0-s.center.y).abs())*b.length();
                let r=x.hypot(y);let center=world.transform_point(Vector3::ZERO)?;
                if !r.is_finite(){return Err(MathError::InvalidParameter);}
                out.union(crate::Sphere::new(center,r).bounding_box());
            }
            _=>{}
        },
        _=>{}
    }
    for child in node.children(){node_bounds(child,world,precise,visible,depth+1,budget,out)?;}
    Ok(())
}
