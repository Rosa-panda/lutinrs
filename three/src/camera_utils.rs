//! Portable r188 CameraUtils.frameCorners (off-axis perspective).
//! Reference: examples/jsm/utils/CameraUtils.js at the pinned r188 commit.
//! All inputs describe a rectangle in the camera's parentless coordinate
//! frame. Native clip-space selection remains explicit.
use crate::{Euler,EulerOrder,MathError,Matrix3,Matrix4,PerspectiveCamera,Quaternion,Vector3};

pub struct CameraUtils;
impl CameraUtils{
    /// Match a perspective camera's image plane to an arbitrary rectangular
    /// display given its bottom-left, bottom-right and top-left corners.
    /// The eye is the camera's authored position. Like the upstream addon,
    /// do not call update_projection_matrix afterwards unless the custom
    /// off-axis projection is intentionally being replaced.
    ///
    /// Native restriction: use parentless editable unit-scale camera TRS
    /// without pivot. Skew/degenerate quads and a screen behind the eye are
    /// rejected before mutating camera state. No rendering/device required.
    #[doc(alias="frameCorners")]
    pub fn frame_corners(camera:&mut PerspectiveCamera,bottom_left:Vector3,bottom_right:Vector3,top_left:Vector3,estimate_view_frustum:bool)->Result<(),MathError>{
        if !camera.matrix_auto_update||camera.pivot.is_some()||camera.scale!=Vector3::ONE{return Err(MathError::InvalidParameter);}
        if !bottom_left.is_finite()||!bottom_right.is_finite()||!top_left.is_finite()||!camera.position.is_finite(){return Err(MathError::NonFinite);}
        let horizontal=bottom_right-bottom_left;let vertical=top_left-bottom_left;
        let (width,height)=(horizontal.length(),vertical.length());
        if width<=0.0||height<=0.0||!width.is_finite()||!height.is_finite(){return Err(MathError::InvalidParameter);}
        let right=horizontal.normalized();let up=vertical.normalized();
        if right.dot(up).abs()>1e-5{return Err(MathError::InvalidParameter);}
        let back=right.cross(up).normalized();
        if back==Vector3::ZERO||!back.is_finite(){return Err(MathError::InvalidParameter);}
        // Reconstruct the orthogonal up axis from the plane basis to avoid
        // storing a nonrotation due to ordinary floating-point roundoff.
        let camera_up=back.cross(right).normalized();
        let va=bottom_left-camera.position;let vb=bottom_right-camera.position;let vc=top_left-camera.position;
        let distance=-va.dot(back);
        if !distance.is_finite()||distance<=0.0{return Err(MathError::InvalidParameter);}
        let factor=camera.near/distance;
        let left=right.dot(va)*factor;let right_edge=right.dot(vb)*factor;
        let bottom=camera_up.dot(va)*factor;let top=camera_up.dot(vc)*factor;
        let projection=Matrix4::perspective(left,right_edge,top,bottom,camera.near,camera.far,camera.clip_space,camera.reversed_depth)?;
        let inverse=projection.inverted()?;
        let rotation=Quaternion::from_rotation_matrix(Matrix3::from_array([
            right.x,right.y,right.z,camera_up.x,camera_up.y,camera_up.z,back.x,back.y,back.z
        ]))?;
        let rotation=Euler::from_quaternion_order(rotation,EulerOrder::XYZ);
        let fov=if estimate_view_frustum{
            if !camera.aspect.is_finite()||camera.aspect<=0.0{return Err(MathError::InvalidParameter);}
            let angle=((width+height)/va.length()).atan().to_degrees()/camera.aspect.min(1.0);
            if !angle.is_finite()||angle<=0.0{return Err(MathError::InvalidParameter);}Some(angle)
        }else{None};
        if !rotation.is_finite()||projection.elements.iter().chain(inverse.elements.iter()).any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        camera.rotation=rotation;camera.projection_matrix=projection;camera.projection_matrix_inverse=inverse;
        if let Some(fov)=fov{camera.fov=fov;}
        Ok(())
    }
}
