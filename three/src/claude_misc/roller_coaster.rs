//! Port of Three.js r188 `examples/jsm/misc/RollerCoaster.js`
//! (blob `ef8cc6431ec0caea30aa9326dcf5d55d83f77391:examples/jsm/misc/RollerCoaster.js`).
//!
//! Ported (source-level, same loops, same push order, same constants):
//! - `RollerCoasterGeometry( curve, divisions )`: `drawShape` (step plates on
//!   every even division), `extrudeShape` (tube1 below, two tube2 rails),
//!   banking via `getTangentAt` heading change, attributes `position`,
//!   `normal`, `color`.
//! - `RollerCoasterLiftersGeometry( curve, divisions )`: both branches
//!   (`point.y > 10` three-tube lifter with cross beam, else single banked
//!   post to the ground), attributes `position`, `normal`.
//! - `RollerCoasterShadowGeometry( curve, divisions )`: flattened ribbon,
//!   attribute `position`.
//! - `SkyGeometry()`: 100 random cloud quads, attribute `position`.
//! - `TreesGeometry( landscape )`: 2000 random trees dropped onto the
//!   landscape by a downward ray, attributes `position`, `color` (sRGB
//!   `setRGB` converted to the linear working space as r188 `Color` does).
//!
//! Rust shape:
//! - The JS `curve` duck type (`getPointAt`, `getTangentAt`) is the trait
//!   [`RollerCoasterCurve`] working in `f64` like JS numbers. [`CrateCurve3`]
//!   adapts any crate [`crate::Curve3`] (f32, fallible; an error becomes NaN,
//!   which is then reported as [`RollerCoasterError::NonFinite`]).
//! - Each JS class is a struct wrapping the produced [`BufferGeometryData`]
//!   (`geometry` field, `From` into `BufferGeometryData`).
//! - `Math.random` is an explicit `&mut dyn FnMut() -> f64` parameter, called
//!   in exactly the JS order.
//! - `TreesGeometry` takes a [`TreesLandscape`] record (mirrors the r188 `Mesh`
//!   fields that `Raycaster.intersectObject` reads: geometry, `matrixWorld`,
//!   `material.side`) and runs a hand-copy of r188 `Mesh.raycast` /
//!   `Ray.intersectTriangle` (core three.js, not in the reference tree).
//!   [`TreesGeometry::with_raycast`] accepts any closure instead.
//!
//! Not ported / deviations:
//! - Math is done in `f64` then stored as `f32`, like JS `Float32Array`.
//!   Quaternion/vector/matrix helpers are private hand-copies of r188 core
//!   `Vector3`, `Quaternion`, `Matrix4.invert` (classic adjugate form; the last
//!   ulp may differ from r188's exact expression order).
//! - `divisions` is bounded: output larger than 16,777,216 scalars returns
//!   [`RollerCoasterError::Limit`] instead of allocating.
//! - Non-finite curve output returns [`RollerCoasterError::NonFinite`]; JS would
//!   silently emit NaN vertices.
//! - `TreesGeometry` raycast: no bounding-sphere / bounding-box early-outs (they
//!   only skip work), no morph targets, no recursion into children, no
//!   material groups (single material over `drawRange`). Only triangle meshes.
//! - `BufferGeometry` bookkeeping (uuid, name, bounding volumes, events) is not
//!   represented.

use crate::{AttributeError, BufferAttribute, BufferGeometryData};
use std::f64::consts::PI;
use std::fmt;

const MAX_SCALARS: usize = 16_777_216;

/// Errors from the roller coaster geometry constructors.
#[derive(Clone, Debug, PartialEq)]
pub enum RollerCoasterError {
    /// The requested output would exceed the scalar budget.
    Limit,
    /// The curve, landscape or RNG produced a non-finite value.
    NonFinite,
    /// Invalid landscape data.
    Malformed(&'static str),
    Attribute(AttributeError),
}
impl fmt::Display for RollerCoasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit => write!(f, "roller coaster: output too large"),
            Self::NonFinite => write!(f, "roller coaster: non-finite value"),
            Self::Malformed(m) => write!(f, "roller coaster: {m}"),
            Self::Attribute(e) => write!(f, "roller coaster: {e}"),
        }
    }
}
impl std::error::Error for RollerCoasterError {}
impl From<AttributeError> for RollerCoasterError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// The JS `curve` argument: an object with `getPointAt( u )` and
/// `getTangentAt( u )` returning a `Vector3` (components as JS numbers).
pub trait RollerCoasterCurve {
    fn get_point_at(&self, u: f64) -> [f64; 3];
    fn get_tangent_at(&self, u: f64) -> [f64; 3];
}

/// Adapter from a crate [`crate::Curve3`] (arc-length `get_point_at` /
/// `get_tangent_at`, f32) to [`RollerCoasterCurve`]. A curve error yields NaN.
pub struct CrateCurve3<'a, C: crate::Curve3 + ?Sized>(pub &'a C);
impl<C: crate::Curve3 + ?Sized> RollerCoasterCurve for CrateCurve3<'_, C> {
    fn get_point_at(&self, u: f64) -> [f64; 3] {
        match self.0.get_point_at(u as f32) {
            Ok(p) => [p.x as f64, p.y as f64, p.z as f64],
            Err(_) => [f64::NAN; 3],
        }
    }
    fn get_tangent_at(&self, u: f64) -> [f64; 3] {
        match self.0.get_tangent_at(u as f32) {
            Ok(p) => [p.x as f64, p.y as f64, p.z as f64],
            Err(_) => [f64::NAN; 3],
        }
    }
}

// ---------------------------------------------------------------------------
// Private f64 hand-copies of r188 core math.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct V3 {
    x: f64,
    y: f64,
    z: f64,
}
impl V3 {
    const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    fn from_array(a: [f64; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }
    fn add(self, v: Self) -> Self {
        Self::new(self.x + v.x, self.y + v.y, self.z + v.z)
    }
    fn sub(self, v: Self) -> Self {
        Self::new(self.x - v.x, self.y - v.y, self.z - v.z)
    }
    fn dot(self, v: Self) -> f64 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }
    /// `crossVectors( a, b )`.
    fn cross(a: Self, b: Self) -> Self {
        Self::new(
            a.y * b.z - a.z * b.y,
            a.z * b.x - a.x * b.z,
            a.x * b.y - a.y * b.x,
        )
    }
    fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
    /// `normalize()`: `divideScalar( this.length() || 1 )`.
    fn normalize(self) -> Self {
        let l = self.length();
        let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
        let s = 1.0 / l;
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    fn apply_quaternion(self, q: Quat) -> Self {
        let (vx, vy, vz) = (self.x, self.y, self.z);
        let tx = 2.0 * (q.y * vz - q.z * vy);
        let ty = 2.0 * (q.z * vx - q.x * vz);
        let tz = 2.0 * (q.x * vy - q.y * vx);
        Self::new(
            vx + q.w * tx + q.y * tz - q.z * ty,
            vy + q.w * ty + q.z * tx - q.x * tz,
            vz + q.w * tz + q.x * ty - q.y * tx,
        )
    }
    /// `applyMatrix4( m )` with the perspective divide.
    fn apply_matrix4(self, e: &[f64; 16]) -> Self {
        let (x, y, z) = (self.x, self.y, self.z);
        let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
        Self::new(
            (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
            (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
            (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
        )
    }
    /// `transformDirection( m )`.
    fn transform_direction(self, e: &[f64; 16]) -> Self {
        let (x, y, z) = (self.x, self.y, self.z);
        Self::new(
            e[0] * x + e[4] * y + e[8] * z,
            e[1] * x + e[5] * y + e[9] * z,
            e[2] * x + e[6] * y + e[10] * z,
        )
        .normalize()
    }
    fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    fn distance_to(self, v: Self) -> f64 {
        self.sub(v).length()
    }
    fn push(self, out: &mut Vec<f32>) {
        out.push(self.x as f32);
        out.push(self.y as f32);
        out.push(self.z as f32);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Quat {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
}
impl Default for Quat {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }
    }
}
impl Quat {
    /// `setFromAxisAngle( axis, angle )` (axis assumed normalized).
    fn from_axis_angle(axis: V3, angle: f64) -> Self {
        let half = angle / 2.0;
        let s = half.sin();
        Self {
            x: axis.x * s,
            y: axis.y * s,
            z: axis.z * s,
            w: half.cos(),
        }
    }
    /// `multiplyQuaternions( a, b )`.
    fn multiply(a: Self, b: Self) -> Self {
        Self {
            x: a.x * b.w + a.w * b.x + a.y * b.z - a.z * b.y,
            y: a.y * b.w + a.w * b.y + a.z * b.x - a.x * b.z,
            z: a.z * b.w + a.w * b.z + a.x * b.y - a.y * b.x,
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        }
    }
    /// `this.premultiply( q )`.
    fn premultiply(self, q: Self) -> Self {
        Self::multiply(q, self)
    }
}

/// Shared banking roll angle: `- Math.atan( headingChange * 8 ) * 0.5`.
fn bank_angle(curve: &dyn RollerCoasterCurve, t: f64) -> f64 {
    let bank_delta = 0.01;
    let sample1 = V3::from_array(curve.get_tangent_at(((t - bank_delta) % 1.0 + 1.0) % 1.0));
    let sample2 = V3::from_array(curve.get_tangent_at((t + bank_delta) % 1.0));
    let mut heading_change = sample2.x.atan2(sample2.z) - sample1.x.atan2(sample1.z);
    if heading_change > PI {
        heading_change -= PI * 2.0;
    }
    if heading_change < -PI {
        heading_change += PI * 2.0;
    }
    -(heading_change * 8.0).atan() * 0.5
}

fn budget(divisions: usize, scalars_per_division: usize) -> Result<usize, RollerCoasterError> {
    divisions
        .checked_mul(scalars_per_division)
        .filter(|&n| n <= MAX_SCALARS)
        .ok_or(RollerCoasterError::Limit)
}

fn finite(values: &[f32]) -> Result<(), RollerCoasterError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(RollerCoasterError::NonFinite)
    }
}

fn reserve(n: usize) -> Result<Vec<f32>, RollerCoasterError> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)
        .map_err(|_| RollerCoasterError::Limit)?;
    Ok(v)
}

fn attribute(values: Vec<f32>) -> Result<BufferAttribute<f32>, RollerCoasterError> {
    Ok(BufferAttribute::new(values, 3, false)?)
}

macro_rules! geometry_wrapper {
    ($name:ident) => {
        impl From<$name> for BufferGeometryData {
            fn from(value: $name) -> Self {
                value.geometry
            }
        }
    };
}

// ---------------------------------------------------------------------------

/// r188 `RollerCoasterGeometry`: the track (rails, spine tube, step plates).
#[derive(Clone, Debug, PartialEq)]
pub struct RollerCoasterGeometry {
    pub geometry: BufferGeometryData,
}
geometry_wrapper!(RollerCoasterGeometry);

impl RollerCoasterGeometry {
    pub fn new(
        curve: &dyn RollerCoasterCurve,
        divisions: usize,
    ) -> Result<Self, RollerCoasterError> {
        // Per division at most 12 (step) + 30 (tube1) + 72 (2 x tube2) vertices,
        // three attributes of item size 3.
        let per_attr = budget(divisions, 114 * 3)?;
        budget(divisions, 114 * 9)?;
        let mut vertices = reserve(per_attr)?;
        let mut normals = reserve(per_attr)?;
        let mut colors = reserve(per_attr)?;

        let color1 = [1.0f64, 1.0, 1.0];
        let color2 = [1.0f64, 1.0, 0.0];

        let mut prev_quaternion = Quat::from_axis_angle(V3::new(0.0, 1.0, 0.0), PI / 2.0);

        let mut prev_point = V3::from_array(curve.get_point_at(0.0));

        // shapes
        let step = [
            V3::new(-0.225, 0.0, 0.0),
            V3::new(0.0, -0.050, 0.0),
            V3::new(0.0, -0.175, 0.0),
            V3::new(0.0, -0.050, 0.0),
            V3::new(0.225, 0.0, 0.0),
            V3::new(0.0, -0.175, 0.0),
        ];

        let pi2 = PI * 2.0;

        let sides = 5;
        let tube1: Vec<V3> = (0..sides)
            .map(|i| {
                let angle = (i as f64 / sides as f64) * pi2;
                V3::new(angle.sin() * 0.06, angle.cos() * 0.06, 0.0)
            })
            .collect();

        let sides = 6;
        let tube2: Vec<V3> = (0..sides)
            .map(|i| {
                let angle = (i as f64 / sides as f64) * pi2;
                V3::new(angle.sin() * 0.025, angle.cos() * 0.025, 0.0)
            })
            .collect();

        struct Out<'a> {
            vertices: &'a mut Vec<f32>,
            normals: &'a mut Vec<f32>,
            colors: &'a mut Vec<f32>,
        }
        impl Out<'_> {
            fn color(&mut self, c: [f64; 3]) {
                self.colors.extend([c[0] as f32, c[1] as f32, c[2] as f32]);
            }
        }

        fn draw_shape(
            out: &mut Out<'_>,
            shape: &[V3],
            color: [f64; 3],
            quaternion: Quat,
            point: V3,
        ) {
            let normal = V3::new(0.0, 0.0, -1.0).apply_quaternion(quaternion);
            for s in shape {
                let vector = s.apply_quaternion(quaternion).add(point);
                vector.push(out.vertices);
                normal.push(out.normals);
                out.color(color);
            }
            let normal = V3::new(0.0, 0.0, 1.0).apply_quaternion(quaternion);
            for s in shape.iter().rev() {
                let vector = s.apply_quaternion(quaternion).add(point);
                vector.push(out.vertices);
                normal.push(out.normals);
                out.color(color);
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn extrude_shape(
            out: &mut Out<'_>,
            shape: &[V3],
            offset: V3,
            color: [f64; 3],
            quaternion: Quat,
            point: V3,
            prev_quaternion: Quat,
            prev_point: V3,
        ) {
            let jl = shape.len();
            for j in 0..jl {
                let point1 = shape[j];
                let point2 = shape[(j + 1) % jl];

                let vector1 = point1.add(offset).apply_quaternion(quaternion).add(point);
                let vector2 = point2.add(offset).apply_quaternion(quaternion).add(point);
                let vector3 = point2
                    .add(offset)
                    .apply_quaternion(prev_quaternion)
                    .add(prev_point);
                let vector4 = point1
                    .add(offset)
                    .apply_quaternion(prev_quaternion)
                    .add(prev_point);

                for v in [vector1, vector2, vector4, vector2, vector3, vector4] {
                    v.push(out.vertices);
                }

                let normal1 = point1.apply_quaternion(quaternion).normalize();
                let normal2 = point2.apply_quaternion(quaternion).normalize();
                let normal3 = point2.apply_quaternion(prev_quaternion).normalize();
                let normal4 = point1.apply_quaternion(prev_quaternion).normalize();

                for n in [normal1, normal2, normal4, normal2, normal3, normal4] {
                    n.push(out.normals);
                }

                for _ in 0..6 {
                    out.color(color);
                }
            }
        }

        let mut out = Out {
            vertices: &mut vertices,
            normals: &mut normals,
            colors: &mut colors,
        };

        for i in 1..=divisions {
            let t = i as f64 / divisions as f64;
            let point = V3::from_array(curve.get_point_at(t));

            let up = V3::new(0.0, 1.0, 0.0);

            let forward = point.sub(prev_point).normalize();
            let right = V3::cross(up, forward).normalize();
            let up = V3::cross(forward, right);

            let angle = forward.x.atan2(forward.z);

            let quaternion = Quat::from_axis_angle(up, angle);

            // banking
            let roll = bank_angle(curve, t);
            let quaternion = quaternion.premultiply(Quat::from_axis_angle(forward, roll));

            if i % 2 == 0 {
                draw_shape(&mut out, &step, color2, quaternion, point);
            }

            extrude_shape(
                &mut out,
                &tube1,
                V3::new(0.0, -0.125, 0.0),
                color2,
                quaternion,
                point,
                prev_quaternion,
                prev_point,
            );
            extrude_shape(
                &mut out,
                &tube2,
                V3::new(0.2, 0.0, 0.0),
                color1,
                quaternion,
                point,
                prev_quaternion,
                prev_point,
            );
            extrude_shape(
                &mut out,
                &tube2,
                V3::new(-0.2, 0.0, 0.0),
                color1,
                quaternion,
                point,
                prev_quaternion,
                prev_point,
            );

            prev_point = point;
            prev_quaternion = quaternion;
        }

        finite(&vertices)?;
        finite(&normals)?;
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", attribute(vertices)?)?;
        geometry.set_attribute("normal", attribute(normals)?)?;
        geometry.set_attribute("color", attribute(colors)?)?;
        Ok(Self { geometry })
    }
}

// ---------------------------------------------------------------------------

/// r188 `RollerCoasterLiftersGeometry`: support posts under the track.
#[derive(Clone, Debug, PartialEq)]
pub struct RollerCoasterLiftersGeometry {
    pub geometry: BufferGeometryData,
}
geometry_wrapper!(RollerCoasterLiftersGeometry);

impl RollerCoasterLiftersGeometry {
    pub fn new(
        curve: &dyn RollerCoasterCurve,
        divisions: usize,
    ) -> Result<Self, RollerCoasterError> {
        // Per division at most 3 tubes x 3 sides x 6 vertices, two attributes.
        let per_attr = budget(divisions, 54 * 3)?;
        budget(divisions, 54 * 6)?;
        let mut vertices = reserve(per_attr)?;
        let mut normals = reserve(per_attr)?;

        let up = V3::new(0.0, 1.0, 0.0);

        // shapes
        let tube1 = [
            V3::new(0.0, 0.05, -0.05),
            V3::new(0.0, 0.05, 0.05),
            V3::new(0.0, -0.05, 0.0),
        ];
        let tube2 = [
            V3::new(-0.05, 0.0, 0.05),
            V3::new(-0.05, 0.0, -0.05),
            V3::new(0.05, 0.0, 0.0),
        ];
        let tube3 = [
            V3::new(0.05, 0.0, -0.05),
            V3::new(0.05, 0.0, 0.05),
            V3::new(-0.05, 0.0, 0.0),
        ];

        fn extrude_shape(
            vertices: &mut Vec<f32>,
            normals: &mut Vec<f32>,
            shape: &[V3],
            quaternion: Quat,
            from_point: V3,
            to_point: V3,
        ) {
            let jl = shape.len();
            for j in 0..jl {
                let point1 = shape[j];
                let point2 = shape[(j + 1) % jl];

                let vector1 = point1.apply_quaternion(quaternion).add(from_point);
                let vector2 = point2.apply_quaternion(quaternion).add(from_point);
                let vector3 = point2.apply_quaternion(quaternion).add(to_point);
                let vector4 = point1.apply_quaternion(quaternion).add(to_point);

                for v in [vector1, vector2, vector4, vector2, vector3, vector4] {
                    v.push(vertices);
                }

                let normal1 = point1.apply_quaternion(quaternion).normalize();
                let normal2 = point2.apply_quaternion(quaternion).normalize();
                let normal3 = point2.apply_quaternion(quaternion).normalize();
                let normal4 = point1.apply_quaternion(quaternion).normalize();

                for n in [normal1, normal2, normal4, normal2, normal3, normal4] {
                    n.push(normals);
                }
            }
        }

        for i in 1..=divisions {
            let t = i as f64 / divisions as f64;
            let point = V3::from_array(curve.get_point_at(t));
            let tangent = V3::from_array(curve.get_tangent_at(t));

            let angle = tangent.x.atan2(tangent.z);

            let quaternion = Quat::from_axis_angle(up, angle);

            // banking
            let roll = bank_angle(curve, t);
            let banked_quaternion = quaternion.premultiply(Quat::from_axis_angle(tangent, roll));

            if point.y > 10.0 {
                let from_point = V3::new(-0.75, -0.35, 0.0)
                    .apply_quaternion(quaternion)
                    .add(point);
                let to_point = V3::new(0.75, -0.35, 0.0)
                    .apply_quaternion(quaternion)
                    .add(point);
                extrude_shape(
                    &mut vertices,
                    &mut normals,
                    &tube1,
                    quaternion,
                    from_point,
                    to_point,
                );

                let from_point = V3::new(-0.7, -0.3, 0.0)
                    .apply_quaternion(quaternion)
                    .add(point);
                let to_point = V3::new(-0.7, -point.y, 0.0)
                    .apply_quaternion(quaternion)
                    .add(point);
                extrude_shape(
                    &mut vertices,
                    &mut normals,
                    &tube2,
                    quaternion,
                    from_point,
                    to_point,
                );

                let from_point = V3::new(0.7, -0.3, 0.0)
                    .apply_quaternion(quaternion)
                    .add(point);
                let to_point = V3::new(0.7, -point.y, 0.0)
                    .apply_quaternion(quaternion)
                    .add(point);
                extrude_shape(
                    &mut vertices,
                    &mut normals,
                    &tube3,
                    quaternion,
                    from_point,
                    to_point,
                );
            } else {
                let from_point = V3::new(0.0, -0.2, 0.0)
                    .apply_quaternion(banked_quaternion)
                    .add(point);
                let mut to_point = from_point;
                to_point.y = 0.0;
                extrude_shape(
                    &mut vertices,
                    &mut normals,
                    &tube3,
                    quaternion,
                    from_point,
                    to_point,
                );
            }
        }

        finite(&vertices)?;
        finite(&normals)?;
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", attribute(vertices)?)?;
        geometry.set_attribute("normal", attribute(normals)?)?;
        Ok(Self { geometry })
    }
}

// ---------------------------------------------------------------------------

/// r188 `RollerCoasterShadowGeometry`: a flat ribbon under the track at y = 0.
#[derive(Clone, Debug, PartialEq)]
pub struct RollerCoasterShadowGeometry {
    pub geometry: BufferGeometryData,
}
geometry_wrapper!(RollerCoasterShadowGeometry);

impl RollerCoasterShadowGeometry {
    pub fn new(
        curve: &dyn RollerCoasterCurve,
        divisions: usize,
    ) -> Result<Self, RollerCoasterError> {
        let per_attr = budget(divisions, 18)?;
        let mut vertices = reserve(per_attr)?;

        let up = V3::new(0.0, 1.0, 0.0);

        let mut prev_quaternion = Quat::from_axis_angle(up, PI / 2.0);

        let mut prev_point = V3::from_array(curve.get_point_at(0.0));
        prev_point.y = 0.0;

        for i in 1..=divisions {
            let mut point = V3::from_array(curve.get_point_at(i as f64 / divisions as f64));
            point.y = 0.0;

            let forward = point.sub(prev_point);

            let angle = forward.x.atan2(forward.z);

            let quaternion = Quat::from_axis_angle(up, angle);

            let vector1 = V3::new(-0.3, 0.0, 0.0)
                .apply_quaternion(quaternion)
                .add(point);
            let vector2 = V3::new(0.3, 0.0, 0.0)
                .apply_quaternion(quaternion)
                .add(point);
            let vector3 = V3::new(0.3, 0.0, 0.0)
                .apply_quaternion(prev_quaternion)
                .add(prev_point);
            let vector4 = V3::new(-0.3, 0.0, 0.0)
                .apply_quaternion(prev_quaternion)
                .add(prev_point);

            for v in [vector1, vector2, vector4, vector2, vector3, vector4] {
                v.push(&mut vertices);
            }

            prev_point = point;
            prev_quaternion = quaternion;
        }

        finite(&vertices)?;
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", attribute(vertices)?)?;
        Ok(Self { geometry })
    }
}

// ---------------------------------------------------------------------------

/// r188 `SkyGeometry`: 100 random horizontal cloud quads.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyGeometry {
    pub geometry: BufferGeometryData,
}
geometry_wrapper!(SkyGeometry);

impl SkyGeometry {
    /// `random` replaces `Math.random` (expected in `[0, 1)`), called four
    /// times per quad in JS order (x, y, z, size).
    pub fn new(random: &mut dyn FnMut() -> f64) -> Result<Self, RollerCoasterError> {
        let mut vertices = reserve(100 * 18)?;

        for _ in 0..100 {
            let x = random() * 800.0 - 400.0;
            let y = random() * 50.0 + 50.0;
            let z = random() * 800.0 - 400.0;

            let size = random() * 40.0 + 20.0;

            for v in [
                V3::new(x - size, y, z - size),
                V3::new(x + size, y, z - size),
                V3::new(x - size, y, z + size),
                V3::new(x + size, y, z - size),
                V3::new(x + size, y, z + size),
                V3::new(x - size, y, z + size),
            ] {
                v.push(&mut vertices);
            }
        }

        finite(&vertices)?;
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", attribute(vertices)?)?;
        Ok(Self { geometry })
    }
}

// ---------------------------------------------------------------------------

/// r188 `Material.side` values relevant to `Mesh.raycast`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LandscapeSide {
    /// `FrontSide` (the r188 default): back faces are culled.
    #[default]
    Front,
    /// `BackSide`: triangle winding is reversed and culled.
    Back,
    /// `DoubleSide`: no culling.
    Double,
}

/// Record of the r188 `Mesh` passed to `TreesGeometry`: the fields read by
/// `Raycaster.intersectObject( landscape )`.
#[derive(Clone, Debug, PartialEq)]
pub struct TreesLandscape {
    pub geometry: BufferGeometryData,
    /// `matrixWorld`, column-major like three.js `Matrix4.elements`.
    pub matrix_world: [f64; 16],
    /// `material.side`.
    pub side: LandscapeSide,
}
impl TreesLandscape {
    /// Identity `matrixWorld`, `FrontSide`.
    pub fn new(geometry: BufferGeometryData) -> Self {
        Self {
            geometry,
            matrix_world: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            side: LandscapeSide::Front,
        }
    }

    /// Hand-copy of r188 `Mesh.raycast` for one ray (near 0, far Infinity):
    /// returns the world-space point of the nearest hit, or `None`.
    pub fn raycast(
        &self,
        origin: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<[f64; 3]>, RollerCoasterError> {
        let position =
            self.geometry
                .get_attribute("position")
                .ok_or(RollerCoasterError::Malformed(
                    "landscape has no position attribute",
                ))?;
        let world_origin = V3::from_array(origin);
        let inverse = invert4(&self.matrix_world);
        // Ray.applyMatrix4( inverse )
        let local_origin = world_origin.apply_matrix4(&inverse);
        let local_direction = V3::from_array(direction).transform_direction(&inverse);

        let vertex = |i: usize| -> Result<V3, RollerCoasterError> {
            Ok(V3::new(
                position.get_component(i, 0)?,
                position.get_component(i, 1)?,
                position.get_component(i, 2)?,
            ))
        };

        let range = self.geometry.draw_range;
        let count = match &self.geometry.index {
            Some(index) => index.len(),
            None => position.count(),
        };
        let start = range.start;
        let end = match range.count {
            Some(c) => count.min(start.saturating_add(c)),
            None => count,
        };

        let mut best: Option<(f64, V3)> = None;
        let mut i = start;
        while i + 2 < end {
            let (a, b, c) = match &self.geometry.index {
                Some(index) => (
                    index[i] as usize,
                    index[i + 1] as usize,
                    index[i + 2] as usize,
                ),
                None => (i, i + 1, i + 2),
            };
            let (pa, pb, pc) = (vertex(a)?, vertex(b)?, vertex(c)?);
            let hit = match self.side {
                LandscapeSide::Back => {
                    intersect_triangle(local_origin, local_direction, pc, pb, pa, true)
                }
                LandscapeSide::Front => {
                    intersect_triangle(local_origin, local_direction, pa, pb, pc, true)
                }
                LandscapeSide::Double => {
                    intersect_triangle(local_origin, local_direction, pa, pb, pc, false)
                }
            };
            if let Some(point) = hit {
                let world = point.apply_matrix4(&self.matrix_world);
                let distance = world_origin.distance_to(world);
                // near = 0, far = Infinity; stable sort keeps the first on ties.
                if distance >= 0.0 && best.is_none_or(|(d, _)| distance < d) {
                    best = Some((distance, world));
                }
            }
            i += 3;
        }
        Ok(best.map(|(_, p)| [p.x, p.y, p.z]))
    }
}

/// Hand-copy of r188 `Ray.intersectTriangle( a, b, c, backfaceCulling )`.
fn intersect_triangle(
    origin: V3,
    direction: V3,
    a: V3,
    b: V3,
    c: V3,
    backface_culling: bool,
) -> Option<V3> {
    let edge1 = b.sub(a);
    let edge2 = c.sub(a);
    let normal = V3::cross(edge1, edge2);
    let mut ddn = direction.dot(normal);
    let sign;
    if ddn > 0.0 {
        if backface_culling {
            return None;
        }
        sign = 1.0;
    } else if ddn < 0.0 {
        sign = -1.0;
        ddn = -ddn;
    } else {
        return None;
    }
    let diff = origin.sub(a);
    let ddqxe2 = sign * direction.dot(V3::cross(diff, edge2));
    if ddqxe2 < 0.0 {
        return None;
    }
    let dde1xq = sign * direction.dot(V3::cross(edge1, diff));
    if dde1xq < 0.0 {
        return None;
    }
    if ddqxe2 + dde1xq > ddn {
        return None;
    }
    let qdn = -sign * diff.dot(normal);
    if qdn < 0.0 {
        return None;
    }
    Some(origin.add(direction.scale(qdn / ddn)))
}

/// Hand-copy of r188 `Matrix4.invert()` (zero matrix when singular).
fn invert4(te: &[f64; 16]) -> [f64; 16] {
    let (n11, n21, n31, n41) = (te[0], te[1], te[2], te[3]);
    let (n12, n22, n32, n42) = (te[4], te[5], te[6], te[7]);
    let (n13, n23, n33, n43) = (te[8], te[9], te[10], te[11]);
    let (n14, n24, n34, n44) = (te[12], te[13], te[14], te[15]);
    let t11 =
        n23 * n34 * n42 - n24 * n33 * n42 + n24 * n32 * n43 - n22 * n34 * n43 - n23 * n32 * n44
            + n22 * n33 * n44;
    let t12 =
        n14 * n33 * n42 - n13 * n34 * n42 - n14 * n32 * n43 + n12 * n34 * n43 + n13 * n32 * n44
            - n12 * n33 * n44;
    let t13 =
        n13 * n24 * n42 - n14 * n23 * n42 + n14 * n22 * n43 - n12 * n24 * n43 - n13 * n22 * n44
            + n12 * n23 * n44;
    let t14 =
        n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34
            - n12 * n23 * n34;
    let det = n11 * t11 + n21 * t12 + n31 * t13 + n41 * t14;
    if det == 0.0 {
        return [0.0; 16];
    }
    let d = 1.0 / det;
    [
        t11 * d,
        (n24 * n33 * n41 - n23 * n34 * n41 - n24 * n31 * n43 + n21 * n34 * n43 + n23 * n31 * n44
            - n21 * n33 * n44)
            * d,
        (n22 * n34 * n41 - n24 * n32 * n41 + n24 * n31 * n42 - n21 * n34 * n42 - n22 * n31 * n44
            + n21 * n32 * n44)
            * d,
        (n23 * n32 * n41 - n22 * n33 * n41 - n23 * n31 * n42 + n21 * n33 * n42 + n22 * n31 * n43
            - n21 * n32 * n43)
            * d,
        t12 * d,
        (n13 * n34 * n41 - n14 * n33 * n41 + n14 * n31 * n43 - n11 * n34 * n43 - n13 * n31 * n44
            + n11 * n33 * n44)
            * d,
        (n14 * n32 * n41 - n12 * n34 * n41 - n14 * n31 * n42 + n11 * n34 * n42 + n12 * n31 * n44
            - n11 * n32 * n44)
            * d,
        (n12 * n33 * n41 - n13 * n32 * n41 + n13 * n31 * n42 - n11 * n33 * n42 - n12 * n31 * n43
            + n11 * n32 * n43)
            * d,
        t13 * d,
        (n14 * n23 * n41 - n13 * n24 * n41 - n14 * n21 * n43 + n11 * n24 * n43 + n13 * n21 * n44
            - n11 * n23 * n44)
            * d,
        (n12 * n24 * n41 - n14 * n22 * n41 + n14 * n21 * n42 - n11 * n24 * n42 - n12 * n21 * n44
            + n11 * n22 * n44)
            * d,
        (n13 * n22 * n41 - n12 * n23 * n41 - n13 * n21 * n42 + n11 * n23 * n42 + n12 * n21 * n43
            - n11 * n22 * n43)
            * d,
        t14 * d,
        (n13 * n24 * n31 - n14 * n23 * n31 + n14 * n21 * n33 - n11 * n24 * n33 - n13 * n21 * n34
            + n11 * n23 * n34)
            * d,
        (n14 * n22 * n31 - n12 * n24 * n31 - n14 * n21 * n32 + n11 * n24 * n32 + n12 * n21 * n34
            - n11 * n22 * n34)
            * d,
        (n12 * n23 * n31 - n13 * n22 * n31 + n13 * n21 * n32 - n11 * n23 * n32 - n12 * n21 * n33
            + n11 * n22 * n33)
            * d,
    ]
}

/// r188 `SRGBToLinear( c )` from `ColorManagement`.
fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.0773993808
    } else {
        (c * 0.9478672986 + 0.0521327014).powf(2.4)
    }
}

/// r188 `TreesGeometry`: 2000 random two-quad trees dropped onto a landscape.
#[derive(Clone, Debug, PartialEq)]
pub struct TreesGeometry {
    pub geometry: BufferGeometryData,
}
geometry_wrapper!(TreesGeometry);

impl TreesGeometry {
    /// Raycasts `landscape` with the built-in hand-copy of `Mesh.raycast`.
    /// `random` replaces `Math.random`, called in JS order (x, z, then on a
    /// hit height, angle, color offset).
    pub fn new(
        landscape: &TreesLandscape,
        random: &mut dyn FnMut() -> f64,
    ) -> Result<Self, RollerCoasterError> {
        let mut error = None;
        let mut raycast = |origin: [f64; 3], direction: [f64; 3]| -> Option<f64> {
            match landscape.raycast(origin, direction) {
                Ok(hit) => hit.map(|p| p[1]),
                Err(e) => {
                    error.get_or_insert(e);
                    None
                }
            }
        };
        let out = Self::with_raycast(&mut raycast, random);
        match error {
            Some(e) => Err(e),
            None => out,
        }
    }

    /// Same as [`TreesGeometry::new`] with a caller-supplied ray query:
    /// `raycast( origin, direction )` returns the world `y` of the nearest
    /// intersection (`intersections[ 0 ].point.y`) or `None`.
    pub fn with_raycast(
        raycast: &mut dyn FnMut([f64; 3], [f64; 3]) -> Option<f64>,
        random: &mut dyn FnMut() -> f64,
    ) -> Result<Self, RollerCoasterError> {
        let mut vertices = reserve(2000 * 18)?;
        let mut colors = reserve(2000 * 18)?;

        let direction = [0.0, -1.0, 0.0];

        for _ in 0..2000 {
            let x = random() * 500.0 - 250.0;
            let z = random() * 500.0 - 250.0;

            let Some(y) = raycast([x, 50.0, z], direction) else {
                continue;
            };

            let height = random() * 5.0 + 0.5;

            let mut angle = random() * PI * 2.0;

            V3::new(x + angle.sin(), y, z + angle.cos()).push(&mut vertices);
            V3::new(x, y + height, z).push(&mut vertices);
            V3::new(x + (angle + PI).sin(), y, z + (angle + PI).cos()).push(&mut vertices);

            angle += PI / 2.0;

            V3::new(x + angle.sin(), y, z + angle.cos()).push(&mut vertices);
            V3::new(x, y + height, z).push(&mut vertices);
            V3::new(x + (angle + PI).sin(), y, z + (angle + PI).cos()).push(&mut vertices);

            let random = random() * 0.1;

            for _ in 0..6 {
                // _color.setRGB( 0.2 + random, 0.4 + random, 0, SRGBColorSpace )
                V3::new(
                    srgb_to_linear(0.2 + random),
                    srgb_to_linear(0.4 + random),
                    srgb_to_linear(0.0),
                )
                .push(&mut colors);
            }
        }

        finite(&vertices)?;
        finite(&colors)?;
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", attribute(vertices)?)?;
        geometry.set_attribute("color", attribute(colors)?)?;
        Ok(Self { geometry })
    }
}
