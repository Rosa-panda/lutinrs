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
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid geometry: {self:?}")
    }
}
impl Error for GeometryError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vector3,
    pub max: Vector3,
}
impl Bounds {
    pub fn size(self) -> Vector3 {
        self.max - self.min
    }
    pub fn center(self) -> Vector3 {
        self.min + self.size() * 0.5
    }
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
    pub fn new() -> Self {
        Self::default()
    }
    pub fn validate(&self) -> Result<(), GeometryError> {
        let n = self.positions.len();
        if n == 0 {
            return Err(GeometryError::Empty);
        }
        if n >= u32::MAX as usize {
            return Err(GeometryError::TooManyVertices);
        }
        if [self.normals.len(), self.uvs.len(), self.colors.len()]
            .into_iter()
            .any(|l| l != 0 && l != n)
        {
            return Err(GeometryError::AttributeLength);
        }
        if self.indices.is_empty() || !self.indices.len().is_multiple_of(3) {
            return Err(GeometryError::NonTriangular);
        }
        if self.indices.iter().any(|&i| i as usize >= n) {
            return Err(GeometryError::IndexOutOfRange);
        }
        if !self.positions.iter().all(|v| v.is_finite())
            || !self.normals.iter().all(|v| v.is_finite())
            || !self.uvs.iter().all(|v| v.is_finite())
            || !self.colors.iter().all(|v| v.is_finite())
        {
            return Err(GeometryError::NonFinite);
        }
        Ok(())
    }
    #[doc(alias = "computeBoundingBox")]
    pub fn compute_bounding_box(&self) -> Option<Bounds> {
        let first = *self.positions.first()?;
        if !first.is_finite() {
            return None;
        }
        let mut min = first;
        let mut max = first;
        for &p in &self.positions[1..] {
            if !p.is_finite() {
                return None;
            }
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
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let cross = (self.positions[b] - self.positions[a])
                .cross(self.positions[c] - self.positions[a]);
            for i in [a, b, c] {
                norms[i] = norms[i] + cross;
            }
        }
        if !norms.iter().all(|n| n.is_finite()) {
            return Err(GeometryError::NonFinite);
        }
        self.normals = norms.into_iter().map(Vector3::normalized).collect();
        Ok(())
    }
    /// Applies local scale, then intrinsic XYZ rotation, then translation.
    /// A mirrored scale also reverses winding to preserve exterior orientation.
    pub fn transform(
        &mut self,
        translation: Vector3,
        rotation: Euler,
        scale: Vector3,
    ) -> Result<(), GeometryError> {
        self.validate()?;
        if !translation.is_finite() || !scale.is_finite() || !rotation.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if scale.x == 0.0 || scale.y == 0.0 || scale.z == 0.0 {
            return Err(GeometryError::SingularScale);
        }
        let q = Quaternion::from_euler(rotation);
        let positions: Vec<_> = self
            .positions
            .iter()
            .map(|&p| q.rotate(p.component_mul(scale)) + translation)
            .collect();
        let normals: Vec<_> = self
            .normals
            .iter()
            .map(|n| {
                q.rotate(Vector3::new(n.x / scale.x, n.y / scale.y, n.z / scale.z))
                    .normalized()
            })
            .collect();
        if !positions.iter().all(|p| p.is_finite()) || !normals.iter().all(|n| n.is_finite()) {
            return Err(GeometryError::NonFinite);
        }
        self.positions = positions;
        self.normals = normals;
        if (scale.x < 0.0) ^ (scale.y < 0.0) ^ (scale.z < 0.0) {
            for tri in self.indices.as_chunks_mut::<3>().0 {
                tri.swap(1, 2);
            }
        }
        Ok(())
    }
    /// Concatenate geometries with identical optional attribute presence.
    /// A new, empty receiver adopts the first valid geometry's attributes.
    pub fn merge(&mut self, other: &Self) -> Result<(), GeometryError> {
        if self == &Self::default() {
            other.validate()?;
            self.clone_from(other);
            return Ok(());
        }
        self.validate()?;
        other.validate()?;
        if [
            (self.normals.is_empty(), other.normals.is_empty()),
            (self.uvs.is_empty(), other.uvs.is_empty()),
            (self.colors.is_empty(), other.colors.is_empty()),
        ]
        .iter()
        .any(|(a, b)| a != b)
        {
            return Err(GeometryError::AttributeMismatch);
        }
        let total = self
            .positions
            .len()
            .checked_add(other.positions.len())
            .ok_or(GeometryError::TooManyVertices)?;
        if total >= u32::MAX as usize {
            return Err(GeometryError::TooManyVertices);
        }
        let offset = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.colors.extend_from_slice(&other.colors);
        self.indices
            .extend(other.indices.iter().map(|&i| i + offset));
        Ok(())
    }
}

/// Exact-position welded topology report. Seams and flat-shading vertices at
/// identical positions are treated as shared vertices; near duplicates are not
/// welded. A closed oriented mesh has no boundary, non-manifold or winding
/// faults and no degenerate triangles. This check does not detect self-intersections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeometryReport {
    pub triangles: usize,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub inconsistent_winding_edges: usize,
    pub degenerate_triangles: usize,
    pub inverted_normal_triangles: usize,
}
impl GeometryReport {
    pub fn is_closed(self) -> bool {
        self.triangles > 0
            && self.boundary_edges == 0
            && self.non_manifold_edges == 0
            && self.inconsistent_winding_edges == 0
            && self.degenerate_triangles == 0
    }
}
impl BufferGeometry {
    pub fn topology_report(&self) -> Result<GeometryReport, GeometryError> {
        use std::collections::HashMap;
        self.validate()?;
        if self.indices.len() > 3_000_000 {
            return Err(GeometryError::TooManyVertices);
        }
        type PositionKey = [u32; 3];
        type Edge = (PositionKey, PositionKey);
        let key = |p: Vector3| p.to_array().map(|v| if v == 0.0 { 0 } else { v.to_bits() });
        let mut edges: HashMap<Edge, (u32, i32)> = HashMap::new();
        let mut report = GeometryReport {
            triangles: self.indices.len() / 3,
            ..Default::default()
        };
        for &tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| i as usize);
            let face = (self.positions[b] - self.positions[a])
                .cross(self.positions[c] - self.positions[a]);
            if !face.is_finite() {
                return Err(GeometryError::NonFinite);
            }
            if face == Vector3::ZERO {
                report.degenerate_triangles += 1;
                continue;
            }
            if !self.normals.is_empty()
                && face.dot(self.normals[a] + self.normals[b] + self.normals[c]) < 0.0
            {
                report.inverted_normal_triangles += 1;
            }
            let p = tri.map(|i| key(self.positions[i as usize]));
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                let (edge, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
                let entry = edges.entry(edge).or_default();
                entry.0 += 1;
                entry.1 += sign;
            }
        }
        for (count, orientation) in edges.into_values() {
            if count == 1 {
                report.boundary_edges += 1;
            } else if count != 2 {
                report.non_manifold_edges += 1;
            } else if orientation != 0 {
                report.inconsistent_winding_edges += 1;
            }
        }
        Ok(report)
    }
}

impl BufferGeometry {
    /// Duplicate indexed corners and assign their geometric face normal.
    /// Preserves positions, winding, UV and color values; useful for glTF flat
    /// shading, which has no separate flat-shading material flag.
    pub fn to_flat_shaded(&self) -> Result<Self, GeometryError> {
        self.validate()?;
        if self.indices.len() > 3_000_000 {
            return Err(GeometryError::TooManyVertices);
        }
        let mut output = Self::new();
        for &tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| self.positions[i as usize]);
            let n = (b - a).cross(c - a).normalized();
            if n == Vector3::ZERO {
                return Err(GeometryError::InvalidParameter);
            }
            for i in tri {
                let i = i as usize;
                output.indices.push(output.positions.len() as u32);
                output.positions.push(self.positions[i]);
                output.normals.push(n);
                if !self.uvs.is_empty() {
                    output.uvs.push(self.uvs[i]);
                }
                if !self.colors.is_empty() {
                    output.colors.push(self.colors[i]);
                }
            }
        }
        Ok(output)
    }
}

impl BufferGeometry{
    pub fn compute_bounding_sphere(&self)->Option<crate::Sphere>{
        let center=self.compute_bounding_box()?.center();let radius=self.positions.iter().map(|p|center.distance_to(*p)).fold(0.0,f32::max);
        (center.is_finite()&&radius.is_finite()).then_some(crate::Sphere::new(center,radius))
    }
    pub fn center(&mut self)->Result<&mut Self,GeometryError>{let center=self.compute_bounding_box().ok_or(GeometryError::Empty)?.center();self.translate(-center.x,-center.y,-center.z)}
    pub fn translate(&mut self,x:f32,y:f32,z:f32)->Result<&mut Self,GeometryError>{self.transform(Vector3::new(x,y,z),Euler::default(),Vector3::ONE)?;Ok(self)}
    pub fn rotate_x(&mut self,a:f32)->Result<&mut Self,GeometryError>{self.transform(Vector3::ZERO,Euler::new(a,0.0,0.0),Vector3::ONE)?;Ok(self)}
    pub fn rotate_y(&mut self,a:f32)->Result<&mut Self,GeometryError>{self.transform(Vector3::ZERO,Euler::new(0.0,a,0.0),Vector3::ONE)?;Ok(self)}
    pub fn rotate_z(&mut self,a:f32)->Result<&mut Self,GeometryError>{self.transform(Vector3::ZERO,Euler::new(0.0,0.0,a),Vector3::ONE)?;Ok(self)}
    pub fn scale(&mut self,x:f32,y:f32,z:f32)->Result<&mut Self,GeometryError>{self.transform(Vector3::ZERO,Euler::default(),Vector3::new(x,y,z))?;Ok(self)}
    /// Transactional finite affine transform, including inverse-transpose
    /// normals and winding correction for reflected coordinates.
    pub fn apply_matrix4(&mut self,m:crate::Matrix4)->Result<&mut Self,GeometryError>{
        self.validate()?;let e=m.elements;
        if !e.into_iter().all(f32::is_finite)||e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0{return Err(GeometryError::InvalidParameter);}
        let determinant=m.determinant_affine().map_err(|_|GeometryError::InvalidParameter)?;if !determinant.is_finite()||determinant==0.0{return Err(GeometryError::SingularScale);}
        let normal=crate::Matrix3::normal_matrix(m).map_err(|_|GeometryError::SingularScale)?;
        let positions=self.positions.iter().map(|&p|m.transform_point(p).map_err(|_|GeometryError::NonFinite)).collect::<Result<Vec<_>,_>>()?;
        let normals=self.normals.iter().map(|&n|normal.transform_vector(n).normalized()).collect::<Vec<_>>();
        self.positions=positions;self.normals=normals;if determinant<0.0{for tri in self.indices.chunks_exact_mut(3){tri.swap(1,2);}}Ok(self)
    }
    pub fn normalize_normals(&mut self)->Result<&mut Self,GeometryError>{
        self.validate()?;for n in &mut self.normals{*n=n.normalized();}Ok(self)
    }
    /// Expand indexed corners to individual vertices while preserving authored
    /// normals/colors/UV, unlike to_flat_shaded which recomputes face normals.
    /// Legacy format retains sequential indices; typed to_non_indexed drops them.
    pub fn to_non_indexed(&self)->Result<Self,GeometryError>{
        self.validate()?;if self.indices.len()>1_000_000{return Err(GeometryError::TooManyVertices);}
        let mut out=Self::new();
        for &i in &self.indices{let i=i as usize;out.positions.push(self.positions[i]);if !self.normals.is_empty(){out.normals.push(self.normals[i]);}if !self.colors.is_empty(){out.colors.push(self.colors[i]);}if !self.uvs.is_empty(){out.uvs.push(self.uvs[i]);}}
        out.indices=(0..out.positions.len()as u32).collect();Ok(out)
    }
    pub fn to_typed(&self)->Result<crate::BufferGeometryData,crate::AttributeError>{
        self.validate()?;
        let mut out=crate::BufferGeometryData::new();
        out.set_attribute("position",crate::BufferAttribute::<f32>::new(self.positions.iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;
        if !self.normals.is_empty(){out.set_attribute("normal",crate::BufferAttribute::<f32>::new(self.normals.iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;}
        if !self.uvs.is_empty(){out.set_attribute("uv",crate::BufferAttribute::<f32>::new(self.uvs.iter().flat_map(|v|[v.x,v.y]).collect(),2,false)?)?;}
        if !self.colors.is_empty(){out.set_attribute("color",crate::BufferAttribute::<f32>::new(self.colors.iter().flat_map(|v|v.to_array()).collect(),3,false)?)?;}
        out.set_index(Some(self.indices.clone()))?;out.validate()?;Ok(out)
    }
}
