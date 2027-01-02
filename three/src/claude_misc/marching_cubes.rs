//! CPU port of r188 `MarchingCubes` (`examples/jsm/objects/MarchingCubes.js`, three.js commit
//! `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`, blob path `examples/jsm/objects/MarchingCubes.js`).
//!
//! r188 rewrote this addon: it is now an *indexed* mesher that packs the scalar field into
//! 32-cell bit words per row, walks two rolling z-slices, shares edge vertices between
//! neighbouring cells through per-slice edge caches and computes central-difference normals
//! through per-slice stamped normal caches. The old `lerp`/`VIntX`/`VIntY`/`VIntZ`/`compNorm`/
//! `polygonize`/`posnormtriv`/`begin`/`end` helpers no longer exist in r188; their r188
//! replacements are ported instead:
//!
//! Ported (same branches, same order of output, same float32 storage / float64 arithmetic):
//! - `constructor(resolution, material, enableUvs, enableColors, maxPolyCount)` → [`MarchingCubes::new`]
//!   (all fields, `Uint16Array`/`Uint32Array` index choice, bounding sphere `(0,0,0)`/`sqrt(3)`,
//!   draw range `(0, 0)`, `init()` before the `enableUvs`/`enableColors` setters, as in JS).
//! - `enableUvs` / `enableColors` getters and setters (lazy `uv`/`color`/palette allocation).
//! - `init(resolution)` (including the same-resolution `reset()` shortcut).
//! - `addBall` with `resolveBallColor` (Color / array / `Color.set` value / position fallback),
//!   quintic colour fade and palette weights; `addPlaneX/Y/Z` with `_computePlaneValues`.
//! - `setCell` / `getCell`, `blur(intensity)` (3 separable passes, rolling rows), `reset()`.
//! - `update()` with `_packSlice`/`packWord32`, the bit-parallel active-cell scan,
//!   `_polygonizeCell`, `_emitEdge`, `ensureNormal`, `_swapSlices`, stamp wrap-around,
//!   overflow handling, `setDrawRange(0, indexCount)` and `markAttributeUpdated` (recorded in
//!   [`MarchingCubesUpdateRanges`]).
//! - `edgeTable` / `triTable` verbatim in `marching_cubes/tables.rs` (re-exported here).
//!
//! Not ported:
//! - `Mesh` / `Object3D` inheritance (transform, rendering, `isMesh`), GPU upload, `DynamicDrawUsage`
//!   beyond setting [`crate::BufferUsage::Dynamic`] on generated attributes.
//! - The material: kept as an opaque placeholder ([`MarchingCubes::material`], `Option<String>`).
//! - `console.warn` on overflow: exposed as [`MarchingCubes::overflow`] instead.
//!
//! Known deviations from JS:
//! - `indexArray` is always stored as `Vec<u32>`; when JS would use a `Uint16Array`
//!   (`maxVertexCount < 65535`) stored values are truncated to 16 bits exactly like the typed
//!   array store ([`MarchingCubes::index_is_u16`]).
//! - The module-global `_color` / `_cellEdges` scratch values are kept per instance.
//! - `colors` for `addBall` is the [`BallColor`] enum; `Color.set(string)` goes through
//!   [`crate::Color::from_style`] and an unparsable string leaves the scratch colour unchanged
//!   (r188 `setStyle` warns and returns unchanged). `Color` channels are `f32` in this crate.
//! - `getCell`/`setCell` are bounds-checked (`Option` / ignored store, like out-of-range typed
//!   array access), with integer coordinates.
//! - Rust-only allocation guards: [`MAX_FIELD_CELLS`] and [`MAX_POLY_COUNT`]
//!   ([`MarchingCubesError::Limit`]).
//! - `geometry` is not an object: buffers are exposed through accessors and
//!   [`MarchingCubes::to_buffer_geometry_data`] (draw-range slice) /
//!   [`MarchingCubes::to_full_buffer_geometry_data`] (full JS-sized buffers).

mod tables;

pub use tables::{EDGE_TABLE, TRI_TABLE};

use crate::{AttributeError, BufferAttribute, BufferGeometryData, BufferUsage, Color};
use std::fmt;

/// r188 default `maxPolyCount`.
pub const DEFAULT_MAX_POLY_COUNT: usize = 10000;
/// Rust-only guard: largest `resolution^3` accepted by [`MarchingCubes::init`].
pub const MAX_FIELD_CELLS: usize = 1 << 27;
/// Rust-only guard: largest `maxPolyCount` accepted by [`MarchingCubes::new`].
pub const MAX_POLY_COUNT: usize = 1 << 22;

/// r188 `_boundingRadius = Math.sqrt( 3 )`.
const BOUNDING_RADIUS: f64 = 1.732_050_807_568_877_2;
/// r188 `_inv3`.
const INV3: f64 = 1.0 / 3.0;

/// Errors of this port (allocation guards only; r188 itself never throws here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarchingCubesError {
    Limit(&'static str),
}
impl fmt::Display for MarchingCubesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(what) => write!(f, "MarchingCubes limit exceeded: {what}"),
        }
    }
}
impl std::error::Error for MarchingCubesError {}

/// The `colors` argument of r188 `addBall` (see `resolveBallColor`).
#[derive(Clone, Debug, PartialEq)]
pub enum BallColor {
    /// A `Color` instance (`colors.isColor === true`): used as is.
    Color(Color),
    /// An array `[r, g, b]`: each channel `min(abs(c), 1)`, set with `setRGB` (working space).
    Array([f64; 3]),
    /// A number passed to `Color.set` (`setHex`, sRGB encoded).
    Hex(u32),
    /// A string passed to `Color.set` (`setStyle`).
    Style(String),
}

/// What r188 `markAttributeUpdated` recorded on the last `update()` that produced triangles:
/// each attribute got `clearUpdateRanges(); addUpdateRange(0, count); needsUpdate = true`.
/// Counts are scalar elements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarchingCubesUpdateRanges {
    pub index: usize,
    pub position: usize,
    pub normal: usize,
    pub uv: Option<usize>,
    pub color: Option<usize>,
}

/// Mirror of r188 `MarchingCubes` (a `Mesh` subclass) as a CPU data structure.
#[derive(Clone, Debug)]
pub struct MarchingCubes {
    /// Opaque placeholder for the JS `material` (not interpreted).
    pub material: Option<String>,
    /// The isosurface threshold (JS `isolation`, default 80).
    pub isolation: f64,

    resolution: usize,
    size: usize,
    size2: usize,
    size3: usize,
    halfsize: f64,
    delta: f64,
    yd: usize,
    zd: usize,

    field: Vec<f32>,
    palette: Option<Vec<f32>>,

    index_array: Vec<u32>,
    index_is_u16: bool,
    position_array: Vec<f32>,
    normal_array: Vec<f32>,
    uv_array: Option<Vec<f32>>,
    color_array: Option<Vec<f32>>,

    enable_uvs: bool,
    enable_colors: bool,

    max_index_count: usize,
    max_vertex_count: usize,

    vertex_count: usize,
    index_count: usize,
    overflow: bool,

    palette_weight: Option<Vec<f32>>,
    palette_dirty: bool,
    plane_values: Vec<f32>,

    words_per_row: usize,
    bits0: Vec<u32>,
    bits1: Vec<u32>,
    packed_slice_or: u32,
    packed_slice_and: u32,

    edge_x0: Vec<i32>,
    edge_x1: Vec<i32>,
    edge_y0: Vec<i32>,
    edge_y1: Vec<i32>,
    edge_z0: Vec<i32>,

    normal_slice0: Vec<f32>,
    normal_slice1: Vec<f32>,
    normal_stamp0: Vec<i32>,
    normal_stamp1: Vec<i32>,
    stamp: i32,
    stamp0: i32,
    stamp1: i32,

    blur_buffer: Option<Vec<f32>>,
    blur_row0: Option<Vec<f32>>,
    blur_row1: Option<Vec<f32>>,

    /// JS module-global `_cellEdges` (Int32Array(12)).
    cell_edges: [i32; 12],
    /// JS module-global `_color` scratch (r, g, b).
    ball_color: [f64; 3],

    /// `geometry.drawRange` as `(start, count)`.
    draw_range: (usize, usize),
    update_ranges: Option<MarchingCubesUpdateRanges>,
    update_serial: u64,
}

/// JS `Math.max` for two numbers (NaN propagates).
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
/// JS `Math.min` for two numbers (NaN propagates).
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
/// JS `Math.sign`.
fn js_sign(v: f64) -> f64 {
    if v.is_nan() {
        f64::NAN
    } else if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// r188 `ensureNormal`.
#[allow(clippy::too_many_arguments)]
fn ensure_normal(
    field: &[f32],
    q: usize,
    yd: usize,
    zd: usize,
    xy: usize,
    slice: &mut [f32],
    stamps: &mut [i32],
    stamp: i32,
) -> usize {
    let n = xy * 3;
    if stamps[xy] != stamp {
        stamps[xy] = stamp;
        let mut nx = field[q - 1] as f64 - field[q + 1] as f64;
        let mut ny = field[q - yd] as f64 - field[q + yd] as f64;
        let mut nz = field[q - zd] as f64 - field[q + zd] as f64;
        let len_sq = nx * nx + ny * ny + nz * nz;
        if len_sq > 0.0 {
            let inv_len = 1.0 / len_sq.sqrt();
            nx *= inv_len;
            ny *= inv_len;
            nz *= inv_len;
        }
        slice[n] = nx as f32;
        slice[n + 1] = ny as f32;
        slice[n + 2] = nz as f32;
    }
    n
}

/// r188 `packWord32`: bit `i` set when `field[b + i] < isol`.
fn pack_word32(field: &[f32], b: usize, isol: f64) -> u32 {
    let mut word = 0u32;
    for (i, &v) in field[b..b + 32].iter().enumerate() {
        if (v as f64) < isol {
            word |= 1 << i;
        }
    }
    word
}

impl MarchingCubes {
    /// r188 `new MarchingCubes( resolution, material, enableUvs, enableColors, maxPolyCount )`.
    pub fn new(
        resolution: usize,
        material: Option<String>,
        enable_uvs: bool,
        enable_colors: bool,
        max_poly_count: usize,
    ) -> Result<Self, MarchingCubesError> {
        if max_poly_count > MAX_POLY_COUNT {
            return Err(MarchingCubesError::Limit("maxPolyCount"));
        }
        let max_index_count = max_poly_count * 3;
        let max_vertex_count = max_poly_count * 3;
        let index_is_u16 = max_vertex_count < 65535;
        let mut mc = Self {
            material,
            isolation: 80.0,
            resolution: 0,
            size: 0,
            size2: 0,
            size3: 0,
            halfsize: 0.0,
            delta: 0.0,
            yd: 0,
            zd: 0,
            field: Vec::new(),
            palette: None,
            index_array: vec![0; max_index_count],
            index_is_u16,
            position_array: vec![0.0; max_vertex_count * 3],
            normal_array: vec![0.0; max_vertex_count * 3],
            uv_array: None,
            color_array: None,
            enable_uvs: false,
            enable_colors: false,
            max_index_count,
            max_vertex_count,
            vertex_count: 0,
            index_count: 0,
            overflow: false,
            palette_weight: None,
            palette_dirty: false,
            plane_values: Vec::new(),
            words_per_row: 0,
            bits0: Vec::new(),
            bits1: Vec::new(),
            packed_slice_or: 0,
            packed_slice_and: u32::MAX,
            edge_x0: Vec::new(),
            edge_x1: Vec::new(),
            edge_y0: Vec::new(),
            edge_y1: Vec::new(),
            edge_z0: Vec::new(),
            normal_slice0: Vec::new(),
            normal_slice1: Vec::new(),
            normal_stamp0: Vec::new(),
            normal_stamp1: Vec::new(),
            stamp: 0,
            stamp0: 0,
            stamp1: 0,
            blur_buffer: None,
            blur_row0: None,
            blur_row1: None,
            cell_edges: [0; 12],
            ball_color: [1.0, 1.0, 1.0],
            draw_range: (0, 0),
            update_ranges: None,
            update_serial: 0,
        };
        mc.init(resolution)?;
        mc.set_enable_uvs(enable_uvs);
        mc.set_enable_colors(enable_colors);
        Ok(mc)
    }

    /// `new MarchingCubes( resolution, material )` with the r188 defaults
    /// (`enableUvs = false`, `enableColors = false`, `maxPolyCount = 10000`).
    pub fn with_defaults(
        resolution: usize,
        material: Option<String>,
    ) -> Result<Self, MarchingCubesError> {
        Self::new(resolution, material, false, false, DEFAULT_MAX_POLY_COUNT)
    }

    /// JS `isMarchingCubes`.
    pub fn is_marching_cubes(&self) -> bool {
        true
    }

    /// JS `enableUvs` getter.
    pub fn enable_uvs(&self) -> bool {
        self.enable_uvs
    }

    /// JS `enableUvs` setter: allocates the `uv` buffer (`maxVertexCount * 2`) on first enable.
    pub fn set_enable_uvs(&mut self, value: bool) {
        self.enable_uvs = value;
        if self.enable_uvs && self.uv_array.is_none() {
            self.uv_array = Some(vec![0.0; self.max_vertex_count * 2]);
        }
    }

    /// JS `enableColors` getter.
    pub fn enable_colors(&self) -> bool {
        self.enable_colors
    }

    /// JS `enableColors` setter: allocates the `color` buffer and the palette on first enable.
    pub fn set_enable_colors(&mut self, value: bool) {
        self.enable_colors = value;
        if self.enable_colors {
            if self.color_array.is_none() {
                self.color_array = Some(vec![0.0; self.max_vertex_count * 3]);
            }
            if self.palette.is_none() && self.size3 > 0 {
                self.palette = Some(vec![0.0; self.size3 * 3]);
                self.palette_weight = Some(vec![0.0; self.size3]);
            }
        }
    }

    /// r188 `init( resolution )`: (re)allocates the field and the working slices.
    pub fn init(&mut self, resolution: usize) -> Result<(), MarchingCubesError> {
        if resolution == self.resolution && self.size3 > 0 {
            self.reset();
            self.draw_range = (0, 0);
            return Ok(());
        }

        let size = resolution;
        let size2 = size
            .checked_mul(size)
            .ok_or(MarchingCubesError::Limit("resolution"))?;
        let size3 = size2
            .checked_mul(size)
            .ok_or(MarchingCubesError::Limit("resolution"))?;
        if size3 > MAX_FIELD_CELLS {
            return Err(MarchingCubesError::Limit("resolution"));
        }

        self.resolution = size;
        self.size = size;
        self.size2 = size2;
        self.size3 = size3;
        self.halfsize = size as f64 * 0.5;

        self.delta = if size > 0 { 2.0 / size as f64 } else { 0.0 };
        self.yd = size;
        self.zd = size2;

        self.field = vec![0.0; size3];
        self.plane_values = vec![0.0; size];

        if self.enable_colors && size3 > 0 {
            self.palette = Some(vec![0.0; size3 * 3]);
            self.palette_weight = Some(vec![0.0; size3]);
        } else {
            self.palette = None;
            self.palette_weight = None;
        }

        self.palette_dirty = false;

        let active_count = size.saturating_sub(2);
        let words_per_row = (active_count + 31) >> 5;
        // extra trailing zero word avoids branching on the cross-word shift
        let bits_length = active_count * (words_per_row + 1);

        self.words_per_row = words_per_row;
        self.bits0 = vec![0; bits_length];
        self.bits1 = vec![0; bits_length];

        self.edge_x0 = vec![0; size2];
        self.edge_x1 = vec![0; size2];
        self.edge_y0 = vec![0; size2];
        self.edge_y1 = vec![0; size2];
        self.edge_z0 = vec![0; size2];

        self.normal_slice0 = vec![0.0; size2 * 3];
        self.normal_slice1 = vec![0.0; size2 * 3];
        self.normal_stamp0 = vec![0; size2];
        self.normal_stamp1 = vec![0; size2];
        self.stamp = 0;

        self.blur_buffer = None;
        self.blur_row0 = None;
        self.blur_row1 = None;

        self.vertex_count = 0;
        self.index_count = 0;
        self.draw_range = (0, 0);
        Ok(())
    }

    /// r188 `addBall( ballx, bally, ballz, strength, subtract, colors )`: adds a reciprocal ball
    /// that fades to zero after a fixed distance determined by strength and subtract.
    pub fn add_ball(
        &mut self,
        ballx: f64,
        bally: f64,
        ballz: f64,
        strength: f64,
        subtract: f64,
        colors: Option<&BallColor>,
    ) {
        if strength == 0.0 || subtract <= 0.0 {
            return;
        }

        let sign = js_sign(strength);
        let abs_strength = strength.abs();

        // solve absStrength / (1e-6 + r^2) - subtract = 0
        let radius_sq = abs_strength / subtract;
        let max_d2 = radius_sq - 0.000001;

        if max_d2 <= 0.0 {
            return;
        }

        let size = self.size;
        let size2 = self.size2;
        let sizef = size as f64;
        let inv_size = 1.0 / sizef;
        let radius_norm = radius_sq.sqrt();
        let radius = sizef * radius_norm;

        let xs = ballx * sizef;
        let ys = bally * sizef;
        let zs = ballz * sizef;

        // keep the outer 1-voxel apron at zero so central-difference normals stay in bounds
        let last = sizef - 1.0;
        let min_x = js_max(1.0, (xs - radius).floor());
        let max_x = js_min(last, (xs + radius).ceil());
        let min_y = js_max(1.0, (ys - radius).floor());
        let max_y = js_min(last, (ys + radius).ceil());
        let min_z = js_max(1.0, (zs - radius).floor());
        let max_z = js_min(last, (zs + radius).ceil());

        if min_x >= max_x || min_y >= max_y || min_z >= max_z {
            return;
        }

        let use_color = self.enable_colors && sign > 0.0;
        let signed_subtract = subtract * sign;

        let mut cr = 0.0;
        let mut cg = 0.0;
        let mut cb = 0.0;
        let mut inv_radius_norm = 0.0;

        if use_color {
            let c = self.resolve_ball_color(ballx, bally, ballz, colors);
            cr = c[0];
            cg = c[1];
            cb = c[2];
            inv_radius_norm = 1.0 / radius_norm;
            self.palette_dirty = true;
        }

        // A NaN bound makes every JS loop condition false: nothing is written.
        if [min_x, max_x, min_y, max_y, min_z, max_z]
            .iter()
            .any(|v| v.is_nan())
        {
            return;
        }

        let (min_x, max_x) = (min_x as i64, max_x as i64);
        let (min_y, max_y) = (min_y as i64, max_y as i64);
        let (min_z, max_z) = (min_z as i64, max_z as i64);

        let field = &mut self.field;
        let mut palette = if use_color {
            self.palette.as_deref_mut()
        } else {
            None
        };
        let mut weights = if use_color {
            self.palette_weight.as_deref_mut()
        } else {
            None
        };

        for z in min_z..max_z {
            let fz = z as f64 * inv_size - ballz;
            let fz2 = fz * fz;
            let rem_z = max_d2 - fz2;
            if rem_z <= 0.0 {
                continue;
            }

            let z_offset = z as usize * size2;

            for y in min_y..max_y {
                let fy = y as f64 * inv_size - bally;
                let fy2 = fy * fy;
                let rem_y = rem_z - fy2;
                if rem_y <= 0.0 {
                    continue;
                }

                let dx = rem_y.sqrt();
                let x_start = js_max(min_x as f64, ((ballx - dx) * sizef).floor());
                let x_end = js_min(max_x as f64, ((ballx + dx) * sizef).ceil());
                if x_start.is_nan() || x_end.is_nan() {
                    continue;
                }
                let (x_start, x_end) = (x_start as i64, x_end as i64);
                let y_offset = z_offset + y as usize * size;
                let fy2fz2 = fy2 + fz2;

                if use_color {
                    for x in x_start..x_end {
                        let fx = x as f64 * inv_size - ballx;
                        let d2 = fx * fx + fy2fz2;

                        if d2 < max_d2 {
                            let index = y_offset + x as usize;
                            if let Some(v) = field.get_mut(index) {
                                *v = (*v as f64 + (abs_strength / (0.000001 + d2) - subtract))
                                    as f32;
                            }

                            // quintic fade: http://www.geisswerks.com/ryan/BLOBS/blobs.html
                            let ratio = d2.sqrt() * inv_radius_norm;
                            let contrib =
                                1.0 - ratio * ratio * ratio * (ratio * (ratio * 6.0 - 15.0) + 10.0);
                            let p = index * 3;
                            if let Some(pal) = palette.as_deref_mut() {
                                if let Some(px) = pal.get_mut(p..p + 3) {
                                    px[0] = (px[0] as f64 + cr * contrib) as f32;
                                    px[1] = (px[1] as f64 + cg * contrib) as f32;
                                    px[2] = (px[2] as f64 + cb * contrib) as f32;
                                }
                            }
                            if let Some(w) = weights.as_deref_mut().and_then(|w| w.get_mut(index)) {
                                *w = (*w as f64 + contrib) as f32;
                            }
                        }
                    }
                } else {
                    for x in x_start..x_end {
                        let fx = x as f64 * inv_size - ballx;
                        let d2 = fx * fx + fy2fz2;

                        if d2 < max_d2 {
                            if let Some(v) = field.get_mut(y_offset + x as usize) {
                                *v = (*v as f64 + (strength / (0.000001 + d2) - signed_subtract))
                                    as f32;
                            }
                        }
                    }
                }
            }
        }
    }

    /// r188 `resolveBallColor( ballx, bally, ballz, colors, _color )`.
    fn resolve_ball_color(
        &mut self,
        ballx: f64,
        bally: f64,
        ballz: f64,
        colors: Option<&BallColor>,
    ) -> [f64; 3] {
        if let Some(colors) = colors {
            match colors {
                BallColor::Color(c) => return [c.r as f64, c.g as f64, c.b as f64],
                BallColor::Array(a) => {
                    self.ball_color = [
                        js_min(a[0].abs(), 1.0),
                        js_min(a[1].abs(), 1.0),
                        js_min(a[2].abs(), 1.0),
                    ];
                    return self.ball_color;
                }
                BallColor::Hex(hex) => {
                    let c = Color::hex(*hex);
                    self.ball_color = [c.r as f64, c.g as f64, c.b as f64];
                    return self.ball_color;
                }
                BallColor::Style(style) => {
                    // r188 `setStyle` warns on unknown input and leaves the colour unchanged.
                    if let Ok(c) = Color::from_style(style) {
                        self.ball_color = [c.r as f64, c.g as f64, c.b as f64];
                    }
                    return self.ball_color;
                }
            }
        }
        self.ball_color = [ballx, bally, ballz];
        self.ball_color
    }

    /// r188 `addPlaneX( strength, subtract )`.
    pub fn add_plane_x(&mut self, strength: f64, subtract: f64) {
        let count = self.compute_plane_values(strength, subtract);
        if count == 0 {
            return;
        }
        let size = self.size;
        let size2 = self.size2;
        for z in 0..size {
            let z_offset = z * size2;
            for y in 0..size {
                let base = z_offset + y * size;
                for x in 0..count {
                    self.field[base + x] =
                        (self.field[base + x] as f64 + self.plane_values[x] as f64) as f32;
                }
            }
        }
    }

    /// r188 `addPlaneY( strength, subtract )`.
    pub fn add_plane_y(&mut self, strength: f64, subtract: f64) {
        let count = self.compute_plane_values(strength, subtract);
        if count == 0 {
            return;
        }
        let size = self.size;
        let size2 = self.size2;
        for z in 0..size {
            let z_offset = z * size2;
            for y in 0..count {
                let val = self.plane_values[y] as f64;
                let base = z_offset + y * size;
                for x in 0..size {
                    self.field[base + x] = (self.field[base + x] as f64 + val) as f32;
                }
            }
        }
    }

    /// r188 `addPlaneZ( strength, subtract )`.
    pub fn add_plane_z(&mut self, strength: f64, subtract: f64) {
        let count = self.compute_plane_values(strength, subtract);
        if count == 0 {
            return;
        }
        let size2 = self.size2;
        for z in 0..count {
            let val = self.plane_values[z] as f64;
            let start = z * size2;
            let end = start + size2;
            for v in &mut self.field[start..end] {
                *v = (*v as f64 + val) as f32;
            }
        }
    }

    /// r188 `setCell( x, y, z, value )`. Out-of-range stores are ignored (typed array semantics).
    pub fn set_cell(&mut self, x: usize, y: usize, z: usize, value: f64) {
        if let Some(i) = self.cell_index(x, y, z) {
            if let Some(v) = self.field.get_mut(i) {
                *v = value as f32;
            }
        }
    }

    /// r188 `getCell( x, y, z )`. `None` where JS would read `undefined`.
    pub fn get_cell(&self, x: usize, y: usize, z: usize) -> Option<f32> {
        self.cell_index(x, y, z)
            .and_then(|i| self.field.get(i).copied())
    }

    fn cell_index(&self, x: usize, y: usize, z: usize) -> Option<usize> {
        self.size2
            .checked_mul(z)?
            .checked_add(self.size.checked_mul(y)?)?
            .checked_add(x)
    }

    /// r188 `blur( intensity = 1 )`: symmetric 3x3x3 box blur blended with the original field.
    pub fn blur(&mut self, intensity: f64) {
        let size = self.size;
        if size <= 1 || intensity == 0.0 {
            return;
        }

        let size2 = self.size2;
        let last = size - 1;

        if self.blur_buffer.is_none() {
            self.blur_buffer = Some(vec![0.0; self.size3]);
            self.blur_row0 = Some(vec![0.0; size]);
            self.blur_row1 = Some(vec![0.0; size]);
        }

        let mut tmp = self.blur_buffer.take().unwrap_or_default();
        let mut row0 = self.blur_row0.take().unwrap_or_default();
        let mut row1 = self.blur_row1.take().unwrap_or_default();
        if tmp.len() != self.size3 || row0.len() != size || row1.len() != size {
            // cannot happen (allocated together in init/blur); keep the invariant anyway
            tmp = vec![0.0; self.size3];
            row0 = vec![0.0; size];
            row1 = vec![0.0; size];
        }
        let field = &mut self.field;

        // pass 1: blur along X (field -> tmp)
        for z in 0..size {
            let z_offset = z * size2;
            for y in 0..size {
                let base = z_offset + y * size;
                tmp[base] = ((field[base] as f64 + field[base + 1] as f64) * 0.5) as f32;
                for x in 1..last {
                    let i = base + x;
                    tmp[i] = ((field[i - 1] as f64 + field[i] as f64 + field[i + 1] as f64) * INV3)
                        as f32;
                }
                tmp[base + last] =
                    ((field[base + last - 1] as f64 + field[base + last] as f64) * 0.5) as f32;
            }
        }

        // pass 2: blur along Y in-place in tmp using two rolling row buffers
        for z in 0..size {
            let slice_base = z * size2;
            for x in 0..size {
                let c = tmp[slice_base + x];
                row0[x] = c;
                tmp[slice_base + x] = ((c as f64 + tmp[slice_base + size + x] as f64) * 0.5) as f32;
            }
            for y in 1..last {
                let curr = slice_base + y * size;
                let next = curr + size;
                for x in 0..size {
                    let c = tmp[curr + x];
                    row1[x] = c;
                    tmp[curr + x] =
                        ((row0[x] as f64 + c as f64 + tmp[next + x] as f64) * INV3) as f32;
                }
                std::mem::swap(&mut row0, &mut row1);
            }
            let last_row = slice_base + last * size;
            for x in 0..size {
                tmp[last_row + x] = ((row0[x] as f64 + tmp[last_row + x] as f64) * 0.5) as f32;
            }
        }

        // pass 3: blur along Z and blend back into field
        for z in 0..size {
            let curr = z * size2;
            if z > 0 && z < last {
                let prev = curr - size2;
                let next = curr + size2;
                if intensity == 1.0 {
                    for i in 0..size2 {
                        field[curr + i] =
                            ((tmp[prev + i] as f64 + tmp[curr + i] as f64 + tmp[next + i] as f64)
                                * INV3) as f32;
                    }
                } else {
                    for i in 0..size2 {
                        let f = field[curr + i] as f64;
                        field[curr + i] = (f + intensity
                            * ((tmp[prev + i] as f64
                                + tmp[curr + i] as f64
                                + tmp[next + i] as f64)
                                * INV3
                                - f)) as f32;
                    }
                }
            } else {
                let neighbor = if z == 0 { curr + size2 } else { curr - size2 };
                if intensity == 1.0 {
                    for i in 0..size2 {
                        field[curr + i] =
                            ((tmp[curr + i] as f64 + tmp[neighbor + i] as f64) * 0.5) as f32;
                    }
                } else {
                    for i in 0..size2 {
                        let f = field[curr + i] as f64;
                        field[curr + i] = (f + intensity
                            * ((tmp[curr + i] as f64 + tmp[neighbor + i] as f64) * 0.5 - f))
                            as f32;
                    }
                }
            }
        }

        // JS keeps `_blurRow0/_blurRow1` as allocated (local swaps are not written back).
        self.blur_buffer = Some(tmp);
        self.blur_row0 = Some(row0);
        self.blur_row1 = Some(row1);
    }

    /// r188 `reset()`.
    pub fn reset(&mut self) {
        self.field.fill(0.0);
        if self.palette.is_some() && (self.enable_colors || self.palette_dirty) {
            if let Some(p) = self.palette.as_mut() {
                p.fill(0.0);
            }
            if let Some(w) = self.palette_weight.as_mut() {
                w.fill(0.0);
            }
            self.palette_dirty = false;
        }
    }

    /// r188 `update()`: polygonizes the field into the index/position/normal(/uv/color) buffers
    /// and sets the draw range to `(0, indexCount)`.
    pub fn update(&mut self) {
        let size = self.size;

        if size < 4 {
            self.draw_range = (0, 0);
            return;
        }

        if self.stamp as i64 > 0x3fff_ffff_i64 - size as i64 {
            self.normal_stamp0.fill(0);
            self.normal_stamp1.fill(0);
            self.stamp = 0;
        }

        self.vertex_count = 0;
        self.index_count = 0;
        self.overflow = false;

        let size2 = self.size2;
        let smin2 = size - 2;
        let cell_count = size - 3;
        let cell_words = (cell_count + 31) >> 5;
        let cell_rem = cell_count & 31;
        let last_cell_mask: u32 = if cell_rem == 0 {
            u32::MAX
        } else {
            u32::MAX >> (32 - cell_rem)
        };
        let words_stride = self.words_per_row + 1;
        let delta = self.delta;

        let mut bits0 = std::mem::take(&mut self.bits0);
        let mut bits1 = std::mem::take(&mut self.bits1);

        self.pack_slice(1, &mut bits0);
        let mut slice0_or = self.packed_slice_or;
        let mut slice0_and = self.packed_slice_and;
        self.stamp += 1;
        self.stamp0 = self.stamp;

        'outer: for z in 1..smin2 {
            self.pack_slice(z + 1, &mut bits1);
            let slice1_or = self.packed_slice_or;
            let slice1_and = self.packed_slice_and;
            self.stamp += 1;
            self.stamp1 = self.stamp;

            if (slice0_or | slice1_or) != 0 && (slice0_and & slice1_and) != u32::MAX {
                let z_offset = z * size2;
                let fz = z as f64 * delta - 1.0;

                for y in 1..smin2 {
                    let r0 = (y - 1) * words_stride;
                    let r1 = r0 + words_stride;
                    let xy_row = y * size;
                    let y_offset = z_offset + xy_row;
                    let fy = y as f64 * delta - 1.0;

                    for w in 0..cell_words {
                        let a0 = bits0[r0 + w];
                        let b0 = bits0[r1 + w];
                        let c0 = bits1[r0 + w];
                        let d0 = bits1[r1 + w];

                        let a1 = (a0 >> 1) | (bits0[r0 + w + 1] << 31);
                        let b1 = (b0 >> 1) | (bits0[r1 + w + 1] << 31);
                        let c1 = (c0 >> 1) | (bits1[r0 + w + 1] << 31);
                        let d1 = (d0 >> 1) | (bits1[r1 + w + 1] << 31);

                        let any1 = a0 | b0 | c0 | d0 | a1 | b1 | c1 | d1;
                        let all1 = a0 & b0 & c0 & d0 & a1 & b1 & c1 & d1;
                        let mask = if w == cell_words - 1 {
                            last_cell_mask
                        } else {
                            u32::MAX
                        };
                        let mut active = any1 & !all1 & mask;

                        if active == 0 {
                            continue;
                        }

                        let x_base = (w << 5) + 1;

                        while active != 0 {
                            // JS: lsb = active & -active; k = 31 - clz32(lsb)
                            let k = active.trailing_zeros();
                            let lsb = 1u32 << k;
                            active ^= lsb;

                            let cubeindex = ((a0 >> k) & 1)
                                | (((a1 >> k) & 1) << 1)
                                | (((b1 >> k) & 1) << 2)
                                | (((b0 >> k) & 1) << 3)
                                | (((c0 >> k) & 1) << 4)
                                | (((c1 >> k) & 1) << 5)
                                | (((d1 >> k) & 1) << 6)
                                | (((d0 >> k) & 1) << 7);

                            let x = x_base + k as usize;

                            if !self.polygonize_cell(
                                x,
                                y,
                                z,
                                x as f64 * delta - 1.0,
                                fy,
                                fz,
                                y_offset + x,
                                xy_row + x,
                                cubeindex as usize,
                            ) {
                                break 'outer;
                            }
                        }
                    }
                }
            }

            // advance rolling 2-slice buffers
            std::mem::swap(&mut bits0, &mut bits1);
            slice0_or = slice1_or;
            slice0_and = slice1_and;

            self.swap_slices();
        }

        self.bits0 = bits0;
        self.bits1 = bits1;

        let index_count = self.index_count;
        let vertex_count = self.vertex_count;

        self.draw_range = (0, index_count);

        if index_count > 0 {
            self.update_ranges = Some(MarchingCubesUpdateRanges {
                index: index_count,
                position: vertex_count * 3,
                normal: vertex_count * 3,
                uv: if self.enable_uvs {
                    Some(vertex_count * 2)
                } else {
                    self.update_ranges.and_then(|r| r.uv)
                },
                color: if self.enable_colors {
                    Some(vertex_count * 3)
                } else {
                    self.update_ranges.and_then(|r| r.color)
                },
            });
            self.update_serial += 1;
        }
        // JS: console.warn on overflow; see `overflow()`.
    }

    /// r188 `_swapSlices()`.
    fn swap_slices(&mut self) {
        std::mem::swap(&mut self.edge_x0, &mut self.edge_x1);
        std::mem::swap(&mut self.edge_y0, &mut self.edge_y1);
        std::mem::swap(&mut self.normal_slice0, &mut self.normal_slice1);
        std::mem::swap(&mut self.normal_stamp0, &mut self.normal_stamp1);
        self.stamp0 = self.stamp1;
    }

    /// r188 `_computePlaneValues( strength, subtract )`.
    fn compute_plane_values(&mut self, strength: f64, subtract: f64) -> usize {
        if strength <= 0.0 || subtract <= 0.0 {
            return 0;
        }
        let size = self.size;
        let inv_size = 1.0 / size as f64;
        let limit = js_min(
            (size as f64 * (strength / subtract).sqrt()).ceil(),
            size as f64,
        );
        let mut count = 0;
        let mut i = 0usize;
        // `i < NaN` is false in JS, as here.
        while (i as f64) < limit {
            let d = i as f64 * inv_size;
            let val = strength / (0.0001 + d * d) - subtract;
            if val <= 0.0 {
                break;
            }
            if let Some(slot) = self.plane_values.get_mut(count) {
                *slot = val as f32;
            }
            count += 1;
            i += 1;
        }
        count.min(self.plane_values.len())
    }

    /// r188 `_packSlice( z, targetBits )`.
    fn pack_slice(&mut self, z: usize, target_bits: &mut [u32]) {
        let field = &self.field;
        let size = self.size;
        let count = size - 2;
        let words_stride = self.words_per_row + 1;
        let full_words = count >> 5;
        let rem = count & 31;
        let pad_mask: u32 = if rem == 0 {
            0
        } else {
            !(u32::MAX >> (32 - rem))
        };
        let isol = self.isolation;
        let z_offset = z * self.size2;

        let mut slice_or = 0u32;
        let mut slice_and = u32::MAX;

        for y in 1..=count {
            let row_base = z_offset + y * size + 1;
            let bit_base = (y - 1) * words_stride;

            for w in 0..full_words {
                let word = pack_word32(field, row_base + (w << 5), isol);
                target_bits[bit_base + w] = word;
                slice_or |= word;
                slice_and &= word;
            }

            if rem > 0 {
                let b = row_base + (full_words << 5);
                let mut word = 0u32;
                for i in 0..rem {
                    if (field[b + i] as f64) < isol {
                        word |= 1 << i;
                    }
                }
                target_bits[bit_base + full_words] = word;
                slice_or |= word;
                slice_and &= word | pad_mask;
            }
        }

        self.packed_slice_or = slice_or;
        self.packed_slice_and = slice_and;
    }

    /// Typed-array store of an `Int32` edge id into `indexArray`.
    fn index_value(&self, v: i32) -> u32 {
        if self.index_is_u16 {
            (v as u32) & 0xffff
        } else {
            v as u32
        }
    }

    /// r188 `_polygonizeCell( x, y, z, fx, fy, fz, q0, xy0, cubeindex )`.
    #[allow(clippy::too_many_arguments)]
    fn polygonize_cell(
        &mut self,
        x: usize,
        y: usize,
        z: usize,
        fx: f64,
        fy: f64,
        fz: f64,
        q0: usize,
        xy0: usize,
        cubeindex: usize,
    ) -> bool {
        let bits = EDGE_TABLE[cubeindex & 255];
        let yd = self.yd;
        let zd = self.zd;
        let d = self.delta;

        let fx2 = fx + d;
        let fy2 = fy + d;
        let fz2 = fz + d;

        let q1 = q0 + 1;
        let q2 = q0 + yd;
        let q3 = q1 + yd;
        let q4 = q0 + zd;
        let q5 = q1 + zd;
        let q6 = q2 + zd;

        let xy1 = xy0 + 1;
        let xy2 = xy0 + yd;
        let xy3 = xy1 + yd;

        let has_x = x > 1;
        let has_y = y > 1;
        let has_z = z > 1;

        // reuse vertices already emitted by earlier (x - 1), (y - 1), or (z - 1) cells
        macro_rules! edge {
            ($mask:expr, $slot:expr, $reuse:expr, $cache:ident, $xy:expr, $q:expr, $px:expr, $py:expr, $pz:expr, $axis:expr, $upper:expr) => {
                if bits & $mask != 0 {
                    self.cell_edges[$slot] = if $reuse {
                        self.$cache[$xy]
                    } else {
                        let v = self.emit_edge($q, $xy, $px, $py, $pz, $axis, $upper);
                        self.$cache[$xy] = v;
                        v
                    };
                }
            };
        }

        edge!(1, 0, has_y || has_z, edge_x0, xy0, q0, fx, fy, fz, 0, false);
        edge!(2, 1, has_z, edge_y0, xy1, q1, fx2, fy, fz, 1, false);
        edge!(4, 2, has_z, edge_x0, xy2, q2, fx, fy2, fz, 0, false);
        edge!(8, 3, has_x || has_z, edge_y0, xy0, q0, fx, fy, fz, 1, false);

        edge!(16, 4, has_y, edge_x1, xy0, q4, fx, fy, fz2, 0, true);
        edge!(32, 5, false, edge_y1, xy1, q5, fx2, fy, fz2, 1, true);
        edge!(64, 6, false, edge_x1, xy2, q6, fx, fy2, fz2, 0, true);
        edge!(128, 7, has_x, edge_y1, xy0, q4, fx, fy, fz2, 1, true);

        edge!(
            256,
            8,
            has_x || has_y,
            edge_z0,
            xy0,
            q0,
            fx,
            fy,
            fz,
            2,
            false
        );
        edge!(512, 9, has_y, edge_z0, xy1, q1, fx2, fy, fz, 2, false);
        edge!(1024, 10, false, edge_z0, xy3, q3, fx2, fy2, fz, 2, false);
        edge!(2048, 11, has_x, edge_z0, xy2, q2, fx, fy2, fz, 2, false);

        if self.overflow {
            return false;
        }

        let max_index_count = self.max_index_count;
        let tri_offset = (cubeindex & 255) << 4;
        let mut index_count = self.index_count;

        let mut i = 0;
        while i < 16 && TRI_TABLE[tri_offset + i] != -1 {
            if index_count + 3 > max_index_count {
                self.index_count = index_count;
                self.overflow = true;
                return false;
            }

            let e0 = self.cell_edges[(TRI_TABLE[tri_offset + i] as usize) % 12];
            let e1 = self.cell_edges[(TRI_TABLE[tri_offset + i + 1] as usize) % 12];
            let e2 = self.cell_edges[(TRI_TABLE[tri_offset + i + 2] as usize) % 12];
            self.index_array[index_count] = self.index_value(e0);
            self.index_array[index_count + 1] = self.index_value(e1);
            self.index_array[index_count + 2] = self.index_value(e2);
            index_count += 3;
            i += 3;
        }

        self.index_count = index_count;
        true
    }

    /// r188 `_emitEdge( q1, xy1, px, py, pz, axis, upper )`: returns the new vertex id or `-1` on overflow.
    #[allow(clippy::too_many_arguments)]
    fn emit_edge(
        &mut self,
        q1: usize,
        xy1: usize,
        px: f64,
        py: f64,
        pz: f64,
        axis: u8,
        upper: bool,
    ) -> i32 {
        let vertex_index = self.vertex_count;

        if vertex_index >= self.max_vertex_count {
            self.overflow = true;
            return -1;
        }

        self.vertex_count = vertex_index + 1;

        let yd = self.yd;
        let zd = self.zd;
        let delta = self.delta;

        let is_z = axis == 2;
        let stride = if axis == 0 { 1 } else { yd };
        let q2 = q1 + if is_z { zd } else { stride };
        let xy2 = if is_z { xy1 } else { xy1 + stride };

        let v1 = self.field[q1] as f64;
        let mu = (self.isolation - v1) / (self.field[q2] as f64 - v1);

        let vx = if axis == 0 { px + mu * delta } else { px };
        let vy = if axis == 1 { py + mu * delta } else { py };
        let vz = if is_z { pz + mu * delta } else { pz };

        let c = vertex_index * 3;
        self.position_array[c] = vx as f32;
        self.position_array[c + 1] = vy as f32;
        self.position_array[c + 2] = vz as f32;

        let use_upper1 = !is_z && upper;
        let use_upper2 = is_z || upper;

        let n1 = {
            let (slice, stamps, stamp) = if use_upper1 {
                (
                    &mut self.normal_slice1,
                    &mut self.normal_stamp1,
                    self.stamp1,
                )
            } else {
                (
                    &mut self.normal_slice0,
                    &mut self.normal_stamp0,
                    self.stamp0,
                )
            };
            ensure_normal(&self.field, q1, yd, zd, xy1, slice, stamps, stamp)
        };
        let n2 = {
            let (slice, stamps, stamp) = if use_upper2 {
                (
                    &mut self.normal_slice1,
                    &mut self.normal_stamp1,
                    self.stamp1,
                )
            } else {
                (
                    &mut self.normal_slice0,
                    &mut self.normal_stamp0,
                    self.stamp0,
                )
            };
            ensure_normal(&self.field, q2, yd, zd, xy2, slice, stamps, stamp)
        };

        let s1: &[f32] = if use_upper1 {
            &self.normal_slice1
        } else {
            &self.normal_slice0
        };
        let s2: &[f32] = if use_upper2 {
            &self.normal_slice1
        } else {
            &self.normal_slice0
        };

        let (a0, a1, a2) = (s1[n1] as f64, s1[n1 + 1] as f64, s1[n1 + 2] as f64);
        let mut nx = a0 + (s2[n2] as f64 - a0) * mu;
        let mut ny = a1 + (s2[n2 + 1] as f64 - a1) * mu;
        let mut nz = a2 + (s2[n2 + 2] as f64 - a2) * mu;

        let len_sq = nx * nx + ny * ny + nz * nz;
        if len_sq > 0.0 {
            let inv_len = 1.0 / len_sq.sqrt();
            nx *= inv_len;
            ny *= inv_len;
            nz *= inv_len;
        }

        self.normal_array[c] = nx as f32;
        self.normal_array[c + 1] = ny as f32;
        self.normal_array[c + 2] = nz as f32;

        if self.enable_uvs {
            if let Some(uv) = self.uv_array.as_mut() {
                let u = vertex_index * 2;
                uv[u] = vx as f32;
                uv[u + 1] = vz as f32;
            }
        }

        if self.enable_colors {
            if let (Some(palette), Some(weights), Some(colors)) = (
                self.palette.as_ref(),
                self.palette_weight.as_ref(),
                self.color_array.as_mut(),
            ) {
                let w1 = weights[q1] as f64;
                let w2 = weights[q2] as f64;
                let inv_w1 = if w1 > 1.0 { 1.0 / w1 } else { 1.0 };
                let inv_w2 = if w2 > 1.0 { 1.0 / w2 } else { 1.0 };
                let p1 = q1 * 3;
                let p2 = q2 * 3;

                let r1 = palette[p1] as f64 * inv_w1;
                let g1 = palette[p1 + 1] as f64 * inv_w1;
                let b1 = palette[p1 + 2] as f64 * inv_w1;

                colors[c] = (r1 + (palette[p2] as f64 * inv_w2 - r1) * mu) as f32;
                colors[c + 1] = (g1 + (palette[p2 + 1] as f64 * inv_w2 - g1) * mu) as f32;
                colors[c + 2] = (b1 + (palette[p2 + 2] as f64 * inv_w2 - b1) * mu) as f32;
            }
        }

        vertex_index as i32
    }

    // ---- accessors -------------------------------------------------------------------------

    /// JS `resolution`.
    pub fn resolution(&self) -> usize {
        self.resolution
    }
    /// JS `size`.
    pub fn size(&self) -> usize {
        self.size
    }
    /// JS `size2`.
    pub fn size2(&self) -> usize {
        self.size2
    }
    /// JS `size3`.
    pub fn size3(&self) -> usize {
        self.size3
    }
    /// JS `halfsize`.
    pub fn halfsize(&self) -> f64 {
        self.halfsize
    }
    /// JS `delta`.
    pub fn delta(&self) -> f64 {
        self.delta
    }
    /// JS `yd`.
    pub fn yd(&self) -> usize {
        self.yd
    }
    /// JS `zd`.
    pub fn zd(&self) -> usize {
        self.zd
    }
    /// JS `field` (the scalar field, `Float32Array( size3 )`).
    pub fn field(&self) -> &[f32] {
        &self.field
    }
    /// Mutable JS `field` (user code may write it directly, as in JS).
    pub fn field_mut(&mut self) -> &mut [f32] {
        &mut self.field
    }
    /// JS `palette` (`Float32Array( size3 * 3 )` or `null`).
    pub fn palette(&self) -> Option<&[f32]> {
        self.palette.as_deref()
    }
    /// JS `_paletteWeight`.
    pub fn palette_weight(&self) -> Option<&[f32]> {
        self.palette_weight.as_deref()
    }
    /// JS `indexArray` (full `maxPolyCount * 3` buffer).
    pub fn index_array(&self) -> &[u32] {
        &self.index_array
    }
    /// Whether JS would allocate `indexArray` as `Uint16Array` (`maxVertexCount < 65535`).
    pub fn index_is_u16(&self) -> bool {
        self.index_is_u16
    }
    /// JS `positionArray` (full `maxVertexCount * 3` buffer).
    pub fn position_array(&self) -> &[f32] {
        &self.position_array
    }
    /// JS `normalArray` (full `maxVertexCount * 3` buffer).
    pub fn normal_array(&self) -> &[f32] {
        &self.normal_array
    }
    /// JS `uvArray` (`maxVertexCount * 2`, or `null`).
    pub fn uv_array(&self) -> Option<&[f32]> {
        self.uv_array.as_deref()
    }
    /// JS `colorArray` (`maxVertexCount * 3`, or `null`).
    pub fn color_array(&self) -> Option<&[f32]> {
        self.color_array.as_deref()
    }
    /// JS `_maxIndexCount`.
    pub fn max_index_count(&self) -> usize {
        self.max_index_count
    }
    /// JS `_maxVertexCount`.
    pub fn max_vertex_count(&self) -> usize {
        self.max_vertex_count
    }
    /// JS `_vertexCount` after the last `update()`.
    pub fn vertex_count(&self) -> usize {
        self.vertex_count
    }
    /// JS `_indexCount` after the last `update()`.
    pub fn index_count(&self) -> usize {
        self.index_count
    }
    /// JS `_overflow`: the last `update()` ran out of buffer space (JS `console.warn`s).
    pub fn overflow(&self) -> bool {
        self.overflow
    }
    /// `geometry.drawRange` as `(start, count)`; count is in index elements.
    pub fn draw_range(&self) -> (usize, usize) {
        self.draw_range
    }
    /// `geometry.boundingSphere` (`new Sphere( new Vector3(), Math.sqrt( 3 ) )`) as `(center, radius)`.
    pub fn bounding_sphere(&self) -> ([f64; 3], f64) {
        ([0.0; 3], BOUNDING_RADIUS)
    }
    /// Update ranges recorded by the last `update()` with `indexCount > 0` (JS `markAttributeUpdated`).
    pub fn update_ranges(&self) -> Option<MarchingCubesUpdateRanges> {
        self.update_ranges
    }
    /// Number of `update()` calls that marked attributes as updated (JS `needsUpdate = true`).
    pub fn update_serial(&self) -> u64 {
        self.update_serial
    }

    fn dyn_attr(
        array: Vec<f32>,
        item_size: usize,
        update: Option<usize>,
    ) -> Result<BufferAttribute<f32>, AttributeError> {
        let mut a = BufferAttribute::new(array, item_size, false)?;
        a.set_usage(BufferUsage::Dynamic);
        if let Some(count) = update {
            a.add_update_range(0, count)?;
        }
        Ok(a)
    }

    /// The current draw range as a compact geometry: `index[0..drawRange.count]`,
    /// attributes truncated to `vertexCount`, draw range `(0, count)`. Attribute names and
    /// presence follow the JS geometry (`uv`/`color` exist once enabled, even if disabled later).
    pub fn to_buffer_geometry_data(&self) -> Result<BufferGeometryData, AttributeError> {
        let (start, count) = self.draw_range;
        let count = count.min(self.index_array.len());
        let vertices = self.vertex_count.min(self.max_vertex_count);
        let mut g = BufferGeometryData::new();
        g.set_index(Some(self.index_array[..count].to_vec()))?;
        g.set_attribute(
            "position",
            Self::dyn_attr(self.position_array[..vertices * 3].to_vec(), 3, None)?,
        )?;
        g.set_attribute(
            "normal",
            Self::dyn_attr(self.normal_array[..vertices * 3].to_vec(), 3, None)?,
        )?;
        if let Some(uv) = &self.uv_array {
            g.set_attribute("uv", Self::dyn_attr(uv[..vertices * 2].to_vec(), 2, None)?)?;
        }
        if let Some(color) = &self.color_array {
            g.set_attribute(
                "color",
                Self::dyn_attr(color[..vertices * 3].to_vec(), 3, None)?,
            )?;
        }
        g.set_draw_range(start.min(count), Some(count))?;
        Ok(g)
    }

    /// The JS geometry as is: full-size dynamic buffers, draw range `(0, indexCount)` and the
    /// update ranges of the last marking `update()`.
    pub fn to_full_buffer_geometry_data(&self) -> Result<BufferGeometryData, AttributeError> {
        let r = self.update_ranges;
        let mut g = BufferGeometryData::new();
        g.set_index(Some(self.index_array.clone()))?;
        g.set_attribute(
            "position",
            Self::dyn_attr(self.position_array.clone(), 3, r.map(|r| r.position))?,
        )?;
        g.set_attribute(
            "normal",
            Self::dyn_attr(self.normal_array.clone(), 3, r.map(|r| r.normal))?,
        )?;
        if let Some(uv) = &self.uv_array {
            g.set_attribute("uv", Self::dyn_attr(uv.clone(), 2, r.and_then(|r| r.uv))?)?;
        }
        if let Some(color) = &self.color_array {
            g.set_attribute(
                "color",
                Self::dyn_attr(color.clone(), 3, r.and_then(|r| r.color))?,
            )?;
        }
        g.set_draw_range(self.draw_range.0, Some(self.draw_range.1))?;
        Ok(g)
    }
}
