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
pub struct LineObject{pub object:Object3D,pub geometry:LineGeometry,pub material:MeshStandardMaterial,pub line_distances:Vec<[f32;2]>,pub colors:Vec<Color>,pub vertex_alpha:Vec<f32>,pub uvs:Vec<Vector2>}
impl LineObject{
    pub(crate) fn new(geometry:LineGeometry,material:MeshStandardMaterial,continuous:bool)->Result<Self,ObjectError>{
        geometry.validate()?;let mut out=Self{object:Object3D::new(),geometry,material,line_distances:Vec::new(),colors:Vec::new(),vertex_alpha:Vec::new(),uvs:Vec::new()};out.compute_line_distances(continuous)?;Ok(out)
    }
    /// Optional linear RGB per geometry position, multiplied by the material
    /// only with vertex_colors enabled. Empty restores uniform line color.
    pub fn set_colors(&mut self,colors:Vec<Color>)->Result<&mut Self,ObjectError>{
        if !colors.is_empty()&&colors.len()!=self.geometry.positions.len()||colors.iter().any(|c|!c.is_finite()){
            return Err(ObjectError::InvalidParameter);
        }
        self.colors=colors;Ok(self)
    }
    pub fn set_vertex_alpha(&mut self,alpha:Vec<f32>)->Result<&mut Self,ObjectError>{
        validate_vertex_alpha(&alpha,self.geometry.positions.len())?;self.vertex_alpha=alpha;Ok(self)
    }
    pub fn set_uvs(&mut self,uvs:Vec<Vector2>)->Result<&mut Self,ObjectError>{validate_linear_uvs(&uvs,self.geometry.positions.len())?;self.uvs=uvs;Ok(self)}
    pub fn validate_uvs(&self)->Result<(),ObjectError>{validate_linear_uvs(&self.uvs,self.geometry.positions.len())}
    pub fn validate_colors(&self)->Result<(),ObjectError>{
        validate_vertex_alpha(&self.vertex_alpha,self.geometry.positions.len())?;
        if !self.colors.is_empty()&&self.colors.len()!=self.geometry.positions.len()||self.colors.iter().any(|c|!c.is_finite()){return Err(ObjectError::InvalidParameter);}
        Ok(())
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
fn validate_vertex_alpha(alpha:&[f32],count:usize)->Result<(),ObjectError>{
    if !alpha.is_empty()&&alpha.len()!=count||alpha.iter().any(|v|!(0.0..=1.0).contains(v)){return Err(ObjectError::InvalidParameter);}Ok(())
}
#[derive(Clone,Debug,PartialEq)]
pub struct Points{pub object:Object3D,pub geometry:PointsGeometry,pub material:MeshStandardMaterial,pub vertex_alpha:Vec<f32>,pub uvs:Vec<Vector2>}
impl Points{
    pub fn new(geometry:PointsGeometry,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{geometry.validate()?;Ok(Self{object:Object3D::new(),geometry,material:material.into(),vertex_alpha:Vec::new(),uvs:Vec::new()})}
    pub fn set_vertex_alpha(&mut self,alpha:Vec<f32>)->Result<&mut Self,ObjectError>{validate_vertex_alpha(&alpha,self.geometry.positions.len())?;self.vertex_alpha=alpha;Ok(self)}
    pub fn validate_vertex_alpha(&self)->Result<(),ObjectError>{validate_vertex_alpha(&self.vertex_alpha,self.geometry.positions.len())}
    /// Optional authored UV0 read once per point (as in r188 USE_POINTS_UV).
    /// Empty UVs select generated sprite-fragment coordinates instead.
    pub fn set_uvs(&mut self,uvs:Vec<Vector2>)->Result<&mut Self,ObjectError>{
        validate_linear_uvs(&uvs,self.geometry.positions.len())?;self.uvs=uvs;Ok(self)
    }
    pub fn validate_uvs(&self)->Result<(),ObjectError>{validate_linear_uvs(&self.uvs,self.geometry.positions.len())}
    pub fn from_positions(positions:Vec<Vector3>)->Result<Self,ObjectError>{Self::new(PointsGeometry::new(positions)?,PointsMaterial::default())}
}
fn validate_linear_uvs(uvs:&[Vector2],count:usize)->Result<(),ObjectError>{if !uvs.is_empty()&&uvs.len()!=count||uvs.iter().any(|uv|!uv.is_finite()){return Err(ObjectError::InvalidParameter);}Ok(())}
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
pub struct Lod{pub object:Object3D,pub levels:Vec<LodLevel>,pub children:Vec<Node>,pub current_level:usize,pub auto_update:bool,pub transition:bool,pub transition_progress:f32}
#[allow(clippy::upper_case_acronyms)]
pub type LOD=Lod;
impl Default for Lod{fn default()->Self{Self{object:Object3D::new(),levels:Vec::new(),children:Vec::new(),current_level:0,auto_update:true,transition:false,transition_progress:0.0}}}
impl Lod{
    pub fn new()->Self{Self::default()}
    pub fn add_level(&mut self,node:impl Into<Node>,distance:f32,hysteresis:f32)->Result<&mut Self,ObjectError>{
        if !distance.is_finite()||distance<0.0||!(0.0..=1.0).contains(&hysteresis)||self.levels.len()>=4096{return Err(ObjectError::InvalidParameter);}
        let i=self.levels.partition_point(|l|l.distance<=distance);
        let had_levels=!self.levels.is_empty();self.levels.insert(i,LodLevel{distance,hysteresis});self.children.insert(i,node.into());
        if had_levels&&i<=self.current_level{self.current_level=self.current_level.saturating_add(1);}self.transition_progress=0.0;Ok(self)
    }
    pub fn remove_level(&mut self,distance:f32)->Option<Node>{
        if !distance.is_finite()||distance<0.0||self.children.len()!=self.levels.len(){return None;}
        let index=self.levels.iter().position(|l|l.distance==distance)?;
        self.levels.remove(index);let child=self.children.remove(index);
        if index<self.current_level{self.current_level-=1;}self.current_level=self.current_level.min(self.levels.len().saturating_sub(1));self.transition_progress=0.0;Some(child)
    }
    pub fn get_current_level(&self)->usize{self.current_level}
    pub fn get_object_for_distance(&self,distance:f32)->Option<&Node>{
        let (index,_)=self.selection_for_distance(distance).ok()?;
        self.children.get(index)
    }
    /// Pure selection at an effective distance (world camera distance / zoom),
    /// retaining the previously selected level for hysteresis. Progress is
    /// the fade-in weight of the following level, without mutating the scene.
    pub fn selection_for_distance(&self,distance:f32)->Result<(usize,f32),ObjectError>{
        if !distance.is_finite()||distance<0.0||self.levels.len()!=self.children.len()||self.levels.is_empty()||
            self.levels.iter().any(|l|!l.distance.is_finite()||l.distance<0.0||!(0.0..=1.0).contains(&l.hysteresis))||
            self.levels.windows(2).any(|l|l[0].distance>l[1].distance){return Err(ObjectError::InvalidParameter);}
        let current=self.current_level.min(self.levels.len()-1);
        let mut selected=0;
        for (i,l) in self.levels.iter().enumerate().skip(1){let threshold=if !self.transition&&i<=current{l.distance*(1.0-l.hysteresis)}else{l.distance};if distance>=threshold{selected=i;}else{break;}}
        let mut progress=0.0;
        if self.transition{if let Some(next)=self.levels.get(selected+1){
            let end=next.distance;let start=end*(1.0-next.hysteresis);
            if end>start&&distance>start{progress=((distance-start)/(end-start)).clamp(0.0,1.0);}
        }}
        Ok((selected,progress))
    }
    pub fn update(&mut self,distance:f32)->Result<usize,ObjectError>{
        let (selected,progress)=self.selection_for_distance(distance)?;
        self.current_level=selected;self.transition_progress=progress;Ok(selected)
    }
    /// Source-aligned camera distance, with caller-supplied world positions.
    pub fn update_for_camera(&mut self,camera_position:Vector3,lod_position:Vector3,zoom:f32)->Result<usize,ObjectError>{
        if !camera_position.is_finite()||!lod_position.is_finite()||!zoom.is_finite()||zoom<=0.0{return Err(ObjectError::InvalidParameter);}
        self.update(camera_position.distance_to(lod_position)/zoom)
    }
    pub fn selected(&self)->Option<&Node>{self.children.get(self.current_level)}
    /// Crossfade authoring weight. Rendering this second level requires a
    /// renderer with LOD transition support; CPU preview rejects that mode.
    #[doc(alias="getTransitionProgress")]
    pub fn get_transition_progress(&self)->f32{self.transition_progress}
    pub fn selected_pair(&self)->Option<(&Node,Option<&Node>,f32)>{
        let current=self.selected()?;
        let weight=if self.transition{self.transition_progress.clamp(0.0,1.0)}else{0.0};
        let next=if weight>0.0{self.children.get(self.current_level+1)}else{None};
        Some((current,next,if next.is_some(){weight}else{0.0}))
    }
}
impl Deref for Lod{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for Lod{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<Lod> for Node{fn from(v:Lod)->Node{Node::Additional(Box::new(AdditionalObject::Lod(v)))}}

#[derive(Clone,Debug,PartialEq)]
pub struct BatchInstance{pub geometry_id:usize,pub object:Object3D,pub color:Color}
/// Native batch visibility/order policy. Material uses front-to-back for
/// opaque materials, back-to-front for transparent ones.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum BatchDrawOrder{Source,#[default] Material,FrontToBack,BackToFront}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct BatchDraw{pub instance_id:usize,pub geometry_id:usize,pub world_matrix:Matrix4,pub color:Color,pub depth:Option<f32>,pub index_count:usize}
/// A maximal consecutive run of identical geometry IDs in ordered draws.
/// The start/count refer to the draw array, not a GPU byte range.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct BatchDrawRun{pub geometry_id:usize,pub start:usize,pub count:usize}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct BatchDrawList{pub draws:Vec<BatchDraw>,pub runs:Vec<BatchDrawRun>}
#[derive(Clone,Debug,PartialEq)]
pub struct BatchedMesh{
    pub object:Object3D,pub material:MeshStandardMaterial,
    pub max_instances:usize,pub max_vertices:usize,pub max_indices:usize,
    pub geometries:Vec<Option<BufferGeometry>>,pub instances:Vec<Option<BatchInstance>>,
    geometry_reservations:Vec<Option<[usize;2]>>,
}
// Conservative affine interval transform, with outward rounding and an
// additional ordinary f32 dot-product margin for near-frustum boundaries.
// This is a culling bound only, not authoritative geometry.
fn batch_world_bounds(b:crate::Box3,m:Matrix4)->Result<crate::Box3,ObjectError>{
    let a=b.min.to_array();let z=b.max.to_array();let e=m.elements;
    let mut lo=[0.0;3];let mut hi=[0.0;3];
    for row in 0..3{
        let offset=f64::from(e[12+row]);let(mut min,mut max,mut magnitude)=(offset,offset,offset.abs());
        for col in 0..3{
            let c=f64::from(e[col*4+row]);let x=c*f64::from(a[col]);let y=c*f64::from(z[col]);
            min+=x.min(y);max+=x.max(y);magnitude+=x.abs().max(y.abs());
        }
        let margin=magnitude*f64::from(f32::EPSILON)*8.0;
        let lower=(min-margin)as f32;let upper=(max+margin)as f32;
        lo[row]=lower.next_down();hi[row]=upper.next_up();
        if !lo[row].is_finite()||!hi[row].is_finite(){return Err(ObjectError::InvalidParameter);}
    }
    Ok(crate::Box3::new(Vector3::new(lo[0],lo[1],lo[2]),Vector3::new(hi[0],hi[1],hi[2])))
}
fn batch_frustum_intersects(f:&crate::Frustum,b:crate::Box3)->bool{
    f.planes.iter().all(|p|{
        let n=p.normal;let q=Vector3::new(if n.x>=0.0{b.max.x}else{b.min.x},if n.y>=0.0{b.max.y}else{b.min.y},if n.z>=0.0{b.max.z}else{b.min.z});
        let terms=[f64::from(n.x)*f64::from(q.x),f64::from(n.y)*f64::from(q.y),f64::from(n.z)*f64::from(q.z),f64::from(p.constant)];
        let d=terms.into_iter().sum::<f64>();let uncertainty=terms.into_iter().map(f64::abs).sum::<f64>()*f64::EPSILON*8.0;
        d>=-uncertainty
    })
}
impl BatchedMesh{
    pub fn new(max_instances:usize,max_vertices:usize,max_indices:usize,material:impl Into<MeshStandardMaterial>)->Result<Self,ObjectError>{
        if max_instances==0||max_instances>100_000||max_vertices==0||max_vertices>4_000_000||max_indices==0||max_indices>12_000_000{return Err(ObjectError::TooLarge);}
        Ok(Self{object:Object3D::new(),material:material.into(),max_instances,max_vertices,max_indices,geometries:Vec::new(),instances:Vec::new(),geometry_reservations:Vec::new()})
    }
    pub fn add_geometry(&mut self,geometry:BufferGeometry)->Result<usize,ObjectError>{
        let reservation=[geometry.positions.len(),geometry.indices.len()];
        self.add_geometry_reserved(geometry,reservation[0],reservation[1])
    }
    /// Reserve per-slot capacity independently from the currently used
    /// vertex/index count, so a subsequent replacement cannot consume
    /// another slot's reserved capacity.
    pub fn add_geometry_reserved(&mut self,geometry:BufferGeometry,reserved_vertices:usize,reserved_indices:usize)->Result<usize,ObjectError>{
        geometry.validate()?;
        if reserved_vertices<geometry.positions.len()||reserved_indices<geometry.indices.len(){return Err(ObjectError::InvalidParameter);}
        let [vertices,indices]=self.reserved_capacity_used()?;
        if vertices.checked_add(reserved_vertices).is_none_or(|n|n>self.max_vertices)||
           indices.checked_add(reserved_indices).is_none_or(|n|n>self.max_indices){return Err(ObjectError::TooLarge);}
        let reservation=Some([reserved_vertices,reserved_indices]);
        if let Some(i)=self.geometries.iter().position(Option::is_none){
            self.geometry_reservations.resize(self.geometries.len(),None);
            self.geometries[i]=Some(geometry);self.geometry_reservations[i]=reservation;return Ok(i);
        }
        if self.geometries.len()>=100_000{return Err(ObjectError::TooLarge);}
        let i=self.geometries.len();self.geometry_reservations.resize(i,None);
        self.geometries.push(Some(geometry));self.geometry_reservations.push(reservation);Ok(i)
    }
    /// Query reserved counts without exposing transient renderer offsets.
    pub fn get_geometry_reservation(&self,id:usize)->Result<[usize;2],ObjectError>{
        let g=self.geometries.get(id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;
        let used=[g.positions.len(),g.indices.len()];
        let reserved=self.geometry_reservations.get(id).copied().flatten().unwrap_or(used);
        if reserved[0]<used[0]||reserved[1]<used[1]{return Err(ObjectError::InvalidParameter);}Ok(reserved)
    }
    fn reserved_capacity_used(&self)->Result<[usize;2],ObjectError>{
        if self.geometries.len()>100_000||self.max_vertices>4_000_000||self.max_indices>12_000_000{return Err(ObjectError::TooLarge);}
        let mut total=[0usize;2];
        for (id,g) in self.geometries.iter().enumerate(){if g.is_some(){
            let r=self.get_geometry_reservation(id)?;
            total=[total[0].checked_add(r[0]).ok_or(ObjectError::TooLarge)?,total[1].checked_add(r[1]).ok_or(ObjectError::TooLarge)?];
        }}Ok(total)
    }
    pub fn add_instance(&mut self,geometry_id:usize)->Result<usize,ObjectError>{
        if self.geometries.get(geometry_id).and_then(Option::as_ref).is_none(){return Err(ObjectError::InvalidReference);}
        let v=Some(BatchInstance{geometry_id,object:Object3D::new(),color:Color::WHITE});
        if let Some(i)=self.instances.iter().position(Option::is_none){self.instances[i]=v;return Ok(i);}
        if self.instances.len()>=self.max_instances{return Err(ObjectError::TooLarge);}
        let i=self.instances.len();self.instances.push(v);Ok(i)
    }
    /// Allocate many live instance IDs atomically. Validate all references
    /// and capacity first; scan free slots once rather than once per instance.
    pub fn add_instances(&mut self,geometry_ids:&[usize])->Result<Vec<usize>,ObjectError>{
        if self.max_instances>100_000||geometry_ids.len()>self.max_instances{return Err(ObjectError::TooLarge);}
        for &id in geometry_ids{self.validate_geometry_id(id)?;}
        let active=self.instance_count();
        if active.checked_add(geometry_ids.len()).is_none_or(|n|n>self.max_instances)||self.instances.len()>self.max_instances{return Err(ObjectError::TooLarge);}
        let free=self.instances.iter().enumerate().filter_map(|(id,slot)|slot.is_none().then_some(id)).take(geometry_ids.len()).collect::<Vec<_>>();
        let mut ids=Vec::with_capacity(geometry_ids.len());
        for (n,&geometry_id) in geometry_ids.iter().enumerate(){
            let instance=Some(BatchInstance{geometry_id,object:Object3D::new(),color:Color::WHITE});
            let id=if let Some(&id)=free.get(n){self.instances[id]=instance;id}else{let id=self.instances.len();self.instances.push(instance);id};
            ids.push(id);
        }Ok(ids)
    }
    pub fn set_matrix_at(&mut self,id:usize,matrix:Matrix4)->Result<(),ObjectError>{
        if matrix.elements.iter().any(|v|!v.is_finite())||matrix.elements[3]!=0.0||matrix.elements[7]!=0.0||matrix.elements[11]!=0.0||matrix.elements[15]!=1.0{return Err(ObjectError::InvalidParameter);}
        let v=self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?;
        v.object.matrix=matrix;v.object.matrix_auto_update=false;Ok(())
    }
    pub fn instance_count(&self)->usize{self.instances.iter().flatten().count()}
    pub fn geometry_count(&self)->usize{self.geometries.iter().flatten().count()}
    pub fn unused_vertex_count(&self)->Result<usize,ObjectError>{
        let used=self.reserved_capacity_used()?[0];
        self.max_vertices.checked_sub(used).ok_or(ObjectError::TooLarge)
    }
    pub fn unused_index_count(&self)->Result<usize,ObjectError>{
        let used=self.reserved_capacity_used()?[1];
        self.max_indices.checked_sub(used).ok_or(ObjectError::TooLarge)
    }
    pub fn get_matrix_at(&self,id:usize)->Result<Matrix4,ObjectError>{Ok(self.instances.get(id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?.object.local_matrix()?)}
    pub fn get_visible_at(&self,id:usize)->Result<bool,ObjectError>{Ok(self.instances.get(id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?.object.visible)}
    pub fn get_geometry_id_at(&self,id:usize)->Result<usize,ObjectError>{Ok(self.instances.get(id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?.geometry_id)}
    pub fn get_color_at(&self,id:usize)->Result<Color,ObjectError>{let c=self.instances.get(id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?.color;if !c.is_finite(){return Err(ObjectError::InvalidParameter);}Ok(c)}
    pub fn set_color_at(&mut self,id:usize,color:impl Into<Color>)->Result<(),ObjectError>{
        let color=color.into();if !color.is_finite(){return Err(ObjectError::InvalidParameter);}
        self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?.color=color;Ok(())
    }
    /// Replace geometry while retaining referenced stable slots and enforcing
    /// total buffer budgets before committing the replacement.
    pub fn set_geometry_at(&mut self,id:usize,geometry:BufferGeometry)->Result<(),ObjectError>{
        geometry.validate()?;
        let reservation=self.get_geometry_reservation(id)?;
        let total=self.reserved_capacity_used()?;
        if geometry.positions.len()>reservation[0]||geometry.indices.len()>reservation[1]||
           total[0]>self.max_vertices||total[1]>self.max_indices{return Err(ObjectError::TooLarge);}
        self.geometry_reservations.resize(self.geometries.len(),None);
        self.geometry_reservations[id]=Some(reservation);self.geometries[id]=Some(geometry);Ok(())
    }
    /// Build a renderer-neutral list using a caller-supplied complete batch
    /// world matrix and camera view matrix. An empty frustum slice disables
    /// culling; multiple frusta admit any intersecting view. Per-geometry
    /// local bounds are calculated at most once. Stable source IDs break
    /// equal-depth ties. No packed GPU offsets or indirect uploads.
    pub fn prepare_draws(&self,batch_world:Matrix4,camera_view:Matrix4,frusta:&[crate::Frustum],order:BatchDrawOrder)->Result<BatchDrawList,ObjectError>{
        self.prepare_draws_impl(batch_world,camera_view,frusta,order,None)
    }
    /// Native equivalent of BatchedMesh.setCustomSort. Supply a comparator
    /// for this draw plan (rather than persist an uncloneable callback on the
    /// value object). All selected items carry camera-space depth, and equal
    /// keys retain source instance order. The caller can capture camera state.
    #[doc(alias="setCustomSort")]
    pub fn prepare_draws_by(&self,batch_world:Matrix4,camera_view:Matrix4,frusta:&[crate::Frustum],mut compare:impl FnMut(&BatchDraw,&BatchDraw)->std::cmp::Ordering)->Result<BatchDrawList,ObjectError>{
        self.prepare_draws_impl(batch_world,camera_view,frusta,BatchDrawOrder::Source,Some(&mut compare))
    }
    fn prepare_draws_impl(&self,batch_world:Matrix4,camera_view:Matrix4,frusta:&[crate::Frustum],order:BatchDrawOrder,custom_sort:Option<&mut dyn FnMut(&BatchDraw,&BatchDraw)->std::cmp::Ordering>)->Result<BatchDrawList,ObjectError>{
        let affine=|m:Matrix4|m.elements.iter().all(|v|v.is_finite())&&m.elements[3]==0.0&&m.elements[7]==0.0&&m.elements[11]==0.0&&m.elements[15]==1.0;
        if !affine(batch_world)||!affine(camera_view)||frusta.len()>256||
            frusta.iter().flat_map(|f|f.planes).any(|p|!p.normal.is_finite()||p.normal==Vector3::ZERO||!p.constant.is_finite()){
            return Err(ObjectError::InvalidParameter);
        }
        if self.instances.len()>100_000||self.geometries.len()>100_000{return Err(ObjectError::TooLarge);}
        if !self.visible{return Ok(BatchDrawList::default());}
        let order=match order{BatchDrawOrder::Material=>if self.material.transparent{BatchDrawOrder::BackToFront}else{BatchDrawOrder::FrontToBack},v=>v};
        let sort=order!=BatchDrawOrder::Source||custom_sort.is_some();
        let needs_bounds=sort||!frusta.is_empty();
        let mut local_bounds=if needs_bounds{vec![None;self.geometries.len()]}else{Vec::new()};
        let mut draws=Vec::new();
        for (instance_id,instance) in self.instances.iter().enumerate(){
            let Some(instance)=instance else{continue;};if !instance.object.visible{continue;}
            let geometry_id=instance.geometry_id;
            let g=self.geometries.get(geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;
            if !instance.color.is_finite(){return Err(ObjectError::InvalidParameter);}
            let world=batch_world.multiplied(instance.object.local_matrix()?);
            if !affine(world){return Err(ObjectError::InvalidParameter);}
            let mut depth=None;
            if needs_bounds{
                let b=if let Some(b)=local_bounds[geometry_id]{b}else{
                    let b=self.get_bounding_box_at(geometry_id)?;local_bounds[geometry_id]=Some(b);b
                };
                // Transformed AABB is conservative for affine shear too.
                if !frusta.is_empty(){let bound=batch_world_bounds(b,world)?;if !frusta.iter().any(|f|batch_frustum_intersects(f,bound)){continue;}}
                if sort{depth=Some(-camera_view.transform_point(world.transform_point(b.center())?)?.z);}
            }
            draws.push(BatchDraw{instance_id,geometry_id,world_matrix:world,color:instance.color,depth,index_count:g.indices.len()});
        }
        if let Some(compare)=custom_sort{
            // Source traversal is already increasing stable instance ID.
            draws.sort_by(compare);
        }else if sort{
            draws.sort_unstable_by(|a,b|{
                let az=a.depth.unwrap_or(0.0);let bz=b.depth.unwrap_or(0.0);
                let d=if order==BatchDrawOrder::BackToFront{bz.total_cmp(&az)}else{az.total_cmp(&bz)};
                d.then_with(||a.instance_id.cmp(&b.instance_id))
            });
        }
        let mut runs:Vec<BatchDrawRun>=Vec::new();
        for (i,d) in draws.iter().enumerate(){
            if let Some(last)=runs.last_mut(){if last.geometry_id==d.geometry_id{last.count+=1;continue;}}
            runs.push(BatchDrawRun{geometry_id:d.geometry_id,start:i,count:1});
        }
        Ok(BatchDrawList{draws,runs})
    }
    /// Local batch bounds (all active instances, including invisible ones).
    pub fn compute_bounding_box(&self)->Result<Option<crate::Box3>,ObjectError>{
        let mut out=crate::Box3::default();let mut local=std::collections::BTreeMap::new();
        for i in self.instances.iter().flatten(){
            let bounds=if let Some(&b)=local.get(&i.geometry_id){b}else{
                let g=self.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;
                let b=g.compute_bounding_box().ok_or(ObjectError::InvalidParameter)?;
                let b=crate::Box3::new(b.min,b.max);local.insert(i.geometry_id,b);b
            };
            out.union(bounds.transformed(i.object.local_matrix()?)?);
        }
        Ok((!out.is_empty()).then_some(out))
    }
    pub fn set_visible_at(&mut self,id:usize,visible:bool)->Result<(),ObjectError>{self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?.object.visible=visible;Ok(())}
    pub fn set_geometry_id_at(&mut self,id:usize,geometry_id:usize)->Result<(),ObjectError>{
        if self.geometries.get(geometry_id).and_then(Option::as_ref).is_none(){return Err(ObjectError::InvalidReference);}
        self.instances.get_mut(id).and_then(Option::as_mut).ok_or(ObjectError::InvalidReference)?.geometry_id=geometry_id;Ok(())
    }
    pub fn delete_instance(&mut self,id:usize)->Result<(),ObjectError>{let v=self.instances.get_mut(id).ok_or(ObjectError::InvalidReference)?;if v.take().is_none(){return Err(ObjectError::InvalidReference);}Ok(())}
    pub fn delete_geometry(&mut self,id:usize)->Result<(),ObjectError>{if self.instances.iter().flatten().any(|i|i.geometry_id==id){return Err(ObjectError::InvalidParameter);}let v=self.geometries.get_mut(id).ok_or(ObjectError::InvalidReference)?;if v.take().is_none(){return Err(ObjectError::InvalidReference);}if let Some(r)=self.geometry_reservations.get_mut(id){*r=None;}Ok(())}
    /// Explicit cascading deletion matching the upstream geometry deletion
    /// policy, while preserving the older checked non-cascading method.
    pub fn delete_geometry_and_instances(&mut self,id:usize)->Result<(),ObjectError>{
        self.validate_geometry_id(id)?;
        for instance in &mut self.instances{if instance.as_ref().is_some_and(|i|i.geometry_id==id){*instance=None;}}
        self.delete_geometry(id)
    }
    pub fn validate_instance_id(&self,id:usize)->Result<(),ObjectError>{
        let instance=self.instances.get(id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;
        self.validate_geometry_id(instance.geometry_id)
    }
    pub fn validate_geometry_id(&self,id:usize)->Result<(),ObjectError>{
        self.geometries.get(id).and_then(Option::as_ref).map(|_|()).ok_or(ObjectError::InvalidReference)
    }
    pub fn get_bounding_box_at(&self,geometry_id:usize)->Result<crate::Box3,ObjectError>{
        let g=self.geometries.get(geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;
        let b=g.compute_bounding_box().ok_or(ObjectError::InvalidParameter)?;Ok(crate::Box3::new(b.min,b.max))
    }
    pub fn get_bounding_sphere_at(&self,geometry_id:usize)->Result<crate::Sphere,ObjectError>{
        let b=self.get_bounding_box_at(geometry_id)?;let r=b.size().length()*0.5;if !r.is_finite(){return Err(ObjectError::InvalidParameter);}Ok(crate::Sphere::new(b.center(),r))
    }
    pub fn compute_bounding_sphere(&self)->Result<Option<crate::Sphere>,ObjectError>{
        let Some(b)=self.compute_bounding_box()? else{return Ok(None);};let r=b.size().length()*0.5;
        if !r.is_finite(){return Err(ObjectError::InvalidParameter);}Ok(Some(crate::Sphere::new(b.center(),r)))
    }
    /// Resize native slot capacity without renumbering or dropping live IDs.
    pub fn set_instance_count(&mut self,max_instances:usize)->Result<(),ObjectError>{
        if max_instances==0||max_instances>100_000{return Err(ObjectError::TooLarge);}
        if self.instances.get(max_instances..).is_some_and(|slots|slots.iter().any(Option::is_some)){return Err(ObjectError::InvalidParameter);}
        self.instances.truncate(max_instances);self.max_instances=max_instances;Ok(())
    }
    pub fn set_geometry_size(&mut self,max_vertices:usize,max_indices:usize)->Result<(),ObjectError>{
        if max_vertices==0||max_vertices>4_000_000||max_indices==0||max_indices>12_000_000{return Err(ObjectError::TooLarge);}
        let [used_vertices,used_indices]=self.reserved_capacity_used()?;
        if used_vertices>max_vertices||used_indices>max_indices{return Err(ObjectError::TooLarge);}
        self.max_vertices=max_vertices;self.max_indices=max_indices;Ok(())
    }
    /// Trim only empty tail slots, retaining stable live IDs.
    pub fn optimize(&mut self){
        while self.instances.last().is_some_and(Option::is_none){self.instances.pop();}
        while self.geometries.last().is_some_and(Option::is_none){self.geometries.pop();}
        self.geometry_reservations.truncate(self.geometries.len());
    }
    pub fn clear(&mut self){self.instances.clear();self.geometries.clear();self.geometry_reservations.clear();}
    /// Explicit expansion for legacy consumers; the core batch itself retains
    /// shared geometry. Budget expanded geometry before cloning any data.
    pub fn to_group(&self)->Result<Group,ObjectError>{
        let mut total=0usize;
        for i in self.instances.iter().flatten(){let g=self.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;total=total.checked_add(g.positions.len()).filter(|&n|n<=4_000_000).ok_or(ObjectError::TooLarge)?;}
        let mut group=Group::new();group.object=self.object.clone();
        for i in self.instances.iter().flatten(){let g=self.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;let mut material=self.material.clone();if !i.color.is_finite(){return Err(ObjectError::InvalidParameter);}material.color=Color::linear(material.color.r*i.color.r,material.color.g*i.color.g,material.color.b*i.color.b);let mut mesh=Mesh::new(g.clone(),material);mesh.object=i.object.clone();mesh.layers=self.layers;mesh.cast_shadow=self.cast_shadow||i.object.cast_shadow;mesh.receive_shadow=self.receive_shadow||i.object.receive_shadow;group.add(mesh);}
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
pub enum AdditionalObject{TypedMesh(TypedMesh),TypedInstanced(TypedInstancedMesh),MultiMesh(MultiMesh),Line(LineObject),LineSegments(LineObject),LineLoop(LineObject),Points(Points),Sprite(Sprite),Lod(Lod),Batched(BatchedMesh),Clipping(ClippingGroup)}
impl AdditionalObject{
    pub fn object(&self)->&Object3D{match self{Self::TypedMesh(v)=>&v.object,Self::TypedInstanced(v)=>&v.object,Self::MultiMesh(v)=>&v.object,Self::Line(v)|Self::LineSegments(v)|Self::LineLoop(v)=>&v.object,Self::Points(v)=>&v.object,Self::Sprite(v)=>&v.object,Self::Lod(v)=>&v.object,Self::Batched(v)=>&v.object,Self::Clipping(v)=>&v.object}}
    pub fn object_mut(&mut self)->&mut Object3D{match self{Self::TypedMesh(v)=>&mut v.object,Self::TypedInstanced(v)=>&mut v.object,Self::MultiMesh(v)=>&mut v.object,Self::Line(v)|Self::LineSegments(v)|Self::LineLoop(v)=>&mut v.object,Self::Points(v)=>&mut v.object,Self::Sprite(v)=>&mut v.object,Self::Lod(v)=>&mut v.object,Self::Batched(v)=>&mut v.object,Self::Clipping(v)=>&mut v.object}}
}

/// One logical mesh node with multiple independently indexed triangle
/// primitives and their own material names. Unlike Group, this exports as a
/// single glTF node with a mesh and multiple primitives.
#[derive(Clone,Debug,PartialEq)]
pub struct MeshPrimitive{pub geometry:BufferGeometry,pub material:MeshStandardMaterial}
impl MeshPrimitive{pub fn new(geometry:BufferGeometry,material:impl Into<MeshStandardMaterial>)->Self{Self{geometry,material:material.into()}}}
#[derive(Clone,Debug,PartialEq)]
pub struct MultiMesh{pub object:Object3D,pub primitives:Vec<MeshPrimitive>}
impl MultiMesh{
    pub fn new(primitives:Vec<MeshPrimitive>)->Result<Self,ObjectError>{
        if primitives.is_empty()||primitives.len()>4096{return Err(ObjectError::InvalidParameter);}
        let mut vertices=0usize;let mut indices=0usize;
        for p in &primitives{
            p.geometry.validate()?;vertices=vertices.checked_add(p.geometry.positions.len()).filter(|&n|n<=4_000_000).ok_or(ObjectError::TooLarge)?;
            indices=indices.checked_add(p.geometry.indices.len()).filter(|&n|n<=12_000_000).ok_or(ObjectError::TooLarge)?;
        }
        Ok(Self{object:Object3D::new(),primitives})
    }
    /// Pack mesh-only group contents into a single named mesh. Child affine
    /// transforms are baked into positions, inverse-transpose normals and
    /// mirrored triangle winding. Material and vertex-color/UV data remain
    /// separate per primitive; no welding/merging by material name.
    ///
    /// `bake_root` also applies the group's own transform and leaves an
    /// identity node (useful for game assets that consume raw positions).
    /// Otherwise group metadata/transform is preserved on the packed node.
    /// Invisible subtrees, nonmesh objects and per-child render state that
    /// cannot fit the single node are explicit errors.
    pub fn pack_group(group:&Group,bake_root:bool)->Result<Self,ObjectError>{
        fn append(out:&mut Vec<MeshPrimitive>,g:&BufferGeometry,m:&MeshStandardMaterial,world:Matrix4,counter:&mut(usize,usize))->Result<(),ObjectError>{
            g.validate()?;counter.0=counter.0.checked_add(g.positions.len()).filter(|&n|n<=4_000_000).ok_or(ObjectError::TooLarge)?;
            counter.1=counter.1.checked_add(g.indices.len()).filter(|&n|n<=12_000_000).ok_or(ObjectError::TooLarge)?;
            if out.len()>=4096{return Err(ObjectError::TooLarge);}
            let mut geometry=g.clone();let e=world.elements;
            if !e.into_iter().all(f32::is_finite)||e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{return Err(ObjectError::InvalidParameter);}
            let normal_matrix=crate::Matrix3::normal_matrix(world)?;
            for p in &mut geometry.positions{*p=world.transform_point(*p)?;}
            for n in &mut geometry.normals{*n=normal_matrix.transform_vector(*n).normalized();if *n==Vector3::ZERO{return Err(ObjectError::InvalidParameter);}}
            if world.determinant_affine()?<0.0{for tri in geometry.indices.chunks_exact_mut(3){tri.swap(1,2);}}
            geometry.validate()?;out.push(MeshPrimitive::new(geometry,m.clone()));Ok(())
        }
        fn visit(node:&Node,parent:Matrix4,root:&Object3D,depth:usize,out:&mut Vec<MeshPrimitive>,counter:&mut(usize,usize))->Result<(),ObjectError>{
            if depth>=128{return Err(ObjectError::TooLarge);}
            let obj=node.object();
            if !obj.visible||obj.layers!=root.layers||obj.cast_shadow!=root.cast_shadow||obj.receive_shadow!=root.receive_shadow||obj.render_order!=root.render_order||!obj.user_data.is_empty(){return Err(ObjectError::UnsupportedFeature("per-child visibility/layers/render metadata in packed mesh"));}
            let world=parent.multiplied(obj.local_matrix()?);
            match node{
                Node::Mesh(m)=>append(out,&m.geometry,&m.material,world,counter)?,
                Node::Group(g)=>{for child in &g.children{visit(child,world,root,depth+1,out,counter)?;}}
                Node::Instanced(m)=>{for instance in &m.instances{
                    if !instance.visible||instance.layers!=root.layers||!instance.user_data.is_empty(){return Err(ObjectError::UnsupportedFeature("per-instance metadata in packed mesh"));}
                    append(out,&m.geometry,&m.material,world.multiplied(instance.local_matrix()?),counter)?;
                }}
                Node::Additional(a)=>match a.as_ref(){
                    AdditionalObject::MultiMesh(m)=>{for primitive in &m.primitives{append(out,&primitive.geometry,&primitive.material,world,counter)?;}}
                    AdditionalObject::Batched(m)=>{for i in m.instances.iter().flatten(){
                        if !i.object.visible||i.object.layers!=root.layers||!i.object.user_data.is_empty(){return Err(ObjectError::UnsupportedFeature("per-instance metadata in packed mesh"));}
                        let geometry=m.geometries.get(i.geometry_id).and_then(Option::as_ref).ok_or(ObjectError::InvalidReference)?;
                        append(out,geometry,&m.material,world.multiplied(i.object.local_matrix()?),counter)?;
                    }}
                    _=>return Err(ObjectError::UnsupportedFeature("nontriangle/LOD/clipping object in packed mesh")),
                },
                _=>return Err(ObjectError::UnsupportedFeature("nonmesh node in packed mesh")),
            }Ok(())
        }
        let start=if bake_root{group.object.local_matrix()?}else{Matrix4::new()};
        let mut primitives=Vec::new();let mut counter=(0,0);
        for child in &group.children{visit(child,start,&group.object,0,&mut primitives,&mut counter)?;}
        let mut out=Self::new(primitives)?;out.object=group.object.clone();
        if bake_root{out.object.position=Vector3::ZERO;out.object.pivot=None;out.object.rotation=crate::Euler::default();out.object.scale=Vector3::ONE;out.object.matrix=Matrix4::new();out.object.matrix_auto_update=true;}
        Ok(out)
    }
}
impl Deref for MultiMesh{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for MultiMesh{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<MultiMesh> for Node{fn from(v:MultiMesh)->Node{Node::Additional(Box::new(AdditionalObject::MultiMesh(v)))}}

/// Static typed BufferGeometry-backed mesh with indexed material groups and
/// additional vertex channels. GLB export retains supported standard channels;
/// legacy preview converts only exactly representable geometry.
#[derive(Clone,Debug,PartialEq)]
pub struct TypedMesh{
    pub object:Object3D,pub geometry:crate::BufferGeometryData,pub materials:Vec<MeshStandardMaterial>,
    /// Static morph influences in target order. Animation ownership remains separate.
    pub morph_weights:Vec<f32>,
    /// Optional authored name for each target in the same order as influences.
    pub morph_target_names:Vec<String>,
}
impl TypedMesh{
    pub fn new(geometry:crate::BufferGeometryData,materials:Vec<MeshStandardMaterial>)->Result<Self,ObjectError>{
        geometry.validate().map_err(|_|ObjectError::InvalidParameter)?;
        if materials.is_empty()||materials.len()>4096||geometry.groups.iter().any(|g|g.material_index>=materials.len()){return Err(ObjectError::InvalidParameter);}
        let morph_weights=vec![0.0;geometry.morph_target_count()];
        let morph_target_names=(0..morph_weights.len()).map(|i|i.to_string()).collect();
        Ok(Self{object:Object3D::new(),geometry,materials,morph_weights,morph_target_names})
    }
    pub fn set_morph_weights(&mut self,weights:&[f32])->Result<(),ObjectError>{
        if weights.len()!=self.geometry.morph_target_count()||weights.iter().any(|w|!w.is_finite()){return Err(ObjectError::InvalidParameter);}
        self.morph_weights=weights.to_vec();Ok(())
    }
    pub fn set_morph_target_names(&mut self,names:&[String])->Result<(),ObjectError>{
        if names.len()!=self.geometry.morph_target_count()||names.iter().any(|n|n.is_empty()||n.len()>4096){return Err(ObjectError::InvalidParameter);}
        let unique=names.iter().collect::<std::collections::BTreeSet<_>>();
        if unique.len()!=names.len(){return Err(ObjectError::InvalidParameter);}
        self.morph_target_names=names.to_vec();Ok(())
    }
    /// Stable target index in the immutable authored dictionary.
    pub fn morph_target_index(&self,name:&str)->Option<usize>{
        self.morph_target_names.iter().position(|n|n==name)
    }
    pub fn set_morph_weight(&mut self,name:&str,value:f32)->Result<(),ObjectError>{
        if !value.is_finite(){return Err(ObjectError::InvalidParameter);}
        let index=self.morph_target_index(name).ok_or(ObjectError::InvalidReference)?;
        *self.morph_weights.get_mut(index).ok_or(ObjectError::InvalidReference)?=value;Ok(())
    }
    /// Reinitializes the typed morph dictionary after replacing public geometry.
    pub fn update_morph_targets(&mut self)->Result<(),ObjectError>{
        self.geometry.validate().map_err(|_|ObjectError::InvalidParameter)?;
        let count=self.geometry.morph_target_count();
        self.morph_weights=vec![0.0;count];self.morph_target_names=(0..count).map(|i|i.to_string()).collect();
        Ok(())
    }
    #[doc(alias = "getVertexPosition")]
    pub fn get_vertex_position(&self,index:usize)->Result<Vector3,ObjectError>{
        self.geometry.get_vertex_position(index,&self.morph_weights).map_err(|_|ObjectError::InvalidParameter)
    }
    #[doc(alias = "getVertexAttribute")]
    pub fn get_vertex_attribute(&self,name:&str,index:usize)->Result<Vec<f32>,ObjectError>{
        self.geometry.get_vertex_attribute(name,index,&self.morph_weights).map_err(|_|ObjectError::InvalidParameter)
    }
    pub fn baked_geometry(&self)->Result<crate::BufferGeometryData,ObjectError>{
        self.geometry.bake_morphs(&self.morph_weights).map_err(|_|ObjectError::InvalidParameter)
    }
    pub fn to_group(&self)->Result<Group,ObjectError>{
        // Preview is a derived copy. Keep authoritative typed channels on
        // the original mesh; legacy renderer uses only UV0 and derives the
        // normal-map basis from positions/UV. A nonopaque vertex alpha would
        // change blending semantics and is not silently discarded.
        let channels:std::collections::BTreeSet<_>=self.materials.iter().flat_map(|m|m.maps.standard_channels()).collect();
        if channels.len()>1{return Err(ObjectError::UnsupportedFeature("multiple sampled UV channels in legacy preview"));}
        let channel=channels.iter().copied().next().unwrap_or(0);
        let mut materials=self.materials.clone();
        let mut data=self.baked_geometry()?;
        if channel!=0{
            let name=match channel{1=>"uv1",2=>"uv2",3=>"uv3",_=>return Err(ObjectError::InvalidParameter)};
            let uv=data.attributes.get(name).cloned().ok_or(ObjectError::InvalidReference)?;
            data.attributes.insert("uv".into(),uv);
            for mat in &mut materials{
                let m=&mut mat.maps;
                for map in [&mut m.map,&mut m.alpha_map,&mut m.normal_map,&mut m.light_map,&mut m.bump_map,&mut m.displacement_map,&mut m.ao_map,&mut m.roughness_map,&mut m.metalness_map,&mut m.emissive_map,&mut m.clearcoat_map,&mut m.clearcoat_roughness_map,&mut m.clearcoat_normal_map,&mut m.transmission_map,&mut m.thickness_map,&mut m.sheen_color_map,&mut m.sheen_roughness_map,&mut m.diffuse_roughness_map,&mut m.iridescence_map,&mut m.iridescence_thickness_map,&mut m.anisotropy_map,&mut m.specular_intensity_map,&mut m.specular_color_map]{
                    if let Some(texture)=map{let mut local=(**texture).clone();local.channel=0;*texture=std::sync::Arc::new(local);}
                }
            }
        }
        data.attributes.retain(|name,_|!matches!(name.as_str(),"tangent"|"uv1"|"uv2"|"uv3")&&!name.starts_with('_'));
        if let Some(color)=data.attributes.get("color"){
            if color.item_size()==4{
                let mut rgb=Vec::with_capacity(color.count()*3);
                for i in 0..color.count(){
                    if color.get_component(i,3).map_err(|_|ObjectError::InvalidParameter)?!=1.0{return Err(ObjectError::UnsupportedFeature("vertex alpha in legacy triangle preview"));}
                    for c in 0..3{rgb.push(color.get_component(i,c).map_err(|_|ObjectError::InvalidParameter)? as f32);}
                }
                data.attributes.insert("color".into(),crate::BufferAttribute::<f32>::new(rgb,3,false).map_err(|_|ObjectError::InvalidParameter)?.into());
            }
        }
        let mut group=data.to_material_group(&materials).map_err(|_|ObjectError::UnsupportedFeature("typed attributes not representable in legacy triangle renderer"))?;
        group.object=self.object.clone();Ok(group)
    }
}
impl Deref for TypedMesh{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for TypedMesh{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<TypedMesh> for Node{fn from(v:TypedMesh)->Node{Node::Additional(Box::new(AdditionalObject::TypedMesh(v)))}}

/// Static typed instanced geometry: one shared immutable attribute/morph
/// resource and independent matrices, weights, and color factors. The legacy
/// InstancedMesh stores only triangle data; richer typed instances explicitly
/// expand for consumers that do not yet support native per-instance morphs.
#[derive(Clone,Debug,PartialEq)]
pub struct TypedInstancedMesh{
    pub object:Object3D,
    pub geometry:std::sync::Arc<crate::BufferGeometryData>,
    pub materials:Vec<MeshStandardMaterial>,
    pub instances:Vec<Object3D>,
    pub instance_colors:std::collections::BTreeMap<usize,Color>,
    pub morph_weights:std::collections::BTreeMap<usize,Vec<f32>>,
    pub morph_target_names:Vec<String>,
}
impl TypedInstancedMesh{
    pub fn new(geometry:std::sync::Arc<crate::BufferGeometryData>,materials:Vec<MeshStandardMaterial>,count:usize)->Result<Self,ObjectError>{
        if count>100_000||materials.is_empty()||materials.len()>4096||geometry.groups.iter().any(|g|g.material_index>=materials.len()){return Err(ObjectError::InvalidParameter);}
        geometry.validate().map_err(|_|ObjectError::InvalidParameter)?;
        let morph_target_names=(0..geometry.morph_target_count()).map(|i|i.to_string()).collect();
        Ok(Self{object:Object3D::new(),geometry,materials,instances:vec![Object3D::new();count],instance_colors:Default::default(),morph_weights:Default::default(),morph_target_names})
    }
    pub fn count(&self)->usize{self.instances.len()}
    pub fn set_count(&mut self,count:usize)->Result<(),ObjectError>{
        if count>100_000{return Err(ObjectError::TooLarge);}
        self.instances.resize(count,Object3D::new());self.instance_colors.retain(|i,_|*i<count);self.morph_weights.retain(|i,_|*i<count);Ok(())
    }
    pub fn get_matrix_at(&self,index:usize)->Result<Matrix4,ObjectError>{Ok(self.instances.get(index).ok_or(ObjectError::InvalidReference)?.local_matrix()?)}
    pub fn set_matrix_at(&mut self,index:usize,matrix:Matrix4)->Result<(),ObjectError>{
        let a=matrix.elements;if a.iter().any(|v|!v.is_finite())||a[3]!=0.0||a[7]!=0.0||a[11]!=0.0||a[15]!=1.0{return Err(ObjectError::InvalidParameter);}
        let object=self.instances.get_mut(index).ok_or(ObjectError::InvalidReference)?;object.matrix=matrix;object.matrix_auto_update=false;Ok(())
    }
    pub fn get_color_at(&self,index:usize)->Result<Color,ObjectError>{
        if index>=self.count(){return Err(ObjectError::InvalidReference);}let c=self.instance_colors.get(&index).copied().unwrap_or(Color::WHITE);
        if !c.is_finite(){return Err(ObjectError::InvalidParameter);}Ok(c)
    }
    pub fn set_color_at(&mut self,index:usize,color:impl Into<Color>)->Result<(),ObjectError>{
        if index>=self.count(){return Err(ObjectError::InvalidReference);}let color=color.into();if !color.is_finite(){return Err(ObjectError::InvalidParameter);}
        if color==Color::WHITE{self.instance_colors.remove(&index);}else{self.instance_colors.insert(index,color);}Ok(())
    }
    #[doc(alias="getMorphAt")]
    pub fn get_morph_at(&self,index:usize)->Result<Vec<f32>,ObjectError>{
        if index>=self.count(){return Err(ObjectError::InvalidReference);}
        let n=self.geometry.morph_target_count();let weights=self.morph_weights.get(&index).cloned().unwrap_or_else(||vec![0.0;n]);
        if weights.len()!=n||weights.iter().any(|v|!v.is_finite()){return Err(ObjectError::InvalidParameter);}Ok(weights)
    }
    #[doc(alias="setMorphAt")]
    pub fn set_morph_at(&mut self,index:usize,weights:&[f32])->Result<(),ObjectError>{
        if index>=self.count(){return Err(ObjectError::InvalidReference);}
        if weights.len()!=self.geometry.morph_target_count()||weights.iter().any(|v|!v.is_finite()){return Err(ObjectError::InvalidParameter);}
        if weights.iter().all(|&w|w==0.0){self.morph_weights.remove(&index);}else{
            let entries=self.morph_weights.len()+usize::from(!self.morph_weights.contains_key(&index));
            if entries.checked_mul(weights.len()).filter(|&n|n<=4_000_000).is_none(){return Err(ObjectError::TooLarge);}
            self.morph_weights.insert(index,weights.to_vec());
        }Ok(())
    }
    #[doc(alias="updateMorphTargets")]
    pub fn update_morph_targets(&mut self)->Result<(),ObjectError>{
        self.geometry.validate().map_err(|_|ObjectError::InvalidParameter)?;
        self.morph_target_names=(0..self.geometry.morph_target_count()).map(|i|i.to_string()).collect();self.morph_weights.clear();Ok(())
    }
    /// A single posed vertex can be queried without duplicating any geometry.
    pub fn get_vertex_position_at(&self,instance:usize,vertex:usize)->Result<Vector3,ObjectError>{
        let weights=self.get_morph_at(instance)?;
        let position=self.geometry.get_vertex_position(vertex,&weights).map_err(|_|ObjectError::InvalidParameter)?;
        Ok(self.get_matrix_at(instance)?.transform_point(position)?)
    }
    pub fn mesh_at(&self,index:usize)->Result<TypedMesh,ObjectError>{
        let object=self.instances.get(index).ok_or(ObjectError::InvalidReference)?.clone();let color=self.get_color_at(index)?;
        let mut materials=self.materials.clone();
        for m in &mut materials{m.color=Color::linear(m.color.r*color.r,m.color.g*color.g,m.color.b*color.b);if !m.color.is_finite(){return Err(ObjectError::InvalidParameter);}}
        let mut mesh=TypedMesh::new((*self.geometry).clone(),materials)?;
        mesh.object=object;mesh.object.layers=self.object.layers;mesh.object.cast_shadow|=self.object.cast_shadow;mesh.object.receive_shadow|=self.object.receive_shadow;
        mesh.set_morph_weights(&self.get_morph_at(index)?)?;mesh.set_morph_target_names(&self.morph_target_names)?;Ok(mesh)
    }
    /// Deliberate bounded CPU expansion for existing Group exporters and
    /// previews, not a claim of GPU instancing/one-draw submission.
    pub fn to_group(&self)->Result<Group,ObjectError>{
        self.geometry.validate().map_err(|_|ObjectError::InvalidParameter)?;
        let mut scalars=self.geometry.index.as_ref().map_or(0,Vec::len);
        for a in self.geometry.attributes.values().chain(self.geometry.morph_attributes.values().flatten()){
            scalars=scalars.checked_add(a.count().checked_mul(a.item_size()).ok_or(ObjectError::TooLarge)?).ok_or(ObjectError::TooLarge)?;
        }
        if scalars.checked_mul(self.count()).filter(|&n|n<=16_000_000).is_none()||self.count().checked_mul(self.materials.len()).filter(|&n|n<=100_000).is_none(){return Err(ObjectError::TooLarge);}
        let mut group=Group::new();group.object=self.object.clone();
        for index in 0..self.count(){group.add(self.mesh_at(index)?);}
        Ok(group)
    }
}
impl Deref for TypedInstancedMesh{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for TypedInstancedMesh{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}
impl From<TypedInstancedMesh> for Node{fn from(v:TypedInstancedMesh)->Node{Node::Additional(Box::new(AdditionalObject::TypedInstanced(v)))}}
