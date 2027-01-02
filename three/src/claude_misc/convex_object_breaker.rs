//! `ConvexObjectBreaker`, source-level port of Three.js r188
//! `examples/jsm/misc/ConvexObjectBreaker.js` (commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported:
//! - `constructor(minSizeForBreak = 1.4, smallDelta = 0.0001)`.
//! - `prepareBreakableObject` (the `userData` fields `mass`, `velocity`,
//!   `angularVelocity`, `breakable` are plain fields of [`BreakableObject`]).
//! - `subdivideByImpact` with the nested `subdivideRadial` recursion: same
//!   stop test, same radial / random plane construction branches, same
//!   depth-first order of the debris list, same order of `Math.random()`
//!   calls (the RNG is an explicit `&mut dyn FnMut() -> f64` returning values
//!   in `[0, 1)`).
//! - `cutByPlane`: coplanar-edge marking, edge classification with
//!   `smallDelta`, plane/segment intersection points, the "fast and
//!   imprecise" mass (`mass * 0.5`), centre of mass, `radius` (component-wise
//!   maximum, as the JS) and the `numPoints > 4` piece creation with the
//!   parent's material, quaternion, velocity and angular velocity.
//! - Static helpers `transformFreeVector`, `transformFreeVectorInverse`,
//!   `transformTiedVectorInverse`, `transformPlaneToLocalSpace`.
//! - Private helpers hand-copied from three.js core (the reference tree has no
//!   core `src/`): `Matrix4.compose`, `Plane.setFromCoplanarPoints`,
//!   `Plane.coplanarPoint`, `Plane.intersectLine`, `Vector3.applyAxisAngle`
//!   (`Quaternion.setFromAxisAngle` + `applyQuaternion`), `Vector3.normalize`
//!   (zero length stays zero). All internal math is `f64` like JS; public
//!   records use the crate's `f32` math types.
//!
//! Not ported:
//! - `Mesh`/`Object3D`/material objects: a piece is a [`BreakableObject`]
//!   record (geometry, material index, position, quaternion, scale and the
//!   `userData` fields). No scene graph, no `updateMatrix` side effect.
//! - The preallocated temporaries (`tempLine1`, `tempPlane*`, `tempVector3*`,
//!   `tempCM*`, `tempResultObjects`) and the `segments` boolean array: the
//!   processed-edge marks are a per-call hash set with the same
//!   `i0 * numPoints + i1` keys (the JS array is reset for `numPoints²`
//!   entries at each call, so the observable behaviour is the same).
//!
//! Deviations from the JS:
//! - `ConvexGeometry`: the r188 addon builds a Quickhull hull and outputs a
//!   non-indexed geometry with `position` and flat `normal` per hull triangle.
//!   This port uses the crate's independent incremental hull
//!   ([`crate::ConvexGeometry`] / [`crate::ConvexHull`], `three/src/hull.rs`)
//!   and converts it to the same non-indexed `position` + `normal` layout.
//!   Differences: triangle order, starting vertex of each triangle and the
//!   tolerance (`extent * 1e-7` instead of Quickhull's `3 * EPSILON * sum of
//!   max abs coordinates`) differ; exact duplicate points are removed before
//!   the hull call (the crate hull also deduplicates, this only keeps its
//!   16384-point input limit from being hit by duplicates); and where the
//!   crate hull rejects the point set (fewer than 4 unique points, coplanar
//!   or degenerate set, precision failure, more than 16384 unique points or
//!   more than 2048 hull vertices) the piece is not created (`object1` /
//!   `object2` stays `None` and is not counted), whereas the JS Quickhull
//!   silently produces an empty or degenerate geometry.
//! - The JS reads each face normal as `(normals[a], normals[a] + 1,
//!   normals[a] + 2)` (the scalar at flat index `a`, plus 1 and plus 2). This
//!   r188 quirk is kept exactly; a flat index past the array reads as NaN like
//!   `undefined` in JS.
//! - The JS `transformTiedVectorInverse` subtracts the translation after the
//!   transposed rotation (not the true inverse for rotated objects); kept.
//! - On the "segment does not intersect plane" internal error the JS logs,
//!   writes to the misspelt `output.segmentedObject1/2` and returns 0, leaving
//!   the previous `object1`/`object2` in place (which `subdivideByImpact` then
//!   re-reads). Here [`ConvexObjectBreakerError::Internal`] is returned and
//!   `subdivide_by_impact` propagates it.
//! - Geometry requirements the JS leaves to a `TypeError` are errors: missing
//!   `position` / `normal`, `position` item size other than 3, vertex or index
//!   count not a multiple of 3 (the JS would read `undefined` past the end).
//! - Limits: at most 16384 faces per `cutByPlane` call (the coplanar marking
//!   is quadratic) and at most 65536 debris pieces per `subdivideByImpact`
//!   call, and a recursion depth of 1024 cut levels (only reachable with an
//!   RNG that returns values of 1 or more); exceeding them returns
//!   [`ConvexObjectBreakerError::Limit`].
use crate::{
    AttributeError, BufferAttribute, BufferGeometryData, ConvexError, ConvexGeometry, Matrix4,
    Plane, Quaternion, Vector3,
};
use std::collections::HashSet;
use std::fmt;

type V = [f64; 3];

const MAX_FACES: usize = 16_384;
const MAX_DEBRIS: usize = 65_536;
const MAX_DEPTH: u64 = 1024;

/// Errors of [`ConvexObjectBreaker`].
#[derive(Clone, Debug, PartialEq)]
pub enum ConvexObjectBreakerError {
    Malformed(&'static str),
    /// The JS `console.error('Internal error: ...')` branch.
    Internal(&'static str),
    Limit,
    Attribute(AttributeError),
    Convex(ConvexError),
}
impl fmt::Display for ConvexObjectBreakerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(m) => write!(f, "ConvexObjectBreaker: malformed geometry: {m}"),
            Self::Internal(m) => write!(f, "ConvexObjectBreaker: internal error: {m}"),
            Self::Limit => write!(f, "ConvexObjectBreaker: size or count limit exceeded"),
            Self::Attribute(e) => write!(f, "ConvexObjectBreaker: {e}"),
            Self::Convex(e) => write!(f, "ConvexObjectBreaker: {e}"),
        }
    }
}
impl std::error::Error for ConvexObjectBreakerError {}
impl From<AttributeError> for ConvexObjectBreakerError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}
impl From<ConvexError> for ConvexObjectBreakerError {
    fn from(e: ConvexError) -> Self {
        Self::Convex(e)
    }
}

/// Mirrors a breakable r188 `Mesh` with the `userData` members written by
/// `prepareBreakableObject`. `material` is an opaque index the caller owns;
/// pieces inherit it (the JS passes `object.material` on).
#[derive(Clone, Debug, PartialEq)]
pub struct BreakableObject {
    pub geometry: BufferGeometryData,
    pub material: usize,
    pub position: Vector3,
    pub quaternion: Quaternion,
    pub scale: Vector3,
    /// `userData.mass`.
    pub mass: f64,
    /// `userData.velocity`.
    pub velocity: Vector3,
    /// `userData.angularVelocity`.
    pub angular_velocity: Vector3,
    /// `userData.breakable`.
    pub breakable: bool,
}
impl BreakableObject {
    /// `new Mesh(geometry, material)`: position zero, identity quaternion,
    /// unit scale; `userData` fields zero / false until
    /// [`ConvexObjectBreaker::prepare_breakable_object`].
    pub fn new(geometry: BufferGeometryData, material: usize) -> Self {
        Self {
            geometry,
            material,
            position: Vector3::ZERO,
            quaternion: Quaternion::default(),
            scale: Vector3::ONE,
            mass: 0.0,
            velocity: Vector3::ZERO,
            angular_velocity: Vector3::ZERO,
            breakable: false,
        }
    }
}

/// `{ object1, object2 }` output of `cutByPlane`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutByPlaneOutput {
    pub object1: Option<BreakableObject>,
    pub object2: Option<BreakableObject>,
}

/// Mirrors r188 `ConvexObjectBreaker`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvexObjectBreaker {
    /// Min size a debris can have to break (JS default 1.4).
    pub min_size_for_break: f64,
    /// Max distance to consider that a point belongs to a plane (JS default 0.0001).
    pub small_delta: f64,
}
impl Default for ConvexObjectBreaker {
    fn default() -> Self {
        Self::new()
    }
}

// ------------------------------------------------------------ f64 helpers

fn v(a: Vector3) -> V {
    [a.x as f64, a.y as f64, a.z as f64]
}
fn to_v3(a: V) -> Vector3 {
    Vector3::new(a[0] as f32, a[1] as f32, a[2] as f32)
}
fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// `Vector3.normalize`: `divideScalar(length() || 1)`.
fn normalize(a: V) -> V {
    let l = dot(a, a).sqrt();
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    scale(a, 1.0 / l)
}
/// JS `Math.max` (NaN propagates).
fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
/// `Vector3.applyAxisAngle(axis, angle)` (axis assumed normalized, as in JS).
fn apply_axis_angle(p: V, axis: V, angle: f64) -> V {
    let half = angle / 2.0;
    let s = half.sin();
    let (qx, qy, qz, qw) = (axis[0] * s, axis[1] * s, axis[2] * s, half.cos());
    let (vx, vy, vz) = (p[0], p[1], p[2]);
    let tx = 2.0 * (qy * vz - qz * vy);
    let ty = 2.0 * (qz * vx - qx * vz);
    let tz = 2.0 * (qx * vy - qy * vx);
    [
        vx + qw * tx + qy * tz - qz * ty,
        vy + qw * ty + qz * tx - qx * tz,
        vz + qw * tz + qx * ty - qy * tx,
    ]
}
/// `Matrix4.compose(position, quaternion, scale)`.
fn compose(p: Vector3, q: Quaternion, s: Vector3) -> [f64; 16] {
    let (x, y, z, w) = (q.x as f64, q.y as f64, q.z as f64, q.w as f64);
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    let (sx, sy, sz) = (s.x as f64, s.y as f64, s.z as f64);
    [
        (1.0 - (yy + zz)) * sx,
        (xy + wz) * sx,
        (xz - wy) * sx,
        0.0,
        (xy - wz) * sy,
        (1.0 - (xx + zz)) * sy,
        (yz + wx) * sy,
        0.0,
        (xz + wy) * sz,
        (yz - wx) * sz,
        (1.0 - (xx + yy)) * sz,
        0.0,
        p.x as f64,
        p.y as f64,
        p.z as f64,
        1.0,
    ]
}
fn m64(m: &Matrix4) -> [f64; 16] {
    m.elements.map(|x| x as f64)
}

#[derive(Clone, Copy, Debug)]
struct Plane64 {
    normal: V,
    constant: f64,
}
impl Plane64 {
    fn from(p: Plane) -> Self {
        Self {
            normal: v(p.normal),
            constant: p.constant as f64,
        }
    }
    fn to_plane(self) -> Plane {
        Plane::new(to_v3(self.normal), self.constant as f32)
    }
    /// `Plane.setFromCoplanarPoints(a, b, c)`.
    fn from_coplanar_points(a: V, b: V, c: V) -> Self {
        let normal = normalize(cross(sub(c, b), sub(a, b)));
        Self {
            normal,
            constant: -dot(a, normal),
        }
    }
    fn distance_to_point(self, p: V) -> f64 {
        dot(self.normal, p) + self.constant
    }
    /// `Plane.coplanarPoint`.
    fn coplanar_point(self) -> V {
        scale(self.normal, -self.constant)
    }
    /// `Plane.intersectLine(line, target)`.
    fn intersect_line(self, start: V, end: V) -> Option<V> {
        let direction = sub(end, start);
        let denominator = dot(self.normal, direction);
        if denominator == 0.0 {
            if self.distance_to_point(start) == 0.0 {
                return Some(start);
            }
            return None;
        }
        let t = -(dot(start, self.normal) + self.constant) / denominator;
        if !(0.0..=1.0).contains(&t) {
            return None;
        }
        Some(add(start, scale(direction, t)))
    }
}

fn free_vector(v: V, e: &[f64; 16]) -> V {
    let [x, y, z] = v;
    [
        e[0] * x + e[4] * y + e[8] * z,
        e[1] * x + e[5] * y + e[9] * z,
        e[2] * x + e[6] * y + e[10] * z,
    ]
}
fn free_vector_inverse(v: V, e: &[f64; 16]) -> V {
    let [x, y, z] = v;
    [
        e[0] * x + e[1] * y + e[2] * z,
        e[4] * x + e[5] * y + e[6] * z,
        e[8] * x + e[9] * y + e[10] * z,
    ]
}
fn tied_vector_inverse(v: V, e: &[f64; 16]) -> V {
    let [x, y, z] = v;
    [
        e[0] * x + e[1] * y + e[2] * z - e[12],
        e[4] * x + e[5] * y + e[6] * z - e[13],
        e[8] * x + e[9] * y + e[10] * z - e[14],
    ]
}
fn plane_to_local(plane: Plane64, e: &[f64; 16]) -> Plane64 {
    let reference = tied_vector_inverse(plane.coplanar_point(), e);
    let normal = free_vector_inverse(plane.normal, e);
    Plane64 {
        normal,
        constant: -dot(reference, normal),
    }
}

fn flat(a: &crate::AttributeData) -> Result<Vec<f64>, AttributeError> {
    let n = a
        .count()
        .checked_mul(a.item_size())
        .ok_or(AttributeError::Limit)?;
    let mut out = Vec::with_capacity(n);
    for i in 0..a.count() {
        for c in 0..a.item_size() {
            out.push(a.get_component(i, c)?);
        }
    }
    Ok(out)
}

/// `new ConvexGeometry(points)` through the crate hull, as the r188 non-indexed
/// `position` + `normal` layout. `None` where the crate hull rejects the set.
fn convex_geometry(points: &[V]) -> Result<Option<BufferGeometryData>, ConvexObjectBreakerError> {
    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(points.len());
    for p in points {
        let q = to_v3(*p);
        let key = q.to_array().map(|x| if x == 0.0 { 0 } else { x.to_bits() });
        if seen.insert(key) {
            unique.push(q);
        }
    }
    let Ok(hull) = ConvexGeometry::new(&unique) else {
        return Ok(None);
    };
    let g = hull.into_geometry();
    let mut positions = Vec::with_capacity(g.indices.len() * 3);
    let mut normals = Vec::with_capacity(g.indices.len() * 3);
    for &i in &g.indices {
        let i = i as usize;
        let p = g
            .positions
            .get(i)
            .ok_or(ConvexObjectBreakerError::Internal("hull index"))?;
        let n = g
            .normals
            .get(i)
            .ok_or(ConvexObjectBreakerError::Internal("hull normal"))?;
        positions.extend(p.to_array());
        normals.extend(n.to_array());
    }
    let mut out = BufferGeometryData::new();
    out.set_attribute("position", BufferAttribute::new(positions, 3, false)?)?;
    out.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
    Ok(Some(out))
}

impl ConvexObjectBreaker {
    /// `new ConvexObjectBreaker()` with the JS defaults (1.4, 0.0001).
    pub fn new() -> Self {
        Self::with_params(1.4, 0.0001)
    }
    /// `new ConvexObjectBreaker(minSizeForBreak, smallDelta)`.
    pub fn with_params(min_size_for_break: f64, small_delta: f64) -> Self {
        Self {
            min_size_for_break,
            small_delta,
        }
    }

    /// `prepareBreakableObject(object, mass, velocity, angularVelocity, breakable)`.
    #[doc(alias = "prepareBreakableObject")]
    pub fn prepare_breakable_object(
        &self,
        object: &mut BreakableObject,
        mass: f64,
        velocity: Vector3,
        angular_velocity: Vector3,
        breakable: bool,
    ) {
        object.mass = mass;
        object.velocity = velocity;
        object.angular_velocity = angular_velocity;
        object.breakable = breakable;
    }

    /// `subdivideByImpact(object, pointOfImpact, normal, maxRadialIterations,
    /// maxRandomIterations)`. `random` stands in for `Math.random()`.
    /// The debris list may contain `object` itself, as in JS.
    #[doc(alias = "subdivideByImpact")]
    pub fn subdivide_by_impact(
        &self,
        object: BreakableObject,
        point_of_impact: Vector3,
        normal: Vector3,
        max_radial_iterations: u32,
        max_random_iterations: u32,
        random: &mut dyn FnMut() -> f64,
    ) -> Result<Vec<BreakableObject>, ConvexObjectBreakerError> {
        let poi = v(point_of_impact);
        let n = v(normal);
        let temp_vector3 = add(poi, n);
        let plane1 = Plane64::from_coplanar_points(poi, v(object.position), temp_vector3);
        let mut ctx = Radial {
            breaker: self,
            debris: Vec::new(),
            poi,
            normal: n,
            object_position: v(object.position),
            temp_vector3,
            plane1,
            max_radial: max_radial_iterations as u64,
            max_total: max_random_iterations as u64 + max_radial_iterations as u64,
            random,
        };
        ctx.subdivide(object, 0.0, 2.0 * std::f64::consts::PI, 0)?;
        Ok(ctx.debris)
    }

    /// `cutByPlane(object, plane, output)`: returns the number of pieces and
    /// writes them to `output.object1` / `output.object2`.
    #[doc(alias = "cutByPlane")]
    pub fn cut_by_plane(
        &self,
        object: &BreakableObject,
        plane: Plane,
        output: &mut CutByPlaneOutput,
    ) -> Result<usize, ConvexObjectBreakerError> {
        self.cut_by_plane64(object, Plane64::from(plane), output)
    }

    fn cut_by_plane64(
        &self,
        object: &BreakableObject,
        plane: Plane64,
        output: &mut CutByPlaneOutput,
    ) -> Result<usize, ConvexObjectBreakerError> {
        let geometry = &object.geometry;
        geometry.validate()?;
        let position = geometry
            .get_attribute("position")
            .ok_or(ConvexObjectBreakerError::Malformed("missing position"))?;
        if position.item_size() != 3 {
            return Err(ConvexObjectBreakerError::Malformed("position item size"));
        }
        let normal_attr = geometry
            .get_attribute("normal")
            .ok_or(ConvexObjectBreakerError::Malformed("missing normal"))?;
        let coords = flat(position)?;
        let normals = flat(normal_attr)?;
        let num_points = coords.len() / 3;
        let indices = geometry.get_index();
        let num_faces = match indices {
            Some(ix) => {
                if ix.len() % 3 != 0 {
                    return Err(ConvexObjectBreakerError::Malformed(
                        "index count not a multiple of 3",
                    ));
                }
                ix.len() / 3
            }
            None => {
                if num_points % 3 != 0 {
                    return Err(ConvexObjectBreakerError::Malformed(
                        "vertex count not a multiple of 3",
                    ));
                }
                num_points / 3
            }
        };
        if num_faces > MAX_FACES {
            return Err(ConvexObjectBreakerError::Limit);
        }
        let vertex = |face: usize, vert: usize| -> usize {
            let idx = face * 3 + vert;
            match indices {
                Some(ix) => ix[idx] as usize,
                None => idx,
            }
        };
        let normal_at = |flat_index: usize| -> V {
            // JS: n.set( normals[ a ], normals[ a ] + 1, normals[ a ] + 2 )
            let s = normals.get(flat_index).copied().unwrap_or(f64::NAN);
            [s, s + 1.0, s + 2.0]
        };

        let mut points1: Vec<V> = Vec::new();
        let mut points2: Vec<V> = Vec::new();
        let delta = self.small_delta;
        let np = num_points as u64;
        let key = |a: usize, b: usize| a as u64 * np + b as u64;
        let mut segments: HashSet<u64> = HashSet::new();

        // Iterate through the faces to mark edges shared by coplanar faces
        for i in 0..num_faces.saturating_sub(1) {
            let a1 = vertex(i, 0);
            let b1 = vertex(i, 1);
            let c1 = vertex(i, 2);
            let n0 = normal_at(a1);
            for j in i + 1..num_faces {
                let a2 = vertex(j, 0);
                let b2 = vertex(j, 1);
                let c2 = vertex(j, 2);
                let n1 = normal_at(a2);
                let coplanar = 1.0 - dot(n0, n1) < delta;
                if coplanar {
                    if a1 == a2 || a1 == b2 || a1 == c2 {
                        if b1 == a2 || b1 == b2 || b1 == c2 {
                            segments.insert(key(a1, b1));
                            segments.insert(key(b1, a1));
                        } else {
                            segments.insert(key(c1, a1));
                            segments.insert(key(a1, c1));
                        }
                    } else if b1 == a2 || b1 == b2 || b1 == c2 {
                        segments.insert(key(c1, b1));
                        segments.insert(key(b1, c1));
                    }
                }
            }
        }

        // Transform the plane to object local space
        let matrix = compose(object.position, object.quaternion, object.scale);
        let local_plane = plane_to_local(plane, &matrix);

        let point = |i: usize| -> V { [coords[3 * i], coords[3 * i + 1], coords[3 * i + 2]] };
        for i in 0..num_faces {
            let va = vertex(i, 0);
            let vb = vertex(i, 1);
            let vc = vertex(i, 2);
            for segment in 0..3 {
                let i0 = match segment {
                    0 => va,
                    1 => vb,
                    _ => vc,
                };
                let i1 = match segment {
                    0 => vb,
                    1 => vc,
                    _ => va,
                };
                if segments.contains(&key(i0, i1)) {
                    continue;
                }
                segments.insert(key(i0, i1));
                segments.insert(key(i1, i0));
                let p0 = point(i0);
                let p1 = point(i1);
                // mark: 1 for negative side, 2 for positive side, 3 for coplanar point
                let d = local_plane.distance_to_point(p0);
                let mark0 = if d > delta {
                    points2.push(p0);
                    2
                } else if d < -delta {
                    points1.push(p0);
                    1
                } else {
                    points1.push(p0);
                    points2.push(p0);
                    3
                };
                let d = local_plane.distance_to_point(p1);
                let mark1 = if d > delta {
                    points2.push(p1);
                    2
                } else if d < -delta {
                    points1.push(p1);
                    1
                } else {
                    points1.push(p1);
                    points2.push(p1);
                    3
                };
                if (mark0 == 1 && mark1 == 2) || (mark0 == 2 && mark1 == 1) {
                    let Some(intersection) = local_plane.intersect_line(p0, p1) else {
                        return Err(ConvexObjectBreakerError::Internal(
                            "segment does not intersect plane",
                        ));
                    };
                    points1.push(intersection);
                    points2.push(intersection);
                }
            }
        }

        // Calculate debris mass (very fast and imprecise):
        let new_mass = object.mass * 0.5;
        let position = v(object.position);

        // Calculate debris Center of Mass (again fast and imprecise)
        let centre = |points: &mut [V]| -> (V, f64) {
            let mut cm = [0.0; 3];
            let mut radius = 0.0;
            if !points.is_empty() {
                for p in points.iter() {
                    cm = add(cm, *p);
                }
                cm = scale(cm, 1.0 / points.len() as f64);
                for p in points.iter_mut() {
                    *p = sub(*p, cm);
                    radius = jmax(jmax(jmax(radius, p[0]), p[1]), p[2]);
                }
                cm = add(cm, position);
            }
            (cm, radius)
        };
        let (cm1, radius1) = centre(&mut points1);
        let (cm2, radius2) = centre(&mut points2);

        let mut num_objects = 0;
        let mut make = |points: &[V],
                        cm: V,
                        radius: f64|
         -> Result<Option<BreakableObject>, ConvexObjectBreakerError> {
            if points.len() <= 4 {
                return Ok(None);
            }
            let Some(geometry) = convex_geometry(points)? else {
                return Ok(None);
            };
            let mut piece = BreakableObject::new(geometry, object.material);
            piece.position = to_v3(cm);
            piece.quaternion = object.quaternion;
            self.prepare_breakable_object(
                &mut piece,
                new_mass,
                object.velocity,
                object.angular_velocity,
                2.0 * radius > self.min_size_for_break,
            );
            num_objects += 1;
            Ok(Some(piece))
        };
        let object1 = make(&points1, cm1, radius1)?;
        let object2 = make(&points2, cm2, radius2)?;
        output.object1 = object1;
        output.object2 = object2;
        Ok(num_objects)
    }

    /// `ConvexObjectBreaker.transformFreeVector(v, m)`: `m` is an orthogonal
    /// matrix without scale.
    #[doc(alias = "transformFreeVector")]
    pub fn transform_free_vector(v3: Vector3, m: &Matrix4) -> Vector3 {
        to_v3(free_vector(v(v3), &m64(m)))
    }
    /// `ConvexObjectBreaker.transformFreeVectorInverse(v, m)`.
    #[doc(alias = "transformFreeVectorInverse")]
    pub fn transform_free_vector_inverse(v3: Vector3, m: &Matrix4) -> Vector3 {
        to_v3(free_vector_inverse(v(v3), &m64(m)))
    }
    /// `ConvexObjectBreaker.transformTiedVectorInverse(v, m)` (the r188 formula,
    /// translation subtracted after the transposed rotation).
    #[doc(alias = "transformTiedVectorInverse")]
    pub fn transform_tied_vector_inverse(v3: Vector3, m: &Matrix4) -> Vector3 {
        to_v3(tied_vector_inverse(v(v3), &m64(m)))
    }
    /// `ConvexObjectBreaker.transformPlaneToLocalSpace(plane, m, resultPlane)`.
    #[doc(alias = "transformPlaneToLocalSpace")]
    pub fn transform_plane_to_local_space(plane: Plane, m: &Matrix4) -> Plane {
        plane_to_local(Plane64::from(plane), &m64(m)).to_plane()
    }
}

/// State of the nested JS `subdivideRadial` closure.
struct Radial<'a, 'r> {
    breaker: &'a ConvexObjectBreaker,
    debris: Vec<BreakableObject>,
    poi: V,
    normal: V,
    /// The original `object.position` captured by the closure.
    object_position: V,
    temp_vector3: V,
    plane1: Plane64,
    max_radial: u64,
    max_total: u64,
    random: &'r mut dyn FnMut() -> f64,
}
impl Radial<'_, '_> {
    fn subdivide(
        &mut self,
        sub_object: BreakableObject,
        start_angle: f64,
        end_angle: f64,
        num_iterations: u64,
    ) -> Result<(), ConvexObjectBreakerError> {
        if (self.random)() < num_iterations as f64 * 0.05 || num_iterations > self.max_total {
            if self.debris.len() >= MAX_DEBRIS {
                return Err(ConvexObjectBreakerError::Limit);
            }
            self.debris.push(sub_object);
            return Ok(());
        }
        if num_iterations >= MAX_DEPTH {
            return Err(ConvexObjectBreakerError::Limit);
        }
        let pi = std::f64::consts::PI;
        let mut angle = pi;
        let plane2 = if num_iterations == 0 {
            self.plane1
        } else if num_iterations <= self.max_radial {
            angle = (end_angle - start_angle) * (0.2 + 0.6 * (self.random)()) + start_angle;
            // Rotate tempPlane2 at impact point around normal axis and the angle
            let v2 = add(
                apply_axis_angle(sub(self.object_position, self.poi), self.normal, angle),
                self.poi,
            );
            Plane64::from_coplanar_points(self.poi, self.temp_vector3, v2)
        } else {
            angle = ((0.5 * (num_iterations & 1) as f64) + 0.2 * (2.0 - (self.random)())) * pi;
            // Rotate tempPlane2 at object position around normal axis and the angle
            let sp = v(sub_object.position);
            let v2 = add(apply_axis_angle(sub(self.poi, sp), self.normal, angle), sp);
            let v3 = add(self.normal, sp);
            Plane64::from_coplanar_points(sp, v3, v2)
        };
        // Perform the cut
        let mut out = CutByPlaneOutput::default();
        self.breaker.cut_by_plane64(&sub_object, plane2, &mut out)?;
        if let Some(obj1) = out.object1 {
            self.subdivide(obj1, start_angle, angle, num_iterations + 1)?;
        }
        if let Some(obj2) = out.object2 {
            self.subdivide(obj2, angle, end_angle, num_iterations + 1)?;
        }
        Ok(())
    }
}
