//! Numeric helpers mirroring the module-level helper functions of r188
//! `VRMLLoader.js` (`triangulateFaceIndex`, `triangulateFaceData`,
//! `flattenData`, `expandLineIndex`, `expandLineData`,
//! `computeAttributeFromIndexedData`, `computeAttributeFromFaceData`,
//! `computeAttributeFromLineData`, `toNonIndexedAttribute`,
//! `computeNormalAttribute`, `weightedNormal`, `convertColorsToLinearSRGB`,
//! `paintFaces`) plus a port of r188 `SphereGeometry` needed by the
//! Background node.
//!
//! JS arrays read out of range yield `undefined`, which becomes `NaN` once it
//! reaches a `Float32Array`; that is reproduced with `NaN` lookups here.

use super::{js, Jv, VrmlError, VrmlValue, MAX_OUTPUT_SCALARS};
use std::collections::HashMap;

/// `array[index]` with a JS number index: `NaN` unless it is an in-range integer.
pub(super) fn at(data: &[f64], index: f64) -> f64 {
    if index >= 0.0 && index.fract() == 0.0 && index < data.len() as f64 {
        data[index as usize]
    } else {
        f64::NAN
    }
}

fn at32(data: &[f32], index: f64) -> f64 {
    if index >= 0.0 && index.fract() == 0.0 && index < data.len() as f64 {
        data[index as usize] as f64
    } else {
        f64::NAN
    }
}

pub(super) fn check_len(n: usize) -> Result<(), VrmlError> {
    if n > MAX_OUTPUT_SCALARS {
        Err(VrmlError::Limit)
    } else {
        Ok(())
    }
}

/// `new Float32Array( array )` (element-wise f32 conversion).
pub(super) fn f32_array(data: &[f64]) -> Vec<f32> {
    data.iter().map(|&v| v as f32).collect()
}

fn ix(index: &[VrmlValue], i: usize) -> f64 {
    js::to_number(index.get(i))
}

/// `index[ i ] === - 1`
fn is_minus_one(index: &[VrmlValue], i: usize) -> bool {
    matches!(index.get(i), Some(VrmlValue::Number(n)) if *n == -1.0)
}

/// `triangulateFaceIndex( index, ccw )` (fan triangulation of convex faces).
pub(super) fn triangulate_face_index(
    index: &[VrmlValue],
    ccw: bool,
) -> Result<Vec<f64>, VrmlError> {
    let l = index.len();
    check_len(l.saturating_mul(3))?;
    let mut out = Vec::with_capacity(l * 3);
    let mut start = 0usize;
    let mut i = 0usize;
    while i < l {
        let i1 = ix(index, start);
        let i2 = ix(index, i + if ccw { 1 } else { 2 });
        let i3 = ix(index, i + if ccw { 2 } else { 1 });
        out.extend([i1, i2, i3]);
        if is_minus_one(index, i + 3) || i + 3 >= l {
            i += 3;
            start = i + 1;
        }
        i += 1;
    }
    Ok(out)
}

/// `triangulateFaceData( data, index )`
pub(super) fn triangulate_face_data(
    data: &[f64],
    index: &[VrmlValue],
) -> Result<Vec<f64>, VrmlError> {
    let l = index.len();
    check_len(l.saturating_mul(3))?;
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < l {
        let stride = (start as f64) * 3.0;
        out.extend([
            at(data, stride),
            at(data, stride + 1.0),
            at(data, stride + 2.0),
        ]);
        if is_minus_one(index, i + 3) || i + 3 >= l {
            i += 3;
            start += 1;
        }
        i += 1;
    }
    Ok(out)
}

/// `flattenData( data, index )`
pub(super) fn flatten_data(data: &[f64], index: &[VrmlValue]) -> Result<Vec<f64>, VrmlError> {
    check_len(index.len().saturating_mul(3))?;
    let mut out = Vec::with_capacity(index.len() * 3);
    for i in 0..index.len() {
        let stride = ix(index, i) * 3.0;
        out.extend([
            at(data, stride),
            at(data, stride + 1.0),
            at(data, stride + 2.0),
        ]);
    }
    Ok(out)
}

/// `expandLineIndex( index )`
pub(super) fn expand_line_index(index: &[VrmlValue]) -> Result<Vec<f64>, VrmlError> {
    let l = index.len();
    check_len(l.saturating_mul(2))?;
    let mut out = Vec::with_capacity(l * 2);
    let mut i = 0usize;
    while i < l {
        out.extend([ix(index, i), ix(index, i + 1)]);
        if is_minus_one(index, i + 2) || i + 2 >= l {
            i += 2;
        }
        i += 1;
    }
    Ok(out)
}

/// `expandLineData( data, index )`
pub(super) fn expand_line_data(data: &[f64], index: &[VrmlValue]) -> Result<Vec<f64>, VrmlError> {
    let l = index.len();
    check_len(l.saturating_mul(3))?;
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < l {
        let stride = (start as f64) * 3.0;
        out.extend([
            at(data, stride),
            at(data, stride + 1.0),
            at(data, stride + 2.0),
        ]);
        if is_minus_one(index, i + 2) || i + 2 >= l {
            i += 2;
            start += 1;
        }
        i += 1;
    }
    Ok(out)
}

/// `computeAttributeFromIndexedData( coordIndex, index, data, itemSize )`;
/// `coord_len` is `coordIndex.length` (the loop delimiter).
pub(super) fn attribute_from_indexed(
    coord_len: usize,
    index: &[f64],
    data: &[f64],
    item_size: usize,
) -> Result<Vec<f32>, VrmlError> {
    let groups = coord_len.div_ceil(3);
    check_len(groups.saturating_mul(3 * item_size))?;
    let get = |i: usize| index.get(i).copied().unwrap_or(f64::NAN);
    let mut out = Vec::with_capacity(groups * 3 * item_size);
    let mut i = 0;
    while i < coord_len {
        for v in [get(i), get(i + 1), get(i + 2)] {
            let base = v * item_size as f64;
            for k in 0..item_size {
                out.push(at(data, base + k as f64) as f32);
            }
        }
        i += 3;
    }
    Ok(out)
}

/// `computeAttributeFromFaceData( index, faceData )`
pub(super) fn attribute_from_face_data(
    index_len: usize,
    face_data: &[f64],
) -> Result<Vec<f32>, VrmlError> {
    let groups = index_len.div_ceil(3);
    check_len(groups.saturating_mul(9))?;
    let mut out = Vec::with_capacity(groups * 9);
    for j in 0..groups {
        let b = (j * 3) as f64;
        let v = [
            at(face_data, b) as f32,
            at(face_data, b + 1.0) as f32,
            at(face_data, b + 2.0) as f32,
        ];
        for _ in 0..3 {
            out.extend(v);
        }
    }
    Ok(out)
}

/// `computeAttributeFromLineData( index, lineData )`
pub(super) fn attribute_from_line_data(
    index_len: usize,
    line_data: &[f64],
) -> Result<Vec<f32>, VrmlError> {
    let groups = index_len.div_ceil(2);
    check_len(groups.saturating_mul(6))?;
    let mut out = Vec::with_capacity(groups * 6);
    for j in 0..groups {
        let b = (j * 3) as f64;
        let v = [
            at(line_data, b) as f32,
            at(line_data, b + 1.0) as f32,
            at(line_data, b + 2.0) as f32,
        ];
        out.extend(v);
        out.extend(v);
    }
    Ok(out)
}

/// `toNonIndexedAttribute( indices, new Float32BufferAttribute( array, itemSize ) )`
pub(super) fn to_non_indexed(
    indices: &[f64],
    array: &[f32],
    item_size: usize,
) -> Result<Vec<f32>, VrmlError> {
    check_len(indices.len().saturating_mul(item_size))?;
    let mut out = Vec::with_capacity(indices.len() * item_size);
    for &i in indices {
        let base = i * item_size as f64;
        for j in 0..item_size {
            out.push(at32(array, base + j as f64) as f32);
        }
    }
    Ok(out)
}

type V3 = [f64; 3];
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// `Vector3.normalize()`: divides by `length() || 1`.
pub(super) fn normalize(v: V3) -> V3 {
    let l = dot(v, v).sqrt();
    let d = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    [v[0] / d, v[1] / d, v[2] / d]
}
/// `Vector3.angleTo()`
fn angle_to(a: V3, b: V3) -> f64 {
    let denominator = (dot(a, a) * dot(b, b)).sqrt();
    if denominator == 0.0 {
        return std::f64::consts::FRAC_PI_2;
    }
    let theta = dot(a, b) / denominator;
    theta.clamp(-1.0, 1.0).acos()
}
fn from_array(data: &[f64], offset: f64) -> V3 {
    [
        at(data, offset),
        at(data, offset + 1.0),
        at(data, offset + 2.0),
    ]
}
/// Object key of a JS number (`-0` and `0` share the key "0").
fn key(v: f64) -> u64 {
    if v.is_nan() {
        f64::NAN.to_bits()
    } else {
        (v + 0.0).to_bits()
    }
}

/// `computeNormalAttribute( index, coord, creaseAngle )` and `weightedNormal`.
pub(super) fn compute_normal_attribute(
    index: &[f64],
    coord: Option<&[f64]>,
    crease_angle: &Jv,
) -> Result<Vec<f32>, VrmlError> {
    let faces_n = index.len().div_ceil(3);
    check_len(faces_n.saturating_mul(9))?;
    if faces_n == 0 {
        return Ok(Vec::new());
    }
    let coord = coord.ok_or(VrmlError::Malformed("geometry without coord node"))?;
    let get = |i: usize| index.get(i).copied().unwrap_or(f64::NAN);
    let mut faces: Vec<([f64; 3], V3)> = Vec::with_capacity(faces_n);
    let mut vertex_normals: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut i = 0;
    while i < index.len() {
        let (a, b, c) = (get(i), get(i + 1), get(i + 2));
        let va = from_array(coord, a * 3.0);
        let vb = from_array(coord, b * 3.0);
        let vc = from_array(coord, c * 3.0);
        let n = normalize(cross(sub(vc, vb), sub(va, vb)));
        let f = faces.len();
        for v in [a, b, c] {
            vertex_normals.entry(key(v)).or_default().push(f);
        }
        faces.push(([a, b, c], n));
        i += 3;
    }
    let strict_zero = matches!(crease_angle, Jv::Num(n) if *n == 0.0);
    let crease = crease_angle.num();
    let mut out = Vec::with_capacity(faces_n * 9);
    for (verts, n) in &faces {
        for v in verts {
            let w = if strict_zero {
                *n
            } else {
                let mut acc = [0.0; 3];
                if let Some(list) = vertex_normals.get(&key(*v)) {
                    for &f in list {
                        let m = faces[f].1;
                        if angle_to(m, *n) < crease {
                            acc = [acc[0] + m[0], acc[1] + m[1], acc[2] + m[2]];
                        }
                    }
                }
                acc
            };
            let w = normalize(w);
            out.extend([w[0] as f32, w[1] as f32, w[2] as f32]);
        }
    }
    Ok(out)
}

/// `SRGBToLinear()` as used by `ColorManagement.colorSpaceToWorking`.
pub(super) fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.0773993808
    } else {
        (c * 0.9478672986 + 0.0521327014).powf(2.4)
    }
}

/// `convertColorsToLinearSRGB( attribute )` for an item size 3 attribute.
pub(super) fn convert_colors_to_linear(values: &mut [f32]) {
    for c in values.as_chunks_mut::<3>().0 {
        for v in c {
            *v = srgb_to_linear(*v as f64) as f32;
        }
    }
}

/// Buffers of an r188 `SphereGeometry` (position, normal, uv, index).
pub(super) struct SphereBuffers {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    pub indices: Vec<u32>,
}

/// Port of r188 `SphereGeometry( radius, widthSegments, heightSegments,
/// phiStart, phiLength, thetaStart, thetaLength )`.
pub(super) fn sphere_buffers(
    radius: f64,
    width_segments: f64,
    height_segments: f64,
    phi_start: f64,
    phi_length: f64,
    theta_start: f64,
    theta_length: f64,
) -> Result<SphereBuffers, VrmlError> {
    use std::f64::consts::PI;
    let ws = js::max(3.0, width_segments.floor());
    let hs = js::max(2.0, height_segments.floor());
    if ws.is_nan() || hs.is_nan() {
        // Loops over NaN run zero times in JS: an empty geometry.
        return Ok(SphereBuffers {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
        });
    }
    if !ws.is_finite()
        || !hs.is_finite()
        || (ws + 1.0) * (hs + 1.0) * 3.0 > MAX_OUTPUT_SCALARS as f64
    {
        return Err(VrmlError::Limit);
    }
    let (w, h) = (ws as usize, hs as usize);
    let theta_end = js::min(theta_start + theta_length, PI);
    let mut grid: Vec<Vec<u32>> = Vec::with_capacity(h + 1);
    let mut b = SphereBuffers {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::new(),
    };
    let mut index = 0u32;
    for iy in 0..=h {
        let mut row = Vec::with_capacity(w + 1);
        let v = iy as f64 / hs;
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
            b.positions.extend([x as f32, y as f32, z as f32]);
            let n = normalize([x, y, z]);
            b.normals.extend([n[0] as f32, n[1] as f32, n[2] as f32]);
            b.uvs.extend([(u + u_offset) as f32, (1.0 - v) as f32]);
            row.push(index);
            index += 1;
        }
        grid.push(row);
    }
    for iy in 0..h {
        for ix in 0..w {
            let a = grid[iy][ix + 1];
            let bb = grid[iy][ix];
            let c = grid[iy + 1][ix];
            let d = grid[iy + 1][ix + 1];
            if iy != 0 || theta_start > 0.0 {
                b.indices.extend([a, bb, d]);
            }
            if iy != h - 1 || theta_end < PI {
                b.indices.extend([bb, c, d]);
            }
        }
    }
    Ok(b)
}

/// `paintFaces( geometry, radius, angles, colors, topDown )`: returns the
/// item size 3 color attribute (unreferenced vertices stay black).
pub(super) fn paint_faces(
    sphere: &SphereBuffers,
    radius: f64,
    angles: Option<&[VrmlValue]>,
    colors: &[[f64; 3]],
    top_down: bool,
) -> Result<Vec<f32>, VrmlError> {
    use std::f64::consts::PI;
    let mut thresholds = Vec::with_capacity(colors.len());
    let start_angle = if top_down { 0.0 } else { PI };
    for i in 0..colors.len() {
        let angle = if i == 0 {
            0.0
        } else {
            // `angles[ i - 1 ]` throws in JS when the angle field is missing.
            let angles = angles.ok_or(VrmlError::Malformed(
                "Background color list without matching angle field",
            ))?;
            js::to_number(angles.get(i - 1))
        };
        let angle = if top_down { angle } else { start_angle - angle };
        // Vector3.setFromSphericalCoords( radius, angle, 0 ).y
        thresholds.push(angle.cos() * radius);
    }
    let count = sphere.positions.len() / 3;
    let mut out = vec![0f32; count * 3];
    for &index in &sphere.indices {
        let index = index as usize;
        let y = sphere
            .positions
            .get(index * 3 + 1)
            .copied()
            .unwrap_or(f32::NAN) as f64;
        let mut pair: Option<(usize, usize)> = None;
        let mut t = 1.0;
        for j in 1..thresholds.len() {
            pair = Some((j - 1, j));
            let (ta, tb) = (thresholds[j - 1], thresholds[j]);
            let hit = if top_down {
                y <= ta && y > tb
            } else {
                y >= ta && y < tb
            };
            if hit {
                t = (ta - y).abs() / (ta - tb).abs();
                break;
            }
        }
        // `colors[ undefined ]` would make `color.copy()` throw in JS.
        let (a, b) = pair.ok_or(VrmlError::Malformed("Background needs at least two colors"))?;
        let (ca, cb) = (colors[a], colors[b]);
        let c = [
            ca[0] + (cb[0] - ca[0]) * t,
            ca[1] + (cb[1] - ca[1]) * t,
            ca[2] + (cb[2] - ca[2]) * t,
        ];
        if let Some(slot) = out.get_mut(index * 3..index * 3 + 3) {
            for k in 0..3 {
                slot[k] = srgb_to_linear(c[k]) as f32;
            }
        }
    }
    Ok(out)
}
