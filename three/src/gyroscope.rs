//! Static world-transform calculation for the ordinary r188
//! examples/jsm/misc/Gyroscope.js updateMatrixWorld operation.
//! Source ef8cc6431ec0caea30aa9326dcf5d55d83f77391.
//! No live scene graph, device gyroscope or matrix algorithm implementation.
use crate::{MathError,Matrix4,Object3D};

pub struct Gyroscope;
impl Gyroscope{
    /// Follow the world position and scale produced by parent * local, but
    /// use the local rotation as the world rotation. With no parent the
    /// finite local matrix is returned unchanged, as in r188.
    /// With a parent, both matrices use the existing native checked
    /// decomposition contract; unsupported shear/singularity fails.
    pub fn world_matrix(local:Matrix4,parent:Option<Matrix4>)->Result<Matrix4,MathError>{
        if local.elements.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        let Some(parent)=parent else{return Ok(local);};
        if parent.elements.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        let combined=parent.multiplied(local);
        let (translation,_,scale)=combined.decompose()?;
        let (_,rotation,_)=local.decompose()?;
        let result=Matrix4::from_trs(translation,rotation,scale);
        if result.elements.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        Ok(result)
    }
    /// Use the caller's authored Object3D local matrix policy without
    /// changing its manual/automatic matrix flags or scene hierarchy.
    pub fn world_matrix_from_object(object:&Object3D,parent:Option<Matrix4>)->Result<Matrix4,MathError>{
        Self::world_matrix(object.local_matrix()?,parent)
    }
}
