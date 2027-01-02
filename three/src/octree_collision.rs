//! r188 examples/jsm/math/Octree.js penetration queries:
//! triangleCapsuleIntersect, triangleBoxIntersect, triangleSphereIntersect,
//! boxIntersect, sphereIntersect, capsuleIntersect. Added as an extra `impl`
//! on the crate's `Octree` (spatial.rs is unchanged). Math in f64 like JS.
//! Candidate triangles come from `get_*_triangles`, which returns ascending
//! source ids; r188 visits subtree order instead. The response shape is moved
//! after each hit, so with several hits the summed vector can differ from r188.
use crate::{Box3, Capsule, MathError, Octree, Sphere, Triangle, Vector3};

type P = [f64; 3];
const EPS: f64 = 1e-10;
fn p(v: Vector3) -> P {
    [v.x as f64, v.y as f64, v.z as f64]
}
fn v3(a: P) -> Vector3 {
    Vector3::new(a[0] as f32, a[1] as f32, a[2] as f32)
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: P) -> f64 {
    dot(a, a).sqrt()
}
/// Vector3.normalize: divides by `length || 1`.
fn normalize(a: P) -> P {
    let l = length(a);
    mul(a, 1.0 / if l == 0.0 { 1.0 } else { l })
}

/// One triangle's contact: r188 `{normal, point, depth}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OctreeTriangleHit {
    pub normal: Vector3,
    pub point: Vector3,
    pub depth: f64,
}
/// r188 `{normal, depth}` from boxIntersect / sphereIntersect / capsuleIntersect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OctreeCollision {
    pub normal: Vector3,
    pub depth: f64,
}

#[derive(Clone, Copy)]
struct Plane {
    n: P,
    c: f64,
}
impl Plane {
    /// Plane.setFromCoplanarPoints(a,b,c): normal (c-b)×(a-b), through a.
    fn from_triangle(t: &[P; 3]) -> Self {
        let n = normalize(cross(sub(t[2], t[1]), sub(t[0], t[1])));
        Self {
            n,
            c: -dot(t[0], n),
        }
    }
    fn distance(&self, q: P) -> f64 {
        dot(self.n, q) + self.c
    }
}
fn tri(t: Triangle) -> [P; 3] {
    [p(t.a), p(t.b), p(t.c)]
}
/// Triangle.containsPoint via getBarycoord (null when denom === 0).
fn contains_point(t: &[P; 3], q: P) -> bool {
    let v0 = sub(t[2], t[0]);
    let v1 = sub(t[1], t[0]);
    let v2 = sub(q, t[0]);
    let d00 = dot(v0, v0);
    let d01 = dot(v0, v1);
    let d02 = dot(v0, v2);
    let d11 = dot(v1, v1);
    let d12 = dot(v1, v2);
    let denom = d00 * d11 - d01 * d01;
    if denom == 0.0 {
        return false;
    }
    let inv = 1.0 / denom;
    let u = (d11 * d02 - d01 * d12) * inv;
    let v = (d00 * d12 - d01 * d02) * inv;
    let x = 1.0 - u - v;
    x >= 0.0 && v >= 0.0 && x + v <= 1.0
}
/// Octree.js module function lineToLineClosestPoints.
fn line_to_line_closest_points(s1: P, e1: P, s2: P, e2: P) -> (P, P) {
    let r = sub(e1, s1);
    let s = sub(e2, s2);
    let w = sub(s2, s1);
    let a = dot(r, s);
    let b = dot(r, r);
    let c = dot(s, s);
    let d = dot(s, w);
    let e = dot(r, w);
    let divisor = b * c - a * a;
    let mut t1 = if divisor.abs() < EPS {
        let d1 = -d / c;
        let d2 = (a - d) / c;
        if (d1 - 0.5).abs() < (d2 - 0.5).abs() {
            0.0
        } else {
            1.0
        }
    } else {
        (e * c - d * a) / divisor
    };
    t1 = t1.min(1.0).max(0.0);
    let mut t2 = (t1 * a - d) / c;
    if !(0.0..=1.0).contains(&t2) {
        t2 = t2.min(1.0).max(0.0);
        if b > EPS {
            t1 = ((t2 * a + e) / b).min(1.0).max(0.0);
        }
    }
    (add(mul(r, t1), s1), add(mul(s, t2), s2))
}
/// Line3.closestPointToPoint(point, true).
fn closest_point_on_segment(a: P, b: P, q: P) -> P {
    let se = sub(b, a);
    let se2 = dot(se, se);
    let t = if se2 == 0.0 {
        0.0
    } else {
        (dot(se, sub(q, a)) / se2).clamp(0.0, 1.0)
    };
    add(mul(se, t), a)
}
fn sat_for_axes(axes: &[f64], v: [P; 3], ext: P) -> bool {
    for ax in axes.chunks_exact(3) {
        let ax = [ax[0], ax[1], ax[2]];
        let r = ext[0] * ax[0].abs() + ext[1] * ax[1].abs() + ext[2] * ax[2].abs();
        let p0 = dot(v[0], ax);
        let p1 = dot(v[1], ax);
        let p2 = dot(v[2], ax);
        if (-p0.max(p1).max(p2)).max(p0.min(p1).min(p2)) > r {
            return false;
        }
    }
    true
}
/// Box3.intersectsTriangle.
fn box_intersects_triangle(min: P, max: P, t: &[P; 3]) -> bool {
    if max[0] < min[0] || max[1] < min[1] || max[2] < min[2] {
        return false;
    }
    let center = mul(add(min, max), 0.5);
    let ext = sub(max, center);
    let v = [sub(t[0], center), sub(t[1], center), sub(t[2], center)];
    if !sat_for_axes(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], v, ext) {
        return false;
    }
    let f0 = sub(v[1], v[0]);
    let f1 = sub(v[2], v[1]);
    let f2 = sub(v[0], v[2]);
    let axes = [
        0.0, -f0[2], f0[1], 0.0, -f1[2], f1[1], 0.0, -f2[2], f2[1], f0[2], 0.0, -f0[0], f1[2], 0.0,
        -f1[0], f2[2], 0.0, -f2[0], -f0[1], f0[0], 0.0, -f1[1], f1[0], 0.0, -f2[1], f2[0], 0.0,
    ];
    if !sat_for_axes(&axes, v, ext) {
        return false;
    }
    let n = cross(f0, f1);
    sat_for_axes(&n, v, ext)
}
fn hit(n: P, q: P, depth: f64) -> OctreeTriangleHit {
    OctreeTriangleHit {
        normal: v3(n),
        point: v3(q),
        depth,
    }
}

fn capsule_triangle(start: P, end: P, radius: f64, t: &[P; 3]) -> Option<(P, P, f64)> {
    let plane = Plane::from_triangle(t);
    let d1 = plane.distance(start) - radius;
    let d2 = plane.distance(end) - radius;
    if (d1 > 0.0 && d2 > 0.0) || (d1 < -radius && d2 < -radius) {
        return None;
    }
    let delta = (d1 / (d1.abs() + d2.abs())).abs();
    let ip = add(start, mul(sub(end, start), delta));
    if contains_point(t, ip) {
        return Some((plane.n, ip, d1.min(d2).abs()));
    }
    let r2 = radius * radius;
    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        let (p1, p2) = line_to_line_closest_points(start, end, a, b);
        let d = sub(p1, p2);
        if dot(d, d) < r2 {
            return Some((normalize(d), p2, radius - length(d)));
        }
    }
    None
}
fn box_triangle(min: P, max: P, t: &[P; 3]) -> Option<(P, P, f64)> {
    if t[0][0].max(t[1][0]).max(t[2][0]) < min[0]
        || t[0][0].min(t[1][0]).min(t[2][0]) > max[0]
        || t[0][1].max(t[1][1]).max(t[2][1]) < min[1]
        || t[0][1].min(t[1][1]).min(t[2][1]) > max[1]
        || t[0][2].max(t[1][2]).max(t[2][2]) < min[2]
        || t[0][2].min(t[1][2]).min(t[2][2]) > max[2]
    {
        return None;
    }
    if !box_intersects_triangle(min, max, t) {
        return None;
    }
    let plane = Plane::from_triangle(t);
    let corner = [
        if plane.n[0] > 0.0 { min[0] } else { max[0] },
        if plane.n[1] > 0.0 { min[1] } else { max[1] },
        if plane.n[2] > 0.0 { min[2] } else { max[2] },
    ];
    let distance = plane.distance(corner);
    Some((plane.n, add(corner, mul(plane.n, -distance)), -distance))
}
fn sphere_triangle(center: P, radius: f64, t: &[P; 3]) -> Option<(P, P, f64)> {
    let plane = Plane::from_triangle(t);
    if plane.distance(center).abs() > radius {
        return None;
    }
    let r2 = radius * radius;
    let plain = sub(center, mul(plane.n, plane.distance(center)));
    if contains_point(t, center) {
        return Some((plane.n, plain, (plane.distance(center) - radius).abs()));
    }
    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        let q = closest_point_on_segment(a, b, plain);
        let d = dot(sub(q, center), sub(q, center));
        if d < r2 {
            return Some((normalize(sub(center, q)), q, radius - d.sqrt()));
        }
    }
    None
}
fn collision(moved: P, original: P) -> OctreeCollision {
    let v = sub(moved, original);
    let depth = length(v);
    OctreeCollision {
        normal: v3(normalize(v)),
        depth,
    }
}

impl Octree {
    /// r188 `triangleCapsuleIntersect`; `None` for JS `false`.
    pub fn triangle_capsule_intersect(
        capsule: Capsule,
        triangle: Triangle,
    ) -> Option<OctreeTriangleHit> {
        capsule_triangle(
            p(capsule.start()),
            p(capsule.end()),
            capsule.radius() as f64,
            &tri(triangle),
        )
        .map(|(n, q, d)| hit(n, q, d))
    }
    /// r188 `triangleBoxIntersect`.
    pub fn triangle_box_intersect(b: Box3, triangle: Triangle) -> Option<OctreeTriangleHit> {
        box_triangle(p(b.min), p(b.max), &tri(triangle)).map(|(n, q, d)| hit(n, q, d))
    }
    /// r188 `triangleSphereIntersect`.
    pub fn triangle_sphere_intersect(
        sphere: Sphere,
        triangle: Triangle,
    ) -> Option<OctreeTriangleHit> {
        sphere_triangle(p(sphere.center), sphere.radius as f64, &tri(triangle))
            .map(|(n, q, d)| hit(n, q, d))
    }
    /// r188 `boxIntersect`: moves a copy out of each hit triangle in turn and
    /// returns the centre's total offset. `work`/`limit` bound the candidate query.
    pub fn box_intersect(
        &self,
        b: Box3,
        work: usize,
        limit: usize,
    ) -> Result<Option<OctreeCollision>, MathError> {
        let ids = self.get_box_triangles(b, work, limit)?;
        let (mut min, mut max) = (p(b.min), p(b.max));
        let mut any = false;
        for i in ids {
            let Some(t) = self.triangle(i) else { continue };
            if let Some((n, _, d)) = box_triangle(min, max, &tri(t)) {
                any = true;
                let o = mul(n, d);
                min = add(min, o);
                max = add(max, o);
            }
        }
        Ok(any.then(|| collision(mul(add(min, max), 0.5), mul(add(p(b.min), p(b.max)), 0.5))))
    }
    /// r188 `sphereIntersect`.
    pub fn sphere_intersect(
        &self,
        sphere: Sphere,
        work: usize,
        limit: usize,
    ) -> Result<Option<OctreeCollision>, MathError> {
        let ids = self.get_sphere_triangles(sphere, work, limit)?;
        let mut c = p(sphere.center);
        let r = sphere.radius as f64;
        let mut any = false;
        for i in ids {
            let Some(t) = self.triangle(i) else { continue };
            if let Some((n, _, d)) = sphere_triangle(c, r, &tri(t)) {
                any = true;
                c = add(c, mul(n, d));
            }
        }
        Ok(any.then(|| collision(c, p(sphere.center))))
    }
    /// r188 `capsuleIntersect`.
    pub fn capsule_intersect(
        &self,
        capsule: Capsule,
        work: usize,
        limit: usize,
    ) -> Result<Option<OctreeCollision>, MathError> {
        let ids = self.get_capsule_triangles(capsule, work, limit)?;
        let (mut s, mut e) = (p(capsule.start()), p(capsule.end()));
        let r = capsule.radius() as f64;
        let mut any = false;
        for i in ids {
            let Some(t) = self.triangle(i) else { continue };
            if let Some((n, _, d)) = capsule_triangle(s, e, r, &tri(t)) {
                any = true;
                let o = mul(n, d);
                s = add(s, o);
                e = add(e, o);
            }
        }
        Ok(any.then(|| {
            collision(
                mul(add(s, e), 0.5),
                mul(add(p(capsule.start()), p(capsule.end())), 0.5),
            )
        }))
    }
}
