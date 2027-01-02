//! r188 examples/jsm/geometries/DecalGeometry.js `DecalVertex` export.
//! The crate's `DecalGeometry` keeps its own internal clip vertices; this is the
//! public helper type only.
use crate::Vector3;

/// r188 `new DecalVertex(position, normal = null)`; `clone()` is `Clone`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecalVertex {
    pub position: Vector3,
    pub normal: Option<Vector3>,
}
impl DecalVertex {
    pub const fn new(position: Vector3, normal: Option<Vector3>) -> Self {
        Self { position, normal }
    }
}
