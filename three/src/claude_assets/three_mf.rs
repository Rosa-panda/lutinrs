//! 3MF (3D Manufacturing Format) loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/3MFLoader.js`
//! (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391, blob path
//! `examples/jsm/loaders/3MFLoader.js`), class `ThreeMFLoader`.
//! Source-level translation of `ThreeMFLoader.parse` and `addExtension`.
//!
//! Ported (same branches, defaults and output order):
//! - `loadDocument`: unzip (via [`crate::claude_assets::archive::unzip`] in
//!   place of fflate `unzipSync`), the five part-name regexes (package
//!   rels, model rels, root model, sub models, textures), sub models first
//!   and root model last, `parseRelsXml`, per model part the `model` node,
//!   its `xmlns:*` extension map and `parseModelNode`, texture parts kept as
//!   raw bytes with their path; `printTicket` is an always empty map as in
//!   the JS.
//! - `parseMetadataNodes` (the eight valid names), `parseBasematerialsNode`
//!   / `parseBasematerialNode` (implicit 0-based `index`),
//!   `parseTexture2DNode`, `parseTextures2DGroupNode` (`uvs`),
//!   `parseColorGroupNode` (`setStyle(color.substring(0, 7))`, sRGB to
//!   linear, previous color kept on an invalid style like the reused JS
//!   `Color`), `parseImplicitIONode` / `parseImplicitFunctionNode` (data
//!   only, as in the JS), `parseMetallicDisplaypropertiesNode`,
//!   `parseMeshNode` (vertices, `triangleProperties` with `v1..v3`,
//!   optional `p1..p3`/`pid`, `triangles`), `parseBeamLatticeNode`
//!   (namespaced `beamlattice`, `beam`, `ball`, `ballmode`, `ballradius`),
//!   `parseComponentsNode` / `parseComponentNode`, `parseTransform`,
//!   `parseObjectNode`, `parseResourcesNode`, `parseBuildNode`,
//!   `parseModelNode`.
//! - `buildTexture` (texture record with `colorSpace`, `wrapS`/`wrapT`,
//!   `magFilter`/`minFilter`, `generateMipmaps`; image bytes kept raw),
//!   `buildBasematerialsMeshes`, `buildTexturedMesh`,
//!   `buildVertexColorMesh`, `buildDefaultMesh`, `buildLatticeMesh`
//!   (CylinderGeometry/SphereGeometry/mergeGeometries re-implemented
//!   locally), `buildMeshes`, `getResourceType`, `analyzeObject`,
//!   `buildGroup`, `applyExtensions`, `getBuild` caching (materials,
//!   textures and object groups are shared by index, as the JS shares the
//!   cached objects), `buildBasematerial` (MeshStandardMaterial with
//!   roughness/metalness when a `pbmetallicdisplayproperties` entry matches,
//!   otherwise MeshPhongMaterial; `#RRGGBBAA` alpha to `opacity`),
//!   `buildComposite`, `buildObject`, `buildObjects`, `fetch3DModelPart`,
//!   `build`.
//! - `addExtension` as [`ThreeMFLoader::add_extension`] taking a
//!   [`ThreeMfExtension`] trait object (`ns` plus `apply(modelXml, prefix,
//!   meshData)`), applied every time `buildObject` runs for a mesh object.
//!
//! Not ported:
//! - `load()`, `FileLoader`, manager, `TextureLoader`, `Blob` /
//!   `URL.createObjectURL`, image decoding: a texture record keeps the
//!   part's raw bytes ([`ThreeMfTexture::data`]) and content type instead.
//! - `console.warn`/`console.error` output (unsupported resource types are
//!   skipped silently as the JS skips them after logging).
//! - Real three.js `Group`/`Mesh`/materials: plain records
//!   ([`ThreeMfNode`], [`ThreeMfMaterial`], [`ThreeMfTexture`]).
//!
//! Known deviations:
//! - Zip entries come from a sorted map, so part names (and therefore sub
//!   model order and `Object.keys(modelsData)` order) follow sorted name
//!   order, not archive order.
//! - `Object3D.applyMatrix4` decomposes the premultiplied matrix into
//!   position/quaternion/scale (losing shear); here the node keeps the
//!   premultiplied 4x4 matrix ([`ThreeMfGroupNode::matrix`]) as is.
//! - Where the JS throws a TypeError (missing rels file, missing root
//!   model, no `model` element, model without `resources`, unknown object or
//!   build item id, missing `displaycolor`, missing pbmetallic entry, an
//!   object with neither mesh nor components, empty beam lattice merge) this
//!   returns [`ThreeMfError`]. Component reference cycles (a JS stack
//!   overflow) return [`ThreeMfError::Malformed`]; clone blow-up is bounded
//!   ([`ThreeMfError::Limit`]).
//! - Out-of-range vertex/property indices yield NaN attribute values as the
//!   JS `undefined` reads do (no error).
//! - `getAttribute` returning `null` and "not set" are both `None`; map keys
//!   are `Option<String>`.
//! - Namespace handling for the beam lattice extension is resolved from
//!   `xmlns` declarations on the model root and the ancestors on the path to
//!   each element (the shared XML module keeps prefixes verbatim).
//! - `Quaternion.setFromUnitVectors` opposite-vector threshold is taken as
//!   `1e-8` (three.js core source is not in the pinned reference tree;
//!   unverified).
use super::amf::{js_int_to_string, js_parse_float, js_parse_int, js_to_number, js_to_uint32};
use super::archive::{self, ArchiveError};
use super::xml::{self, local_name, XmlElement, XmlError};
use crate::{
    AttributeError, BufferAttribute, BufferGeometryData, Color, ColorSpace, TextureFilter, Wrapping,
};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// `Loader.DEFAULT_MATERIAL_NAME` in r188.
pub const DEFAULT_MATERIAL_NAME: &str = "__DEFAULT";
pub const NS_BEAM_LATTICE: &str =
    "http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02";
pub const NS_BEAM_LATTICE_BALLS: &str =
    "http://schemas.microsoft.com/3dmanufacturing/beamlattice/balls/2020/07";

const MAX_NODES: usize = 1_000_000;
const MAX_DEPTH: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub enum ThreeMfError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    Archive(ArchiveError),
    Xml(XmlError),
    Attribute(AttributeError),
}
impl fmt::Display for ThreeMfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "3MF error: {self:?}")
    }
}
impl std::error::Error for ThreeMfError {}
impl From<ArchiveError> for ThreeMfError {
    fn from(e: ArchiveError) -> Self {
        Self::Archive(e)
    }
}
impl From<XmlError> for ThreeMfError {
    fn from(e: XmlError) -> Self {
        Self::Xml(e)
    }
}
impl From<AttributeError> for ThreeMfError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// JS `Map` keyed by `getAttribute(...)` (a string or `null`), in insertion
/// order; `set` on an existing key replaces the value in place.
pub type ThreeMfMap<V> = Vec<(Option<String>, V)>;

fn map_set<K: PartialEq, V>(map: &mut Vec<(K, V)>, key: K, value: V) {
    if let Some(slot) = map.iter_mut().find(|(k, _)| *k == key) {
        slot.1 = value;
    } else {
        map.push((key, value));
    }
}
fn map_pos<V>(map: &ThreeMfMap<V>, key: Option<&str>) -> Option<usize> {
    map.iter().position(|(k, _)| k.as_deref() == key)
}

// ---------------------------------------------------------------- records

/// `parseRelsXml` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfRelationship {
    pub target: Option<String>,
    pub id: Option<String>,
    pub type_: Option<String>,
}

/// `parseBasematerialNode` result plus its implicit `index`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfBasematerial {
    pub name: Option<String>,
    pub displaycolor: Option<String>,
    pub displaypropertiesid: Option<String>,
    pub index: usize,
}

/// `parseBasematerialsNode` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfBasematerials {
    pub id: Option<String>,
    pub basematerials: Vec<ThreeMfBasematerial>,
}

/// `parseTexture2DNode` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfTexture2d {
    pub id: Option<String>,
    pub path: Option<String>,
    pub contenttype: Option<String>,
    pub tilestyleu: Option<String>,
    pub tilestylev: Option<String>,
    pub filter: Option<String>,
}

/// `parseTextures2DGroupNode` result (`uvs` is the Float32Array).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfTexture2dGroup {
    pub id: Option<String>,
    pub texid: Option<String>,
    pub displaypropertiesid: Option<String>,
    pub uvs: Vec<f32>,
}

/// `parseColorGroupNode` result (`colors` is the linear Float32Array).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfColorGroup {
    pub id: Option<String>,
    pub displaypropertiesid: Option<String>,
    pub colors: Vec<f32>,
}

/// One `pbmetallic` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfPbMetallic {
    pub name: Option<String>,
    pub metallicness: f64,
    pub roughness: f64,
}

/// `parseMetallicDisplaypropertiesNode` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfPbMetallicDisplayProperties {
    pub id: Option<String>,
    pub data: Vec<ThreeMfPbMetallic>,
}

/// `parseImplicitIONode` result: port identifier (JS object key, `"null"`
/// when absent) to its arguments (`type` first, then every attribute).
pub type ThreeMfImplicitPorts = Vec<(String, Vec<(String, String)>)>;

/// One entry of `implicitFunctionData.operations`.
#[derive(Clone, Debug, PartialEq)]
pub enum ThreeMfImplicitOperation {
    /// `inputs` / `outputs` (`i:in` / `i:out`).
    Ports(ThreeMfImplicitPorts),
    /// Any other operator node: `op`, `identifier` and one port map per
    /// child keyed by `nodeName.substring(2)`.
    Node {
        op: String,
        identifier: Option<String>,
        inputs: Vec<(String, ThreeMfImplicitPorts)>,
    },
}

/// `parseImplicitFunctionNode` result (data only in r188 too).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfImplicitFunction {
    pub id: Option<String>,
    pub displayname: Option<String>,
    /// JS object keys in insertion order.
    pub operations: Vec<(String, ThreeMfImplicitOperation)>,
}

/// One `triangleProperties` entry. Values are JS numbers (NaN possible).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfTriangleProperty {
    pub v1: f64,
    pub v2: f64,
    pub v3: f64,
    pub p1: Option<f64>,
    pub p2: Option<f64>,
    pub p3: Option<f64>,
    pub pid: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfBeam {
    pub v1: f64,
    pub v2: f64,
    pub r1: Option<f64>,
    pub r2: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfBall {
    pub vindex: f64,
    pub r: Option<f64>,
}

/// `parseBeamLatticeNode` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfBeamLattice {
    pub radius: f64,
    pub min_length: f64,
    pub cap: String,
    pub ball_mode: String,
    pub ball_radius: f64,
    /// Extra: `clippingmode || clipping` (only warned about in r188).
    pub clipping_mode: Option<String>,
    pub beams: Vec<ThreeMfBeam>,
    pub balls: Vec<ThreeMfBall>,
}

/// `parseMeshNode` result (`meshData`), mutable by extensions.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfMeshData {
    pub vertices: Vec<f32>,
    pub triangle_properties: Vec<ThreeMfTriangleProperty>,
    pub triangles: Vec<u32>,
    pub beamlattice: Option<ThreeMfBeamLattice>,
}

/// `parseComponentNode` result. Matrices are three.js `Matrix4.elements`
/// (column-major JS numbers).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfComponent {
    pub object_id: Option<String>,
    pub transform: Option<[f64; 16]>,
}

/// `parseObjectNode` result. Optional attributes are only set when truthy.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfObjectData {
    pub type_: Option<String>,
    pub id: Option<String>,
    pub pid: Option<String>,
    pub pindex: Option<String>,
    pub thumbnail: Option<String>,
    pub partnumber: Option<String>,
    pub name: Option<String>,
    pub mesh: Option<ThreeMfMeshData>,
    pub components: Option<Vec<ThreeMfComponent>>,
}

/// `parseResourcesNode` result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThreeMfResources {
    pub basematerials: ThreeMfMap<ThreeMfBasematerials>,
    pub texture2d: ThreeMfMap<ThreeMfTexture2d>,
    pub colorgroup: ThreeMfMap<ThreeMfColorGroup>,
    /// Only present when at least one `implicitfunction` exists.
    pub implicitfunction: Option<ThreeMfMap<ThreeMfImplicitFunction>>,
    pub pbmetallicdisplayproperties: ThreeMfMap<ThreeMfPbMetallicDisplayProperties>,
    pub texture2dgroup: ThreeMfMap<ThreeMfTexture2dGroup>,
    pub object: ThreeMfMap<ThreeMfObjectData>,
}

/// `parseBuildNode` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfBuildItem {
    pub object_id: Option<String>,
    pub transform: Option<[f64; 16]>,
}

/// `parseModelNode` result plus `xml` and `extensions`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfModelData {
    pub unit: String,
    pub metadata: Vec<(String, String)>,
    pub resources: Option<ThreeMfResources>,
    pub build: Option<Vec<ThreeMfBuildItem>>,
    /// The `model` element (`modelData.xml`).
    pub xml: XmlElement,
    /// Namespace URI to prefix (`modelData.extensions`), when any.
    pub extensions: Option<Vec<(String, String)>>,
}

/// `loadDocument` result (`data3mf`).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfDocument {
    pub rels: Vec<ThreeMfRelationship>,
    pub model_rels: Option<Vec<ThreeMfRelationship>>,
    /// Part name to model data, sub models first, root model last.
    pub model: Vec<(String, ThreeMfModelData)>,
    /// Always empty, as in r188.
    pub print_ticket: Vec<(String, Vec<u8>)>,
    /// Texture part name (no leading `/`) to raw bytes.
    pub texture: Vec<(String, Vec<u8>)>,
}

/// Mirrors the r188 `Texture` built by `buildTexture` (image not decoded).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfTexture {
    pub path: Option<String>,
    pub content_type: Option<String>,
    /// Raw image bytes (`textureData[texture2d.path]`); `None` when the
    /// model rels did not map the path to a texture part.
    pub data: Option<Vec<u8>>,
    pub color_space: ColorSpace,
    pub wrap_s: Wrapping,
    pub wrap_t: Wrapping,
    pub mag_filter: TextureFilter,
    pub min_filter: TextureFilter,
    pub generate_mipmaps: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreeMfMaterialKind {
    /// `MeshPhongMaterial`.
    Phong,
    /// `MeshStandardMaterial`.
    Standard,
}

/// Mirrors the fields the loader sets on `MeshPhongMaterial` /
/// `MeshStandardMaterial`. `color` is linear. Defaults are the three.js
/// constructor defaults (white, opacity 1; standard roughness 1,
/// metalness 0).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfMaterial {
    pub kind: ThreeMfMaterialKind,
    pub name: String,
    pub color: Color,
    pub opacity: f32,
    pub flat_shading: bool,
    pub vertex_colors: bool,
    /// Standard only.
    pub roughness: Option<f32>,
    /// Standard only.
    pub metalness: Option<f32>,
    /// Index into [`ThreeMfGroup::textures`] (`map`).
    pub map: Option<usize>,
}
impl ThreeMfMaterial {
    fn phong() -> Self {
        Self {
            kind: ThreeMfMaterialKind::Phong,
            name: String::new(),
            color: Color::WHITE,
            opacity: 1.0,
            flat_shading: false,
            vertex_colors: false,
            roughness: None,
            metalness: None,
            map: None,
        }
    }
}

/// Mirrors an r188 `Mesh`; geometry and material are shared by index as in
/// `Object3D.clone()` (which shares them by reference).
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfMeshNode {
    pub name: String,
    pub matrix: [f64; 16],
    pub geometry: usize,
    pub material: usize,
}

/// Mirrors an r188 `Group`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfGroupNode {
    pub name: String,
    pub matrix: [f64; 16],
    pub children: Vec<ThreeMfNode>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThreeMfNode {
    Group(ThreeMfGroupNode),
    Mesh(ThreeMfMeshNode),
}
impl ThreeMfNode {
    fn apply_matrix4(&mut self, m: &[f64; 16]) {
        let own = match self {
            Self::Group(g) => &mut g.matrix,
            Self::Mesh(n) => &mut n.matrix,
        };
        *own = mat4_mul(m, own);
    }
    fn set_name(&mut self, name: &str) {
        match self {
            Self::Group(g) => g.name = name.to_owned(),
            Self::Mesh(n) => n.name = name.to_owned(),
        }
    }
    fn count(&self) -> usize {
        match self {
            Self::Group(g) => 1 + g.children.iter().map(Self::count).sum::<usize>(),
            Self::Mesh(_) => 1,
        }
    }
}

/// Mirrors the returned r188 `Group`, plus the shared resources and the
/// parsed document.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreeMfGroup {
    pub children: Vec<ThreeMfNode>,
    pub geometries: Vec<BufferGeometryData>,
    pub materials: Vec<ThreeMfMaterial>,
    pub textures: Vec<ThreeMfTexture>,
    pub document: ThreeMfDocument,
}

/// `addExtension` object: `{ ns, apply( modelXml, prefix, meshData ) }`.
pub trait ThreeMfExtension {
    fn ns(&self) -> &str;
    fn apply(&self, model_xml: &XmlElement, prefix: &str, mesh_data: &mut ThreeMfMeshData);
}

/// r188 `ThreeMFLoader`. Only `parse` from bytes is provided.
#[derive(Default)]
pub struct ThreeMFLoader {
    /// `availableExtensions`.
    pub available_extensions: Vec<Box<dyn ThreeMfExtension>>,
}
impl fmt::Debug for ThreeMFLoader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ns: Vec<&str> = self.available_extensions.iter().map(|e| e.ns()).collect();
        f.debug_struct("ThreeMFLoader")
            .field("available_extensions", &ns)
            .finish()
    }
}

impl ThreeMFLoader {
    pub fn new() -> Self {
        Self::default()
    }

    /// `addExtension(extension)`.
    pub fn add_extension(&mut self, extension: Box<dyn ThreeMfExtension>) {
        self.available_extensions.push(extension);
    }

    /// `ThreeMFLoader.parse(data)`.
    pub fn parse(&self, data: &[u8]) -> Result<ThreeMfGroup, ThreeMfError> {
        let mut data3mf = load_document(data)?;
        let mut builder = Builder {
            extensions: &self.available_extensions,
            texture_data: Vec::new(),
            geometries: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            nodes: Vec::new(),
            objects: Vec::new(),
            object_cache: HashMap::new(),
            basematerial_cache: HashMap::new(),
            texture_cache: HashMap::new(),
            in_progress: HashSet::new(),
            node_budget: MAX_NODES,
            depth: 0,
        };
        builder.build_objects(&mut data3mf)?;
        let children = builder.build(&data3mf)?;
        Ok(ThreeMfGroup {
            children,
            geometries: builder.geometries,
            materials: builder.materials,
            textures: builder.textures,
            document: data3mf,
        })
    }
}

// ---------------------------------------------------------------- parsing

fn chars_from(s: &str, start: usize) -> String {
    s.chars().skip(start).collect()
}

fn matches_package_rels(file: &str) -> bool {
    // /\_rels\/.rels$/
    let c: Vec<char> = file.chars().collect();
    let n = c.len();
    n >= 11
        && c[n - 4..] == ['r', 'e', 'l', 's']
        && c[n - 5] != '\n'
        && c[n - 11..n - 5] == ['_', 'r', 'e', 'l', 's', '/']
}
fn matches_model_rels(file: &str) -> bool {
    // /3D\/_rels\/.*\.model\.rels$/
    let Some(body) = file.strip_suffix(".model.rels") else {
        return false;
    };
    let mut from = 0;
    while let Some(p) = file[from..].find("3D/_rels/") {
        let start = from + p + "3D/_rels/".len();
        if start <= body.len() && !body[start..].contains('\n') {
            return true;
        }
        from += p + 1;
    }
    false
}
fn matches_root_model(file: &str) -> bool {
    // /^3D\/[^\/]*\.model$/
    file.strip_prefix("3D/")
        .is_some_and(|r| !r.contains('/') && r.ends_with(".model"))
}
fn matches_sub_model(file: &str) -> bool {
    // /^3D\/.*\/[^\/]*\.model$/
    file.strip_prefix("3D/").is_some_and(|r| {
        r.rfind('/')
            .is_some_and(|i| r[i + 1..].ends_with(".model") && !r[..i].contains('\n'))
    })
}
fn matches_texture(file: &str) -> bool {
    // /^3D\/Textures?\/.*/
    file.starts_with("3D/Texture/") || file.starts_with("3D/Textures/")
}

fn load_document(data: &[u8]) -> Result<ThreeMfDocument, ThreeMfError> {
    let zip = archive::unzip(data, archive::MAX_INFLATED)?;
    let mut rels_name = None;
    let mut model_rels_name = None;
    let mut model_part_names: Vec<&str> = Vec::new();
    let mut textures_part_names: Vec<&str> = Vec::new();
    let mut root_model_file = None;
    for file in zip.keys() {
        if matches_package_rels(file) {
            rels_name = Some(file.as_str());
        } else if matches_model_rels(file) {
            model_rels_name = Some(file.as_str());
        } else if matches_root_model(file) {
            root_model_file = Some(file.as_str());
        } else if matches_sub_model(file) {
            model_part_names.push(file);
        } else if matches_texture(file) {
            textures_part_names.push(file);
        }
    }
    let rels_name = rels_name.ok_or(ThreeMfError::Malformed(
        "cannot find relationship file `rels` in 3MF archive",
    ))?;
    let rels = parse_rels_xml(&archive::decode_text(&zip[rels_name]))?;
    let model_rels = match model_rels_name {
        Some(name) => Some(parse_rels_xml(&archive::decode_text(&zip[name]))?),
        None => None,
    };
    // `modelPartNames.push(rootModelFile)`: a missing root model makes the
    // JS read `zip[null]` and fail on the parse error document.
    let root = root_model_file.ok_or(ThreeMfError::Malformed("no root 3D model part"))?;
    model_part_names.push(root);

    let mut model_parts = Vec::new();
    for &model_part in &model_part_names {
        let root_el = xml::parse(&archive::decode_text(&zip[model_part]))?;
        // `xmlData.querySelector('model')`.
        let model_node = if local_name(&root_el.name) == "model" {
            root_el
        } else {
            first_descendant(&root_el, "model")
                .cloned()
                .ok_or(ThreeMfError::Malformed("no 3MF model element"))?
        };
        let mut extensions = Vec::new();
        for (name, value) in &model_node.attributes {
            if let Some(prefix) = name.strip_prefix("xmlns:") {
                if !prefix.is_empty() {
                    map_set(&mut extensions, value.clone(), prefix.to_owned());
                }
            }
        }
        let scope = extend_scope(&[], &model_node);
        let (unit, metadata, resources, build) = parse_model_node(&model_node, &scope)?;
        model_parts.push((
            model_part.to_owned(),
            ThreeMfModelData {
                unit,
                metadata,
                resources,
                build,
                xml: model_node,
                extensions: if extensions.is_empty() {
                    None
                } else {
                    Some(extensions)
                },
            },
        ));
    }
    let texture = textures_part_names
        .iter()
        .map(|&n| (n.to_owned(), zip[n].clone()))
        .collect();
    Ok(ThreeMfDocument {
        rels,
        model_rels,
        model: model_parts,
        print_ticket: Vec::new(),
        texture,
    })
}

fn parse_rels_xml(text: &str) -> Result<Vec<ThreeMfRelationship>, ThreeMfError> {
    let root = xml::parse(text)?;
    let mut nodes = Vec::new();
    if local_name(&root.name) == "Relationship" {
        nodes.push(&root);
    }
    root.descendants_named("Relationship", &mut nodes);
    Ok(nodes
        .into_iter()
        .map(|n| ThreeMfRelationship {
            target: n.attr("Target").map(str::to_owned),
            id: n.attr("Id").map(str::to_owned),
            type_: n.attr("Type").map(str::to_owned),
        })
        .collect())
}

fn first_descendant<'a>(node: &'a XmlElement, name: &str) -> Option<&'a XmlElement> {
    for e in node.elements() {
        if local_name(&e.name) == name {
            return Some(e);
        }
        if let Some(found) = first_descendant(e, name) {
            return Some(found);
        }
    }
    None
}
fn all_descendants<'a>(node: &'a XmlElement, name: &str) -> Vec<&'a XmlElement> {
    let mut out = Vec::new();
    node.descendants_named(name, &mut out);
    out
}
/// `querySelectorAll('outer inner')` relative to `node`, document order.
fn descendants_within<'a>(node: &'a XmlElement, outer: &str, inner: &str) -> Vec<&'a XmlElement> {
    fn walk<'a>(
        n: &'a XmlElement,
        outer: &str,
        inner: &str,
        inside: bool,
        out: &mut Vec<&'a XmlElement>,
    ) {
        for e in n.elements() {
            let ln = local_name(&e.name);
            if inside && ln == inner {
                out.push(e);
            }
            walk(e, outer, inner, inside || ln == outer, out);
        }
    }
    let mut out = Vec::new();
    walk(node, outer, inner, false, &mut out);
    out
}
fn attr_owned(n: &XmlElement, name: &str) -> Option<String> {
    n.attr(name).map(str::to_owned)
}
/// `getAttribute(name)` used in an `if ( value )` truthiness test.
fn attr_truthy(n: &XmlElement, name: &str) -> Option<String> {
    n.attr(name).filter(|v| !v.is_empty()).map(str::to_owned)
}
fn parse_float_attr(n: &XmlElement, name: &str) -> f64 {
    n.attr(name).map_or(f64::NAN, js_parse_float)
}

// Namespace scope: (prefix, uri), "" for the default namespace.
type Scope = Vec<(String, String)>;
fn extend_scope(parent: &[(String, String)], el: &XmlElement) -> Scope {
    let mut s = parent.to_vec();
    for (k, v) in &el.attributes {
        if k == "xmlns" {
            s.push((String::new(), v.clone()));
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            s.push((p.to_owned(), v.clone()));
        }
    }
    s
}
fn lookup_ns<'a>(scope: &'a [(String, String)], prefix: &str) -> Option<&'a str> {
    scope
        .iter()
        .rev()
        .find(|(p, _)| p == prefix)
        .map(|(_, u)| u.as_str())
}
fn element_ns<'a>(scope: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let prefix = name.split_once(':').map_or("", |(p, _)| p);
    lookup_ns(scope, prefix)
}
/// `getElementsByTagNameNS(ns, local)` with the scope of each element.
fn descendants_ns<'a>(
    node: &'a XmlElement,
    scope: &[(String, String)],
    ns: &str,
    local: &str,
    out: &mut Vec<(&'a XmlElement, Scope)>,
) {
    for e in node.elements() {
        let s = extend_scope(scope, e);
        if local_name(&e.name) == local && element_ns(&s, &e.name) == Some(ns) {
            out.push((e, s.clone()));
        }
        descendants_ns(e, &s, ns, local, out);
    }
}
/// `getAttributeNS(ns, local)`.
fn attr_ns<'a>(
    el: &'a XmlElement,
    scope: &[(String, String)],
    ns: &str,
    local: &str,
) -> Option<&'a str> {
    el.attributes
        .iter()
        .find(|(k, _)| {
            k.split_once(':')
                .is_some_and(|(p, l)| p != "xmlns" && l == local && lookup_ns(scope, p) == Some(ns))
        })
        .map(|(_, v)| v.as_str())
}
/// `querySelectorAll(name)` with the scope of each element.
fn descendants_scoped<'a>(
    node: &'a XmlElement,
    scope: &[(String, String)],
    name: &str,
    out: &mut Vec<(&'a XmlElement, Scope)>,
) {
    for e in node.elements() {
        let s = extend_scope(scope, e);
        if local_name(&e.name) == name {
            out.push((e, s.clone()));
        }
        descendants_scoped(e, &s, name, out);
    }
}

fn parse_metadata_nodes(nodes: &[&XmlElement]) -> Vec<(String, String)> {
    const VALID: [&str; 8] = [
        "Title",
        "Designer",
        "Description",
        "Copyright",
        "LicenseTerms",
        "Rating",
        "CreationDate",
        "ModificationDate",
    ];
    let mut out = Vec::new();
    for n in nodes {
        if let Some(name) = n.attr("name") {
            if VALID.contains(&name) {
                map_set(&mut out, name.to_owned(), n.text());
            }
        }
    }
    out
}

fn parse_basematerials_node(node: &XmlElement) -> ThreeMfBasematerials {
    let basematerials = all_descendants(node, "base")
        .into_iter()
        .enumerate()
        .map(|(i, b)| ThreeMfBasematerial {
            name: attr_owned(b, "name"),
            displaycolor: attr_owned(b, "displaycolor"),
            displaypropertiesid: attr_owned(b, "displaypropertiesid"),
            index: i,
        })
        .collect();
    ThreeMfBasematerials {
        id: attr_owned(node, "id"),
        basematerials,
    }
}

fn parse_texture2d_node(node: &XmlElement) -> ThreeMfTexture2d {
    ThreeMfTexture2d {
        id: attr_owned(node, "id"),
        path: attr_owned(node, "path"),
        contenttype: attr_owned(node, "contenttype"),
        tilestyleu: attr_owned(node, "tilestyleu"),
        tilestylev: attr_owned(node, "tilestylev"),
        filter: attr_owned(node, "filter"),
    }
}

fn parse_textures2d_group_node(node: &XmlElement) -> ThreeMfTexture2dGroup {
    let mut uvs = Vec::new();
    for t in all_descendants(node, "tex2coord") {
        uvs.push(parse_float_attr(t, "u") as f32);
        uvs.push(parse_float_attr(t, "v") as f32);
    }
    ThreeMfTexture2dGroup {
        id: attr_owned(node, "id"),
        texid: attr_owned(node, "texid"),
        displaypropertiesid: attr_owned(node, "displaypropertiesid"),
        uvs,
    }
}

fn parse_color_group_node(node: &XmlElement) -> Result<ThreeMfColorGroup, ThreeMfError> {
    let mut colors = Vec::new();
    let mut color_object = Color::WHITE;
    for c in all_descendants(node, "color") {
        let color = c
            .attr("color")
            .ok_or(ThreeMfError::Malformed("color without color attribute"))?;
        let style: String = color.chars().take(7).collect();
        // `Color.setStyle` warns and keeps the previous value on failure.
        if let Ok(parsed) = Color::from_style(&style) {
            color_object = parsed;
        }
        colors.extend([color_object.r, color_object.g, color_object.b]);
    }
    Ok(ThreeMfColorGroup {
        id: attr_owned(node, "id"),
        displaypropertiesid: attr_owned(node, "displaypropertiesid"),
        colors,
    })
}

fn node_name_tail(name: &str) -> String {
    chars_from(name, 2)
}

fn parse_implicit_io_node(node: &XmlElement) -> ThreeMfImplicitPorts {
    let mut ports = Vec::new();
    for p in node.elements() {
        let mut args = vec![("type".to_owned(), node_name_tail(&p.name))];
        for (k, v) in &p.attributes {
            map_set(&mut args, k.clone(), v.clone());
        }
        let key = p.attr("identifier").unwrap_or("null").to_owned();
        map_set(&mut ports, key, args);
    }
    ports
}

fn parse_implicit_function_node(node: &XmlElement) -> ThreeMfImplicitFunction {
    let mut operations = Vec::new();
    for op in node.elements() {
        if op.name == "i:in" || op.name == "i:out" {
            let key = if op.name == "i:in" {
                "inputs"
            } else {
                "outputs"
            };
            map_set(
                &mut operations,
                key.to_owned(),
                ThreeMfImplicitOperation::Ports(parse_implicit_io_node(op)),
            );
        } else {
            let identifier = attr_owned(op, "identifier");
            let mut inputs = Vec::new();
            for i in op.elements() {
                map_set(
                    &mut inputs,
                    node_name_tail(&i.name),
                    parse_implicit_io_node(i),
                );
            }
            let key = identifier.clone().unwrap_or_else(|| "null".to_owned());
            map_set(
                &mut operations,
                key,
                ThreeMfImplicitOperation::Node {
                    op: node_name_tail(&op.name),
                    identifier,
                    inputs,
                },
            );
        }
    }
    ThreeMfImplicitFunction {
        id: attr_owned(node, "id"),
        displayname: attr_owned(node, "displayname"),
        operations,
    }
}

fn parse_metallic_displayproperties_node(node: &XmlElement) -> ThreeMfPbMetallicDisplayProperties {
    let data = all_descendants(node, "pbmetallic")
        .into_iter()
        .map(|m| ThreeMfPbMetallic {
            name: attr_owned(m, "name"),
            metallicness: parse_float_attr(m, "metallicness"),
            roughness: parse_float_attr(m, "roughness"),
        })
        .collect();
    ThreeMfPbMetallicDisplayProperties {
        id: attr_owned(node, "id"),
        data,
    }
}

fn parse_int10(v: Option<&str>) -> f64 {
    v.map_or(f64::NAN, |s| js_parse_int(s, 10))
}

fn parse_mesh_node(node: &XmlElement, scope: &[(String, String)]) -> ThreeMfMeshData {
    let mut vertices = Vec::new();
    for v in descendants_within(node, "vertices", "vertex") {
        vertices.push(parse_float_attr(v, "x") as f32);
        vertices.push(parse_float_attr(v, "y") as f32);
        vertices.push(parse_float_attr(v, "z") as f32);
    }
    let mut triangle_properties = Vec::new();
    let mut triangles = Vec::new();
    for t in descendants_within(node, "triangles", "triangle") {
        let opt = |name: &str| t.attr(name).filter(|s| !s.is_empty());
        let tp = ThreeMfTriangleProperty {
            v1: parse_int10(t.attr("v1")),
            v2: parse_int10(t.attr("v2")),
            v3: parse_int10(t.attr("v3")),
            p1: opt("p1").map(|s| js_parse_int(s, 10)),
            p2: opt("p2").map(|s| js_parse_int(s, 10)),
            p3: opt("p3").map(|s| js_parse_int(s, 10)),
            pid: opt("pid").map(str::to_owned),
        };
        triangles.extend([
            js_to_uint32(tp.v1),
            js_to_uint32(tp.v2),
            js_to_uint32(tp.v3),
        ]);
        triangle_properties.push(tp);
    }
    let mut lattice = Vec::new();
    descendants_ns(node, scope, NS_BEAM_LATTICE, "beamlattice", &mut lattice);
    let beamlattice = lattice
        .first()
        .map(|(el, s)| parse_beam_lattice_node(el, s));
    ThreeMfMeshData {
        vertices,
        triangle_properties,
        triangles,
        beamlattice,
    }
}

fn parse_beam_lattice_node(node: &XmlElement, scope: &[(String, String)]) -> ThreeMfBeamLattice {
    let nonempty = |v: Option<&str>| v.filter(|s| !s.is_empty()).map(str::to_owned);
    let clipping_mode =
        nonempty(node.attr("clippingmode")).or_else(|| attr_owned(node, "clipping"));
    let mut beams = Vec::new();
    let mut found = Vec::new();
    descendants_ns(node, scope, NS_BEAM_LATTICE, "beam", &mut found);
    for (b, _) in &found {
        beams.push(ThreeMfBeam {
            v1: parse_int10(b.attr("v1")),
            v2: parse_int10(b.attr("v2")),
            r1: b.attr("r1").map(js_parse_float),
            r2: b.attr("r2").map(js_parse_float),
        });
    }
    let mut balls = Vec::new();
    let mut found = Vec::new();
    descendants_ns(node, scope, NS_BEAM_LATTICE_BALLS, "ball", &mut found);
    for (b, _) in &found {
        balls.push(ThreeMfBall {
            vindex: parse_int10(b.attr("vindex")),
            r: b.attr("r").map(js_parse_float),
        });
    }
    ThreeMfBeamLattice {
        radius: parse_float_attr(node, "radius"),
        min_length: parse_float_attr(node, "minlength"),
        cap: nonempty(node.attr("cap")).unwrap_or_else(|| "sphere".to_owned()),
        ball_mode: nonempty(attr_ns(node, scope, NS_BEAM_LATTICE_BALLS, "ballmode"))
            .unwrap_or_else(|| "none".to_owned()),
        ball_radius: attr_ns(node, scope, NS_BEAM_LATTICE_BALLS, "ballradius")
            .map_or(f64::NAN, js_parse_float),
        clipping_mode,
        beams,
        balls,
    }
}

fn parse_transform(transform: &str) -> [f64; 16] {
    let t: Vec<f64> = transform.split(' ').map(js_parse_float).collect();
    let g = |i: usize| t.get(i).copied().unwrap_or(f64::NAN);
    // Matrix4.set(t0, t3, t6, t9, t1, t4, t7, t10, t2, t5, t8, t11, 0, 0, 0, 1)
    // stored column-major.
    [
        g(0),
        g(1),
        g(2),
        0.0,
        g(3),
        g(4),
        g(5),
        0.0,
        g(6),
        g(7),
        g(8),
        0.0,
        g(9),
        g(10),
        g(11),
        1.0,
    ]
}

fn parse_components_node(node: &XmlElement) -> Vec<ThreeMfComponent> {
    all_descendants(node, "component")
        .into_iter()
        .map(|c| ThreeMfComponent {
            object_id: attr_owned(c, "objectid"),
            transform: attr_truthy(c, "transform").map(|t| parse_transform(&t)),
        })
        .collect()
}

fn parse_object_node(node: &XmlElement, scope: &[(String, String)]) -> ThreeMfObjectData {
    let mut meshes = Vec::new();
    descendants_scoped(node, scope, "mesh", &mut meshes);
    ThreeMfObjectData {
        type_: attr_owned(node, "type"),
        id: attr_truthy(node, "id"),
        pid: attr_truthy(node, "pid"),
        pindex: attr_truthy(node, "pindex"),
        thumbnail: attr_truthy(node, "thumbnail"),
        partnumber: attr_truthy(node, "partnumber"),
        name: attr_truthy(node, "name"),
        mesh: meshes.first().map(|(m, s)| parse_mesh_node(m, s)),
        components: first_descendant(node, "components").map(parse_components_node),
    }
}

fn parse_resources_node(
    node: &XmlElement,
    scope: &[(String, String)],
) -> Result<ThreeMfResources, ThreeMfError> {
    let mut r = ThreeMfResources::default();
    for n in all_descendants(node, "basematerials") {
        let d = parse_basematerials_node(n);
        map_set(&mut r.basematerials, d.id.clone(), d);
    }
    for n in all_descendants(node, "texture2d") {
        let d = parse_texture2d_node(n);
        map_set(&mut r.texture2d, d.id.clone(), d);
    }
    for n in all_descendants(node, "colorgroup") {
        let d = parse_color_group_node(n)?;
        map_set(&mut r.colorgroup, d.id.clone(), d);
    }
    let implicit = all_descendants(node, "implicitfunction");
    if !implicit.is_empty() {
        let mut map = Vec::new();
        for n in implicit {
            let d = parse_implicit_function_node(n);
            map_set(&mut map, d.id.clone(), d);
        }
        r.implicitfunction = Some(map);
    }
    for n in all_descendants(node, "pbmetallicdisplayproperties") {
        let d = parse_metallic_displayproperties_node(n);
        map_set(&mut r.pbmetallicdisplayproperties, d.id.clone(), d);
    }
    for n in all_descendants(node, "texture2dgroup") {
        let d = parse_textures2d_group_node(n);
        map_set(&mut r.texture2dgroup, d.id.clone(), d);
    }
    let mut objects = Vec::new();
    descendants_scoped(node, scope, "object", &mut objects);
    for (n, s) in objects {
        let d = parse_object_node(n, &s);
        map_set(&mut r.object, d.id.clone(), d);
    }
    Ok(r)
}

fn parse_build_node(node: &XmlElement) -> Vec<ThreeMfBuildItem> {
    all_descendants(node, "item")
        .into_iter()
        .map(|i| ThreeMfBuildItem {
            object_id: attr_owned(i, "objectid"),
            transform: attr_truthy(i, "transform").map(|t| parse_transform(&t)),
        })
        .collect()
}

type ModelParts = (
    String,
    Vec<(String, String)>,
    Option<ThreeMfResources>,
    Option<Vec<ThreeMfBuildItem>>,
);

fn parse_model_node(
    node: &XmlElement,
    scope: &[(String, String)],
) -> Result<ModelParts, ThreeMfError> {
    let unit = attr_truthy(node, "unit").unwrap_or_else(|| "millimeter".to_owned());
    let metadata = parse_metadata_nodes(&all_descendants(node, "metadata"));
    let mut res = Vec::new();
    descendants_scoped(node, scope, "resources", &mut res);
    let resources = match res.first() {
        Some((n, s)) => Some(parse_resources_node(n, s)?),
        None => None,
    };
    let build = first_descendant(node, "build").map(parse_build_node);
    Ok((unit, metadata, resources, build))
}

// ---------------------------------------------------------------- math

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Column-major `a * b` (three.js `multiplyMatrices`).
fn mat4_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut out = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[col * 4 + k]).sum();
        }
    }
    out
}

/// `Matrix3.getNormalMatrix(m)`: inverse transpose of the upper 3x3
/// (all zeros when the determinant is 0, as `Matrix3.invert` does).
fn normal_matrix(m: &[f64; 16]) -> [f64; 9] {
    // column-major 3x3: n11=e0 n21=e1 n31=e2 n12=e4 n22=e5 n32=e6 n13=e8 n23=e9 n33=e10
    let (n11, n21, n31, n12, n22, n32, n13, n23, n33) =
        (m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]);
    let t11 = n33 * n22 - n32 * n23;
    let t12 = n32 * n13 - n33 * n12;
    let t13 = n23 * n12 - n22 * n13;
    let det = n11 * t11 + n21 * t12 + n31 * t13;
    if det == 0.0 {
        return [0.0; 9];
    }
    let d = 1.0 / det;
    // inverse, column-major
    let inv = [
        t11 * d,
        (n31 * n23 - n33 * n21) * d,
        (n32 * n21 - n31 * n22) * d,
        t12 * d,
        (n33 * n11 - n31 * n13) * d,
        (n31 * n12 - n32 * n11) * d,
        t13 * d,
        (n21 * n13 - n23 * n11) * d,
        (n22 * n11 - n21 * n12) * d,
    ];
    // transpose
    [
        inv[0], inv[3], inv[6], inv[1], inv[4], inv[7], inv[2], inv[5], inv[8],
    ]
}

fn normalize3(x: f64, y: f64, z: f64) -> [f64; 3] {
    let l = (x * x + y * y + z * z).sqrt();
    let d = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    [x / d, y / d, z / d]
}

/// Local stand-in for an r188 indexed BufferGeometry with position,
/// normal and uv (CylinderGeometry / SphereGeometry output).
struct PrimGeometry {
    positions: Vec<f32>,
    normals: Vec<f32>,
    uvs: Vec<f32>,
    index: Vec<u32>,
}
impl PrimGeometry {
    /// `BufferGeometry.applyMatrix4(matrix)`.
    fn apply_matrix4(&mut self, m: &[f64; 16]) {
        for p in self.positions.as_chunks_mut::<3>().0 {
            let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            let w = 1.0 / (m[3] * x + m[7] * y + m[11] * z + m[15]);
            p[0] = ((m[0] * x + m[4] * y + m[8] * z + m[12]) * w) as f32;
            p[1] = ((m[1] * x + m[5] * y + m[9] * z + m[13]) * w) as f32;
            p[2] = ((m[2] * x + m[6] * y + m[10] * z + m[14]) * w) as f32;
        }
        let n = normal_matrix(m);
        for v in self.normals.as_chunks_mut::<3>().0 {
            let (x, y, z) = (f64::from(v[0]), f64::from(v[1]), f64::from(v[2]));
            let r = normalize3(
                n[0] * x + n[3] * y + n[6] * z,
                n[1] * x + n[4] * y + n[7] * z,
                n[2] * x + n[5] * y + n[8] * z,
            );
            v[0] = r[0] as f32;
            v[1] = r[1] as f32;
            v[2] = r[2] as f32;
        }
    }
}

/// r188 `CylinderGeometry(radiusTop, radiusBottom, height, radialSegments,
/// heightSegments, openEnded)` with thetaStart 0 and thetaLength 2π.
/// Groups are omitted (dropped by the later `mergeGeometries` call).
fn cylinder_geometry(
    radius_top: f64,
    radius_bottom: f64,
    height: f64,
    radial: u32,
    height_segments: u32,
    open_ended: bool,
) -> PrimGeometry {
    let mut g = PrimGeometry {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        index: Vec::new(),
    };
    let theta_length = std::f64::consts::TAU;
    let half_height = height / 2.0;
    let mut index = 0u32;
    let mut index_array: Vec<Vec<u32>> = Vec::new();
    let slope = (radius_bottom - radius_top) / height;
    for y in 0..=height_segments {
        let mut row = Vec::new();
        let v = f64::from(y) / f64::from(height_segments);
        let radius = v * (radius_bottom - radius_top) + radius_top;
        for x in 0..=radial {
            let u = f64::from(x) / f64::from(radial);
            let theta = u * theta_length;
            let (s, c) = theta.sin_cos();
            g.positions.extend([
                (radius * s) as f32,
                (-v * height + half_height) as f32,
                (radius * c) as f32,
            ]);
            let n = normalize3(s, slope, c);
            g.normals.extend([n[0] as f32, n[1] as f32, n[2] as f32]);
            g.uvs.extend([u as f32, (1.0 - v) as f32]);
            row.push(index);
            index += 1;
        }
        index_array.push(row);
    }
    for x in 0..radial as usize {
        for y in 0..height_segments as usize {
            let a = index_array[y][x];
            let b = index_array[y + 1][x];
            let c = index_array[y + 1][x + 1];
            let d = index_array[y][x + 1];
            if radius_top > 0.0 || y != 0 {
                g.index.extend([a, b, d]);
            }
            if radius_bottom > 0.0 || y != height_segments as usize - 1 {
                g.index.extend([b, c, d]);
            }
        }
    }
    if !open_ended {
        if radius_top > 0.0 {
            cylinder_cap(&mut g, &mut index, true, radius_top, half_height, radial);
        }
        if radius_bottom > 0.0 {
            cylinder_cap(
                &mut g,
                &mut index,
                false,
                radius_bottom,
                half_height,
                radial,
            );
        }
    }
    g
}

fn cylinder_cap(
    g: &mut PrimGeometry,
    index: &mut u32,
    top: bool,
    radius: f64,
    half_height: f64,
    radial: u32,
) {
    let center_index_start = *index;
    let sign = if top { 1.0 } else { -1.0 };
    for _ in 1..=radial {
        g.positions.extend([0.0, (half_height * sign) as f32, 0.0]);
        g.normals.extend([0.0, sign as f32, 0.0]);
        g.uvs.extend([0.5, 0.5]);
        *index += 1;
    }
    let center_index_end = *index;
    for x in 0..=radial {
        let u = f64::from(x) / f64::from(radial);
        let theta = u * std::f64::consts::TAU;
        let (s, c) = theta.sin_cos();
        g.positions.extend([
            (radius * s) as f32,
            (half_height * sign) as f32,
            (radius * c) as f32,
        ]);
        g.normals.extend([0.0, sign as f32, 0.0]);
        g.uvs
            .extend([(c * 0.5 + 0.5) as f32, (s * 0.5 * sign + 0.5) as f32]);
        *index += 1;
    }
    for x in 0..radial {
        let c = center_index_start + x;
        let i = center_index_end + x;
        if top {
            g.index.extend([i, i + 1, c]);
        } else {
            g.index.extend([i + 1, i, c]);
        }
    }
}

/// r188 `SphereGeometry(radius, widthSegments, heightSegments)` with the
/// default full phi/theta ranges.
fn sphere_geometry(radius: f64, width_segments: u32, height_segments: u32) -> PrimGeometry {
    let mut g = PrimGeometry {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        index: Vec::new(),
    };
    let pi = std::f64::consts::PI;
    let (phi_length, theta_length) = (std::f64::consts::TAU, pi);
    let theta_end = theta_length.min(pi);
    let mut index = 0u32;
    let mut grid: Vec<Vec<u32>> = Vec::new();
    for iy in 0..=height_segments {
        let mut row = Vec::new();
        let v = f64::from(iy) / f64::from(height_segments);
        let u_offset = if iy == 0 {
            0.5 / f64::from(width_segments)
        } else if iy == height_segments && theta_end == pi {
            -0.5 / f64::from(width_segments)
        } else {
            0.0
        };
        for ix in 0..=width_segments {
            let u = f64::from(ix) / f64::from(width_segments);
            let x = -radius * (u * phi_length).cos() * (v * theta_length).sin();
            let y = radius * (v * theta_length).cos();
            let z = radius * (u * phi_length).sin() * (v * theta_length).sin();
            g.positions.extend([x as f32, y as f32, z as f32]);
            // normal.copy(vertex).normalize() on the double-precision vertex
            let n = normalize3(x, y, z);
            g.normals.extend([n[0] as f32, n[1] as f32, n[2] as f32]);
            g.uvs.extend([(u + u_offset) as f32, (1.0 - v) as f32]);
            row.push(index);
            index += 1;
        }
        grid.push(row);
    }
    for iy in 0..height_segments as usize {
        for ix in 0..width_segments as usize {
            let a = grid[iy][ix + 1];
            let b = grid[iy][ix];
            let c = grid[iy + 1][ix];
            let d = grid[iy + 1][ix + 1];
            if iy != 0 {
                g.index.extend([a, b, d]);
            }
            if iy != height_segments as usize - 1 || theta_end < pi {
                g.index.extend([b, c, d]);
            }
        }
    }
    g
}

/// `vertices[i]` with JS `undefined` (NaN) for out-of-range reads.
fn at_f32(array: &[f32], index: f64) -> f32 {
    if index.is_finite() && index >= 0.0 && index.fract() == 0.0 && index < array.len() as f64 {
        array[index as usize]
    } else {
        f32::NAN
    }
}

/// JS `a || 0` on a `Map.get` result.
fn or_zero(v: Option<f64>) -> f64 {
    match v {
        Some(x) if !x.is_nan() && x != 0.0 => x,
        _ => 0.0,
    }
}
/// JS `Math.max(a, b)`.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
/// SameValueZero for `Map` number keys.
fn same_value_zero(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}
fn radii_set(map: &mut Vec<(f64, f64)>, key: f64, value: f64) {
    if let Some(slot) = map.iter_mut().find(|(k, _)| same_value_zero(*k, key)) {
        slot.1 = value;
    } else {
        map.push((key, value));
    }
}
fn radii_get(map: &[(f64, f64)], key: f64) -> Option<f64> {
    map.iter()
        .find(|(k, _)| same_value_zero(*k, key))
        .map(|(_, v)| *v)
}

/// `Quaternion.setFromUnitVectors(vFrom, vTo)` followed by
/// `Matrix4.makeRotationFromQuaternion`.
fn rotation_from_unit_vectors(from: [f64; 3], to: [f64; 3]) -> [f64; 16] {
    let mut r = from[0] * to[0] + from[1] * to[1] + from[2] * to[2] + 1.0;
    let (mut x, mut y, mut z);
    if r < 1e-8 {
        r = 0.0;
        if from[0].abs() > from[2].abs() {
            x = -from[1];
            y = from[0];
            z = 0.0;
        } else {
            x = 0.0;
            y = -from[2];
            z = from[1];
        }
    } else {
        x = from[1] * to[2] - from[2] * to[1];
        y = from[2] * to[0] - from[0] * to[2];
        z = from[0] * to[1] - from[1] * to[0];
    }
    let mut w = r;
    // Quaternion.normalize
    let l = (x * x + y * y + z * z + w * w).sqrt();
    if l == 0.0 {
        x = 0.0;
        y = 0.0;
        z = 0.0;
        w = 1.0;
    } else {
        let il = 1.0 / l;
        x *= il;
        y *= il;
        z *= il;
        w *= il;
    }
    // Matrix4.compose(zero, q, one)
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [
        1.0 - (yy + zz),
        xy + wz,
        xz - wy,
        0.0,
        xy - wz,
        1.0 - (xx + zz),
        yz + wx,
        0.0,
        xz + wy,
        yz - wx,
        1.0 - (xx + yy),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

/// r188 `BufferGeometryUtils.mergeGeometries(geometries)` for same-layout
/// indexed position/normal/uv geometries, without groups.
fn merge_prims(geometries: &[PrimGeometry]) -> Result<BufferGeometryData, ThreeMfError> {
    if geometries.is_empty() {
        return Err(ThreeMfError::Malformed("empty beam lattice"));
    }
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut index = Vec::new();
    let mut offset = 0u32;
    for g in geometries {
        index.extend(g.index.iter().map(|&i| i + offset));
        let count = u32::try_from(g.positions.len() / 3).map_err(|_| ThreeMfError::Limit)?;
        offset = offset.checked_add(count).ok_or(ThreeMfError::Limit)?;
        positions.extend_from_slice(&g.positions);
        normals.extend_from_slice(&g.normals);
        uvs.extend_from_slice(&g.uvs);
    }
    let mut out = BufferGeometryData::new();
    out.set_index(Some(index))?;
    out.set_attribute("position", BufferAttribute::new(positions, 3, false)?)?;
    out.set_attribute("normal", BufferAttribute::new(normals, 3, false)?)?;
    out.set_attribute("uv", BufferAttribute::new(uvs, 2, false)?)?;
    Ok(out)
}

// ---------------------------------------------------------------- build

struct Builder<'a> {
    extensions: &'a [Box<dyn ThreeMfExtension>],
    /// `textureData`: rel target (with leading `/`) to bytes.
    texture_data: Vec<(String, Vec<u8>)>,
    geometries: Vec<BufferGeometryData>,
    materials: Vec<ThreeMfMaterial>,
    textures: Vec<ThreeMfTexture>,
    /// Arena of built object groups (`data.build` results).
    nodes: Vec<ThreeMfNode>,
    /// JS `objects` map: object id to arena index.
    objects: Vec<(Option<String>, usize)>,
    /// `getBuild` cache on meshData / compositeData: (model, object slot).
    object_cache: HashMap<(usize, usize), usize>,
    /// `getBuild` cache on basematerialData: (model, basematerials slot, index).
    basematerial_cache: HashMap<(usize, usize, usize), usize>,
    /// `getBuild` cache on texture2dgroup: (model, group slot).
    texture_cache: HashMap<(usize, usize), Option<usize>>,
    in_progress: HashSet<(usize, usize)>,
    node_budget: usize,
    depth: usize,
}

fn resources(model: &ThreeMfModelData) -> Result<&ThreeMfResources, ThreeMfError> {
    model
        .resources
        .as_ref()
        .ok_or(ThreeMfError::Malformed("model without resources"))
}

fn push_vertex(out: &mut Vec<f32>, vertices: &[f32], v: f64) {
    out.push(at_f32(vertices, v * 3.0));
    out.push(at_f32(vertices, v * 3.0 + 1.0));
    out.push(at_f32(vertices, v * 3.0 + 2.0));
}

/// `String(value)` key for `buildBasematerialsMeshes` and JS array index.
fn js_array_index(key: &str) -> Option<usize> {
    let n: u32 = key.parse().ok()?;
    (n.to_string() == key && n != u32::MAX).then_some(n as usize)
}

impl Builder<'_> {
    fn object_index(&self, id: Option<&str>) -> Option<usize> {
        self.objects
            .iter()
            .find(|(k, _)| k.as_deref() == id)
            .map(|(_, v)| *v)
    }

    fn take_budget(&mut self, n: usize) -> Result<(), ThreeMfError> {
        self.node_budget = self.node_budget.checked_sub(n).ok_or(ThreeMfError::Limit)?;
        Ok(())
    }

    fn push_geometry(&mut self, g: BufferGeometryData) -> usize {
        self.geometries.push(g);
        self.geometries.len() - 1
    }
    fn push_material(&mut self, m: ThreeMfMaterial) -> usize {
        self.materials.push(m);
        self.materials.len() - 1
    }
    fn mesh_node(
        &mut self,
        geometry: BufferGeometryData,
        material: usize,
    ) -> Result<ThreeMfNode, ThreeMfError> {
        self.take_budget(1)?;
        let geometry = self.push_geometry(geometry);
        Ok(ThreeMfNode::Mesh(ThreeMfMeshNode {
            name: String::new(),
            matrix: IDENTITY,
            geometry,
            material,
        }))
    }

    /// `buildObjects(data3mf)`.
    fn build_objects(&mut self, doc: &mut ThreeMfDocument) -> Result<(), ThreeMfError> {
        if let Some(model_rels) = &doc.model_rels {
            for rel in model_rels {
                let target = rel
                    .target
                    .as_deref()
                    .ok_or(ThreeMfError::Malformed("relationship without Target"))?;
                let key = chars_from(target, 1);
                if let Some((_, bytes)) = doc.texture.iter().find(|(k, _)| *k == key) {
                    map_set(&mut self.texture_data, target.to_owned(), bytes.clone());
                }
            }
        }
        for m in 0..doc.model.len() {
            let ids: Vec<Option<String>> = resources(&doc.model[m].1)?
                .object
                .iter()
                .map(|(k, _)| k.clone())
                .collect();
            for id in ids {
                self.build_object(id.as_deref(), &mut doc.model, m)?;
            }
        }
        Ok(())
    }

    /// `buildObject(objectId, objects, modelData, textureData)`.
    fn build_object(
        &mut self,
        object_id: Option<&str>,
        models: &mut [(String, ThreeMfModelData)],
        m: usize,
    ) -> Result<(), ThreeMfError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(ThreeMfError::Limit);
        }
        let result = self.build_object_inner(object_id, models, m);
        self.depth -= 1;
        result
    }

    fn build_object_inner(
        &mut self,
        object_id: Option<&str>,
        models: &mut [(String, ThreeMfModelData)],
        m: usize,
    ) -> Result<(), ThreeMfError> {
        let slot = map_pos(&resources(&models[m].1)?.object, object_id)
            .ok_or(ThreeMfError::Malformed("unknown object id"))?;
        let has_mesh = resources(&models[m].1)?.object[slot].1.mesh.is_some();
        let idx = if has_mesh {
            // applyExtensions(extensions, meshData, modelXml)
            {
                let model = &mut models[m].1;
                if let Some(exts) = &model.extensions {
                    let mut available: Vec<(&dyn ThreeMfExtension, &str)> = Vec::new();
                    for (ns, prefix) in exts {
                        for e in self.extensions {
                            if e.ns() == ns {
                                available.push((e.as_ref(), prefix.as_str()));
                            }
                        }
                    }
                    if let Some(mesh) = model
                        .resources
                        .as_mut()
                        .and_then(|r| r.object[slot].1.mesh.as_mut())
                    {
                        for (e, prefix) in available {
                            e.apply(&model.xml, prefix, mesh);
                        }
                    }
                }
            }
            match self.object_cache.get(&(m, slot)) {
                Some(&i) => i,
                None => {
                    let group = self.build_group(&models[m].1, m, slot)?;
                    self.nodes.push(group);
                    let i = self.nodes.len() - 1;
                    self.object_cache.insert((m, slot), i);
                    i
                }
            }
        } else {
            match self.object_cache.get(&(m, slot)) {
                Some(&i) => i,
                None => {
                    let components = resources(&models[m].1)?.object[slot]
                        .1
                        .components
                        .clone()
                        .ok_or(ThreeMfError::Malformed("object without mesh or components"))?;
                    if !self.in_progress.insert((m, slot)) {
                        return Err(ThreeMfError::Malformed("cyclic component reference"));
                    }
                    let group = self.build_composite(&components, models, m);
                    self.in_progress.remove(&(m, slot));
                    self.nodes.push(group?);
                    let i = self.nodes.len() - 1;
                    self.object_cache.insert((m, slot), i);
                    i
                }
            }
        };
        let object = &resources(&models[m].1)?.object[slot].1;
        let (id, name) = (object.id.clone(), object.name.clone());
        map_set(&mut self.objects, id, idx);
        if let Some(name) = name {
            self.nodes[idx].set_name(&name);
        }
        Ok(())
    }

    /// `buildComposite(compositeData, objects, modelData, textureData)`.
    fn build_composite(
        &mut self,
        components: &[ThreeMfComponent],
        models: &mut [(String, ThreeMfModelData)],
        m: usize,
    ) -> Result<ThreeMfNode, ThreeMfError> {
        let mut composite = ThreeMfGroupNode {
            name: String::new(),
            matrix: IDENTITY,
            children: Vec::new(),
        };
        self.take_budget(1)?;
        for component in components {
            let id = component.object_id.as_deref();
            let mut build = self.object_index(id);
            if build.is_none() {
                self.build_object(id, models, m)?;
                build = self.object_index(id);
            }
            let build = build.ok_or(ThreeMfError::Malformed("unknown component object"))?;
            self.take_budget(self.nodes[build].count())?;
            let mut object3d = self.nodes[build].clone();
            if let Some(t) = &component.transform {
                object3d.apply_matrix4(t);
            }
            composite.children.push(object3d);
        }
        Ok(ThreeMfNode::Group(composite))
    }

    /// `buildGroup(meshData, objects, modelData, textureData, objectData)`.
    fn build_group(
        &mut self,
        model: &ThreeMfModelData,
        m: usize,
        slot: usize,
    ) -> Result<ThreeMfNode, ThreeMfError> {
        let object = &resources(model)?.object[slot].1;
        let mesh = object
            .mesh
            .as_ref()
            .ok_or(ThreeMfError::Malformed("object without mesh"))?;
        self.take_budget(1)?;
        let resource_map = analyze_object(mesh, object);
        let mut meshes = self.build_meshes(&resource_map, mesh, model, m, object)?;
        if mesh.beamlattice.is_some() {
            let mut lattice = self.build_lattice_mesh(mesh)?;
            if let Some(name) = &object.name {
                lattice.set_name(name);
            }
            meshes.push(lattice);
        }
        Ok(ThreeMfNode::Group(ThreeMfGroupNode {
            name: String::new(),
            matrix: IDENTITY,
            children: meshes,
        }))
    }

    /// `buildMeshes(resourceMap, meshData, objects, modelData, textureData, objectData)`.
    fn build_meshes(
        &mut self,
        resource_map: &[(String, Vec<&ThreeMfTriangleProperty>)],
        mesh: &ThreeMfMeshData,
        model: &ThreeMfModelData,
        m: usize,
        object: &ThreeMfObjectData,
    ) -> Result<Vec<ThreeMfNode>, ThreeMfError> {
        let res = resources(model)?;
        let mut meshes = Vec::new();
        for (resource_id, tps) in resource_map {
            let rid = Some(resource_id.as_str());
            // getResourceType
            if let Some(s) = map_pos(&res.texture2dgroup, rid) {
                meshes.push(self.build_textured_mesh(res, m, s, tps, mesh)?);
            } else if let Some(s) = map_pos(&res.basematerials, rid) {
                meshes.extend(self.build_basematerials_meshes(res, m, s, tps, mesh, object)?);
            } else if let Some(s) = map_pos(&res.colorgroup, rid) {
                meshes.push(self.build_vertex_color_mesh(
                    &res.colorgroup[s].1,
                    tps,
                    mesh,
                    object,
                )?);
            } else if resource_id == "default" {
                meshes.push(self.build_default_mesh(mesh)?);
            }
            // else: 'Unsupported resource type.' (logged and skipped)
        }
        if let Some(name) = &object.name {
            for mesh in &mut meshes {
                mesh.set_name(name);
            }
        }
        Ok(meshes)
    }

    /// `buildBasematerialsMeshes(...)`.
    fn build_basematerials_meshes(
        &mut self,
        res: &ThreeMfResources,
        m: usize,
        slot: usize,
        tps: &[&ThreeMfTriangleProperty],
        mesh: &ThreeMfMeshData,
        object: &ThreeMfObjectData,
    ) -> Result<Vec<ThreeMfNode>, ThreeMfError> {
        let basematerials = &res.basematerials[slot].1;
        let mut material_map: Vec<(String, Vec<&ThreeMfTriangleProperty>)> = Vec::new();
        for &tp in tps {
            let key = match tp.p1 {
                Some(p1) => js_int_to_string(p1),
                None => object
                    .pindex
                    .clone()
                    .unwrap_or_else(|| "undefined".to_owned()),
            };
            match material_map.iter_mut().find(|(k, _)| *k == key) {
                Some(entry) => entry.1.push(tp),
                None => material_map.push((key, vec![tp])),
            }
        }
        let mut meshes = Vec::new();
        for (material_index, props) in &material_map {
            let bi = js_array_index(material_index)
                .filter(|&i| i < basematerials.basematerials.len())
                .ok_or(ThreeMfError::Malformed("base material index out of range"))?;
            let material = match self.basematerial_cache.get(&(m, slot, bi)) {
                Some(&i) => i,
                None => {
                    let mat = build_basematerial(&basematerials.basematerials[bi], res)?;
                    let i = self.push_material(mat);
                    self.basematerial_cache.insert((m, slot, bi), i);
                    i
                }
            };
            let mut position = Vec::with_capacity(props.len() * 9);
            for tp in props {
                push_vertex(&mut position, &mesh.vertices, tp.v1);
                push_vertex(&mut position, &mesh.vertices, tp.v2);
                push_vertex(&mut position, &mesh.vertices, tp.v3);
            }
            let mut geometry = BufferGeometryData::new();
            geometry.set_attribute("position", BufferAttribute::new(position, 3, false)?)?;
            meshes.push(self.mesh_node(geometry, material)?);
        }
        Ok(meshes)
    }

    /// `buildTexturedMesh(...)`.
    fn build_textured_mesh(
        &mut self,
        res: &ThreeMfResources,
        m: usize,
        slot: usize,
        tps: &[&ThreeMfTriangleProperty],
        mesh: &ThreeMfMeshData,
    ) -> Result<ThreeMfNode, ThreeMfError> {
        let group = &res.texture2dgroup[slot].1;
        let uvs = &group.uvs;
        let mut position = Vec::with_capacity(tps.len() * 9);
        let mut uv = Vec::with_capacity(tps.len() * 6);
        let p = |v: Option<f64>| v.unwrap_or(f64::NAN);
        for tp in tps {
            push_vertex(&mut position, &mesh.vertices, tp.v1);
            push_vertex(&mut position, &mesh.vertices, tp.v2);
            push_vertex(&mut position, &mesh.vertices, tp.v3);
            for pi in [p(tp.p1), p(tp.p2), p(tp.p3)] {
                uv.push(at_f32(uvs, pi * 2.0));
                uv.push(at_f32(uvs, pi * 2.0 + 1.0));
            }
        }
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", BufferAttribute::new(position, 3, false)?)?;
        geometry.set_attribute("uv", BufferAttribute::new(uv, 2, false)?)?;
        let texture = match self.texture_cache.get(&(m, slot)) {
            Some(&t) => t,
            None => {
                let t = self.build_texture(group, res);
                self.texture_cache.insert((m, slot), t);
                t
            }
        };
        let material = self.push_material(ThreeMfMaterial {
            map: texture,
            flat_shading: true,
            ..ThreeMfMaterial::phong()
        });
        self.mesh_node(geometry, material)
    }

    /// `buildTexture(texture2dgroup, objects, modelData, textureData)`.
    fn build_texture(
        &mut self,
        group: &ThreeMfTexture2dGroup,
        res: &ThreeMfResources,
    ) -> Option<usize> {
        let t = &res.texture2d.iter().find(|(k, _)| *k == group.texid)?.1;
        let path_key = t.path.as_deref().unwrap_or("null");
        let data = self
            .texture_data
            .iter()
            .find(|(k, _)| k == path_key)
            .map(|(_, b)| b.clone());
        let wrap = |s: Option<&str>| match s {
            Some("wrap") => Wrapping::Repeat,
            Some("mirror") => Wrapping::MirroredRepeat,
            Some("none") | Some("clamp") => Wrapping::ClampToEdge,
            _ => Wrapping::Repeat,
        };
        let (mag_filter, min_filter, generate_mipmaps) = match t.filter.as_deref() {
            Some("auto") => (
                TextureFilter::Linear,
                TextureFilter::LinearMipmapLinear,
                true,
            ),
            Some("linear") => (TextureFilter::Linear, TextureFilter::Linear, false),
            Some("nearest") => (TextureFilter::Nearest, TextureFilter::Nearest, false),
            _ => (
                TextureFilter::Linear,
                TextureFilter::LinearMipmapLinear,
                true,
            ),
        };
        self.textures.push(ThreeMfTexture {
            path: t.path.clone(),
            content_type: t.contenttype.clone(),
            data,
            color_space: ColorSpace::Srgb,
            wrap_s: wrap(t.tilestyleu.as_deref()),
            wrap_t: wrap(t.tilestylev.as_deref()),
            mag_filter,
            min_filter,
            generate_mipmaps,
        });
        Some(self.textures.len() - 1)
    }

    /// `buildVertexColorMesh(colorgroup, triangleProperties, meshData, objectData)`.
    fn build_vertex_color_mesh(
        &mut self,
        colorgroup: &ThreeMfColorGroup,
        tps: &[&ThreeMfTriangleProperty],
        mesh: &ThreeMfMeshData,
        object: &ThreeMfObjectData,
    ) -> Result<ThreeMfNode, ThreeMfError> {
        let colors = &colorgroup.colors;
        let mut position = Vec::with_capacity(tps.len() * 9);
        let mut color = Vec::with_capacity(tps.len() * 9);
        // `objectData.pindex` is a string; `p * 3` coerces it with ToNumber.
        let pindex = object.pindex.as_deref().map_or(f64::NAN, js_to_number);
        for tp in tps {
            push_vertex(&mut position, &mesh.vertices, tp.v1);
            push_vertex(&mut position, &mesh.vertices, tp.v2);
            push_vertex(&mut position, &mesh.vertices, tp.v3);
            let p1 = tp.p1.unwrap_or(pindex);
            let p2 = tp.p2.unwrap_or(p1);
            let p3 = tp.p3.unwrap_or(p1);
            for p in [p1, p2, p3] {
                color.push(at_f32(colors, p * 3.0));
                color.push(at_f32(colors, p * 3.0 + 1.0));
                color.push(at_f32(colors, p * 3.0 + 2.0));
            }
        }
        let mut geometry = BufferGeometryData::new();
        geometry.set_attribute("position", BufferAttribute::new(position, 3, false)?)?;
        geometry.set_attribute("color", BufferAttribute::new(color, 3, false)?)?;
        let material = self.push_material(ThreeMfMaterial {
            vertex_colors: true,
            flat_shading: true,
            ..ThreeMfMaterial::phong()
        });
        self.mesh_node(geometry, material)
    }

    /// `buildDefaultMesh(meshData)`.
    fn build_default_mesh(&mut self, mesh: &ThreeMfMeshData) -> Result<ThreeMfNode, ThreeMfError> {
        let mut geometry = BufferGeometryData::new();
        geometry.set_index(Some(mesh.triangles.clone()))?;
        if !mesh.vertices.len().is_multiple_of(3) {
            return Err(ThreeMfError::Malformed("vertex component count"));
        }
        geometry.set_attribute(
            "position",
            BufferAttribute::new(mesh.vertices.clone(), 3, false)?,
        )?;
        let material = self.push_material(ThreeMfMaterial {
            name: DEFAULT_MATERIAL_NAME.to_owned(),
            color: Color::hex(0xffffff),
            flat_shading: true,
            ..ThreeMfMaterial::phong()
        });
        self.mesh_node(geometry, material)
    }

    /// `buildLatticeMesh(meshData)`.
    fn build_lattice_mesh(&mut self, mesh: &ThreeMfMeshData) -> Result<ThreeMfNode, ThreeMfError> {
        let lattice = mesh
            .beamlattice
            .as_ref()
            .ok_or(ThreeMfError::Malformed("no beam lattice"))?;
        let vertices = &mesh.vertices;
        let read = |v: f64| {
            [
                f64::from(at_f32(vertices, v * 3.0)),
                f64::from(at_f32(vertices, v * 3.0 + 1.0)),
                f64::from(at_f32(vertices, v * 3.0 + 2.0)),
            ]
        };
        let mut geometries = Vec::new();
        let up = [0.0, 1.0, 0.0];
        let open_ended = lattice.cap != "butt";
        let mut sphere_radii: Vec<(f64, f64)> = Vec::new();
        for beam in &lattice.beams {
            let p1 = read(beam.v1);
            let p2 = read(beam.v2);
            let length =
                ((p1[0] - p2[0]).powi(2) + (p1[1] - p2[1]).powi(2) + (p1[2] - p2[2]).powi(2))
                    .sqrt();
            if length < lattice.min_length {
                continue;
            }
            let r1 = beam.r1.unwrap_or(lattice.radius);
            let r2 = beam.r2.unwrap_or(r1);
            let mut geometry = cylinder_geometry(r2, r1, length, 8, 1, open_ended);
            let direction = [
                (p2[0] - p1[0]) / length,
                (p2[1] - p1[1]) / length,
                (p2[2] - p1[2]) / length,
            ];
            let mut matrix = rotation_from_unit_vectors(up, direction);
            matrix[12] = (p1[0] + p2[0]) * 0.5;
            matrix[13] = (p1[1] + p2[1]) * 0.5;
            matrix[14] = (p1[2] + p2[2]) * 0.5;
            geometry.apply_matrix4(&matrix);
            geometries.push(geometry);
            if open_ended {
                let a = js_max(r1, or_zero(radii_get(&sphere_radii, beam.v1)));
                radii_set(&mut sphere_radii, beam.v1, a);
                let b = js_max(r2, or_zero(radii_get(&sphere_radii, beam.v2)));
                radii_set(&mut sphere_radii, beam.v2, b);
            }
            if lattice.ball_mode == "all" {
                let a = js_max(
                    lattice.ball_radius,
                    or_zero(radii_get(&sphere_radii, beam.v1)),
                );
                radii_set(&mut sphere_radii, beam.v1, a);
                let b = js_max(
                    lattice.ball_radius,
                    or_zero(radii_get(&sphere_radii, beam.v2)),
                );
                radii_set(&mut sphere_radii, beam.v2, b);
            }
            if geometries.len() > MAX_NODES {
                return Err(ThreeMfError::Limit);
            }
        }
        for ball in &lattice.balls {
            let r = ball.r.unwrap_or(lattice.ball_radius);
            let v = js_max(r, or_zero(radii_get(&sphere_radii, ball.vindex)));
            radii_set(&mut sphere_radii, ball.vindex, v);
        }
        for &(vindex, radius) in &sphere_radii {
            let mut geometry = sphere_geometry(radius, 8, 6);
            let p = read(vindex);
            let mut t = IDENTITY;
            t[12] = p[0];
            t[13] = p[1];
            t[14] = p[2];
            geometry.apply_matrix4(&t);
            geometries.push(geometry);
            if geometries.len() > MAX_NODES {
                return Err(ThreeMfError::Limit);
            }
        }
        let geometry = merge_prims(&geometries)?;
        let material = self.push_material(ThreeMfMaterial {
            name: DEFAULT_MATERIAL_NAME.to_owned(),
            color: Color::hex(0xffffff),
            ..ThreeMfMaterial::phong()
        });
        self.mesh_node(geometry, material)
    }

    /// `build(objects, data3mf)`.
    fn build(&mut self, doc: &ThreeMfDocument) -> Result<Vec<ThreeMfNode>, ThreeMfError> {
        // fetch3DModelPart
        let mut relationship = None;
        for rel in &doc.rels {
            let target = rel
                .target
                .as_deref()
                .ok_or(ThreeMfError::Malformed("relationship without Target"))?;
            let ext = target.rsplit('.').next().unwrap_or(target);
            if ext.to_lowercase() == "model" {
                relationship = Some(target);
                break;
            }
        }
        let target = relationship.ok_or(ThreeMfError::Malformed("no 3D model relationship"))?;
        let key = chars_from(target, 1);
        let model = &doc
            .model
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or(ThreeMfError::Malformed(
                "relationship target model not found",
            ))?
            .1;
        let build_data = model
            .build
            .as_ref()
            .ok_or(ThreeMfError::Malformed("model without build"))?;
        let mut children = Vec::new();
        for item in build_data {
            let idx = self
                .object_index(item.object_id.as_deref())
                .ok_or(ThreeMfError::Malformed("unknown build item object"))?;
            self.take_budget(self.nodes[idx].count())?;
            let mut object3d = self.nodes[idx].clone();
            if let Some(t) = &item.transform {
                object3d.apply_matrix4(t);
            }
            children.push(object3d);
        }
        Ok(children)
    }
}

/// `analyzeObject(meshData, objectData)`.
fn analyze_object<'a>(
    mesh: &'a ThreeMfMeshData,
    object: &ThreeMfObjectData,
) -> Vec<(String, Vec<&'a ThreeMfTriangleProperty>)> {
    let mut map: Vec<(String, Vec<&ThreeMfTriangleProperty>)> = Vec::new();
    for tp in &mesh.triangle_properties {
        let pid = tp
            .pid
            .clone()
            .or_else(|| object.pid.clone())
            .unwrap_or_else(|| "default".to_owned());
        match map.iter_mut().find(|(k, _)| *k == pid) {
            Some(entry) => entry.1.push(tp),
            None => map.push((pid, vec![tp])),
        }
    }
    map
}

/// `buildBasematerial(materialData, objects, modelData)`.
fn build_basematerial(
    data: &ThreeMfBasematerial,
    res: &ThreeMfResources,
) -> Result<ThreeMfMaterial, ThreeMfError> {
    let metallic = data
        .displaypropertiesid
        .as_deref()
        .and_then(|id| map_pos(&res.pbmetallicdisplayproperties, Some(id)));
    let mut material = match metallic {
        Some(slot) => {
            let m = res.pbmetallicdisplayproperties[slot]
                .1
                .data
                .get(data.index)
                .ok_or(ThreeMfError::Malformed(
                    "missing pbmetallic entry for base material",
                ))?;
            ThreeMfMaterial {
                kind: ThreeMfMaterialKind::Standard,
                flat_shading: true,
                roughness: Some(m.roughness as f32),
                metalness: Some(m.metallicness as f32),
                ..ThreeMfMaterial::phong()
            }
        }
        None => ThreeMfMaterial {
            flat_shading: true,
            ..ThreeMfMaterial::phong()
        },
    };
    material.name = data.name.clone().unwrap_or_default();
    let displaycolor = data.displaycolor.as_deref().ok_or(ThreeMfError::Malformed(
        "base material without displaycolor",
    ))?;
    let chars: Vec<char> = displaycolor.chars().collect();
    let color: String = chars.iter().take(7).collect();
    // `Color.setStyle` keeps the current color (white) on failure.
    if let Ok(c) = Color::from_style(&color) {
        material.color = c;
    }
    if chars.len() == 9 {
        let alpha: String = chars[7..9].iter().collect();
        material.opacity = (js_parse_int(&alpha, 16) / 255.0) as f32;
    }
    Ok(material)
}
