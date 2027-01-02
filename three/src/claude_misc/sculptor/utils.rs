//! Port of r188 `examples/jsm/misc/SculptorUtils.js` (adapted from SculptGL, MIT;
//! see the parent module for the notice).
//!
//! Vectors are `[f64; 3]` (JS number arrays). `getMemory` is ported as
//! [`ScratchMemory`] with the same growth policy; the other Rust ports allocate
//! owned `Vec`s at each call site instead, which is equivalent because every r188
//! caller copies (`slice()`) its view before another `getMemory` call can reuse
//! the shared buffer.

/// `TRI_INDEX`: the fourth face slot marking a triangle.
pub const TRI_INDEX: u32 = 4_294_967_295;
/// `MAX_FLAG`: tag/sculpt flags roll over at this value.
pub const MAX_FLAG: i32 = 0x7fff_ffff;
const RAY_EPSILON: f64 = 1e-15;

/// `getMemory`: a growable shared scratch buffer (initially 100000 bytes).
#[derive(Clone, Debug)]
pub struct ScratchMemory {
    buffer: Vec<u8>,
}
impl Default for ScratchMemory {
    fn default() -> Self {
        Self {
            buffer: vec![0; 100_000],
        }
    }
}
impl ScratchMemory {
    pub fn new() -> Self {
        Self::default()
    }
    /// Grows to `max(byte_length, 2 * current)` when too small, like r188.
    pub fn get_memory(&mut self, byte_length: usize) -> &mut [u8] {
        if self.buffer.len() < byte_length {
            let len = byte_length.max(self.buffer.len().saturating_mul(2));
            self.buffer = vec![0; len];
        }
        &mut self.buffer
    }
}

/// `replaceElement`: replaces the first occurrence.
pub fn replace_element(array: &mut [u32], old_value: u32, new_value: u32) {
    if let Some(slot) = array.iter_mut().find(|v| **v == old_value) {
        *slot = new_value;
    }
}

/// `removeElement`: swaps the first occurrence with the last element and pops.
pub fn remove_element(array: &mut Vec<u32>, value: u32) {
    if let Some(i) = array.iter().position(|&v| v == value) {
        array.swap_remove(i);
    }
}

/// `tidy`: sorts ascending and removes duplicates in place.
pub fn tidy(array: &mut Vec<u32>) {
    if array.len() < 2 {
        return;
    }
    array.sort_unstable();
    let mut write_index = 1;
    for i in 1..array.len() {
        if array[write_index - 1] != array[i] {
            array[write_index] = array[i];
            write_index += 1;
        }
    }
    array.truncate(write_index);
}

pub(crate) fn hypot3(a: f64, b: f64, c: f64) -> f64 {
    a.hypot(b).hypot(c)
}

fn cross(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `sqrDist`.
pub fn sqr_dist(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    dx * dx + dy * dy + dz * dz
}

fn set_ray_intersection(
    target: Option<&mut [f64; 3]>,
    origin: &[f64; 3],
    direction: &[f64; 3],
    distance: f64,
) {
    let Some(target) = target else { return };
    target[0] = origin[0] + direction[0] * distance;
    target[1] = origin[1] + direction[1] * distance;
    target[2] = origin[2] + direction[2] * distance;
}

fn js_max3(a: f64, b: f64, c: f64) -> f64 {
    if a.is_nan() || b.is_nan() || c.is_nan() {
        f64::NAN
    } else {
        a.max(b).max(c)
    }
}
fn max_abs_js(v: &[f64; 3]) -> f64 {
    js_max3(v[0].abs(), v[1].abs(), v[2].abs())
}

/// `intersectionRayTriangleScaled`: rescaled Möller–Trumbore used when the plain
/// test overflows or underflows.
fn intersection_ray_triangle_scaled(
    orig: &[f64; 3],
    dir: &[f64; 3],
    v1: &[f64; 3],
    v2: &[f64; 3],
    v3: &[f64; 3],
    vert_inter: Option<&mut [f64; 3]>,
) -> f64 {
    let mut edge1 = sub(v2, v1);
    let mut edge2 = sub(v3, v1);
    let edge1_scale = max_abs_js(&edge1);
    let edge2_scale = max_abs_js(&edge2);
    let dir_scale = max_abs_js(dir);
    if edge1_scale == 0.0
        || edge2_scale == 0.0
        || dir_scale == 0.0
        || !edge1_scale.is_finite()
        || !edge2_scale.is_finite()
        || !dir_scale.is_finite()
    {
        return -1.0;
    }
    for c in &mut edge1 {
        *c /= edge1_scale;
    }
    for c in &mut edge2 {
        *c /= edge2_scale;
    }
    let scaled_dir = [dir[0] / dir_scale, dir[1] / dir_scale, dir[2] / dir_scale];
    let pvec = cross(&scaled_dir, &edge2);
    let det = dot(&edge1, &pvec);
    let determinant_scale = hypot3(edge1[0], edge1[1], edge1[2])
        * hypot3(edge2[0], edge2[1], edge2[2])
        * hypot3(scaled_dir[0], scaled_dir[1], scaled_dir[2]);
    if det.abs() <= RAY_EPSILON * determinant_scale {
        return -1.0;
    }
    let inv_det = 1.0 / det;
    let mut tvec = sub(orig, v1);
    let translation_scale = max_abs_js(&tvec);
    if !translation_scale.is_finite() {
        return -1.0;
    }
    if translation_scale != 0.0 {
        for c in &mut tvec {
            *c /= translation_scale;
        }
    }
    let u = dot(&tvec, &pvec) * inv_det * translation_scale / edge1_scale;
    if u < -RAY_EPSILON || u > 1.0 + RAY_EPSILON {
        return -1.0;
    }
    let qvec = cross(&tvec, &edge1);
    let v = dot(&scaled_dir, &qvec) * inv_det * translation_scale / edge2_scale;
    if v < -RAY_EPSILON || u + v > 1.0 + RAY_EPSILON {
        return -1.0;
    }
    let t = dot(&edge2, &qvec) * inv_det * translation_scale / dir_scale;
    if t < -RAY_EPSILON {
        return -1.0;
    }
    set_ray_intersection(vert_inter, orig, dir, t);
    t
}

/// `intersectionRayTriangle`: returns the ray distance or `-1`; writes the hit
/// point into `vert_inter` when given.
pub fn intersection_ray_triangle(
    orig: &[f64; 3],
    dir: &[f64; 3],
    v1: &[f64; 3],
    v2: &[f64; 3],
    v3: &[f64; 3],
    vert_inter: Option<&mut [f64; 3]>,
) -> f64 {
    let edge1 = sub(v2, v1);
    let edge2 = sub(v3, v1);
    let pvec = cross(dir, &edge2);
    let det = dot(&edge1, &pvec);
    let determinant_scale = hypot3(edge1[0], edge1[1], edge1[2])
        * hypot3(edge2[0], edge2[1], edge2[2])
        * hypot3(dir[0], dir[1], dir[2]);
    let determinant_tolerance = RAY_EPSILON * determinant_scale;
    if !det.is_finite() || !determinant_scale.is_finite() || determinant_tolerance == 0.0 {
        return intersection_ray_triangle_scaled(orig, dir, v1, v2, v3, vert_inter);
    }
    if det.abs() <= determinant_tolerance {
        return -1.0;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(orig, v1);
    let u = dot(&tvec, &pvec) * inv_det;
    if !u.is_finite() {
        return intersection_ray_triangle_scaled(orig, dir, v1, v2, v3, vert_inter);
    }
    if u < -RAY_EPSILON || u > 1.0 + RAY_EPSILON {
        return -1.0;
    }
    let qvec = cross(&tvec, &edge1);
    let v = dot(dir, &qvec) * inv_det;
    if !v.is_finite() {
        return intersection_ray_triangle_scaled(orig, dir, v1, v2, v3, vert_inter);
    }
    if v < -RAY_EPSILON || u + v > 1.0 + RAY_EPSILON {
        return -1.0;
    }
    let t = dot(&edge2, &qvec) * inv_det;
    if !t.is_finite() {
        return intersection_ray_triangle_scaled(orig, dir, v1, v2, v3, vert_inter);
    }
    if t < -RAY_EPSILON {
        return -1.0;
    }
    set_ray_intersection(vert_inter, orig, dir, t);
    t
}

/// `distanceSqToSegment`.
pub fn distance_sq_to_segment(point: &[f64; 3], v1: &[f64; 3], v2: &[f64; 3]) -> f64 {
    let (ptx, pty, ptz) = (point[0] - v1[0], point[1] - v1[1], point[2] - v1[2]);
    let (vx, vy, vz) = (v2[0] - v1[0], v2[1] - v1[1], v2[2] - v1[2]);
    let length_squared = vx * vx + vy * vy + vz * vz;
    if length_squared == 0.0 {
        return ptx * ptx + pty * pty + ptz * ptz;
    }
    let t = (ptx * vx + pty * vy + ptz * vz) / length_squared;
    if t < 0.0 {
        return ptx * ptx + pty * pty + ptz * ptz;
    }
    if t > 1.0 {
        let (dx, dy, dz) = (point[0] - v2[0], point[1] - v2[1], point[2] - v2[2]);
        return dx * dx + dy * dy + dz * dz;
    }
    let rx = point[0] - v1[0] - t * vx;
    let ry = point[1] - v1[1] - t * vy;
    let rz = point[2] - v1[2] - t * vz;
    rx * rx + ry * ry + rz * rz
}

fn js_min3(a: f64, b: f64, c: f64) -> f64 {
    if a.is_nan() || b.is_nan() || c.is_nan() {
        f64::NAN
    } else {
        a.min(b).min(c)
    }
}

/// `distanceSqToTriangle`: closest-point region test (Ericson), with a segment
/// fallback for degenerate triangles.
pub fn distance_sq_to_triangle(
    point: &[f64; 3],
    v1: &[f64; 3],
    v2: &[f64; 3],
    v3: &[f64; 3],
) -> f64 {
    let (abx, aby, abz) = (v2[0] - v1[0], v2[1] - v1[1], v2[2] - v1[2]);
    let (acx, acy, acz) = (v3[0] - v1[0], v3[1] - v1[1], v3[2] - v1[2]);
    let (bcx, bcy, bcz) = (v3[0] - v2[0], v3[1] - v2[1], v3[2] - v2[2]);
    let cross_x = aby * acz - abz * acy;
    let cross_y = abz * acx - abx * acz;
    let cross_z = abx * acy - aby * acx;
    let area_squared = cross_x * cross_x + cross_y * cross_y + cross_z * cross_z;
    let max_edge_squared = js_max3(
        abx * abx + aby * aby + abz * abz,
        acx * acx + acy * acy + acz * acz,
        bcx * bcx + bcy * bcy + bcz * bcz,
    );
    if area_squared <= f64::EPSILON * max_edge_squared * max_edge_squared {
        return js_min3(
            distance_sq_to_segment(point, v1, v2),
            distance_sq_to_segment(point, v2, v3),
            distance_sq_to_segment(point, v3, v1),
        );
    }
    let (apx, apy, apz) = (point[0] - v1[0], point[1] - v1[1], point[2] - v1[2]);
    let d1 = abx * apx + aby * apy + abz * apz;
    let d2 = acx * apx + acy * apy + acz * apz;
    if d1 <= 0.0 && d2 <= 0.0 {
        return apx * apx + apy * apy + apz * apz;
    }
    let (bpx, bpy, bpz) = (point[0] - v2[0], point[1] - v2[1], point[2] - v2[2]);
    let d3 = abx * bpx + aby * bpy + abz * bpz;
    let d4 = acx * bpx + acy * bpy + acz * bpz;
    if d3 >= 0.0 && d4 <= d3 {
        return bpx * bpx + bpy * bpy + bpz * bpz;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let (dx, dy, dz) = (apx - abx * v, apy - aby * v, apz - abz * v);
        return dx * dx + dy * dy + dz * dz;
    }
    let (cpx, cpy, cpz) = (point[0] - v3[0], point[1] - v3[1], point[2] - v3[2]);
    let d5 = abx * cpx + aby * cpy + abz * cpz;
    let d6 = acx * cpx + acy * cpy + acz * cpz;
    if d6 >= 0.0 && d5 <= d6 {
        return cpx * cpx + cpy * cpy + cpz * cpz;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let (dx, dy, dz) = (apx - acx * w, apy - acy * w, apz - acz * w);
        return dx * dx + dy * dy + dz * dz;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let (edge_x, edge_y, edge_z) = (v3[0] - v2[0], v3[1] - v2[1], v3[2] - v2[2]);
        let w = (d4 - d3) / (d4 - d3 + d5 - d6);
        let (dx, dy, dz) = (bpx - edge_x * w, bpy - edge_y * w, bpz - edge_z * w);
        return dx * dx + dy * dy + dz * dz;
    }
    let denominator = va + vb + vc;
    let inverse = 1.0 / denominator;
    let v = vb * inverse;
    let w = vc * inverse;
    let dx = apx - abx * v - acx * w;
    let dy = apy - aby * v - acy * w;
    let dz = apz - abz * v - acz * w;
    dx * dx + dy * dy + dz * dz
}

/// `triangleInsideSphere`.
pub fn triangle_inside_sphere(
    point: &[f64; 3],
    radius_squared: f64,
    v1: &[f64; 3],
    v2: &[f64; 3],
    v3: &[f64; 3],
) -> bool {
    distance_sq_to_triangle(point, v1, v2, v3) < radius_squared
}

/// `falloff`: `3d^4 - 4d^3 + 1`.
pub fn falloff(dist: f64) -> f64 {
    let d2 = dist * dist;
    3.0 * d2 * d2 - 4.0 * d2 * dist + 1.0
}
