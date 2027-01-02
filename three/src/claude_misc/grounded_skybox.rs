//! Port of Three.js r188 `examples/jsm/objects/GroundedSkybox.js`
//! (blob `ef8cc6431ec0caea30aa9326dcf5d55d83f77391:examples/jsm/objects/GroundedSkybox.js`).
//!
//! Ported:
//! - the constructor's argument check (`height`, `radius`, `resolution` must be
//!   positive);
//! - `new SphereGeometry( radius, 2 * resolution, resolution )` (hand-copied
//!   from r188 core, see below) and `geometry.scale( 1, 1, - 1 )` (positions
//!   and normals, the latter through the normal matrix and re-normalized as
//!   `BufferGeometry.applyMatrix4` does);
//! - the ground projection: every vertex with `y < 0` is scaled by
//!   `-height / y` below `y1 = -1.5 * height`, else by
//!   `1 - y^2 / (3 * y1^2)`; normals and uvs are left as JS leaves them.
//!
//! Rust shape: [`GroundedSkybox`] is the r188 `Mesh` as a record: `geometry`
//! ([`BufferGeometryData`] with `position`, `normal`, `uv`, index),
//! `material` ([`GroundedSkyboxMaterial`] mirroring
//! `MeshBasicMaterial( { map, depthWrite: false } )`, the map kept as a texture
//! reference string) and `position` (the `Object3D.position` the docs suggest
//! setting to `( 0, height, 0 )`; zero by default as in JS).
//!
//! Not ported / deviations:
//! - No texture, material or renderer objects; `map` is a reference string.
//! - The crate `SphereGeometry` is not used: its index order, pole uv offsets
//!   and trig special cases differ from r188, so r188 `SphereGeometry` is
//!   hand-copied here (f64 math, stored as f32 like `Float32BufferAttribute`).
//! - Non-finite arguments (which pass the JS `<= 0` test when NaN) are rejected
//!   with [`GroundedSkyboxError::Invalid`]; output above 16,777,216 scalars is
//!   rejected with [`GroundedSkyboxError::Limit`].
//! - `BufferGeometry` bookkeeping (bounding volumes, uuid) is not represented.

use crate::{AttributeError, BufferAttribute, BufferGeometryData};
use std::f64::consts::PI;
use std::fmt;

const MAX_SCALARS: usize = 16_777_216;

/// Errors from [`GroundedSkybox::new`].
#[derive(Clone, Debug, PartialEq)]
pub enum GroundedSkyboxError {
    /// `height, radius, and resolution must be positive.` (the JS throw), or a
    /// non-finite argument.
    Invalid(&'static str),
    /// The geometry would exceed the scalar budget.
    Limit,
    Attribute(AttributeError),
}
impl fmt::Display for GroundedSkyboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) => write!(f, "GroundedSkybox: {m}"),
            Self::Limit => write!(f, "GroundedSkybox: geometry too large"),
            Self::Attribute(e) => write!(f, "GroundedSkybox: {e}"),
        }
    }
}
impl std::error::Error for GroundedSkyboxError {}
impl From<AttributeError> for GroundedSkyboxError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// Record of r188 `MeshBasicMaterial( { map, depthWrite: false } )`.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundedSkyboxMaterial {
    /// Texture reference (URL, path or name) of the environment map.
    pub map: Option<String>,
    pub depth_write: bool,
}

/// Record of r188 `GroundedSkybox` (a `Mesh`).
#[derive(Clone, Debug, PartialEq)]
pub struct GroundedSkybox {
    pub geometry: BufferGeometryData,
    pub material: GroundedSkyboxMaterial,
    /// `Object3D.position`; `[0, 0, 0]` after construction.
    pub position: [f64; 3],
}

impl GroundedSkybox {
    /// `new GroundedSkybox( map, height, radius, resolution = 128 )`.
    pub fn new(
        map: Option<String>,
        height: f64,
        radius: f64,
        resolution: f64,
    ) -> Result<Self, GroundedSkyboxError> {
        if height <= 0.0 || radius <= 0.0 || resolution <= 0.0 {
            return Err(GroundedSkyboxError::Invalid(
                "height, radius, and resolution must be positive.",
            ));
        }
        if !height.is_finite() || !radius.is_finite() || !resolution.is_finite() {
            return Err(GroundedSkyboxError::Invalid(
                "height, radius, and resolution must be finite.",
            ));
        }

        let mut geometry = sphere_geometry(radius, 2.0 * resolution, resolution)?;
        scale_1_1_neg1(&mut geometry)?;

        // Ground projection on the position attribute.
        if let Some(crate::AttributeData::F32(pos)) = geometry.attributes.get_mut("position") {
            let array = pos.array_mut();
            for v in array.as_chunks_mut::<3>().0 {
                let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
                if y < 0.0 {
                    // Smooth out the transition from flat floor to sphere:
                    let y1 = -height * 3.0 / 2.0;
                    let f = if y < y1 {
                        -height / y
                    } else {
                        1.0 - y * y / (3.0 * y1 * y1)
                    };
                    v[0] = (x * f) as f32;
                    v[1] = (y * f) as f32;
                    v[2] = (z * f) as f32;
                }
            }
            // pos.needsUpdate = true
            pos.mark_needs_update()?;
        }

        Ok(Self {
            geometry,
            material: GroundedSkyboxMaterial {
                map,
                depth_write: false,
            },
            position: [0.0, 0.0, 0.0],
        })
    }

    /// `new GroundedSkybox( map, height, radius )` with the default resolution 128.
    pub fn with_default_resolution(
        map: Option<String>,
        height: f64,
        radius: f64,
    ) -> Result<Self, GroundedSkyboxError> {
        Self::new(map, height, radius, 128.0)
    }
}

/// Hand-copy of r188 core `SphereGeometry( radius, widthSegments,
/// heightSegments )` with the default full sweep (`phiStart = 0`,
/// `phiLength = 2 PI`, `thetaStart = 0`, `thetaLength = PI`).
fn sphere_geometry(
    radius: f64,
    width_segments: f64,
    height_segments: f64,
) -> Result<BufferGeometryData, GroundedSkyboxError> {
    let (phi_start, phi_length, theta_start, theta_length) = (0.0f64, PI * 2.0, 0.0f64, PI);

    let ws = width_segments.floor().max(3.0);
    let hs = height_segments.floor().max(2.0);

    // positions + normals + uvs per vertex, six indices per quad.
    let vertex_count = (ws + 1.0) * (hs + 1.0);
    if vertex_count * 8.0 + ws * hs * 6.0 > MAX_SCALARS as f64 {
        return Err(GroundedSkyboxError::Limit);
    }
    let (w, h) = (ws as usize, hs as usize);
    let vertex_count = (w + 1) * (h + 1);

    let theta_end = (theta_start + theta_length).min(PI);

    let mut vertices = Vec::with_capacity(vertex_count * 3);
    let mut normals = Vec::with_capacity(vertex_count * 3);
    let mut uvs = Vec::with_capacity(vertex_count * 2);
    let mut indices = Vec::with_capacity(w * h * 6);
    let mut grid: Vec<Vec<u32>> = Vec::with_capacity(h + 1);
    let mut index = 0u32;

    // generate vertices, normals and uvs
    for iy in 0..=h {
        let mut vertices_row = Vec::with_capacity(w + 1);
        let v = iy as f64 / hs;

        // special case for the poles
        let mut u_offset = 0.0;
        if iy == 0 && theta_start == 0.0 {
            u_offset = 0.5 / ws;
        } else if iy == h && theta_end == PI {
            u_offset = -0.5 / ws;
        }

        for ix in 0..=w {
            let u = ix as f64 / ws;

            let x = -radius
                * (phi_start + u * phi_length).cos()
                * (theta_start + v * theta_length).sin();
            let y = radius * (theta_start + v * theta_length).cos();
            let z = radius
                * (phi_start + u * phi_length).sin()
                * (theta_start + v * theta_length).sin();

            vertices.extend([x as f32, y as f32, z as f32]);

            let l = (x * x + y * y + z * z).sqrt();
            let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
            let s = 1.0 / l;
            normals.extend([(x * s) as f32, (y * s) as f32, (z * s) as f32]);

            uvs.extend([(u + u_offset) as f32, (1.0 - v) as f32]);

            vertices_row.push(index);
            index += 1;
        }
        grid.push(vertices_row);
    }

    // indices
    for iy in 0..h {
        for ix in 0..w {
            let a = grid[iy][ix + 1];
            let b = grid[iy][ix];
            let c = grid[iy + 1][ix];
            let d = grid[iy + 1][ix + 1];

            if iy != 0 || theta_start > 0.0 {
                indices.extend([a, b, d]);
            }
            if iy != h - 1 || theta_end < PI {
                indices.extend([b, c, d]);
            }
        }
    }

    let mut geometry = BufferGeometryData::new();
    geometry.set_index(Some(indices))?;
    geometry.set_attribute("position", BufferAttribute::new(vertices, 3, false)?)?;
    geometry.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
    geometry.set_attribute("uv", BufferAttribute::new(uvs, 2, false)?)?;
    Ok(geometry)
}

/// `geometry.scale( 1, 1, - 1 )` = `applyMatrix4( makeScale( 1, 1, -1 ) )`:
/// positions get `z = -z`; normals get the normal matrix `diag( 1, 1, -1 )`
/// and are re-normalized.
fn scale_1_1_neg1(geometry: &mut BufferGeometryData) -> Result<(), GroundedSkyboxError> {
    if let Some(crate::AttributeData::F32(pos)) = geometry.attributes.get_mut("position") {
        for v in pos.array_mut().as_chunks_mut::<3>().0 {
            v[2] = (-(v[2] as f64)) as f32;
        }
        pos.mark_needs_update()?;
    }
    if let Some(crate::AttributeData::F32(nor)) = geometry.attributes.get_mut("normal") {
        for v in nor.array_mut().as_chunks_mut::<3>().0 {
            let (x, y, z) = (v[0] as f64, v[1] as f64, -(v[2] as f64));
            let l = (x * x + y * y + z * z).sqrt();
            let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
            let s = 1.0 / l;
            v[0] = (x * s) as f32;
            v[1] = (y * s) as f32;
            v[2] = (z * s) as f32;
        }
        nor.mark_needs_update()?;
    }
    Ok(())
}
