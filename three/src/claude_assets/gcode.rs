//! G-code toolpath loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/GCodeLoader.js`
//! (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported (source-level): `GCodeLoader.parse` and the `splitLayer` option
//! (`set_split_layer`). Comment stripping with the JS regex `/;.+/g`
//! (a `;` followed by at least one non-line-terminator character), `\n`
//! line split, `trim().split(/\s+/)` tokenisation, upper-cased command,
//! arguments keyed by the lower-cased first character with `parseFloat` of
//! the remainder (later duplicates win, NaN kept). Commands: `G0`/`G1`
//! linear moves (clone of state, `absolute`/`absoluteExtrusion`, extrusion
//! detection `line.e > state.e`, new layer when extruding at a new Z,
//! `addSegment(state, line)` into `vertex`/`pathVertex`, the JS quirk that
//! the `extruding` flag set on the old state is dropped when `state = line`),
//! `G2`/`G3` (ignored, as in JS), `G90`/`G91` (absolute/relative, reset
//! M82/M83 override), `M82`/`M83` (extrusion override), `G92` (set position
//! x/y/z/e in place); everything else ignored. Output mirrors the JS
//! `Group` named `gcode` with rotation `(-PI/2, 0, 0)` and `LineSegments`
//! children named `layer<i>` with the shared `path` (0xFF0000) and
//! `extruded` (0x00FF00) `LineBasicMaterial`s: per layer extruded then path
//! when `splitLayer`, otherwise one combined extruded and one combined path
//! child both named `layer<layers.length>`.
//!
//! Not ported: `load()`/FileLoader/manager; scene-graph objects (plain
//! records are returned instead). Input is bytes (UTF-8, BOM stripped,
//! lossy) instead of a JS string.
//!
//! Deviations from JS:
//! - Arithmetic is `f64` like JS; positions are narrowed to `f32` when the
//!   `Float32BufferAttribute`s are built. NaN/Infinity values are kept as in
//!   JS, so geometries are not passed through `BufferGeometryData::validate`.
//! - Argument keys use the first Unicode scalar instead of the first UTF-16
//!   code unit (only `x y z e f` are ever read, so results are identical).
//! - Input size is bounded (`GCodeError::Limit`); the attribute scalar limit
//!   of `BufferAttribute::new` also applies.
use std::f64::consts::PI;
use std::fmt;

use crate::claude_assets::archive::decode_text;
use crate::claude_assets::pdb::{is_js_whitespace, js_parse_float, js_trim};
use crate::{BufferAttribute, BufferGeometryData, Color};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GCodeError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
}
impl fmt::Display for GCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "G-code data is truncated"),
            Self::Malformed(m) => write!(f, "malformed G-code data: {m}"),
            Self::Unsupported(m) => write!(f, "unsupported G-code data: {m}"),
            Self::Limit => write!(f, "G-code data exceeds a size limit"),
        }
    }
}
impl std::error::Error for GCodeError {}

const MAX_BYTES: usize = 256 * 1024 * 1024;

/// Mirrors the JS `LineBasicMaterial({ color })` with its `name`.
#[derive(Clone, Debug, PartialEq)]
pub struct GCodeLineMaterial {
    pub name: String,
    /// The hex passed to the JS constructor (sRGB).
    pub color_hex: u32,
    /// `material.color` in linear working space (as `Color.setHex` stores it).
    pub color: Color,
}

/// Mirrors one JS `LineSegments` child.
#[derive(Clone, Debug, PartialEq)]
pub struct GCodeLineSegments {
    /// `'layer' + i`.
    pub name: String,
    /// `position` attribute only (`Float32BufferAttribute`, item size 3).
    pub geometry: BufferGeometryData,
    /// Index into `GCodeResult::materials` (0 = `path`, 1 = `extruded`).
    pub material: usize,
}

/// Mirrors the JS `Group` returned by `parse`.
#[derive(Clone, Debug, PartialEq)]
pub struct GCodeResult {
    /// `'gcode'`.
    pub name: String,
    /// `object.rotation` (Euler XYZ) = `(-PI/2, 0, 0)`.
    pub rotation: [f32; 3],
    /// Shared materials: `[pathMaterial, extrudingMaterial]`.
    pub materials: Vec<GCodeLineMaterial>,
    /// `object.children`, in insertion order.
    pub children: Vec<GCodeLineSegments>,
}

pub const PATH_MATERIAL: usize = 0;
pub const EXTRUDED_MATERIAL: usize = 1;

#[derive(Clone, Copy, Debug, Default)]
struct State {
    x: f64,
    y: f64,
    z: f64,
    e: f64,
    f: f64,
    extruding: bool,
    relative: bool,
    extrusion_override: bool,
    extrusion_relative: bool,
}

struct Layer {
    vertex: Vec<f64>,
    path_vertex: Vec<f64>,
    z: f64,
}

#[derive(Default)]
struct Args {
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
    e: Option<f64>,
    f: Option<f64>,
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JS `data.replace(/;.+/g, '')`.
fn strip_comments(data: &str) -> String {
    let mut out = String::with_capacity(data.len());
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ';' && chars.peek().is_some_and(|&n| !is_line_terminator(n)) {
            while chars.peek().is_some_and(|&n| !is_line_terminator(n)) {
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// `GCodeLoader`: bytes-only parser (no URL/FileLoader/manager).
#[derive(Clone, Copy, Debug, Default)]
pub struct GCodeLoader {
    /// Whether to split layers or not (JS default `false`).
    pub split_layer: bool,
}
impl GCodeLoader {
    pub fn new() -> Self {
        Self { split_layer: false }
    }

    /// JS `loader.splitLayer = value`.
    pub fn set_split_layer(&mut self, value: bool) -> &mut Self {
        self.split_layer = value;
        self
    }

    pub fn parse(&self, data: &[u8]) -> Result<GCodeResult, GCodeError> {
        if data.len() > MAX_BYTES {
            return Err(GCodeError::Limit);
        }
        self.parse_text(&decode_text(data))
    }

    /// JS `parse(data)`.
    pub fn parse_text(&self, data: &str) -> Result<GCodeResult, GCodeError> {
        if data.len() > MAX_BYTES {
            return Err(GCodeError::Limit);
        }
        let mut state = State::default();
        let mut layers: Vec<Layer> = Vec::new();
        // index of currentLayer in `layers`
        let mut current_layer: Option<usize> = None;

        fn new_layer(layers: &mut Vec<Layer>, current: &mut Option<usize>, z: f64) {
            layers.push(Layer {
                vertex: Vec::new(),
                path_vertex: Vec::new(),
                z,
            });
            *current = Some(layers.len() - 1);
        }

        let absolute = |state: &State, v1: f64, v2: f64| if state.relative { v1 + v2 } else { v2 };
        let absolute_extrusion = |state: &State, v1: f64, v2: f64| {
            let relative = if state.extrusion_override {
                state.extrusion_relative
            } else {
                state.relative
            };
            if relative {
                v1 + v2
            } else {
                v2
            }
        };

        let stripped = strip_comments(data);
        for raw in stripped.split('\n') {
            let mut tokens = js_trim(raw)
                .split(is_js_whitespace)
                .filter(|t| !t.is_empty());
            let cmd = tokens.next().unwrap_or("").to_uppercase();

            // Arguments
            let mut args = Args::default();
            for token in tokens {
                let mut chars = token.chars();
                let Some(first) = chars.next() else { continue };
                let key: String = first.to_lowercase().collect();
                let value = js_parse_float(chars.as_str());
                match key.as_str() {
                    "x" => args.x = Some(value),
                    "y" => args.y = Some(value),
                    "z" => args.z = Some(value),
                    "e" => args.e = Some(value),
                    "f" => args.f = Some(value),
                    _ => {}
                }
            }

            match cmd.as_str() {
                // G0/G1 – Linear Movement
                "G0" | "G1" => {
                    let mut line = state; // clone state
                    if let Some(v) = args.x {
                        line.x = absolute(&state, state.x, v);
                    }
                    if let Some(v) = args.y {
                        line.y = absolute(&state, state.y, v);
                    }
                    if let Some(v) = args.z {
                        line.z = absolute(&state, state.z, v);
                    }
                    if let Some(v) = args.e {
                        line.e = absolute_extrusion(&state, state.e, v);
                    }
                    if let Some(v) = args.f {
                        line.f = absolute(&state, state.f, v);
                    }
                    // Layer change detection: extruding at a new Z position.
                    if line.e > state.e {
                        state.extruding = true;
                        let new_z = match current_layer {
                            None => true,
                            Some(i) => line.z != layers[i].z,
                        };
                        if new_z {
                            new_layer(&mut layers, &mut current_layer, line.z);
                        }
                    }
                    // addSegment(state, line)
                    let index = match current_layer {
                        Some(i) => i,
                        None => {
                            new_layer(&mut layers, &mut current_layer, state.z);
                            layers.len() - 1
                        }
                    };
                    let layer = &mut layers[index];
                    let target = if state.extruding {
                        &mut layer.vertex
                    } else {
                        &mut layer.path_vertex
                    };
                    target.extend([state.x, state.y, state.z, line.x, line.y, line.z]);
                    state = line;
                }
                // G2/G3 - Arc Movement: not supported by the JS either.
                "G2" | "G3" => {}
                // G90: Set to Absolute Positioning
                "G90" => {
                    state.relative = false;
                    state.extrusion_override = false;
                }
                // G91: Set to Relative Positioning
                "G91" => {
                    state.relative = true;
                    state.extrusion_override = false;
                }
                // M82: E axis absolute, independent of the other axes
                "M82" => {
                    state.extrusion_override = true;
                    state.extrusion_relative = false;
                }
                // M83: E axis relative, independent of the other axes
                "M83" => {
                    state.extrusion_override = true;
                    state.extrusion_relative = true;
                }
                // G92: Set Position
                "G92" => {
                    state.x = args.x.unwrap_or(state.x);
                    state.y = args.y.unwrap_or(state.y);
                    state.z = args.z.unwrap_or(state.z);
                    state.e = args.e.unwrap_or(state.e);
                }
                _ => {}
            }
        }

        let materials = vec![
            GCodeLineMaterial {
                name: "path".into(),
                color_hex: 0xFF0000,
                color: Color::hex(0xFF0000),
            },
            GCodeLineMaterial {
                name: "extruded".into(),
                color_hex: 0x00FF00,
                color: Color::hex(0x00FF00),
            },
        ];

        fn add_object(
            children: &mut Vec<GCodeLineSegments>,
            vertex: &[f64],
            extruding: bool,
            i: usize,
        ) -> Result<(), GCodeError> {
            let values: Vec<f32> = vertex.iter().map(|&v| v as f32).collect();
            let mut geometry = BufferGeometryData::new();
            geometry
                .set_attribute(
                    "position",
                    BufferAttribute::new(values, 3, false).map_err(|_| GCodeError::Limit)?,
                )
                .map_err(|_| GCodeError::Limit)?;
            children.push(GCodeLineSegments {
                name: format!("layer{i}"),
                geometry,
                material: if extruding {
                    EXTRUDED_MATERIAL
                } else {
                    PATH_MATERIAL
                },
            });
            Ok(())
        }

        let mut children = Vec::new();
        if self.split_layer {
            for (i, layer) in layers.iter().enumerate() {
                add_object(&mut children, &layer.vertex, true, i)?;
                add_object(&mut children, &layer.path_vertex, false, i)?;
            }
        } else {
            let mut vertex = Vec::new();
            let mut path_vertex = Vec::new();
            for layer in &layers {
                vertex.extend_from_slice(&layer.vertex);
                path_vertex.extend_from_slice(&layer.path_vertex);
            }
            add_object(&mut children, &vertex, true, layers.len())?;
            add_object(&mut children, &path_vertex, false, layers.len())?;
        }

        Ok(GCodeResult {
            name: "gcode".into(),
            rotation: [(-PI / 2.0) as f32, 0.0, 0.0],
            materials,
            children,
        })
    }
}
