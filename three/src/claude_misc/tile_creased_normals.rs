//! `TileCreasedNormalsPlugin`, source-level port of the geometry part of
//! Three.js r188 `examples/jsm/misc/TileCreasedNormalsPlugin.js` (commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported:
//! - `constructor({ creaseAngle = Math.PI / 3 })`.
//! - `processTileModel(scene)`: the `scene.traverse` over meshes becomes a
//!   function over a slice of [`TileMesh`] records (in traversal order); every
//!   record with a geometry is processed, as the JS `if ( mesh.geometry )`.
//! - `_processMesh`: indexed geometries go through `toNonIndexed()` first
//!   (crate [`BufferGeometryData::to_non_indexed`]), then `normal` is replaced
//!   by the creased normals and the record's geometry is replaced.
//! - Module function `computeCreasedNormals(positions, creaseAngle)` exactly:
//!   face normals from `(c - b) x (a - b)` with `1 / (length || 1)`, position
//!   quantization `~~(v * (1 + 1e-10) * 1e2)` (JS `ToInt32`, wrapping), the
//!   open-addressed hash table (`Math.imul` with 73856093 / 19349663 /
//!   83492791, power-of-two table `>= 2 * vertexCount`, linear probing),
//!   bucket offsets / cursors in face order, strict `dot > cos(creaseAngle)`
//!   test (the own face is included only through that test, as in JS) and
//!   `Float32` output. The crate's `geometry_utils::to_creased_normals` is not
//!   used because it differs (errors on degenerate faces, always counts the
//!   own face, other quantization).
//!
//! Not ported:
//! - The Web Worker, `Blob`/`URL.createObjectURL`, request ids, pending map,
//!   promises and `dispose()`: processing is synchronous.
//! - `3d-tiles-renderer` plugin registration; no scene graph traversal.
//!
//! Deviations from the JS:
//! - The JS re-wraps the transferred position array with
//!   `new BufferAttribute(positions, 3)` (dropping a `normalized` flag); this
//!   port keeps the `position` attribute as produced by `toNonIndexed`.
//!   Positions are read with normalization applied (the JS worker reads the
//!   raw typed-array values); identical for ordinary float positions.
//! - The JS reads `positions.length / 3` vertices ignoring item size; here
//!   `position` must have item size 3. A trailing partial face (vertex count
//!   not a multiple of 3) is bucketed with a NaN normal and its existing
//!   vertices get zero normals, which is what the JS computes for it.
//! - Geometry is validated first ([`TileCreasedNormalsError::Attribute`]).
#![allow(clippy::needless_range_loop)] // index loops mirror the JS typed-array code.
use crate::{AttributeError, BufferAttribute, BufferGeometryData};
use std::fmt;

/// Errors of [`TileCreasedNormalsPlugin`].
#[derive(Clone, Debug, PartialEq)]
pub enum TileCreasedNormalsError {
    Malformed(&'static str),
    Limit,
    Attribute(AttributeError),
}
impl fmt::Display for TileCreasedNormalsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(m) => write!(f, "TileCreasedNormalsPlugin: malformed geometry: {m}"),
            Self::Limit => write!(f, "TileCreasedNormalsPlugin: size limit exceeded"),
            Self::Attribute(e) => write!(f, "TileCreasedNormalsPlugin: {e}"),
        }
    }
}
impl std::error::Error for TileCreasedNormalsError {}
impl From<AttributeError> for TileCreasedNormalsError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// One object visited by the JS `scene.traverse` (a tile model node).
/// `geometry: None` mirrors an object without `geometry`, which is skipped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TileMesh {
    pub name: String,
    pub geometry: Option<BufferGeometryData>,
}

/// Mirrors r188 `TileCreasedNormalsPlugin` (geometry part only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileCreasedNormalsPlugin {
    /// The crease angle in radians (JS default `Math.PI / 3`).
    pub crease_angle: f64,
}
impl Default for TileCreasedNormalsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

const MAX_VERTICES: usize = 16_777_216 / 3;

impl TileCreasedNormalsPlugin {
    /// `new TileCreasedNormalsPlugin()` with `creaseAngle = Math.PI / 3`.
    pub fn new() -> Self {
        Self {
            crease_angle: std::f64::consts::PI / 3.0,
        }
    }
    /// `new TileCreasedNormalsPlugin({ creaseAngle })`.
    pub fn with_crease_angle(crease_angle: f64) -> Self {
        Self { crease_angle }
    }
    /// `processTileModel(scene)`: processes every record that has a geometry,
    /// in slice order. On error the already processed records keep their new
    /// geometry and the failing one is unchanged.
    #[doc(alias = "processTileModel")]
    pub fn process_tile_model(
        &self,
        meshes: &mut [TileMesh],
    ) -> Result<(), TileCreasedNormalsError> {
        for mesh in meshes.iter_mut() {
            if let Some(geometry) = &mesh.geometry {
                let processed = self.process_geometry(geometry)?;
                mesh.geometry = Some(processed);
            }
        }
        Ok(())
    }
    /// `_processMesh(mesh)` on the geometry alone: returns the new geometry
    /// (`toNonIndexed()` copy when indexed) with creased `normal`.
    pub fn process_geometry(
        &self,
        geometry: &BufferGeometryData,
    ) -> Result<BufferGeometryData, TileCreasedNormalsError> {
        geometry.validate()?;
        let mut geometry = if geometry.index.is_some() {
            geometry.to_non_indexed()?
        } else {
            geometry.clone()
        };
        let position = geometry
            .get_attribute("position")
            .ok_or(TileCreasedNormalsError::Malformed("missing position"))?;
        if position.item_size() != 3 {
            return Err(TileCreasedNormalsError::Malformed("position item size"));
        }
        if position.count() > MAX_VERTICES {
            return Err(TileCreasedNormalsError::Limit);
        }
        let mut positions = Vec::with_capacity(position.count() * 3);
        for i in 0..position.count() {
            for c in 0..3 {
                positions.push(position.get_component(i, c)?);
            }
        }
        let normals = compute_creased_normals(&positions, self.crease_angle)?;
        geometry.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
        Ok(geometry)
    }
}

/// JS `~~x` (`ToInt32`).
fn to_int32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    let t = x.trunc();
    let m = t.rem_euclid(4_294_967_296.0);
    (m as u64 as u32) as i32
}

/// Module function `computeCreasedNormals(positions, creaseAngle)` for
/// non-indexed triangle positions (flat `x, y, z` list). Returns the
/// `Float32Array` of normals (`positions.len()` entries, rounded down to a
/// whole number of vertices).
#[doc(alias = "computeCreasedNormals")]
pub fn compute_creased_normals(
    positions: &[f64],
    crease_angle: f64,
) -> Result<Vec<f32>, TileCreasedNormalsError> {
    let crease_dot = crease_angle.cos();
    let hash_multiplier = (1.0 + 1e-10) * 1e2;

    let vertex_count = positions.len() / 3;
    if vertex_count > MAX_VERTICES {
        return Err(TileCreasedNormalsError::Limit);
    }
    // JS: faceCount = vertexCount / 3 (fractional for a partial face; the
    // partial face's normal is NaN and it never contributes, see module doc).
    let face_count = vertex_count / 3;

    // compute the normal of each face
    let mut face_normals = vec![0.0f64; face_count * 3];
    for f in 0..face_count {
        let f9 = 9 * f;
        let (ax, ay, az) = (positions[f9], positions[f9 + 1], positions[f9 + 2]);
        let (bx, by, bz) = (positions[f9 + 3], positions[f9 + 4], positions[f9 + 5]);
        let (cx, cy, cz) = (positions[f9 + 6], positions[f9 + 7], positions[f9 + 8]);
        let (v1x, v1y, v1z) = (cx - bx, cy - by, cz - bz);
        let (v2x, v2y, v2z) = (ax - bx, ay - by, az - bz);
        let nx = v1y * v2z - v1z * v2y;
        let ny = v1z * v2x - v1x * v2z;
        let nz = v1x * v2y - v1y * v2x;
        let l = (nx * nx + ny * ny + nz * nz).sqrt();
        let inv_length = 1.0 / if l == 0.0 || l.is_nan() { 1.0 } else { l };
        face_normals[3 * f] = nx * inv_length;
        face_normals[3 * f + 1] = ny * inv_length;
        face_normals[3 * f + 2] = nz * inv_length;
    }

    // assign an id to each vertex, sharing the id between vertices with the same
    // quantized position via an open-addressed hash table (slots hold id + 1, 0 means empty)
    let mut vertex_ids = vec![0usize; vertex_count];
    let mut quantized = vec![0i32; vertex_count * 3];
    let mut table_size: usize = 1;
    while table_size < vertex_count * 2 {
        table_size <<= 1;
    }
    let table_mask = table_size - 1;
    let mut table = vec![0usize; table_size];
    let mut unique_count = 0usize;
    for i in 0..vertex_count {
        let i3 = 3 * i;
        let qx = to_int32(positions[i3] * hash_multiplier);
        let qy = to_int32(positions[i3 + 1] * hash_multiplier);
        let qz = to_int32(positions[i3 + 2] * hash_multiplier);
        let hash =
            qx.wrapping_mul(73_856_093) ^ qy.wrapping_mul(19_349_663) ^ qz.wrapping_mul(83_492_791);
        // `& tableMask` on the Int32 result; tableMask < 2^31 here.
        let mut slot = (hash as u32 as usize) & table_mask;
        loop {
            let id = table[slot];
            if id == 0 {
                let q3 = 3 * unique_count;
                quantized[q3] = qx;
                quantized[q3 + 1] = qy;
                quantized[q3 + 2] = qz;
                table[slot] = unique_count + 1;
                vertex_ids[i] = unique_count;
                unique_count += 1;
                break;
            }
            let q3 = 3 * (id - 1);
            if quantized[q3] == qx && quantized[q3 + 1] == qy && quantized[q3 + 2] == qz {
                vertex_ids[i] = id - 1;
                break;
            }
            slot = (slot + 1) & table_mask;
        }
    }

    // bucket the faces surrounding each unique vertex position
    let mut bucket_offsets = vec![0usize; unique_count + 1];
    for &id in &vertex_ids {
        bucket_offsets[id + 1] += 1;
    }
    for i in 0..unique_count {
        bucket_offsets[i + 1] += bucket_offsets[i];
    }
    let mut bucket_faces = vec![0usize; vertex_count];
    let mut bucket_cursors = bucket_offsets[..unique_count].to_vec();
    // A partial trailing face (JS fractional faceCount) is bucketed too, for
    // its in-range vertices, with a NaN normal, exactly like the JS loop.
    let bucketed_faces = if !vertex_count.is_multiple_of(3) {
        face_count + 1
    } else {
        face_count
    };
    for f in 0..bucketed_faces {
        let f3 = 3 * f;
        for k in 0..3 {
            let Some(&id) = vertex_ids.get(f3 + k) else {
                continue;
            };
            bucket_faces[bucket_cursors[id]] = f;
            bucket_cursors[id] += 1;
        }
    }
    let face_normal =
        |face: usize, c: usize| face_normals.get(3 * face + c).copied().unwrap_or(f64::NAN);

    // average the normals of the faces surrounding each vertex if they are within the
    // provided crease threshold
    let mut normal_array = vec![0.0f32; vertex_count * 3];
    for f in 0..face_count {
        let f3 = 3 * f;
        let (nx, ny, nz) = (face_normals[f3], face_normals[f3 + 1], face_normals[f3 + 2]);
        for n in 0..3 {
            let i = f3 + n;
            let id = vertex_ids[i];
            let (mut sum_x, mut sum_y, mut sum_z) = (0.0f64, 0.0f64, 0.0f64);
            for &face in &bucket_faces[bucket_offsets[id]..bucket_offsets[id + 1]] {
                let (ox, oy, oz) = (
                    face_normal(face, 0),
                    face_normal(face, 1),
                    face_normal(face, 2),
                );
                if nx * ox + ny * oy + nz * oz > crease_dot {
                    sum_x += ox;
                    sum_y += oy;
                    sum_z += oz;
                }
            }
            let l = (sum_x * sum_x + sum_y * sum_y + sum_z * sum_z).sqrt();
            let inv_length = 1.0 / if l == 0.0 || l.is_nan() { 1.0 } else { l };
            normal_array[3 * i] = (sum_x * inv_length) as f32;
            normal_array[3 * i + 1] = (sum_y * inv_length) as f32;
            normal_array[3 * i + 2] = (sum_z * inv_length) as f32;
        }
    }
    Ok(normal_array)
}
