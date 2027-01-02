//! Source-level port of the Three.js r188 USDZ exporter.
//!
//! Reference: `examples/jsm/exporters/USDZExporter.js` at commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391
//! (<https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/exporters/USDZExporter.js>).
//!
//! The exporter works over plain input records defined here instead of the
//! live `Object3D` graph:
//! - [`UsdzScene`] mirrors the object passed to `parseAsync` (`isScene`
//!   selects `buildHierarchy` vs `buildNode` for the root) plus the pool of
//!   materials meshes refer to by index.
//! - [`UsdzNode`] mirrors `Object3D` (`name`, `id`, `visible`, `matrix`,
//!   `position`/`quaternion`/`scale`, `pivot`, `children`); a node with a
//!   [`UsdzMesh`] mirrors `Mesh` (`geometry.id`, `geometry`, `material` /
//!   material array), a node with a [`UsdzCamera`] mirrors
//!   `PerspectiveCamera`/`OrthographicCamera`.
//! - [`UsdzMaterial`] mirrors the `MeshStandardMaterial` fields the exporter
//!   reads, with [`UsdzPhysical`] for the `MeshPhysicalMaterial` extras.
//! - [`UsdzTexture`] mirrors the `Texture` fields the exporter reads, plus
//!   the already-encoded image bytes.
//! - [`UsdzNodeAnimation`]/[`UsdzTrack`] mirror the `position`, `quaternion`
//!   and `scale` `KeyframeTrack`s that `buildAnimationTracks` resolves for
//!   an object.
//!
//! Ported: `USDNode` and its exact `toString` layout, `parseAsync` (root
//! `Root`/`Scenes`/`Scene` prims, `customData`, `sceneName`, anchoring
//! properties, `model.usda` first, geometry files, texture files, 64-byte
//! aligned stored zip), `getName`, `getTextureExtension`, `buildHeader`
//! (with the optional animation time range), `getMaxClipDuration` (as the
//! `animation_duration` option), `buildVector3TimeSamples`,
//! `buildQuaternionTimeSamples`, `buildHierarchy`, `buildNode`,
//! `addTransformProperties` (matrix path and per-op path with pivot and
//! time samples), `buildXform`, `buildMesh` (single material referenced
//! from `geometries/Geometry_<id>[_flat].usda`, multiple materials inline
//! with `GeomSubset`s), `buildMatrix`/`buildMatrixRow`, `buildMeshObject`,
//! `buildMeshNode` (faceVertexCounts, faceVertexIndices, normals, points,
//! `primvars:st`..`st3`, displayColor, subdivisionScheme, subsets),
//! `buildMeshVertexCount`, `buildMeshVertexIndices`, `buildVector3Array`
//! (including the missing-normals fallback), `buildVector2Array`,
//! `buildMaterials`, `buildMaterial` with all texture slots (diffuse,
//! emissive, normal, occlusion, roughness, metallic, opacity, clearcoat,
//! clearcoatRoughness) and `buildTextureNodes` (texture transform incl. the
//! QuickLook branch, wrap modes, source colour space, scale/bias), `buildColor`,
//! `buildColor4`, `buildVector2`, `buildCamera` (perspective via
//! `getFilmWidth`/`getFilmHeight`/`getFocalLength`, orthographic). Number
//! formatting replicates JS `Number.prototype.toString`, `toPrecision(7)`
//! and `toFixed(7)`, including ties rounding away from zero.
//!
//! Not ported:
//! - `load`-free API only: no `parse(scene, onDone, onError)` callbacks or
//!   promises; [`USDZExporter::parse`] returns the bytes.
//! - `imageToCanvas`/`canvas.toBlob`: no canvas resizing (`maxTextureSize`
//!   is kept in the options but unused), no `flipY` drawing and no
//!   re-encoding. [`UsdzTexture::data`] is written as given and must already
//!   be the encoded PNG (or JPEG when `mime_type` is `image/jpeg`), flipped
//!   as wanted.
//! - `setTextureUtils`/compressed texture decompression.
//! - `PropertyBinding.parseTrackName`/`findNode`: tracks are attached to
//!   nodes directly; clip-level durations are given as one
//!   `animation_duration` value (the maximum clip duration).
//! - `console.warn` diagnostics (non-standard material, double sided,
//!   negative determinant, unknown camera type, missing normals) are not
//!   reported; only their side effects are replicated.
//!
//! Known deviations from JS:
//! - Material identity is the index into [`UsdzScene::materials`] (JS keys by
//!   `uuid`); `Material_<id>` and `Texture_<id>` names use the caller
//!   supplied `id` fields.
//! - `matrix` and other `f32` record fields are printed with the shortest
//!   `f32` digits when JS would print the (double) value with `toString`;
//!   values JS prints via `toPrecision` are converted exactly and match.
//! - ZIP bytes come from `archive::zip_store(.., 64)`: stored entries, data
//!   aligned to 64 bytes through an extra field of id 0xcafe (fflate uses id
//!   12345 and a different running-offset computation), fixed DOS time
//!   instead of `new Date()`.
//! - Colour management assumes the default linear-sRGB working space (used
//!   only by `emissive.getHex() > 0`); texture `colorSpace` is reduced to
//!   the [`UsdzTexture::srgb`] flag.
//! - Errors instead of JS exceptions/`undefined` output: a missing
//!   `position` attribute, an element count not divisible by 3, a component
//!   read past the end of an attribute or track array, a material index out
//!   of range, or nesting deeper than 512 levels.
use crate::claude_assets::archive::{zip_store, ArchiveError, ZipWriteEntry};
use crate::{AttributeData, AttributeError, BufferGeometryData};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fmt::Write as _;

const PRECISION: usize = 7;
const MAX_DEPTH: usize = 512;

/// `RepeatWrapping`.
pub const REPEAT_WRAPPING: u32 = 1000;
/// `ClampToEdgeWrapping`.
pub const CLAMP_TO_EDGE_WRAPPING: u32 = 1001;
/// `MirroredRepeatWrapping`.
pub const MIRRORED_REPEAT_WRAPPING: u32 = 1002;

#[derive(Clone, Debug, PartialEq)]
pub enum UsdzError {
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    Attributes(AttributeError),
    Archive(ArchiveError),
}
impl fmt::Display for UsdzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "USDZ export error: {self:?}")
    }
}
impl std::error::Error for UsdzError {}
impl From<AttributeError> for UsdzError {
    fn from(v: AttributeError) -> Self {
        Self::Attributes(v)
    }
}
impl From<ArchiveError> for UsdzError {
    fn from(v: ArchiveError) -> Self {
        Self::Archive(v)
    }
}

/// Mirrors the `Texture` fields read by `buildTextureNodes` and the texture
/// file loop in `parseAsync`, plus the already-encoded image bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdzTexture {
    /// `texture.id` (used in the `Texture_<id>_<mapType>` shader name).
    pub id: u32,
    /// `texture.source.id` (file key `<source_id>_<flip_y>`).
    pub source_id: u32,
    /// `texture.flipY` (default true). Only part of the file key here.
    pub flip_y: bool,
    /// `texture.channel` (0 -> `st`, n -> `st<n>`).
    pub channel: u32,
    /// `texture.repeat` (x, y).
    pub repeat: [f64; 2],
    /// `texture.offset` (x, y).
    pub offset: [f64; 2],
    /// `texture.rotation` in radians.
    pub rotation: f64,
    /// `texture.wrapS` (1000/1001/1002; anything else prints `undefined`).
    pub wrap_s: u32,
    /// `texture.wrapT`.
    pub wrap_t: u32,
    /// `ColorManagement.getTransfer(texture.colorSpace) === SRGBTransfer`.
    pub srgb: bool,
    /// `texture.userData.mimeType` (`image/jpeg` -> `.jpg`, else `.png`).
    pub mime_type: Option<String>,
    /// Encoded image bytes written as `textures/Texture_<key>.<ext>`.
    pub data: Vec<u8>,
}
impl Default for UsdzTexture {
    fn default() -> Self {
        Self {
            id: 0,
            source_id: 0,
            flip_y: true,
            channel: 0,
            repeat: [1.0, 1.0],
            offset: [0.0, 0.0],
            rotation: 0.0,
            wrap_s: CLAMP_TO_EDGE_WRAPPING,
            wrap_t: CLAMP_TO_EDGE_WRAPPING,
            srgb: false,
            mime_type: None,
            data: Vec::new(),
        }
    }
}

/// `MeshPhysicalMaterial` extras read by `buildMaterial`.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdzPhysical {
    pub clearcoat: f64,
    pub clearcoat_roughness: f64,
    pub ior: f64,
    pub clearcoat_map: Option<UsdzTexture>,
    pub clearcoat_roughness_map: Option<UsdzTexture>,
}
impl Default for UsdzPhysical {
    fn default() -> Self {
        Self {
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            ior: 1.5,
            clearcoat_map: None,
            clearcoat_roughness_map: None,
        }
    }
}

/// Mirrors the `MeshStandardMaterial` fields read by `buildNode` and
/// `buildMaterial`. Optional scalars model properties that other material
/// classes do not have (`?? 1` / `?? 0` fallbacks and truthiness checks).
/// Defaults are the `MeshStandardMaterial` defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdzMaterial {
    /// `material.id` (`Material_<id>`).
    pub id: u32,
    /// `material.color` (working/linear components).
    pub color: [f64; 3],
    pub opacity: f64,
    pub transparent: bool,
    pub alpha_test: f64,
    pub flat_shading: bool,
    /// `material.emissive`; `None` for materials without it.
    pub emissive: Option<[f64; 3]>,
    /// `material.emissiveIntensity` (`None` -> 1).
    pub emissive_intensity: Option<f64>,
    /// `material.roughness` (`None` -> 1 when no map).
    pub roughness: Option<f64>,
    /// `material.metalness` (`None` -> 0 when no map).
    pub metalness: Option<f64>,
    /// `material.normalScale` (only x is used).
    pub normal_scale: [f64; 2],
    /// `material.aoMapIntensity` (`None` -> 1).
    pub ao_map_intensity: Option<f64>,
    pub map: Option<UsdzTexture>,
    pub emissive_map: Option<UsdzTexture>,
    pub normal_map: Option<UsdzTexture>,
    pub ao_map: Option<UsdzTexture>,
    pub roughness_map: Option<UsdzTexture>,
    pub metalness_map: Option<UsdzTexture>,
    pub alpha_map: Option<UsdzTexture>,
    /// `Some` when `material.isMeshPhysicalMaterial`.
    pub physical: Option<UsdzPhysical>,
}
impl Default for UsdzMaterial {
    fn default() -> Self {
        Self {
            id: 0,
            color: [1.0, 1.0, 1.0],
            opacity: 1.0,
            transparent: false,
            alpha_test: 0.0,
            flat_shading: false,
            emissive: Some([0.0, 0.0, 0.0]),
            emissive_intensity: Some(1.0),
            roughness: Some(1.0),
            metalness: Some(0.0),
            normal_scale: [1.0, 1.0],
            ao_map_intensity: Some(1.0),
            map: None,
            emissive_map: None,
            normal_map: None,
            ao_map: None,
            roughness_map: None,
            metalness_map: None,
            alpha_map: None,
            physical: None,
        }
    }
}

/// Mirrors the `Mesh` part of an object: `geometry.id`, `geometry` and the
/// material (one index) or material array (several indices) into
/// [`UsdzScene::materials`].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UsdzMesh {
    pub geometry_id: u32,
    pub geometry: BufferGeometryData,
    pub materials: Vec<usize>,
}

/// Mirrors `PerspectiveCamera` / `OrthographicCamera` fields read by
/// `buildCamera`.
#[derive(Clone, Debug, PartialEq)]
pub enum UsdzCamera {
    Perspective {
        fov: f64,
        aspect: f64,
        near: f64,
        far: f64,
        zoom: f64,
        focus: f64,
        film_gauge: f64,
    },
    Orthographic {
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
        near: f64,
        far: f64,
        zoom: f64,
    },
}

/// One `KeyframeTrack` (`times`, flat `values`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UsdzTrack {
    pub times: Vec<f32>,
    pub values: Vec<f32>,
}

/// The `{ position?, quaternion?, scale? }` entry `buildAnimationTracks`
/// stores for an object (quaternion values in three.js x, y, z, w order).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UsdzNodeAnimation {
    pub position: Option<UsdzTrack>,
    pub quaternion: Option<UsdzTrack>,
    pub scale: Option<UsdzTrack>,
}
impl UsdzNodeAnimation {
    fn has_tracks(&self) -> bool {
        self.position.is_some() || self.quaternion.is_some() || self.scale.is_some()
    }
}

/// Mirrors `Object3D`. `mesh` takes precedence over `camera` (`isMesh` is
/// checked first); with neither the node is exported as a plain `Xform`.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdzNode {
    /// `object.id` (appended on name collisions).
    pub id: u32,
    pub name: String,
    pub visible: bool,
    /// `object.matrix.elements` (column-major).
    pub matrix: [f32; 16],
    pub position: [f32; 3],
    /// `object.quaternion` (x, y, z, w).
    pub quaternion: [f32; 4],
    pub scale: [f32; 3],
    /// `object.pivot` (`null` -> `None`).
    pub pivot: Option<[f32; 3]>,
    pub mesh: Option<UsdzMesh>,
    pub camera: Option<UsdzCamera>,
    pub animation: Option<UsdzNodeAnimation>,
    pub children: Vec<UsdzNode>,
}
impl Default for UsdzNode {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            visible: true,
            matrix: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            position: [0.0; 3],
            quaternion: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            pivot: None,
            mesh: None,
            camera: None,
            animation: None,
            children: Vec::new(),
        }
    }
}

/// The object handed to `parseAsync` plus the material pool.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UsdzScene {
    /// `scene.isScene`: true exports only the root's children.
    pub is_scene: bool,
    pub root: UsdzNode,
    pub materials: Vec<UsdzMaterial>,
}

/// `options.ar`.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdzArOptions {
    /// `ar.anchoring.type` (default `plane`).
    pub anchoring_type: String,
    /// `ar.planeAnchoring.alignment` (default `horizontal`).
    pub plane_anchoring_alignment: String,
}
impl Default for UsdzArOptions {
    fn default() -> Self {
        Self {
            anchoring_type: "plane".into(),
            plane_anchoring_alignment: "horizontal".into(),
        }
    }
}

/// `USDZExporter~Options` with the r188 defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdzExportOptions {
    pub ar: UsdzArOptions,
    pub include_anchoring_properties: bool,
    pub only_visible: bool,
    pub quick_look_compatible: bool,
    /// Kept for parity; unused because textures arrive encoded.
    pub max_texture_size: u32,
    /// `animationFrameRate`.
    pub animation_frame_rate: f64,
    /// `getMaxClipDuration(options.animations)`.
    pub animation_duration: f64,
}
impl Default for UsdzExportOptions {
    fn default() -> Self {
        Self {
            ar: UsdzArOptions::default(),
            include_anchoring_properties: true,
            only_visible: true,
            quick_look_compatible: false,
            max_texture_size: 1024,
            animation_frame_rate: 60.0,
            animation_duration: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// JS number formatting

fn js_from_exp(s: &str) -> String {
    let (neg, body) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (mant, exp) = body.split_once('e').unwrap_or((body, "0"));
    let exp: i64 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    if digits.is_empty() {
        return "0".into();
    }
    let k = digits.len() as i64;
    let n = exp + 1;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(digits);
    } else {
        let e = n - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let _ = write!(out, "e{}{}", if e >= 0 { '+' } else { '-' }, e.abs());
    }
    out
}

fn js_special(x: f64) -> Option<String> {
    if x.is_nan() {
        Some("NaN".into())
    } else if x.is_infinite() {
        Some(if x > 0.0 { "Infinity" } else { "-Infinity" }.into())
    } else if x == 0.0 {
        Some("0".into())
    } else {
        None
    }
}

/// `String(x)` for a double.
fn js_f64(x: f64) -> String {
    js_special(x).unwrap_or_else(|| js_from_exp(&format!("{x:e}")))
}

/// `String(x)` using the shortest `f32` digits.
fn js_f32(x: f32) -> String {
    js_special(f64::from(x)).unwrap_or_else(|| js_from_exp(&format!("{x:e}")))
}

/// Digit string `d` (as produced by Rust rounding) with an exact half-way
/// check: when the exact value sits on a tie, JS picks the larger
/// magnitude while Rust rounds half to even. Returns (digits, carry).
fn round_up_digits(d: &str) -> (String, bool) {
    let mut bytes: Vec<u8> = d.bytes().collect();
    let mut i = bytes.len();
    loop {
        if i == 0 {
            bytes.insert(0, b'1');
            return (String::from_utf8_lossy(&bytes).into_owned(), true);
        }
        i -= 1;
        if bytes[i] == b'9' {
            bytes[i] = b'0';
        } else {
            bytes[i] += 1;
            return (String::from_utf8_lossy(&bytes).into_owned(), false);
        }
    }
}

/// Significant digits (`p` of them) and decimal exponent of `x > 0`,
/// rounded as `Number.prototype.toPrecision` does.
fn precision_digits(x: f64, p: usize) -> (String, i64) {
    let split = |s: &str| -> (String, i64) {
        let (m, e) = s.split_once('e').unwrap_or((s, "0"));
        (
            m.chars().filter(|c| *c != '.').collect(),
            e.parse().unwrap_or(0),
        )
    };
    let (mut digits, mut exp) = split(&format!("{:.*e}", p - 1, x));
    let (probe, _) = split(&format!("{:.*e}", p + 2, x));
    if probe.get(p..) == Some("500") {
        let (exact, exact_exp) = split(&format!("{:.*e}", 1100, x));
        let tail = exact.get(p..).unwrap_or("");
        let tie = tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0');
        if tie {
            let (up, carry) = round_up_digits(&exact[..p]);
            digits = if carry { up[..p].to_string() } else { up };
            exp = exact_exp + i64::from(carry);
        }
    }
    (digits, exp)
}

/// `x.toPrecision(p)`.
fn to_precision(x: f64, p: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        let mut s = String::from("0");
        if p > 1 {
            s.push('.');
            s.extend(std::iter::repeat_n('0', p - 1));
        }
        return s;
    }
    let mut out = String::new();
    if x < 0.0 {
        out.push('-');
    }
    let (m, e) = precision_digits(x.abs(), p);
    let p_i = p as i64;
    if e < -6 || e >= p_i {
        out.push_str(&m[..1]);
        if p > 1 {
            out.push('.');
            out.push_str(&m[1..]);
        }
        let _ = write!(out, "e{}{}", if e >= 0 { '+' } else { '-' }, e.abs());
    } else if e == p_i - 1 {
        out.push_str(&m);
    } else if e >= 0 {
        let cut = (e + 1) as usize;
        out.push_str(&m[..cut]);
        out.push('.');
        out.push_str(&m[cut..]);
    } else {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-(e + 1)) as usize));
        out.push_str(&m);
    }
    out
}

/// `x.toFixed(f)`.
fn to_fixed(x: f64, f: usize) -> String {
    if !x.is_finite() {
        return js_f64(x);
    }
    if x.abs() >= 1e21 {
        return js_f64(x);
    }
    let neg = x < 0.0;
    let a = x.abs();
    let mut s = format!("{a:.f$}");
    let probe = format!("{:.*}", f + 3, a);
    if probe.ends_with("500") {
        let exact = format!("{a:.1100}");
        if let Some(dot) = exact.find('.') {
            let cut = dot + 1 + f;
            let tail = exact.get(cut..).unwrap_or("");
            if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
                let int_part = &exact[..dot];
                let frac = &exact[dot + 1..cut];
                let joined = format!("{int_part}{frac}");
                let (up, _) = round_up_digits(&joined);
                let split = up.len() - f;
                s = if f > 0 {
                    format!("{}.{}", &up[..split], &up[split..])
                } else {
                    up
                };
            }
        }
    }
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

// ---------------------------------------------------------------------------
// USDNode

#[derive(Clone, Debug)]
enum MetaValue {
    Text(String),
    Lines(Vec<String>),
}

/// Mirrors the r188 `USDNode` helper class.
#[derive(Clone, Debug)]
struct UsdNode {
    name: String,
    ty: String,
    metadata: Vec<(String, MetaValue)>,
    properties: Vec<(String, Vec<String>)>,
    children: Vec<UsdNode>,
}

impl UsdNode {
    fn new(name: impl Into<String>, ty: &str) -> Self {
        Self {
            name: name.into(),
            ty: ty.into(),
            metadata: Vec::new(),
            properties: Vec::new(),
            children: Vec::new(),
        }
    }
    fn add_metadata(&mut self, key: &str, value: impl Into<String>) {
        self.metadata
            .push((key.into(), MetaValue::Text(value.into())));
    }
    fn add_metadata_lines(&mut self, key: &str, lines: Vec<String>) {
        self.metadata.push((key.into(), MetaValue::Lines(lines)));
    }
    fn add_property(&mut self, property: impl Into<String>) {
        self.properties.push((property.into(), Vec::new()));
    }
    fn add_property_meta(&mut self, property: impl Into<String>, metadata: &[&str]) {
        self.properties.push((
            property.into(),
            metadata.iter().map(|s| s.to_string()).collect(),
        ));
    }
    fn add_child(&mut self, child: UsdNode) {
        self.children.push(child);
    }

    fn render(&self, indent: usize) -> String {
        let pad = "\t".repeat(indent);
        let formatted: Vec<String> = self
            .metadata
            .iter()
            .map(|(key, value)| match value {
                MetaValue::Lines(lines) => {
                    let mut out = vec![format!("{key} = {{")];
                    for line in lines {
                        out.push(format!("{pad}\t\t{line}"));
                    }
                    out.push(format!("{pad}\t}}"));
                    out.join("\n")
                }
                MetaValue::Text(v) => format!("{key} = {v}"),
            })
            .collect();
        let meta = if formatted.is_empty() {
            String::new()
        } else {
            let body: Vec<String> = formatted.iter().map(|l| format!("{pad}\t{l}")).collect();
            format!(" (\n{}\n{pad})", body.join("\n"))
        };
        let nl_pad = format!("\n{pad}\t");
        let properties: Vec<String> = self
            .properties
            .iter()
            .map(|(property, metadata)| {
                let property = property.replace('\n', &nl_pad);
                let metadata = if metadata.is_empty() {
                    String::new()
                } else {
                    let body: Vec<String> =
                        metadata.iter().map(|m| format!("{pad}\t\t{m}")).collect();
                    format!(" (\n{}\n{pad}\t)", body.join("\n"))
                };
                format!("{pad}\t{property}{metadata}")
            })
            .collect();
        let children: Vec<String> = self.children.iter().map(|c| c.render(indent + 1)).collect();

        let mut body_lines: Vec<String> = Vec::new();
        let has_properties = !properties.is_empty();
        body_lines.extend(properties);
        if !children.is_empty() {
            if has_properties {
                body_lines.push(String::new());
            }
            let n = children.len();
            for (i, c) in children.into_iter().enumerate() {
                body_lines.push(c);
                if i + 1 < n {
                    body_lines.push(String::new());
                }
            }
        }
        let body = body_lines.join("\n");
        let ty = if self.ty.is_empty() {
            String::new()
        } else {
            format!("{} ", self.ty)
        };
        format!(
            "{pad}def {ty}\"{}\"{meta}\n{pad}{{\n{body}\n{pad}}}",
            self.name
        )
    }
}

// ---------------------------------------------------------------------------
// Exporter

/// r188 `USDZExporter`. Only the synchronous `parse` over [`UsdzScene`]
/// records is provided (see the module docs for what is not ported).
#[derive(Clone, Copy, Debug, Default)]
pub struct USDZExporter;

struct Ctx<'a> {
    options: &'a UsdzExportOptions,
    scene_materials: &'a [UsdzMaterial],
    used_names: HashSet<String>,
    /// Insertion-ordered `files` object (after `model.usda`).
    files: Vec<(String, Vec<u8>)>,
    file_names: HashSet<String>,
    /// Insertion-ordered `materials` object (indices into the pool).
    materials: Vec<usize>,
    material_seen: HashSet<usize>,
}

/// Insertion-ordered `textures` object: the first insertion fixes the
/// position, later assignments with the same key replace the value.
#[derive(Default)]
struct TextureSet<'a> {
    order: Vec<(String, &'a UsdzTexture)>,
    index: BTreeMap<String, usize>,
}
impl<'a> TextureSet<'a> {
    fn insert(&mut self, key: String, texture: &'a UsdzTexture) {
        if let Some(&i) = self.index.get(&key) {
            self.order[i].1 = texture;
        } else {
            self.index.insert(key.clone(), self.order.len());
            self.order.push((key, texture));
        }
    }
}

impl USDZExporter {
    pub fn new() -> Self {
        Self
    }

    /// `parseAsync(scene, options)`: returns the USDZ archive bytes.
    pub fn parse(
        &self,
        scene: &UsdzScene,
        options: &UsdzExportOptions,
    ) -> Result<Vec<u8>, UsdzError> {
        let mut ctx = Ctx {
            options,
            scene_materials: &scene.materials,
            used_names: HashSet::new(),
            files: Vec::new(),
            file_names: HashSet::new(),
            materials: Vec::new(),
            material_seen: HashSet::new(),
        };
        let model_file_name = "model.usda";

        let has_animation = any_animation(&scene.root, 0)?;

        let mut root = UsdNode::new("Root", "Xform");
        let mut scenes_node = UsdNode::new("Scenes", "Scope");
        scenes_node.add_metadata("kind", "\"sceneLibrary\"");

        let scene_name = "Scene";
        let mut scene_node = UsdNode::new(scene_name, "Xform");
        scene_node.add_metadata_lines(
            "customData",
            vec![
                "bool preliminary_collidesWithEnvironment = 0".into(),
                format!("string sceneName = \"{scene_name}\""),
            ],
        );
        scene_node.add_metadata("sceneName", format!("\"{scene_name}\""));
        if options.include_anchoring_properties {
            scene_node.add_property(format!(
                "token preliminary:anchoring:type = \"{}\"",
                options.ar.anchoring_type
            ));
            scene_node.add_property(format!(
                "token preliminary:planeAnchoring:alignment = \"{}\"",
                options.ar.plane_anchoring_alignment
            ));
        }

        if scene.is_scene {
            build_hierarchy(&mut ctx, &scene.root, &mut scene_node, 0)?;
        } else {
            build_node(&mut ctx, &scene.root, &mut scene_node, 0)?;
        }
        scenes_node.add_child(scene_node);
        root.add_child(scenes_node);

        let mut textures = TextureSet::default();
        let materials_node = build_materials(&ctx, &mut textures, options.quick_look_compatible);

        let time_range = if has_animation {
            Some((
                options.animation_frame_rate,
                options.animation_duration * options.animation_frame_rate,
            ))
        } else {
            None
        };

        let output = format!(
            "{}\n{}\n\n{}",
            build_header(time_range),
            root.render(0),
            materials_node.render(0)
        );

        let mut entries: Vec<(String, &[u8])> = Vec::with_capacity(1 + ctx.files.len());
        entries.push((model_file_name.into(), output.as_bytes()));
        for (name, data) in &ctx.files {
            entries.push((name.clone(), data.as_slice()));
        }
        for (id, texture) in &textures.order {
            entries.push((
                format!("textures/Texture_{id}.{}", texture_extension(texture)),
                texture.data.as_slice(),
            ));
        }

        // 64 byte alignment
        let zip_entries: Vec<ZipWriteEntry<'_>> = entries
            .iter()
            .map(|(name, data)| ZipWriteEntry {
                name: name.as_str(),
                data,
            })
            .collect();
        Ok(zip_store(&zip_entries, 64)?)
    }
}

fn any_animation(node: &UsdzNode, depth: usize) -> Result<bool, UsdzError> {
    if depth > MAX_DEPTH {
        return Err(UsdzError::Limit);
    }
    if node
        .animation
        .as_ref()
        .is_some_and(UsdzNodeAnimation::has_tracks)
    {
        return Ok(true);
    }
    for c in &node.children {
        if any_animation(c, depth + 1)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn get_name(name: &str, id: u32, is_camera: bool, names: &mut HashSet<String>) -> String {
    let mut name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name = format!("_{name}");
    }
    if name.is_empty() {
        name = if is_camera { "Camera" } else { "Object" }.into();
    }
    if names.contains(&name) {
        name = format!("{name}_{id}");
    }
    names.insert(name.clone());
    name
}

fn texture_extension(texture: &UsdzTexture) -> &'static str {
    if texture.mime_type.as_deref() == Some("image/jpeg") {
        "jpg"
    } else {
        "png"
    }
}

fn build_header(time_range: Option<(f64, f64)>) -> String {
    let time_metadata = match time_range {
        Some((fps, end)) => format!(
            "\n\tstartTimeCode = 0\n\tendTimeCode = {}\n\ttimeCodesPerSecond = {}\n\tframesPerSecond = {}",
            js_f64(end),
            js_f64(fps),
            js_f64(fps)
        ),
        None => String::new(),
    };
    format!(
        "#usda 1.0\n(\n\tcustomLayerData = {{\n\t\tstring creator = \"Three.js USDZExporter\"\n\t}}\n\tdefaultPrim = \"Root\"\n\tmetersPerUnit = 1\n\tupAxis = \"Y\"{time_metadata}\n)\n"
    )
}

fn track_value(values: &[f32], i: usize) -> Result<f64, UsdzError> {
    values
        .get(i)
        .map(|v| f64::from(*v))
        .ok_or(UsdzError::Malformed(
            "keyframe track values shorter than times",
        ))
}

fn build_vector3_time_samples(
    op_name: &str,
    op_type: &str,
    track: &UsdzTrack,
    fps: f64,
) -> Result<String, UsdzError> {
    let mut samples = Vec::with_capacity(track.times.len());
    for (i, t) in track.times.iter().enumerate() {
        let o = i * 3;
        samples.push(format!(
            "{}: ({}, {}, {})",
            to_precision(f64::from(*t) * fps, PRECISION),
            to_precision(track_value(&track.values, o)?, PRECISION),
            to_precision(track_value(&track.values, o + 1)?, PRECISION),
            to_precision(track_value(&track.values, o + 2)?, PRECISION)
        ));
    }
    Ok(format!(
        "{op_type} {op_name}.timeSamples = {{\n\t{},\n}}",
        samples.join(",\n\t")
    ))
}

fn build_quaternion_time_samples(track: &UsdzTrack, fps: f64) -> Result<String, UsdzError> {
    let mut samples = Vec::with_capacity(track.times.len());
    // three.js quaternion order: (x, y, z, w); USD quatf order: (w, x, y, z)
    for (i, t) in track.times.iter().enumerate() {
        let o = i * 4;
        samples.push(format!(
            "{}: ({}, {}, {}, {})",
            to_precision(f64::from(*t) * fps, PRECISION),
            to_precision(track_value(&track.values, o + 3)?, PRECISION),
            to_precision(track_value(&track.values, o)?, PRECISION),
            to_precision(track_value(&track.values, o + 1)?, PRECISION),
            to_precision(track_value(&track.values, o + 2)?, PRECISION)
        ));
    }
    Ok(format!(
        "quatf xformOp:orient.timeSamples = {{\n\t{},\n}}",
        samples.join(",\n\t")
    ))
}

// Xform

fn build_hierarchy(
    ctx: &mut Ctx<'_>,
    object: &UsdzNode,
    parent: &mut UsdNode,
    depth: usize,
) -> Result<(), UsdzError> {
    for child in &object.children {
        build_node(ctx, child, parent, depth + 1)?;
    }
    Ok(())
}

fn build_node(
    ctx: &mut Ctx<'_>,
    object: &UsdzNode,
    parent: &mut UsdNode,
    depth: usize,
) -> Result<(), UsdzError> {
    if depth > MAX_DEPTH {
        return Err(UsdzError::Limit);
    }
    if !object.visible && ctx.options.only_visible {
        return Ok(());
    }

    let mut child_node = if let Some(mesh) = &object.mesh {
        let pool = ctx.scene_materials;
        let mut mesh_materials: Vec<&UsdzMaterial> = Vec::with_capacity(mesh.materials.len());
        for &index in &mesh.materials {
            let material = pool
                .get(index)
                .ok_or(UsdzError::Malformed("mesh material index out of range"))?;
            if ctx.material_seen.insert(index) {
                ctx.materials.push(index);
            }
            mesh_materials.push(material);
        }
        let flat_shading = mesh_materials.iter().all(|m| m.flat_shading);

        if mesh_materials.len() == 1 {
            let file_name = format!(
                "geometries/Geometry_{}{}.usda",
                mesh.geometry_id,
                if flat_shading { "_flat" } else { "" }
            );
            if !ctx.file_names.contains(&file_name) {
                let mesh_object = build_mesh_object(&mesh.geometry, flat_shading)?;
                let text = format!("{}\n{}", build_header(None), mesh_object.render(0));
                ctx.file_names.insert(file_name.clone());
                ctx.files.push((file_name, text.into_bytes()));
            }
        }

        build_mesh(ctx, object, mesh, &mesh_materials, flat_shading)?
    } else if let Some(camera) = &object.camera {
        build_camera(ctx, object, camera)?
    } else {
        build_xform(ctx, object, false)?
    };

    build_hierarchy(ctx, object, &mut child_node, depth)?;
    parent.add_child(child_node);
    Ok(())
}

fn vec3_precision(v: [f32; 3]) -> String {
    format!(
        "({}, {}, {})",
        to_precision(f64::from(v[0]), PRECISION),
        to_precision(f64::from(v[1]), PRECISION),
        to_precision(f64::from(v[2]), PRECISION)
    )
}

fn add_transform_properties(
    ctx: &Ctx<'_>,
    node: &mut UsdNode,
    object: &UsdzNode,
) -> Result<(), UsdzError> {
    let anim = object.animation.as_ref().filter(|a| a.has_tracks());
    let has_pivot = object.pivot.is_some();

    if !has_pivot && anim.is_none() {
        let transform = build_matrix(&object.matrix);
        node.add_property(format!("matrix4d xformOp:transform = {transform}"));
        node.add_property("uniform token[] xformOpOrder = [\"xformOp:transform\"]");
        return Ok(());
    }

    // Per-op layout: animated channels use timeSamples, others stay static.
    // Pivot ops (when present) are always static.
    let fps = ctx.options.animation_frame_rate;
    let q = object.quaternion;

    if let Some(track) = anim.and_then(|a| a.position.as_ref()) {
        node.add_property(build_vector3_time_samples(
            "xformOp:translate",
            "float3",
            track,
            fps,
        )?);
    } else {
        node.add_property(format!(
            "float3 xformOp:translate = {}",
            vec3_precision(object.position)
        ));
    }

    if let Some(piv) = object.pivot {
        node.add_property(format!(
            "float3 xformOp:translate:pivot = {}",
            vec3_precision(piv)
        ));
    }

    if let Some(track) = anim.and_then(|a| a.quaternion.as_ref()) {
        node.add_property(build_quaternion_time_samples(track, fps)?);
    } else {
        node.add_property(format!(
            "quatf xformOp:orient = ({}, {}, {}, {})",
            to_precision(f64::from(q[3]), PRECISION),
            to_precision(f64::from(q[0]), PRECISION),
            to_precision(f64::from(q[1]), PRECISION),
            to_precision(f64::from(q[2]), PRECISION)
        ));
    }

    if let Some(track) = anim.and_then(|a| a.scale.as_ref()) {
        node.add_property(build_vector3_time_samples(
            "xformOp:scale",
            "float3",
            track,
            fps,
        )?);
    } else {
        node.add_property(format!(
            "float3 xformOp:scale = {}",
            vec3_precision(object.scale)
        ));
    }

    if has_pivot {
        node.add_property("uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:translate:pivot\", \"xformOp:orient\", \"xformOp:scale\", \"!invert!xformOp:translate:pivot\"]");
    } else {
        node.add_property(
            "uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:orient\", \"xformOp:scale\"]",
        );
    }
    Ok(())
}

fn build_xform(
    ctx: &mut Ctx<'_>,
    object: &UsdzNode,
    is_camera: bool,
) -> Result<UsdNode, UsdzError> {
    let name = get_name(&object.name, object.id, is_camera, &mut ctx.used_names);
    // (negative determinant only triggers a console warning in JS)
    let mut node = UsdNode::new(name, if is_camera { "Camera" } else { "Xform" });
    add_transform_properties(ctx, &mut node, object)?;
    Ok(node)
}

fn build_mesh(
    ctx: &mut Ctx<'_>,
    object: &UsdzNode,
    mesh: &UsdzMesh,
    materials: &[&UsdzMaterial],
    flat_shading: bool,
) -> Result<UsdNode, UsdzError> {
    let mut node = build_xform(ctx, object, false)?;
    if let [material] = materials {
        node.add_metadata(
            "prepend references",
            format!(
                "@./geometries/Geometry_{}{}.usda@</Geometry>",
                mesh.geometry_id,
                if flat_shading { "_flat" } else { "" }
            ),
        );
        node.add_metadata("prepend apiSchemas", "[\"MaterialBindingAPI\"]");
        node.add_property(format!(
            "rel material:binding = </Materials/Material_{}>",
            material.id
        ));
    } else {
        node.add_child(build_mesh_node(
            &mesh.geometry,
            flat_shading,
            Some(materials),
        )?);
    }
    Ok(node)
}

fn build_matrix(e: &[f32; 16]) -> String {
    let row = |o: usize| {
        format!(
            "({}, {}, {}, {})",
            js_f32(e[o]),
            js_f32(e[o + 1]),
            js_f32(e[o + 2]),
            js_f32(e[o + 3])
        )
    };
    format!("( {}, {}, {}, {} )", row(0), row(4), row(8), row(12))
}

// Mesh

fn build_mesh_object(
    geometry: &BufferGeometryData,
    flat_shading: bool,
) -> Result<UsdNode, UsdzError> {
    let mut node = UsdNode::new("Geometry", "");
    node.add_child(build_mesh_node(geometry, flat_shading, None)?);
    Ok(node)
}

fn element_count(geometry: &BufferGeometryData) -> Result<usize, UsdzError> {
    match &geometry.index {
        Some(index) => Ok(index.len()),
        None => Ok(geometry
            .attributes
            .get("position")
            .ok_or(UsdzError::Malformed("geometry has no position attribute"))?
            .count()),
    }
}

fn build_mesh_node(
    geometry: &BufferGeometryData,
    flat_shading: bool,
    materials: Option<&[&UsdzMaterial]>,
) -> Result<UsdNode, UsdzError> {
    let attributes = &geometry.attributes;
    let position = attributes
        .get("position")
        .ok_or(UsdzError::Malformed("geometry has no position attribute"))?;
    let count = position.count();

    let mut node = UsdNode::new("Geometry", "Mesh");
    node.add_property(format!(
        "int[] faceVertexCounts = [{}]",
        build_mesh_vertex_count(geometry)?
    ));
    node.add_property(format!(
        "int[] faceVertexIndices = [{}]",
        build_mesh_vertex_indices(geometry)?
    ));

    if !flat_shading {
        node.add_property_meta(
            format!(
                "normal3f[] normals = [{}]",
                build_vector3_array(attributes.get("normal"), count)?
            ),
            &["interpolation = \"vertex\""],
        );
    }

    node.add_property(format!(
        "point3f[] points = [{}]",
        build_vector3_array(Some(position), count)?
    ));

    for i in 0..4 {
        let id = if i > 0 { i.to_string() } else { String::new() };
        if let Some(attribute) = attributes.get(&format!("uv{id}")) {
            node.add_property_meta(
                format!(
                    "texCoord2f[] primvars:st{id} = [{}]",
                    build_vector2_array(attribute)?
                ),
                &["interpolation = \"vertex\""],
            );
        }
    }

    if let Some(color) = attributes.get("color") {
        node.add_property_meta(
            format!(
                "color3f[] primvars:displayColor = [{}]",
                build_vector3_array(Some(color), count)?
            ),
            &["interpolation = \"vertex\""],
        );
    }

    node.add_property("uniform token subdivisionScheme = \"none\"");

    if let Some(materials) = materials {
        let total_faces = element_count(geometry)? / 3;
        for (i, group) in geometry.groups.iter().enumerate() {
            let Some(material) = materials.get(group.material_index) else {
                continue;
            };
            let start_face = group.start / 3;
            let end_face = start_face.saturating_add(group.count / 3).min(total_faces);
            let indices: Vec<String> = (start_face..end_face).map(|j| j.to_string()).collect();

            let mut subset = UsdNode::new(format!("subset_{i}"), "GeomSubset");
            subset.add_metadata("prepend apiSchemas", "[\"MaterialBindingAPI\"]");
            subset.add_property("uniform token elementType = \"face\"");
            subset.add_property("uniform token familyName = \"materialBind\"");
            subset.add_property(format!("int[] indices = [{}]", indices.join(", ")));
            subset.add_property(format!(
                "rel material:binding = </Materials/Material_{}>",
                material.id
            ));
            node.add_child(subset);
        }
    }

    Ok(node)
}

fn build_mesh_vertex_count(geometry: &BufferGeometryData) -> Result<String, UsdzError> {
    let count = element_count(geometry)?;
    if count % 3 != 0 {
        // `Array( count / 3 )` throws RangeError for fractional lengths.
        return Err(UsdzError::Malformed("element count not a multiple of 3"));
    }
    let faces = count / 3;
    let mut out = String::with_capacity(faces.saturating_mul(3));
    for i in 0..faces {
        if i > 0 {
            out.push_str(", ");
        }
        out.push('3');
    }
    Ok(out)
}

fn build_mesh_vertex_indices(geometry: &BufferGeometryData) -> Result<String, UsdzError> {
    let mut out = String::new();
    match &geometry.index {
        Some(index) => {
            for (i, v) in index.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{v}");
            }
        }
        None => {
            let length = element_count(geometry)?;
            for i in 0..length {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{i}");
            }
        }
    }
    Ok(out)
}

/// `attribute.getX/getY/getZ(i)`: reads `array[i * itemSize + k]`
/// (denormalized), which for `k >= itemSize` reaches into the next item.
fn raw_component(attribute: &AttributeData, i: usize, k: usize) -> Result<f64, UsdzError> {
    let size = attribute.item_size();
    let flat = i
        .checked_mul(size)
        .and_then(|v| v.checked_add(k))
        .ok_or(UsdzError::Limit)?;
    attribute
        .get_component(flat / size, flat % size)
        .map_err(|_| UsdzError::Malformed("attribute component read past the end"))
}

fn build_vector3_array(
    attribute: Option<&AttributeData>,
    count: usize,
) -> Result<String, UsdzError> {
    let mut out = String::new();
    let Some(attribute) = attribute else {
        // 'USDZExporter: Normals missing.'
        for i in 0..count {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str("(0, 0, 0)");
        }
        return Ok(out);
    };
    for i in 0..attribute.count() {
        let x = raw_component(attribute, i, 0)?;
        let y = raw_component(attribute, i, 1)?;
        let z = raw_component(attribute, i, 2)?;
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            "({}, {}, {})",
            to_precision(x, PRECISION),
            to_precision(y, PRECISION),
            to_precision(z, PRECISION)
        );
    }
    Ok(out)
}

fn build_vector2_array(attribute: &AttributeData) -> Result<String, UsdzError> {
    let mut out = String::new();
    for i in 0..attribute.count() {
        let x = raw_component(attribute, i, 0)?;
        let y = raw_component(attribute, i, 1)?;
        // `1 - y.toPrecision( PRECISION )` coerces the string back to a number.
        let y_num: f64 = to_precision(y, PRECISION).parse().unwrap_or(f64::NAN);
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            "({}, {})",
            to_precision(x, PRECISION),
            js_f64(1.0 - y_num)
        );
    }
    Ok(out)
}

// Materials

fn build_materials<'a>(
    ctx: &Ctx<'a>,
    textures: &mut TextureSet<'a>,
    quick_look_compatible: bool,
) -> UsdNode {
    let mut node = UsdNode::new("Materials", "");
    for &index in &ctx.materials {
        if let Some(material) = ctx.scene_materials.get(index) {
            node.add_child(build_material(material, textures, quick_look_compatible));
        }
    }
    node
}

fn build_color(c: [f64; 3]) -> String {
    format!("({}, {}, {})", js_f64(c[0]), js_f64(c[1]), js_f64(c[2]))
}

fn build_color4(c: [f64; 3], alpha: f64) -> String {
    format!(
        "({}, {}, {}, {})",
        js_f64(c[0]),
        js_f64(c[1]),
        js_f64(c[2]),
        js_f64(alpha)
    )
}

fn build_vector2(v: [f64; 2]) -> String {
    format!("({}, {})", js_f64(v[0]), js_f64(v[1]))
}

/// `color.getHex() > 0` with the default linear-sRGB working space.
fn hex_nonzero(c: [f64; 3]) -> bool {
    c.iter().any(|&v| {
        let s = if v < 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(0.41666) - 0.055
        };
        ((s * 255.0).clamp(0.0, 255.0) + 0.5).floor() >= 1.0
    })
}

fn wrapping(w: u32) -> &'static str {
    match w {
        REPEAT_WRAPPING => "repeat",
        CLAMP_TO_EDGE_WRAPPING => "clamp",
        MIRRORED_REPEAT_WRAPPING => "mirror",
        _ => "undefined",
    }
}

fn build_texture_nodes<'a>(
    material: &UsdzMaterial,
    textures: &mut TextureSet<'a>,
    quick_look_compatible: bool,
    texture: &'a UsdzTexture,
    map_type: &str,
    color: Option<[f64; 3]>,
) -> [UsdNode; 3] {
    let id = format!("{}_{}", texture.source_id, texture.flip_y);
    textures.insert(id.clone(), texture);

    let uv = if texture.channel > 0 {
        format!("st{}", texture.channel)
    } else {
        "st".to_string()
    };

    let repeat = texture.repeat;
    let mut offset = texture.offset;
    let rotation = texture.rotation;

    // rotation is around the wrong point. after rotation we need to shift
    // offset again so that we're rotating around the right spot
    let x_rotation_offset = rotation.sin();
    let y_rotation_offset = rotation.cos();

    // texture coordinates start in the opposite corner, need to correct
    offset[1] = 1.0 - offset[1] - repeat[1];

    if quick_look_compatible {
        offset[0] /= repeat[0];
        offset[1] /= repeat[1];
        offset[0] += x_rotation_offset / repeat[0];
        offset[1] += y_rotation_offset - 1.0;
    } else {
        offset[0] += x_rotation_offset * repeat[0];
        offset[1] += (1.0 - y_rotation_offset) * repeat[1];
    }

    let mid = material.id;

    let mut primvar_reader = UsdNode::new(format!("PrimvarReader_{map_type}"), "Shader");
    primvar_reader.add_property("uniform token info:id = \"UsdPrimvarReader_float2\"");
    primvar_reader.add_property("float2 inputs:fallback = (0.0, 0.0)");
    primvar_reader.add_property(format!("string inputs:varname = \"{uv}\""));
    primvar_reader.add_property("float2 outputs:result");

    let mut transform2d = UsdNode::new(format!("Transform2d_{map_type}"), "Shader");
    transform2d.add_property("uniform token info:id = \"UsdTransform2d\"");
    transform2d.add_property(format!(
        "float2 inputs:in.connect = </Materials/Material_{mid}/PrimvarReader_{map_type}.outputs:result>"
    ));
    transform2d.add_property(format!(
        "float inputs:rotation = {}",
        to_fixed(rotation * (180.0 / std::f64::consts::PI), PRECISION)
    ));
    transform2d.add_property(format!("float2 inputs:scale = {}", build_vector2(repeat)));
    transform2d.add_property(format!(
        "float2 inputs:translation = {}",
        build_vector2(offset)
    ));
    transform2d.add_property("float2 outputs:result");

    let mut texture_node = UsdNode::new(format!("Texture_{}_{map_type}", texture.id), "Shader");
    texture_node.add_property("uniform token info:id = \"UsdUVTexture\"");
    texture_node.add_property(format!(
        "asset inputs:file = @textures/Texture_{id}.{}@",
        texture_extension(texture)
    ));
    texture_node.add_property(format!(
        "float2 inputs:st.connect = </Materials/Material_{mid}/Transform2d_{map_type}.outputs:result>"
    ));

    if let Some(color) = color {
        let alpha = if map_type == "diffuse" {
            material.opacity
        } else {
            1.0
        };
        texture_node.add_property(format!(
            "float4 inputs:scale = {}",
            build_color4(color, alpha)
        ));
    }

    if map_type == "normal" {
        // only the x component is used, as in GLTFExporter
        let scale = material.normal_scale[0];
        texture_node.add_property(format!(
            "float4 inputs:scale = ({}, {}, 2, 1)",
            js_f64(2.0 * scale),
            js_f64(2.0 * scale)
        ));
        texture_node.add_property(format!(
            "float4 inputs:bias = ({}, {}, -1, 0)",
            js_f64(-scale),
            js_f64(-scale)
        ));
    }

    texture_node.add_property(format!(
        "token inputs:sourceColorSpace = \"{}\"",
        if texture.srgb { "sRGB" } else { "raw" }
    ));
    texture_node.add_property(format!(
        "token inputs:wrapS = \"{}\"",
        wrapping(texture.wrap_s)
    ));
    texture_node.add_property(format!(
        "token inputs:wrapT = \"{}\"",
        wrapping(texture.wrap_t)
    ));
    texture_node.add_property("float outputs:r");
    texture_node.add_property("float outputs:g");
    texture_node.add_property("float outputs:b");
    texture_node.add_property("float3 outputs:rgb");

    if material.transparent || material.alpha_test > 0.0 {
        texture_node.add_property("float outputs:a");
    }

    [primvar_reader, transform2d, texture_node]
}

fn build_material<'a>(
    material: &'a UsdzMaterial,
    textures: &mut TextureSet<'a>,
    quick_look_compatible: bool,
) -> UsdNode {
    // https://graphics.pixar.com/usd/docs/UsdPreviewSurface-Proposal.html
    let mid = material.id;
    let mut material_node = UsdNode::new(format!("Material_{mid}"), "Material");
    let add_nodes = |material_node: &mut UsdNode,
                     textures: &mut TextureSet<'a>,
                     texture: &'a UsdzTexture,
                     map_type: &str,
                     color: Option<[f64; 3]>| {
        for n in build_texture_nodes(
            material,
            textures,
            quick_look_compatible,
            texture,
            map_type,
            color,
        ) {
            material_node.add_child(n);
        }
    };

    let mut surface = UsdNode::new("PreviewSurface", "Shader");
    surface.add_property("uniform token info:id = \"UsdPreviewSurface\"");

    if let Some(map) = &material.map {
        surface.add_property(format!(
            "color3f inputs:diffuseColor.connect = </Materials/Material_{mid}/Texture_{}_diffuse.outputs:rgb>",
            map.id
        ));
        if material.transparent {
            surface.add_property(format!(
                "float inputs:opacity.connect = </Materials/Material_{mid}/Texture_{}_diffuse.outputs:a>",
                map.id
            ));
        } else if material.alpha_test > 0.0 {
            surface.add_property(format!(
                "float inputs:opacity.connect = </Materials/Material_{mid}/Texture_{}_diffuse.outputs:a>",
                map.id
            ));
            surface.add_property(format!(
                "float inputs:opacityThreshold = {}",
                js_f64(material.alpha_test)
            ));
        }
        add_nodes(
            &mut material_node,
            textures,
            map,
            "diffuse",
            Some(material.color),
        );
    } else {
        surface.add_property(format!(
            "color3f inputs:diffuseColor = {}",
            build_color(material.color)
        ));
    }

    if let Some(emissive) = material.emissive {
        let intensity = material.emissive_intensity.unwrap_or(1.0);
        let emissive_color = [
            emissive[0] * intensity,
            emissive[1] * intensity,
            emissive[2] * intensity,
        ];
        if let Some(map) = &material.emissive_map {
            surface.add_property(format!(
                "color3f inputs:emissiveColor.connect = </Materials/Material_{mid}/Texture_{}_emissive.outputs:rgb>",
                map.id
            ));
            add_nodes(
                &mut material_node,
                textures,
                map,
                "emissive",
                Some(emissive_color),
            );
        } else if hex_nonzero(emissive) {
            surface.add_property(format!(
                "color3f inputs:emissiveColor = {}",
                build_color(emissive_color)
            ));
        }
    }

    if let Some(map) = &material.normal_map {
        surface.add_property(format!(
            "normal3f inputs:normal.connect = </Materials/Material_{mid}/Texture_{}_normal.outputs:rgb>",
            map.id
        ));
        add_nodes(&mut material_node, textures, map, "normal", None);
    }

    if let Some(map) = &material.ao_map {
        surface.add_property(format!(
            "float inputs:occlusion.connect = </Materials/Material_{mid}/Texture_{}_occlusion.outputs:r>",
            map.id
        ));
        let i = material.ao_map_intensity.unwrap_or(1.0);
        add_nodes(
            &mut material_node,
            textures,
            map,
            "occlusion",
            Some([i, i, i]),
        );
    }

    if let Some(map) = &material.roughness_map {
        surface.add_property(format!(
            "float inputs:roughness.connect = </Materials/Material_{mid}/Texture_{}_roughness.outputs:g>",
            map.id
        ));
        // `new Color( undefined, undefined, undefined )` stays white.
        let r = material.roughness.map_or([1.0; 3], |r| [r, r, r]);
        add_nodes(&mut material_node, textures, map, "roughness", Some(r));
    } else {
        surface.add_property(format!(
            "float inputs:roughness = {}",
            js_f64(material.roughness.unwrap_or(1.0))
        ));
    }

    if let Some(map) = &material.metalness_map {
        surface.add_property(format!(
            "float inputs:metallic.connect = </Materials/Material_{mid}/Texture_{}_metallic.outputs:b>",
            map.id
        ));
        let m = material.metalness.map_or([1.0; 3], |m| [m, m, m]);
        add_nodes(&mut material_node, textures, map, "metallic", Some(m));
    } else {
        surface.add_property(format!(
            "float inputs:metallic = {}",
            js_f64(material.metalness.unwrap_or(0.0))
        ));
    }

    if let Some(map) = &material.alpha_map {
        surface.add_property(format!(
            "float inputs:opacity.connect = </Materials/Material_{mid}/Texture_{}_opacity.outputs:r>",
            map.id
        ));
        surface.add_property("float inputs:opacityThreshold = 0.0001");
        add_nodes(&mut material_node, textures, map, "opacity", None);
    } else {
        surface.add_property(format!(
            "float inputs:opacity = {}",
            js_f64(material.opacity)
        ));
    }

    if let Some(physical) = &material.physical {
        if let Some(map) = &physical.clearcoat_map {
            surface.add_property(format!(
                "float inputs:clearcoat.connect = </Materials/Material_{mid}/Texture_{}_clearcoat.outputs:r>",
                map.id
            ));
            let c = physical.clearcoat;
            add_nodes(
                &mut material_node,
                textures,
                map,
                "clearcoat",
                Some([c, c, c]),
            );
        } else {
            surface.add_property(format!(
                "float inputs:clearcoat = {}",
                js_f64(physical.clearcoat)
            ));
        }

        if let Some(map) = &physical.clearcoat_roughness_map {
            surface.add_property(format!(
                "float inputs:clearcoatRoughness.connect = </Materials/Material_{mid}/Texture_{}_clearcoatRoughness.outputs:g>",
                map.id
            ));
            let c = physical.clearcoat_roughness;
            add_nodes(
                &mut material_node,
                textures,
                map,
                "clearcoatRoughness",
                Some([c, c, c]),
            );
        } else {
            surface.add_property(format!(
                "float inputs:clearcoatRoughness = {}",
                js_f64(physical.clearcoat_roughness)
            ));
        }

        surface.add_property(format!("float inputs:ior = {}", js_f64(physical.ior)));
    }

    surface.add_property("int inputs:useSpecularWorkflow = 0");
    surface.add_property("token outputs:surface");

    material_node.add_child(surface);
    material_node.add_property(format!(
        "token outputs:surface.connect = </Materials/Material_{mid}/PreviewSurface.outputs:surface>"
    ));
    material_node
}

/// `Math.min` / `Math.max` (NaN propagates).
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

fn build_camera(
    ctx: &mut Ctx<'_>,
    object: &UsdzNode,
    camera: &UsdzCamera,
) -> Result<UsdNode, UsdzError> {
    let mut node = build_xform(ctx, object, true)?;
    let p = |v: f64| to_precision(v, PRECISION);
    match *camera {
        UsdzCamera::Orthographic {
            left,
            right,
            top,
            bottom,
            near,
            far,
            zoom,
        } => {
            node.add_property("token projection = \"orthographic\"");
            node.add_property(format!("float2 clippingRange = ({}, {})", p(near), p(far)));
            node.add_property(format!(
                "float horizontalAperture = {}",
                p((right - left) / zoom * 10.0)
            ));
            node.add_property(format!(
                "float verticalAperture = {}",
                p((top - bottom) / zoom * 10.0)
            ));
            if left + right != 0.0 {
                node.add_property(format!(
                    "float horizontalApertureOffset = {}",
                    p((right + left) / 2.0 * 10.0)
                ));
            }
            if top + bottom != 0.0 {
                node.add_property(format!(
                    "float verticalApertureOffset = {}",
                    p((top + bottom) / 2.0 * 10.0)
                ));
            }
        }
        UsdzCamera::Perspective {
            fov,
            aspect,
            near,
            far,
            zoom,
            focus,
            film_gauge,
        } => {
            node.add_property("token projection = \"perspective\"");
            node.add_property(format!("float2 clippingRange = ({}, {})", p(near), p(far)));
            let film_width = film_gauge * js_min(aspect, 1.0);
            let film_height = film_gauge / js_max(aspect, 1.0);
            let v_extent_slope = ((std::f64::consts::PI / 180.0) * 0.5 * fov).tan();
            let focal_length = 0.5 * film_height / v_extent_slope;
            node.add_property(format!("float horizontalAperture = {}", p(film_width)));
            node.add_property(format!("float verticalAperture = {}", p(film_height)));
            node.add_property(format!("float focalLength = {}", p(focal_length * zoom)));
            node.add_property(format!("float focusDistance = {}", p(focus)));
        }
    }
    Ok(node)
}
