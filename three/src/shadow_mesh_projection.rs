//! Pure homogeneous planar projection corresponding to the matrix portion of
//! Three.js r188 examples/jsm/objects/ShadowMesh.js::update.
//! Reference ef8cc6431ec0caea30aa9326dcf5d55d83f77391.
//! No Mesh, material/stencil state, geometry mutation or renderer.
use crate::{MathError,Matrix4,Plane,Vector4};

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ShadowMeshProjection{
    /// Projective, generally singular, column-major matrix.
    pub matrix:Matrix4,
}
impl ShadowMeshProjection{
    /// Build M=(plane dot light) I - light * plane^T, for the homogeneous
    /// plane ax+by+cz+dw=0. w=0 light is a direction; w!=0 is a position.
    /// This does not require unit coefficients. Parallel directional light
    /// or a point light on the target plane has no finite projection and is
    /// rejected rather than returning a degenerate all-plane matrix.
    pub fn from_homogeneous_plane(plane:Vector4,light:Vector4)->Result<Self,MathError>{
        if !plane.is_finite()||!light.is_finite(){return Err(MathError::NonFinite);}
        let p=plane.to_array().map(f64::from);
        let l=light.to_array().map(f64::from);
        if p[..3].iter().all(|v|*v==0.0)||l.iter().all(|v|*v==0.0){return Err(MathError::InvalidParameter);}
        let dot=p.into_iter().zip(l).map(|(a,b)|a*b).sum::<f64>();
        if dot==0.0||!dot.is_finite(){return Err(MathError::InvalidParameter);}
        let elements=std::array::from_fn(|i|{
            let row=i%4;let column=i/4;
            ((if row==column{dot}else{0.0})-l[row]*p[column]) as f32
        });
        if elements.iter().any(|v|!v.is_finite())||elements.iter().all(|v|*v==0.0){return Err(MathError::NonFinite);}
        // Projection matrix is inherently singular; never invert it.
        Ok(Self{matrix:Matrix4::from_array(elements)})
    }
    /// Native Plane uses n dot x + constant = 0. This is its physical plane.
    pub fn from_native_plane(plane:Plane,light:Vector4)->Result<Self,MathError>{
        Self::from_homogeneous_plane(Vector4::new(plane.normal.x,plane.normal.y,plane.normal.z,plane.constant),light)
    }
    /// Explicit source-compatible r188 ShadowMesh.update sign:
    /// it uses n dot x - plane.constant = 0, not the native Plane's
    /// conventional +constant. Keep both entrypoints unambiguous and leave
    /// the original Plane behavior unchanged.
    pub fn from_r188_plane(plane:Plane,light:Vector4)->Result<Self,MathError>{
        Self::from_homogeneous_plane(Vector4::new(plane.normal.x,plane.normal.y,plane.normal.z,-plane.constant),light)
    }
    /// Compose projection with a caller-supplied world transform in r188
    /// order (shadow matrix * mesh matrix). No Object3D or transform update.
    pub fn compose_world(&self,mesh_world:Matrix4)->Result<Matrix4,MathError>{
        if mesh_world.elements.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        let result=self.matrix.multiplied(mesh_world);
        if result.elements.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        Ok(result)
    }
}
