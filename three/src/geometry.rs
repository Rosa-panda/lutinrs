use crate::{Color, Euler, Quaternion, Vector2, Vector3};
use std::{error::Error, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryError {
    Empty,
    InvalidParameter,
    TooManyVertices,
    AttributeLength,
    IndexOutOfRange,
    NonTriangular,
    NonFinite,
    SingularScale,
    AttributeMismatch,
}
impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "invalid geometry: {self:?}") }
}
impl Error for GeometryError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds { pub min: Vector3, pub max: Vector3 }
impl Bounds {
    pub fn size(self) -> Vector3 { self.max - self.min }
    pub fn center(self) -> Vector3 { self.min + self.size()*0.5 }
}

/// Indexed triangle geometry. Empty optional arrays mean the attribute is absent.
/// Unlike JavaScript's dynamic attribute map, only explicitly typed attributes are
/// accepted by this first version. Use `validate` at computation/export boundaries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BufferGeometry {
    pub positions: Vec<Vector3>,
    pub normals: Vec<Vector3>,
    pub uvs: Vec<Vector2>,
    pub colors: Vec<Color>,
    pub indices: Vec<u32>,
}
impl BufferGeometry {
    pub fn new() -> Self { Self::default() }
    pub fn validate(&self) -> Result<(), GeometryError> {
        let n = self.positions.len();
        if n == 0 { return Err(GeometryError::Empty); }
        if n >= u32::MAX as usize { return Err(GeometryError::TooManyVertices); }
        if [self.normals.len(),self.uvs.len(),self.colors.len()].into_iter().any(|l| l != 0 && l != n) {
            return Err(GeometryError::AttributeLength);
        }
        if self.indices.is_empty() || !self.indices.len().is_multiple_of(3) { return Err(GeometryError::NonTriangular); }
        if self.indices.iter().any(|&i| i as usize >= n) { return Err(GeometryError::IndexOutOfRange); }
        if !self.positions.iter().all(|v| v.is_finite()) || !self.normals.iter().all(|v| v.is_finite())
            || !self.uvs.iter().all(|v| v.is_finite()) || !self.colors.iter().all(|v| v.is_finite()) {
            return Err(GeometryError::NonFinite);
        }
        Ok(())
    }
    #[doc(alias = "computeBoundingBox")]
    pub fn compute_bounding_box(&self) -> Option<Bounds> {
        let first = *self.positions.first()?;
        if !first.is_finite() { return None; }
        let mut min = first; let mut max = first;
        for &p in &self.positions[1..] {
            if !p.is_finite() { return None; }
            min = Vector3::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = Vector3::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
        Some(Bounds { min, max })
    }
    /// Area-weighted vertex normals; duplicated seam vertices remain independent.
    #[doc(alias = "computeVertexNormals")]
    pub fn compute_vertex_normals(&mut self) -> Result<(), GeometryError> {
        self.validate()?;
        let mut norms = vec![Vector3::ZERO; self.positions.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let (a,b,c)=(t[0] as usize,t[1] as usize,t[2] as usize);
            let cross=(self.positions[b]-self.positions[a]).cross(self.positions[c]-self.positions[a]);
            for i in [a,b,c] { norms[i]=norms[i]+cross; }
        }
        if !norms.iter().all(|n| n.is_finite()) { return Err(GeometryError::NonFinite); }
        self.normals=norms.into_iter().map(Vector3::normalized).collect();
        Ok(())
    }
    /// Applies local scale, then intrinsic XYZ rotation, then translation.
    /// A mirrored scale also reverses winding to preserve exterior orientation.
    pub fn transform(&mut self, translation: Vector3, rotation: Euler, scale: Vector3) -> Result<(),GeometryError> {
        self.validate()?;
        if !translation.is_finite() || !scale.is_finite() || !rotation.is_finite() { return Err(GeometryError::NonFinite); }
        if scale.x == 0.0 || scale.y == 0.0 || scale.z == 0.0 { return Err(GeometryError::SingularScale); }
        let q=Quaternion::from_euler(rotation);
        let positions: Vec<_>=self.positions.iter().map(|&p| q.rotate(p.component_mul(scale))+translation).collect();
        let normals: Vec<_>=self.normals.iter().map(|n| q.rotate(Vector3::new(n.x/scale.x,n.y/scale.y,n.z/scale.z)).normalized()).collect();
        if !positions.iter().all(|p| p.is_finite()) || !normals.iter().all(|n| n.is_finite()) {return Err(GeometryError::NonFinite);}
        self.positions=positions;
        self.normals=normals;
        if (scale.x < 0.0) ^ (scale.y < 0.0) ^ (scale.z < 0.0) {
            for tri in self.indices.as_chunks_mut::<3>().0 { tri.swap(1,2); }
        }
        Ok(())
    }
    /// Concatenate geometries with identical optional attribute presence.
    pub fn merge(&mut self, other: &Self) -> Result<(), GeometryError> {
        self.validate()?; other.validate()?;
        if [(self.normals.is_empty(),other.normals.is_empty()), (self.uvs.is_empty(),other.uvs.is_empty()), (self.colors.is_empty(),other.colors.is_empty())].iter().any(|(a,b)| a!=b) {
            return Err(GeometryError::AttributeMismatch);
        }
        let total=self.positions.len().checked_add(other.positions.len()).ok_or(GeometryError::TooManyVertices)?;
        if total>=u32::MAX as usize {return Err(GeometryError::TooManyVertices);}
        let offset=self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions); self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs); self.colors.extend_from_slice(&other.colors);
        self.indices.extend(other.indices.iter().map(|&i| i+offset));
        Ok(())
    }
}
