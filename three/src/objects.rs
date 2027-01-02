//! Additional Three.js r188 object families, with owned data and explicit
//! portable rendering boundaries. Skeleton/skinned animation is a later stage.
use crate::{BufferGeometry,Color,GeometryError,Group,LineGeometry,LineBasicMaterial,MathError,Matrix4,Mesh,MeshStandardMaterial,Node,Object3D,Plane,PointsMaterial,SpriteMaterial,Vector2,Vector3};
use std::{error::Error,fmt,ops::{Deref,DerefMut}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ObjectError{InvalidParameter,TooLarge,InvalidReference,Geometry(GeometryError),Math(MathError),UnsupportedFeature(&'static str)}
impl From<GeometryError> for ObjectError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<MathError> for ObjectError{fn from(e:MathError)->Self{Self::Math(e)}}
impl fmt::Display for ObjectError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"object error: {self:?}")}}
impl Error for ObjectError{}

#[derive(Clone,Debug,PartialEq)]
pub struct LineObject{pub object:Object3D,pub geometry:LineGeometry,pub material:MeshStandardMaterial,pub line_distances:Vec<[f32;2]>}
impl LineObject{
    fn new(geometry:LineGeometry,material:MeshStandardMaterial,continuous:bool)->Result<Self,ObjectError>{
        geometry.validate()?;let mut out=Self{object:Object3D::new(),geometry,material,line_distances:Vec::new()};out.compute_line_distances(continuous)?;Ok(out)
    }
    #[doc(alias="computeLineDistances")]
    pub fn compute_line_distances(&mut self,continuous:bool)->Result<(),ObjectError>{
        self.geometry.validate()?;let mut total=0.0;let mut out=Vec::with_capacity(self.geometry.segment_count());
        for &[a,b] in self.geometry.indices.as_chunks::<2>().0{
            let length=self.geometry.positions[a as usize].distance_to(self.geometry.positions[b as usize]);
            if !continuous{total=0.0;}
            let end=total+length;if !end.is_finite(){return Err(ObjectError::InvalidParameter);}out.push([total,end]);total=end;
        }
        self.line_distances=out;Ok(())
    }
}
impl Deref for LineObject{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for LineObject{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
fn strip(points:Vec<Vector3>,closed:bool)->Result<LineGeometry,ObjectError>{
    if points.len()<2||points.len()>1_000_000||closed&&points.len()<3{return Err(ObjectError::InvalidParameter);}
    let mut indices=Vec::with_capacity(points.len()*2);
    for i in 1..points.len(){indices.extend([(i-1)as u32,i as u32]);}
    if closed{indices.extend([points.len()as u32-1,0]);}
    let g=LineGeometry{positions:points,indices};g.validate()?;Ok(g)
}
macro_rules! line_class{
    ($name:ident,$variant:ident)=>{
        #[derive(Clone,Debug,PartialEq)]pub struct $name(pub LineObject);
        impl Deref for $name{type Target=LineObject;fn deref(&self)->&LineObject{&self.0}}
        impl DerefMut for $name{fn deref_mut(&mut self)->&mut LineObject{&mut self.0}}
        impl From<$name> for Node{fn from(v:$name)->Node{Node::Additional(Box::new(AdditionalObject::$variant(v.0)))}}
    };
}
line_class!(Line,Line);
impl Line{
    pub fn new(points:Vec<Vector3>,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{Ok(Self(LineObject::new(strip(points,false)?,material.into(),true)?))}
    pub fn from_points(points:Vec<Vector3>)->Result<Self,ObjectError>{Self::new(points,LineBasicMaterial::default())}
}
line_class!(LineLoop,LineLoop);
impl LineLoop{pub fn new(points:Vec<Vector3>,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{Ok(Self(LineObject::new(strip(points,true)?,material.into(),true)?))}}
line_class!(LineSegments,LineSegments);
impl LineSegments{pub fn new(geometry:impl Into<LineGeometry>,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{Ok(Self(LineObject::new(geometry.into(),material.into(),false)?))}}

#[derive(Clone,Debug,Default,PartialEq)]
pub struct PointsGeometry{pub positions:Vec<Vector3>,pub colors:Vec<Color>}
impl PointsGeometry{
    pub fn new(positions:Vec<Vector3>)->Result<Self,ObjectError>{let g=Self{positions,colors:Vec::new()};g.validate()?;Ok(g)}
    pub fn validate(&self)->Result<(),ObjectError>{
        if self.positions.len()>1_000_000{return Err(ObjectError::TooLarge);}
        if !self.colors.is_empty()&&self.colors.len()!=self.positions.len(){return Err(ObjectError::InvalidParameter);}
        if self.positions.iter().any(|p|!p.is_finite())||self.colors.iter().any(|c|!c.is_finite()){return Err(ObjectError::InvalidParameter);}Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct Points{pub object:Object3D,pub geometry:PointsGeometry,pub material:MeshStandardMaterial}
impl Points{
    pub fn new(geometry:PointsGeometry,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{geometry.validate()?;Ok(Self{object:Object3D::new(),geometry,material:material.into()})}
    pub fn from_positions(positions:Vec<Vector3>)->Result<Self,ObjectError>{Self::new(PointsGeometry::new(positions)?,PointsMaterial::default())}
}
impl Deref for Points{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for Points{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<Points> for Node{fn from(v:Points)->Node{Node::Additional(Box::new(AdditionalObject::Points(v)))}}

#[derive(Clone,Debug,PartialEq)]
pub struct Sprite{pub object:Object3D,pub material:MeshStandardMaterial,pub center:Vector2}
impl Default for Sprite{fn default()->Self{Self::new(SpriteMaterial::default())}}
impl Sprite{
    pub fn new(material:impl Into<MeshStandardMaterial>)->Self{Self{object:Object3D::new(),material:material.into(),center:Vector2::new(0.5,0.5)}}
    /// Construct a camera-facing quad at an explicitly supplied world position
    /// and world-space dimensions. Rendering size attenuation remains a camera
    /// concern; texture sampling is provided by the material layer.
    pub fn billboard_geometry(&self,position:Vector3,right:Vector3,up:Vector3,size:Vector2)->Result<BufferGeometry,ObjectError>{
        let right=right.normalized();let up=up.normalized();
        let normal=right.cross(up).normalized();
        if normal==Vector3::ZERO||!position.is_finite()||!size.is_finite()||size.x<=0.0||size.y<=0.0||!self.center.is_finite(){return Err(ObjectError::InvalidParameter);}
        let angle=if let crate::MaterialModel::Sprite{rotation,..}=&self.material.model{*rotation}else{0.0};
        let (s,c)=angle.sin_cos();
        let positions=[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,1.0]].map(|[u,v]|{
            let x=(u-self.center.x)*size.x;let y=(v-self.center.y)*size.y;
            position+right*(c*x-s*y)+up*(s*x+c*y)
        });
        let g=BufferGeometry{positions:positions.to_vec(),normals:vec![normal;4],uvs:vec![Vector2::new(0.0,0.0),Vector2::new(1.0,0.0),Vector2::new(1.0,1.0),Vector2::new(0.0,1.0)],colors:Vec::new(),indices:vec![0,1,2,0,2,3]};g.validate()?;Ok(g)
    }
}
impl Deref for Sprite{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for Sprite{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<Sprite> for Node{fn from(v:Sprite)->Node{Node::Additional(Box::new(AdditionalObject::Sprite(v)))}}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct LodLevel{pub distance:f32,pub hysteresis:f32}
#[derive(Clone,Debug,PartialEq)]
pub struct Lod{pub object:Object3D,pub levels:Vec<LodLevel>,pub children:Vec<Node>,pub current_level:usize,pub auto_update:bool}
#[allow(clippy::upper_case_acronyms)]
pub type LOD=Lod;
impl Default for Lod{fn default()->Self{Self{object:Object3D::new(),levels:Vec::new(),children:Vec::new(),current_level:0,auto_update:true}}}
impl Lod{
    pub fn new()->Self{Self::default()}
    pub fn add_level(&mut self,node:impl Into<Node>,distance:f32,hysteresis:f32)->Result<&mut Self,ObjectError>{
        if !distance.is_finite()||distance<0.0||!(0.0..=1.0).contains(&hysteresis)||self.levels.len()>=4096{return Err(ObjectError::InvalidParameter);}
        let i=self.levels.partition_point(|l|l.distance<=distance);
        self.levels.insert(i,LodLevel{distance,hysteresis});self.children.insert(i,node.into());Ok(self)
    }
    pub fn get_object_for_distance(&self,distance:f32)->Option<&Node>{
        let i=self.levels.partition_point(|l|distance>=l.distance).saturating_sub(1);
        self.children.get(i)
    }
    pub fn update(&mut self,distance:f32)->Result<usize,ObjectError>{
        if !distance.is_finite()||distance<0.0||self.levels.len()!=self.children.len()||self.levels.is_empty(){return Err(ObjectError::InvalidParameter);}
        let current=self.current_level.min(self.levels.len()-1);
        let mut selected=0;
        for (i,l) in self.levels.iter().enumerate().skip(1){let threshold=if i<=current{l.distance*(1.0-l.hysteresis)}else{l.distance};if distance>=threshold{selected=i;}else{break;}}
        self.current_level=selected;Ok(selected)
    }
    pub fn selected(&self)->Option<&Node>{self.children.get(self.current_level)}
}
impl Deref for Lod{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for Lod{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<Lod> for Node{fn from(v:Lod)->Node{Node::Additional(Box::new(AdditionalObject::Lod(v)))}}

#[derive(Clone,Debug,PartialEq)]
pub struct BatchInstance{pub geometry_id:usize,pub object:Object3D}
#[derive(Clone,Debug,PartialEq)]
pub struct BatchedMesh{
    pub object:Object3D,pub material:MeshStandardMaterial,
    pub max_instances:usize,pub max_vertices:usize,pub max_indices:usize,
    pub geometries:Vec<Option<BufferGeometry>>,pub instances:Vec<Option<BatchInstance>>,
}
impl BatchedMesh{
    pub fn new(max_instances:usize,max_vertices:usize,max_indices:usize,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{
        if max_instances==0||max_instances>100_000||max_vertices==0||max_vertices>4_000_000||max_indices==0||max_indices>12_000_000{return Err(ObjectError::TooLarge);}
        Ok(Self{object:Object3D::new(),material:material.into(),max_instances,max_vertices,max_indices,geometries:Vec::new(),instances:Vec::new()})
    }
    pub fn add_geometry(&mut self,geometry:BufferGeometry)->Result<usize,ObjectError>{
        geometry.validate()?;let vertices=self.geometries.iter().flatten().map(|g|g.positions.len()).try_fold(geometry.positions.len(),usize::checked_add).ok_or(ObjectError::TooLarge)?;
        let indices=self.geometries.iter().flatten().map(|g|g.indices.len()).try_fold(geometry.indices.len(),usize::checked_add).ok_or(ObjectError::TooLarge)?;
        if vertices>self.max_vertices||indices>self.max_indices{return Err(ObjectError::TooLarge);}
        if let Some(i)=self.geometries.iter().position(Option::is_none){self.geometries[i]=Some(geometry);return Ok(i);}
        if self.geometries.len()>=100_000{return Err(ObjectError::TooLarge);}let i=self.geometries.len();self.geometries.push(Some(geometry));Ok(i)
    }
    pub fn add_instance(&mut self,geometry_id:usize)->Result<usize,ObjectError>{
        if self.geometries.get(geometry_id).and_then(Option::as_ref).is_none(){return Err(ObjectError::InvalidReference);}
        let v=Some(BatchInstance{geometry_id,object:Object3D::new()});
        if let Some(i)=self.instances.iter().position(Option::is_none){self.instances[i]=v;return Ok(i);}
        if self.instances.len()>=self.max_instances{return Err(ObjectError::TooLarge);}
        let i=self.instances.len();self.instances.push(v);Ok(i)
    }
    pub fn set_matrix_at(&mut self,id:usize,matrix:Matrix4)->Result<(),ObjectError>{
        if matrix.elements.iter().any(|v|!v.is_finite()){return Err(ObjectError::InvalidParameter);}
        let v=self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?;
        v.object.matrix=matrix;v.object.matrix_auto_update=false;Ok(())
    }
    pub fn set_visible_at(&mut self,id:usize,visible:bool)->Result<(),ObjectError>{self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?.object.visible=visible;Ok(())}
    pub fn set_geometry_id_at(&mut self,id:usize,geometry_id:usize)->Result<(),ObjectError>{
        if self.geometries.get(geometry_id).and_then(Option::as_ref).is_none(){return Err(ObjectError::InvalidReference);}
        self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?.geometry_id=geometry_id;Ok(())
    }
    pub fn delete_instance(&mut self,id:usize)->Result<(),ObjectError>{let v=self.instances.get_mut(id).ok_or(ObjectError::InvalidReference)?;if v.take().is_none(){return Err(ObjectError::InvalidReference);}Ok(())}
    pub fn delete_geometry(&mut self,id:usize)->Result<(),ObjectError>{if self.instances.iter().flatten().any(|i|i.geometry_id==id){return Err(ObjectError::InvalidParameter);}let v=self.geometries.get_mut(id).ok_or(ObjectError::InvalidReference)?;if v.take().is_none(){return Err(ObjectError::InvalidReference);}Ok(())}
    /// Explicit expansion for legacy consumers; the core batch itself retains
    /// shared geometry. Budget expanded geometry before cloning any data.
    pub fn to_group(&self)->Result<Group,ObjectError>{
        let mut total=0usize;
        for i in self.instances.iter().flatten(){let g=self.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;total=total.checked_add(g.positions.len()).filter(|&n|n<=4_000_000).ok_or(ObjectError::TooLarge)?;}
        let mut group=Group::new();group.object=self.object.clone();
        for i in self.instances.iter().flatten(){let g=self.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;let mut mesh=Mesh::new(g.clone(),self.material.clone());mesh.object=i.object.clone();group.add(mesh);}
        Ok(group)
    }
}
impl Deref for BatchedMesh{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for BatchedMesh{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<BatchedMesh> for Node{fn from(v:BatchedMesh)->Node{Node::Additional(Box::new(AdditionalObject::Batched(v)))}}

#[derive(Clone,Debug,PartialEq)]
pub struct ClippingGroup{pub object:Object3D,pub children:Vec<Node>,pub clipping_planes:Vec<Plane>,pub enabled:bool,pub clip_intersection:bool,pub clip_shadows:bool}
impl Default for ClippingGroup{fn default()->Self{Self{object:Object3D::new(),children:Vec::new(),clipping_planes:Vec::new(),enabled:true,clip_intersection:false,clip_shadows:false}}}
impl ClippingGroup{
    pub fn new()->Self{Self::default()}
    pub fn add(&mut self,n:impl Into<Node>)->&mut Node{self.children.push(n.into());self.children.last_mut().expect("inserted")}
    /// Classify against authored local clipping planes; renderer-specific
    /// clipping of intersected faces remains a separate stage.
    pub fn contains_point(&self,p:Vector3)->bool{if !self.enabled||self.clipping_planes.is_empty(){true}else if self.clip_intersection{self.clipping_planes.iter().any(|plane|plane.distance_to_point(p)>=0.0)}else{self.clipping_planes.iter().all(|plane|plane.distance_to_point(p)>=0.0)}}
}
impl From<ClippingGroup> for Node{fn from(v:ClippingGroup)->Node{Node::Additional(Box::new(AdditionalObject::Clipping(v)))}}

#[derive(Clone,Debug,PartialEq)]
pub enum AdditionalObject{Line(LineObject),LineSegments(LineObject),LineLoop(LineObject),Points(Points),Sprite(Sprite),Lod(Lod),Batched(BatchedMesh),Clipping(ClippingGroup)}
impl AdditionalObject{
    pub fn object(&self)->&Object3D{match self{Self::Line(v)|Self::LineSegments(v)|Self::LineLoop(v)=>&v.object,Self::Points(v)=>&v.object,Self::Sprite(v)=>&v.object,Self::Lod(v)=>&v.object,Self::Batched(v)=>&v.object,Self::Clipping(v)=>&v.object}}
    pub fn object_mut(&mut self)->&mut Object3D{match self{Self::Line(v)|Self::LineSegments(v)|Self::LineLoop(v)=>&mut v.object,Self::Points(v)=>&mut v.object,Self::Sprite(v)=>&mut v.object,Self::Lod(v)=>&mut v.object,Self::Batched(v)=>&mut v.object,Self::Clipping(v)=>&mut v.object}}
}
