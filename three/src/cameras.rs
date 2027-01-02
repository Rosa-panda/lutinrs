//! Camera projection foundations from Three.js r188 API contracts.
//! Matrices are right-handed; perspective FOV is degrees (matching Three.js).

use crate::{ClipSpace,Euler,EulerOrder,MathError,Matrix3,Matrix4,Object3D,Quaternion,Ray,Vector2,Vector3};
use std::ops::{Deref,DerefMut};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ViewOffset {
    pub full_width:u32, pub full_height:u32,
    pub offset_x:u32, pub offset_y:u32,
    pub width:u32, pub height:u32,
}
impl ViewOffset {
    pub fn validate(self)->Result<(),MathError>{
        if self.full_width==0||self.full_height==0||self.width==0||self.height==0
            ||self.offset_x.checked_add(self.width).is_none_or(|n|n>self.full_width)
            ||self.offset_y.checked_add(self.height).is_none_or(|n|n>self.full_height)
        {return Err(MathError::InvalidParameter);}
        Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct Camera {
    pub object:Object3D,
    pub up:Vector3,
    pub projection_matrix:Matrix4,
    pub projection_matrix_inverse:Matrix4,
    pub clip_space:ClipSpace,
    pub reversed_depth:bool,
}
impl Default for Camera {
    fn default()->Self{Self{object:Object3D::new(),up:Vector3::Y,projection_matrix:Matrix4::new(),projection_matrix_inverse:Matrix4::new(),clip_space:ClipSpace::OpenGl,reversed_depth:false}}
}
impl Camera {
    pub fn new()->Self{Self::default()}
    pub fn world_matrix(&self)->Matrix4{if self.matrix_auto_update{self.object.composed_matrix()}else{self.matrix}}
    pub fn view_matrix(&self)->Result<Matrix4,MathError>{self.world_matrix().inverted()}
    pub fn get_world_direction(&self)->Vector3{self.world_matrix().transform_direction(Vector3::Z*(-1.0))}
    pub fn get_world_direction_with_parent(&self,parent:Matrix4)->Vector3{parent.multiplied(self.world_matrix()).transform_direction(Vector3::Z*(-1.0))}
    #[doc(alias="lookAt")]
    pub fn look_at(&mut self,target:Vector3)->Result<&mut Self,MathError>{
        if !self.matrix_auto_update{return Err(MathError::UnsupportedFeature("camera look_at requires editable TRS"));}
        if !target.is_finite()||!self.position.is_finite()||!self.up.is_finite(){return Err(MathError::NonFinite);}
        let back=(self.object.effective_position()?-target).normalized();let right=self.up.cross(back).normalized();let up=back.cross(right);
        if back==Vector3::ZERO||right==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        let q=Quaternion::from_rotation_matrix(Matrix3::from_array([right.x,right.y,right.z,up.x,up.y,up.z,back.x,back.y,back.z]))?;
        self.rotation=Euler::from_quaternion_order(q,EulerOrder::XYZ);
        Ok(self)
    }
    fn set_projection(&mut self,m:Matrix4)->Result<(),MathError>{
        let inverse=m.inverted()?;self.projection_matrix=m;self.projection_matrix_inverse=inverse;Ok(())
    }
    pub fn project(&self,world:Vector3)->Result<Vector3,MathError>{
        self.projection_matrix.multiplied(self.view_matrix()?).transform_point(world)
    }
    pub fn unproject(&self,ndc:Vector3)->Result<Vector3,MathError>{
        self.world_matrix().multiplied(self.projection_matrix_inverse).transform_point(ndc)
    }
    fn ray_with_world(&self,ndc:Vector2,world:Matrix4,perspective:bool)->Result<Ray,MathError>{
        if !ndc.is_finite(){return Err(MathError::NonFinite);}
        if perspective{
            let local=self.projection_matrix_inverse.transform_point(Vector3::new(ndc.x,ndc.y,self.near_z()))?;
            let origin=world.transform_point(Vector3::ZERO)?;
            let point=world.transform_point(local)?;
            if point==origin{return Err(MathError::InvalidParameter);}
            Ok(Ray::new(origin,point-origin))
        }else{
            // Three's orthographic ray originates on the camera plane (z=0),
            // not at the near clipping plane. Project that plane to NDC to
            // respect both coordinate systems and reversed depth.
            let z=self.projection_matrix.transform_point(Vector3::ZERO)?.z;
            let local=self.projection_matrix_inverse.transform_point(Vector3::new(ndc.x,ndc.y,z))?;
            let origin=world.transform_point(local)?;
            let direction=world.transform_direction(Vector3::Z*(-1.0));
            if direction==Vector3::ZERO||!direction.is_finite(){return Err(MathError::InvalidParameter);}
            Ok(Ray::new(origin,direction))
        }
    }
    fn near_z(&self)->f32{match (self.clip_space,self.reversed_depth){(_,true)=>1.0,(ClipSpace::OpenGl,false)=>-1.0,(ClipSpace::ZeroToOne,false)=>0.0}}
}
impl Deref for Camera{type Target=Object3D;fn deref(&self)->&Object3D{&self.object}}
impl DerefMut for Camera{fn deref_mut(&mut self)->&mut Object3D{&mut self.object}}

#[derive(Clone,Debug,PartialEq)]
pub struct PerspectiveCamera{
    pub camera:Camera,
    pub fov:f32,pub aspect:f32,pub near:f32,pub far:f32,
    pub zoom:f32,pub focus:f32,pub film_gauge:f32,pub film_offset:f32,
    pub view:Option<ViewOffset>,
}
impl Default for PerspectiveCamera{fn default()->Self{Self::new(50.0,1.0,0.1,2000.0)}}
impl PerspectiveCamera{
    pub fn new(fov:f32,aspect:f32,near:f32,far:f32)->Self{Self::try_new(fov,aspect,near,far).expect("valid perspective camera")}
    pub fn try_new(fov:f32,aspect:f32,near:f32,far:f32)->Result<Self,MathError>{
        let mut camera=Self{camera:Camera::new(),fov,aspect,near,far,zoom:1.0,focus:10.0,film_gauge:35.0,film_offset:0.0,view:None};
        camera.update_projection_matrix()?;Ok(camera)
    }
    pub fn film_width(&self)->f32{self.film_gauge*self.aspect.min(1.0)}
    pub fn film_height(&self)->f32{self.film_gauge/self.aspect.max(1.0)}
    pub fn focal_length(&self)->f32{0.5*self.film_height()/(0.5*self.fov.to_radians()).tan()}
    pub fn set_focal_length(&mut self,focal_length:f32)->Result<(),MathError>{
        if !focal_length.is_finite()||focal_length<=0.0{return Err(MathError::InvalidParameter);}
        self.fov=(2.0*(0.5*self.film_height()/focal_length).atan()).to_degrees();
        self.update_projection_matrix()
    }
    pub fn effective_fov(&self)->f32{(2.0*((0.5*self.fov.to_radians()).tan()/self.zoom).atan()).to_degrees()}
    pub fn set_view_offset(&mut self,view:ViewOffset)->Result<(),MathError>{
        view.validate()?;self.aspect=view.full_width as f32/view.full_height as f32;self.view=Some(view);self.update_projection_matrix()
    }
    pub fn clear_view_offset(&mut self)->Result<(),MathError>{self.view=None;self.update_projection_matrix()}
    fn frustum(&self)->Result<[f32;4],MathError>{
        if ![self.fov,self.aspect,self.near,self.far,self.zoom,self.film_gauge,self.film_offset].into_iter().all(f32::is_finite)
            ||self.fov<=0.0||self.fov>=180.0||self.aspect<=0.0||self.zoom<=0.0||self.film_gauge<=0.0||self.near<=0.0||self.far<=self.near{return Err(MathError::InvalidParameter);}
        let mut top=self.near*(0.5*self.fov.to_radians()).tan()/self.zoom;
        let mut height=2.0*top;let mut width=self.aspect*height;let mut left= -0.5*width;
        if let Some(v)=self.view{v.validate()?;left+=v.offset_x as f32*width/v.full_width as f32;top-=v.offset_y as f32*height/v.full_height as f32;width*=v.width as f32/v.full_width as f32;height*=v.height as f32/v.full_height as f32;}
        left+=self.near*self.film_offset/self.film_width();
        Ok([left,left+width,top,top-height])
    }
    #[doc(alias="updateProjectionMatrix")]
    pub fn update_projection_matrix(&mut self)->Result<(),MathError>{
        let [l,r,t,b]=self.frustum()?;
        let m=Matrix4::perspective(l,r,t,b,self.near,self.far,self.clip_space,self.reversed_depth)?;
        self.camera.set_projection(m)
    }
    pub fn ray_from_ndc(&self,ndc:Vector2)->Result<Ray,MathError>{self.camera.ray_with_world(ndc,self.camera.world_matrix(),true)}
    pub fn ray_from_ndc_with_world(&self,ndc:Vector2,world:Matrix4)->Result<Ray,MathError>{self.camera.ray_with_world(ndc,world,true)}
    /// Camera-local XY rectangle on plane z=-distance.
    pub fn view_bounds(&self,distance:f32)->Result<crate::Box2,MathError>{
        if !distance.is_finite()||distance<=0.0{return Err(MathError::InvalidParameter);}
        let [l,r,t,b]=self.frustum()?;let factor=distance/self.near;
        Ok(crate::Box2::new(Vector2::new(l*factor,b*factor),Vector2::new(r*factor,t*factor)))
    }
    pub fn view_size(&self,distance:f32)->Result<Vector2,MathError>{
        if !distance.is_finite()||distance<=0.0{return Err(MathError::InvalidParameter);}
        let [l,r,t,b]=self.frustum()?;Ok(Vector2::new((r-l)*distance/self.near,(t-b)*distance/self.near))
    }
}
impl Deref for PerspectiveCamera{type Target=Camera;fn deref(&self)->&Camera{&self.camera}}
impl DerefMut for PerspectiveCamera{fn deref_mut(&mut self)->&mut Camera{&mut self.camera}}

#[derive(Clone,Debug,PartialEq)]
pub struct OrthographicCamera{
    pub camera:Camera,
    pub left:f32,pub right:f32,pub top:f32,pub bottom:f32,pub near:f32,pub far:f32,pub zoom:f32,
    pub view:Option<ViewOffset>,
}
impl Default for OrthographicCamera{fn default()->Self{Self::new(-1.0,1.0,1.0,-1.0,0.1,2000.0)}}
impl OrthographicCamera{
    pub fn new(left:f32,right:f32,top:f32,bottom:f32,near:f32,far:f32)->Self{Self::try_new(left,right,top,bottom,near,far).expect("valid orthographic camera")}
    pub fn try_new(left:f32,right:f32,top:f32,bottom:f32,near:f32,far:f32)->Result<Self,MathError>{
        let mut camera=Self{camera:Camera::new(),left,right,top,bottom,near,far,zoom:1.0,view:None};camera.update_projection_matrix()?;Ok(camera)
    }
    pub fn set_view_offset(&mut self,view:ViewOffset)->Result<(),MathError>{view.validate()?;self.view=Some(view);self.update_projection_matrix()}
    pub fn clear_view_offset(&mut self)->Result<(),MathError>{self.view=None;self.update_projection_matrix()}
    #[doc(alias="updateProjectionMatrix")]
    pub fn update_projection_matrix(&mut self)->Result<(),MathError>{
        if !self.zoom.is_finite()||self.zoom<=0.0{return Err(MathError::InvalidParameter);}
        let dx=(self.right-self.left)/(2.0*self.zoom);let dy=(self.top-self.bottom)/(2.0*self.zoom);
        let cx=(self.right+self.left)*0.5;let cy=(self.top+self.bottom)*0.5;
        let(mut l,mut r,mut t,mut b)=(cx-dx,cx+dx,cy+dy,cy-dy);
        if let Some(v)=self.view{v.validate()?;let sx=(r-l)/v.full_width as f32;let sy=(t-b)/v.full_height as f32;l+=sx*v.offset_x as f32;r=l+sx*v.width as f32;t-=sy*v.offset_y as f32;b=t-sy*v.height as f32;}
        let m=Matrix4::orthographic(l,r,t,b,self.near,self.far,self.clip_space,self.reversed_depth)?;
        self.camera.set_projection(m)
    }
    pub fn ray_from_ndc(&self,ndc:Vector2)->Result<Ray,MathError>{self.camera.ray_with_world(ndc,self.camera.world_matrix(),false)}
    pub fn ray_from_ndc_with_world(&self,ndc:Vector2,world:Matrix4)->Result<Ray,MathError>{self.camera.ray_with_world(ndc,world,false)}
}
impl Deref for OrthographicCamera{type Target=Camera;fn deref(&self)->&Camera{&self.camera}}
impl DerefMut for OrthographicCamera{fn deref_mut(&mut self)->&mut Camera{&mut self.camera}}

#[derive(Clone,Debug,PartialEq)]
pub struct StereoCamera{
    pub aspect:f32,pub eye_sep:f32,pub camera_l:PerspectiveCamera,pub camera_r:PerspectiveCamera,
}
impl Default for StereoCamera{fn default()->Self{Self{aspect:1.0,eye_sep:0.064,camera_l:PerspectiveCamera::default(),camera_r:PerspectiveCamera::default()}}}
impl StereoCamera{
    pub fn new()->Self{Self::default()}
    pub fn update(&mut self,camera:&PerspectiveCamera)->Result<(),MathError>{
        if !self.aspect.is_finite()||self.aspect<=0.0||!self.eye_sep.is_finite()||self.eye_sep<0.0||!camera.focus.is_finite()||camera.focus<=0.0{return Err(MathError::InvalidParameter);}
        let mut base=camera.clone();base.aspect*=self.aspect;base.update_projection_matrix()?;
        let [l,r,t,b]=base.frustum()?;let world=base.camera.world_matrix();let right=world.transform_direction(Vector3::X);
        if right==Vector3::ZERO||!right.is_finite(){return Err(MathError::InvalidParameter);}
        let origin=world.transform_point(Vector3::ZERO)?;
        let half=self.eye_sep*0.5;let offset=half*base.near/base.focus;
        let mut a=base.clone();let mut c=base;
        a.pivot=None;c.pivot=None;a.position=origin-right*half;c.position=origin+right*half;
        if !a.matrix_auto_update{let p=a.position;let q=c.position;a.matrix.set_position(p);c.matrix.set_position(q);}
        let ap=Matrix4::perspective(l+offset,r+offset,t,b,a.near,a.far,a.clip_space,a.reversed_depth)?;
        let cp=Matrix4::perspective(l-offset,r-offset,t,b,c.near,c.far,c.clip_space,c.reversed_depth)?;
        a.camera.set_projection(ap)?;c.camera.set_projection(cp)?;
        self.camera_l=a;self.camera_r=c;Ok(())
    }
}

/// Three.js ArrayCamera's parent perspective and ordered subcameras.
/// Viewports use integer [x,y,width,height] framebuffer pixels, bottom-left
/// origin. No renderer or device-bound multiview resources are owned here.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct ArrayCamera {
    pub base:PerspectiveCamera,
    pub cameras:Vec<PerspectiveCamera>,
    pub viewports:Vec<[u32;4]>,
    pub per_camera_frustum_culled:bool,
}
impl ArrayCamera{
    /// Existing callers can build the camera list first, then set viewports.
    pub fn new(cameras:Vec<PerspectiveCamera>)->Self{Self{cameras,..Self::default()}}
    fn validate_viewports(&self,viewports:&[[u32;4]])->Result<(),MathError>{
        if viewports.len()!=self.cameras.len()||viewports.len()>1024{return Err(MathError::InvalidParameter);}
        for &[x,y,w,h] in viewports{
            if w==0||h==0||x.checked_add(w).is_none()||y.checked_add(h).is_none(){return Err(MathError::InvalidParameter);}
        }Ok(())
    }
    pub fn set_viewports(&mut self,viewports:Vec<[u32;4]>)->Result<&mut Self,MathError>{
        self.validate_viewports(&viewports)?;self.viewports=viewports;Ok(self)
    }
    /// Map a framebuffer position to one subcamera's NDC rectangle. Use
    /// half-open edges, allowing a shared seam to belong to exactly one
    /// adjacent viewport. Overlapping viewports can both accept a point.
    pub fn viewport_ndc(&self,index:usize,pixel:Vector2)->Result<Option<Vector2>,MathError>{
        self.validate_viewports(&self.viewports)?;
        if !pixel.is_finite(){return Err(MathError::NonFinite);}
        let &[x,y,w,h]=self.viewports.get(index).ok_or(MathError::InvalidParameter)?;
        let (px,py)=(f64::from(pixel.x)-f64::from(x),f64::from(pixel.y)-f64::from(y));
        if px<0.0||py<0.0||px>=f64::from(w)||py>=f64::from(h){return Ok(None);}
        Ok(Some(Vector2::new((2.0*px/f64::from(w)-1.0)as f32,(2.0*py/f64::from(h)-1.0)as f32)))
    }
    /// Generate an ordinary scene ray from a point inside a selected view.
    pub fn ray_from_viewport(&self,index:usize,pixel:Vector2)->Result<Option<Ray>,MathError>{
        let Some(ndc)=self.viewport_ndc(index,pixel)?else{return Ok(None);};
        Ok(Some(self.cameras[index].ray_from_ndc(ndc)?))
    }
    /// Frustum culling selection for a world-space box. The common camera
    /// gates all views when per-camera culling is off. When enabled, each
    /// subcamera independently tests the box, returning authored indices.
    /// A renderer's own object visibility/layers are still separate.
    pub fn visible_views(&self,bounds:crate::Box3)->Result<Vec<usize>,MathError>{
        self.validate_viewports(&self.viewports)?;
        if bounds.is_empty(){return Ok(Vec::new());}
        if !bounds.min.is_finite()||!bounds.max.is_finite(){return Err(MathError::NonFinite);}
        let intersects=|camera:&Camera|->Result<bool,MathError>{
            let matrix=camera.projection_matrix.multiplied(camera.view_matrix()?);
            Ok(crate::Frustum::from_projection_matrix(matrix,camera.clip_space)?.intersects_box(bounds))
        };
        if !self.per_camera_frustum_culled{return Ok(if intersects(&self.base.camera)?{(0..self.cameras.len()).collect()}else{Vec::new()});}
        let mut visible=Vec::new();
        for (index,camera) in self.cameras.iter().enumerate(){if intersects(&camera.camera)?{visible.push(index);}}Ok(visible)
    }
}
impl Deref for ArrayCamera{type Target=PerspectiveCamera;fn deref(&self)->&PerspectiveCamera{&self.base}}
impl DerefMut for ArrayCamera{fn deref_mut(&mut self)->&mut PerspectiveCamera{&mut self.base}}

#[derive(Clone,Debug,PartialEq)]
pub struct CubeCamera{pub cameras:[PerspectiveCamera;6],pub position:Vector3}
impl CubeCamera{
    /// Six right-handed faces in +X,-X,+Y,-Y,+Z,-Z order; no GPU render target
    /// or texture capture is attached in the portable foundation.
    pub fn new(near:f32,far:f32)->Result<Self,MathError>{
        let base=PerspectiveCamera::try_new(90.0,1.0,near,far)?;
        let mut camera=Self{cameras:std::array::from_fn(|_|base.clone()),position:Vector3::ZERO};
        camera.update()?;Ok(camera)
    }
    pub fn update(&mut self)->Result<(),MathError>{
        let dirs=[Vector3::X,Vector3::X*(-1.0),Vector3::Y,Vector3::Y*(-1.0),Vector3::Z,Vector3::Z*(-1.0)];
        let ups=[Vector3::Y*(-1.0),Vector3::Y*(-1.0),Vector3::Z,Vector3::Z*(-1.0),Vector3::Y*(-1.0),Vector3::Y*(-1.0)];
        for (i,c) in self.cameras.iter_mut().enumerate(){c.pivot=None;c.position=self.position;c.up=ups[i];c.look_at(self.position+dirs[i])?;}Ok(())
    }
}


#[derive(Clone,Debug,PartialEq)]
pub enum CameraNode {
    Perspective(PerspectiveCamera),
    Orthographic(OrthographicCamera),
}
impl CameraNode{
    pub fn camera(&self)->&Camera{match self{Self::Perspective(c)=>&c.camera,Self::Orthographic(c)=>&c.camera}}
    pub fn camera_mut(&mut self)->&mut Camera{match self{Self::Perspective(c)=>&mut c.camera,Self::Orthographic(c)=>&mut c.camera}}
    pub fn ray_from_ndc(&self,position:Vector2)->Result<Ray,MathError>{match self{Self::Perspective(c)=>c.ray_from_ndc(position),Self::Orthographic(c)=>c.ray_from_ndc(position)}}
    pub fn ray_from_ndc_with_world(&self,position:Vector2,world:Matrix4)->Result<Ray,MathError>{
        match self{Self::Perspective(c)=>c.ray_from_ndc_with_world(position,world),Self::Orthographic(c)=>c.ray_from_ndc_with_world(position,world)}
    }
}
impl From<PerspectiveCamera> for crate::Node{fn from(c:PerspectiveCamera)->Self{Self::Camera(Box::new(CameraNode::Perspective(c)))}}
impl From<OrthographicCamera> for crate::Node{fn from(c:OrthographicCamera)->Self{Self::Camera(Box::new(CameraNode::Orthographic(c)))}}
