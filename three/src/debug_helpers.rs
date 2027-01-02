//! Static model-space debug helpers for the r188 OctreeHelper and
//! RectAreaLightHelper addons. Ordinary owned line/mesh data only.
use crate::{BufferGeometry,Color,Group,Line,LineBasicMaterial,LineGeometry,LineSegments,MaterialSide,Matrix4,Mesh,MeshBasicMaterial,Node,ObjectError,Octree,RectAreaLight,Vector3};
use std::ops::{Deref,DerefMut};

#[derive(Clone,Debug,PartialEq)]
pub struct OctreeHelper{pub line:LineSegments}
impl OctreeHelper{
    pub fn new(tree:&Octree,color:impl Into<Color>)->Result<Self,ObjectError>{
        let color=color.into();if !color.is_finite(){return Err(ObjectError::InvalidParameter);}
        let geometry=Self::geometry(tree)?;
        let mut material=LineBasicMaterial::new(color);material.options.tone_mapped=false;
        Ok(Self{line:LineSegments::new(geometry,material)?})
    }
    fn geometry(tree:&Octree)->Result<LineGeometry,ObjectError>{
        if tree.node_count()>80_000{return Err(ObjectError::TooLarge);}
        let mut positions=Vec::new();
        for bounds in tree.subtree_boxes()?{
            let (a,b)=(bounds.min,bounds.max);
            let corners=[
                Vector3::new(b.x,b.y,b.z),Vector3::new(a.x,b.y,b.z),Vector3::new(a.x,a.y,b.z),Vector3::new(b.x,a.y,b.z),
                Vector3::new(b.x,b.y,a.z),Vector3::new(a.x,b.y,a.z),Vector3::new(a.x,a.y,a.z),Vector3::new(b.x,a.y,a.z),
            ];
            for (i,j) in [(0,1),(1,2),(2,3),(3,0),(4,5),(5,6),(6,7),(7,4),(0,4),(1,5),(2,6),(3,7)]{
                // Native octree supports degenerate flat axes. Legacy
                // LineGeometry forbids zero-length segments; omit these.
                if corners[i]!=corners[j]{positions.extend([corners[i],corners[j]]);}
            }
        }
        let indices=(0..positions.len()as u32).collect();
        let geometry=LineGeometry{positions,indices};geometry.validate()?;Ok(geometry)
    }
    /// Rebuild geometry for an edited/rebuilt tree while preserving material
    /// and the helper's authored transform.
    pub fn update(&mut self,tree:&Octree)->Result<(),ObjectError>{
        let mut replacement=LineSegments::new(Self::geometry(tree)?,self.line.material.clone())?;
        replacement.object=self.line.object.clone();self.line=replacement;Ok(())
    }
}
impl Deref for OctreeHelper{type Target=LineSegments;fn deref(&self)->&LineSegments{&self.line}}
impl DerefMut for OctreeHelper{fn deref_mut(&mut self)->&mut LineSegments{&mut self.line}}
impl From<OctreeHelper> for Node{fn from(value:OctreeHelper)->Node{value.line.into()}}

#[derive(Clone,Debug,PartialEq)]
pub struct RectAreaLightHelper{
    pub group:Group,pub color:Option<Color>,
}
impl RectAreaLightHelper{
    /// Standalone scene-root helper using the light's supplied world matrix.
    /// Rotation/translation are retained, world scale ignored. Native
    /// ownership is independent; do not parent this world-space group under
    /// the light itself. Sheared world transforms may be rejected.
    pub fn new(light:&RectAreaLight,world:Matrix4,color:Option<Color>)->Result<Self,ObjectError>{
        Ok(Self{group:Self::build(light,world,color)?,color})
    }
    fn build(light:&RectAreaLight,world:Matrix4,color:Option<Color>)->Result<Group,ObjectError>{
        if !light.width.is_finite()||!light.height.is_finite()||light.width<=0.0||light.height<=0.0||
           !light.intensity.is_finite()||light.intensity<0.0||!light.color.is_finite(){return Err(ObjectError::InvalidParameter);}
        let color=if let Some(color)=color{color}else{
            let values=light.color.to_array().map(|v|f64::from(v)*f64::from(light.intensity));
            let max=values.iter().copied().fold(1.0,f64::max);
            Color::linear((values[0]/max)as f32,(values[1]/max)as f32,(values[2]/max)as f32)
        };
        if !color.is_finite(){return Err(ObjectError::InvalidParameter);}
        let (position,rotation,_)=world.decompose()?;
        let mut group=Group::new();group.object.matrix=Matrix4::from_trs(position,rotation,Vector3::new(light.width*0.5,light.height*0.5,1.0));
        group.object.matrix_auto_update=false;
        let points=[Vector3::new(1.0,1.0,0.0),Vector3::new(-1.0,1.0,0.0),Vector3::new(-1.0,-1.0,0.0),Vector3::new(1.0,-1.0,0.0)];
        let mut outline=LineBasicMaterial::new(color);outline.options.fog=false;
        group.add(Line::new(vec![points[0],points[1],points[2],points[3],points[0]],outline)?);
        let geometry=BufferGeometry{positions:points.to_vec(),normals:vec![Vector3::Z;4],uvs:Vec::new(),colors:Vec::new(),indices:vec![0,1,2,0,2,3]};
        geometry.validate()?;
        let mut back=MeshBasicMaterial::new(color);back.options.side=MaterialSide::Back;back.options.fog=false;
        group.add(Mesh::new(geometry,back));Ok(group)
    }
    pub fn update(&mut self,light:&RectAreaLight,world:Matrix4)->Result<(),ObjectError>{
        self.group=Self::build(light,world,self.color)?;Ok(())
    }
}
impl Deref for RectAreaLightHelper{type Target=Group;fn deref(&self)->&Group{&self.group}}
impl DerefMut for RectAreaLightHelper{fn deref_mut(&mut self)->&mut Group{&mut self.group}}
impl From<RectAreaLightHelper> for Node{fn from(value:RectAreaLightHelper)->Node{value.group.into()}}
