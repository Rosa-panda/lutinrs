use crate::{AttributeError, BufferGeometry, BufferGeometryData, GeometryError, Vector2, Vector3};
use std::{
    f32::consts::{PI, TAU},
    ops::{Deref, DerefMut},
};

// Bound construction work independently of u32 index capacity.
const MAX_VERTICES: usize = 1_000_000;
fn grid(a: usize, b: usize, min_a: usize, min_b: usize) -> Result<(), GeometryError> {
    if a < min_a || b < min_b || a >= MAX_VERTICES || b >= MAX_VERTICES {
        return Err(GeometryError::InvalidParameter);
    }
    if (a + 1).checked_mul(b + 1).is_none_or(|n| n > MAX_VERTICES) {
        return Err(GeometryError::TooManyVertices);
    }
    Ok(())
}
fn positive(values: &[f32]) -> Result<(), GeometryError> {
    if values.iter().all(|v| v.is_finite() && *v > 0.0) {
        Ok(())
    } else {
        Err(GeometryError::InvalidParameter)
    }
}
fn vertex(g: &mut BufferGeometry, p: Vector3, n: Vector3, uv: Vector2) -> u32 {
    let i = g.positions.len() as u32;
    g.positions.push(p);
    g.normals.push(n);
    g.uvs.push(uv);
    i
}
fn quad(g: &mut BufferGeometry, a: u32, b: u32, c: u32, d: u32) {
    g.indices.extend([a, b, d, b, c, d]);
}
macro_rules! geometry_type {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name(BufferGeometry);
        impl Deref for $name {
            type Target = BufferGeometry;
            fn deref(&self) -> &BufferGeometry {
                &self.0
            }
        }
        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut BufferGeometry {
                &mut self.0
            }
        }
        impl From<$name> for BufferGeometry {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}
geometry_type!(BoxGeometry);
geometry_type!(SphereGeometry);
geometry_type!(PlaneGeometry);
geometry_type!(CircleGeometry);
geometry_type!(CylinderGeometry);
geometry_type!(ConeGeometry);
geometry_type!(TorusGeometry);

impl BoxGeometry {
    /// Six flat faces with one quad per face. See `with_segments` for subdivisions.
    /// Panics for invalid dimensions; use `try_new` for externally supplied values.
    pub fn new(width: f32, height: f32, depth: f32) -> Self {
        Self::try_new(width, height, depth).expect("positive box dimensions")
    }
    pub fn try_new(width: f32, height: f32, depth: f32) -> Result<Self, GeometryError> {
        Self::with_segments(width, height, depth, 1, 1, 1)
    }
}
impl Default for BoxGeometry {
    fn default() -> Self {
        Self::new(1.0, 1.0, 1.0)
    }
}

impl SphereGeometry {
    /// Full sphere in the Three.js axis convention. See `with_angles` for slices.
    /// Panics for invalid arguments. See `try_new` for fallible construction.
    pub fn new(radius: f32, width_segments: usize, height_segments: usize) -> Self {
        Self::try_new(radius, width_segments, height_segments).expect("valid sphere parameters")
    }
    pub fn try_new(
        radius: f32,
        width_segments: usize,
        height_segments: usize,
    ) -> Result<Self, GeometryError> {
        Self::with_angles(radius, width_segments, height_segments, 0.0, TAU, 0.0, PI)
    }
}
impl Default for SphereGeometry {
    fn default() -> Self {
        Self::new(1.0, 32, 16)
    }
}

impl PlaneGeometry {
    /// Centered in the XY plane, front normal +Z. One quad.
    pub fn new(width: f32, height: f32) -> Self {
        Self::try_new(width, height).expect("positive plane dimensions")
    }
    pub fn try_new(width: f32, height: f32) -> Result<Self, GeometryError> {
        Self::with_segments(width, height, 1, 1)
    }
}
impl Default for PlaneGeometry {
    fn default() -> Self {
        Self::new(1.0, 1.0)
    }
}

impl CircleGeometry {
    /// Full disc in XY, facing +Z.
    pub fn new(radius: f32, segments: usize) -> Self {
        Self::try_new(radius, segments).expect("valid circle parameters")
    }
    pub fn try_new(radius: f32, segments: usize) -> Result<Self, GeometryError> {
        Self::with_angles(radius, segments, 0.0, TAU)
    }
}
impl Default for CircleGeometry {
    fn default() -> Self {
        Self::new(1.0, 32)
    }
}

impl CylinderGeometry {
    /// Capped or open full cylinder/frustum, with Y as its height axis.
    /// See `with_angles` for angular slices.
    pub fn new(
        radius_top: f32,
        radius_bottom: f32,
        height: f32,
        radial_segments: usize,
        height_segments: usize,
        open_ended: bool,
    ) -> Self {
        Self::try_new(
            radius_top,
            radius_bottom,
            height,
            radial_segments,
            height_segments,
            open_ended,
        )
        .expect("valid cylinder parameters")
    }
    pub fn try_new(
        radius_top: f32,
        radius_bottom: f32,
        height: f32,
        radial_segments: usize,
        height_segments: usize,
        open_ended: bool,
    ) -> Result<Self, GeometryError> {
        Self::with_angles(
            radius_top, radius_bottom, height, radial_segments, height_segments, open_ended, 0.0, TAU,
        )
    }
}
impl Default for CylinderGeometry {
    fn default() -> Self {
        Self::new(1.0, 1.0, 1.0, 32, 1, false)
    }
}

impl ConeGeometry {
    pub fn new(
        radius: f32,
        height: f32,
        radial_segments: usize,
        height_segments: usize,
        open_ended: bool,
    ) -> Self {
        Self::try_new(radius, height, radial_segments, height_segments, open_ended)
            .expect("valid cone parameters")
    }
    pub fn try_new(
        radius: f32,
        height: f32,
        radial_segments: usize,
        height_segments: usize,
        open_ended: bool,
    ) -> Result<Self, GeometryError> {
        positive(&[radius])?;
        Ok(Self(
            CylinderGeometry::try_new(
                0.0,
                radius,
                height,
                radial_segments,
                height_segments,
                open_ended,
            )?
            .0,
        ))
    }
}
impl Default for ConeGeometry {
    fn default() -> Self {
        Self::new(1.0, 1.0, 32, 1, false)
    }
}

impl TorusGeometry {
    /// Full ring in the XY plane; this subset requires a tube smaller than the
    /// major radius (no self-intersecting horn/spindle torus).
    pub fn new(radius: f32, tube: f32, radial_segments: usize, tubular_segments: usize) -> Self {
        Self::try_new(radius, tube, radial_segments, tubular_segments)
            .expect("valid torus parameters")
    }
    pub fn try_new(
        radius: f32,
        tube: f32,
        radial_segments: usize,
        tubular_segments: usize,
    ) -> Result<Self, GeometryError> {
        if tube >= radius {
            return Err(GeometryError::InvalidParameter);
        }
        Self::with_angles(radius, tube, radial_segments, tubular_segments, TAU, 0.0, TAU)
    }
}
impl Default for TorusGeometry {
    fn default() -> Self {
        Self::new(1.0, 0.4, 12, 48)
    }
}

geometry_type!(RingGeometry);
impl RingGeometry {
    /// Full annulus in XY. Inner radius must be positive; use CircleGeometry for a disc.
    pub fn new(
        inner_radius: f32,
        outer_radius: f32,
        theta_segments: usize,
        phi_segments: usize,
    ) -> Self {
        Self::try_new(inner_radius, outer_radius, theta_segments, phi_segments)
            .expect("valid ring parameters")
    }
    pub fn try_new(
        inner_radius: f32,
        outer_radius: f32,
        theta_segments: usize,
        phi_segments: usize,
    ) -> Result<Self, GeometryError> {
        Self::with_angles(inner_radius, outer_radius, theta_segments, phi_segments, 0.0, TAU)
    }
}
impl Default for RingGeometry {
    fn default() -> Self {
        Self::new(0.5, 1.0, 32, 1)
    }
}

geometry_type!(CapsuleGeometry);
impl CapsuleGeometry {
    /// Capsule along +Y, length excludes the two hemispherical caps; zero
    /// length produces a sphere. One straight section between the equators.
    pub fn new(radius: f32, length: f32, cap_segments: usize, radial_segments: usize) -> Self {
        Self::try_new(radius, length, cap_segments, radial_segments)
            .expect("valid capsule parameters")
    }
    pub fn try_new(
        radius: f32,
        length: f32,
        cap_segments: usize,
        radial_segments: usize,
    ) -> Result<Self, GeometryError> {
        Self::with_height_segments(radius, length, cap_segments, radial_segments, 1)
    }
}
impl Default for CapsuleGeometry {
    fn default() -> Self {
        Self::new(1.0, 1.0, 4, 8)
    }
}

// Base vertex and face order is part of the r188 corner/UV layout.
macro_rules! regular_type {
    ($name:ident, $points:expr, $indices:expr) => {
        geometry_type!($name);
        impl $name {
            /// Each base triangle yields (detail + 1)^2 triangles. Detail 0 is
            /// flat shaded; higher details use smooth radial normals.
            pub fn new(radius: f32, detail: usize) -> Self {
                Self::try_new(radius, detail).expect("valid polyhedron")
            }
            pub fn try_new(radius: f32, detail: usize) -> Result<Self, GeometryError> {
                Ok(Self(crate::PolyhedronGeometry::try_new(&$points, &$indices, radius, detail)?.into()))
            }
            pub fn with_three_detail(radius: f32, detail: usize) -> Result<Self, GeometryError> {
                Self::try_new(radius, detail)
            }
            /// Emit independent corners with no index, as in PolyhedronGeometry.
            pub fn to_typed(&self) -> Result<BufferGeometryData, AttributeError> {
                self.0.to_typed()?.to_non_indexed()
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new(1.0, 0)
            }
        }
    };
}
fn tetra_points() -> Vec<Vector3> {
    vec![
        Vector3::new(1.0, 1.0, 1.0),
        Vector3::new(-1.0, -1.0, 1.0),
        Vector3::new(-1.0, 1.0, -1.0),
        Vector3::new(1.0, -1.0, -1.0),
    ]
}
fn octa_points() -> [Vector3; 6] {
    [Vector3::X, Vector3::X * -1.0, Vector3::Y, Vector3::Y * -1.0, Vector3::Z, Vector3::Z * -1.0]
}
fn icosa_points() -> [Vector3; 12] {
    let t = (1.0 + 5.0f32.sqrt()) * 0.5;
    [
        [-1.0,t,0.0], [1.0,t,0.0], [-1.0,-t,0.0], [1.0,-t,0.0],
        [0.0,-1.0,t], [0.0,1.0,t], [0.0,-1.0,-t], [0.0,1.0,-t],
        [t,0.0,-1.0], [t,0.0,1.0], [-t,0.0,-1.0], [-t,0.0,1.0],
    ].map(|[x,y,z]| Vector3::new(x,y,z))
}
fn dodeca_points() -> [Vector3; 20] {
    let t = (1.0 + 5.0f32.sqrt()) * 0.5;
    let r = 1.0 / t;
    [
        [-1.0,-1.0,-1.0], [-1.0,-1.0,1.0], [-1.0,1.0,-1.0], [-1.0,1.0,1.0],
        [1.0,-1.0,-1.0], [1.0,-1.0,1.0], [1.0,1.0,-1.0], [1.0,1.0,1.0],
        [0.0,-r,-t], [0.0,-r,t], [0.0,r,-t], [0.0,r,t],
        [-r,-t,0.0], [-r,t,0.0], [r,-t,0.0], [r,t,0.0],
        [-t,0.0,-r], [t,0.0,-r], [-t,0.0,r], [t,0.0,r],
    ].map(|[x,y,z]| Vector3::new(x,y,z))
}
regular_type!(TetrahedronGeometry, tetra_points(), [2,1,0, 0,3,2, 1,3,0, 2,3,1]);
regular_type!(OctahedronGeometry, octa_points(), [
    0,2,4, 0,4,3, 0,3,5, 0,5,2, 1,2,5, 1,5,3, 1,3,4, 1,4,2,
]);
regular_type!(IcosahedronGeometry, icosa_points(), [
    0,11,5, 0,5,1, 0,1,7, 0,7,10, 0,10,11,
    1,5,9, 5,11,4, 11,10,2, 10,7,6, 7,1,8,
    3,9,4, 3,4,2, 3,2,6, 3,6,8, 3,8,9,
    4,9,5, 2,4,11, 6,2,10, 8,6,7, 9,8,1,
]);
regular_type!(DodecahedronGeometry, dodeca_points(), [
    3,11,7, 3,7,15, 3,15,13, 7,19,17, 7,17,6, 7,6,15,
    17,4,8, 17,8,10, 17,10,6, 8,0,16, 8,16,2, 8,2,10,
    0,12,1, 0,1,18, 0,18,16, 6,10,2, 6,2,13, 6,13,15,
    2,16,18, 2,18,3, 2,3,13, 18,1,9, 18,9,11, 18,11,3,
    4,14,12, 4,12,0, 4,0,8, 11,9,5, 11,5,19, 11,19,7,
    19,5,14, 19,14,4, 19,4,17, 1,12,14, 1,14,5, 1,5,9,
]);

geometry_type!(TorusKnotGeometry);
impl TorusKnotGeometry {
    /// Closed full torus-knot tube. Non-coprime windings are allowed as in r188;
    /// self-intersection is not checked. No partial arc option.
    pub fn new(
        radius: f32,
        tube: f32,
        tubular_segments: usize,
        radial_segments: usize,
        p: usize,
        q: usize,
    ) -> Self {
        Self::try_new(radius, tube, tubular_segments, radial_segments, p, q)
            .expect("valid torus knot")
    }
    pub fn try_new(
        radius: f32,
        tube: f32,
        tubular_segments: usize,
        radial_segments: usize,
        p: usize,
        q: usize,
    ) -> Result<Self, GeometryError> {
        positive(&[radius, tube])?;
        grid(tubular_segments, radial_segments, 3, 3)?;
        if p == 0 {
            return Err(GeometryError::InvalidParameter);
        }
        use crate::curves::{cross, unit, vector};
        use std::f64::consts::TAU;
        let radius = f64::from(radius);
        let tube = f64::from(tube);
        let position = |u: f64| {
            let (s, c) = u.sin_cos();
            let (st, ct) = (q as f64 / p as f64 * u).sin_cos();
            let r = radius * (2.0 + ct) * 0.5;
            [r * c, r * s, radius * st * 0.5]
        };
        let mut g = BufferGeometry::new();
        let stride = radial_segments + 1;
        for i in 0..=tubular_segments {
            let u = i as f64 / tubular_segments as f64;
            // Weld the periodic seam exactly, keeping the final UV at one.
            let angle = if i == tubular_segments { 0.0 } else { u * p as f64 * TAU };
            let center = position(angle);
            let ahead = position(angle + 0.01);
            let tangent = std::array::from_fn(|k| ahead[k] - center[k]);
            let binormal = cross(tangent, std::array::from_fn(|k| ahead[k] + center[k]));
            let normal = unit(cross(binormal, tangent));
            let binormal = unit(binormal);
            for j in 0..=radial_segments {
                let v = j as f64 / radial_segments as f64;
                let (s, c) = if j == radial_segments { (0.0, 1.0) } else { (v * TAU).sin_cos() };
                let point = std::array::from_fn(|k| center[k] + (-tube * c * normal[k] + tube * s * binormal[k]));
                let n = unit(std::array::from_fn(|k| point[k] - center[k]));
                vertex(&mut g, vector(point), vector(n), Vector2::new(u as f32, v as f32));
            }
        }
        for i in 0..tubular_segments {
            for j in 0..radial_segments {
                let a = (i * stride + j) as u32;
                let b = a + stride as u32;
                quad(&mut g, a, b, b + 1, a + 1);
            }
        }
        g.validate()?;
        Ok(Self(g))
    }
}
impl Default for TorusKnotGeometry {
    fn default() -> Self {
        Self::new(1.0, 0.4, 64, 8, 2, 3)
    }
}

geometry_type!(RoundedBoxGeometry);
impl RoundedBoxGeometry {
    /// Rounded cuboid using a face grid concentrated around each curved edge.
    /// The radius is clamped to the shortest half extent. `segments` counts
    /// intervals within each rounded edge, not total face subdivisions.
    pub fn new(width: f32, height: f32, depth: f32, segments: usize, radius: f32) -> Self {
        Self::try_new(width, height, depth, segments, radius).expect("valid rounded box")
    }
    pub fn try_new(
        width: f32,
        height: f32,
        depth: f32,
        segments: usize,
        radius: f32,
    ) -> Result<Self, GeometryError> {
        positive(&[width, height, depth])?;
        if !radius.is_finite() || radius < 0.0 {
            return Err(GeometryError::InvalidParameter);
        }
        // The addon returns its unmodified unit BoxGeometry for zero segments.
        if segments == 0 { return Ok(Self(BoxGeometry::default().0)); }
        let rows = segments.checked_mul(2).and_then(|n| n.checked_add(1))
            .ok_or(GeometryError::TooManyVertices)?;
        if rows.checked_mul(rows).is_none_or(|n| n > MAX_VERTICES / 36) {
            return Err(GeometryError::TooManyVertices);
        }
        let half = Vector3::new(width, height, depth) * 0.5;
        let radius = radius.min(half.x).min(half.y).min(half.z);
        let core = half - Vector3::ONE * radius;
        let mut g = BoxGeometry::with_segments(1.0, 1.0, 1.0, rows, rows, rows)?.0;
        let half_step = 0.5 / rows as f64;
        let arc = std::f64::consts::FRAC_PI_2 * radius as f64;
        let face_size = (rows + 1) * (rows + 1);
        for (i, p) in g.positions.iter_mut().enumerate() {
            // r188 reads the base positions from a Float32 attribute but subtracts
            // the half step in double precision. The sign at the flat edge affects UVs.
            let sign = Vector3::new(p.x.signum(), p.y.signum(), p.z.signum());
            let [x, y, z] = p.to_array().map(|v| v as f64 - v.signum() as f64 * half_step);
            let len = (x * x + y * y + z * z).sqrt();
            let n = Vector3::new((x / len) as f32, (y / len) as f32, (z / len) as f32);
            *p = core.component_mul(sign) + n * radius;
            g.normals[i] = n;
            let uv = |axis: f64, face: f64, side: f32| {
                let angle = axis.abs().atan2(face.abs());
                let ratio = (1.0 - angle / std::f64::consts::FRAC_PI_4) * 0.5 * arc
                    / (arc + (side as f64 - 2.0 * radius as f64).max(0.0));
                if axis > 0.0 { ratio as f32 } else { (1.0 - ratio) as f32 }
            };
            g.uvs[i] = match i / face_size {
                0 => Vector2::new(uv(z, x, depth), 1.0 - uv(y, x, height)),
                1 => Vector2::new(1.0 - uv(z, x, depth), 1.0 - uv(y, x, height)),
                2 => Vector2::new(1.0 - uv(x, y, width), uv(z, y, depth)),
                3 => Vector2::new(1.0 - uv(x, y, width), 1.0 - uv(z, y, depth)),
                4 => Vector2::new(1.0 - uv(x, z, width), 1.0 - uv(y, z, height)),
                _ => Vector2::new(uv(x, z, width), 1.0 - uv(y, z, height)),
            };
        }
        Ok(Self(g.to_non_indexed()?))
    }

    /// Preserve all six face groups and the addon's non-indexed corner layout.
    pub fn try_new_typed(
        width: f32, height: f32, depth: f32, segments: usize, radius: f32,
    ) -> Result<BufferGeometryData, AttributeError> {
        let g = Self::try_new(width, height, depth, segments, radius)?;
        let mut data = g.to_typed()?;
        if segments != 0 { data.set_index(None)?; }
        let count = g.indices.len() / 6;
        for i in 0..6 { data.add_group(i * count, count, i)?; }
        data.validate()?;
        Ok(data)
    }
}
impl Default for RoundedBoxGeometry {
    fn default() -> Self {
        Self::new(1.0, 1.0, 1.0, 2, 0.1)
    }
}

geometry_type!(LatheGeometry);
impl LatheGeometry {
    /// Revolve a non-self-intersecting radial-height profile around Y. Profile
    /// orientation should run from bottom outward/upward then inward/downward
    /// for hollow vessels. Partial sweeps are open; endpoints with zero radius
    /// close a full sweep at its axis. No automatic end or angle caps.
    pub fn new(points: &[Vector2], segments: usize, phi_start: f32, phi_length: f32) -> Self {
        Self::try_new(points, segments, phi_start, phi_length).expect("valid lathe geometry")
    }
    pub fn try_new(
        points: &[Vector2],
        segments: usize,
        phi_start: f32,
        phi_length: f32,
    ) -> Result<Self, GeometryError> {
        Self::build(points, segments, phi_start, phi_length, false)
    }

    /// Preserve the r188 index grid, including collapsed faces at axis endpoints.
    pub fn try_new_typed(
        points: &[Vector2], segments: usize, phi_start: f32, phi_length: f32,
    ) -> Result<BufferGeometryData, AttributeError> {
        Self::build(points, segments, phi_start, phi_length, true)?.to_typed()
    }

    fn build(
        points: &[Vector2], segments: usize, phi_start: f32, phi_length: f32, full_grid: bool,
    ) -> Result<Self, GeometryError> {
        if points.len() < 2
            || !phi_start.is_finite()
            || !phi_length.is_finite()
            || phi_length <= 0.0
            || phi_length > TAU
            || points.iter().any(|p| !p.is_finite() || p.x < 0.0)
        {
            return Err(GeometryError::InvalidParameter);
        }
        grid(segments, points.len() - 1, 3, 1)?;
        if points[1..points.len() - 1].iter().any(|p| p.x == 0.0)
            || points.windows(2).any(|w| w[0] == w[1])
        {
            return Err(GeometryError::InvalidParameter);
        }
        let mut g = BufferGeometry::new();
        let stride = points.len();
        let mut meridian = Vec::with_capacity(stride);
        for j in 0..stride {
            // r188 sums unnormalized section normals, i.e. rotates the full chord.
            let before = points[j.saturating_sub(1)];
            let after = points[(j + 1).min(stride - 1)];
            let n = Vector3::new(after.y - before.y, before.x - after.x, 0.0).normalized();
            if n == Vector3::ZERO {
                return Err(GeometryError::InvalidParameter);
            }
            meridian.push(n);
        }
        for i in 0..=segments {
            let u = i as f32 / segments as f32;
            let (s, c) = angle_at(phi_start, phi_length, i, segments).sin_cos();
            for (j, (&p, n)) in points.iter().zip(&meridian).enumerate() {
                vertex(
                    &mut g,
                    Vector3::new(p.x * s, p.y, p.x * c),
                    Vector3::new(n.x * s, n.y, n.x * c),
                    Vector2::new(u, j as f32 / (stride - 1) as f32),
                );
            }
        }
        for i in 0..segments {
            for j in 0..stride - 1 {
                let a = (i * stride + j) as u32;
                let b = a + stride as u32;
                if full_grid || points[j].x != 0.0 {
                    g.indices.extend([a, b, a + 1]);
                }
                if full_grid || points[j + 1].x != 0.0 {
                    g.indices.extend([b + 1, a + 1, b]);
                }
            }
        }
        g.validate()?;
        Ok(Self(g))
    }
}

/// Centripetal Catmull–Rom curve (alpha=0.5), with extrapolated endpoints for
/// an open curve. Adjacent duplicate control points are rejected.
#[derive(Clone, Debug, PartialEq)]
pub struct CatmullRomCurve3 {
    points: Vec<Vector3>,
    pub closed: bool,
    pub curve_type:CatmullRomType,
    pub tension:f32,
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum CatmullRomType{#[default] Centripetal,Chordal,CatmullRom}
impl CatmullRomCurve3 {
    pub fn new(points: Vec<Vector3>, closed: bool) -> Self {
        Self::try_new(points, closed).expect("valid curve points")
    }
    pub fn try_new(points: Vec<Vector3>, closed: bool) -> Result<Self, GeometryError> {
        if points.len() < if closed { 3 } else { 2 }
            || points.len() > 4096
            || points.iter().any(|p| !p.is_finite())
            || points.windows(2).any(|p| p[0] == p[1])
            || closed && points.first() == points.last()
        {
            return Err(GeometryError::InvalidParameter);
        }
        Ok(Self { points, closed,curve_type:CatmullRomType::Centripetal,tension:0.5 })
    }
    pub fn try_with_type(points:Vec<Vector3>,closed:bool,curve_type:CatmullRomType,tension:f32)->Result<Self,GeometryError>{
        if !tension.is_finite()||tension<0.0{return Err(GeometryError::InvalidParameter);}
        let mut curve=Self::try_new(points,closed)?;curve.curve_type=curve_type;curve.tension=tension;Ok(curve)
    }
    pub fn points(&self) -> &[Vector3] {
        &self.points
    }
    #[doc(alias = "getPoint")]
    pub fn get_point(&self, t: f32) -> Result<Vector3, GeometryError> {
        if !t.is_finite() || !(0.0..=1.0).contains(&t) {
            return Err(GeometryError::InvalidParameter);
        }
        let n = self.points.len();
        if t == 0.0 || self.closed && t == 1.0 {
            return Ok(self.points[0]);
        }
        if t == 1.0 {
            return Ok(self.points[n - 1]);
        }
        let count = if self.closed { n } else { n - 1 };
        let k = t * count as f32;
        let i = (k.floor() as usize).min(count - 1);
        let u = k - i as f32;
        let p1 = self.points[i];
        let p2 = self.points[(i + 1) % n];
        let p0 = if i > 0 {
            self.points[i - 1]
        } else if self.closed {
            self.points[n - 1]
        } else {
            p1 * 2.0 - p2
        };
        let p3 = if i + 2 < n {
            self.points[i + 2]
        } else if self.closed {
            self.points[(i + 2) % n]
        } else {
            p2 * 2.0 - p1
        };
        if self.curve_type==CatmullRomType::CatmullRom{
            if !self.tension.is_finite()||self.tension<0.0{return Err(GeometryError::InvalidParameter);}
            let m1=(p2-p0)*self.tension;let m2=(p3-p1)*self.tension;let u2=u*u;let u3=u2*u;
            let p=p1*(2.0*u3-3.0*u2+1.0)+m1*(u3-2.0*u2+u)+p2*(-2.0*u3+3.0*u2)+m2*(u3-u2);
            return if p.is_finite(){Ok(p)}else{Err(GeometryError::NonFinite)};
        }
        let t0 = 0.0;
        // Chordal spacing uses distance; centripetal uses its square root.
        let parameter=|d:f32|if self.curve_type==CatmullRomType::Chordal{d}else{d.sqrt()};
        let t1 = parameter((p1-p0).length());
        let t2 = t1 + parameter((p2-p1).length());
        let t3 = t2 + parameter((p3-p2).length());
        if !(t1 > t0 && t2 > t1 && t3 > t2 && t3.is_finite()) {
            return Err(GeometryError::InvalidParameter);
        }
        let t = t1 + (t2 - t1) * u;
        let mix = |a: Vector3, b: Vector3, ta: f32, tb: f32| a + (b - a) * ((t - ta) / (tb - ta));
        let a1 = mix(p0, p1, t0, t1);
        let a2 = mix(p1, p2, t1, t2);
        let a3 = mix(p2, p3, t2, t3);
        let b1 = mix(a1, a2, t0, t2);
        let b2 = mix(a2, a3, t1, t3);
        let p = mix(b1, b2, t1, t2);
        if p.is_finite() {
            Ok(p)
        } else {
            Err(GeometryError::NonFinite)
        }
    }
}
geometry_type!(TubeGeometry);
impl Default for TubeGeometry {
    fn default() -> Self {
        let path = crate::QuadraticBezierCurve3::new(
            Vector3::new(-1.0, -1.0, 0.0),
            Vector3::new(-1.0, 1.0, 0.0),
            Vector3::new(1.0, 1.0, 0.0),
        );
        Self::try_from_curve(&path, 64, 1.0, 8, false).expect("valid default tube")
    }
}
impl TubeGeometry {
    /// Tube around a Catmull–Rom curve, using parallel-transport frames and
    /// distributed seam twist on closed loops. Open ends are not capped.
    /// Self-intersections from excessive radius or tight turns are not checked.
    pub fn new(
        path: &CatmullRomCurve3,
        tubular_segments: usize,
        radius: f32,
        radial_segments: usize,
        closed: bool,
    ) -> Self {
        Self::try_new(path, tubular_segments, radius, radial_segments, closed).expect("valid tube")
    }
    pub fn try_new(
        path: &CatmullRomCurve3,
        tubular_segments: usize,
        radius: f32,
        radial_segments: usize,
        closed: bool,
    ) -> Result<Self, GeometryError> {
        Self::try_from_curve(path, tubular_segments, radius, radial_segments, closed)
    }

    /// Generic r188 Curve-compatible tube constructor. Arc-length sampled
    /// rings keep spacing approximately uniform along nonuniform curves.
    pub fn try_from_curve(
        path: &impl crate::Curve3,
        tubular_segments: usize,
        radius: f32,
        radial_segments: usize,
        closed: bool,
    ) -> Result<Self, GeometryError> {
        positive(&[radius])?;
        grid(tubular_segments, radial_segments, if closed { 3 } else { 1 }, 3)?;
        use crate::Curve3Ext;
        let frames = path.compute_frenet_frames(tubular_segments, closed)
            .map_err(|_| GeometryError::InvalidParameter)?;
        let mut g = BufferGeometry::new();
        let stride = radial_segments + 1;
        for i in 0..=tubular_segments {
            // A closed tube repeats ring zero, not the last transported frame.
            let row = if closed && i == tubular_segments { 0 } else { i };
            let center = path.get_point_at(row as f32 / tubular_segments as f32)
                .map_err(|_| GeometryError::InvalidParameter)?;
            let normal = frames.normals[row];
            let binormal = frames.binormals[row];
            for j in 0..=radial_segments {
                let v = j as f64 / radial_segments as f64;
                let (s, c) = if j == radial_segments {
                    (0.0, 1.0)
                } else {
                    (std::f64::consts::TAU * v).sin_cos()
                };
                let n = (normal * (-c as f32) + binormal * s as f32).normalized();
                vertex(
                    &mut g,
                    center + n * radius,
                    n,
                    Vector2::new(i as f32 / tubular_segments as f32, v as f32),
                );
            }
        }
        for i in 0..tubular_segments {
            for j in 0..radial_segments {
                let a = (i * stride + j) as u32;
                let b = a + stride as u32;
                quad(&mut g, a, b, b + 1, a + 1);
            }
        }
        g.validate()?;
        Ok(Self(g))
    }
}


// Extended r188 constructor options retain the earlier compact Rust signatures.
// Checked alternatives expose the full subdivision/angle data without silently
// ignoring it. Partial sweeps intentionally leave their cut boundaries open.
impl PlaneGeometry{
    pub fn with_segments(width:f32,height:f32,width_segments:usize,height_segments:usize)->Result<Self,GeometryError>{
        positive(&[width,height])?;grid(width_segments,height_segments,1,1)?;
        let mut g=BufferGeometry::new();let stride=width_segments+1;
        for j in 0..=height_segments{for i in 0..=width_segments{
            let u=i as f32/width_segments as f32;let v=j as f32/height_segments as f32;
            vertex(&mut g,Vector3::new((u-0.5)*width,(0.5-v)*height,0.0),Vector3::Z,Vector2::new(u,1.0-v));
        }}
        for j in 0..height_segments{for i in 0..width_segments{let a=(j*stride+i)as u32;let b=a+stride as u32;quad(&mut g,a,b,b+1,a+1);}}
        g.validate()?;Ok(Self(g))
    }
}
impl BoxGeometry{
    pub fn with_segments(width:f32,height:f32,depth:f32,width_segments:usize,height_segments:usize,depth_segments:usize)->Result<Self,GeometryError>{
        positive(&[width,height,depth])?;
        for (a,b) in [(width_segments,height_segments),(width_segments,depth_segments),(depth_segments,height_segments)]{grid(a,b,1,1)?;}
        let count=2usize*((width_segments+1)*(height_segments+1)+(width_segments+1)*(depth_segments+1)+(depth_segments+1)*(height_segments+1));
        if count>MAX_VERTICES{return Err(GeometryError::TooManyVertices);}
        let (x,y,z)=(width*0.5,height*0.5,depth*0.5);
        let faces=[
            (Vector3::X*x,Vector3::Z*(-z),Vector3::Y*y,Vector3::X,depth_segments,height_segments),
            (Vector3::X*(-x),Vector3::Z*z,Vector3::Y*y,Vector3::X*(-1.0),depth_segments,height_segments),
            (Vector3::Y*y,Vector3::X*x,Vector3::Z*(-z),Vector3::Y,width_segments,depth_segments),
            (Vector3::Y*(-y),Vector3::X*x,Vector3::Z*z,Vector3::Y*(-1.0),width_segments,depth_segments),
            (Vector3::Z*z,Vector3::X*x,Vector3::Y*y,Vector3::Z,width_segments,height_segments),
            (Vector3::Z*(-z),Vector3::X*(-x),Vector3::Y*y,Vector3::Z*(-1.0),width_segments,height_segments),
        ];
        let mut g=BufferGeometry::new();
        for (p,u_axis,v_axis,n,us,vs) in faces{
            let base=g.positions.len()as u32;let stride=(us+1)as u32;
            for j in 0..=vs{for i in 0..=us{
                let u=i as f32/us as f32;let v=j as f32/vs as f32;
                let su=(2*i as i64-us as i64)as f32/us as f32;
                let sv=(2*j as i64-vs as i64)as f32/vs as f32;
                vertex(&mut g,p+u_axis*su-v_axis*sv,n,Vector2::new(u,1.0-v));
            }}
            for j in 0..vs{for i in 0..us{
                let a=base+j as u32*stride+i as u32;let b=a+stride;quad(&mut g,a,b,b+1,a+1);
            }}
        }
        g.validate()?;Ok(Self(g))
    }
}
fn sweep(start:f32,length:f32)->Result<(),GeometryError>{
    if !start.is_finite()||!length.is_finite()||length<=0.0||length>TAU||!(start+length).is_finite(){Err(GeometryError::InvalidParameter)}else{Ok(())}
}
fn angle_at(start:f32,length:f32,i:usize,n:usize)->f32{if i==n&&length==TAU{start}else{start+length*(i as f32/n as f32)}}
impl SphereGeometry{
    pub fn with_angles(radius:f32,width_segments:usize,height_segments:usize,phi_start:f32,phi_length:f32,theta_start:f32,theta_length:f32)->Result<Self,GeometryError>{
        positive(&[radius,theta_length])?;grid(width_segments,height_segments,3,2)?;sweep(phi_start,phi_length)?;
        if !theta_start.is_finite()||theta_start<0.0||theta_start+theta_length>PI{return Err(GeometryError::InvalidParameter);}
        let mut g=BufferGeometry::new();let stride=width_segments+1;
        for j in 0..=height_segments{
            let v=j as f32/height_segments as f32;let theta=theta_start+theta_length*v;
            // Keep analytic equators and principal meridians exact for CSG plane tests.
            let (st, ct) = if theta == 0.0 { (0.0, 1.0) }
                else if theta == PI { (0.0, -1.0) }
                else if theta == PI * 0.5 { (1.0, 0.0) }
                else { theta.sin_cos() };
            let offset = if j == 0 && theta_start == 0.0 { 0.5 / width_segments as f32 }
                else if j == height_segments && theta_start + theta_length == PI { -0.5 / width_segments as f32 }
                else { 0.0 };
            for i in 0..=width_segments {
                let u = i as f32 / width_segments as f32;
                let phi = angle_at(phi_start, phi_length, i, width_segments);
                let (s, c) = if phi == PI * 0.5 { (1.0, 0.0) }
                    else if phi == PI { (0.0, -1.0) }
                    else if phi == PI * 1.5 { (-1.0, 0.0) }
                    else { phi.sin_cos() };
                let n = Vector3::new(-c * st, ct, s * st);
                vertex(&mut g, n * radius, n, Vector2::new(u + offset, 1.0 - v));
            }
        }
        for j in 0..height_segments{for i in 0..width_segments{
            let a=(j*stride+i)as u32;let b=a+stride as u32;
            if j!=0||theta_start!=0.0{g.indices.extend([a+1,a,b+1]);}
            if j+1!=height_segments||theta_start+theta_length!=PI{g.indices.extend([a,b,b+1]);}
        }}
        g.validate()?;Ok(Self(g))
    }
}
impl CircleGeometry{
    pub fn with_angles(radius:f32,segments:usize,theta_start:f32,theta_length:f32)->Result<Self,GeometryError>{
        positive(&[radius])?;grid(segments,1,3,1)?;sweep(theta_start,theta_length)?;
        let mut g=BufferGeometry::new();vertex(&mut g,Vector3::ZERO,Vector3::Z,Vector2::new(0.5,0.5));
        for i in 0..=segments{
            let (s,c)=angle_at(theta_start,theta_length,i,segments).sin_cos();
            vertex(&mut g,Vector3::new(radius*c,radius*s,0.0),Vector3::Z,Vector2::new(0.5+c*0.5,0.5+s*0.5));
        }
        for i in 1..=segments as u32 { g.indices.extend([i, i + 1, 0]); }
        g.validate()?;Ok(Self(g))
    }
}
impl RingGeometry{
    pub fn with_angles(inner_radius:f32,outer_radius:f32,theta_segments:usize,phi_segments:usize,theta_start:f32,theta_length:f32)->Result<Self,GeometryError>{
        positive(&[inner_radius,outer_radius])?;grid(theta_segments,phi_segments,3,1)?;sweep(theta_start,theta_length)?;
        if inner_radius>=outer_radius{return Err(GeometryError::InvalidParameter);}
        let mut g=BufferGeometry::new();let stride=theta_segments+1;
        for j in 0..=phi_segments{
            let radius=inner_radius+(outer_radius-inner_radius)*j as f32/phi_segments as f32;
            for i in 0..=theta_segments{
                let (s,c)=angle_at(theta_start,theta_length,i,theta_segments).sin_cos();let p=Vector3::new(radius*c,radius*s,0.0);
                vertex(&mut g,p,Vector3::Z,Vector2::new(0.5+p.x/(2.0*outer_radius),0.5+p.y/(2.0*outer_radius)));
            }
        }
        for j in 0..phi_segments{for i in 0..theta_segments{let a=(j*stride+i)as u32;let b=a+stride as u32;quad(&mut g,a,b,b+1,a+1);}}
        g.validate()?;Ok(Self(g))
    }
}
impl CylinderGeometry{
    #[allow(clippy::too_many_arguments)]
    pub fn with_angles(radius_top:f32,radius_bottom:f32,height:f32,radial_segments:usize,height_segments:usize,open_ended:bool,theta_start:f32,theta_length:f32)->Result<Self,GeometryError>{
        positive(&[height])?;grid(radial_segments,height_segments,3,1)?;sweep(theta_start,theta_length)?;
        if ![radius_top,radius_bottom].into_iter().all(|r|r.is_finite()&&r>=0.0)||radius_top+radius_bottom<=0.0{return Err(GeometryError::InvalidParameter);}
        let caps = if open_ended { 0 } else { usize::from(radius_top > 0.0) + usize::from(radius_bottom > 0.0) };
        let count = (radial_segments + 1) * (height_segments + 1) + caps * (2 * radial_segments + 1);
        if count>MAX_VERTICES{return Err(GeometryError::TooManyVertices);}
        let mut g=BufferGeometry::new();let stride=radial_segments+1;
        let slope=(radius_bottom-radius_top)/height;
        if !slope.is_finite() { return Err(GeometryError::NonFinite); }
        for j in 0..=height_segments{
            let v=j as f32/height_segments as f32;
            let r=if j==0{radius_top}else if j==height_segments{radius_bottom}else{radius_top+(radius_bottom-radius_top)*v};
            let y=if j==0{height*0.5}else if j==height_segments{-height*0.5}else{height*(0.5-v)};
            for i in 0..=radial_segments{
                let u=i as f32/radial_segments as f32;
                let (s,c)=angle_at(theta_start,theta_length,i,radial_segments).sin_cos();
                vertex(&mut g,Vector3::new(r*s,y,r*c),Vector3::new(s,slope,c).normalized(),Vector2::new(u,1.0-v));
            }
        }
        for i in 0..radial_segments{for j in 0..height_segments{
            let a=(j*stride+i)as u32;let b=a+stride as u32;
            if j!=0||radius_top>0.0{g.indices.extend([a,b,a+1]);}
            if j+1!=height_segments||radius_bottom>0.0{g.indices.extend([b,b+1,a+1]);}
        }}
        if !open_ended {
            for (r, sign) in [(radius_top, 1.0), (radius_bottom, -1.0)] {
                if r == 0.0 { continue; }
                let y = sign * height * 0.5;
                let center = g.positions.len() as u32;
                // r188 assigns a separate center vertex to each cap triangle.
                for _ in 0..radial_segments {
                    vertex(&mut g, Vector3::new(0.0, y, 0.0), Vector3::Y * sign, Vector2::new(0.5, 0.5));
                }
                let rim = g.positions.len() as u32;
                for i in 0..=radial_segments {
                    let (s, c) = angle_at(theta_start, theta_length, i, radial_segments).sin_cos();
                    vertex(&mut g, Vector3::new(r * s, y, r * c), Vector3::Y * sign,
                        Vector2::new(0.5 + 0.5 * c, 0.5 + 0.5 * s * sign));
                }
                for i in 0..radial_segments as u32 {
                    let a = rim + i;
                    g.indices.extend(if sign > 0.0 { [a, a + 1, center + i] } else { [a + 1, a, center + i] });
                }
            }
        }
        g.validate()?;Ok(Self(g))
    }
}
impl ConeGeometry{
    pub fn with_angles(radius:f32,height:f32,radial_segments:usize,height_segments:usize,open_ended:bool,theta_start:f32,theta_length:f32)->Result<Self,GeometryError>{
        positive(&[radius])?;Ok(Self(CylinderGeometry::with_angles(0.0,radius,height,radial_segments,height_segments,open_ended,theta_start,theta_length)?.0))
    }
}
impl TorusGeometry{
    /// r188 major and minor angular sweeps. Horn/spindle geometries are
    /// permitted as parametric surfaces; self-intersection is not resolved.
    pub fn with_angles(radius:f32,tube:f32,radial_segments:usize,tubular_segments:usize,arc:f32,theta_start:f32,theta_length:f32)->Result<Self,GeometryError>{
        positive(&[radius,tube])?;grid(tubular_segments,radial_segments,3,3)?;sweep(0.0,arc)?;sweep(theta_start,theta_length)?;
        let mut g=BufferGeometry::new();let stride=tubular_segments+1;
        for j in 0..=radial_segments{
            let (sv,cv)=angle_at(theta_start,theta_length,j,radial_segments).sin_cos();
            for i in 0..=tubular_segments{
                let (su,cu)=angle_at(0.0,arc,i,tubular_segments).sin_cos();
                let n=Vector3::new(cu*cv,su*cv,sv);let p=Vector3::new(cu*(radius+tube*cv),su*(radius+tube*cv),tube*sv);
                vertex(&mut g,p,n,Vector2::new(i as f32/tubular_segments as f32,j as f32/radial_segments as f32));
            }
        }
        for j in 0..radial_segments{for i in 0..tubular_segments{let b=(j*stride+i)as u32;let a=b+stride as u32;quad(&mut g,a,b,b+1,a+1);}}
        g.validate()?;Ok(Self(g))
    }
}
impl CapsuleGeometry{
    pub fn with_height_segments(radius:f32,length:f32,cap_segments:usize,radial_segments:usize,height_segments:usize)->Result<Self,GeometryError>{
        Self::build(radius, length, cap_segments, radial_segments, height_segments, false)
    }

    /// Includes r188's full quad grid, even at the poles and at zero height.
    /// The solid constructor skips collapsed triangles for CSG and topology checks.
    pub fn with_height_segments_typed(
        radius: f32, length: f32, cap_segments: usize, radial_segments: usize, height_segments: usize,
    ) -> Result<BufferGeometryData, AttributeError> {
        Self::build(radius, length, cap_segments, radial_segments, height_segments, true)?.to_typed()
    }

    fn build(
        radius: f32, length: f32, cap_segments: usize, radial_segments: usize, height_segments: usize,
        full_grid: bool,
    ) -> Result<Self, GeometryError> {
        positive(&[radius])?;
        if !length.is_finite() || length < 0.0 || cap_segments == 0 || height_segments == 0 {
            return Err(GeometryError::InvalidParameter);
        }
        let rows = cap_segments.checked_mul(2).and_then(|n| n.checked_add(height_segments))
            .ok_or(GeometryError::TooManyVertices)?;
        grid(radial_segments, rows, 3, 3)?;
        let mut g = BufferGeometry::new();
        let stride = radial_segments + 1;
        let cap_arc = std::f64::consts::FRAC_PI_2 * radius as f64;
        let total_arc = 2.0 * cap_arc + length as f64;
        for j in 0..=rows {
            let (radial, ny, center, arc) = if j <= cap_segments {
                let t = j as f64 / cap_segments as f64;
                let (s, c) = if j == cap_segments { (1.0, 0.0) } else { (PI * 0.5 * t as f32).sin_cos() };
                (s, -c, -length * 0.5, t * cap_arc)
            } else if j <= cap_segments + height_segments {
                let t = (j - cap_segments) as f64 / height_segments as f64;
                (1.0, 0.0, length * (t as f32 - 0.5), cap_arc + t * length as f64)
            } else {
                let t = (j - cap_segments - height_segments) as f64 / cap_segments as f64;
                let (s, c) = if j == rows { (1.0, 0.0) } else { (PI * 0.5 * t as f32).sin_cos() };
                (c, s, length * 0.5, cap_arc + length as f64 + t * cap_arc)
            };
            let offset = if j == 0 { -0.5 } else if j == rows { 0.5 } else { 0.0 };
            for i in 0..=radial_segments {
                let (s, c) = angle_at(0.0, TAU, i, radial_segments).sin_cos();
                let n = Vector3::new(-c * radial, ny, s * radial);
                let uv = Vector2::new((i as f32 + offset) / radial_segments as f32, (arc / total_arc) as f32);
                vertex(&mut g, n * radius + Vector3::Y * center, n, uv);
            }
        }
        for j in 0..rows {
            if !full_grid && length == 0.0 && (cap_segments..cap_segments + height_segments).contains(&j) {
                continue;
            }
            for i in 0..radial_segments {
                let a = (j * stride + i) as u32;
                let b = a + stride as u32;
                if full_grid || j != 0 { g.indices.extend([a, a + 1, b]); }
                if full_grid || j + 1 != rows { g.indices.extend([a + 1, b + 1, b]); }
            }
        }
        g.validate()?;
        Ok(Self(g))
    }
}
