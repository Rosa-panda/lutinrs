//! LDraw (`.ldr`, `.dat`, `.mpd`) loader, source-level port of Three.js r188
//! `examples/jsm/loaders/LDrawLoader.js` (commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
//!
//! Ported (same branches, defaults and output order as the JS):
//! - `LineParser` (byte-indexed; spaces and tabs are the only separators, as
//!   in JS, so token contents are identical).
//! - `LDrawParsedCache.parse`: line types 0 to 5; meta commands `!LDRAW_ORG`,
//!   `!COLOUR`, `!CATEGORY`, `!KEYWORDS`, `FILE` (packed MPD files; every
//!   `0 FILE` after line 1 starts embedded-file collection, later ones are
//!   matched with the literal prefix `"0 FILE "` like the JS), `BFC`
//!   (`CERTIFY`/`NOCERTIFY`/`CW`/`CCW`/`INVERTNEXT`/`CLIP`/`NOCLIP`), `STEP`,
//!   `Author:`; `s/` and `48/` subfolder prefixes and the file map; `cloneResult`
//!   (including the r188 quirk that cloned faces lose `doubleSided`, while the
//!   copied `totalFaces` still counts them twice, leaving a zero tail in the
//!   position/normal buffers); `getData`/`ensureDataLoaded`/`setData`.
//! - `fetchData` path search: parts/, p/, models/, as is, "relative", then the
//!   same five again lower-cased, then the lower-cased name once more (12
//!   candidates, duplicates kept), each prefixed with the parts library path.
//!   See [`LDrawLoader::candidate_paths`]. Fetching is replaced by the
//!   resolver closure given to [`LDrawLoader::parse`]; the first candidate it
//!   answers with `Some(bytes)` is decoded (BOM stripped, lossy UTF-8).
//! - `parseColorMetaDirective` into [`LDrawMaterial`] records (code, name,
//!   colour, edge colour or edge colour code, `ALPHA`, `LUMINANCE` including the
//!   bare-number and `LUMINANCEnnn` forms, finish types CHROME, PEARLESCENT,
//!   RUBBER, MATTE_METALLIC, METAL, `MATERIAL` skipped to end), the edge
//!   `LineBasicMaterial` and conditional-edge material records, sRGB hex colour
//!   decoding (`#RGB`, `#RRGGBB`, `0x` prefix) into linear working space.
//! - Material library: `setMaterials`, `clearMaterials`, `addMaterials`,
//!   `addMaterial` (first code wins), `addDefaultMaterials`, `getMaterial`
//!   (including `0x2RRGGBB` direct colours), `getMainMaterial`,
//!   `getMainEdgeMaterial`, `setFileMap`, `preloadMaterials` (from text).
//! - `LDrawPartsGeometryCache.processIntoMesh`/`processInfoSubobjects`/
//!   `loadModel`/`parseModel`: non-primitive sub-files become child groups
//!   (decomposed matrix, name, step flag, colour code, material pass),
//!   primitives are flattened into the parent with `applyMatrix4`, colour code
//!   pass-through (16 faces, 24 edges), `getMaterialFromCode`, and BFC winding
//!   reversal when `determinant < 0` differs from `INVERTNEXT`; parts cache
//!   for `Part`/`Unofficial_Part` types; failures inside `loadModel` are
//!   skipped with a warning exactly where the JS `.catch` is.
//! - `generateFaceNormals`, `smoothNormals` (vertex/edge hashing with
//!   `~~(v * (1 + 1e-10) * 1e2)`, hard edges from line segments, ray
//!   sub-segment test when more than one face colour code is seen, 0.25
//!   face-normal dot threshold, shared-normal wrapper merging, insertion-ordered
//!   half-edge map with deletion during iteration).
//! - `createObject`: stable sort by colour code string, quad split
//!   `[0,1,2,0,2,3]`, double-sided back faces (reversed order, negated
//!   normals), groups per colour run with the material (or pending colour
//!   code) slot list, `control0`/`control1`/`direction` attributes for
//!   conditional lines.
//! - `applyMaterialsToMesh` (scoped and final passes, missing-colour
//!   material), `computeBuildingSteps`, root `userData.fileName = ''`.
//!
//! Not ported:
//! - `load`, `loadAsync`, `FileLoader`, manager, request headers, cache and
//!   `preloadMaterials(url)` fetching (use [`LDrawLoader::preload_materials`]
//!   with text). `load()` called `addDefaultMaterials()` first; `parse()`
//!   does not, so call [`LDrawLoader::add_default_materials`] to get the same
//!   behaviour as `load()`.
//! - `setConditionalLineMaterial` and the `LDrawConditionalLineMaterial`
//!   shader: conditional-edge materials are plain records. The JS throws when
//!   no conditional material type was set; this port always behaves as if one
//!   was set (also for the missing-colour conditional material).
//! - three.js object types: groups, meshes, line segments and materials are
//!   the record types below, not crate scene types. Material identity
//!   (`edgeMaterialCache`/`conditionalEdgeMaterialCache` WeakMaps) is replaced
//!   by arena indices: every [`LDrawMaterial`] owns its edge record, which
//!   owns its conditional record; an `EDGE <code>` reference copies the
//!   referenced material's edge record by value.
//!
//! Deviations from the JS:
//! - Synchronous and depth-first in subobject order; the JS resolves
//!   sub-file promises concurrently, so first-code-wins library insertion
//!   order may differ there. Self-referencing files deadlock or recurse
//!   forever in JS; here they stop at a depth limit with [`LDrawError::Limit`].
//! - The parse and parts caches and material library additions made while
//!   parsing live for one `parse` call only (the JS loader keeps them across
//!   calls and mutates its own library).
//! - Non-finite numbers in line types 1 to 5 (JS `parseFloat` giving NaN)
//!   are rejected with [`LDrawError::NonFinite`] instead of producing NaN
//!   geometry; geometry is validated.
//! - Size/count limits (text size, total fetched bytes, element count,
//!   output scalars, recursion depth, 1024 material groups per object from
//!   `BufferGeometryData`) return [`LDrawError::Limit`], which is never
//!   swallowed by the `loadModel` skip.
//! - `console.warn` messages are collected in [`LDrawGroup::warnings`].
//! - Colour codes sort by UTF-8 byte order (JS: UTF-16 code units); equal for
//!   all non-astral text.
//! - `Matrix4.decompose` includes the zero-determinant branch (scale 1,
//!   identity rotation) recalled from r188 core; `Math.pow` vs `powf` in the
//!   sRGB transfer may differ in the last ulp.
//! - JS object keys: a colour definition without `CODE` is stored under
//!   the key `"null"`, as the JS does; prototype-property keys are ignored.
use crate::claude_assets::archive::decode_text;
use crate::{AttributeError, BufferAttribute, BufferGeometryData};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

const MAIN_COLOUR_CODE: &str = "16";
const MAIN_EDGE_COLOUR_CODE: &str = "24";
/// `Loader.DEFAULT_MATERIAL_NAME`.
pub const DEFAULT_MATERIAL_NAME: &str = "__DEFAULT";

const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 256 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
const MAX_GROUP_DEPTH: usize = 512;
const MAX_ELEMENTS: usize = 8_000_000;
const MAX_OUTPUT_SCALARS: usize = 64 * 1024 * 1024;
const MAX_SCALARS: usize = 16_777_216;
const MAX_MATERIALS: usize = 1_000_000;
const MAX_WARNINGS: usize = 1024;

/// Errors of [`LDrawLoader`].
#[derive(Clone, Debug, PartialEq)]
pub enum LDrawError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    /// JS: `Unknown line type "<token>" at line <n>.`
    UnknownLineType {
        token: String,
        line: usize,
    },
    /// JS errors thrown by `parseColorMetaDirective`.
    Material {
        reason: &'static str,
        line: Option<usize>,
    },
    /// A number in line types 1 to 5 is not finite (JS would keep NaN).
    NonFinite {
        line: usize,
    },
    /// JS: `Subobject "<name>" could not be loaded.` (name lower-cased, as JS).
    NotFound(String),
    Attribute(AttributeError),
}
impl fmt::Display for LDrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "LDraw: truncated input"),
            Self::Malformed(m) => write!(f, "LDraw: malformed input: {m}"),
            Self::Unsupported(m) => write!(f, "LDraw: unsupported: {m}"),
            Self::Limit => write!(f, "LDraw: size or count limit exceeded"),
            Self::UnknownLineType { token, line } => {
                write!(f, "LDraw: unknown line type \"{token}\" at line {line}")
            }
            Self::Material {
                reason,
                line: Some(l),
            } => write!(f, "LDraw: {reason} at line {l}"),
            Self::Material { reason, line: None } => write!(f, "LDraw: {reason}"),
            Self::NonFinite { line } => write!(f, "LDraw: non-finite number at line {line}"),
            Self::NotFound(name) => write!(f, "LDraw: subobject \"{name}\" could not be loaded"),
            Self::Attribute(e) => write!(f, "LDraw: {e}"),
        }
    }
}
impl std::error::Error for LDrawError {}
impl From<AttributeError> for LDrawError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

// ---------------------------------------------------------------- records

/// Surface finish tag (`FINISH_TYPE_*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LDrawFinish {
    #[default]
    Default,
    Chrome,
    Pearlescent,
    Rubber,
    MatteMetallic,
    Metal,
}

/// Mirrors the r188 `LDrawConditionalLineMaterial` instance created by
/// `parseColorMetaDirective` (shader not ported).
#[derive(Clone, Debug, PartialEq)]
pub struct LDrawConditionalLineMaterial {
    pub name: String,
    /// `userData.code`.
    pub code: Option<String>,
    /// Linear working-space colour.
    pub color: [f32; 3],
    pub opacity: f32,
    pub transparent: bool,
    pub depth_write: bool,
    pub fog: bool,
}

/// Mirrors the edge `LineBasicMaterial` of a colour definition.
#[derive(Clone, Debug, PartialEq)]
pub struct LDrawEdgeMaterial {
    pub name: String,
    /// `userData.code`.
    pub code: Option<String>,
    pub color: [f32; 3],
    pub opacity: f32,
    pub transparent: bool,
    pub depth_write: bool,
    /// `conditionalEdgeMaterialCache.get(edgeMaterial)`.
    pub conditional: Option<LDrawConditionalLineMaterial>,
}

/// Mirrors the `MeshStandardMaterial` of a colour definition, with the
/// `edgeMaterialCache` entry held by value.
#[derive(Clone, Debug, PartialEq)]
pub struct LDrawMaterial {
    pub name: String,
    /// `userData.code`.
    pub code: Option<String>,
    pub finish: LDrawFinish,
    pub color: [f32; 3],
    pub emissive: [f32; 3],
    pub roughness: f32,
    pub metalness: f32,
    pub opacity: f32,
    pub transparent: bool,
    pub depth_write: bool,
    pub polygon_offset: bool,
    pub polygon_offset_factor: f32,
    /// `edgeMaterialCache.get(material)`.
    pub edge: LDrawEdgeMaterial,
}

/// One entry of an object's material array. Indices point into
/// [`LDrawGroup::materials`] of the root returned by [`LDrawLoader::parse`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LDrawMaterialSlot {
    /// A colour code string kept as a placeholder until a parent scope's
    /// materials are applied (the JS keeps the string in the array).
    Pending(String),
    /// The mesh material itself.
    Mesh(usize),
    /// The edge material of that material.
    Edge(usize),
    /// The conditional-edge material of that material's edge material.
    ConditionalEdge(usize),
}

/// Mirrors a `Mesh`, `LineSegments` or `ConditionalLineSegments` made by
/// `createObject`. One slot corresponds to the JS single-material form.
#[derive(Clone, Debug, PartialEq)]
pub struct LDrawPrimitive {
    pub geometry: BufferGeometryData,
    pub materials: Vec<LDrawMaterialSlot>,
}

/// Child of a [`LDrawGroup`], in `children` order.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum LDrawObject {
    Group(LDrawGroup),
    Mesh(LDrawPrimitive),
    LineSegments(LDrawPrimitive),
    /// `isConditionalLine`; geometry has `control0`, `control1`, `direction`.
    ConditionalLineSegments(LDrawPrimitive),
}

/// `Group.userData` fields set by the loader (`None` where JS leaves the
/// property undefined).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LDrawGroupUserData {
    pub category: Option<String>,
    pub keywords: Option<Vec<String>>,
    pub author: Option<String>,
    /// `userData.type` (`!LDRAW_ORG`, default `Model`).
    pub ldraw_type: String,
    pub file_name: Option<String>,
    pub starting_building_step: Option<bool>,
    pub color_code: Option<String>,
    pub building_step: Option<usize>,
    pub num_building_steps: Option<usize>,
}

/// Mirrors a three.js `Group` built by the loader.
#[derive(Clone, Debug, PartialEq)]
pub struct LDrawGroup {
    pub name: String,
    pub position: [f64; 3],
    /// `x, y, z, w`.
    pub quaternion: [f64; 4],
    pub scale: [f64; 3],
    pub user_data: LDrawGroupUserData,
    pub children: Vec<LDrawObject>,
    /// Material arena referenced by every slot in the tree; filled on the
    /// root returned by `parse` only.
    pub materials: Vec<LDrawMaterial>,
    /// Collected `console.warn` messages; root only.
    pub warnings: Vec<String>,
}
impl Default for LDrawGroup {
    fn default() -> Self {
        Self {
            name: String::new(),
            position: [0.0; 3],
            quaternion: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            user_data: LDrawGroupUserData::default(),
            children: Vec::new(),
            materials: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- JS helpers

fn is_js_ws(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{A}' | '\u{B}' | '\u{C}' | '\u{D}' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}
fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_ws)
}
/// `String.prototype.substring` with clamping and swapping.
fn js_substring(s: &str, a: usize, b: usize) -> &str {
    let len = s.len();
    let (a, b) = (a.min(len), b.min(len));
    let (a, b) = if a > b { (b, a) } else { (a, b) };
    s.get(a..b).unwrap_or("")
}
/// Global `parseFloat`: longest numeric prefix, NaN when none.
fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(is_js_ws);
    let b = t.as_bytes();
    let mut i = 0;
    let mut negative = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        negative = b[i] == b'-';
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - digits_start;
    if i < b.len() && b[i] == b'.' {
        let dot = i;
        i += 1;
        let frac_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        digits += i - frac_start;
        if digits == 0 {
            i = dot;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    t[..i].parse::<f64>().unwrap_or(f64::NAN)
}
/// Global `parseInt` with no radix; `None` stands for NaN.
fn js_parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start_matches(is_js_ws);
    let b = t.as_bytes();
    let mut i = 0;
    let mut sign = 1.0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        if b[i] == b'-' {
            sign = -1.0;
        }
        i += 1;
    }
    let mut radix = 10u32;
    if i + 1 < b.len() && b[i] == b'0' && (b[i + 1] == b'x' || b[i + 1] == b'X') {
        radix = 16;
        i += 2;
    }
    let mut value = 0.0f64;
    let mut any = false;
    while i < b.len() {
        let Some(d) = (b[i] as char).to_digit(radix) else {
            break;
        };
        value = value * f64::from(radix) + f64::from(d);
        any = true;
        i += 1;
    }
    any.then_some(sign * value)
}
/// `ToInt32` as applied by `~~`.
fn to_int32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    let m = x.trunc().rem_euclid(4_294_967_296.0);
    let m = if m >= 2_147_483_648.0 {
        m - 4_294_967_296.0
    } else {
        m
    };
    m as i32
}

type V3 = [f64; 3];
fn v_sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v_dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v_cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn v_add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn v_scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// `Vector3.normalize`: `divideScalar(length() || 1)` = `multiplyScalar(1 / d)`.
fn v_normalize(a: V3) -> V3 {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let d = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    v_scale(a, 1.0 / d)
}
/// `Vector3.applyMatrix4` (column-major elements).
fn apply_matrix4(v: V3, e: &[f64; 16]) -> V3 {
    let [x, y, z] = v;
    let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
    [
        (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
        (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
        (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
    ]
}
/// `Matrix4.determinant`.
fn determinant(te: &[f64; 16]) -> f64 {
    let (n11, n12, n13, n14) = (te[0], te[4], te[8], te[12]);
    let (n21, n22, n23, n24) = (te[1], te[5], te[9], te[13]);
    let (n31, n32, n33, n34) = (te[2], te[6], te[10], te[14]);
    let (n41, n42, n43, n44) = (te[3], te[7], te[11], te[15]);
    let t11 = n23 * n34 - n24 * n33;
    let t12 = n22 * n34 - n24 * n32;
    let t13 = n22 * n33 - n23 * n32;
    let t21 = n21 * n34 - n24 * n31;
    let t22 = n21 * n33 - n23 * n31;
    let t23 = n21 * n32 - n22 * n31;
    n11 * (n42 * t11 - n43 * t12 + n44 * t13) - n12 * (n41 * t11 - n43 * t21 + n44 * t22)
        + n13 * (n41 * t12 - n42 * t21 + n44 * t23)
        - n14 * (n41 * t13 - n42 * t22 + n43 * t23)
}
/// `Matrix4.decompose` and `Quaternion.setFromRotationMatrix`.
fn decompose(te: &[f64; 16]) -> (V3, [f64; 4], V3) {
    let position = [te[12], te[13], te[14]];
    let det = determinant(te);
    if det == 0.0 {
        return (position, [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
    }
    let len = |a: f64, b: f64, c: f64| (a * a + b * b + c * c).sqrt();
    let mut sx = len(te[0], te[1], te[2]);
    let sy = len(te[4], te[5], te[6]);
    let sz = len(te[8], te[9], te[10]);
    if det < 0.0 {
        sx = -sx;
    }
    let mut m = *te;
    let (ix, iy, iz) = (1.0 / sx, 1.0 / sy, 1.0 / sz);
    for k in 0..3 {
        m[k] *= ix;
        m[4 + k] *= iy;
        m[8 + k] *= iz;
    }
    let (m11, m12, m13) = (m[0], m[4], m[8]);
    let (m21, m22, m23) = (m[1], m[5], m[9]);
    let (m31, m32, m33) = (m[2], m[6], m[10]);
    let trace = m11 + m22 + m33;
    let q = if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    };
    (position, q, [sx, sy, sz])
}

fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.0773993808
    } else {
        (c * 0.9478672986 + 0.0521327014).powf(2.4)
    }
}
/// `Color.setStyle(style, SRGBColorSpace)` for the hex forms the loader can
/// reach; anything else leaves the colour unchanged with a warning, as JS.
fn set_style(style: &str, current: V3, warnings: &mut Vec<String>) -> V3 {
    if let Some(hex) = style
        .strip_prefix('#')
        .filter(|h| !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        let digit = |i: usize| f64::from((hex.as_bytes()[i] as char).to_digit(16).unwrap_or(0));
        match hex.len() {
            3 => {
                return [
                    srgb_to_linear(digit(0) / 15.0),
                    srgb_to_linear(digit(1) / 15.0),
                    srgb_to_linear(digit(2) / 15.0),
                ]
            }
            6 => {
                let v = u32::from_str_radix(hex, 16).unwrap_or(0);
                let c = |s: u32| srgb_to_linear(f64::from((v >> s) & 255) / 255.0);
                return [c(16), c(8), c(0)];
            }
            _ => {
                push_warning(warnings, format!("THREE.Color: Invalid hex color {style}"));
                return current;
            }
        }
    }
    if !style.is_empty() {
        push_warning(warnings, format!("THREE.Color: Unknown color {style}"));
    }
    current
}
fn f32x3(v: V3) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}
fn push_warning(warnings: &mut Vec<String>, w: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(w);
    }
}
fn lower(s: &str) -> String {
    s.to_lowercase()
}
fn code_key(code: &Option<String>) -> &str {
    code.as_deref().unwrap_or("null")
}
fn is_part_type(t: &str) -> bool {
    t == "Part" || t == "Unofficial_Part"
}
fn is_primitive_type(t: &str) -> bool {
    t.to_lowercase().contains("primitive") || t == "Subpart"
}

// ---------------------------------------------------------------- LineParser

/// Port of the r188 `LineParser` tokenizer (spaces and tabs separate tokens).
#[derive(Clone, Debug)]
pub struct LineParser<'a> {
    line: &'a str,
    line_length: usize,
    current_char_index: usize,
    current_char: u8,
    line_number: Option<usize>,
}
impl<'a> LineParser<'a> {
    pub fn new(line: &'a str, line_number: Option<usize>) -> Self {
        Self {
            line,
            line_length: line.len(),
            current_char_index: 0,
            current_char: b' ',
            line_number,
        }
    }
    /// Last byte examined (`currentChar`).
    pub fn current_char(&self) -> u8 {
        self.current_char
    }
    pub fn seek_non_space(&mut self) {
        let b = self.line.as_bytes();
        while self.current_char_index < self.line_length {
            self.current_char = b[self.current_char_index];
            if self.current_char != b' ' && self.current_char != b'\t' {
                return;
            }
            self.current_char_index += 1;
        }
    }
    pub fn get_token(&mut self) -> &'a str {
        let b = self.line.as_bytes();
        let pos0 = self.current_char_index;
        self.current_char_index += 1;
        while self.current_char_index < self.line_length {
            self.current_char = b[self.current_char_index];
            if self.current_char == b' ' || self.current_char == b'\t' {
                break;
            }
            self.current_char_index += 1;
        }
        let pos1 = self.current_char_index;
        self.seek_non_space();
        js_substring(self.line, pos0, pos1)
    }
    /// `getVector` with JS `parseFloat` per component (NaN when not numeric).
    pub fn get_vector(&mut self) -> [f64; 3] {
        let x = js_parse_float(self.get_token());
        let y = js_parse_float(self.get_token());
        let z = js_parse_float(self.get_token());
        [x, y, z]
    }
    pub fn get_remaining_string(&self) -> &'a str {
        js_substring(self.line, self.current_char_index, self.line_length)
    }
    pub fn is_at_the_end(&self) -> bool {
        self.current_char_index >= self.line_length
    }
    pub fn set_to_end(&mut self) {
        self.current_char_index = self.line_length;
    }
    pub fn get_line_number_string(&self) -> String {
        self.line_number
            .map_or_else(String::new, |n| format!(" at line {n}"))
    }
}

// ---------------------------------------------------------------- material store

#[derive(Clone, Debug, Default)]
struct MaterialStore {
    arena: Vec<LDrawMaterial>,
    /// `loader.materials` (arena indices, insertion order).
    order: Vec<usize>,
    /// `loader.materialLibrary`.
    library: BTreeMap<String, usize>,
    warnings: Vec<String>,
}
impl MaterialStore {
    fn push(&mut self, m: LDrawMaterial) -> Result<usize, LDrawError> {
        if self.arena.len() >= MAX_MATERIALS {
            return Err(LDrawError::Limit);
        }
        self.arena.push(m);
        Ok(self.arena.len() - 1)
    }
    fn add_material(&mut self, idx: usize) {
        let key = code_key(&self.arena[idx].code).to_string();
        if !self.library.contains_key(&key) {
            self.order.push(idx);
            self.library.insert(key, idx);
        }
    }
    fn get_material(&mut self, code: &str) -> Result<Option<usize>, LDrawError> {
        if let Some(color) = code.strip_prefix("0x2") {
            let directive = format!("Direct_Color_{color} CODE -1 VALUE #{color} EDGE #{color}");
            let mut lp = LineParser::new(&directive, None);
            return self.parse_color_meta_directive(&mut lp).map(Some);
        }
        Ok(self.library.get(code).copied())
    }
    fn parse_color_meta_directive(&mut self, lp: &mut LineParser<'_>) -> Result<usize, LDrawError> {
        let line = lp.line_number;
        let err = |reason| LDrawError::Material { reason, line };
        let mut code: Option<String> = None;
        let mut fill_color = "#FF00FF".to_string();
        let mut edge_color = "#FF00FF".to_string();
        let mut alpha = 1.0f64;
        let mut is_transparent = false;
        let mut luminance = 0.0f64;
        let mut finish = LDrawFinish::Default;
        let mut edge_material: Option<LDrawEdgeMaterial> = None;
        let parse_luminance = |token: &str| -> Option<f64> {
            let lum = match token.strip_prefix("LUMINANCE") {
                Some(rest) => js_parse_int(rest),
                None => js_parse_int(token),
            }?;
            Some((lum / 255.0).clamp(0.0, 1.0))
        };
        let name = lp.get_token().to_string();
        if name.is_empty() {
            return Err(err("material name was expected after \"!COLOUR tag"));
        }
        loop {
            let token = lp.get_token();
            if token.is_empty() {
                break;
            }
            if let Some(l) = parse_luminance(token) {
                luminance = l;
                continue;
            }
            match token.to_uppercase().as_str() {
                "CODE" => code = Some(lp.get_token().to_string()),
                "VALUE" => {
                    let t = lp.get_token();
                    if let Some(rest) = t.strip_prefix("0x") {
                        fill_color = format!("#{rest}");
                    } else if t.starts_with('#') {
                        fill_color = t.to_string();
                    } else {
                        return Err(err("invalid color while parsing material"));
                    }
                }
                "EDGE" => {
                    let t = lp.get_token();
                    if let Some(rest) = t.strip_prefix("0x") {
                        edge_color = format!("#{rest}");
                    } else if t.starts_with('#') {
                        edge_color = t.to_string();
                    } else {
                        edge_color = t.to_string();
                        let Some(idx) = self.get_material(t)? else {
                            return Err(err("invalid edge color while parsing material"));
                        };
                        edge_material = Some(self.arena[idx].edge.clone());
                    }
                }
                "ALPHA" => {
                    let Some(a) = js_parse_int(lp.get_token()) else {
                        return Err(err("invalid alpha value in material definition"));
                    };
                    alpha = (a / 255.0).clamp(0.0, 1.0);
                    if alpha < 1.0 {
                        is_transparent = true;
                    }
                }
                "LUMINANCE" => match parse_luminance(lp.get_token()) {
                    Some(l) => luminance = l,
                    None => return Err(err("invalid luminance value in material definition")),
                },
                "CHROME" => finish = LDrawFinish::Chrome,
                "PEARLESCENT" => finish = LDrawFinish::Pearlescent,
                "RUBBER" => finish = LDrawFinish::Rubber,
                "MATTE_METALLIC" => finish = LDrawFinish::MatteMetallic,
                "METAL" => finish = LDrawFinish::Metal,
                "MATERIAL" => lp.set_to_end(),
                _ => return Err(err("unknown token while parsing material")),
            }
        }
        let (roughness, metalness) = match finish {
            LDrawFinish::Default => (0.3, 0.0),
            LDrawFinish::Pearlescent => (0.3, 0.25),
            LDrawFinish::Chrome => (0.0, 1.0),
            LDrawFinish::Rubber => (0.9, 0.0),
            LDrawFinish::MatteMetallic => (0.8, 0.4),
            LDrawFinish::Metal => (0.2, 0.85),
        };
        let color = set_style(&fill_color, [1.0; 3], &mut self.warnings);
        let emissive = if luminance != 0.0 {
            v_scale(
                set_style(&fill_color, [0.0; 3], &mut self.warnings),
                luminance,
            )
        } else {
            [0.0; 3]
        };
        let edge = match edge_material {
            Some(e) => e,
            None => {
                let edge_rgb = set_style(&edge_color, [1.0; 3], &mut self.warnings);
                let cond_rgb = set_style(&edge_color, [1.0; 3], &mut self.warnings);
                LDrawEdgeMaterial {
                    name: format!("{name} - Edge"),
                    code: code.clone(),
                    color: f32x3(edge_rgb),
                    opacity: alpha as f32,
                    transparent: is_transparent,
                    depth_write: !is_transparent,
                    conditional: Some(LDrawConditionalLineMaterial {
                        name: format!("{name} - Conditional Edge"),
                        code: code.clone(),
                        color: f32x3(cond_rgb),
                        opacity: alpha as f32,
                        transparent: is_transparent,
                        depth_write: !is_transparent,
                        fog: true,
                    }),
                }
            }
        };
        let material = LDrawMaterial {
            name,
            code,
            finish,
            color: f32x3(color),
            emissive: f32x3(emissive),
            roughness,
            metalness,
            opacity: alpha as f32,
            transparent: is_transparent,
            depth_write: !is_transparent,
            polygon_offset: true,
            polygon_offset_factor: 1.0,
            edge,
        };
        let idx = self.push(material)?;
        self.add_material(idx);
        Ok(idx)
    }
}

// ---------------------------------------------------------------- loader

/// Port of the r188 `LDrawLoader` (parsing only; see module docs).
#[derive(Clone, Debug)]
pub struct LDrawLoader {
    store: MaterialStore,
    file_map: BTreeMap<String, String>,
    /// `smoothNormals` (default `true`).
    pub smooth_normals: bool,
    parts_library_path: String,
}
impl Default for LDrawLoader {
    fn default() -> Self {
        Self::new()
    }
}
impl LDrawLoader {
    pub fn new() -> Self {
        Self {
            store: MaterialStore::default(),
            file_map: BTreeMap::new(),
            smooth_normals: true,
            parts_library_path: String::new(),
        }
    }
    /// `missingColorMaterial` with its edge and conditional-edge records.
    pub fn missing_color_material() -> LDrawMaterial {
        let magenta = f32x3(set_style("#FF00FF", [1.0; 3], &mut Vec::new()));
        LDrawMaterial {
            name: DEFAULT_MATERIAL_NAME.to_string(),
            code: None,
            finish: LDrawFinish::Default,
            color: magenta,
            emissive: [0.0; 3],
            roughness: 0.3,
            metalness: 0.0,
            opacity: 1.0,
            transparent: false,
            depth_write: true,
            polygon_offset: false,
            polygon_offset_factor: 0.0,
            edge: LDrawEdgeMaterial {
                name: DEFAULT_MATERIAL_NAME.to_string(),
                code: None,
                color: magenta,
                opacity: 1.0,
                transparent: false,
                depth_write: true,
                conditional: Some(LDrawConditionalLineMaterial {
                    name: DEFAULT_MATERIAL_NAME.to_string(),
                    code: None,
                    color: magenta,
                    opacity: 1.0,
                    transparent: false,
                    depth_write: true,
                    fog: true,
                }),
            },
        }
    }
    pub fn set_parts_library_path(&mut self, path: &str) -> &mut Self {
        self.parts_library_path = path.to_string();
        self
    }
    pub fn parts_library_path(&self) -> &str {
        &self.parts_library_path
    }
    pub fn set_smooth_normals(&mut self, smooth: bool) -> &mut Self {
        self.smooth_normals = smooth;
        self
    }
    /// `setFileMap`: referenced name -> path (a non-empty entry replaces the
    /// `s/`/`48/` prefixing; the path search still runs on the result).
    pub fn set_file_map(&mut self, file_map: BTreeMap<String, String>) -> &mut Self {
        self.file_map = file_map;
        self
    }
    /// `setMaterials`: clears the library, then adds in order.
    pub fn set_materials(
        &mut self,
        materials: Vec<LDrawMaterial>,
    ) -> Result<&mut Self, LDrawError> {
        self.clear_materials();
        self.add_materials(materials)
    }
    pub fn clear_materials(&mut self) -> &mut Self {
        self.store = MaterialStore::default();
        self
    }
    pub fn add_materials(
        &mut self,
        materials: Vec<LDrawMaterial>,
    ) -> Result<&mut Self, LDrawError> {
        for m in materials {
            self.add_material(m)?;
        }
        Ok(self)
    }
    /// `addMaterial`: ignored when the code is already in the library.
    pub fn add_material(&mut self, material: LDrawMaterial) -> Result<&mut Self, LDrawError> {
        if !self.store.library.contains_key(code_key(&material.code)) {
            let idx = self.store.push(material)?;
            self.store.add_material(idx);
        }
        Ok(self)
    }
    /// `addDefaultMaterials` (Main_Colour 16 and Edge_Colour 24).
    pub fn add_default_materials(&mut self) -> Result<&mut Self, LDrawError> {
        self.parse_color_meta_directive("Main_Colour CODE 16 VALUE #FF8080 EDGE #333333")?;
        self.parse_color_meta_directive("Edge_Colour CODE 24 VALUE #A0A0A0 EDGE #333333")?;
        Ok(self)
    }
    /// `preloadMaterials` applied to already fetched text (e.g. LDConfig.ldr).
    pub fn preload_materials(&mut self, text: &str) -> Result<&mut Self, LDrawError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(LDrawError::Limit);
        }
        for line in text.split(['\n', '\r']) {
            if let Some(directive) = line.strip_prefix("0 !COLOUR") {
                let mut lp = LineParser::new(directive, None);
                self.store.parse_color_meta_directive(&mut lp)?;
            }
        }
        Ok(self)
    }
    /// `parseColorMetaDirective` on a directive without the `0 !COLOUR`
    /// prefix; the material is also added to the library (first code wins).
    pub fn parse_color_meta_directive(
        &mut self,
        directive: &str,
    ) -> Result<LDrawMaterial, LDrawError> {
        let mut lp = LineParser::new(directive, None);
        let idx = self.store.parse_color_meta_directive(&mut lp)?;
        Ok(self.store.arena[idx].clone())
    }
    /// `getMaterial` (`0x2RRGGBB` direct colours are created on demand).
    pub fn get_material(&mut self, color_code: &str) -> Result<Option<LDrawMaterial>, LDrawError> {
        Ok(self
            .store
            .get_material(color_code)?
            .map(|i| self.store.arena[i].clone()))
    }
    pub fn get_main_material(&mut self) -> Result<Option<LDrawMaterial>, LDrawError> {
        self.get_material(MAIN_COLOUR_CODE)
    }
    pub fn get_main_edge_material(&mut self) -> Result<Option<LDrawEdgeMaterial>, LDrawError> {
        Ok(self.get_material(MAIN_EDGE_COLOUR_CODE)?.map(|m| m.edge))
    }
    /// `loader.materials` in insertion order.
    pub fn materials(&self) -> Vec<&LDrawMaterial> {
        self.store
            .order
            .iter()
            .map(|&i| &self.store.arena[i])
            .collect()
    }
    /// Library names tried by `fetchData` for a referenced sub-file, in order,
    /// each prefixed with the parts library path (duplicates kept).
    pub fn candidate_paths(&self, file_name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut name = file_name.to_string();
        let mut tried_lower_case = false;
        let mut state = 0u8;
        while state != 6 {
            let mut url = name.clone();
            match state {
                3 => state += 1,
                0 => {
                    url = format!("parts/{url}");
                    state += 1;
                }
                1 => {
                    url = format!("p/{url}");
                    state += 1;
                }
                2 => {
                    url = format!("models/{url}");
                    state += 1;
                }
                4 => {
                    let dir = name.rfind('/').map_or("", |i| &name[..=i]);
                    url = format!("{dir}{url}");
                    state += 1;
                }
                _ => {
                    if tried_lower_case {
                        state = 6;
                    } else {
                        name = lower(&name);
                        url = name.clone();
                        tried_lower_case = true;
                        state = 0;
                    }
                }
            }
            out.push(format!("{}{url}", self.parts_library_path));
        }
        out
    }
    /// `parse(text)`: builds the model, applies the final material pass with
    /// the library and computes building steps. `resolver` receives each
    /// candidate path of [`candidate_paths`](Self::candidate_paths) for
    /// sub-files that are not embedded in the text.
    pub fn parse(
        &self,
        text: &str,
        resolver: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<LDrawGroup, LDrawError> {
        let mut store = self.store.clone();
        store.warnings.clear();
        let mut session = Session {
            loader: self,
            resolver,
            store,
            parsed: HashMap::new(),
            parts: HashMap::new(),
            fetched_bytes: 0,
            elements: 0,
            output_scalars: 0,
            missing: None,
        };
        let info = session.parse_text(text, None, 0)?;
        // parseModel: the cached-part shortcut needs a file name; none here.
        let mut group = session.process_into_mesh(info, 0)?;
        session.apply_materials_to_mesh(
            &mut group,
            MAIN_COLOUR_CODE,
            &Hierarchy::Library,
            true,
            0,
        )?;
        let mut step = 0;
        compute_building_steps(&mut group, &mut step, 0)?;
        group.user_data.num_building_steps = Some(step + 1);
        group.user_data.file_name = Some(String::new());
        group.materials = session.store.arena;
        group.warnings = session.store.warnings;
        Ok(group)
    }
}

fn compute_building_steps(
    g: &mut LDrawGroup,
    step: &mut usize,
    depth: usize,
) -> Result<(), LDrawError> {
    if depth > MAX_GROUP_DEPTH {
        return Err(LDrawError::Limit);
    }
    if g.user_data.starting_building_step == Some(true) {
        *step += 1;
    }
    g.user_data.building_step = Some(*step);
    for c in &mut g.children {
        if let LDrawObject::Group(cg) = c {
            compute_building_steps(cg, step, depth + 1)?;
        }
    }
    Ok(())
}

fn group_scalars(g: &LDrawGroup, depth: usize) -> Result<usize, LDrawError> {
    if depth > MAX_GROUP_DEPTH {
        return Err(LDrawError::Limit);
    }
    let mut n = 0usize;
    for c in &g.children {
        let add = match c {
            LDrawObject::Group(cg) => group_scalars(cg, depth + 1)?,
            LDrawObject::Mesh(p)
            | LDrawObject::LineSegments(p)
            | LDrawObject::ConditionalLineSegments(p) => p
                .geometry
                .attributes
                .values()
                .map(|a| a.count().saturating_mul(a.item_size()))
                .sum(),
        };
        n = n.saturating_add(add);
    }
    Ok(n)
}

// ---------------------------------------------------------------- parsed data

#[derive(Clone, Debug)]
struct Face {
    material: Option<usize>,
    color_code: String,
    face_normal: Option<V3>,
    vertices: Vec<V3>,
    /// Shared-normal wrapper indices into the [`NormalArena`].
    normals: Vec<Option<usize>>,
    double_sided: bool,
}
#[derive(Clone, Debug)]
struct Segment {
    material: Option<usize>,
    color_code: String,
    vertices: [V3; 2],
    /// Conditional lines only.
    control_points: [V3; 2],
}
#[derive(Clone, Debug)]
struct Subobject {
    /// Stored as in r188, never read there either.
    #[allow(dead_code)]
    material: Option<usize>,
    color_code: String,
    matrix: [f64; 16],
    file_name: String,
    inverted: bool,
    starting_building_step: bool,
}
#[derive(Clone, Debug)]
struct ParsedInfo {
    faces: Vec<Face>,
    conditional_segments: Vec<Segment>,
    line_segments: Vec<Segment>,
    ldraw_type: String,
    category: Option<String>,
    keywords: Option<Vec<String>>,
    author: Option<String>,
    subobjects: Rc<Vec<Subobject>>,
    total_faces: usize,
    /// Returned by r188 `parse`, not consumed by the loader.
    #[allow(dead_code)]
    starting_building_step: bool,
    materials: Rc<BTreeMap<String, usize>>,
    file_name: Option<String>,
}

enum Hierarchy {
    Local(Rc<BTreeMap<String, usize>>),
    Library,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrimitiveKind {
    Mesh,
    Lines,
    Conditional,
}

#[derive(Default)]
struct NormalArena {
    /// Shared `Vector3` normals.
    norms: Vec<V3>,
    /// `{ norm }` wrappers: index into `norms`.
    wrappers: Vec<usize>,
}

struct Session<'a> {
    loader: &'a LDrawLoader,
    resolver: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    store: MaterialStore,
    /// `LDrawParsedCache._cache` (a failed entry stands for a rejected promise).
    parsed: HashMap<String, Result<ParsedInfo, LDrawError>>,
    /// `LDrawPartsGeometryCache._cache`.
    parts: HashMap<String, Result<LDrawGroup, LDrawError>>,
    fetched_bytes: usize,
    elements: usize,
    output_scalars: usize,
    missing: Option<usize>,
}

impl Session<'_> {
    fn warn(&mut self, w: String) {
        push_warning(&mut self.store.warnings, w);
    }
    fn count_elements(&mut self, n: usize) -> Result<(), LDrawError> {
        self.elements = self
            .elements
            .checked_add(n)
            .filter(|&e| e <= MAX_ELEMENTS)
            .ok_or(LDrawError::Limit)?;
        Ok(())
    }
    fn count_output(&mut self, n: usize) -> Result<(), LDrawError> {
        self.output_scalars = self
            .output_scalars
            .checked_add(n)
            .filter(|&e| e <= MAX_OUTPUT_SCALARS)
            .ok_or(LDrawError::Limit)?;
        Ok(())
    }
    fn missing_material(&mut self) -> Result<usize, LDrawError> {
        if let Some(i) = self.missing {
            return Ok(i);
        }
        let i = self.store.push(LDrawLoader::missing_color_material())?;
        self.missing = Some(i);
        Ok(i)
    }

    /// `LDrawParsedCache.fetchData` through the resolver.
    fn fetch_data(&mut self, file_name: &str) -> Result<String, LDrawError> {
        for url in self.loader.candidate_paths(file_name) {
            if let Some(bytes) = (self.resolver)(&url) {
                if bytes.len() > MAX_TEXT_BYTES {
                    return Err(LDrawError::Limit);
                }
                self.fetched_bytes = self
                    .fetched_bytes
                    .checked_add(bytes.len())
                    .filter(|&n| n <= MAX_TOTAL_BYTES)
                    .ok_or(LDrawError::Limit)?;
                return Ok(decode_text(&bytes));
            }
        }
        Err(LDrawError::NotFound(lower(file_name)))
    }

    /// `LDrawParsedCache.ensureDataLoaded`.
    fn ensure_data_loaded(&mut self, file_name: &str) -> Result<(), LDrawError> {
        let key = lower(file_name);
        if !self.parsed.contains_key(&key) {
            let result = self
                .fetch_data(file_name)
                .and_then(|text| self.parse_text(&text, Some(file_name), 0));
            if result.as_ref().err() == Some(&LDrawError::Limit) {
                return Err(LDrawError::Limit);
            }
            self.parsed.insert(key.clone(), result);
        }
        match self.parsed.get(&key) {
            Some(Err(e)) => Err(e.clone()),
            Some(Ok(_)) => Ok(()),
            None => Err(LDrawError::Malformed("parse cache entry missing")),
        }
    }

    /// `getData(fileName, true)`, i.e. `cloneResult`.
    fn get_data_clone(&mut self, file_name: &str) -> Result<ParsedInfo, LDrawError> {
        let Some(Ok(o)) = self.parsed.get(&lower(file_name)) else {
            return Err(LDrawError::Malformed("parse cache entry missing"));
        };
        let result = ParsedInfo {
            faces: o
                .faces
                .iter()
                .map(|f| Face {
                    material: f.material,
                    color_code: f.color_code.clone(),
                    face_normal: None,
                    vertices: f.vertices.clone(),
                    normals: vec![None; f.normals.len()],
                    // r188 cloneResult does not copy doubleSided.
                    double_sided: false,
                })
                .collect(),
            conditional_segments: o.conditional_segments.clone(),
            line_segments: o.line_segments.clone(),
            ldraw_type: o.ldraw_type.clone(),
            category: o.category.clone(),
            keywords: o.keywords.clone(),
            author: o.author.clone(),
            subobjects: Rc::clone(&o.subobjects),
            total_faces: o.total_faces,
            starting_building_step: o.starting_building_step,
            materials: Rc::clone(&o.materials),
            file_name: o.file_name.clone(),
        };
        self.count_elements(
            result.faces.len() + result.conditional_segments.len() + result.line_segments.len(),
        )?;
        Ok(result)
    }

    /// `LDrawParsedCache.setData`.
    fn set_data(&mut self, file_name: &str, text: &str, depth: usize) -> Result<(), LDrawError> {
        let info = self.parse_text(text, Some(file_name), depth + 1)?;
        self.parsed.insert(lower(file_name), Ok(info));
        Ok(())
    }

    /// `LDrawParsedCache.parse`.
    fn parse_text(
        &mut self,
        text: &str,
        file_name: Option<&str>,
        depth: usize,
    ) -> Result<ParsedInfo, LDrawError> {
        if depth > MAX_DEPTH || text.len() > MAX_TEXT_BYTES {
            return Err(LDrawError::Limit);
        }
        let owned;
        let text = if text.contains("\r\n") {
            owned = text.replace("\r\n", "\n");
            owned.as_str()
        } else {
            text
        };
        let mut faces = Vec::new();
        let mut line_segments = Vec::new();
        let mut conditional_segments = Vec::new();
        let mut subobjects = Vec::new();
        let mut materials: BTreeMap<String, usize> = BTreeMap::new();
        let mut ldraw_type = "Model".to_string();
        let mut category = None;
        let mut keywords: Option<Vec<String>> = None;
        let mut author = None;
        let mut total_faces = 0usize;

        let mut parsing_embedded_files = false;
        let mut current_embedded_file_name = String::new();
        let mut current_embedded_text = String::new();

        let mut bfc_certified = false;
        let mut bfc_ccw = true;
        let mut bfc_inverted = false;
        let mut bfc_cull = true;
        let mut starting_building_step = false;

        for (line_index, line) in text.split('\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            if parsing_embedded_files {
                if let Some(rest) = line.strip_prefix("0 FILE ") {
                    let (name, body) = (
                        std::mem::take(&mut current_embedded_file_name),
                        std::mem::take(&mut current_embedded_text),
                    );
                    self.set_data(&name, &body, depth)?;
                    current_embedded_file_name = rest.to_string();
                } else {
                    current_embedded_text.push_str(line);
                    current_embedded_text.push('\n');
                }
                continue;
            }
            let line_number = line_index + 1;
            let mut lp = LineParser::new(line, Some(line_number));
            lp.seek_non_space();
            if lp.is_at_the_end() {
                continue;
            }
            let line_type = lp.get_token();
            let num = |lp: &mut LineParser<'_>| -> Result<f64, LDrawError> {
                let v = js_parse_float(lp.get_token());
                if v.is_finite() {
                    Ok(v)
                } else {
                    Err(LDrawError::NonFinite { line: line_number })
                }
            };
            let vec3 = |lp: &mut LineParser<'_>| -> Result<V3, LDrawError> {
                Ok([num(lp)?, num(lp)?, num(lp)?])
            };
            match line_type {
                "0" => {
                    let meta = lp.get_token();
                    match meta {
                        "" => {}
                        "!LDRAW_ORG" => ldraw_type = lp.get_token().to_string(),
                        "!COLOUR" => {
                            let idx = self.store.parse_color_meta_directive(&mut lp)?;
                            materials
                                .insert(code_key(&self.store.arena[idx].code).to_string(), idx);
                        }
                        "!CATEGORY" => category = Some(lp.get_token().to_string()),
                        "!KEYWORDS" => {
                            let list = keywords.get_or_insert_with(Vec::new);
                            for k in lp.get_remaining_string().split(',') {
                                list.push(js_trim(k).to_string());
                            }
                        }
                        "FILE" => {
                            if line_index > 0 {
                                parsing_embedded_files = true;
                                current_embedded_file_name = lp.get_remaining_string().to_string();
                                current_embedded_text.clear();
                                bfc_certified = false;
                                bfc_ccw = true;
                            }
                        }
                        "BFC" => {
                            while !lp.is_at_the_end() {
                                let token = lp.get_token();
                                match token {
                                    "CERTIFY" | "NOCERTIFY" => {
                                        bfc_certified = token == "CERTIFY";
                                        bfc_ccw = true;
                                    }
                                    "CW" | "CCW" => bfc_ccw = token == "CCW",
                                    "INVERTNEXT" => bfc_inverted = true,
                                    "CLIP" | "NOCLIP" => bfc_cull = token == "CLIP",
                                    _ => self.warn(format!(
                                        "THREE.LDrawLoader: BFC directive \"{token}\" is unknown."
                                    )),
                                }
                            }
                        }
                        "STEP" => starting_building_step = true,
                        "Author:" => author = Some(lp.get_token().to_string()),
                        _ => {}
                    }
                }
                "1" => {
                    let color_code = lp.get_token().to_string();
                    let material = materials.get(&color_code).copied();
                    let pos_x = num(&mut lp)?;
                    let pos_y = num(&mut lp)?;
                    let pos_z = num(&mut lp)?;
                    let mut m = [0.0f64; 9];
                    for v in &mut m {
                        *v = num(&mut lp)?;
                    }
                    // Matrix4.set(m0,m1,m2,posX, m3,m4,m5,posY, m6,m7,m8,posZ, 0,0,0,1)
                    let matrix = [
                        m[0], m[3], m[6], 0.0, m[1], m[4], m[7], 0.0, m[2], m[5], m[8], 0.0, pos_x,
                        pos_y, pos_z, 1.0,
                    ];
                    let mut file_name = js_trim(lp.get_remaining_string()).replace('\\', "/");
                    if let Some(mapped) = self
                        .loader
                        .file_map
                        .get(&file_name)
                        .filter(|m| !m.is_empty())
                    {
                        file_name = mapped.clone();
                    } else if file_name.starts_with("s/") {
                        file_name = format!("parts/{file_name}");
                    } else if file_name.starts_with("48/") {
                        file_name = format!("p/{file_name}");
                    }
                    self.count_elements(1)?;
                    subobjects.push(Subobject {
                        material,
                        color_code,
                        matrix,
                        file_name,
                        inverted: bfc_inverted,
                        starting_building_step,
                    });
                    starting_building_step = false;
                    bfc_inverted = false;
                }
                "2" => {
                    let color_code = lp.get_token().to_string();
                    let material = materials.get(&color_code).copied();
                    let v0 = vec3(&mut lp)?;
                    let v1 = vec3(&mut lp)?;
                    self.count_elements(1)?;
                    line_segments.push(Segment {
                        material,
                        color_code,
                        vertices: [v0, v1],
                        control_points: [[0.0; 3]; 2],
                    });
                }
                "5" => {
                    let color_code = lp.get_token().to_string();
                    let material = materials.get(&color_code).copied();
                    let v0 = vec3(&mut lp)?;
                    let v1 = vec3(&mut lp)?;
                    let c0 = vec3(&mut lp)?;
                    let c1 = vec3(&mut lp)?;
                    self.count_elements(1)?;
                    conditional_segments.push(Segment {
                        material,
                        color_code,
                        vertices: [v0, v1],
                        control_points: [c0, c1],
                    });
                }
                "3" | "4" => {
                    let quad = line_type == "4";
                    let color_code = lp.get_token().to_string();
                    let material = materials.get(&color_code).copied();
                    let ccw = bfc_ccw;
                    let double_sided = !bfc_certified || !bfc_cull;
                    let count = if quad { 4 } else { 3 };
                    let mut vertices = vec![[0.0; 3]; count];
                    for k in 0..count {
                        let slot = if ccw { k } else { count - 1 - k };
                        vertices[slot] = vec3(&mut lp)?;
                    }
                    self.count_elements(1)?;
                    faces.push(Face {
                        material,
                        color_code,
                        face_normal: None,
                        vertices,
                        normals: vec![None; count],
                        double_sided,
                    });
                    let add = match (quad, double_sided) {
                        (false, false) => 1,
                        (false, true) | (true, false) => 2,
                        (true, true) => 4,
                    };
                    total_faces = total_faces.checked_add(add).ok_or(LDrawError::Limit)?;
                }
                _ => {
                    return Err(LDrawError::UnknownLineType {
                        token: line_type.to_string(),
                        line: line_number,
                    })
                }
            }
        }
        if parsing_embedded_files {
            self.set_data(&current_embedded_file_name, &current_embedded_text, depth)?;
        }
        Ok(ParsedInfo {
            faces,
            conditional_segments,
            line_segments,
            ldraw_type,
            category,
            keywords,
            author,
            subobjects: Rc::new(subobjects),
            total_faces,
            starting_building_step,
            materials: Rc::new(materials),
            file_name: file_name.map(str::to_string),
        })
    }

    /// `LDrawPartsGeometryCache.loadModel`.
    fn load_model(&mut self, file_name: &str, depth: usize) -> Result<LDrawGroup, LDrawError> {
        let key = lower(file_name);
        if let Some(cached) = self.parts.get(&key).cloned() {
            let group = cached?;
            self.count_output(group_scalars(&group, 0)?)?;
            return Ok(group);
        }
        self.ensure_data_loaded(file_name)?;
        let info = self.get_data_clone(file_name)?;
        let is_part = is_part_type(&info.ldraw_type);
        let result = self.process_into_mesh(info, depth);
        if let Err(LDrawError::Limit) = result {
            return Err(LDrawError::Limit);
        }
        if let Some(cached) = self.parts.get(&key).cloned() {
            let group = cached?;
            self.count_output(group_scalars(&group, 0)?)?;
            return Ok(group);
        }
        if is_part {
            self.parts.insert(key, result.clone());
        }
        result
    }

    /// `LDrawPartsGeometryCache.processIntoMesh`.
    fn process_into_mesh(
        &mut self,
        mut info: ParsedInfo,
        depth: usize,
    ) -> Result<LDrawGroup, LDrawError> {
        let mut face_materials = BTreeSet::new();
        // r188 seeds faceMaterials with `for (i = 0, l = info.faces; i < l; ...)`,
        // which compares against the array itself and never runs.
        let mut group =
            self.process_info_subobjects(&mut info, None, &mut face_materials, depth)?;
        let mut arena = NormalArena::default();
        if self.loader.smooth_normals {
            let check_sub_segments = face_materials.len() > 1;
            generate_face_normals(&mut info.faces);
            smooth_normals(
                &mut info.faces,
                &info.line_segments,
                check_sub_segments,
                &mut arena,
            );
        }
        if !info.faces.is_empty() {
            let p = self.create_faces(&mut info.faces, info.total_faces, &arena)?;
            group.children.push(LDrawObject::Mesh(p));
        }
        if !info.line_segments.is_empty() {
            let p = self.create_segments(&mut info.line_segments, false)?;
            group.children.push(LDrawObject::LineSegments(p));
        }
        if !info.conditional_segments.is_empty() {
            let p = self.create_segments(&mut info.conditional_segments, true)?;
            group.children.push(LDrawObject::ConditionalLineSegments(p));
        }
        Ok(group)
    }

    /// `processInfoSubobjects` inside `processIntoMesh`.
    fn process_info_subobjects(
        &mut self,
        info: &mut ParsedInfo,
        subobject: Option<&Subobject>,
        face_materials: &mut BTreeSet<String>,
        depth: usize,
    ) -> Result<LDrawGroup, LDrawError> {
        if depth > MAX_DEPTH {
            return Err(LDrawError::Limit);
        }
        enum Loaded {
            Group(Option<LDrawGroup>),
            Info(Box<ParsedInfo>, LDrawGroup),
        }
        let subobjects = Rc::clone(&info.subobjects);
        let mut loaded = Vec::with_capacity(subobjects.len());
        for sub in subobjects.iter() {
            self.ensure_data_loaded(&sub.file_name)?;
            let ty = match self.parsed.get(&lower(&sub.file_name)) {
                Some(Ok(i)) => i.ldraw_type.clone(),
                _ => return Err(LDrawError::Malformed("parse cache entry missing")),
            };
            if !is_primitive_type(&ty) {
                match self.load_model(&sub.file_name, depth + 1) {
                    Ok(g) => loaded.push(Loaded::Group(Some(g))),
                    Err(LDrawError::Limit) => return Err(LDrawError::Limit),
                    Err(e) => {
                        self.warn(e.to_string());
                        loaded.push(Loaded::Group(None));
                    }
                }
            } else {
                let mut sub_info = self.get_data_clone(&sub.file_name)?;
                let g = self.process_info_subobjects(
                    &mut sub_info,
                    Some(sub),
                    face_materials,
                    depth + 1,
                )?;
                loaded.push(Loaded::Info(Box::new(sub_info), g));
            }
        }

        let mut group = LDrawGroup::default();
        group.user_data.category = info.category.clone();
        group.user_data.keywords = info.keywords.clone();
        group.user_data.author = info.author.clone();
        group.user_data.ldraw_type = info.ldraw_type.clone();
        group.user_data.file_name = info.file_name.clone();

        let local = Hierarchy::Local(Rc::clone(&info.materials));
        for (sub, result) in subobjects.iter().zip(loaded) {
            match result {
                Loaded::Group(None) => {}
                Loaded::Group(Some(mut g)) => {
                    let (p, q, s) = decompose(&sub.matrix);
                    g.position = p;
                    g.quaternion = q;
                    g.scale = s;
                    g.user_data.starting_building_step = Some(sub.starting_building_step);
                    g.name = sub.file_name.clone();
                    self.apply_materials_to_mesh(&mut g, &sub.color_code, &local, false, 0)?;
                    g.user_data.color_code = Some(sub.color_code.clone());
                    group.children.push(LDrawObject::Group(g));
                }
                Loaded::Info(sub_info, sub_group) => {
                    let mut sub_info = *sub_info;
                    if !sub_group.children.is_empty() {
                        group.children.push(LDrawObject::Group(sub_group));
                    }
                    let matrix = &sub.matrix;
                    let matrix_scale_inverted = determinant(matrix) < 0.0;
                    let color_code = sub.color_code.as_str();
                    let line_color_code = if color_code == MAIN_COLOUR_CODE {
                        MAIN_EDGE_COLOUR_CODE
                    } else {
                        color_code
                    };
                    for mut ls in sub_info.line_segments.drain(..) {
                        ls.vertices[0] = apply_matrix4(ls.vertices[0], matrix);
                        ls.vertices[1] = apply_matrix4(ls.vertices[1], matrix);
                        if ls.color_code == MAIN_EDGE_COLOUR_CODE {
                            ls.color_code = line_color_code.to_string();
                        }
                        if ls.material.is_none() {
                            ls.material = get_material_from_code(
                                &ls.color_code,
                                &ls.color_code,
                                &info.materials,
                                true,
                            );
                        }
                        info.line_segments.push(ls);
                    }
                    for mut os in sub_info.conditional_segments.drain(..) {
                        os.vertices[0] = apply_matrix4(os.vertices[0], matrix);
                        os.vertices[1] = apply_matrix4(os.vertices[1], matrix);
                        os.control_points[0] = apply_matrix4(os.control_points[0], matrix);
                        os.control_points[1] = apply_matrix4(os.control_points[1], matrix);
                        if os.color_code == MAIN_EDGE_COLOUR_CODE {
                            os.color_code = line_color_code.to_string();
                        }
                        if os.material.is_none() {
                            os.material = get_material_from_code(
                                &os.color_code,
                                &os.color_code,
                                &info.materials,
                                true,
                            );
                        }
                        info.conditional_segments.push(os);
                    }
                    for mut tri in sub_info.faces.drain(..) {
                        for v in &mut tri.vertices {
                            *v = apply_matrix4(*v, matrix);
                        }
                        if tri.color_code == MAIN_COLOUR_CODE {
                            tri.color_code = color_code.to_string();
                        }
                        if tri.material.is_none() {
                            tri.material = get_material_from_code(
                                &tri.color_code,
                                color_code,
                                &info.materials,
                                false,
                            );
                        }
                        face_materials.insert(tri.color_code.clone());
                        if matrix_scale_inverted != sub.inverted {
                            tri.vertices.reverse();
                        }
                        info.faces.push(tri);
                    }
                    info.total_faces = info
                        .total_faces
                        .checked_add(sub_info.total_faces)
                        .ok_or(LDrawError::Limit)?;
                }
            }
        }
        if let Some(sub) = subobject {
            self.apply_materials_to_mesh(&mut group, &sub.color_code, &local, false, 0)?;
            group.user_data.color_code = Some(sub.color_code.clone());
        }
        Ok(group)
    }

    fn hierarchy_get(&self, h: &Hierarchy, code: &str) -> Option<usize> {
        match h {
            Hierarchy::Local(m) => m.get(code).copied(),
            Hierarchy::Library => self.store.library.get(code).copied(),
        }
    }

    /// `applyMaterialsToMesh` (pre-order traversal of the group tree).
    fn apply_materials_to_mesh(
        &mut self,
        group: &mut LDrawGroup,
        parent_color_code: &str,
        hierarchy: &Hierarchy,
        final_pass: bool,
        depth: usize,
    ) -> Result<(), LDrawError> {
        if depth > MAX_GROUP_DEPTH {
            return Err(LDrawError::Limit);
        }
        for child in &mut group.children {
            let (kind, prim) = match child {
                LDrawObject::Group(g) => {
                    self.apply_materials_to_mesh(
                        g,
                        parent_color_code,
                        hierarchy,
                        final_pass,
                        depth + 1,
                    )?;
                    continue;
                }
                LDrawObject::Mesh(p) => (PrimitiveKind::Mesh, p),
                LDrawObject::LineSegments(p) => (PrimitiveKind::Lines, p),
                LDrawObject::ConditionalLineSegments(p) => (PrimitiveKind::Conditional, p),
            };
            for slot in &mut prim.materials {
                if let LDrawMaterialSlot::Pending(code) = slot {
                    let code = std::mem::take(code);
                    *slot = self.material_for_slot(
                        kind,
                        code,
                        parent_color_code,
                        hierarchy,
                        final_pass,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Inner `getMaterial` of `applyMaterialsToMesh`.
    fn material_for_slot(
        &mut self,
        kind: PrimitiveKind,
        mut color_code: String,
        parent_color_code: &str,
        hierarchy: &Hierarchy,
        final_pass: bool,
    ) -> Result<LDrawMaterialSlot, LDrawError> {
        let parent_is_passthrough = parent_color_code == MAIN_COLOUR_CODE;
        if parent_is_passthrough
            && self.hierarchy_get(hierarchy, &color_code).is_none()
            && !final_pass
        {
            return Ok(LDrawMaterialSlot::Pending(color_code));
        }
        let for_edge = kind != PrimitiveKind::Mesh;
        let is_passthrough = (!for_edge && color_code == MAIN_COLOUR_CODE)
            || (for_edge && color_code == MAIN_EDGE_COLOUR_CODE);
        if is_passthrough {
            color_code = parent_color_code.to_string();
        }
        let material = if let Some(m) = self.hierarchy_get(hierarchy, &color_code) {
            m
        } else if final_pass {
            match self.store.get_material(&color_code)? {
                Some(m) => m,
                None => {
                    self.warn(format!(
                        "LDrawLoader: Material properties for code {color_code} not available."
                    ));
                    self.missing_material()?
                }
            }
        } else {
            return Ok(LDrawMaterialSlot::Pending(color_code));
        };
        Ok(match kind {
            PrimitiveKind::Mesh => LDrawMaterialSlot::Mesh(material),
            PrimitiveKind::Lines => LDrawMaterialSlot::Edge(material),
            PrimitiveKind::Conditional => LDrawMaterialSlot::ConditionalEdge(material),
        })
    }

    /// `createObject(loader, faces, 3, false, totalFaces)`.
    fn create_faces(
        &mut self,
        elements: &mut [Face],
        total_elements: usize,
        arena: &NormalArena,
    ) -> Result<LDrawPrimitive, LDrawError> {
        elements.sort_by(|a, b| a.color_code.cmp(&b.color_code));
        let n = total_elements
            .checked_mul(9)
            .filter(|&n| n <= MAX_SCALARS)
            .ok_or(LDrawError::Limit)?;
        self.count_output(n.saturating_mul(2))?;
        let mut positions = vec![0.0f32; n];
        let mut normals = vec![0.0f32; n];
        let mut materials = Vec::new();
        let mut geometry = BufferGeometryData::new();
        let mut prev_material: Option<&str> = None;
        let (mut index0, mut num_group_verts, mut offset) = (0usize, 0usize, 0usize);
        for elem in elements.iter() {
            let (vertices, elem_normals, count): ([V3; 6], [Option<usize>; 6], usize) =
                if elem.vertices.len() == 4 {
                    let v = &elem.vertices;
                    let m = &elem.normals;
                    let nm = |i: usize| m.get(i).copied().flatten();
                    (
                        [v[0], v[1], v[2], v[0], v[2], v[3]],
                        [nm(0), nm(1), nm(2), nm(0), nm(2), nm(3)],
                        6,
                    )
                } else {
                    let mut vs = [[0.0; 3]; 6];
                    let mut ns = [None; 6];
                    let c = elem.vertices.len().min(6);
                    vs[..c].copy_from_slice(&elem.vertices[..c]);
                    for (k, slot) in ns.iter_mut().enumerate().take(c) {
                        *slot = elem.normals.get(k).copied().flatten();
                    }
                    (vs, ns, c)
                };
            if count < 3 {
                return Err(LDrawError::Malformed("face with fewer than three vertices"));
            }
            let side_count = if elem.double_sided { 2 } else { 1 };
            let total_vert_count = count * side_count;
            for s in 0..side_count {
                for j in 0..count {
                    let v = vertices[if s == 0 { j } else { count - 1 - j }];
                    write3(&mut positions, offset + (s * count + j) * 3, v);
                }
            }
            let face_normal = elem.face_normal.unwrap_or_else(|| {
                v_normalize(v_cross(
                    v_sub(vertices[1], vertices[0]),
                    v_sub(vertices[2], vertices[1]),
                ))
            });
            for s in 0..side_count {
                let sign = if s == 0 { 1.0 } else { -1.0 };
                for j in 0..count {
                    let idx = if s == 0 { j } else { count - 1 - j };
                    let n =
                        elem_normals[idx].map_or(face_normal, |w| arena.norms[arena.wrappers[w]]);
                    write3(&mut normals, offset + (s * count + j) * 3, v_scale(n, sign));
                }
            }
            if prev_material != Some(elem.color_code.as_str()) {
                if prev_material.is_some() {
                    geometry.add_group(index0, num_group_verts, materials.len() - 1)?;
                }
                materials.push(match elem.material {
                    Some(m) => LDrawMaterialSlot::Mesh(m),
                    None => LDrawMaterialSlot::Pending(elem.color_code.clone()),
                });
                prev_material = Some(elem.color_code.as_str());
                index0 = offset / 3;
                num_group_verts = total_vert_count;
            } else {
                num_group_verts += total_vert_count;
            }
            offset += 3 * total_vert_count;
        }
        if num_group_verts > 0 {
            geometry.add_group(index0, num_group_verts, materials.len() - 1)?;
        }
        geometry.set_attribute("position", BufferAttribute::new(positions, 3, false)?)?;
        geometry.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
        geometry.validate()?;
        Ok(LDrawPrimitive {
            geometry,
            materials,
        })
    }

    /// `createObject(loader, segments, 2, isConditionalSegments)`.
    fn create_segments(
        &mut self,
        elements: &mut [Segment],
        conditional: bool,
    ) -> Result<LDrawPrimitive, LDrawError> {
        elements.sort_by(|a, b| a.color_code.cmp(&b.color_code));
        let n = elements
            .len()
            .checked_mul(6)
            .filter(|&n| n <= MAX_SCALARS)
            .ok_or(LDrawError::Limit)?;
        self.count_output(n.saturating_mul(if conditional { 4 } else { 1 }))?;
        let mut positions = vec![0.0f32; n];
        let mut materials = Vec::new();
        let mut geometry = BufferGeometryData::new();
        let mut prev_material: Option<&str> = None;
        let (mut index0, mut num_group_verts, mut offset) = (0usize, 0usize, 0usize);
        for elem in elements.iter() {
            for (j, v) in elem.vertices.iter().enumerate() {
                write3(&mut positions, offset + j * 3, *v);
            }
            let total_vert_count = 2;
            if prev_material != Some(elem.color_code.as_str()) {
                if prev_material.is_some() {
                    geometry.add_group(index0, num_group_verts, materials.len() - 1)?;
                }
                materials.push(match (elem.material, conditional) {
                    (Some(m), true) => LDrawMaterialSlot::ConditionalEdge(m),
                    (Some(m), false) => LDrawMaterialSlot::Edge(m),
                    (None, _) => LDrawMaterialSlot::Pending(elem.color_code.clone()),
                });
                prev_material = Some(elem.color_code.as_str());
                index0 = offset / 3;
                num_group_verts = total_vert_count;
            } else {
                num_group_verts += total_vert_count;
            }
            offset += 3 * total_vert_count;
        }
        if num_group_verts > 0 {
            geometry.add_group(index0, num_group_verts, materials.len() - 1)?;
        }
        geometry.set_attribute("position", BufferAttribute::new(positions, 3, false)?)?;
        if conditional {
            let mut control0 = Vec::with_capacity(n);
            let mut control1 = Vec::with_capacity(n);
            let mut direction = Vec::with_capacity(n);
            for os in elements.iter() {
                let [c0, c1] = os.control_points;
                let [v0, v1] = os.vertices;
                let d = v_sub(v1, v0);
                for _ in 0..2 {
                    control0.extend(f32x3(c0));
                    control1.extend(f32x3(c1));
                    direction.extend(f32x3(d));
                }
            }
            geometry.set_attribute("control0", BufferAttribute::new(control0, 3, false)?)?;
            geometry.set_attribute("control1", BufferAttribute::new(control1, 3, false)?)?;
            geometry.set_attribute("direction", BufferAttribute::new(direction, 3, false)?)?;
        }
        geometry.validate()?;
        Ok(LDrawPrimitive {
            geometry,
            materials,
        })
    }
}

/// Typed-array style write: out-of-range writes are dropped, as in JS.
fn write3(buf: &mut [f32], index: usize, v: V3) {
    if let Some(dst) = buf.get_mut(index..index + 3) {
        dst.copy_from_slice(&f32x3(v));
    }
}

/// Module-level `getMaterialFromCode`.
fn get_material_from_code(
    color_code: &str,
    parent_color_code: &str,
    hierarchy: &BTreeMap<String, usize>,
    for_edge: bool,
) -> Option<usize> {
    let is_passthrough = (!for_edge && color_code == MAIN_COLOUR_CODE)
        || (for_edge && color_code == MAIN_EDGE_COLOUR_CODE);
    let code = if is_passthrough {
        parent_color_code
    } else {
        color_code
    };
    hierarchy.get(code).copied()
}

/// `generateFaceNormals`.
fn generate_face_normals(faces: &mut [Face]) {
    for face in faces {
        if face.vertices.len() < 3 {
            continue;
        }
        let (v0, v1, v2) = (face.vertices[0], face.vertices[1], face.vertices[2]);
        face.face_normal = Some(v_normalize(v_cross(v_sub(v1, v0), v_sub(v2, v1))));
    }
}

type VertexHash = (i32, i32, i32);
type EdgeHash = (VertexHash, VertexHash);

#[derive(Clone, Copy)]
struct HalfEdge {
    index: usize,
    tri: usize,
}

/// Insertion-ordered map with deletion, standing in for the JS `Map`.
#[derive(Default)]
struct OrderedHalfEdges {
    entries: Vec<Option<HalfEdge>>,
    positions: HashMap<EdgeHash, usize>,
}
impl OrderedHalfEdges {
    fn set(&mut self, key: EdgeHash, value: HalfEdge) {
        if let Some(&p) = self.positions.get(&key) {
            self.entries[p] = Some(value);
        } else {
            self.positions.insert(key, self.entries.len());
            self.entries.push(Some(value));
        }
    }
    fn get(&self, key: &EdgeHash) -> Option<HalfEdge> {
        self.positions.get(key).and_then(|&p| self.entries[p])
    }
    fn delete(&mut self, key: &EdgeHash) {
        if let Some(p) = self.positions.remove(key) {
            self.entries[p] = None;
        }
    }
}

/// `smoothNormals(faces, lineSegments, checkSubSegments)`.
fn smooth_normals(
    faces: &mut [Face],
    line_segments: &[Segment],
    check_sub_segments: bool,
    arena: &mut NormalArena,
) {
    let hash_multiplier = (1.0 + 1e-10) * 1e2;
    let hash_vertex = |v: V3| -> VertexHash {
        (
            to_int32(v[0] * hash_multiplier),
            to_int32(v[1] * hash_multiplier),
            to_int32(v[2] * hash_multiplier),
        )
    };
    let hash_edge = |a: V3, b: V3| -> EdgeHash { (hash_vertex(a), hash_vertex(b)) };
    // toNormalizedRay -> (origin, direction)
    let to_normalized_ray = |v0: V3, v1: V3| -> (V3, V3) {
        let direction = v_normalize(v_sub(v1, v0));
        let scalar = v_dot(v0, direction);
        (v_add(v0, v_scale(direction, -scalar)), direction)
    };

    struct RayInfo {
        direction: V3,
        distances: Vec<f64>,
    }
    let mut hard_edges: HashSet<EdgeHash> = HashSet::new();
    let mut hard_edge_rays: HashMap<EdgeHash, usize> = HashMap::new();
    let mut ray_infos: Vec<RayInfo> = Vec::new();
    let mut half_edge_list = OrderedHalfEdges::default();

    for ls in line_segments {
        let [v0, v1] = ls.vertices;
        hard_edges.insert(hash_edge(v0, v1));
        hard_edges.insert(hash_edge(v1, v0));
        if check_sub_segments {
            let (o, d) = to_normalized_ray(v0, v1);
            let rh1 = hash_edge(o, d);
            if !hard_edge_rays.contains_key(&rh1) {
                let (o2, d2) = to_normalized_ray(v1, v0);
                let rh2 = hash_edge(o2, d2);
                ray_infos.push(RayInfo {
                    direction: d2,
                    distances: Vec::new(),
                });
                let idx = ray_infos.len() - 1;
                hard_edge_rays.insert(rh1, idx);
                hard_edge_rays.insert(rh2, idx);
            }
            if let Some(&idx) = hard_edge_rays.get(&rh1) {
                let info = &mut ray_infos[idx];
                let mut d0 = v_dot(info.direction, v0);
                let mut d1 = v_dot(info.direction, v1);
                if d0 > d1 {
                    std::mem::swap(&mut d0, &mut d1);
                }
                info.distances.push(d0);
                info.distances.push(d1);
            }
        }
    }

    for (ti, tri) in faces.iter().enumerate() {
        let vert_count = tri.vertices.len();
        for i2 in 0..vert_count {
            let next = (i2 + 1) % vert_count;
            let v0 = tri.vertices[i2];
            let v1 = tri.vertices[next];
            let hash = hash_edge(v0, v1);
            if hard_edges.contains(&hash) {
                continue;
            }
            if check_sub_segments {
                let (o, d) = to_normalized_ray(v0, v1);
                let ray_hash = hash_edge(o, d);
                if let Some(&idx) = hard_edge_rays.get(&ray_hash) {
                    let info = &ray_infos[idx];
                    let mut d0 = v_dot(info.direction, v0);
                    let mut d1 = v_dot(info.direction, v1);
                    if d0 > d1 {
                        std::mem::swap(&mut d0, &mut d1);
                    }
                    let found = info
                        .distances
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .any(|p| d0 >= p[0] && d1 <= p[1]);
                    if found {
                        continue;
                    }
                }
            }
            half_edge_list.set(hash, HalfEdge { index: i2, tri: ti });
        }
    }

    let new_normal = |arena: &mut NormalArena| -> usize {
        arena.norms.push([0.0; 3]);
        arena.wrappers.push(arena.norms.len() - 1);
        arena.wrappers.len() - 1
    };
    // Share `index` of `tri` with `other_slot` of `other`.
    let share = |faces: &mut [Face],
                 arena: &mut NormalArena,
                 tri: usize,
                 slot: usize,
                 other: usize,
                 other_slot: usize| {
        let a = faces[tri].normals[slot];
        let b = faces[other].normals[other_slot];
        if let (Some(a), Some(b)) = (a, b) {
            if a != b {
                let add = arena.norms[arena.wrappers[a]];
                let target = arena.wrappers[b];
                arena.norms[target] = v_add(arena.norms[target], add);
                arena.wrappers[a] = target;
            }
        }
        let shared = match a.or(b) {
            Some(w) => w,
            None => new_normal(arena),
        };
        if faces[tri].normals[slot].is_none() {
            faces[tri].normals[slot] = Some(shared);
            let fnrm = faces[tri].face_normal.unwrap_or_default();
            let t = arena.wrappers[shared];
            arena.norms[t] = v_add(arena.norms[t], fnrm);
        }
        if faces[other].normals[other_slot].is_none() {
            faces[other].normals[other_slot] = Some(shared);
            let fnrm = faces[other].face_normal.unwrap_or_default();
            let t = arena.wrappers[shared];
            arena.norms[t] = v_add(arena.norms[t], fnrm);
        }
    };

    let mut position = 0;
    while position < half_edge_list.entries.len() {
        let Some(start) = half_edge_list.entries[position] else {
            position += 1;
            continue;
        };
        position += 1;
        let mut queue = vec![start];
        while let Some(he) = queue.pop() {
            let tri = he.tri;
            let vert_count = faces[tri].vertices.len();
            for i2 in 0..vert_count {
                let index = i2;
                let next = (i2 + 1) % vert_count;
                let v0 = faces[tri].vertices[index];
                let v1 = faces[tri].vertices[next];
                let hash = hash_edge(v0, v1);
                half_edge_list.delete(&hash);
                let reverse_hash = hash_edge(v1, v0);
                let Some(other_info) = half_edge_list.get(&reverse_hash) else {
                    continue;
                };
                let other_tri = other_info.tri;
                let other_index = other_info.index;
                let other_vert_count = faces[other_tri].normals.len();
                let fa = faces[other_tri].face_normal.unwrap_or_default();
                let fb = faces[tri].face_normal.unwrap_or_default();
                if v_dot(fa, fb).abs() < 0.25 {
                    continue;
                }
                if half_edge_list.get(&reverse_hash).is_some() {
                    queue.push(other_info);
                    half_edge_list.delete(&reverse_hash);
                }
                let other_next = (other_index + 1) % other_vert_count;
                share(faces, arena, tri, index, other_tri, other_next);
                share(faces, arena, tri, next, other_tri, other_index);
            }
        }
    }
    for n in &mut arena.norms {
        *n = v_normalize(*n);
    }
}
