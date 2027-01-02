//! Explicit CPU helper refresh/control adapters for the ordinary r188
//! src/helpers classes. These own or replace authored helper geometry;
//! they do not attach a mutable live scene/camera/light reference or render.
use crate::{AdditionalObject,ArrowHelper,AxesHelper,Box3Helper,BoxHelper,Camera,CameraHelper,Color,
    DirectionalLight,DirectionalLightHelper,Group,HemisphereLight,HemisphereLightHelper,
    LineSegments,Node,NodePath,ObjectError,PointLight,PointLightHelper,Scene,SpotLight,SpotLightHelper,Vector3};

fn replace_line(helper:&mut LineSegments,next:LineSegments,refresh_color:bool)->Result<(),ObjectError>{
    // Retain caller's object transform and material settings; reject
    // incompatible user-added vertex data instead of leaving it inconsistent.
    let len=next.geometry.positions.len();
    if [helper.colors.len(),helper.vertex_alpha.len(),helper.uvs.len()].into_iter().any(|n|n!=0&&n!=len){
        return Err(ObjectError::InvalidParameter);
    }
    let LineSegments(next)=next;
    if refresh_color{helper.material.color=next.material.color;}
    helper.geometry=next.geometry;helper.line_distances=next.line_distances;
    Ok(())
}
impl BoxHelper{
    /// Refresh existing native box lines from explicit caller points.
    pub fn update(helper:&mut LineSegments,points:&[Vector3])->Result<(),ObjectError>{
        let next=Self::new(points,helper.material.color)?;
        replace_line(helper,next,false)
    }
    /// Snapshot object/subtree world bounds, rather than holding a live
    /// mutable reference to the authored object.
    pub fn from_scene_at(scene:&Scene,path:&NodePath,precise:bool,color:impl Into<Color>)->Result<LineSegments,ObjectError>{
        Box3Helper::new(scene.bounding_box_at(path,precise,false)?,color)
    }
    #[doc(alias="setFromObject")]
    pub fn update_from_scene_at(helper:&mut LineSegments,scene:&Scene,path:&NodePath,precise:bool)->Result<(),ObjectError>{
        let next=Self::from_scene_at(scene,path,precise,helper.material.color)?;
        replace_line(helper,next,false)
    }
}
impl CameraHelper{
    /// Refresh the existing helper's world frustum line snapshot using the
    /// existing CameraHelper geometry implementation, not a new projection.
    pub fn update(helper:&mut LineSegments,camera:&Camera)->Result<(),ObjectError>{
        let next=Self::new(camera,helper.material.color)?;
        replace_line(helper,next,false)
    }
}
impl DirectionalLightHelper{
    pub fn update(helper:&mut Group,light:&DirectionalLight,size:f32,color:Option<Color>)->Result<(),ObjectError>{
        let next=Self::new(light,size,color)?;
        helper.children=next.children;Ok(())
    }
}
impl PointLightHelper{
    pub fn update(helper:&mut LineSegments,light:&PointLight,size:f32,color:Option<Color>)->Result<(),ObjectError>{
        let next=Self::new(light,size,color)?;
        replace_line(helper,next,true)
    }
}
impl HemisphereLightHelper{
    pub fn update(helper:&mut Group,light:&HemisphereLight,size:f32)->Result<(),ObjectError>{
        let next=Self::new(light,size)?;
        helper.children=next.children;Ok(())
    }
}
impl SpotLightHelper{
    pub fn update(helper:&mut LineSegments,light:&SpotLight,unbounded_display_length:f32,color:Option<Color>)->Result<(),ObjectError>{
        let next=Self::new(light,unbounded_display_length,color)?;
        replace_line(helper,next,true)
    }
}
impl AxesHelper{
    /// r188 setColors adapted to the native group's three uniformly-colored
    /// independent axes. Output remains ordinary line geometry.
    pub fn with_colors(size:f32,colors:[Color;3])->Result<Group,ObjectError>{
        let mut group=Self::new(size)?;
        Self::set_colors(&mut group,colors)?;
        Ok(group)
    }
    pub fn set_colors(group:&mut Group,colors:[Color;3])->Result<(),ObjectError>{
        if colors.iter().any(|c|!c.is_finite())||group.children.len()!=3{return Err(ObjectError::InvalidParameter);}
        // Validate complete helper shape before changing any child. Its
        // native class representation contains three single-segment nodes.
        if group.children.iter().any(|n|!matches!(n,Node::Additional(a)
            if matches!(a.as_ref(),AdditionalObject::LineSegments(line) if line.geometry.segment_count()==1)))
        {return Err(ObjectError::InvalidParameter);}
        for (child,color) in group.children.iter_mut().zip(colors){
            if let Node::Additional(a)=child{
                if let AdditionalObject::LineSegments(line)=a.as_mut(){line.material.color=color;}
            }
        }
        Ok(())
    }
}
/// Owned native arrow helper with explicit source parameters. A successful
/// setter rebuilds its ordinary line/cone-outline group. This avoids storing
/// dangling references or requiring the caller to recover parameter values
/// from the generated topology.
#[derive(Clone,Debug,PartialEq)]
pub struct ArrowHelperState{
    direction:Vector3,
    origin:Vector3,
    length:f32,
    head_length:f32,
    head_width:f32,
    color:Color,
    group:Group,
}
impl ArrowHelperState{
    pub fn new(direction:Vector3,origin:Vector3,length:f32,color:Color,head_length:f32,head_width:f32)->Result<Self,ObjectError>{
        if !direction.is_finite()||!color.is_finite(){return Err(ObjectError::InvalidParameter);}
        let direction=direction.normalized();
        let group=ArrowHelper::new(direction,origin,length,color,head_length,head_width)?;
        Ok(Self{direction,origin,length,head_length,head_width,color,group})
    }
    /// r188 default head dimensions: 20% of shaft-plus-head length,
    /// width 20% of the head length.
    pub fn with_default_head(direction:Vector3,origin:Vector3,length:f32,color:Color)->Result<Self,ObjectError>{
        let head_length=length*0.2;
        Self::new(direction,origin,length,color,head_length,head_length*0.2)
    }
    pub fn direction(&self)->Vector3{self.direction}
    pub fn origin(&self)->Vector3{self.origin}
    pub fn length(&self)->f32{self.length}
    pub fn head_length(&self)->f32{self.head_length}
    pub fn head_width(&self)->f32{self.head_width}
    pub fn color(&self)->Color{self.color}
    pub fn group(&self)->&Group{&self.group}
    pub fn into_group(self)->Group{self.group}
    pub fn set_direction(&mut self,direction:Vector3)->Result<&mut Self,ObjectError>{
        *self=Self::new(direction,self.origin,self.length,self.color,self.head_length,self.head_width)?;
        Ok(self)
    }
    pub fn set_origin(&mut self,origin:Vector3)->Result<&mut Self,ObjectError>{
        *self=Self::new(self.direction,origin,self.length,self.color,self.head_length,self.head_width)?;
        Ok(self)
    }
    pub fn set_length(&mut self,length:f32,head_length:Option<f32>,head_width:Option<f32>)->Result<&mut Self,ObjectError>{
        let head_length=head_length.unwrap_or(length*0.2);
        let head_width=head_width.unwrap_or(head_length*0.2);
        *self=Self::new(self.direction,self.origin,length,self.color,head_length,head_width)?;
        Ok(self)
    }
    pub fn set_color(&mut self,color:Color)->Result<&mut Self,ObjectError>{
        *self=Self::new(self.direction,self.origin,self.length,color,self.head_length,self.head_width)?;
        Ok(self)
    }
}
