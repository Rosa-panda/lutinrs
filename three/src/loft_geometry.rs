//! Source-level replication of Three.js r188
//! examples/jsm/geometries/LoftGeometry.js (pinned commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391, MIT).
//!
//! The JavaScript builds in f64 numbers and stores Float32 attributes; this
//! port does the same. Differences are listed in docs/r188/claude-addons.md:
//! invalid input returns an error instead of `console.error` plus an empty
//! geometry, and cap triangulation uses the crate's `ShapeUtils` instead of
//! Earcut (same faces for simple convex sections, ordering may differ).
use crate::{BufferGeometry, GeometryError, ShapeUtils, Vector2, Vector3};
use std::ops::Deref;

type D3 = [f64; 3];

fn d3(v: Vector3) -> D3 {
    [v.x as f64, v.y as f64, v.z as f64]
}
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: D3, b: D3) -> D3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(a: D3) -> f64 {
    dot(a, a).sqrt()
}
/// `Vector3.normalize()`: divides by `length() || 1`.
fn normalize(a: D3) -> D3 {
    let l = len(a);
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    [a[0] / l, a[1] / l, a[2] / l]
}
fn dist(a: Vector3, b: Vector3) -> f64 {
    len(sub(d3(a), d3(b)))
}
fn v3(a: D3) -> Vector3 {
    Vector3::new(a[0] as f32, a[1] as f32, a[2] as f32)
}

/// `options` of the r188 constructor. Defaults match the source:
/// `closed = true`, `capStart = false`, `capEnd = false`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoftOptions {
    pub closed: bool,
    pub cap_start: bool,
    pub cap_end: bool,
}
impl Default for LoftOptions {
    fn default() -> Self {
        Self {
            closed: true,
            cap_start: false,
            cap_end: false,
        }
    }
}

/// `LoftGeometry`: a surface through ordered cross sections that all have
/// the same number of points. `parameters` mirrors the r188 object.
#[derive(Clone, Debug, PartialEq)]
pub struct LoftGeometry {
    geometry: BufferGeometry,
    pub sections: Vec<Vec<Vector3>>,
    pub parameters: LoftOptions,
}

const MAX_VERTICES: usize = 4_000_000;

impl LoftGeometry {
    pub fn new(sections: Vec<Vec<Vector3>>, options: LoftOptions) -> Result<Self, GeometryError> {
        let geometry = build(&sections, options)?;
        Ok(Self {
            geometry,
            sections,
            parameters: options,
        })
    }
    pub fn geometry(&self) -> &BufferGeometry {
        &self.geometry
    }
    pub fn into_geometry(self) -> BufferGeometry {
        self.geometry
    }
    #[doc(alias = "type")]
    pub const TYPE: &'static str = "LoftGeometry";
}
impl Deref for LoftGeometry {
    type Target = BufferGeometry;
    fn deref(&self) -> &BufferGeometry {
        &self.geometry
    }
}
impl From<LoftGeometry> for BufferGeometry {
    fn from(g: LoftGeometry) -> Self {
        g.geometry
    }
}

fn build(sections: &[Vec<Vector3>], options: LoftOptions) -> Result<BufferGeometry, GeometryError> {
    let rows = sections.len();
    // r188: console.error('At least two sections are required.')
    if rows < 2 {
        return Err(GeometryError::InvalidParameter);
    }
    let columns = sections[0].len();
    // r188: console.error('All sections must have the same number of points.')
    if sections.iter().any(|s| s.len() != columns) {
        return Err(GeometryError::AttributeMismatch);
    }
    if columns == 0 {
        return Err(GeometryError::Empty);
    }
    if sections.iter().flatten().any(|p| !p.is_finite()) {
        return Err(GeometryError::NonFinite);
    }
    let closed = options.closed;
    let points_per_row = if closed { columns + 1 } else { columns };
    let wall = rows
        .checked_mul(points_per_row)
        .ok_or(GeometryError::TooManyVertices)?;
    if wall.saturating_add(2 * columns) > MAX_VERTICES {
        return Err(GeometryError::TooManyVertices);
    }

    let mut indices: Vec<u32> = Vec::new();
    let mut vertices: Vec<Vector3> = Vec::with_capacity(wall);
    let mut uvs: Vec<Vector2> = Vec::with_capacity(wall);

    // uvs follow arc length so uneven sections and points map evenly
    let mut row_u = vec![0.0f64];
    for i in 1..rows {
        let mut distance = 0.0;
        for j in 0..columns {
            distance += dist(sections[i][j], sections[i - 1][j]);
        }
        row_u.push(row_u[i - 1] + distance / columns as f64);
    }
    let total_u = row_u[rows - 1];

    for i in 0..rows {
        let section = &sections[i];
        let mut col_v = vec![0.0f64];
        for j in 1..points_per_row {
            col_v.push(col_v[j - 1] + dist(section[j % columns], section[(j - 1) % columns]));
        }
        let total_v = col_v[points_per_row - 1];
        for j in 0..points_per_row {
            vertices.push(section[j % columns]);
            let u = if total_u > 0.0 {
                row_u[i] / total_u
            } else {
                i as f64 / (rows - 1) as f64
            };
            // JS divides by zero here for a single open point (NaN); kept.
            let v = if total_v > 0.0 {
                col_v[j] / total_v
            } else {
                j as f64 / (points_per_row - 1) as f64
            };
            uvs.push(Vector2::new(u as f32, v as f32));
        }
    }

    for i in 0..rows - 1 {
        for j in 0..points_per_row.saturating_sub(1) {
            let a = (i * points_per_row + j) as u32;
            let b = (i * points_per_row + j + 1) as u32;
            let c = ((i + 1) * points_per_row + j + 1) as u32;
            let d = ((i + 1) * points_per_row + j) as u32;
            indices.extend_from_slice(&[a, b, d, b, c, d]);
        }
    }

    if options.cap_start {
        generate_cap(sections, 0, &mut vertices, &mut uvs, &mut indices)?;
    }
    if options.cap_end {
        generate_cap(sections, rows - 1, &mut vertices, &mut uvs, &mut indices)?;
    }

    let mut normals = compute_vertex_normals(&vertices, &indices);

    // the seam vertices of closed sections are duplicated so their computed
    // normals must be averaged to achieve smooth shading across the seam
    if closed {
        for i in 0..rows {
            let a = i * points_per_row;
            let b = i * points_per_row + (points_per_row - 1);
            let na = d3(normals[a]);
            let nb = d3(normals[b]);
            let v = v3(normalize([na[0] + nb[0], na[1] + nb[1], na[2] + nb[2]]));
            normals[a] = v;
            normals[b] = v;
        }
    }

    let mut g = BufferGeometry::new();
    g.positions = vertices;
    g.normals = normals;
    g.uvs = uvs;
    g.indices = indices;
    g.validate()?;
    Ok(g)
}

/// `BufferGeometry.computeVertexNormals()` for indexed geometry: per face
/// `cb × ab` in f64, added into a Float32 normal attribute (rounded on each
/// `setXYZ`), then `normalizeNormals()`.
pub(crate) fn compute_vertex_normals(positions: &[Vector3], indices: &[u32]) -> Vec<Vector3> {
    let mut acc = vec![Vector3::ZERO; positions.len()];
    for t in indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (pa, pb, pc) = (d3(positions[a]), d3(positions[b]), d3(positions[c]));
        let n = cross(sub(pc, pb), sub(pa, pb));
        for k in [a, b, c] {
            let m = d3(acc[k]);
            acc[k] = v3([m[0] + n[0], m[1] + n[1], m[2] + n[2]]);
        }
    }
    acc.into_iter().map(|n| v3(normalize(d3(n)))).collect()
}

fn generate_cap(
    sections: &[Vec<Vector3>],
    section_index: usize,
    vertices: &mut Vec<Vector3>,
    uvs: &mut Vec<Vector2>,
    indices: &mut Vec<u32>,
) -> Result<(), GeometryError> {
    let rows = sections.len();
    let section = &sections[section_index];
    let columns = section.len();
    // centroid and Newell normal
    let mut centroid = [0.0f64; 3];
    let mut normal = [0.0f64; 3];
    for i in 0..columns {
        let p = d3(section[i]);
        let q = d3(section[(i + 1) % columns]);
        for k in 0..3 {
            centroid[k] += p[k];
        }
        normal[0] += (p[1] - q[1]) * (p[2] + q[2]);
        normal[1] += (p[2] - q[2]) * (p[0] + q[0]);
        normal[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    let centroid = centroid.map(|c| c / columns as f64);
    let mut normal = normalize(normal);
    // make sure the cap faces away from the rest of the surface
    let neighbor = &sections[if section_index == 0 { 1 } else { rows - 2 }];
    let mut v = [0.0f64; 3];
    for p in neighbor {
        let p = d3(*p);
        for k in 0..3 {
            v[k] += p[k];
        }
    }
    let v = sub(v.map(|c| c / columns as f64), centroid);
    if dot(normal, v) > 0.0 {
        normal = normal.map(|c| -c);
    }
    // project the section onto the cap plane
    let mut tangent = [1.0, 0.0, 0.0];
    if normal[0].abs() > 0.9 {
        tangent = [0.0, 1.0, 0.0];
    }
    let bitangent = normalize(cross(normal, tangent));
    let tangent = cross(bitangent, normal);

    let mut points: Vec<Vector3> = section.clone();
    let mut contour: Vec<Vector2> = points
        .iter()
        .map(|p| {
            let d = sub(d3(*p), centroid);
            Vector2::new(dot(d, tangent) as f32, dot(d, bitangent) as f32)
        })
        .collect();
    // triangulateShape() expects contours in counterclockwise order
    if ShapeUtils::is_clockwise(&contour).map_err(|_| GeometryError::InvalidParameter)? {
        contour.reverse();
        points.reverse();
    }
    let faces = ShapeUtils::triangulate_shape(&contour, &[])
        .map_err(|_| GeometryError::InvalidParameter)?;

    let mut min = Vector2::new(f32::INFINITY, f32::INFINITY);
    let mut max = Vector2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for c in &contour {
        min = Vector2::new(min.x.min(c.x), min.y.min(c.y));
        max = Vector2::new(max.x.max(c.x), max.y.max(c.y));
    }
    let width = ((max.x - min.x) as f64).max(f64::EPSILON);
    let height = ((max.y - min.y) as f64).max(f64::EPSILON);

    // cap vertices are not shared with the wall so the cap is flat shaded
    let index_offset = vertices.len() as u32;
    for i in 0..columns {
        vertices.push(points[i]);
        uvs.push(Vector2::new(
            ((contour[i].x - min.x) as f64 / width) as f32,
            ((contour[i].y - min.y) as f64 / height) as f32,
        ));
    }
    for f in faces {
        indices.extend_from_slice(&[
            index_offset + f[0],
            index_offset + f[1],
            index_offset + f[2],
        ]);
    }
    Ok(())
}
