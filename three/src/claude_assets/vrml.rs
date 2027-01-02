//! VRML 2.0 (VRML97) loader: source-level port of Three.js r188
//! `examples/jsm/loaders/VRMLLoader.js` (reference commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391, blob path
//! `examples/jsm/loaders/VRMLLoader.js`).
//!
//! # Ported
//! - Version check (`data.indexOf( '#VRML V2.0' )`).
//! - `createTokens`/`VRMLLexer`/`VRMLParser`/`createVisitor`: the chevrotain
//!   lexer and CST parser are replaced by a hand-written tokenizer and LL(1)
//!   recursive-descent parser (`vrml/parser.rs`) that yields the same tree:
//!   nodes, fields, `DEF`/`USE`, MF/SF values flattened in `processField`
//!   category order (node, use, string, number, hex, TRUE, FALSE, NULL),
//!   string values with `'`/`"` stripped and escapes kept verbatim, and
//!   `ROUTE`s (parsed into [`VrmlTree::routes`] and then ignored, as in JS).
//! - `parseTree`, `buildNodeMap` (only fields whose `type === 'node'` are
//!   traversed), `getNode` build cache, `resolveUSE` (Object3D / Material /
//!   Texture results are cloned; a cloned texture loses `__type` like
//!   `Texture.clone()`), DEF naming of builds that own a `name`.
//! - Builders: `buildGroupingNode` (Anchor, Group, Transform, Collision),
//!   `buildBackgroundNode` (sky/ground `SphereGeometry` + `paintFaces`),
//!   `buildShapeNode` (Mesh / Points / LineSegments / hidden Object3D),
//!   `buildAppearanceNode` (incl. PixelTexture lighting rules and texture
//!   transform), `buildMaterialNode`, `buildImageTextureNode` (URL only),
//!   `buildPixelTextureNode` (+ `parseHexColor`, `getTextureType`),
//!   `buildTextureTransformNode`, `buildGeometricNode`, `buildWorldInfoNode`,
//!   `buildCamera` (PerspectiveCamera / OrthographicCamera, window aspect = 1),
//!   `buildIndexedFaceSetNode` (convex fan triangulation, ccw, colorPerVertex,
//!   normalPerVertex, index/face variants, texCoord, creaseAngle normals),
//!   `buildIndexedLineSetNode`, `buildPointSetNode`, `buildBoxNode`,
//!   `buildConeNode`, `buildCylinderNode`, `buildSphereNode`,
//!   `buildElevationGridNode`, `buildExtrusionNode` (incl. caps) and all
//!   helper functions (see `vrml/geom.rs`).
//! - `console.warn` calls become entries in [`VrmlScene::warnings`].
//!
//! # Not ported / replaced
//! - `load()`, `FileLoader`, `LoadingManager`, `TextureLoader`: only
//!   [`VRMLLoader::parse`] from text. Image textures are recorded as URL
//!   strings ([`VrmlTextureSource::Image`]) with the resolved URL
//!   `(resourcePath || path) + url` the JS `TextureLoader` would request; no
//!   image is fetched or decoded.
//! - Box, Cone, Cylinder and Sphere nodes produce parameter records
//!   ([`VrmlGeometryKind::Box`] etc.) holding the exact three.js constructor
//!   arguments and the `rotateY( Math.PI / 2 )` the JS applies; the crate's
//!   `primitives.rs` builders do not support `thetaStart`/`phiStart`, so they
//!   are not invoked. [`VrmlSphereParams::to_buffer_geometry`] builds the
//!   sphere with a local port of r188 `SphereGeometry`.
//! - Nodes the JS leaves unsupported (build returns `undefined`, so they and
//!   their children are dropped from the scene): Billboard, Inline, LOD,
//!   Switch, AudioClip, DirectionalLight, PointLight, Script, Sound,
//!   SpotLight, CylinderSensor, PlaneSensor, ProximitySensor, SphereSensor,
//!   TimeSensor, TouchSensor, VisibilitySensor, Text, FontStyle,
//!   MovieTexture, ColorInterpolator, CoordinateInterpolator,
//!   NormalInterpolator, OrientationInterpolator, PositionInterpolator,
//!   ScalarInterpolator, Fog, NavigationInfo, Viewpoint. Their names are
//!   listed in [`VrmlScene::unsupported_nodes`]. ROUTEs / animation are not
//!   evaluated (the JS ignores them too).
//!
//! # Additions beyond the JS (do not affect the scene graph)
//! - [`VrmlScene::aux_records`]: Viewpoint, DirectionalLight, PointLight and
//!   SpotLight nodes are additionally reported as plain records with VRML97
//!   spec defaults and their raw local field values (no world transform).
//! - [`VrmlScene::tree`] exposes the parsed node tree.
//!
//! # Known deviations from the JS
//! - Chevrotain lexes the whole input before parsing; this parser lexes
//!   lazily, so when a file has both a lexing and a parsing error the
//!   reported error may differ (both are fatal, as in JS).
//! - JS `TypeError`s on malformed content (USE of an unknown DEF, USE cycles
//!   (stack overflow in JS), `getNode` on a non-node value, a Shape whose
//!   `appearance`/`geometry` resolves to the wrong kind of build, emissive or
//!   specular colors applied after a NULL material, pixel hex parsing on a
//!   non-string, missing `coord` with non-empty faces, missing
//!   `IndexedLineSet.coordIndex` or `ElevationGrid.height`, Background color
//!   lists without angles) are returned as [`VrmlError::Malformed`]. Where
//!   the JS would silently assign a non-texture/non-material object it is
//!   also rejected as malformed.
//! - Out-of-range indices produce `NaN` exactly like JS `undefined` stored
//!   into a `Float32Array`; `Float32BufferAttribute( array, n )` with a
//!   length that is not a multiple of `n` (PointSet positions/colors) is
//!   truncated to whole items (the JS keeps the trailing scalars in the
//!   array but its `count` ignores them).
//! - Vertex-normal buckets of `computeNormalAttribute` are keyed by the
//!   numeric index (the JS object key is `String( index )`, which only
//!   differs for non-number index values).
//! - Extrusion caps use the crate's `ShapeUtils::triangulate_shape`
//!   (earcut-based, validated input) instead of JS `ShapeUtils`/Earcut; the
//!   triangle order may differ and contours the crate rejects (self
//!   intersecting, repeated points, NaN) produce no cap plus a warning.
//! - Non-number values in a few places use an approximate JS `String()` /
//!   `parseInt()` / `Color.set()` (e.g. a string passed to `new Color( r )`
//!   keeps white instead of CSS parsing).
//! - Limits: input at most [`MAX_INPUT_BYTES`], at most [`MAX_VALUES`]
//!   parsed values, nesting / USE resolution depth at most [`MAX_DEPTH`],
//!   each generated attribute at most [`MAX_OUTPUT_SCALARS`] scalars, pixel
//!   textures at most [`MAX_PIXEL_BYTES`]; exceeding one gives
//!   [`VrmlError::Limit`].
//!
//! Colors are stored in the linear working space, i.e. after the
//! `SRGBColorSpace` -> working conversion the JS performs
//! (`ColorManagement.enabled` is assumed true, the three.js default).

mod builder;
mod geom;
mod js;
mod parser;

use crate::{AttributeError, BufferGeometryData};
use js::Jv;
use std::fmt;
use std::sync::Arc;

/// Maximum accepted input size in bytes.
pub const MAX_INPUT_BYTES: usize = 256 * 1024 * 1024;
/// Maximum number of parsed nodes plus field values.
pub const MAX_VALUES: usize = 1 << 25;
/// Maximum node nesting depth and USE resolution depth.
pub const MAX_DEPTH: usize = 256;
/// Maximum number of scalars in one generated attribute.
pub const MAX_OUTPUT_SCALARS: usize = 16_777_216;
/// Maximum PixelTexture byte size (`4 * width * height`).
pub const MAX_PIXEL_BYTES: usize = 1 << 28;

/// Errors of [`VRMLLoader::parse`].
#[derive(Clone, Debug, PartialEq)]
pub enum VrmlError {
    /// `THREE.VRMLLexer: Version of VRML asset not supported.`
    UnsupportedVersion,
    /// `THREE.VRMLLexer: Lexing errors detected.` at a byte offset.
    Lex { offset: usize },
    /// `THREE.VRMLLoader: Parsing errors detected.` at a byte offset.
    Parse {
        offset: usize,
        message: &'static str,
    },
    /// Content the JS would fail on at build time.
    Malformed(&'static str),
    /// Unsupported feature.
    Unsupported(&'static str),
    /// A size or depth limit was exceeded.
    Limit,
    /// Attribute construction failed.
    Attribute(AttributeError),
}

impl fmt::Display for VrmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VrmlError::UnsupportedVersion => write!(f, "VRML: version of VRML asset not supported"),
            VrmlError::Lex { offset } => write!(f, "VRML: lexing error at byte {offset}"),
            VrmlError::Parse { offset, message } => {
                write!(f, "VRML: parsing error at byte {offset}: {message}")
            }
            VrmlError::Malformed(m) => write!(f, "VRML: malformed content: {m}"),
            VrmlError::Unsupported(m) => write!(f, "VRML: unsupported: {m}"),
            VrmlError::Limit => write!(f, "VRML: size limit exceeded"),
            VrmlError::Attribute(e) => write!(f, "VRML: {e}"),
        }
    }
}

impl std::error::Error for VrmlError {}

impl From<AttributeError> for VrmlError {
    fn from(e: AttributeError) -> Self {
        match e {
            AttributeError::Limit => VrmlError::Limit,
            e => VrmlError::Attribute(e),
        }
    }
}

// ---------------------------------------------------------------------------
// Parsed tree (the JSON produced by the JS visitor)

/// `field.type` of the JS visitor (`null` for an empty MF value is `None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlFieldType {
    Node,
    Use,
    String,
    Number,
    Hex,
    Boolean,
    Null,
}

/// One entry of `field.values`.
#[derive(Clone, Debug, PartialEq)]
pub enum VrmlValue {
    /// A nested node: index into [`VrmlTree::nodes`].
    Node(usize),
    /// `{ USE: name }`
    Use(String),
    /// String literal with every `'` and `"` removed (escapes not decoded).
    String(String),
    /// `parseFloat` of a number literal.
    Number(f64),
    /// Hex literal image, e.g. `0xFF00FF`.
    Hex(String),
    Bool(bool),
    Null,
}

/// `{ name, type, values }` of the JS visitor.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlField {
    pub name: String,
    pub field_type: Option<VrmlFieldType>,
    pub values: Vec<VrmlValue>,
}

/// `{ name, fields, DEF }` of the JS visitor.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlNode {
    pub name: String,
    pub def: Option<String>,
    pub fields: Vec<VrmlField>,
}

/// `{ FROM, TO }` of the JS visitor (never evaluated).
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlRoute {
    pub from: String,
    pub to: String,
}

/// `{ version, nodes, routes }`; nodes are stored in an arena in source
/// (pre-)order and referenced by index.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct VrmlTree {
    pub version: String,
    pub nodes: Vec<VrmlNode>,
    /// Top-level nodes (`tree.nodes` in the JS).
    pub roots: Vec<usize>,
    pub routes: Vec<VrmlRoute>,
}

// ---------------------------------------------------------------------------
// Built records

/// three.js `side` constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlSide {
    Front,
    Back,
    Double,
}

/// Material class the JS instantiates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlMaterialKind {
    MeshBasic,
    MeshPhong,
    Points,
    LineBasic,
}

/// Mirrors the r188 `MeshBasicMaterial` / `MeshPhongMaterial` /
/// `PointsMaterial` / `LineBasicMaterial` properties the loader sets.
/// `emissive`, `specular` and `shininess` are only meaningful for
/// [`VrmlMaterialKind::MeshPhong`].
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlMaterial {
    pub kind: VrmlMaterialKind,
    pub name: String,
    /// Linear working-space color.
    pub color: [f32; 3],
    pub emissive: [f32; 3],
    pub specular: [f32; 3],
    pub shininess: f64,
    pub opacity: f64,
    pub transparent: bool,
    pub side: VrmlSide,
    pub vertex_colors: bool,
    pub map: Option<VrmlTexture>,
    pub fog: bool,
    pub depth_write: bool,
    pub depth_test: bool,
}

impl VrmlMaterial {
    fn base(kind: VrmlMaterialKind, color: [f32; 3]) -> Self {
        Self {
            kind,
            name: String::new(),
            color,
            emissive: [0.0; 3],
            // 0x111111 converted from sRGB
            specular: [geom::srgb_to_linear(17.0 / 255.0) as f32; 3],
            shininess: 30.0,
            opacity: 1.0,
            transparent: false,
            side: VrmlSide::Front,
            vertex_colors: false,
            map: None,
            fog: true,
            depth_write: true,
            depth_test: true,
        }
    }
    /// `new MeshBasicMaterial( { name: Loader.DEFAULT_MATERIAL_NAME, color: 0x000000 } )`
    fn default_unlit() -> Self {
        let mut m = Self::base(VrmlMaterialKind::MeshBasic, [0.0; 3]);
        m.name = "default".into();
        m
    }
}

/// three.js wrapping constants used by the loader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlWrapping {
    Repeat,
    ClampToEdge,
}

/// three.js filter constants (`Texture` vs `DataTexture` defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlFilter {
    Nearest,
    Linear,
    LinearMipmapLinear,
}

/// Image data of a texture.
#[derive(Clone, Debug, PartialEq)]
pub enum VrmlTextureSource {
    /// `textureLoader.load( url )` (ImageTexture). `resolved_url` is the
    /// `path + url` the JS ImageLoader would request.
    Image { url: String, resolved_url: String },
    /// `new DataTexture( data, width, height )` (PixelTexture), RGBA8.
    Data {
        width: f64,
        height: f64,
        data: Vec<u8>,
    },
}

/// Mirrors the r188 `Texture` / `DataTexture` fields the loader sets.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlTexture {
    pub name: String,
    pub source: VrmlTextureSource,
    pub wrap_s: VrmlWrapping,
    pub wrap_t: VrmlWrapping,
    /// `colorSpace = SRGBColorSpace`.
    pub srgb: bool,
    pub center: [f64; 2],
    pub rotation: f64,
    pub repeat: [f64; 2],
    pub offset: [f64; 2],
    pub flip_y: bool,
    pub generate_mipmaps: bool,
    pub mag_filter: VrmlFilter,
    pub min_filter: VrmlFilter,
    /// Internal `__type` (TEXTURE_TYPE 1..4) of a PixelTexture; removed once an
    /// Appearance consumed it (so it is `None` in built materials).
    pub texture_type: Option<u8>,
}

/// `BoxGeometry( width, height, depth )`.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlBoxParams {
    pub width: f64,
    pub height: f64,
    pub depth: f64,
}

/// `ConeGeometry( radius, height, 16, 1, openEnded, Math.PI / 2 ).rotateY( Math.PI / 2 )`.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlConeParams {
    pub radius: f64,
    pub height: f64,
    pub radial_segments: u32,
    pub height_segments: u32,
    pub open_ended: bool,
    pub theta_start: f64,
    pub theta_length: f64,
    pub rotate_y: f64,
}

/// `CylinderGeometry( radius, radius, height, 16, 1, false, Math.PI / 2 ).rotateY( Math.PI / 2 )`.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlCylinderParams {
    pub radius_top: f64,
    pub radius_bottom: f64,
    pub height: f64,
    pub radial_segments: u32,
    pub height_segments: u32,
    pub open_ended: bool,
    pub theta_start: f64,
    pub theta_length: f64,
    pub rotate_y: f64,
}

/// `SphereGeometry( radius, 16, 16, - Math.PI / 2 )`.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlSphereParams {
    pub radius: f64,
    pub width_segments: f64,
    pub height_segments: f64,
    pub phi_start: f64,
    pub phi_length: f64,
    pub theta_start: f64,
    pub theta_length: f64,
}

impl VrmlSphereParams {
    /// Builds the indexed geometry with a port of r188 `SphereGeometry`.
    pub fn to_buffer_geometry(&self) -> Result<BufferGeometryData, VrmlError> {
        let b = geom::sphere_buffers(
            self.radius,
            self.width_segments,
            self.height_segments,
            self.phi_start,
            self.phi_length,
            self.theta_start,
            self.theta_length,
        )?;
        builder::sphere_data(b, None)
    }
}

/// `geometry._type` of the JS builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlPrimitiveType {
    Mesh,
    Line,
    Points,
}

/// Geometry payload.
#[derive(Clone, Debug, PartialEq)]
pub enum VrmlGeometryKind {
    /// A `BufferGeometry` (non-indexed except for Background spheres).
    /// `solid` mirrors `geometry._solid` (`None` when `undefined`).
    Buffer {
        data: BufferGeometryData,
        primitive: Option<VrmlPrimitiveType>,
        solid: Option<bool>,
    },
    Box(VrmlBoxParams),
    Cone(VrmlConeParams),
    Cylinder(VrmlCylinderParams),
    Sphere(VrmlSphereParams),
}

/// Mirrors an r188 `BufferGeometry` built by the loader (`name` is the DEF).
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlGeometry {
    pub name: String,
    pub kind: VrmlGeometryKind,
}

impl VrmlGeometry {
    fn has_position(&self) -> bool {
        match &self.kind {
            VrmlGeometryKind::Buffer { data, .. } => data.has_attribute("position"),
            _ => true,
        }
    }
    fn has_color(&self) -> bool {
        match &self.kind {
            VrmlGeometryKind::Buffer { data, .. } => data.has_attribute("color"),
            _ => false,
        }
    }
    fn primitive(&self) -> Option<VrmlPrimitiveType> {
        match &self.kind {
            VrmlGeometryKind::Buffer { primitive, .. } => *primitive,
            _ => None,
        }
    }
    fn solid(&self) -> Option<bool> {
        match &self.kind {
            VrmlGeometryKind::Buffer { solid, .. } => *solid,
            _ => None,
        }
    }
}

/// Camera class built by `buildCamera`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlCameraKind {
    Perspective,
    Orthographic,
}

/// Mirrors `PerspectiveCamera` / `OrthographicCamera` fields set by `buildCamera`.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlCamera {
    pub kind: VrmlCameraKind,
    /// Degrees; Perspective default 50, Orthographic only when `heightAngle` is given.
    pub fov: Option<f64>,
    pub aspect: Option<f64>,
    pub near: f64,
    pub far: f64,
    /// `[left, right, top, bottom]`; Orthographic default `[-1, 1, 1, -1]`.
    pub frustum: Option<[f64; 4]>,
    /// `camera.userData.focalDistance`.
    pub focal_distance: Option<f64>,
}

/// Object class of a scene-graph entry.
#[derive(Clone, Debug, PartialEq)]
pub enum VrmlObjectKind {
    Group,
    /// Plain `Object3D` (Shape without geometry, `visible = false`).
    Object3D,
    Mesh {
        geometry: Arc<VrmlGeometry>,
        material: VrmlMaterial,
    },
    Points {
        geometry: Arc<VrmlGeometry>,
        material: VrmlMaterial,
    },
    LineSegments {
        geometry: Arc<VrmlGeometry>,
        material: VrmlMaterial,
    },
    Camera(VrmlCamera),
}

/// Mirrors an r188 `Object3D` subclass built by the loader.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlObject {
    pub name: String,
    pub kind: VrmlObjectKind,
    pub position: [f64; 3],
    /// `[x, y, z, w]`
    pub quaternion: [f64; 4],
    pub scale: [f64; 3],
    pub visible: bool,
    pub render_order: f64,
    pub children: Vec<VrmlObject>,
}

impl VrmlObject {
    fn new(kind: VrmlObjectKind) -> Self {
        Self {
            name: String::new(),
            kind,
            position: [0.0; 3],
            quaternion: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            visible: true,
            render_order: 0.0,
            children: Vec::new(),
        }
    }
}

/// `scene.userData.worldInfo` (`{ title, info }`; raw field values).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct VrmlWorldInfo {
    pub title: Option<VrmlValue>,
    pub info: Option<Vec<VrmlValue>>,
}

/// VRML97 `Viewpoint` (record only; the JS ignores this node).
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlViewpoint {
    pub node: usize,
    pub def: Option<String>,
    pub field_of_view: f64,
    pub jump: bool,
    /// Axis-angle `[x, y, z, angle]`.
    pub orientation: [f64; 4],
    pub position: [f64; 3],
    pub description: String,
}

/// VRML97 light nodes (record only; the JS ignores these nodes). Fields not
/// defined for a light type keep the spec default of the closest type.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlLight {
    pub node: usize,
    pub def: Option<String>,
    pub kind: VrmlLightKind,
    pub ambient_intensity: f64,
    /// Raw VRML color (not converted).
    pub color: [f64; 3],
    pub intensity: f64,
    pub on: bool,
    pub direction: [f64; 3],
    pub location: [f64; 3],
    pub attenuation: [f64; 3],
    pub radius: f64,
    pub beam_width: f64,
    pub cut_off_angle: f64,
}

/// Light node type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmlLightKind {
    Directional,
    Point,
    Spot,
}

/// Records of nodes the JS does not build (see module docs).
#[derive(Clone, Debug, PartialEq)]
pub enum VrmlAuxRecord {
    Viewpoint(VrmlViewpoint),
    Light(VrmlLight),
}

/// Result of [`VRMLLoader::parse`]: mirrors the returned `Scene`.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmlScene {
    /// `scene.children` (top-level nodes whose build is an Object3D).
    pub children: Vec<VrmlObject>,
    /// `scene.userData.worldInfo` (last top-level WorldInfo).
    pub world_info: Option<VrmlWorldInfo>,
    /// The parsed tree.
    pub tree: VrmlTree,
    /// Viewpoint / light records (not part of the JS output).
    pub aux_records: Vec<VrmlAuxRecord>,
    /// Node types the JS skips ("node not supported yet"), in first-build order.
    pub unsupported_nodes: Vec<String>,
    /// `console.warn` messages.
    pub warnings: Vec<String>,
}

/// Port of r188 `VRMLLoader` (parse only).
#[derive(Clone, Debug, Default)]
pub struct VRMLLoader {
    resource_path: String,
}

impl VRMLLoader {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Loader.setResourcePath()`: texture base overriding `path` when non-empty.
    pub fn set_resource_path(&mut self, path: &str) -> &mut Self {
        self.resource_path = path.to_string();
        self
    }

    /// Only the lexer/parser stage (`generateVRMLTree`), after the version check.
    pub fn parse_tree(&self, text: &str) -> Result<VrmlTree, VrmlError> {
        if text.len() > MAX_INPUT_BYTES {
            return Err(VrmlError::Limit);
        }
        if !text.contains("#VRML V2.0") {
            return Err(VrmlError::UnsupportedVersion);
        }
        parser::parse_tree(text)
    }

    /// `VRMLLoader.parse( data, path )`: `path` is the URL base used for
    /// texture URLs when no resource path is set.
    pub fn parse(&self, text: &str, path: &str) -> Result<VrmlScene, VrmlError> {
        let tree = self.parse_tree(text)?;
        let base = if self.resource_path.is_empty() {
            path
        } else {
            self.resource_path.as_str()
        };
        let (children, world_info, unsupported_nodes, warnings) =
            builder::build_scene(&tree, base)?;
        let aux_records = builder::aux_records(&tree);
        Ok(VrmlScene {
            children,
            world_info,
            tree,
            aux_records,
            unsupported_nodes,
            warnings,
        })
    }
}
