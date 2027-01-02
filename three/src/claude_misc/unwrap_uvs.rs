//! `unwrapUVs`, source-level port of Three.js r188
//! `examples/jsm/utils/unwrapUVs.js` plus its `examples/jsm/libs/potpack.module.js`
//! dependency (submodule [`potpack`]) (commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported (same branches, constants and output order as the JS):
//! - `unwrapUVs(root, options)`: settings merge (`attribute = 'uv1'`,
//!   `mode = 'lightmap'`, `resolution = 1024`, `padding = 4`,
//!   `texelsPerUnit = 0`, `useInputUVs = false`, forced `maxAreaRatio = 2`,
//!   `maxStretch` 2 / 1.5, `respectUVSeams ??= mode === 'normal'`), the
//!   pack / Float32-validate / split-and-repack loop, removal of fully
//!   dropped charts, `faceCharts`, geometry rebuild, tiny-face,
//!   excluded-face and single-triangle-chart warning counts, the result
//!   object (charts boxes, per-mesh `sourceVertices` / `faceCharts`) and the
//!   `null` return (meshes left unchanged).
//! - `readMesh` (exact positional welding by the string of the three
//!   coordinates, world points through `getVertexPosition` with morph
//!   targets (relative or absolute) and `applyMatrix4` with the `w` divide,
//!   per-face material from groups via `Int32Array.fill`, sliver exclusion
//!   `!(area > longest * 1e-6)`, half-edge map in insertion order, opposite
//!   half-edge pairing by best normal dot with the same material, UV-seam
//!   cuts, vertex keys `weld` or `weld,u,v`), `equalUV`, `growCharts`,
//!   `parameterize` (area-weighted normal, planar projection axes, authored
//!   UV path with orientation flip, LSCM attempt in normal mode, reprojection
//!   / single-face exclusion / split fallbacks, scale to world area,
//!   `alignChart`, translation to the origin), `splitFaces`,
//!   `connectedComponents`, `checkChart`, `cross2`, `getBounds` (Box2
//!   semantics), `hasOverlap` (uniform grid, string cell keys, per-triangle
//!   seen set), `overlapSAT`, `alignChart`, `packCharts` (potpack, shelf
//!   fallback, 24-step density bisection, `console.warn` / `console.error`
//!   texts collected in [`UnwrapUVsOutput::messages`]), `packShelves`,
//!   `validateFloat32Chart` (`Math.fround`), `rebuildGeometry` (welded
//!   neighbour fallback UV, lookup keys `vertex,chartIndex` /
//!   `vertex,u,v`, `remapAttribute` through crate
//!   [`geometry_utils::remap_attribute`], morph attributes, groups, draw
//!   range, `morphTargetsRelative`, new `Float32` UV attribute, `tangent`
//!   removed when writing `uv`), `triangleFrame`, `solveLSCM` (two pins,
//!   Jacobi-preconditioned CG, at most `min(n, 300)` iterations).
//! - JS `Math.min` / `Math.max` NaN propagation and JS `Map` key identity
//!   for number strings (`-0` and `0` are one key, all NaN are one key) are
//!   reproduced.
//!
//! Not ported:
//! - The object hierarchy (`root.traverse`, `updateWorldMatrix`): the input
//!   is a slice of [`UnwrapMesh`] records in traversal order, each with its
//!   precomputed `matrix_world`. Results refer to meshes by slice index.
//!   `InstancedMesh` / `BatchedMesh` records are skipped with the JS warning
//!   text. `SkinnedMesh` records return [`UnwrapUVsError::Unsupported`]: the
//!   bone transform of `SkinnedMesh.getVertexPosition` is not ported.
//! - Geometry `name` and `userData` (not part of `BufferGeometryData`);
//!   interleaved-buffer sharing in `remapAttribute` (attributes here are
//!   never interleaved).
//!
//! Deviations from the JS:
//! - Option checks the JS does not make: `resolution` must be finite and
//!   positive, `padding` and `texelsPerUnit` finite and non-negative, the
//!   attribute name non-empty ([`UnwrapUVsError::InvalidOption`]).
//! - A draw index count (index length, or vertex count) that is not a
//!   multiple of 3 is [`UnwrapUVsError::Malformed`] (the JS throws a
//!   `RangeError` from `new Int32Array(count / 3)`). A missing `position` is
//!   an error as well. Geometries are validated first.
//! - A missing morph influence for an existing morph target gives NaN, as the
//!   JS `undefined` influence does; `morph_target_influences: None` mirrors an
//!   absent `morphTargetInfluences` array (morphs ignored).
//! - The rebuilt geometry is not re-validated (the JS does not check either).
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)] // `!(a > b)` keeps the JS NaN semantics; index loops mirror the JS.
pub mod potpack;

use self::potpack::{potpack, PotpackItem};
use crate::{geometry_utils, AttributeError, BufferAttribute, BufferGeometryData};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

type V = [f64; 3];
type U = [f64; 2];

/// Errors of [`unwrap_uvs`].
#[derive(Clone, Debug, PartialEq)]
pub enum UnwrapUVsError {
    Malformed(&'static str),
    Unsupported(&'static str),
    InvalidOption(&'static str),
    Limit,
    Attribute(AttributeError),
}
impl fmt::Display for UnwrapUVsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(m) => write!(f, "unwrapUVs: malformed geometry: {m}"),
            Self::Unsupported(m) => write!(f, "unwrapUVs: unsupported: {m}"),
            Self::InvalidOption(m) => write!(f, "unwrapUVs: invalid option: {m}"),
            Self::Limit => write!(f, "unwrapUVs: size limit exceeded"),
            Self::Attribute(e) => write!(f, "unwrapUVs: {e}"),
        }
    }
}
impl std::error::Error for UnwrapUVsError {}
impl From<AttributeError> for UnwrapUVsError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// `options.mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnwrapMode {
    #[default]
    Lightmap,
    /// `'normal'`: tries LSCM.
    Normal,
}

/// `options` of `unwrapUVs`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnwrapUVsOptions {
    /// Output attribute: `uv`, `uv1`, `uv2`, `uv3` (JS default `'uv1'`).
    pub attribute: String,
    pub mode: UnwrapMode,
    /// Square atlas size in pixels (JS default 1024).
    pub resolution: f64,
    /// Gutter in pixels (JS default 4).
    pub padding: f64,
    /// Common world density; zero fits the atlas (JS default 0).
    pub texels_per_unit: f64,
    /// Cut discontinuities in existing `uv`; `None` = `mode == Normal`.
    pub respect_uv_seams: Option<bool>,
    /// Preserve valid authored UV charts before trying LSCM (JS default false).
    pub use_input_uvs: bool,
}
impl Default for UnwrapUVsOptions {
    fn default() -> Self {
        Self {
            attribute: "uv1".into(),
            mode: UnwrapMode::Lightmap,
            resolution: 1024.0,
            padding: 4.0,
            texels_per_unit: 0.0,
            respect_uv_seams: None,
            use_input_uvs: false,
        }
    }
}

/// Which three.js mesh class a record stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnwrapMeshKind {
    #[default]
    Mesh,
    /// Not supported here (bone transforms not ported).
    SkinnedMesh,
    /// Skipped with a warning, as in JS.
    InstancedMesh,
    /// Skipped with a warning, as in JS.
    BatchedMesh,
}

/// A mesh visited by `root.traverse` (only `isMesh` objects are listed).
#[derive(Clone, Debug, PartialEq)]
pub struct UnwrapMesh {
    pub name: String,
    pub geometry: BufferGeometryData,
    /// `matrixWorld`, column-major as three.js `elements`.
    pub matrix_world: [f64; 16],
    /// `morphTargetInfluences`; `None` when the mesh has none.
    pub morph_target_influences: Option<Vec<f64>>,
    pub kind: UnwrapMeshKind,
}
impl UnwrapMesh {
    pub fn new(geometry: BufferGeometryData) -> Self {
        Self {
            name: String::new(),
            geometry,
            matrix_world: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            morph_target_influences: None,
            kind: UnwrapMeshKind::Mesh,
        }
    }
}

/// `{ x, y, width, height }` of a chart in atlas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnwrapChartBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `{ mesh, sourceVertices, faceCharts }`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnwrapMeshMapping {
    /// Index of the mesh in the input slice.
    pub mesh: usize,
    pub source_vertices: Vec<u32>,
    pub face_charts: Vec<i32>,
}

/// `warnings` of the result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnwrapWarnings {
    pub excluded_faces: usize,
    pub tiny_faces: usize,
    pub single_triangle_charts: usize,
}

/// The JS result object.
#[derive(Clone, Debug, PartialEq)]
pub struct UnwrapUVsResult {
    pub attribute: String,
    pub resolution: f64,
    pub padding: f64,
    pub texels_per_unit: f64,
    pub charts: Vec<UnwrapChartBox>,
    pub meshes: Vec<UnwrapMeshMapping>,
    pub warnings: UnwrapWarnings,
}

/// `result` is `None` where the JS returns `null`; `messages` holds the
/// `console.warn` / `console.error` texts.
#[derive(Clone, Debug, PartialEq)]
pub struct UnwrapUVsOutput {
    pub result: Option<UnwrapUVsResult>,
    pub messages: Vec<String>,
}

#[derive(Clone, Debug)]
struct Settings {
    attribute: String,
    mode: UnwrapMode,
    resolution: f64,
    padding: f64,
    texels_per_unit: f64,
    use_input_uvs: bool,
    respect_uv_seams: bool,
    max_area_ratio: f64,
    max_stretch: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum VKey {
    Weld(usize),
    WeldUv(usize, u64, u64),
}

#[derive(Clone, Debug)]
struct Face {
    vertices: [usize; 3],
    welds: [usize; 3],
    normal: V,
    area: f64,
    ignored: bool,
    neighbors: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Record {
    mesh: usize,
    points: Vec<V>,
    faces: Vec<Face>,
    vertex_keys: Vec<VKey>,
    face_charts: Vec<i32>,
    /// `geometry.getAttribute('uv')` values (x, y), if present.
    input_uv: Option<Vec<U>>,
    source_vertices: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
struct ChartRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Clone, Debug)]
struct Chart {
    record: usize,
    faces: Vec<usize>,
    vertex_map: HashMap<VKey, usize>,
    uv: Vec<U>,
    world_area: f64,
    width: f64,
    height: f64,
    positions: Vec<V>,
    triangles: Vec<[usize; 3]>,
    rect: ChartRect,
    output_uv: Vec<U>,
    dropped: BTreeSet<usize>,
}

#[derive(Clone, Copy, Debug)]
struct Quality {
    area: f64,
    max_stretch: f64,
}

// ------------------------------------------------------------ JS helpers

fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
/// Identity of a JS number's string form (`-0` and `0` are `"0"`, NaN is `"NaN"`).
fn num_key(x: f64) -> u64 {
    if x == 0.0 {
        0
    } else if x.is_nan() {
        f64::NAN.to_bits()
    } else {
        x.to_bits()
    }
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
fn length(a: V) -> f64 {
    dot(a, a).sqrt()
}
/// `Vector3.normalize` (`length() || 1`).
fn normalize(a: V) -> V {
    let l = length(a);
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    a.map(|x| x / l)
}
fn distance_to_squared(a: V, b: V) -> f64 {
    let d = sub(a, b);
    dot(d, d)
}
/// `Vector3.applyMatrix4(m)`.
fn apply_matrix4(p: V, e: &[f64; 16]) -> V {
    let [x, y, z] = p;
    let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
    [
        (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
        (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
        (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
    ]
}
/// JS `ToInt32`.
fn to_int32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    (x.trunc().rem_euclid(4_294_967_296.0) as u64 as u32) as i32
}
/// `TypedArray.prototype.fill` index argument for a non-negative number.
fn fill_index(x: f64, len: usize) -> usize {
    if x.is_nan() {
        return 0;
    }
    let t = x.trunc();
    if t <= 0.0 {
        0
    } else if t >= len as f64 {
        len
    } else {
        t as usize
    }
}

fn cross2(a: U, b: U, c: U) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: U,
    max: U,
}
/// `getBounds(points)`: `Box2.expandByPoint` with `Math.min` / `Math.max`.
fn get_bounds<'a>(points: impl IntoIterator<Item = &'a U>) -> Bounds {
    let mut b = Bounds {
        min: [f64::INFINITY; 2],
        max: [f64::NEG_INFINITY; 2],
    };
    for p in points {
        b.min = [jmin(b.min[0], p[0]), jmin(b.min[1], p[1])];
        b.max = [jmax(b.max[0], p[0]), jmax(b.max[1], p[1])];
    }
    b
}

// ------------------------------------------------------------ readMesh

fn get_vertex_position(
    g: &BufferGeometryData,
    influences: Option<&[f64]>,
    index: usize,
) -> Result<V, UnwrapUVsError> {
    let position = g
        .get_attribute("position")
        .ok_or(UnwrapUVsError::Malformed("missing position"))?;
    let read = |a: &crate::AttributeData, i: usize| -> Result<V, AttributeError> {
        Ok([
            a.get_component(i, 0)?,
            a.get_component(i, 1)?,
            a.get_component(i, 2)?,
        ])
    };
    let mut target = read(position, index)?;
    if let (Some(morph_position), Some(influences)) =
        (g.morph_attributes.get("position"), influences)
    {
        let mut morph = [0.0; 3];
        for (i, morph_attribute) in morph_position.iter().enumerate() {
            let influence = influences.get(i).copied().unwrap_or(f64::NAN);
            if influence == 0.0 {
                continue;
            }
            let temp = read(morph_attribute, index)?;
            let temp = if g.morph_targets_relative {
                temp
            } else {
                sub(temp, target)
            };
            for k in 0..3 {
                morph[k] += temp[k] * influence;
            }
        }
        for k in 0..3 {
            target[k] += morph[k];
        }
    }
    Ok(target)
}

fn read_mesh(
    mesh_index: usize,
    mesh: &UnwrapMesh,
    settings: &Settings,
) -> Result<Record, UnwrapUVsError> {
    if mesh.kind == UnwrapMeshKind::SkinnedMesh {
        return Err(UnwrapUVsError::Unsupported("SkinnedMesh bone transforms"));
    }
    let geometry = &mesh.geometry;
    geometry.validate()?;
    let position = geometry
        .get_attribute("position")
        .ok_or(UnwrapUVsError::Malformed("missing position"))?;
    if position.item_size() < 3 {
        return Err(UnwrapUVsError::Malformed("position item size"));
    }
    let index = geometry.get_index();
    let count = index.map_or(position.count(), |ix| ix.len());
    let mut points = Vec::with_capacity(position.count());
    let mut welds = Vec::with_capacity(position.count());
    let mut unique: HashMap<[u64; 3], usize> = HashMap::new();
    let influences = mesh.morph_target_influences.as_deref();
    for i in 0..position.count() {
        // Exact positional welding only, for topology; output attributes keep original identity.
        let key = [
            num_key(position.get_component(i, 0)?),
            num_key(position.get_component(i, 1)?),
            num_key(position.get_component(i, 2)?),
        ];
        let next = unique.len();
        let id = *unique.entry(key).or_insert(next);
        welds.push(id);
        points.push(apply_matrix4(
            get_vertex_position(geometry, influences, i)?,
            &mesh.matrix_world,
        ));
    }

    if !count.is_multiple_of(3) {
        return Err(UnwrapUVsError::Malformed("draw count not a multiple of 3"));
    }
    let mut materials = vec![0i32; count / 3];
    for group in &geometry.groups {
        let len = materials.len();
        let start = fill_index(group.start as f64 / 3.0, len);
        let end = fill_index((group.start as f64 + group.count as f64) / 3.0, len);
        let value = to_int32(group.material_index as f64);
        if start < end {
            materials[start..end].fill(value);
        }
    }

    #[derive(Clone, Copy)]
    struct HalfEdge {
        f: usize,
        j: usize,
        a: usize,
        b: usize,
    }
    let mut faces: Vec<Face> = Vec::with_capacity(count / 3);
    let mut edge_index: HashMap<(usize, usize), usize> = HashMap::new();
    let mut edges: Vec<Vec<HalfEdge>> = Vec::new();
    for offset in (0..count).step_by(3) {
        let vertices: [usize; 3] = std::array::from_fn(|j| match index {
            Some(ix) => ix[offset + j] as usize,
            None => offset + j,
        });
        let normal = cross(
            sub(points[vertices[1]], points[vertices[0]]),
            sub(points[vertices[2]], points[vertices[0]]),
        );
        let area = length(normal) * 0.5;
        let longest = (0..3)
            .map(|j| distance_to_squared(points[vertices[j]], points[vertices[(j + 1) % 3]]))
            .fold(f64::NEG_INFINITY, jmax);
        // slivers beyond Float32 precision are excluded from the atlas
        let ignored = !(area > longest * 1e-6);
        let face = Face {
            vertices,
            welds: vertices.map(|v| welds[v]),
            normal: normalize(normal),
            area,
            ignored,
            neighbors: Vec::new(),
        };
        let f = faces.len();
        let face_welds = face.welds;
        faces.push(face);
        if ignored {
            continue;
        }
        for j in 0..3 {
            let a = face_welds[j];
            let b = face_welds[(j + 1) % 3];
            let key = if a < b { (a, b) } else { (b, a) };
            let slot = *edge_index.entry(key).or_insert_with(|| {
                edges.push(Vec::new());
                edges.len() - 1
            });
            edges[slot].push(HalfEdge { f, j, a, b });
        }
    }

    let uv = match geometry.get_attribute("uv") {
        Some(a) => {
            let mut values = Vec::with_capacity(a.count());
            for i in 0..a.count() {
                values.push([a.get_component(i, 0)?, a.get_component(i, 1)?]);
            }
            Some(values)
        }
        None => None,
    };
    let use_seams = settings.respect_uv_seams || settings.use_input_uvs;
    for edge in &edges {
        // Pair opposite half-edges by closest normal, so duplicated double-sided shells
        // (four faces per edge) join each side separately instead of becoming all seams.
        let mut pairs: Vec<(HalfEdge, HalfEdge)> = Vec::new();
        let mut used: HashSet<usize> = HashSet::new();
        for (xi, x) in edge.iter().enumerate() {
            let mut best: Option<usize> = None;
            let mut best_dot = f64::NEG_INFINITY;
            for (yi, y) in edge.iter().enumerate() {
                if used.contains(&xi)
                    || used.contains(&yi)
                    || y.a != x.b
                    || y.b != x.a
                    || materials[x.f] != materials[y.f]
                {
                    continue;
                }
                let d = dot(faces[x.f].normal, faces[y.f].normal);
                if d > best_dot {
                    best = Some(yi);
                    best_dot = d;
                }
            }
            if let Some(yi) = best {
                pairs.push((*x, edge[yi]));
                used.insert(xi);
                used.insert(yi);
            }
        }
        for (a, b) in pairs {
            if let (true, Some(uv)) = (use_seams, &uv) {
                let av = faces[a.f].vertices;
                let bv = faces[b.f].vertices;
                let equal = |p: usize, q: usize| uv[p][0] == uv[q][0] && uv[p][1] == uv[q][1];
                if !equal(av[a.j], bv[(b.j + 1) % 3]) || !equal(av[(a.j + 1) % 3], bv[b.j]) {
                    continue;
                }
            }
            faces[a.f].neighbors.push(b.f);
            faces[b.f].neighbors.push(a.f);
        }
    }

    // UV discontinuities can be cuts inside a connected chart (e.g. a slit
    // cylinder). Keep the two coincident seam endpoints distinct in the solver.
    let vertex_keys = welds
        .iter()
        .enumerate()
        .map(|(i, &weld)| match (&uv, use_seams) {
            (Some(uv), true) => VKey::WeldUv(weld, num_key(uv[i][0]), num_key(uv[i][1])),
            _ => VKey::Weld(weld),
        })
        .collect();
    let face_charts = vec![-1; faces.len()];
    Ok(Record {
        mesh: mesh_index,
        points,
        faces,
        vertex_keys,
        face_charts,
        input_uv: uv,
        source_vertices: Vec::new(),
    })
}

// ------------------------------------------------------------ charts

fn grow_charts(record: &Record, settings: &Settings) -> Vec<Vec<usize>> {
    let mut assigned = vec![false; record.faces.len()];
    let mut charts = Vec::new();
    // Lightmap charts use planar projection; keep the costlier LSCM charts smaller.
    let limit = if settings.mode == UnwrapMode::Lightmap {
        8192
    } else {
        2048
    };
    // Wider normal cones in normal mode give LSCM useful curved patches to solve.
    let cosine = if settings.use_input_uvs && record.input_uv.is_some() {
        -1.0
    } else if settings.mode == UnwrapMode::Normal {
        0.35
    } else {
        1.0 / settings.max_stretch
    };
    for seed in 0..assigned.len() {
        if assigned[seed] || record.faces[seed].ignored {
            continue;
        }
        let mut faces = vec![seed];
        let normal = record.faces[seed].normal;
        assigned[seed] = true;
        let mut i = 0;
        while i < faces.len() && faces.len() < limit {
            for &neighbor in &record.faces[faces[i]].neighbors {
                if assigned[neighbor] || dot(record.faces[neighbor].normal, normal) < cosine {
                    continue;
                }
                assigned[neighbor] = true;
                faces.push(neighbor);
                if faces.len() == limit {
                    break;
                }
            }
            i += 1;
        }
        charts.push(faces);
    }
    charts
}

fn parameterize(
    records: &mut [Record],
    r: usize,
    faces: Vec<usize>,
    settings: &Settings,
    charts: &mut Vec<Chart>,
) {
    let record = &records[r];
    let mut normal = [0.0; 3];
    for &f in &faces {
        let face = &record.faces[f];
        for k in 0..3 {
            normal[k] += face.normal[k] * face.area;
        }
    }
    let normal = normalize(normal);
    let axis = if normal[0].abs() < 0.8 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = normalize(cross(axis, normal));
    let v = cross(normal, u);
    let mut vertex_map: HashMap<VKey, usize> = HashMap::new();
    let mut positions: Vec<V> = Vec::new();
    let mut uv: Vec<U> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::with_capacity(faces.len());
    let use_input = if settings.use_input_uvs {
        record.input_uv.as_ref()
    } else {
        None
    };
    let origin = record.points[record.faces[faces[0]].vertices[0]];
    let mut world_area = 0.0;
    for &f in &faces {
        let face = &record.faces[f];
        world_area += face.area;
        let tri = face.vertices.map(|vertex| {
            let key = record.vertex_keys[vertex];
            *vertex_map.entry(key).or_insert_with(|| {
                let p = sub(record.points[vertex], origin);
                positions.push(p);
                uv.push(match use_input {
                    Some(input) => input[vertex],
                    None => [dot(p, u), dot(p, v)],
                });
                positions.len() - 1
            })
        });
        triangles.push(tri);
    }

    if use_input.is_some()
        && triangles
            .iter()
            .map(|t| cross2(uv[t[0]], uv[t[1]], uv[t[2]]))
            .sum::<f64>()
            < 0.0
    {
        for p in uv.iter_mut() {
            p[1] = -p[1];
        }
    }

    let mut candidate = uv;
    let initial_quality = check_chart(
        &positions,
        &triangles,
        &candidate,
        world_area,
        settings.max_stretch,
        settings.max_area_ratio,
    );
    let mut quality = initial_quality;
    if settings.mode == UnwrapMode::Normal
        && faces.len() > 1
        && !initial_quality.is_some_and(|q| use_input.is_some() || q.max_stretch < 1.000001)
    {
        if let Some(conformal) = solve_lscm(&positions, &triangles, &candidate) {
            if let Some(cq) = check_chart(
                &positions,
                &triangles,
                &conformal,
                world_area,
                settings.max_stretch,
                settings.max_area_ratio,
            ) {
                candidate = conformal;
                quality = Some(cq);
            }
        }
    }

    let Some(quality) = quality else {
        if use_input.is_some() && (settings.mode == UnwrapMode::Lightmap || faces.len() == 1) {
            // Reproject a rejected lightmap island before splitting its authored UVs
            // into one chart per triangle. Normal mode already tries LSCM above.
            let reprojection = Settings {
                use_input_uvs: false,
                ..settings.clone()
            };
            parameterize(records, r, faces, &reprojection, charts);
            return;
        }
        if faces.len() == 1 {
            records[r].faces[faces[0]].ignored = true;
            return;
        }
        split_faces(records, r, &faces, settings, charts);
        return;
    };

    let scale = (world_area / quality.area).sqrt();
    for p in candidate.iter_mut() {
        p[0] *= scale;
        p[1] *= scale;
    }
    // Principal-axis alignment reduces rectangle waste without reflection.
    align_chart(&mut candidate);
    let bounds = get_bounds(&candidate);
    for p in candidate.iter_mut() {
        p[0] -= bounds.min[0];
        p[1] -= bounds.min[1];
    }
    charts.push(Chart {
        record: r,
        faces,
        vertex_map,
        uv: candidate,
        world_area,
        width: bounds.max[0] - bounds.min[0],
        height: bounds.max[1] - bounds.min[1],
        positions,
        triangles,
        rect: ChartRect {
            x: f64::NAN,
            y: f64::NAN,
            w: f64::NAN,
            h: f64::NAN,
        },
        output_uv: Vec::new(),
        dropped: BTreeSet::new(),
    });
}

fn split_faces(
    records: &mut [Record],
    r: usize,
    faces: &[usize],
    settings: &Settings,
    charts: &mut Vec<Chart>,
) {
    let half = faces.len() / 2;
    for subset in [&faces[..half], &faces[half..]] {
        for component in connected_components(&records[r], subset) {
            parameterize(records, r, component, settings, charts);
        }
    }
}

fn connected_components(record: &Record, faces: &[usize]) -> Vec<Vec<usize>> {
    let mut remaining: HashSet<usize> = faces.iter().copied().collect();
    let mut components = Vec::new();
    for &seed in faces {
        if !remaining.remove(&seed) {
            continue;
        }
        let mut component = vec![seed];
        let mut i = 0;
        while i < component.len() {
            for &neighbor in &record.faces[component[i]].neighbors {
                if remaining.remove(&neighbor) {
                    component.push(neighbor);
                }
            }
            i += 1;
        }
        components.push(component);
    }
    components
}

fn check_chart(
    positions: &[V],
    triangles: &[[usize; 3]],
    uv: &[U],
    world_area: f64,
    max_stretch_limit: f64,
    max_area_ratio: f64,
) -> Option<Quality> {
    if uv.iter().any(|p| !(p[0] + p[1]).is_finite()) {
        return None;
    }
    let mut area = 0.0;
    let mut max_stretch: f64 = 1.0;
    let mut min_ratio = f64::INFINITY;
    let mut max_ratio: f64 = 0.0;
    for tri in triangles {
        let (len, x, y, cr) = triangle_frame(positions, tri);
        let (p, q, r) = (uv[tri[0]], uv[tri[1]], uv[tri[2]]);
        let determinant = cross2(p, q, r);
        if !(determinant > 0.0) {
            return None;
        }
        area += determinant * 0.5;
        let ux = (q[0] - p[0]) / len;
        let vx = (q[1] - p[1]) / len;
        let uy = (r[0] - p[0] - ux * x) / y;
        let vy = (r[1] - p[1] - vx * x) / y;
        let aa = ux * ux + vx * vx;
        let bb = uy * uy + vy * vy;
        let cc = ux * uy + vx * vy;
        let trace = aa + bb;
        let difference = aa - bb;
        let delta = (difference * difference + 4.0 * cc * cc).sqrt();
        // Use determinant for the small eigenvalue to avoid subtractive cancellation.
        let largest = (trace + delta) * 0.5;
        let jacobian_det = determinant / cr;
        let stretch = largest / jacobian_det;
        if !stretch.is_finite() || stretch > max_stretch_limit * (1.0 + 1e-8) {
            return None;
        }
        max_stretch = jmax(max_stretch, stretch);
        min_ratio = jmin(min_ratio, jacobian_det);
        max_ratio = jmax(max_ratio, jacobian_det);
    }
    let mean = area / world_area;
    if min_ratio / mean < 1.0 / max_area_ratio - 1e-8 || max_ratio / mean > max_area_ratio + 1e-8 {
        return None;
    }
    if has_overlap(uv, triangles) {
        return None;
    }
    Some(Quality { area, max_stretch })
}

fn has_overlap(uv: &[U], triangles: &[[usize; 3]]) -> bool {
    let bounds = get_bounds(uv);
    let extent = jmax(bounds.max[0] - bounds.min[0], bounds.max[1] - bounds.min[1]);
    let cell_size = extent / jmax(1.0, (triangles.len() as f64).sqrt());
    let epsilon = extent * 1e-10;
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, tri) in triangles.iter().enumerate() {
        let points = tri.map(|v| uv[v]);
        let b = get_bounds(&points);
        let mut seen: HashSet<usize> = HashSet::new();
        let x0 = ((b.min[0] - bounds.min[0]) / cell_size).floor();
        let x1 = ((b.max[0] - bounds.min[0]) / cell_size).floor();
        let y0 = ((b.min[1] - bounds.min[1]) / cell_size).floor();
        let y1 = ((b.max[1] - bounds.min[1]) / cell_size).floor();
        // Non-finite cell ranges make the JS loops run zero times (NaN) or
        // never end (infinity); neither arises after checkChart's tests.
        if !(x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) {
            continue;
        }
        let (x0, x1, y0, y1) = (x0 as i64, x1 as i64, y0 as i64, y1 as i64);
        for x in x0..=x1 {
            for y in y0..=y1 {
                let cell = cells.entry((x, y)).or_default();
                for &other in cell.iter() {
                    if !seen.insert(other) {
                        continue;
                    }
                    let b_points = triangles[other].map(|v| uv[v]);
                    if overlap_sat(&points, &b_points, epsilon) {
                        return true;
                    }
                }
                cell.push(i);
            }
        }
    }
    false
}

/// Strict interior intersection: shared edges and vertices are allowed.
fn overlap_sat(a: &[U; 3], b: &[U; 3], epsilon: f64) -> bool {
    for tri in [a, b] {
        for j in 0..3 {
            let p = tri[j];
            let q = tri[(j + 1) % 3];
            let nx = p[1] - q[1];
            let ny = q[0] - p[0];
            let (mut min_a, mut max_a, mut min_b, mut max_b) = (
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            );
            for k in 0..3 {
                let da = a[k][0] * nx + a[k][1] * ny;
                let db = b[k][0] * nx + b[k][1] * ny;
                min_a = jmin(min_a, da);
                max_a = jmax(max_a, da);
                min_b = jmin(min_b, db);
                max_b = jmax(max_b, db);
            }
            if jmin(max_a, max_b) - jmax(min_a, min_b) <= epsilon * (nx * nx + ny * ny).sqrt() {
                return false;
            }
        }
    }
    true
}

fn align_chart(uv: &mut [U]) {
    let (mut x, mut y, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in uv.iter() {
        x += p[0];
        y += p[1];
    }
    x /= uv.len() as f64;
    y /= uv.len() as f64;
    for p in uv.iter() {
        xx += (p[0] - x).powi(2);
        yy += (p[1] - y).powi(2);
        xy += (p[0] - x) * (p[1] - y);
    }
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    let (cosine, sine) = (angle.cos(), angle.sin());
    let rotated: Vec<U> = uv
        .iter()
        .map(|p| [cosine * p[0] + sine * p[1], -sine * p[0] + cosine * p[1]])
        .collect();
    let a = get_bounds(uv.iter());
    let b = get_bounds(&rotated);
    if (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]) < (a.max[0] - a.min[0]) * (a.max[1] - a.min[1])
    {
        uv.copy_from_slice(&rotated);
    }
}

// ------------------------------------------------------------ packing

#[derive(Clone, Copy, Debug)]
struct PackBox {
    chart: usize,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
}
impl PotpackItem for PackBox {
    fn w(&self) -> f64 {
        self.w
    }
    fn h(&self) -> f64 {
        self.h
    }
    fn set_position(&mut self, x: f64, y: f64) {
        self.x = x;
        self.y = y;
    }
}

fn pack(charts: &[Chart], settings: &Settings, density: f64) -> Option<Vec<PackBox>> {
    let border = settings.padding + 0.5;
    let mut boxes: Vec<PackBox> = charts
        .iter()
        .enumerate()
        .map(|(i, chart)| PackBox {
            chart: i,
            w: jmax(1.0, (chart.width * density + border * 2.0).ceil()),
            h: jmax(1.0, (chart.height * density + border * 2.0).ceil()),
            x: f64::NAN,
            y: f64::NAN,
        })
        .collect();
    let result = potpack(&mut boxes);
    if result.w > settings.resolution || result.h > settings.resolution {
        return pack_shelves(boxes, settings.resolution);
    }
    Some(boxes)
}

fn pack_charts(
    charts: &mut [Chart],
    settings: &Settings,
    messages: &mut Vec<String>,
) -> Option<f64> {
    if charts.is_empty() {
        return Some(0.0);
    }
    // Half a pixel beyond the requested gutter protects the texel-center boundary.
    let mut density = settings.texels_per_unit;
    let mut boxes = if density > 0.0 {
        pack(charts, settings, density)
    } else {
        None
    };
    if density > 0.0 && boxes.is_none() {
        messages.push("THREE.unwrapUVs(): Charts do not fit at the requested texelsPerUnit. Fitting the atlas instead.".into());
    }
    if boxes.is_none() {
        let area: f64 = charts.iter().map(|c| c.width * c.height).sum();
        let mut low = 0.0;
        let mut high = settings.resolution / area.sqrt();
        for _ in 0..24 {
            let middle = (low + high) * 0.5;
            match pack(charts, settings, middle) {
                Some(trial) => {
                    low = middle;
                    boxes = Some(trial);
                }
                None => high = middle,
            }
        }
        density = low;
        if boxes.is_none() {
            messages.push("THREE.unwrapUVs(): Charts do not fit the atlas. Increase the resolution, reduce the padding or partition the hierarchy.".into());
            return None;
        }
    }
    for b in boxes.iter().flatten() {
        charts[b.chart].rect = ChartRect {
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
        };
    }
    Some(density)
}

/// A fixed-width fallback avoids potpack's unconstrained container-width heuristic.
fn pack_shelves(mut boxes: Vec<PackBox>, resolution: f64) -> Option<Vec<PackBox>> {
    struct Shelf {
        x: f64,
        y: f64,
        h: f64,
    }
    let mut shelves: Vec<Shelf> = Vec::new();
    let mut height = 0.0;
    for b in boxes.iter_mut() {
        if b.w > resolution || b.h > resolution {
            return None;
        }
        let mut best: Option<usize> = None;
        for (s, shelf) in shelves.iter().enumerate() {
            if shelf.h >= b.h
                && shelf.x + b.w <= resolution
                && best.is_none_or(|bi| shelf.x > shelves[bi].x)
            {
                best = Some(s);
            }
        }
        let best = match best {
            Some(s) => s,
            None => {
                if height + b.h > resolution {
                    return None;
                }
                shelves.push(Shelf {
                    x: 0.0,
                    y: height,
                    h: b.h,
                });
                height += b.h;
                shelves.len() - 1
            }
        };
        b.x = shelves[best].x;
        b.y = shelves[best].y;
        shelves[best].x += b.w;
    }
    Some(boxes)
}

fn fround(x: f64) -> f64 {
    x as f32 as f64
}

fn validate_float32_chart(
    chart: &mut Chart,
    records: &[Record],
    settings: &Settings,
    density: f64,
) -> bool {
    let border = settings.padding + 0.5;
    let rect = chart.rect;
    chart.output_uv = chart
        .uv
        .iter()
        .map(|p| {
            [
                fround((rect.x + border + p[0] * density) / settings.resolution),
                fround((rect.y + border + p[1] * density) / settings.resolution),
            ]
        })
        .collect();
    // Validate the coordinates the GPU actually receives, not just the solver's
    // doubles. Slivers can collapse or reverse after atlas translation/rounding.
    let max_stretch = settings.max_stretch * (1.0 + 5e-4);
    let max_area_ratio = settings.max_area_ratio * (1.0 + 5e-4);
    // Drops are recomputed on every pass, so a repack at another density can restore them.
    chart.dropped = BTreeSet::new();
    if check_chart(
        &chart.positions,
        &chart.triangles,
        &chart.output_uv,
        chart.world_area,
        max_stretch,
        max_area_ratio,
    )
    .is_some()
    {
        return true;
    }
    // Drop failing single faces and subtexel faces; anything else needs a split.
    let mut triangles = Vec::new();
    let mut world_area = chart.world_area;
    for (i, triangle) in chart.triangles.iter().enumerate() {
        let face = &records[chart.record].faces[chart.faces[i]];
        if chart.triangles.len() == 1
            || face.area * density * density < 1.0
                && check_chart(
                    &chart.positions,
                    std::slice::from_ref(triangle),
                    &chart.output_uv,
                    face.area,
                    max_stretch,
                    max_area_ratio,
                )
                .is_none()
        {
            chart.dropped.insert(i);
            world_area -= face.area;
        } else {
            triangles.push(*triangle);
        }
    }
    triangles.is_empty()
        || check_chart(
            &chart.positions,
            &triangles,
            &chart.output_uv,
            world_area,
            max_stretch,
            max_area_ratio,
        )
        .is_some()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LookupKey {
    Chart(usize, usize),
    Fallback(usize, u64, u64),
}

fn rebuild_geometry(
    record: &mut Record,
    original: &BufferGeometryData,
    charts: &[Chart],
    settings: &Settings,
) -> Result<BufferGeometryData, UnwrapUVsError> {
    let mut lookup: HashMap<LookupKey, u32> = HashMap::new();
    let mut source: Vec<u32> = Vec::new();
    let mut values: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(record.faces.len() * 3);
    let chart_of = |f: usize| -> Option<&Chart> {
        usize::try_from(record.face_charts[f])
            .ok()
            .and_then(|i| charts.get(i))
    };
    let chart_uv = |chart: &Chart, vertex: usize| -> Result<U, UnwrapUVsError> {
        chart
            .vertex_map
            .get(&record.vertex_keys[vertex])
            .and_then(|&i| chart.output_uv.get(i))
            .copied()
            .ok_or(UnwrapUVsError::Malformed("chart vertex missing"))
    };

    // Excluded faces collapse onto a welded neighbor's UV so they sample adjacent lighting
    // rather than the gutter of whichever chart sits at (0, 0). Isolated ones keep (0, 0).
    let mut weld_uvs: HashMap<usize, U> = HashMap::new();
    for (f, face) in record.faces.iter().enumerate() {
        if let Some(chart) = chart_of(f) {
            for j in 0..3 {
                weld_uvs.insert(face.welds[j], chart_uv(chart, face.vertices[j])?);
            }
        }
    }

    for (f, face) in record.faces.iter().enumerate() {
        let chart_index = record.face_charts[f];
        let chart = chart_of(f);
        let fallback = match chart {
            Some(_) => [0.0, 0.0],
            None => face
                .welds
                .iter()
                .find_map(|w| weld_uvs.get(w).copied())
                .unwrap_or([0.0, 0.0]),
        };
        for j in 0..3 {
            let vertex = face.vertices[j];
            let key = match chart {
                Some(_) => LookupKey::Chart(vertex, chart_index as usize),
                None => LookupKey::Fallback(vertex, num_key(fallback[0]), num_key(fallback[1])),
            };
            let id = match lookup.get(&key) {
                Some(&id) => id,
                None => {
                    let id = u32::try_from(source.len()).map_err(|_| UnwrapUVsError::Limit)?;
                    lookup.insert(key, id);
                    source.push(u32::try_from(vertex).map_err(|_| UnwrapUVsError::Limit)?);
                    let p = match chart {
                        Some(c) => chart_uv(c, vertex)?,
                        None => fallback,
                    };
                    values.push(p[0] as f32);
                    values.push(p[1] as f32);
                    id
                }
            };
            indices.push(id);
        }
    }

    let mut geometry = BufferGeometryData::new();
    geometry.morph_targets_relative = original.morph_targets_relative;
    geometry.draw_range = original.draw_range;
    for group in &original.groups {
        geometry.add_group(group.start, group.count, group.material_index)?;
    }
    for (name, attribute) in &original.attributes {
        geometry.set_attribute(
            name.clone(),
            geometry_utils::remap_attribute(attribute, &source)?,
        )?;
    }
    for (name, list) in &original.morph_attributes {
        let remapped = list
            .iter()
            .map(|a| geometry_utils::remap_attribute(a, &source))
            .collect::<Result<Vec<_>, _>>()?;
        geometry.morph_attributes.insert(name.clone(), remapped);
    }
    geometry.set_index(Some(indices))?;
    geometry.set_attribute(
        settings.attribute.clone(),
        BufferAttribute::new(values, 2, false)?,
    )?;
    if settings.attribute == "uv" {
        geometry.delete_attribute("tangent");
    }
    record.source_vertices = source;
    Ok(geometry)
}

fn triangle_frame(positions: &[V], triangle: &[usize; 3]) -> (f64, f64, f64, f64) {
    let (a, b, c) = (
        positions[triangle[0]],
        positions[triangle[1]],
        positions[triangle[2]],
    );
    let ab = sub(b, a);
    let ac = sub(c, a);
    let len = length(ab);
    let cr = length(cross(ab, ac));
    (len, dot(ac, ab) / len, cr / len, cr)
}

/// Least squares conformal maps, solved with Jacobi-preconditioned conjugate gradients.
/// Two pinned vertices remove the similarity null modes. Returns `None` on failure.
fn solve_lscm(positions: &[V], triangles: &[[usize; 3]], initial: &[U]) -> Option<Vec<U>> {
    let (mut pin_a, mut pin_b, mut distance) = (0usize, 0usize, 0.0f64);
    for i in 1..initial.len() {
        if initial[i][0] < initial[pin_a][0] {
            pin_a = i;
        }
    }
    for i in 0..initial.len() {
        let d = (initial[i][0] - initial[pin_a][0]).powi(2)
            + (initial[i][1] - initial[pin_a][1]).powi(2);
        if d > distance {
            distance = d;
            pin_b = i;
        }
    }
    if distance == 0.0 {
        return None;
    }
    let n = positions.len() * 2;
    let mut fixed = vec![false; n];
    for pin in [pin_a, pin_b] {
        fixed[pin * 2] = true;
        fixed[pin * 2 + 1] = true;
    }
    struct Row {
        indices: [usize; 6],
        values: [f64; 6],
    }
    let mut rows: Vec<Row> = Vec::with_capacity(triangles.len() * 2);
    for tri in triangles {
        let (len, x, y, _) = triangle_frame(positions, tri);
        if !(y > 0.0 && len > 0.0) {
            return None;
        }
        let weight = (len * y * 0.5).sqrt();
        let gx = [-1.0 / len, 1.0 / len, 0.0];
        let gy = [(x - len) / (len * y), -x / (len * y), 1.0 / y];
        let indices = [
            tri[0] * 2,
            tri[0] * 2 + 1,
            tri[1] * 2,
            tri[1] * 2 + 1,
            tri[2] * 2,
            tri[2] * 2 + 1,
        ];
        let mut v1 = [0.0; 6];
        let mut v2 = [0.0; 6];
        for i in 0..3 {
            v1[2 * i] = gx[i] * weight;
            v1[2 * i + 1] = -gy[i] * weight;
            v2[2 * i] = gy[i] * weight;
            v2[2 * i + 1] = gx[i] * weight;
        }
        rows.push(Row {
            indices,
            values: v1,
        });
        rows.push(Row {
            indices,
            values: v2,
        });
    }
    let mut diagonal = vec![0.0f64; n];
    let mut rhs = vec![0.0f64; n];
    for row in &rows {
        let mut offset = 0.0;
        for j in 0..6 {
            let i = row.indices[j];
            if fixed[i] {
                offset += row.values[j] * initial[i >> 1][i % 2];
            }
        }
        for j in 0..6 {
            let i = row.indices[j];
            if !fixed[i] {
                diagonal[i] += row.values[j].powi(2);
                rhs[i] -= row.values[j] * offset;
            }
        }
    }
    let multiply = |input: &[f64], output: &mut [f64]| {
        output.fill(0.0);
        for row in &rows {
            let mut sum = 0.0;
            for j in 0..6 {
                if !fixed[row.indices[j]] {
                    sum += row.values[j] * input[row.indices[j]];
                }
            }
            for j in 0..6 {
                if !fixed[row.indices[j]] {
                    output[row.indices[j]] += row.values[j] * sum;
                }
            }
        }
    };
    let mut solution = vec![0.0f64; n];
    let mut residual = vec![0.0f64; n];
    let mut direction = vec![0.0f64; n];
    let mut product = vec![0.0f64; n];
    for i in 0..n {
        if !fixed[i] {
            solution[i] = initial[i >> 1][i % 2];
        }
    }
    multiply(&solution, &mut product);
    let mut rz = 0.0;
    for i in 0..n {
        residual[i] = rhs[i] - product[i];
        direction[i] = if diagonal[i] > 0.0 {
            residual[i] / diagonal[i]
        } else {
            0.0
        };
        rz += residual[i] * direction[i];
    }
    let tolerance = rz * 1e-12;
    let mut iteration = 0;
    while iteration < n.min(300) && rz > tolerance && rz > 1e-24 {
        multiply(&direction, &mut product);
        let mut denominator = 0.0;
        for i in 0..n {
            denominator += direction[i] * product[i];
        }
        if !(denominator > 0.0) {
            return None;
        }
        let alpha = rz / denominator;
        let mut next = 0.0;
        for i in 0..n {
            solution[i] += alpha * direction[i];
            residual[i] -= alpha * product[i];
            if diagonal[i] > 0.0 {
                next += residual[i].powi(2) / diagonal[i];
            }
        }
        let beta = next / rz;
        for i in 0..n {
            direction[i] = (if diagonal[i] > 0.0 {
                residual[i] / diagonal[i]
            } else {
                0.0
            }) + beta * direction[i];
        }
        rz = next;
        iteration += 1;
    }
    Some(
        initial
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if fixed[i * 2] {
                    *p
                } else {
                    [solution[i * 2], solution[i * 2 + 1]]
                }
            })
            .collect(),
    )
}

// ------------------------------------------------------------ entry

/// `unwrapUVs(root, options)` over mesh records in traversal order. On
/// success every unwrapped mesh gets its rebuilt geometry; when the JS would
/// return `null` (`result: None`) or on error, `meshes` is left unchanged.
#[doc(alias = "unwrapUVs")]
pub fn unwrap_uvs(
    meshes: &mut [UnwrapMesh],
    options: &UnwrapUVsOptions,
) -> Result<UnwrapUVsOutput, UnwrapUVsError> {
    if options.attribute.is_empty() {
        return Err(UnwrapUVsError::InvalidOption("attribute"));
    }
    if !options.resolution.is_finite() || options.resolution <= 0.0 {
        return Err(UnwrapUVsError::InvalidOption("resolution"));
    }
    if !options.padding.is_finite() || options.padding < 0.0 {
        return Err(UnwrapUVsError::InvalidOption("padding"));
    }
    if !options.texels_per_unit.is_finite() || options.texels_per_unit < 0.0 {
        return Err(UnwrapUVsError::InvalidOption("texelsPerUnit"));
    }
    let settings = Settings {
        attribute: options.attribute.clone(),
        mode: options.mode,
        resolution: options.resolution,
        padding: options.padding,
        texels_per_unit: options.texels_per_unit,
        use_input_uvs: options.use_input_uvs,
        respect_uv_seams: options
            .respect_uv_seams
            .unwrap_or(options.mode == UnwrapMode::Normal),
        max_area_ratio: 2.0,
        max_stretch: if options.mode == UnwrapMode::Normal {
            2.0
        } else {
            1.5
        },
    };
    let mut messages = Vec::new();

    let mut records = Vec::new();
    for (i, mesh) in meshes.iter().enumerate() {
        if matches!(
            mesh.kind,
            UnwrapMeshKind::InstancedMesh | UnwrapMeshKind::BatchedMesh
        ) {
            messages.push(format!("THREE.unwrapUVs(): InstancedMesh and BatchedMesh are not supported. Skipping mesh. {}", mesh.name));
            continue;
        }
        records.push(read_mesh(i, mesh, &settings)?);
    }

    let mut charts: Vec<Chart> = Vec::new();
    for r in 0..records.len() {
        for faces in grow_charts(&records[r], &settings) {
            parameterize(&mut records, r, faces, &settings, &mut charts);
        }
    }

    let density = loop {
        let Some(density) = pack_charts(&mut charts, &settings, &mut messages) else {
            return Ok(UnwrapUVsOutput {
                result: None,
                messages,
            });
        };
        let mut failed = Vec::new();
        for i in (0..charts.len()).rev() {
            if !validate_float32_chart(&mut charts[i], &records, &settings, density) {
                failed.push(charts.remove(i));
            }
        }
        if failed.is_empty() {
            break density;
        }
        // Float32 rounding broke these charts at this density; split them and repack.
        for chart in failed {
            split_faces(
                &mut records,
                chart.record,
                &chart.faces,
                &settings,
                &mut charts,
            );
        }
    };

    charts.retain(|c| c.dropped.len() != c.faces.len());
    for (i, chart) in charts.iter().enumerate() {
        let ci = i32::try_from(i).map_err(|_| UnwrapUVsError::Limit)?;
        for (t, &face) in chart.faces.iter().enumerate() {
            if !chart.dropped.contains(&t) {
                records[chart.record].face_charts[face] = ci;
            }
        }
    }

    let mut geometries = Vec::with_capacity(records.len());
    for record in records.iter_mut() {
        let g = rebuild_geometry(record, &meshes[record.mesh].geometry, &charts, &settings)?;
        geometries.push(g);
    }

    let mut tiny_faces = 0;
    let res2 = settings.resolution * settings.resolution;
    for chart in &charts {
        for (t, tri) in chart.triangles.iter().enumerate() {
            if !chart.dropped.contains(&t)
                && cross2(
                    chart.output_uv[tri[0]],
                    chart.output_uv[tri[1]],
                    chart.output_uv[tri[2]],
                )
                .abs()
                    * res2
                    / 2.0
                    < 0.01
            {
                tiny_faces += 1;
            }
        }
    }
    let excluded_faces = records
        .iter()
        .map(|r| r.face_charts.iter().filter(|&&c| c == -1).count())
        .sum();
    let single_triangle_charts = charts.iter().filter(|c| c.faces.len() == 1).count();

    for (record, geometry) in records.iter().zip(geometries) {
        meshes[record.mesh].geometry = geometry;
    }
    let result = UnwrapUVsResult {
        attribute: settings.attribute.clone(),
        resolution: settings.resolution,
        padding: settings.padding,
        texels_per_unit: density,
        charts: charts
            .iter()
            .map(|c| UnwrapChartBox {
                x: c.rect.x,
                y: c.rect.y,
                width: c.rect.w,
                height: c.rect.h,
            })
            .collect(),
        meshes: records
            .into_iter()
            .map(|r| UnwrapMeshMapping {
                mesh: r.mesh,
                source_vertices: r.source_vertices,
                face_charts: r.face_charts,
            })
            .collect(),
        warnings: UnwrapWarnings {
            excluded_faces,
            tiny_faces,
            single_triangle_charts,
        },
    };
    Ok(UnwrapUVsOutput {
        result: Some(result),
        messages,
    })
}
