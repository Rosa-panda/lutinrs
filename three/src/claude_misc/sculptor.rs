//! Port of r188 `examples/jsm/misc/Sculptor.js`, `SculptorMesh.js`,
//! `SculptorTools.js` and `SculptorUtils.js` (three.js
//! `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`, blob paths
//! `examples/jsm/misc/Sculptor*.js`): a CPU mesh-sculpting engine with adaptive
//! topology (edge split / collapse), a loose octree for picking, mirror symmetry
//! and nine brushes.
//!
//! ```text
//! Portions adapted from SculptGL by Stéphane Ginier.
//! Copyright (c) 2019 Stéphane GINIER
//! Licensed under the MIT License; see ./SculptGL.LICENSE.txt
//! (r188 examples/jsm/misc/SculptGL.LICENSE.txt).
//! ```
//!
//! Submodules: [`utils`] (SculptorUtils), [`mesh`] (SculptorMesh + OctreeCell),
//! [`tools`] (SculptorTools). This file ports the `Sculptor` class.
//!
//! # Inputs replacing the three.js objects
//! - The `Mesh` becomes an input [`BufferGeometryData`] (read once by
//!   `initFromGeometry`) plus [`Sculptor::matrix_world`] (`mesh.matrixWorld`,
//!   column-major like `Matrix4.elements`; the caller keeps it current, which
//!   replaces `mesh.updateWorldMatrix`).
//! - The `Camera` becomes a [`SculptorCamera`] record (world matrix, projection,
//!   their inverses, `reversedDepth`, `coordinateSystem`), used only by the
//!   pointer path for `Vector3.project/unproject`.
//! - The DOM element becomes a [`ClientRect`] given to [`Sculptor::connect`]
//!   (and refreshed with [`Sculptor::set_rect`], replacing the
//!   `getBoundingClientRect()` re-read on each event). Pointer events are fed
//!   explicitly with [`Sculptor::pointer_down`] / [`Sculptor::pointer_move`] /
//!   [`Sculptor::pointer_up`] ([`PointerEvent`] records). Pointer capture is not
//!   modelled.
//! - `EventDispatcher` `start`/`change`/`end` events are queued as
//!   [`SculptorEvent`] and drained with [`Sculptor::take_events`] (listeners can
//!   no longer run synchronously inside `beginStroke`).
//! - `strokeFromRay(ray, worldRadius)` / `pickFromRay` take a world-space ray
//!   `origin` and `direction` and a world radius.
//! - `mesh.geometry` (position/normal/index attributes with spare capacity,
//!   draw range, bounding box/sphere, attribute `version` and `updateRanges`) is
//!   mirrored by [`SculptorGeometry`]; [`SculptorGeometry::to_buffer_geometry`]
//!   yields a crate [`BufferGeometryData`]. [`Sculptor::get_geometry`] ports
//!   `getGeometry()` (compact copy).
//!
//! # Not ported
//! - `Mesh`/`Camera` type checks (`isMesh`, `isSkinnedMesh`, multi-material,
//!   `isCamera`), DOM listener registration, `setPointerCapture` /
//!   `releasePointerCapture`, `geometry.dispose()` of replaced geometries, and
//!   geometry `name`/`userData` copying (the crate record has neither).
//!
//! # Deviations
//! - JS exceptions become [`SculptorError`] results. Methods that only threw on
//!   wrong JS argument types have no error path (the Rust types rule them out).
//! - The output attribute arrays are copies of the engine buffers (JS shares
//!   the typed arrays): each sync copies the whole capacity buffer, then
//!   records `updateRanges` exactly as r188. Index entries beyond the draw range
//!   are zeroed instead of holding stale values, so the record always validates.
//! - Attribute identity (`attribute.array.buffer === source.buffer`) is a
//!   reallocation generation counter kept by the mesh.
//! - `Matrix4.invert`, `Vector3.applyMatrix4`, `transformDirection`, `project`,
//!   `unproject`, `Box3` and `Sphere` helpers are hand-copied from three.js core
//!   in `f64` (the crate math types are `f32`).
//! - Rust-only limit: the engine refuses or stops growing meshes beyond
//!   `MAX_SCULPT_ELEMENTS` (8,388,608) faces or vertices.
//! - See the submodule docs for octree-arena, scratch-memory and edge-key notes.

pub mod mesh;
pub mod tools;
pub mod utils;

use crate::{BufferAttribute, BufferGeometryData, UpdateRange};
use mesh::SculptorMesh;
use std::fmt;
use tools::{
    area_center, area_normal, decimation_pass, get_front_vertices, subdivision_pass, tool_brush,
    tool_crease, tool_drag, tool_flatten, tool_inflate, tool_pinch, tool_scale, tool_smooth,
};
use utils::{hypot3, intersection_ray_triangle};

/// Rust-only bound on active faces or vertices (memory guard).
pub(crate) const MAX_SCULPT_ELEMENTS: usize = 1 << 23;
const MAX_FLOAT32: f64 = 3.402_823_466_385_288_6e38;
const MAX_UPDATE_RANGES: usize = 8;
const MAX_UPDATE_GAP_COMPONENTS: usize = 96;
const STAMP_SPACING_RATIO: f64 = 0.15;
const TOPOLOGY_HYSTERESIS2: f64 = 2.05 * 2.05;
const UNIFORM_SCALE_TOLERANCE: f64 = 1e-10;
const CLAY_OFFSET_RATIO: f64 = 0.1;

/// Errors replacing the r188 `TypeError` / `RangeError` / `Error` throws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SculptorError {
    /// Input geometry rejected by `initFromGeometry`.
    Malformed(&'static str),
    /// A `RangeError`/`Error` on a method argument or the mesh transform.
    InvalidArgument(&'static str),
    /// A tool that cannot be used on this path (drag/scale with a ray).
    Unsupported(&'static str),
    /// Pointer coordinates used before `connect()`.
    NotConnected,
    /// Size limit (Rust-only guard or crate attribute limit).
    Limit,
}
impl fmt::Display for SculptorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(m) | Self::InvalidArgument(m) | Self::Unsupported(m) => f.write_str(m),
            Self::NotConnected => {
                f.write_str("Sculptor: connect() must be called before using pointer coordinates.")
            }
            Self::Limit => f.write_str("Sculptor: mesh size limit exceeded"),
        }
    }
}
impl std::error::Error for SculptorError {}

/// The nine r188 tools (`'clay'|'brush'|...`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SculptorTool {
    Clay,
    Brush,
    Inflate,
    Smooth,
    Flatten,
    Pinch,
    Crease,
    Drag,
    Scale,
}
impl SculptorTool {
    pub const ALL: [Self; 9] = [
        Self::Clay,
        Self::Brush,
        Self::Inflate,
        Self::Smooth,
        Self::Flatten,
        Self::Pinch,
        Self::Crease,
        Self::Drag,
        Self::Scale,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Clay => "clay",
            Self::Brush => "brush",
            Self::Inflate => "inflate",
            Self::Smooth => "smooth",
            Self::Flatten => "flatten",
            Self::Pinch => "pinch",
            Self::Crease => "crease",
            Self::Drag => "drag",
            Self::Scale => "scale",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
    fn index(self) -> usize {
        self as usize
    }
    /// `TOOL_DEFAULTS[tool]`.
    pub fn defaults(self) -> ToolSettings {
        let (size, strength, negative) = match self {
            Self::Clay => (50.0, 0.5, false),
            Self::Brush => (50.0, 0.5, false),
            Self::Inflate => (50.0, 0.3, false),
            Self::Smooth => (50.0, 0.75, false),
            Self::Flatten => (50.0, 0.75, true),
            Self::Pinch => (50.0, 0.75, false),
            Self::Crease => (25.0, 0.75, true),
            Self::Drag => (150.0, 0.5, false),
            Self::Scale => (50.0, 0.5, false),
        };
        ToolSettings {
            size,
            strength,
            negative,
        }
    }
}

/// Per-tool `{ size, strength, negative }` settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolSettings {
    pub size: f64,
    pub strength: f64,
    pub negative: bool,
}

/// `mirrorAxis`: `'none'|'x'|'y'|'z'` (mesh-local mirror plane normal).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MirrorAxis {
    #[default]
    None,
    X,
    Y,
    Z,
}
impl MirrorAxis {
    fn index(self) -> Option<usize> {
        match self {
            Self::None => None,
            Self::X => Some(0),
            Self::Y => Some(1),
            Self::Z => Some(2),
        }
    }
}

/// `camera.coordinateSystem`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoordinateSystem {
    #[default]
    WebGL,
    WebGPU,
}

/// Camera data the pointer path reads (mirrors the r188 `Camera` fields used).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SculptorCamera {
    pub matrix_world: [f64; 16],
    pub matrix_world_inverse: [f64; 16],
    pub projection_matrix: [f64; 16],
    pub projection_matrix_inverse: [f64; 16],
    pub reversed_depth: bool,
    pub coordinate_system: CoordinateSystem,
}
impl SculptorCamera {
    /// Computes both inverses with the three.js `Matrix4.invert` formula.
    pub fn new(
        matrix_world: [f64; 16],
        projection_matrix: [f64; 16],
        reversed_depth: bool,
        coordinate_system: CoordinateSystem,
    ) -> Self {
        Self {
            matrix_world,
            matrix_world_inverse: mat4_invert(&matrix_world),
            projection_matrix,
            projection_matrix_inverse: mat4_invert(&projection_matrix),
            reversed_depth,
            coordinate_system,
        }
    }
}
impl Default for SculptorCamera {
    fn default() -> Self {
        Self::new(IDENTITY, IDENTITY, false, CoordinateSystem::WebGL)
    }
}

/// `domElement.getBoundingClientRect()` in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClientRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// The fields of a DOM `PointerEvent` the handlers read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub pointer_id: i64,
    pub client_x: f64,
    pub client_y: f64,
    pub button: i32,
    pub is_primary: bool,
}

/// Dispatched `start` / `change` / `end` events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SculptorEvent {
    Start,
    Change,
    End,
}

/// Mirrors a `BufferAttribute` of `mesh.geometry`: full-capacity array,
/// `version`, and `updateRanges` (in components).
#[derive(Clone, Debug, PartialEq)]
pub struct SculptorAttribute<T> {
    pub array: Vec<T>,
    pub item_size: usize,
    pub version: u64,
    pub update_ranges: Vec<UpdateRange>,
    source_generation: u64,
}

/// `Box3` (f64), hand-copied from three.js core.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SculptorBox3 {
    pub min: [f64; 3],
    pub max: [f64; 3],
}
impl SculptorBox3 {
    pub fn empty() -> Self {
        Self {
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        }
    }
    pub fn is_empty(&self) -> bool {
        self.max[0] < self.min[0] || self.max[1] < self.min[1] || self.max[2] < self.min[2]
    }
    pub fn expand_by_point(&mut self, p: &[f64; 3]) {
        for k in 0..3 {
            self.min[k] = js_min(self.min[k], p[k]);
            self.max[k] = js_max(self.max[k], p[k]);
        }
    }
    pub fn get_center(&self) -> [f64; 3] {
        if self.is_empty() {
            [0.0; 3]
        } else {
            [
                (self.min[0] + self.max[0]) * 0.5,
                (self.min[1] + self.max[1]) * 0.5,
                (self.min[2] + self.max[2]) * 0.5,
            ]
        }
    }
}
/// `Sphere` (f64).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SculptorSphere {
    pub center: [f64; 3],
    pub radius: f64,
}
impl Default for SculptorSphere {
    fn default() -> Self {
        Self {
            center: [0.0; 3],
            radius: -1.0,
        }
    }
}

/// Mirrors `mesh.geometry` as maintained by r188 `_syncGeometry`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SculptorGeometry {
    pub position: Option<SculptorAttribute<f32>>,
    pub normal: Option<SculptorAttribute<f32>>,
    pub index: Option<SculptorAttribute<u32>>,
    /// `drawRange` `(start, count)` in index elements.
    pub draw_range: (usize, usize),
    pub bounding_box: Option<SculptorBox3>,
    pub bounding_sphere: Option<SculptorSphere>,
}
impl SculptorGeometry {
    /// Crate geometry with the full-capacity attributes, index and draw range.
    pub fn to_buffer_geometry(&self) -> Result<BufferGeometryData, SculptorError> {
        let mut g = BufferGeometryData::new();
        let lim = |_| SculptorError::Limit;
        if let Some(p) = &self.position {
            g.set_attribute(
                "position",
                BufferAttribute::new(p.array.clone(), 3, false).map_err(lim)?,
            )
            .map_err(lim)?;
        }
        if let Some(n) = &self.normal {
            g.set_attribute(
                "normal",
                BufferAttribute::new(n.array.clone(), 3, false).map_err(lim)?,
            )
            .map_err(lim)?;
        }
        if let Some(i) = &self.index {
            g.set_index(Some(i.array.clone())).map_err(lim)?;
        }
        g.set_draw_range(self.draw_range.0, Some(self.draw_range.1))
            .map_err(lim)?;
        Ok(g)
    }
}

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Matrix4.invert` (three.js core, zero matrix when singular).
fn mat4_invert(te: &[f64; 16]) -> [f64; 16] {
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

/// `Vector3.applyMatrix4` (with perspective divide).
fn apply_matrix4(p: &[f64; 3], e: &[f64; 16]) -> [f64; 3] {
    let (x, y, z) = (p[0], p[1], p[2]);
    let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
    [
        (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
        (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
        (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
    ]
}

/// `Vector3.transformDirection` (upper 3x3, then `normalize()`).
fn transform_direction(v: &[f64; 3], e: &[f64; 16]) -> [f64; 3] {
    let (x, y, z) = (v[0], v[1], v[2]);
    let r = [
        e[0] * x + e[4] * y + e[8] * z,
        e[1] * x + e[5] * y + e[9] * z,
        e[2] * x + e[6] * y + e[10] * z,
    ];
    let len = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
    let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
    [r[0] / len, r[1] / len, r[2] / len]
}

fn distance_to_squared(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    utils::sqr_dist(a, b)
}

fn validate_unit_interval(name: &'static str, value: f64) -> Result<f64, SculptorError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(SculptorError::InvalidArgument(name));
    }
    Ok(value)
}

fn validate_positive(value: f64) -> Result<f64, SculptorError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(SculptorError::InvalidArgument(
            "Sculptor: worldRadius must be a finite number greater than 0.",
        ));
    }
    Ok(value)
}

fn validate_size(value: f64) -> Result<f64, SculptorError> {
    if !value.is_finite() || !(5.0..=500.0).contains(&value) {
        return Err(SculptorError::InvalidArgument(
            "Sculptor: size must be a finite number between 5 and 500 pixels.",
        ));
    }
    Ok(value)
}

fn validate_ray_tool(tool: SculptorTool) -> Result<(), SculptorError> {
    match tool {
        SculptorTool::Drag => Err(SculptorError::Unsupported("Sculptor: The drag tool requires pointer movement and cannot be used with strokeFromRay().")),
        SculptorTool::Scale => Err(SculptorError::Unsupported("Sculptor: The scale tool requires pointer movement and cannot be used with strokeFromRay().")),
        _ => Ok(()),
    }
}

fn attribute_matches<T>(
    attribute: &Option<SculptorAttribute<T>>,
    generation: u64,
    len: usize,
) -> bool {
    attribute
        .as_ref()
        .is_some_and(|a| a.source_generation == generation && a.array.len() == len)
}

fn create_versioned_attribute<T: Clone>(
    source: &[T],
    item_size: usize,
    previous: Option<&SculptorAttribute<T>>,
    generation: u64,
) -> SculptorAttribute<T> {
    // Static usage keeps uploads version-driven in both renderers.
    SculptorAttribute {
        array: source.to_vec(),
        item_size,
        version: previous.map_or(0, |p| p.version + 1),
        update_ranges: Vec::new(),
        source_generation: generation,
    }
}

fn index_snapshot(triangles: &[u32], index_length: usize) -> Vec<u32> {
    let mut v = triangles.to_vec();
    if index_length < v.len() {
        v[index_length..].fill(0);
    }
    v
}

/// `addVertexUpdateRanges`: appends the dirty-vertex spans, merges spans closer
/// than `MAX_UPDATE_GAP_COMPONENTS` and keeps at most `MAX_UPDATE_RANGES`.
fn add_vertex_update_ranges(ranges: &mut Vec<UpdateRange>, vertices: &[u32]) {
    let Some(&first) = vertices.first() else {
        return;
    };
    let mut start = first as usize;
    let mut previous = start;
    for &v in &vertices[1..] {
        let current = v as usize;
        if current == previous {
            continue;
        }
        if current != previous + 1 {
            ranges.push(UpdateRange {
                start: start * 3,
                count: (previous - start + 1) * 3,
            });
            start = current;
        }
        previous = current;
    }
    ranges.push(UpdateRange {
        start: start * 3,
        count: (previous - start + 1) * 3,
    });

    ranges.sort_by_key(|r| r.start);
    let mut write_index = 0;
    // Merge nearby spans with pending ranges to limit upload calls.
    for i in 1..ranges.len() {
        let range = ranges[i];
        let previous_end = ranges[write_index].start + ranges[write_index].count;
        if range.start as i64 - previous_end as i64 <= MAX_UPDATE_GAP_COMPONENTS as i64 {
            ranges[write_index].count =
                previous_end.max(range.start + range.count) - ranges[write_index].start;
        } else {
            write_index += 1;
            ranges[write_index] = range;
        }
    }
    ranges.truncate(write_index + 1);
    if ranges.len() <= MAX_UPDATE_RANGES {
        return;
    }

    // Preserve the largest gaps when limiting the number of upload ranges.
    let gap = |r: &[UpdateRange], i: usize| {
        r[i].start as i64 - r[i - 1].start as i64 - r[i - 1].count as i64
    };
    let mut split_indices: Vec<usize> = (1..ranges.len()).collect();
    split_indices.sort_by_key(|&a| std::cmp::Reverse(gap(ranges, a)));
    split_indices.truncate(MAX_UPDATE_RANGES - 1);
    split_indices.sort_unstable();

    write_index = 0;
    let mut split_index = 0;
    for i in 1..ranges.len() {
        let range = ranges[i];
        if split_indices.get(split_index) == Some(&i) {
            write_index += 1;
            ranges[write_index] = range;
            split_index += 1;
        } else {
            let p = &mut ranges[write_index];
            p.count = (p.start + p.count).max(range.start + range.count) - p.start;
        }
    }
    ranges.truncate(write_index + 1);
}

/// `compactDirtyVertices`: sorts, dedups and drops indices `>= vertex_count`.
fn compact_dirty_vertices(vertices: &mut Vec<u32>, vertex_count: usize) -> bool {
    vertices.sort_unstable();
    let mut write_index = 0;
    let mut previous: Option<u32> = None;
    for i in 0..vertices.len() {
        let vertex = vertices[i];
        // Exclude vertices removed by later stamps in the same pointer event.
        if vertex as usize >= vertex_count {
            break;
        }
        if previous == Some(vertex) {
            continue;
        }
        vertices[write_index] = vertex;
        write_index += 1;
        previous = Some(vertex);
    }
    vertices.truncate(write_index);
    write_index > 0
}

/// Sculpts triangle meshes with adaptive topology (r188 `Sculptor`).
///
/// Build with [`Sculptor::new`]; sculpt with [`Sculptor::stroke_from_ray`] +
/// [`Sculptor::end_stroke`], or connect a [`ClientRect`] and feed pointer
/// events. Read the result from [`Sculptor::geometry`] or
/// [`Sculptor::get_geometry`].
#[derive(Clone, Debug)]
pub struct Sculptor {
    tool_settings: [ToolSettings; 9],
    tool: SculptorTool,
    size: f64,
    strength: f64,
    negative: bool,
    detail: f64,
    /// `mesh.matrixWorld` (column-major).
    pub matrix_world: [f64; 16],
    /// The camera used for pointer picking.
    pub camera: SculptorCamera,
    dom_element: Option<ClientRect>,
    /// Whether pointer input is enabled. Does not affect programmatic strokes.
    pub enabled: bool,
    /// Mesh-local mirror axis; drag and scale are not mirrored.
    pub mirror_axis: MirrorAxis,
    sculpt_mesh: SculptorMesh,
    sculpting: bool,
    active_pointer_id: Option<i64>,
    last_pointer_x: f64,
    last_pointer_y: f64,
    hit_face: i64,
    ray_origin: [f64; 3],
    ray_direction: [f64; 3],
    hit_point: [f64; 3],
    hit_normal: [f64; 3],
    local_radius2: f64,
    world_radius2: f64,
    drag_direction: [f64; 3],
    last_topology_version: Option<u64>,
    dirty_vertices: Vec<u32>,
    geometry_synced: bool,
    bounds_dirty: bool,
    mat_inverse: [f64; 16],
    geometry: SculptorGeometry,
    events: Vec<SculptorEvent>,
}

impl Sculptor {
    /// `new Sculptor(mesh, camera)`: welds `geometry` (which is not modified)
    /// and builds the sculpt state.
    pub fn new(
        geometry: &BufferGeometryData,
        matrix_world: [f64; 16],
        camera: SculptorCamera,
    ) -> Result<Self, SculptorError> {
        let clay = SculptorTool::Clay.defaults();
        let mut tool_settings = [clay; 9];
        for t in SculptorTool::ALL {
            tool_settings[t.index()] = t.defaults();
        }
        let mut sculpt_mesh = SculptorMesh::new();
        sculpt_mesh.init_from_geometry(geometry)?;
        let mut s = Self {
            tool_settings,
            tool: SculptorTool::Clay,
            size: clay.size,
            strength: clay.strength,
            negative: clay.negative,
            detail: 0.75,
            matrix_world,
            camera,
            dom_element: None,
            enabled: true,
            mirror_axis: MirrorAxis::None,
            sculpt_mesh,
            sculpting: false,
            active_pointer_id: None,
            last_pointer_x: 0.0,
            last_pointer_y: 0.0,
            hit_face: -1,
            ray_origin: [0.0; 3],
            ray_direction: [0.0; 3],
            hit_point: [0.0; 3],
            hit_normal: [0.0; 3],
            local_radius2: 0.0,
            world_radius2: 0.0,
            drag_direction: [0.0; 3],
            last_topology_version: None,
            dirty_vertices: Vec::new(),
            geometry_synced: false,
            bounds_dirty: false,
            mat_inverse: IDENTITY,
            geometry: SculptorGeometry::default(),
            events: Vec::new(),
        };
        // `_prepareGeometry`: a fresh, empty geometry.
        s.geometry = SculptorGeometry::default();
        s.sync_geometry();
        s.compute_exact_bounds();
        Ok(s)
    }

    /// `connect(element)`: enables pointer coordinates relative to `rect`.
    pub fn connect(&mut self, rect: ClientRect) {
        if self.dom_element.is_some() {
            self.disconnect();
        }
        self.dom_element = Some(rect);
    }

    /// Replaces the cached `getBoundingClientRect()` (layout change).
    pub fn set_rect(&mut self, rect: ClientRect) {
        if self.dom_element.is_some() {
            self.dom_element = Some(rect);
        }
    }

    /// `disconnect()`: finishes the active stroke and drops pointer input.
    pub fn disconnect(&mut self) {
        self.end_stroke();
        if self.dom_element.is_none() {
            return;
        }
        self.dom_element = None;
        self.clear_hit();
    }

    /// `dispose()`.
    pub fn dispose(&mut self) {
        self.disconnect();
    }

    /// Drains the queued `start`/`change`/`end` events.
    pub fn take_events(&mut self) -> Vec<SculptorEvent> {
        std::mem::take(&mut self.events)
    }

    /// The live `mesh.geometry` mirror.
    pub fn geometry(&self) -> &SculptorGeometry {
        &self.geometry
    }

    /// Clears pending `updateRanges` (what a renderer does after uploading).
    pub fn clear_update_ranges(&mut self) {
        if let Some(a) = &mut self.geometry.position {
            a.update_ranges.clear();
        }
        if let Some(a) = &mut self.geometry.normal {
            a.update_ranges.clear();
        }
        if let Some(a) = &mut self.geometry.index {
            a.update_ranges.clear();
        }
    }

    /// The underlying engine state (read-only).
    pub fn sculpt_mesh(&self) -> &SculptorMesh {
        &self.sculpt_mesh
    }

    fn get_rect(&self) -> Result<ClientRect, SculptorError> {
        self.dom_element.ok_or(SculptorError::NotConnected)
    }

    fn unproject(&self, client_x: f64, client_y: f64, z: f64) -> Result<[f64; 3], SculptorError> {
        let rect = self.get_rect()?;
        let x = ((client_x - rect.left) / rect.width) * 2.0 - 1.0;
        let y = -((client_y - rect.top) / rect.height) * 2.0 + 1.0;
        let p = apply_matrix4(&[x, y, z], &self.camera.projection_matrix_inverse);
        Ok(apply_matrix4(&p, &self.camera.matrix_world))
    }

    fn project(&self, point: &[f64; 3]) -> Result<[f64; 3], SculptorError> {
        let mut t = apply_matrix4(
            &apply_matrix4(point, &self.camera.matrix_world_inverse),
            &self.camera.projection_matrix,
        );
        let rect = self.get_rect()?;
        t[0] = (t[0] * 0.5 + 0.5) * rect.width + rect.left;
        t[1] = (-t[1] * 0.5 + 0.5) * rect.height + rect.top;
        Ok(t)
    }

    fn update_pointer_ray(&mut self, client_x: f64, client_y: f64) -> Result<bool, SculptorError> {
        let camera = &self.camera;
        let near_depth = if camera.reversed_depth {
            1.0
        } else if camera.coordinate_system == CoordinateSystem::WebGPU {
            0.0
        } else {
            -1.0
        };
        let far_depth = if camera.reversed_depth { 0.0 } else { 1.0 };
        let direction_depth = near_depth + (far_depth - near_depth) * 0.1;
        let near_world = self.unproject(client_x, client_y, near_depth)?;
        let far_world = self.unproject(client_x, client_y, direction_depth)?;
        let near_local = apply_matrix4(&near_world, &self.mat_inverse);
        let far_local = apply_matrix4(&far_world, &self.mat_inverse);
        self.ray_origin = near_local;
        let mut d = [
            far_local[0] - near_local[0],
            far_local[1] - near_local[1],
            far_local[2] - near_local[2],
        ];
        self.ray_direction = d;
        let length = hypot3(d[0], d[1], d[2]);
        if length == 0.0 || !length.is_finite() {
            return Ok(false);
        }
        for c in &mut d {
            *c /= length;
        }
        self.ray_direction = d;
        Ok(true)
    }

    fn update_mesh_matrix(&mut self) -> Result<f64, SculptorError> {
        let e = &self.matrix_world;
        let sx2 = e[0] * e[0] + e[1] * e[1] + e[2] * e[2];
        let sy2 = e[4] * e[4] + e[5] * e[5] + e[6] * e[6];
        let sz2 = e[8] * e[8] + e[9] * e[9] + e[10] * e[10];
        let scale_max2 = js_max(js_max(sx2, sy2), sz2);
        let scale_min2 = js_min(js_min(sx2, sy2), sz2);
        let tolerance = scale_max2 * UNIFORM_SCALE_TOLERANCE;
        let dot_xy = e[0] * e[4] + e[1] * e[5] + e[2] * e[6];
        let dot_xz = e[0] * e[8] + e[1] * e[9] + e[2] * e[10];
        let dot_yz = e[4] * e[8] + e[5] * e[9] + e[6] * e[10];
        if !scale_min2.is_finite()
            || !scale_max2.is_finite()
            || !dot_xy.is_finite()
            || !dot_xz.is_finite()
            || !dot_yz.is_finite()
            || scale_min2 <= f64::EPSILON
            || scale_max2 - scale_min2 > tolerance
            || dot_xy.abs() > tolerance
            || dot_xz.abs() > tolerance
            || dot_yz.abs() > tolerance
        {
            return Err(SculptorError::InvalidArgument(
                "Sculptor: The mesh must have a non-zero uniform world scale without shear.",
            ));
        }
        self.mat_inverse = mat4_invert(&self.matrix_world);
        Ok((sx2 + sy2 + sz2) / 3.0)
    }

    fn update_picking_matrices(&mut self) -> Result<f64, SculptorError> {
        // `camera.updateWorldMatrix` is the caller's job (see `camera`).
        self.update_mesh_matrix()
    }

    fn clear_hit(&mut self) {
        self.hit_face = -1;
        self.local_radius2 = 0.0;
        self.world_radius2 = 0.0;
        self.hit_point = [0.0; 3];
        self.hit_normal = [0.0; 3];
    }

    fn pick_closest_face(&mut self, ray_origin: [f64; 3], ray_direction: [f64; 3]) -> bool {
        let candidate_faces = self.sculpt_mesh.intersect_ray(&ray_origin, &ray_direction);
        let vertices = &self.sculpt_mesh.vertices_xyz;
        let faces = &self.sculpt_mesh.faces_abcd;
        let mut distance = f64::INFINITY;
        self.hit_face = -1;
        let read = |o: usize| {
            [
                vertices[o] as f64,
                vertices[o + 1] as f64,
                vertices[o + 2] as f64,
            ]
        };
        let mut inter = [0.0; 3];
        for &face_index in &candidate_faces {
            let face_offset = face_index as usize * 4;
            let v1 = read(faces[face_offset] as usize * 3);
            let v2 = read(faces[face_offset + 1] as usize * 3);
            let v3 = read(faces[face_offset + 2] as usize * 3);
            let hit_distance = intersection_ray_triangle(
                &ray_origin,
                &ray_direction,
                &v1,
                &v2,
                &v3,
                Some(&mut inter),
            );
            if hit_distance >= 0.0 && hit_distance < distance {
                distance = hit_distance;
                self.hit_point = inter;
                self.hit_face = face_index as i64;
            }
        }
        self.hit_face != -1
    }

    fn intersection_ray_mesh(
        &mut self,
        client_x: f64,
        client_y: f64,
        scale2: Option<f64>,
    ) -> Result<bool, SculptorError> {
        let rect = self.get_rect()?;
        if !client_x.is_finite()
            || !client_y.is_finite()
            || !rect.width.is_finite()
            || !rect.height.is_finite()
            || rect.width <= 0.0
            || rect.height <= 0.0
        {
            self.clear_hit();
            return Ok(false);
        }
        let scale2 = match scale2 {
            Some(s) => s,
            None => self.update_picking_matrices()?,
        };
        if !self.update_pointer_ray(client_x, client_y)? {
            self.clear_hit();
            return Ok(false);
        }
        if !self.pick_closest_face(self.ray_origin, self.ray_direction) {
            self.clear_hit();
            return Ok(false);
        }
        self.update_radii(scale2)?;
        Ok(true)
    }

    fn update_radii(&mut self, scale2: f64) -> Result<(), SculptorError> {
        let world_point = apply_matrix4(&self.hit_point, &self.matrix_world);
        let screen_point = self.project(&world_point)?;
        let world_radius_point = self.unproject(
            screen_point[0] + self.size,
            screen_point[1],
            screen_point[2],
        )?;
        self.world_radius2 = distance_to_squared(&world_point, &world_radius_point);
        self.local_radius2 = self.world_radius2 / scale2;
        Ok(())
    }

    fn pick_vertices_in_sphere(&mut self, radius2: f64) -> Vec<u32> {
        let hit_point = self.hit_point;
        let faces_in_cells = self.sculpt_mesh.intersect_sphere(&hit_point, radius2, true);
        let vertices_in_cells = self.sculpt_mesh.get_vertices_from_faces(&faces_in_cells);
        let sculpt_flag = self.sculpt_mesh.next_sculpt_flag();
        let mesh = &mut self.sculpt_mesh;
        let mut picked = Vec::with_capacity(vertices_in_cells.len());
        let (ix, iy, iz) = (hit_point[0], hit_point[1], hit_point[2]);
        for &vertex_index in &vertices_in_cells {
            let offset = vertex_index as usize * 3;
            let v = &mesh.vertices_xyz;
            let dx = ix - v[offset] as f64;
            let dy = iy - v[offset + 1] as f64;
            let dz = iz - v[offset + 2] as f64;
            if dx * dx + dy * dy + dz * dz < radius2 {
                mesh.vert_sculpt_flags[vertex_index as usize] = sculpt_flag;
                picked.push(vertex_index);
            }
        }
        picked
    }

    fn compute_picked_normal(&mut self) -> bool {
        if self.hit_face < 0 {
            return false;
        }
        let m = &self.sculpt_mesh;
        let (faces, vertices, normals) = (&m.faces_abcd, &m.vertices_xyz, &m.normals_xyz);
        let face_offset = self.hit_face as usize * 4;
        let offset1 = faces[face_offset] as usize * 3;
        let offset2 = faces[face_offset + 1] as usize * 3;
        let offset3 = faces[face_offset + 2] as usize * 3;
        let hp = self.hit_point;
        let d = |o: usize| {
            hypot3(
                hp[0] - vertices[o] as f64,
                hp[1] - vertices[o + 1] as f64,
                hp[2] - vertices[o + 2] as f64,
            )
        };
        let (distance1, distance2, distance3) = (d(offset1), d(offset2), d(offset3));
        let n = |o: usize| {
            [
                normals[o] as f64,
                normals[o + 1] as f64,
                normals[o + 2] as f64,
            ]
        };
        let mut hit_normal = if distance1 == 0.0 || distance2 == 0.0 || distance3 == 0.0 {
            let offset = if distance1 == 0.0 {
                offset1
            } else if distance2 == 0.0 {
                offset2
            } else {
                offset3
            };
            n(offset)
        } else {
            let (weight1, weight2, weight3) = (1.0 / distance1, 1.0 / distance2, 1.0 / distance3);
            let inverse_sum = 1.0 / (weight1 + weight2 + weight3);
            let (n1, n2, n3) = (n(offset1), n(offset2), n(offset3));
            [
                (n1[0] * weight1 + n2[0] * weight2 + n3[0] * weight3) * inverse_sum,
                (n1[1] * weight1 + n2[1] * weight2 + n3[1] * weight3) * inverse_sum,
                (n1[2] * weight1 + n2[2] * weight2 + n3[2] * weight3) * inverse_sum,
            ]
        };
        let length = hypot3(hit_normal[0], hit_normal[1], hit_normal[2]);
        if length > 0.0 {
            for c in &mut hit_normal {
                *c /= length;
            }
        }
        self.hit_normal = hit_normal;
        true
    }

    fn dynamic_topology(&mut self, picked_vertices: Vec<u32>) -> Vec<u32> {
        let detail = self.detail;
        if detail == 0.0 {
            return picked_vertices;
        }
        let topology_version = self.sculpt_mesh.get_topology_version();
        let mesh = &mut self.sculpt_mesh;
        let seed = if picked_vertices.is_empty() {
            match u32::try_from(self.hit_face) {
                Ok(f) => mesh.get_vertices_from_faces(&[f]),
                Err(_) => Vec::new(),
            }
        } else {
            picked_vertices.clone()
        };

        let faces = mesh.get_faces_from_vertices(&seed);
        let radius2 = self.local_radius2;
        let hit_point = self.hit_point;
        // Keep edge targets non-zero at maximum detail.
        let edge_max2 = radius2 * (1.1 - detail) * 0.2;
        // Keep the collapse threshold below half the split length to avoid oscillation.
        let edge_min2 = edge_max2 / TOPOLOGY_HYSTERESIS2;

        let faces = subdivision_pass(mesh, faces, &hit_point, radius2, edge_max2);
        let faces = decimation_pass(mesh, &faces, &hit_point, radius2, edge_min2);

        // Rebuild topology caches only when connectivity changes.
        if mesh.get_topology_version() == topology_version {
            return picked_vertices;
        }

        let affected_vertices = mesh.get_vertices_from_faces(&faces);
        // Include faces adjacent to smoothed vertices to update their normals,
        // bounds and octree cells.
        let faces = mesh.get_faces_from_vertices(&affected_vertices);
        let affected_vertices = mesh.get_vertices_from_faces(&faces);
        let sculpt_flag = mesh.get_sculpt_flag();
        let result: Vec<u32> = affected_vertices
            .iter()
            .copied()
            .filter(|&v| mesh.vert_sculpt_flags[v as usize] == sculpt_flag)
            .collect();
        mesh.update_topology(Some(&faces), Some(&affected_vertices));
        mesh.update_geometry(Some(&faces), Some(&affected_vertices));
        self.mark_vertices_dirty(&affected_vertices);
        result
    }

    fn intersection_from_ray(
        &mut self,
        origin: [f64; 3],
        direction: [f64; 3],
        world_radius: f64,
    ) -> Result<bool, SculptorError> {
        validate_positive(world_radius)?;
        let direction_length_sq =
            direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2];
        if origin
            .iter()
            .chain(direction.iter())
            .any(|c| !c.is_finite())
            || !direction_length_sq.is_finite()
            || direction_length_sq == 0.0
        {
            return Err(SculptorError::InvalidArgument("Sculptor: origin and direction must contain finite values, and direction must be non-zero."));
        }
        let scale2 = self.update_mesh_matrix()?;
        let world_radius2 = world_radius * world_radius;
        let local_radius = world_radius / scale2.sqrt();
        let local_radius2 = local_radius * local_radius;
        if !world_radius2.is_finite()
            || !local_radius2.is_finite()
            || local_radius2 == 0.0
            || local_radius > MAX_FLOAT32
        {
            return Err(SculptorError::InvalidArgument(
                "Sculptor: worldRadius is too large or too small for the mesh scale.",
            ));
        }
        self.ray_origin = apply_matrix4(&origin, &self.mat_inverse);
        self.ray_direction = transform_direction(&direction, &self.mat_inverse);
        if !self.pick_closest_face(self.ray_origin, self.ray_direction) {
            self.clear_hit();
            return Ok(false);
        }
        self.world_radius2 = world_radius2;
        self.local_radius2 = local_radius2;
        Ok(true)
    }

    /// `strokeFromRay(ray, worldRadius)`: applies one stamp from a world-space
    /// ray, starting a stroke on a hit. Call [`Self::end_stroke`] after the last
    /// stamp. Returns `Ok(false)` during a pointer stroke; drag and scale are
    /// refused.
    pub fn stroke_from_ray(
        &mut self,
        origin: [f64; 3],
        direction: [f64; 3],
        world_radius: f64,
    ) -> Result<bool, SculptorError> {
        if self.active_pointer_id.is_some() {
            return Ok(false);
        }
        let tool = self.tool;
        validate_ray_tool(tool)?;
        if !self.pick_from_ray(origin, direction, world_radius)? {
            return Ok(false);
        }
        self.begin_stroke();
        if !self.sculpting {
            return Ok(false);
        }
        if self.tool != tool {
            validate_ray_tool(self.tool)?;
        }
        self.apply_stroke(0.0);
        self.apply_mirrored_stroke();
        self.sync_geometry();
        Ok(true)
    }

    /// `beginStroke()`: queues `start`. Does nothing while a stroke is active.
    pub fn begin_stroke(&mut self) -> &mut Self {
        if self.sculpting {
            return self;
        }
        self.sculpting = true;
        self.events.push(SculptorEvent::Start);
        self
    }

    /// `endStroke()`: balances the octree, refreshes exact bounds and queues
    /// `end`. Does nothing while idle.
    pub fn end_stroke(&mut self) -> &mut Self {
        if !self.sculpting {
            return self;
        }
        self.active_pointer_id = None;
        self.sculpting = false;
        self.sculpt_mesh.balance_octree();
        if self.bounds_dirty {
            self.compute_exact_bounds();
        }
        self.events.push(SculptorEvent::End);
        self
    }

    fn apply_stroke(&mut self, scale_delta: f64) {
        let tool = self.tool;
        let strength = self.strength;
        let deforms = strength != 0.0 || tool == SculptorTool::Drag || tool == SculptorTool::Scale;
        let remeshes = tool != SculptorTool::Smooth && self.detail != 0.0;
        if !deforms && !remeshes {
            return;
        }

        let radius2 = self.local_radius2;
        let mut picked_vertices = self.pick_vertices_in_sphere(radius2);
        if remeshes {
            picked_vertices = self.dynamic_topology(picked_vertices);
        }
        if !deforms || picked_vertices.is_empty() {
            return;
        }

        let hit_point = self.hit_point;
        let negative = self.negative;
        let mesh = &mut self.sculpt_mesh;
        match tool {
            SculptorTool::Clay | SculptorTool::Flatten => {
                let front_vertices =
                    get_front_vertices(mesh, &picked_vertices, &self.ray_direction);
                let Some(plane_normal) = area_normal(mesh, &front_vertices) else {
                    return;
                };
                let mut plane_point = area_center(mesh, &front_vertices);
                if tool == SculptorTool::Clay {
                    let offset =
                        radius2.sqrt() * CLAY_OFFSET_RATIO * if negative { -1.0 } else { 1.0 };
                    for k in 0..3 {
                        plane_point[k] += plane_normal[k] * offset;
                    }
                }
                tool_flatten(
                    mesh,
                    &picked_vertices,
                    &plane_normal,
                    &plane_point,
                    &hit_point,
                    radius2,
                    strength,
                    negative,
                );
            }
            SculptorTool::Brush => tool_brush(
                mesh,
                &picked_vertices,
                &self.hit_normal,
                &hit_point,
                radius2,
                strength,
                negative,
            ),
            SculptorTool::Inflate => tool_inflate(
                mesh,
                &picked_vertices,
                &hit_point,
                radius2,
                strength,
                negative,
            ),
            SculptorTool::Smooth => tool_smooth(mesh, &picked_vertices, strength),
            SculptorTool::Pinch => tool_pinch(
                mesh,
                &picked_vertices,
                &hit_point,
                radius2,
                strength,
                negative,
            ),
            SculptorTool::Crease => tool_crease(
                mesh,
                &picked_vertices,
                &self.hit_normal,
                &hit_point,
                radius2,
                strength,
                negative,
            ),
            SculptorTool::Drag => tool_drag(
                mesh,
                &picked_vertices,
                &hit_point,
                radius2,
                &self.drag_direction,
            ),
            SculptorTool::Scale => {
                tool_scale(mesh, &picked_vertices, &hit_point, radius2, scale_delta)
            }
        }

        let faces = mesh.get_faces_from_vertices(&picked_vertices);
        let affected_vertices = mesh.get_vertices_from_faces(&faces);
        mesh.update_geometry(Some(&faces), Some(&affected_vertices));
        self.mark_vertices_dirty(&affected_vertices);
    }

    fn apply_mirrored_stroke(&mut self) {
        let Some(axis) = self.mirror_axis.index() else {
            return;
        };
        if self.tool == SculptorTool::Drag || self.tool == SculptorTool::Scale {
            return;
        }
        self.ray_origin[axis] = -self.ray_origin[axis];
        self.ray_direction[axis] = -self.ray_direction[axis];
        if self.pick_closest_face(self.ray_origin, self.ray_direction) {
            self.compute_picked_normal();
            self.apply_stroke(0.0);
        }
        // Restore the pointer's own hit, which the cursor and the next stamp read.
        self.ray_origin[axis] = -self.ray_origin[axis];
        self.ray_direction[axis] = -self.ray_direction[axis];
        if self.pick_closest_face(self.ray_origin, self.ray_direction) {
            self.compute_picked_normal();
        }
    }

    fn make_stroke(
        &mut self,
        client_x: f64,
        client_y: f64,
        scale2: f64,
    ) -> Result<bool, SculptorError> {
        if !self.intersection_ray_mesh(client_x, client_y, Some(scale2))? {
            return Ok(false);
        }
        self.compute_picked_normal();
        self.apply_stroke(0.0);
        self.apply_mirrored_stroke();
        Ok(true)
    }

    fn sculpt_stroke(&mut self, client_x: f64, client_y: f64) -> Result<bool, SculptorError> {
        let dx = client_x - self.last_pointer_x;
        let dy = client_y - self.last_pointer_y;
        let distance = dx.hypot(dy);
        let min_spacing = STAMP_SPACING_RATIO * self.size;
        if distance <= min_spacing {
            return Ok(false);
        }
        let count = (distance / min_spacing).floor();
        let (step_x, step_y) = (dx / count, dy / count);
        let (mut x, mut y) = (self.last_pointer_x + step_x, self.last_pointer_y + step_y);
        let mut stamped = false;
        let mut pointer_sampled = false;
        let scale2 = self.update_picking_matrices()?;
        let n = count as u64;
        for i in 0..n {
            pointer_sampled = i == n - 1;
            if !self.make_stroke(x, y, scale2)? {
                break;
            }
            stamped = true;
            x += step_x;
            y += step_y;
        }
        self.last_pointer_x = client_x;
        self.last_pointer_y = client_y;
        if stamped {
            self.sync_geometry();
        }
        Ok(pointer_sampled)
    }

    fn update_drag_direction(
        &mut self,
        client_x: f64,
        client_y: f64,
        scale2: f64,
    ) -> Result<bool, SculptorError> {
        if !self.update_pointer_ray(client_x, client_y)? {
            return Ok(false);
        }
        let hp = self.hit_point;
        let (o, d) = (self.ray_origin, self.ray_direction);
        let (px, py, pz) = (hp[0] - o[0], hp[1] - o[1], hp[2] - o[2]);
        let denominator = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let projection = if denominator > 0.0 {
            (d[0] * px + d[1] * py + d[2] * pz) / denominator
        } else {
            0.0
        };
        let p = [
            o[0] + d[0] * projection,
            o[1] + d[1] * projection,
            o[2] + d[2] * projection,
        ];
        self.drag_direction = [p[0] - hp[0], p[1] - hp[1], p[2] - hp[2]];
        self.hit_point = p;
        self.update_radii(scale2)?;
        Ok(true)
    }

    fn sculpt_stroke_drag(&mut self, client_x: f64, client_y: f64) -> Result<bool, SculptorError> {
        let dx = client_x - self.last_pointer_x;
        let dy = client_y - self.last_pointer_y;
        let distance = dx.hypot(dy);
        if distance == 0.0 {
            return Ok(false);
        }
        let min_spacing = STAMP_SPACING_RATIO * self.size;
        let count = (distance / min_spacing).floor().max(1.0);
        let (step_x, step_y) = (dx / count, dy / count);
        let (mut x, mut y) = (self.last_pointer_x + step_x, self.last_pointer_y + step_y);
        let mut stamped = false;
        let scale2 = self.update_picking_matrices()?;
        for _ in 0..count as u64 {
            if !self.update_drag_direction(x, y, scale2)? {
                break;
            }
            self.compute_picked_normal();
            self.apply_stroke(0.0);
            stamped = true;
            x += step_x;
            y += step_y;
        }
        self.last_pointer_x = client_x;
        self.last_pointer_y = client_y;
        if stamped {
            self.sync_geometry();
        }
        Ok(stamped)
    }

    fn sculpt_stroke_scale(&mut self, client_x: f64, client_y: f64) -> bool {
        let scale_delta = client_x - self.last_pointer_x;
        self.last_pointer_x = client_x;
        self.last_pointer_y = client_y;
        if scale_delta == 0.0 {
            return false;
        }
        self.apply_stroke(scale_delta);
        self.sync_geometry();
        true
    }

    fn mark_vertices_dirty(&mut self, vertices: &[u32]) {
        if vertices.is_empty() {
            return;
        }
        self.bounds_dirty = true;
        let positions = &self.sculpt_mesh.vertices_xyz;
        let g = &mut self.geometry;
        let mut radius2 = g.bounding_sphere.map_or(0.0, |s| s.radius * s.radius);
        for &vertex_index in vertices {
            let offset = vertex_index as usize * 3;
            self.dirty_vertices.push(vertex_index);
            let p = [
                positions[offset] as f64,
                positions[offset + 1] as f64,
                positions[offset + 2] as f64,
            ];
            if let Some(b) = &mut g.bounding_box {
                b.expand_by_point(&p);
            }
            if let Some(s) = &g.bounding_sphere {
                radius2 = js_max(radius2, distance_to_squared(&s.center, &p));
            }
        }
        if let Some(s) = &mut g.bounding_sphere {
            s.radius = radius2.sqrt();
        }
    }

    fn sync_geometry(&mut self) {
        let m = &self.sculpt_mesh;
        let vertex_count = m.nb_vertices;
        let index_length = m.nb_faces * 3;
        let [gen_pos, gen_norm, gen_tri] = m.generations;
        let g = &mut self.geometry;
        let replace_position = !attribute_matches(&g.position, gen_pos, m.vertices_xyz.len());
        let replace_normal = !attribute_matches(&g.normal, gen_norm, m.render_normals_xyz.len());
        let replace_index = !attribute_matches(&g.index, gen_tri, m.triangles_abc.len());
        let replace_geometry =
            self.geometry_synced && (replace_position || replace_normal || replace_index);
        let mut has_dirty_vertices = !self.dirty_vertices.is_empty();
        if has_dirty_vertices && !replace_geometry {
            has_dirty_vertices = compact_dirty_vertices(&mut self.dirty_vertices, vertex_count);
        }

        // Uploaded buffers cannot resize: every attribute of a replacement
        // geometry is recreated below (bounds are kept, as r188 clones them).
        if replace_geometry || replace_position {
            g.position = Some(create_versioned_attribute(
                &m.vertices_xyz,
                3,
                g.position.as_ref(),
                gen_pos,
            ));
        } else if let Some(a) = &mut g.position {
            a.array.copy_from_slice(&m.vertices_xyz);
            if has_dirty_vertices {
                add_vertex_update_ranges(&mut a.update_ranges, &self.dirty_vertices);
                a.version += 1;
            }
        }

        if replace_geometry || replace_normal {
            g.normal = Some(create_versioned_attribute(
                &m.render_normals_xyz,
                3,
                g.normal.as_ref(),
                gen_norm,
            ));
        } else if let Some(a) = &mut g.normal {
            a.array.copy_from_slice(&m.render_normals_xyz);
            if has_dirty_vertices {
                add_vertex_update_ranges(&mut a.update_ranges, &self.dirty_vertices);
                a.version += 1;
            }
        }

        let topology_version = m.get_topology_version();
        let topology_changed = self.last_topology_version != Some(topology_version);
        let changed =
            self.geometry_synced && (replace_geometry || has_dirty_vertices || topology_changed);

        if replace_geometry || replace_index {
            let previous = g.index.as_ref();
            let mut attr = create_versioned_attribute::<u32>(&[], 1, previous, gen_tri);
            attr.array = index_snapshot(&m.triangles_abc, index_length);
            g.index = Some(attr);
        } else if topology_changed {
            if let Some(a) = &mut g.index {
                a.array = index_snapshot(&m.triangles_abc, index_length);
                a.update_ranges.clear();
                a.update_ranges.push(UpdateRange {
                    start: 0,
                    count: index_length,
                });
                a.version += 1;
            }
        }

        g.draw_range = (0, index_length);
        self.last_topology_version = Some(topology_version);
        self.dirty_vertices.clear();
        self.geometry_synced = true;
        if changed {
            self.events.push(SculptorEvent::Change);
        }
    }

    fn compute_exact_bounds(&mut self) {
        let positions = &self.sculpt_mesh.vertices_xyz;
        let length = self.sculpt_mesh.nb_vertices * 3;
        let g = &mut self.geometry;
        // `makeEmpty()` on the existing (or a new) box.
        let mut bx = SculptorBox3::empty();
        let mut sphere = g.bounding_sphere.unwrap_or_default();
        let read = |i: usize| {
            [
                positions[i] as f64,
                positions[i + 1] as f64,
                positions[i + 2] as f64,
            ]
        };
        // Spare capacity may contain deleted vertices; only bound the active prefix.
        for i in (0..length).step_by(3) {
            bx.expand_by_point(&read(i));
        }
        sphere.center = bx.get_center();
        let mut radius2 = 0.0;
        for i in (0..length).step_by(3) {
            radius2 = js_max(radius2, distance_to_squared(&sphere.center, &read(i)));
        }
        sphere.radius = radius2.sqrt();
        g.bounding_box = Some(bx);
        g.bounding_sphere = Some(sphere);
        self.bounds_dirty = false;
    }

    /// `getGeometry()`: compact copy of the active vertices (position, normal)
    /// and triangles.
    pub fn get_geometry(&self) -> Result<BufferGeometryData, SculptorError> {
        let m = &self.sculpt_mesh;
        let vertex_length = m.nb_vertices * 3;
        let lim = |_| SculptorError::Limit;
        let mut g = BufferGeometryData::new();
        g.set_attribute(
            "position",
            BufferAttribute::new(m.vertices_xyz[..vertex_length].to_vec(), 3, false)
                .map_err(lim)?,
        )
        .map_err(lim)?;
        g.set_attribute(
            "normal",
            BufferAttribute::new(m.render_normals_xyz[..vertex_length].to_vec(), 3, false)
                .map_err(lim)?,
        )
        .map_err(lim)?;
        g.set_index(Some(m.triangles_abc[..m.nb_faces * 3].to_vec()))
            .map_err(lim)?;
        Ok(g)
    }

    /// `_onPointerDown`.
    pub fn pointer_down(&mut self, event: &PointerEvent) -> Result<(), SculptorError> {
        if !self.enabled
            || event.button != 0
            || !event.is_primary
            || self.sculpting
            || self.dom_element.is_none()
        {
            return Ok(());
        }
        if !self.intersection_ray_mesh(event.client_x, event.client_y, None)? {
            return Ok(());
        }
        self.compute_picked_normal();
        self.active_pointer_id = Some(event.pointer_id);
        self.last_pointer_x = event.client_x;
        self.last_pointer_y = event.client_y;
        self.begin_stroke();
        Ok(())
    }

    /// `_onPointerMove`.
    pub fn pointer_move(&mut self, event: &PointerEvent) -> Result<(), SculptorError> {
        if !self.enabled
            || !self.sculpting
            || Some(event.pointer_id) != self.active_pointer_id
            || self.dom_element.is_none()
        {
            return Ok(());
        }
        match self.tool {
            SculptorTool::Drag => {
                self.sculpt_stroke_drag(event.client_x, event.client_y)?;
            }
            SculptorTool::Scale => {
                self.sculpt_stroke_scale(event.client_x, event.client_y);
            }
            _ => {
                let pointer_sampled = self.sculpt_stroke(event.client_x, event.client_y)?;
                // Update the cursor between stamps.
                if !pointer_sampled
                    && self.intersection_ray_mesh(event.client_x, event.client_y, None)?
                {
                    self.compute_picked_normal();
                }
            }
        }
        Ok(())
    }

    /// `_onPointerUp` (also `pointercancel` / `lostpointercapture`).
    pub fn pointer_up(&mut self, event: &PointerEvent) {
        if Some(event.pointer_id) == self.active_pointer_id {
            self.end_stroke();
        }
    }

    pub fn get_tool(&self) -> SculptorTool {
        self.tool
    }

    /// `setTool`: selects a tool and restores its size, strength and negative.
    pub fn set_tool(&mut self, value: SculptorTool) -> &mut Self {
        if value == self.tool {
            return self;
        }
        let settings = self.tool_settings[value.index()];
        self.tool = value;
        self.size = settings.size;
        self.strength = settings.strength;
        self.negative = settings.negative;
        self
    }

    /// `setTool(name)` with the r188 unknown-tool `RangeError`.
    pub fn set_tool_by_name(&mut self, value: &str) -> Result<&mut Self, SculptorError> {
        let tool = SculptorTool::from_name(value)
            .ok_or(SculptorError::InvalidArgument("Sculptor: Unknown tool."))?;
        Ok(self.set_tool(tool))
    }

    /// Pointer brush radius in CSS pixels.
    pub fn get_size(&self) -> f64 {
        self.size
    }
    pub fn set_size(&mut self, value: f64) -> Result<&mut Self, SculptorError> {
        let size = validate_size(value)?;
        self.size = size;
        self.tool_settings[self.tool.index()].size = size;
        Ok(self)
    }

    pub fn get_strength(&self) -> f64 {
        self.strength
    }
    /// `0` disables deformation, but not adaptive remeshing.
    pub fn set_strength(&mut self, value: f64) -> Result<&mut Self, SculptorError> {
        let strength = validate_unit_interval(
            "Sculptor: strength must be a finite number between 0 and 1.",
            value,
        )?;
        self.strength = strength;
        self.tool_settings[self.tool.index()].strength = strength;
        Ok(self)
    }

    pub fn get_negative(&self) -> bool {
        self.negative
    }
    pub fn set_negative(&mut self, value: bool) -> &mut Self {
        self.negative = value;
        self.tool_settings[self.tool.index()].negative = value;
        self
    }

    /// Adaptive-topology detail; `0` freezes topology.
    pub fn get_detail(&self) -> f64 {
        self.detail
    }
    pub fn set_detail(&mut self, value: f64) -> Result<&mut Self, SculptorError> {
        self.detail = validate_unit_interval(
            "Sculptor: detail must be a finite number between 0 and 1.",
            value,
        )?;
        Ok(self)
    }

    pub fn is_sculpting(&self) -> bool {
        self.sculpting
    }
    pub fn has_hit(&self) -> bool {
        self.hit_face >= 0
    }
    /// Local-space hit position (zero without a hit).
    pub fn get_hit_point(&self) -> [f64; 3] {
        self.hit_point
    }
    /// Local-space unit surface normal (zero without a hit).
    pub fn get_hit_normal(&self) -> [f64; 3] {
        self.hit_normal
    }
    /// Brush radius in world units, `0` without a hit.
    pub fn get_world_radius(&self) -> f64 {
        self.world_radius2.sqrt()
    }

    /// `pickFromRay(ray, worldRadius)`: updates the hit without sculpting.
    pub fn pick_from_ray(
        &mut self,
        origin: [f64; 3],
        direction: [f64; 3],
        world_radius: f64,
    ) -> Result<bool, SculptorError> {
        if !self.intersection_from_ray(origin, direction, world_radius)? {
            return Ok(false);
        }
        self.compute_picked_normal();
        Ok(true)
    }

    /// `pickFromPointer(clientX, clientY)`: needs [`Self::connect`].
    pub fn pick_from_pointer(
        &mut self,
        client_x: f64,
        client_y: f64,
    ) -> Result<bool, SculptorError> {
        if !self.intersection_ray_mesh(client_x, client_y, None)? {
            return Ok(false);
        }
        self.compute_picked_normal();
        Ok(true)
    }
}
