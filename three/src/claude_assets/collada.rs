//! COLLADA (`.dae`) loader.
//!
//! Reference: Three.js r188 (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391),
//! blob paths `examples/jsm/loaders/ColladaLoader.js`,
//! `examples/jsm/loaders/collada/ColladaParser.js` and
//! `examples/jsm/loaders/collada/ColladaComposer.js`. Source-level
//! translation of `ColladaLoader.parse`, `ColladaParser` and the static part
//! of `ColladaComposer`.
//!
//! `load()`, `FileLoader`, `TextureLoader`/`TGALoader` image fetching, the
//! loading manager and `DOMParser` are replaced: [`ColladaLoader::parse`]
//! takes the document text and the texture base path, XML goes through
//! [`crate::claude_assets::xml`], and textures are kept as resolved path
//! strings plus the texture parameters the composer sets (no image I/O or
//! decoding).
//!
//! Ported (parser, into [`ColladaLibrary`] records):
//! - `parse`: `COLLADA` root, `version`, `parseAsset` (`unit meter`
//!   parseFloat, default 1; `up_axis` textContent, default `Y_UP`),
//!   `prepareNodes` (`three_default_N` ids for `<node>` without `id`), and
//!   every `parseLibrary` call in the JS order.
//! - `parseAnimation` (nested animations, `sources`/`samplers`/`channels`),
//!   `parseAnimationSampler`, `parseAnimationChannel` (SID member and array
//!   syntax), `parseAnimationClip`.
//! - `parseController` (`skin`, `morph` source id), `parseSkin`,
//!   `parseJoints`, `parseVertexWeights`.
//! - `parseImage`, `parseEffect`, `parseEffectProfileCOMMON`,
//!   `parseEffectNewparam`, `parseEffectSurface`, `parseEffectSampler`,
//!   `parseEffectTechnique` (constant/lambert/blinn/phong),
//!   `parseEffectParameters`, `parseEffectParameter` (color/float/texture),
//!   `parseEffectParameterTexture` and its `extra/technique` (repeat/offset
//!   parseFloat, wrapU/wrapV TRUE/FALSE/parseInt, bump), `parseEffectExtra`,
//!   `parseEffectExtraTechnique` (double_sided, bump),
//!   `parseEffectExtraTechniqueBump`.
//! - `parseMaterial`, `parseCamera`/`Optics`/`Technique`/`Parameters`,
//!   `parseLight`/`Technique`/`Parameters` (sRGB color to linear,
//!   `falloff_angle`, `quadratic_attenuation` to distance).
//! - `parseGeometry`, `parseSource` (float_array, Name_array, accessor
//!   stride), `parseGeometryVertices`, `parseGeometryPrimitive` (inputs with
//!   semantic/offset/set, stride, hasUV, vcount, p, `<polygons>` flattening).
//! - `parseLibraryJoint`, `parseKinematicsModel`,
//!   `parseKinematicsTechniqueCommon`, `parseKinematicsJoint`,
//!   `parseKinematicsJointParameter`, `parseKinematicsLink`,
//!   `parseKinematicsAttachment`, `parseKinematicsTransform`,
//!   `parsePhysicsModel`/`RigidBody`/`TechniqueCommon`,
//!   `parseKinematicsScene`, `parseKinematicsBindJointAxis`.
//! - `parseNode` (matrix/translate/rotate/scale stack multiplied in document
//!   order, transforms/transformData/transformOrder, duplicate-id exclusion),
//!   `parseNodeInstance` (bind_material instance_material symbol/target,
//!   skeleton), `parseVisualScene`.
//!
//! Ported (composer, into [`ColladaResult`]):
//! - `compose` library build order (controllers, images, effects, materials,
//!   cameras, lights, geometries, visual scenes), `setupKinematics`,
//!   `parseScene`.
//! - `buildController`/`buildSkin` (4 strongest joints per vertex, bind
//!   matrix, joints with inverse bind matrices, skin sources injected into the
//!   geometry sources).
//! - `buildMaterial` with `getTexture` (sampler/surface/image resolution,
//!   `getTextureLoader` extension switch, wrap/offset/repeat, color space),
//!   the diffuse/specular/bump/ambient/shininess/emission cases,
//!   `colorSpaceToWorking`, transparent/transparency opacity, extra
//!   double_sided and bump. Materials are [`ColladaMaterial`] records.
//! - `buildCamera` (perspective with xfov/aspect fallback, orthographic),
//!   `buildLight` (directional/point/spot/ambient).
//! - `buildGeometry`, `groupPrimitives`, `checkUVCoordinates`,
//!   `buildGeometryType` (groups per primitive, material keys, VERTEX
//!   expansion, skin attributes, #3803 uv fill) and `buildGeometryData`
//!   (quads, triangles, polygons with more than four vertices projected and
//!   triangulated, per-index expansion, sRGB vertex colors to linear).
//! - `buildSkeleton`, `buildBoneHierarchy`, `SkinnedMesh.bind` and
//!   `normalizeSkinWeights` for instance_controller skins.
//! - `buildNode` (child nodes, instance_camera/controller/light/geometry/node,
//!   single-object collapse, Bone for JOINT, matrix + decompose),
//!   `hasPivotTransforms`/`wrapWithTransformHierarchy`,
//!   `resolveMaterialBinding`, `fallbackMaterial`, `buildObjects` (line
//!   material replacement, Mesh/SkinnedMesh/LineSegments/Line),
//!   `buildVisualScene`.
//! - `ColladaLoader.parse`: empty text gives an empty `Scene`, `Z_UP` sets
//!   `scene.rotation` to (-PI/2, 0, 0), `scene.scale` multiplied by the unit.
//! - `setupKinematics` joint map and `getJointValue`/`setJointValue` as
//!   [`ColladaResult::get_joint_value`]/[`ColladaResult::set_joint_value`].
//!
//! Not ported:
//! - Animation building (`buildAnimation`, all `build*Track`,
//!   `aggregateAnimationChannels`, bezier/interpolation helpers,
//!   `buildAnimationClip`, `setupAnimations`, deferred pivot tracks):
//!   there is no `AnimationClip`/`KeyframeTrack` here. The parsed animation
//!   and clip records stay in [`ColladaLibrary::animations`] /
//!   [`ColladaLibrary::clips`]; `scene.animations` is not produced. As a
//!   consequence errors the JS would throw while building tracks are not
//!   raised, and animated nodes are built in scene order rather than first.
//! - The `transformNodes` map used only for pivot animation targeting.
//! - Morph controllers (the JS only warns and keeps the source id).
//! - Texture image loading/decoding (`TextureLoader`, `TGALoader`).
//!   For `.tga` the JS `DataTextureLoader` later resets wrapS/wrapT from the
//!   decoded data when the image arrives; the recorded values are the ones
//!   the composer sets.
//! - Camera projection matrices, light targets/shadows, `uuid`s.
//!
//! Known deviations from JS:
//! - XML errors return [`ColladaError::Xml`] where the JS returns `null`.
//!   JS `TypeError`s on missing data (missing `<asset>`, unknown ids, a
//!   missing `url`/`source` attribute, ...) return
//!   [`ColladaError::Malformed`].
//! - Objects live in an arena ([`ColladaResult::objects`]) with parent and
//!   children indices; `add` reparents like three.js. The scene is the
//!   subtree under [`ColladaResult::scene`]; other visual scenes and
//!   detached builds stay in the arena.
//! - Geometry groups must have finite, non-negative, integral start/count
//!   (JS stores NaN/negative/fractional values); an attribute whose length
//!   is not a multiple of its stride, or whose stride is not a positive
//!   integer, is an error (JS `Float32BufferAttribute` floors the count).
//! - Polygons with more than four vertices use the crate's
//!   `ShapeUtils::triangulate_shape` (f32, rejects repeated points); when it
//!   fails the polygon yields no triangles. A `<vcount>` entry above four
//!   that is larger than the whole `<p>` length is an error (JS reads
//!   `undefined` indices).
//! - Loops the JS would never leave (zero or negative stride, indices beyond
//!   2^53) and output beyond the size caps return [`ColladaError::Limit`].
//!   Node build nesting is capped at 512 and the object arena at 1,000,000.
//! - Joint weight sorting uses a stable merge sort; with NaN weights the
//!   order may differ from V8's TimSort.
//! - Numeric joint names (float_array joint sources) are kept as `None` in
//!   [`ColladaSkinJoint::name`] (they never match a bone name in the JS).
//! - Animations without an `id` get `three_uuid_N` keys instead of a random
//!   UUID. `parseId` drops the first `char`, not the first UTF-16 unit.
//! - The library records are not mutated with `build` results; the skin
//!   sources injected by `buildController` do appear in the geometry's
//!   `sources` as in JS.
use std::collections::HashMap;
use std::fmt;

use crate::claude_assets::xml::XmlError;
use crate::{AttributeError, BufferGeometryData};

mod composer;
mod m4;
mod parser;

/// Column-major 4x4 matrix with JS (f64) precision, as `Matrix4.elements`.
pub type ColladaMatrix = [f64; 16];

/// Errors of [`ColladaLoader::parse`].
#[derive(Clone, Debug, PartialEq)]
pub enum ColladaError {
    /// The document is not well-formed XML (JS: parser returns `null`).
    Xml(XmlError),
    /// Structurally invalid data (JS `TypeError`).
    Malformed(&'static str),
    /// A feature this port does not handle.
    Unsupported(&'static str),
    /// Output size or nesting cap exceeded, or a JS endless loop.
    Limit,
    /// Building a geometry attribute failed.
    Geometry(AttributeError),
}
impl fmt::Display for ColladaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Xml(e) => write!(f, "collada: {e}"),
            Self::Malformed(m) => write!(f, "collada: malformed data: {m}"),
            Self::Unsupported(m) => write!(f, "collada: unsupported: {m}"),
            Self::Limit => write!(f, "collada: size limit exceeded"),
            Self::Geometry(e) => write!(f, "collada: geometry error: {e}"),
        }
    }
}
impl std::error::Error for ColladaError {}
impl From<AttributeError> for ColladaError {
    fn from(e: AttributeError) -> Self {
        Self::Geometry(e)
    }
}
impl From<XmlError> for ColladaError {
    fn from(e: XmlError) -> Self {
        Self::Xml(e)
    }
}

/// A JS plain object used as a dictionary (`Object.create(null)` / `{}`):
/// assignment to an existing key keeps its position, and enumeration lists
/// array-index keys first in ascending order, then the others in insertion
/// order.
#[derive(Clone, Debug, PartialEq)]
pub struct JsMap<V> {
    entries: Vec<(String, V)>,
    index: HashMap<String, usize>,
}
impl<V> Default for JsMap<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty()
        || (key.len() > 1 && key.starts_with('0'))
        || !key.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    key.parse::<u32>().ok().filter(|&n| n != u32::MAX)
}
impl<V> JsMap<V> {
    pub fn new() -> Self {
        Self::default()
    }
    /// `obj[key] = value`.
    pub fn insert(&mut self, key: impl Into<String>, value: V) {
        let key = key.into();
        if let Some(&i) = self.index.get(&key) {
            self.entries[i].1 = value;
        } else {
            self.index.insert(key.clone(), self.entries.len());
            self.entries.push((key, value));
        }
    }
    pub fn get(&self, key: &str) -> Option<&V> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        match self.index.get(key) {
            Some(&i) => Some(&mut self.entries[i].1),
            None => None,
        }
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    fn order(&self) -> Vec<usize> {
        let mut numeric: Vec<(u32, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, (k, _))| array_index(k).map(|n| (n, i)))
            .collect();
        numeric.sort_unstable();
        let mut out: Vec<usize> = numeric.into_iter().map(|(_, i)| i).collect();
        out.extend(
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, (k, _))| array_index(k).is_none())
                .map(|(i, _)| i),
        );
        out
    }
    /// `for (const key in obj)` order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.order()
            .into_iter()
            .map(move |i| (self.entries[i].0.as_str(), &self.entries[i].1))
    }
    /// `Object.keys(obj)`.
    pub fn keys(&self) -> Vec<String> {
        self.iter().map(|(k, _)| k.to_owned()).collect()
    }
    /// `Object.keys(obj)[0]`.
    pub fn first_key(&self) -> Option<String> {
        self.iter().next().map(|(k, _)| k.to_owned())
    }
}

/// `asset` of `ColladaParser.parse` (`parseAsset`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaAsset {
    pub unit: f64,
    pub up_axis: String,
}

/// `array` of `parseSource`: `float_array` numbers or `Name_array` strings.
#[derive(Clone, Debug, PartialEq)]
pub enum ColladaSourceArray {
    Floats(Vec<f64>),
    Names(Vec<String>),
}
/// `parseSource` result `{ array, stride }` (stride is `parseInt`, may be NaN).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaSource {
    pub array: ColladaSourceArray,
    pub stride: f64,
}
impl ColladaSource {
    pub fn len(&self) -> usize {
        match &self.array {
            ColladaSourceArray::Floats(v) => v.len(),
            ColladaSourceArray::Names(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// `Number(array[pos])`, NaN for `undefined`.
    pub(crate) fn num(&self, pos: f64) -> f64 {
        match js_index(pos, self.len()) {
            Some(i) => match &self.array {
                ColladaSourceArray::Floats(v) => v[i],
                ColladaSourceArray::Names(v) => crate::claude_assets::amf::js_to_number(&v[i]),
            },
            None => f64::NAN,
        }
    }
}

/// `library.animations[id]` (`parseAnimation`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaAnimationData {
    pub sources: JsMap<ColladaSource>,
    pub samplers: JsMap<ColladaAnimationSampler>,
    pub channels: JsMap<ColladaAnimationChannel>,
}
/// `parseAnimationSampler` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaAnimationSampler {
    pub inputs: JsMap<String>,
}
/// `parseAnimationChannel` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaAnimationChannel {
    pub id: String,
    pub sid: String,
    pub member: Option<String>,
    pub indices: Option<Vec<f64>>,
    pub array_syntax: bool,
    pub member_syntax: bool,
    pub sampler: String,
}
/// `library.clips[id]` (`parseAnimationClip`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaAnimationClipData {
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub animations: Vec<String>,
}

/// `library.controllers[id]` (`parseController`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaControllerData {
    pub id: Option<String>,
    pub skin: Option<ColladaSkinData>,
    /// A `<morph>` was seen (JS warns "not supported yet").
    pub morph: bool,
}
/// `parseSkin` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaSkinData {
    pub bind_shape_matrix: Option<Vec<f64>>,
    pub sources: JsMap<ColladaSource>,
    pub joints: Option<ColladaSkinJoints>,
    pub vertex_weights: Option<ColladaVertexWeights>,
}
/// `parseJoints` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaSkinJoints {
    pub inputs: JsMap<String>,
}
/// `parseVertexWeights` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaVertexWeights {
    pub inputs: JsMap<ColladaInput>,
    pub vcount: Option<Vec<f64>>,
    pub v: Option<Vec<f64>>,
}
/// `{ id, offset }` input record (offset is `parseInt`, may be NaN).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaInput {
    pub id: String,
    pub offset: f64,
}

/// `library.images[id]` (`parseImage`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaImageData {
    pub init_from: String,
}

/// `library.effects[id]` (`parseEffect`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectData {
    pub profile: Option<ColladaEffectProfile>,
}
/// `parseEffectProfileCOMMON` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectProfile {
    pub surfaces: JsMap<ColladaEffectSurface>,
    pub samplers: JsMap<ColladaEffectSampler>,
    pub technique: Option<ColladaEffectTechnique>,
    pub extra: Option<ColladaEffectExtra>,
}
/// `parseEffectSurface` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectSurface {
    pub init_from: Option<String>,
}
/// `parseEffectSampler` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectSampler {
    pub source: Option<String>,
}
/// `parseEffectTechnique` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectTechnique {
    /// `constant`, `lambert`, `blinn` or `phong`.
    pub type_: Option<String>,
    pub parameters: Option<JsMap<ColladaEffectParameterValue>>,
    pub extra: Option<ColladaEffectExtra>,
}
/// A value of `parseEffectParameters`.
#[derive(Clone, Debug, PartialEq)]
pub enum ColladaEffectParameterValue {
    Parameter(ColladaEffectParameter),
    /// `transparent: { opaque, data }`.
    Transparent {
        opaque: String,
        data: ColladaEffectParameter,
    },
}
/// `parseEffectParameter` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectParameter {
    pub color: Option<Vec<f64>>,
    pub float: Option<f64>,
    pub texture: Option<ColladaEffectTexture>,
}
/// `{ id, extra }` texture reference (`texcoord` only in the extra bump form).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectTexture {
    pub id: Option<String>,
    pub texcoord: Option<String>,
    pub extra: ColladaTextureExtra,
}
/// `parseEffectParameterTexture` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaTextureExtra {
    /// repeatU/repeatV/offsetU/offsetV/wrapU/wrapV.
    pub technique: JsMap<f64>,
    pub bump: Option<ColladaExtraBump>,
}
/// `parseEffectExtra` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectExtra {
    pub technique: Option<ColladaEffectExtraTechnique>,
}
/// `parseEffectExtraTechnique` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaEffectExtraTechnique {
    pub double_sided: Option<f64>,
    pub bump: Option<ColladaExtraBump>,
}
/// `parseEffectExtraTechniqueBump` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaExtraBump {
    pub texture: Option<Box<ColladaEffectTexture>>,
}

/// `library.materials[id]` (`parseMaterial`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaMaterialData {
    pub name: Option<String>,
    pub url: Option<String>,
}

/// `library.cameras[id]` (`parseCamera`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaCameraData {
    pub name: Option<String>,
    pub optics: Option<ColladaCameraOptics>,
}
/// `parseCameraOptics`/`parseCameraTechnique` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaCameraOptics {
    /// `perspective` or `orthographic`.
    pub technique: Option<String>,
    /// xfov/yfov/xmag/ymag/znear/zfar/aspect_ratio.
    pub parameters: Option<JsMap<f64>>,
}

/// `library.lights[id]` (`parseLight`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaLightData {
    /// `directional`, `point`, `spot` or `ambient`.
    pub technique: Option<String>,
    pub parameters: Option<ColladaLightParameters>,
}
/// `parseLightParameters` result (color already converted to linear).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaLightParameters {
    pub color: Option<[f64; 3]>,
    pub falloff_angle: Option<f64>,
    pub distance: Option<f64>,
}

/// `library.geometries[id]` (`parseGeometry`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaGeometryData {
    pub name: Option<String>,
    pub sources: JsMap<ColladaSource>,
    pub vertices: JsMap<String>,
    pub primitives: Vec<ColladaPrimitive>,
}
/// `parseGeometryPrimitive` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaPrimitive {
    /// `polygons`, `lines`, `linestrips`, `polylist` or `triangles`.
    pub type_: String,
    pub material: Option<String>,
    pub count: f64,
    pub inputs: JsMap<ColladaInput>,
    pub stride: f64,
    pub has_uv: bool,
    pub vcount: Option<Vec<f64>>,
    pub p: Option<Vec<f64>>,
}

/// `parseKinematicsJointParameter` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaKinematicsJoint {
    pub sid: Option<String>,
    pub name: String,
    pub axis: [f64; 3],
    pub limits_min: f64,
    pub limits_max: f64,
    /// `prismatic` or `revolute`.
    pub type_: String,
    pub static_: bool,
    pub zero_position: f64,
    pub middle_position: f64,
}
/// `library.kinematicsModels[id]` (`parseKinematicsModel`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaKinematicsModel {
    pub name: String,
    pub joints: JsMap<Option<ColladaKinematicsJoint>>,
    pub links: Vec<ColladaKinematicsLink>,
}
/// `parseKinematicsLink` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaKinematicsLink {
    pub sid: Option<String>,
    pub name: String,
    pub attachments: Vec<ColladaKinematicsAttachment>,
    pub transforms: Vec<ColladaTransform>,
}
/// `parseKinematicsAttachment` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaKinematicsAttachment {
    pub joint: String,
    pub transforms: Vec<ColladaTransform>,
    pub links: Vec<ColladaKinematicsLink>,
}
/// `obj` of a transform record.
#[derive(Clone, Debug, PartialEq)]
pub enum ColladaTransformObject {
    /// `new Matrix4().fromArray(array).transpose()`.
    Matrix(ColladaMatrix),
    /// `new Vector3().fromArray(array)`.
    Vector([f64; 3]),
    /// `parseKinematicsTransform` of another element type leaves `obj` unset.
    None,
}
/// `parseKinematicsTransform` / `buildTransformList` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaTransform {
    /// Only set by `buildTransformList`.
    pub sid: Option<String>,
    pub type_: String,
    pub obj: ColladaTransformObject,
    /// Radians, `rotate` only.
    pub angle: Option<f64>,
}
/// `library.physicsModels[id]` (`parsePhysicsModel`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaPhysicsModel {
    pub name: String,
    pub rigid_bodies: JsMap<ColladaRigidBody>,
}
/// `rigidBodies[name]` (`parsePhysicsTechniqueCommon`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaRigidBody {
    pub inertia: Option<Vec<f64>>,
    pub mass: Option<f64>,
}
/// `library.kinematicsScenes[id]` (`parseKinematicsScene`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaKinematicsScene {
    pub bind_joint_axis: Vec<ColladaBindJointAxis>,
}
/// `parseKinematicsBindJointAxis` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaBindJointAxis {
    pub target: String,
    pub axis: Option<String>,
    pub joint_index: Option<String>,
}

/// `transformData[sid]` of `parseNode` (NaN for missing components).
#[derive(Clone, Debug, PartialEq)]
pub enum ColladaTransformData {
    Matrix { array: Vec<f64> },
    Translate { x: f64, y: f64, z: f64 },
    Rotate { axis: [f64; 3], angle: f64 },
    Scale { x: f64, y: f64, z: f64 },
}
/// `library.nodes[id]` (`parseNode`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaNodeData {
    pub name: String,
    pub type_: Option<String>,
    pub id: String,
    pub sid: Option<String>,
    pub matrix: ColladaMatrix,
    pub nodes: Vec<String>,
    pub instance_cameras: Vec<String>,
    pub instance_controllers: Vec<ColladaNodeInstance>,
    pub instance_lights: Vec<String>,
    pub instance_geometries: Vec<ColladaNodeInstance>,
    pub instance_nodes: Vec<String>,
    pub transforms: JsMap<String>,
    pub transform_data: JsMap<ColladaTransformData>,
    /// SIDs in document order (`null` sids are the string `"null"`).
    pub transform_order: Vec<String>,
}
/// `parseNodeInstance` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaNodeInstance {
    pub id: String,
    /// bind_material `symbol` to material id.
    pub materials: JsMap<String>,
    pub skeletons: Vec<String>,
}
/// `library.visualScenes[id]` (`parseVisualScene`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaVisualSceneData {
    pub name: Option<String>,
    pub children: Vec<ColladaVisualSceneChild>,
}
/// The `id` and `type` of a node data object in `visualScene.children`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaVisualSceneChild {
    pub id: String,
    pub type_: Option<String>,
}

/// `ColladaParser` `library` object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColladaLibrary {
    pub animations: JsMap<ColladaAnimationData>,
    pub clips: JsMap<ColladaAnimationClipData>,
    pub controllers: JsMap<ColladaControllerData>,
    pub images: JsMap<ColladaImageData>,
    pub effects: JsMap<ColladaEffectData>,
    pub materials: JsMap<ColladaMaterialData>,
    pub cameras: JsMap<ColladaCameraData>,
    pub lights: JsMap<ColladaLightData>,
    pub geometries: JsMap<ColladaGeometryData>,
    pub nodes: JsMap<ColladaNodeData>,
    pub visual_scenes: JsMap<ColladaVisualSceneData>,
    pub kinematics_models: JsMap<ColladaKinematicsModel>,
    pub physics_models: JsMap<ColladaPhysicsModel>,
    pub kinematics_scenes: JsMap<ColladaKinematicsScene>,
    pub joints: JsMap<Option<ColladaKinematicsJoint>>,
}

/// One `BufferGeometry` of `buildGeometryType` (`build[type]`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaGeometry {
    pub data: BufferGeometryData,
    /// `primitives[0].type`.
    pub primitive_type: String,
    pub material_keys: Vec<String>,
}

/// Material class the composer instantiates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaMaterialKind {
    MeshPhong,
    MeshLambert,
    MeshBasic,
    LineBasic,
}
/// `FrontSide` / `DoubleSide`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaSide {
    Front,
    Double,
}
/// `RepeatWrapping` / `ClampToEdgeWrapping`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaWrapping {
    Repeat,
    ClampToEdge,
}
/// Texture `colorSpace`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaColorSpace {
    NoColorSpace,
    Srgb,
}
/// Loader `getTextureLoader` picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaTextureLoaderKind {
    /// `TextureLoader`.
    Texture,
    /// `TGALoader`.
    Tga,
}
/// A `Texture` returned by `getTexture` (`loader.load(image)`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaTexture {
    /// The image `init_from` string.
    pub image: String,
    /// `resourcePath || path` prefixed to `image`, as the loader's `setPath` does.
    pub url: String,
    pub loader: ColladaTextureLoaderKind,
    pub wrap_s: ColladaWrapping,
    pub wrap_t: ColladaWrapping,
    pub offset: [f64; 2],
    pub repeat: [f64; 2],
    pub color_space: ColladaColorSpace,
}
/// A material built by `buildMaterial`, a `LineBasicMaterial` of
/// `buildObjects`, the default `MeshPhongMaterial`/`LineBasicMaterial` for
/// primitives without materials, or `fallbackMaterial`. Fields that the
/// class does not have are `None` (`specular`, `shininess`, `emissive`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaMaterial {
    pub kind: ColladaMaterialKind,
    pub name: String,
    /// Linear working color space.
    pub color: [f64; 3],
    pub specular: Option<[f64; 3]>,
    pub shininess: Option<f64>,
    pub emissive: Option<[f64; 3]>,
    pub opacity: f64,
    pub transparent: bool,
    pub side: ColladaSide,
    pub map: Option<ColladaTexture>,
    pub specular_map: Option<ColladaTexture>,
    pub normal_map: Option<ColladaTexture>,
    pub light_map: Option<ColladaTexture>,
    pub emissive_map: Option<ColladaTexture>,
    pub normal_scale: [f64; 2],
}

/// Light class of `buildLight`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaLightKind {
    Directional,
    Point,
    Spot,
    Ambient,
}
/// A cloned light (`getLight(id).clone()`); only the properties the class
/// copies survive the clone.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaLight {
    pub kind: ColladaLightKind,
    pub color: [f64; 3],
    pub intensity: f64,
    /// Point and spot lights.
    pub distance: Option<f64>,
    /// Point and spot lights.
    pub decay: Option<f64>,
    /// Spot lights (radians).
    pub angle: Option<f64>,
    /// Spot lights.
    pub penumbra: Option<f64>,
}

/// `Skeleton( bones, boneInverses )` of `buildSkeleton`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaSkeleton {
    /// Indices into [`ColladaResult::objects`].
    pub bones: Vec<usize>,
    pub bone_inverses: Vec<ColladaMatrix>,
}

/// The three.js class of an arena object and its class-specific fields.
#[derive(Clone, Debug, PartialEq)]
pub enum ColladaObjectKind {
    /// `new Scene()` (empty text only).
    Scene,
    Group,
    Bone,
    Mesh {
        geometry: usize,
        materials: Vec<usize>,
    },
    SkinnedMesh {
        geometry: usize,
        materials: Vec<usize>,
        skeleton: Option<usize>,
        bind_matrix: ColladaMatrix,
        bind_matrix_inverse: ColladaMatrix,
    },
    LineSegments {
        geometry: usize,
        materials: Vec<usize>,
    },
    Line {
        geometry: usize,
        materials: Vec<usize>,
    },
    PerspectiveCamera {
        fov: f64,
        aspect: f64,
        near: f64,
        far: f64,
    },
    OrthographicCamera {
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
        near: f64,
        far: f64,
    },
    Light(ColladaLight),
}
/// An `Object3D` in the arena. `materials` with one entry is a single
/// material, more is a material array (as `buildObjects`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaObject {
    pub name: Option<String>,
    pub kind: ColladaObjectKind,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub position: [f64; 3],
    /// x, y, z, w.
    pub quaternion: [f64; 4],
    /// Euler XYZ, radians.
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    /// `object.matrix` as the loader leaves it (the root scene's matrix is not
    /// updated after the Z_UP rotation / unit scale, as in JS).
    pub matrix: ColladaMatrix,
    /// `userData.rotationAxis` of pivot transform groups.
    pub rotation_axis: Option<[f64; 3]>,
}

/// A controller skin joint (`build.joints` of `buildSkin`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaSkinJoint {
    pub name: Option<String>,
    pub bone_inverse: ColladaMatrix,
}

/// `jointMap[jointIndex]` of `setupKinematics`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaJointBinding {
    /// Index into [`ColladaResult::objects`].
    pub object: usize,
    pub transforms: Vec<ColladaTransform>,
    pub joint: ColladaKinematicsJoint,
    pub position: f64,
}
/// `kinematics` of `ColladaComposer.compose` when a kinematics model and
/// scene exist (JS otherwise returns `{}`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaKinematics {
    pub joints: JsMap<Option<ColladaKinematicsJoint>>,
    pub joint_map: JsMap<ColladaJointBinding>,
}
/// Result of [`ColladaResult::set_joint_value`] (the JS warns otherwise).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColladaJointSet {
    Applied,
    OutsideLimits,
    Static,
    Missing,
}

/// `ColladaLoader.parse` result `{ kinematics, library, scene }`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColladaResult {
    /// Index of the returned scene object in [`Self::objects`].
    pub scene: usize,
    pub objects: Vec<ColladaObject>,
    pub geometries: Vec<ColladaGeometry>,
    pub materials: Vec<ColladaMaterial>,
    pub skeletons: Vec<ColladaSkeleton>,
    /// `None` for `{}` (no kinematics) and for empty text.
    pub kinematics: Option<ColladaKinematics>,
    /// `None` for empty text (`{ scene: new Scene() }`).
    pub library: Option<ColladaLibrary>,
    pub asset: Option<ColladaAsset>,
    /// `COLLADA` `version` attribute.
    pub version: Option<String>,
}
impl ColladaResult {
    /// `kinematics.getJointValue( jointIndex )`.
    pub fn get_joint_value(&self, joint_index: &str) -> Option<f64> {
        self.kinematics
            .as_ref()?
            .joint_map
            .get(joint_index)
            .map(|j| j.position)
    }
    /// `kinematics.setJointValue( jointIndex, value )`.
    pub fn set_joint_value(&mut self, joint_index: &str, value: f64) -> ColladaJointSet {
        let Some(k) = self.kinematics.as_mut() else {
            return ColladaJointSet::Missing;
        };
        let Some(binding) = k.joint_map.get_mut(joint_index) else {
            return ColladaJointSet::Missing;
        };
        let joint = &binding.joint;
        if value > joint.limits_max || value < joint.limits_min {
            return ColladaJointSet::OutsideLimits;
        }
        if joint.static_ {
            return ColladaJointSet::Static;
        }
        let axis = joint.axis;
        let mut matrix = m4::IDENTITY;
        for t in &binding.transforms {
            if t.sid
                .as_deref()
                .is_some_and(|s| !s.is_empty() && s.contains(joint_index))
            {
                match joint.type_.as_str() {
                    "revolute" => {
                        matrix = m4::multiply(
                            &matrix,
                            &m4::make_rotation_axis(axis, m4::deg_to_rad(value)),
                        )
                    }
                    "prismatic" => {
                        matrix = m4::multiply(
                            &matrix,
                            &m4::make_translation(
                                axis[0] * value,
                                axis[1] * value,
                                axis[2] * value,
                            ),
                        )
                    }
                    _ => {}
                }
            } else {
                match (t.type_.as_str(), &t.obj) {
                    ("matrix", ColladaTransformObject::Matrix(m)) => {
                        matrix = m4::multiply(&matrix, m)
                    }
                    ("translate", ColladaTransformObject::Vector(v)) => {
                        matrix = m4::multiply(&matrix, &m4::make_translation(v[0], v[1], v[2]))
                    }
                    ("scale", ColladaTransformObject::Vector(v)) => matrix = m4::scale(&matrix, *v),
                    ("rotate", ColladaTransformObject::Vector(v)) => {
                        matrix = m4::multiply(
                            &matrix,
                            &m4::make_rotation_axis(*v, t.angle.unwrap_or(f64::NAN)),
                        )
                    }
                    _ => {}
                }
            }
        }
        binding.position = value;
        let object = binding.object;
        if let Some(o) = self.objects.get_mut(object) {
            o.matrix = matrix;
            let (p, q, s) = m4::decompose(&matrix);
            o.position = p;
            o.quaternion = q;
            o.rotation = m4::euler_from_quaternion(q);
            o.scale = s;
        }
        ColladaJointSet::Applied
    }
}

/// r188 `ColladaLoader` (parse only).
#[derive(Clone, Debug, Default)]
pub struct ColladaLoader {
    resource_path: String,
}
impl ColladaLoader {
    pub fn new() -> Self {
        Self::default()
    }
    /// `setResourcePath`: texture base used instead of `path` when non-empty.
    pub fn set_resource_path(&mut self, path: &str) -> &mut Self {
        path.clone_into(&mut self.resource_path);
        self
    }
    /// `parse( text, path )`. `path` is the texture base (JS `extractUrlBase`
    /// of the loaded URL); pass `""` for none.
    pub fn parse(&self, text: &str, path: &str) -> Result<ColladaResult, ColladaError> {
        if text.is_empty() {
            return Ok(ColladaResult {
                scene: 0,
                objects: vec![composer::new_object(None, ColladaObjectKind::Scene)],
                geometries: Vec::new(),
                materials: Vec::new(),
                skeletons: Vec::new(),
                kinematics: None,
                library: None,
                asset: None,
                version: None,
            });
        }
        let parsed = parser::parse(text)?;
        let base = if self.resource_path.is_empty() {
            path
        } else {
            self.resource_path.as_str()
        };
        let mut out = composer::compose(parsed.library, &parsed.collada, base)?;
        let asset = parsed.asset;
        if let Some(scene) = out.objects.get_mut(out.scene) {
            if asset.up_axis == "Z_UP" {
                scene.rotation = [-std::f64::consts::PI / 2.0, 0.0, 0.0];
                scene.quaternion = m4::quaternion_from_euler(scene.rotation);
            }
            for s in &mut scene.scale {
                *s *= asset.unit;
            }
        }
        out.asset = Some(asset);
        out.version = parsed.version;
        Ok(out)
    }
}

// ----------------------------------------------------------------------------
// JS helpers

/// `\s` of JS regular expressions.
pub(crate) fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}
/// `text.trim().split( /\s+/ )` (`[""]` for whitespace-only text).
fn js_split_ws(text: &str) -> Vec<&str> {
    let t = text.trim_matches(js_space);
    if t.is_empty() {
        return vec![""];
    }
    t.split(js_space).filter(|s| !s.is_empty()).collect()
}
/// `parseStrings`.
pub(crate) fn parse_strings(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    js_split_ws(text).into_iter().map(str::to_owned).collect()
}
/// `parseFloats`.
pub(crate) fn parse_floats(text: &str) -> Vec<f64> {
    if text.is_empty() {
        return Vec::new();
    }
    js_split_ws(text).into_iter().map(js_parse_float).collect()
}
/// `parseInts` (`parseInt( s )` without radix).
pub(crate) fn parse_ints(text: &str) -> Vec<f64> {
    if text.is_empty() {
        return Vec::new();
    }
    js_split_ws(text).into_iter().map(js_parse_int).collect()
}
/// JS `parseFloat`.
pub(crate) fn js_parse_float(s: &str) -> f64 {
    crate::claude_assets::amf::js_parse_float(s.trim_start_matches(js_space))
}
/// JS `parseInt( s )` with no radix (a `0x` prefix selects base 16).
pub(crate) fn js_parse_int(s: &str) -> f64 {
    let t = s.trim_start_matches(js_space);
    let body = t.strip_prefix(['-', '+']).unwrap_or(t);
    let radix = if body.starts_with("0x") || body.starts_with("0X") {
        16
    } else {
        10
    };
    crate::claude_assets::amf::js_parse_int(t, radix)
}
/// `parseInt` of an attribute that may be `null` (`parseInt( null )` is NaN).
pub(crate) fn js_parse_int_opt(s: Option<&str>) -> f64 {
    s.map_or(f64::NAN, js_parse_int)
}
/// `parseId( text )` = `text.substring( 1 )`.
pub(crate) fn parse_id(text: &str) -> String {
    let mut c = text.chars();
    c.next();
    c.as_str().to_owned()
}
/// Property key of a `getAttribute` value (`null` becomes `"null"`).
pub(crate) fn key_null(s: Option<&str>) -> String {
    s.unwrap_or("null").to_owned()
}
/// Property key of a possibly `undefined` value.
pub(crate) fn key_undef(s: Option<&str>) -> String {
    s.unwrap_or("undefined").to_owned()
}
/// `array[pos]` index check (integral, in range; `-0` is index 0).
pub(crate) fn js_index(pos: f64, len: usize) -> Option<usize> {
    if pos >= 0.0 && pos < len as f64 && pos.fract() == 0.0 {
        Some(pos as usize)
    } else {
        None
    }
}
/// `array[pos]` as a number, NaN for `undefined`.
pub(crate) fn js_get(a: &[f64], pos: f64) -> f64 {
    js_index(pos, a.len()).map_or(f64::NAN, |i| a[i])
}
/// JS `Math.max( a, b )`.
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
/// JS truthiness of a number.
pub(crate) fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}
/// `ColorManagement` sRGB transfer to linear (`SRGBToLinear`).
pub(crate) fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.0773993808
    } else {
        (c * 0.9478672986 + 0.0521327014).powf(2.4)
    }
}
