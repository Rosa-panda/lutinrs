//! Read-only r188 ConvexHull.js Face / HalfEdge view over the crate's
//! `ConvexHull` triangles. `hull.rs` is an independent incremental hull, not
//! Quickhull, so face order and triangle choice on coplanar points can differ
//! from r188; only the per-face topology and r188 Face/HalfEdge queries match.
//! r188 VertexNode / VertexList are Quickhull build-time outside sets and have
//! no counterpart here.
use crate::{ConvexHull, Vector3};
use std::collections::BTreeMap;

/// r188 `Face` after `compute()`: `edge` is its first half-edge index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConvexHullFace {
    pub normal: Vector3,
    pub midpoint: Vector3,
    pub area: f32,
    pub constant: f32,
    pub edge: usize,
}
/// r188 `HalfEdge`: `vertex` is the head vertex index into `ConvexHull::vertices()`.
/// `twin` is `None` only when the opposite half-edge is missing or ambiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConvexHullHalfEdge {
    pub vertex: usize,
    pub prev: usize,
    pub next: usize,
    pub twin: Option<usize>,
    pub face: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConvexHullGraph {
    pub vertices: Vec<Vector3>,
    pub faces: Vec<ConvexHullFace>,
    pub edges: Vec<ConvexHullHalfEdge>,
}
fn p(v: Vector3) -> [f64; 3] {
    [v.x as f64, v.y as f64, v.z as f64]
}
fn v3(a: [f64; 3]) -> Vector3 {
    Vector3::new(a[0] as f32, a[1] as f32, a[2] as f32)
}
impl ConvexHullGraph {
    /// Faces in `hull.faces()` order. r188 `Face.create(a,b,c)` order: edge i
    /// has head `indices[i]` and tail `indices[(i+2)%3]`.
    pub fn from_hull(hull: &ConvexHull) -> Self {
        let vertices = hull.vertices().to_vec();
        let mut faces = Vec::with_capacity(hull.faces().len());
        let mut edges = Vec::with_capacity(hull.faces().len() * 3);
        let mut directed: BTreeMap<(usize, usize), Option<usize>> = BTreeMap::new();
        for (fi, f) in hull.faces().iter().enumerate() {
            let base = edges.len();
            for (i, &vertex) in f.indices.iter().enumerate() {
                edges.push(ConvexHullHalfEdge {
                    vertex,
                    prev: base + (i + 2) % 3,
                    next: base + (i + 1) % 3,
                    twin: None,
                    face: fi,
                });
            }
            for i in 0..3 {
                let key = (f.indices[(i + 2) % 3], f.indices[i]);
                directed
                    .entry(key)
                    .and_modify(|e| *e = None)
                    .or_insert(Some(base + i));
            }
            // r188 compute(): triangle (tail e0, head e0, head e1) = (c,a,b).
            let [a, b, c] = f.indices.map(|i| p(vertices[i]));
            let (t0, t1, t2) = (c, a, b);
            // Triangle.getNormal uses (c-b)×(a-b).
            let cb = [t2[0] - t1[0], t2[1] - t1[1], t2[2] - t1[2]];
            let ab = [t0[0] - t1[0], t0[1] - t1[1], t0[2] - t1[2]];
            let n = [
                cb[1] * ab[2] - cb[2] * ab[1],
                cb[2] * ab[0] - cb[0] * ab[2],
                cb[0] * ab[1] - cb[1] * ab[0],
            ];
            let nl2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
            let normal = if nl2 > 0.0 {
                let k = 1.0 / nl2.sqrt();
                [n[0] * k, n[1] * k, n[2] * k]
            } else {
                [0.0, 0.0, 0.0]
            };
            let mid = [
                (t0[0] + t1[0] + t2[0]) * (1.0 / 3.0),
                (t0[1] + t1[1] + t2[1]) * (1.0 / 3.0),
                (t0[2] + t1[2] + t2[2]) * (1.0 / 3.0),
            ];
            // Triangle.getArea: |(c-b)×(a-b)| / 2.
            let area = nl2.sqrt() * 0.5;
            let constant = normal[0] * mid[0] + normal[1] * mid[1] + normal[2] * mid[2];
            faces.push(ConvexHullFace {
                normal: v3(normal),
                midpoint: v3(mid),
                area: area as f32,
                constant: constant as f32,
                edge: base,
            });
        }
        for i in 0..edges.len() {
            let tail = edges[edges[i].prev].vertex;
            let head = edges[i].vertex;
            let own = directed.get(&(tail, head)).copied().flatten();
            if own != Some(i) {
                continue;
            }
            edges[i].twin = directed.get(&(head, tail)).copied().flatten();
        }
        Self {
            vertices,
            faces,
            edges,
        }
    }
    /// r188 `Face.getEdge(i)`: positive walks `next`, negative walks `prev`.
    pub fn face_edge(&self, face: usize, i: isize) -> Option<usize> {
        let mut e = self.faces.get(face)?.edge;
        if i >= 0 {
            for _ in 0..i {
                e = self.edges[e].next;
            }
        } else {
            for _ in 0..(-i) {
                e = self.edges[e].prev;
            }
        }
        Some(e)
    }
    /// r188 `Face.distanceToPoint`, in f64 like JS.
    pub fn face_distance_to_point(&self, face: usize, point: Vector3) -> Option<f64> {
        let f = self.faces.get(face)?;
        let n = p(f.normal);
        let q = p(point);
        Some(n[0] * q[0] + n[1] * q[1] + n[2] * q[2] - f.constant as f64)
    }
    pub fn head(&self, edge: usize) -> Option<usize> {
        Some(self.edges.get(edge)?.vertex)
    }
    pub fn tail(&self, edge: usize) -> Option<usize> {
        Some(self.edges[self.edges.get(edge)?.prev].vertex)
    }
    /// r188 `HalfEdge.length()`; every edge here has a tail, so never -1.
    pub fn edge_length(&self, edge: usize) -> Option<f64> {
        self.edge_length_squared(edge).map(f64::sqrt)
    }
    pub fn edge_length_squared(&self, edge: usize) -> Option<f64> {
        let h = p(self.vertices[self.head(edge)?]);
        let t = p(self.vertices[self.tail(edge)?]);
        let d = [h[0] - t[0], h[1] - t[1], h[2] - t[2]];
        Some(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
    }
    /// True when every half-edge has a twin pointing back at it.
    pub fn is_closed_manifold(&self) -> bool {
        self.edges.iter().enumerate().all(|(i, e)| {
            e.twin
                .is_some_and(|t| self.edges[t].twin == Some(i) && self.edges[t].face != e.face)
        })
    }
}
