//! Static scene-space rectangle selection inspired by Three.js r188
//! examples/jsm/interactive/SelectionBox.js. No input events or renderer.
//! Native query uses the camera's actual current projection and clip depth;
//! max_depth is an optional axial camera-space distance, not the upstream
//! perspective far-frustum corner-ray construction.
use crate::{AdditionalObject,Box3,CameraNode,ClipSpace,Matrix4,Node,NodePath,ObjectError,Scene,Vector2,Vector3};
const MAX_NODES:usize=100_000;
const MAX_POINTS:usize=4_000_000;
const MAX_HITS:usize=100_000;
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct SelectionHit{
    pub path:NodePath,
    pub instance_id:Option<usize>,
    /// Distinguish a BatchedMesh slot from an InstancedMesh index.
    pub batched:bool,
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SelectionBox{
    pub start:Vector2,pub end:Vector2,
    pub max_depth:Option<f32>,pub visible_only:bool,
}
impl SelectionBox{
    pub fn new(start:Vector2,end:Vector2)->Self{Self{start,end,max_depth:None,visible_only:false}}
    /// Select center points of ordinary mesh/line/point bounds and instance
    /// origins. Authored child order and increasing instance indices retained.
    /// Scene path handles are valid until a hierarchy edit changes indices.
    /// This is center selection, not partial triangle intersection/occlusion.
    pub fn select(self,camera:&CameraNode,scene:&Scene)->Result<Vec<SelectionHit>,ObjectError>{
        if !self.start.is_finite()||!self.end.is_finite()||
           self.max_depth.is_some_and(|v|!v.is_finite()||v<=0.0){return Err(ObjectError::InvalidParameter);}
        let camera=camera.camera();let view=camera.view_matrix()?;
        let projection=camera.projection_matrix;
        if projection.elements.iter().any(|x|!x.is_finite()){return Err(ObjectError::InvalidParameter);}
        let mut query=Query{selection:self,view,projection,clip:camera.clip_space,nodes:0,points:0,hits:Vec::new()};
        for(i,node)in scene.children.iter().enumerate(){query.visit(node,Matrix4::new(),&mut NodePath(vec![i]))?;}
        Ok(query.hits)
    }
}
struct Query{selection:SelectionBox,view:Matrix4,projection:Matrix4,clip:ClipSpace,nodes:usize,points:usize,hits:Vec<SelectionHit>}
impl Query{
    fn budget(&mut self,count:usize)->Result<(),ObjectError>{
        self.points=self.points.checked_add(count).filter(|&n|n<=MAX_POINTS).ok_or(ObjectError::TooLarge)?;Ok(())
    }
    fn point(&mut self,path:&NodePath,world:Matrix4,point:Vector3,instance_id:Option<usize>,batched:bool)->Result<(),ObjectError>{
        self.budget(1)?;
        let point=self.view.transform_point(world.transform_point(point)?)?;
        if point.z>0.0||self.selection.max_depth.is_some_and(|deep|-point.z>deep){return Ok(());}
        // Perspective projection at the camera plane is undefined. It is
        // outside the admitted positive-near selection volume.
        if point.z==0.0&&self.projection.elements[15]==0.0{return Ok(());}
        let projected=self.projection.transform_point(point)?;
        let depth_min=if self.clip==ClipSpace::OpenGl{-1.0}else{0.0};
        let (a,b)=(self.selection.start,self.selection.end);
        if projected.z>=depth_min&&projected.z<=1.0&&projected.x>=a.x.min(b.x)&&projected.x<=a.x.max(b.x)&&projected.y>=a.y.min(b.y)&&projected.y<=a.y.max(b.y){
            if self.hits.len()>=MAX_HITS{return Err(ObjectError::TooLarge);}
            self.hits.push(SelectionHit{path:path.clone(),instance_id,batched});
        }Ok(())
    }
    fn positions_center(&mut self,positions:&[Vector3])->Result<Option<Vector3>,ObjectError>{
        self.budget(positions.len())?;
        if positions.iter().any(|v|!v.is_finite()){return Err(ObjectError::InvalidParameter);}
        let bounds=Box3::from_points(positions);Ok((!bounds.is_empty()).then(||bounds.center()))
    }
    fn visit(&mut self,node:&Node,parent:Matrix4,path:&mut NodePath)->Result<(),ObjectError>{
        self.nodes=self.nodes.checked_add(1).filter(|&n|n<=MAX_NODES).ok_or(ObjectError::TooLarge)?;
        if path.0.len()>128{return Err(ObjectError::TooLarge);}
        if self.selection.visible_only&&!node.object().visible{return Ok(());}
        let world=parent.multiplied(node.object().local_matrix()?);
        let center=match node{
            Node::Mesh(mesh)=>self.positions_center(&mesh.geometry.positions)?,
            Node::Instanced(mesh)=>{
                if mesh.instances.len()>MAX_NODES{return Err(ObjectError::TooLarge);}
                for (i,instance) in mesh.instances.iter().enumerate(){
                    if !self.selection.visible_only||instance.visible{self.point(path,world.multiplied(instance.local_matrix()?),Vector3::ZERO,Some(i),false)?;}
                }None
            }
            Node::Additional(object)=>match object.as_ref(){
                AdditionalObject::TypedMesh(mesh)=>{
                    self.budget(mesh.geometry.vertex_count().map_err(|_|ObjectError::InvalidParameter)?)?;
                    let sphere=mesh.geometry.compute_bounding_sphere().map_err(|_|ObjectError::InvalidParameter)?;
                    (!sphere.is_empty()).then_some(sphere.center)
                }
                AdditionalObject::TypedInstanced(mesh)=>{
                    if mesh.instances.len()>MAX_NODES{return Err(ObjectError::TooLarge);}
                    for(i,instance)in mesh.instances.iter().enumerate(){
                        if !self.selection.visible_only||instance.visible{self.point(path,world.multiplied(instance.local_matrix()?),Vector3::ZERO,Some(i),false)?;}
                    }None
                }
                AdditionalObject::Batched(mesh)=>{
                    if mesh.instances.len()>MAX_NODES{return Err(ObjectError::TooLarge);}
                    for(i,slot)in mesh.instances.iter().enumerate(){
                        if let Some(instance)=slot{
                            mesh.validate_instance_id(i)?;
                            if !self.selection.visible_only||instance.object.visible{self.point(path,world.multiplied(instance.object.local_matrix()?),Vector3::ZERO,Some(i),true)?;}
                        }
                    }None
                }
                AdditionalObject::Line(line)|AdditionalObject::LineSegments(line)|AdditionalObject::LineLoop(line)=>self.positions_center(&line.geometry.positions)?,
                AdditionalObject::Points(points)=>self.positions_center(&points.geometry.positions)?,
                AdditionalObject::MultiMesh(mesh)=>{
                    let mut bounds=Box3::default();
                    for primitive in &mesh.primitives{
                        self.budget(primitive.geometry.positions.len())?;
                        for &p in &primitive.geometry.positions{if !p.is_finite(){return Err(ObjectError::InvalidParameter);}bounds.expand_by_point(p);}
                    }
                    (!bounds.is_empty()).then(||bounds.center())
                }
                AdditionalObject::Lod(_)|AdditionalObject::Clipping(_)|AdditionalObject::Sprite(_)=>None,
            },
            Node::Group(_)|Node::Camera(_)|Node::Light(_)=>None,
        };
        if let Some(center)=center{self.point(path,world,center,None,false)?;}
        for(i,child)in node.children().iter().enumerate(){path.0.push(i);self.visit(child,world,path)?;let _=path.0.pop();}
        Ok(())
    }
}
