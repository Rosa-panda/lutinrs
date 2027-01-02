//! USD / USDA / USDC / USDZ loader: source-level Rust port of Three.js r188
//! (pinned commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391):
//!
//! - `examples/jsm/loaders/USDLoader.js` -> [`USDLoader`]
//! - `examples/jsm/loaders/USDZLoader.js` (deprecated subclass) -> [`USDZLoader`]
//! - `examples/jsm/loaders/usd/USDAParser.js` -> [`USDAParser`] (`usd/usda.rs`)
//! - `examples/jsm/loaders/usd/USDCParser.js` -> [`USDCParser`] (`usd/usdc.rs`)
//! - `examples/jsm/loaders/usd/USDComposer.js` -> [`USDComposer`] (`usd/composer.rs`)
//!
//! # Ported
//! - `USDLoader.parse`: string input (USDA), crate magic `PXR-USDC`
//!   detection, ZIP (`PK`) detection with `parseAssets` (png/jpg/jpeg/avif
//!   kept as raw bytes, usd/usda/usdc parsed as crate or text), `findUSD`
//!   (the first central-directory entry is the root layer, `.usd` sniffed),
//!   and the ArrayBuffer-as-USDA fallback.
//! - USDA: comment stripping, triple-quote collapsing, multiline array
//!   joining, the line-based object tree with `VALUE_METADATA`, `parseData`
//!   (root metadata, prim walk, references/payload/variantSelection,
//!   relationships with `bindMaterialAs`, xformOpOrder, typed attributes,
//!   `.connect`, `.timeSamples`), `_parseAttributeValue` (JSON arrays with
//!   the same cleaning, quat reordering, vectors, scalars, strings, assets)
//!   and `_inferSkelElementSize`.
//! - USDC: bootstrap, TOC, TOKENS/STRINGS/FIELDS/FIELDSETS/PATHS/SPECS for
//!   both < 0.4 (uncompressed) and >= 0.4 (compressed) layouts, the LZ4
//!   TfFastCompression block decoder, the integer delta/variable-width
//!   decoder, `ValueRep` decoding of every type the JS handles (inlined,
//!   scalar, arrays, compressed int/float arrays, time samples, PathListOp,
//!   VariantSelectionMap, TokenVector, PathVector, DoubleVector,
//!   Dictionary), half floats and `_getFieldsForSpec`.
//! - Composer (static build): indexes, prim hierarchy including active
//!   variant children, xformOp stacks (`applyTransform` with matrices and
//!   the fallback branch, negative-scale fix), Mesh (points,
//!   faceVertexCounts/Indices triangulation incl. ear clipping for n-gons
//!   and Arnold polygon holes, normals per-vertex / faceVarying / indexed,
//!   computed vertex normals, st/UVMap/texCoord primvars and st1, GeomSubsets
//!   -> sorted triangles + groups + material arrays, displayColor /
//!   displayOpacity, flatShading), Cube/Sphere/Cylinder/Cone/Capsule
//!   primitives with axis rotation, references and payloads resolved from
//!   the USDZ file map (nested composition with merged variant selections,
//!   `<primPath>` subtree pick, single-mesh merge), variant selection
//!   (external, authored, first child), material binding resolution
//!   (direct, variant overrides, inherited, `strongerThanDescendants`,
//!   descendant scan, `Looks/`/`Materials/` fallback), UsdPreviewSurface and
//!   Arnold OpenPBR surface -> [`UsdMaterial`] records, UsdUVTexture /
//!   UsdTransform2d / PrimvarReader / OpenPBR image node chains ->
//!   [`UsdTexture`] records (asset key or URL string plus wrap, repeat,
//!   offset, rotation, channel, colorSpace, scale/bias user data), cameras
//!   ([`UsdCamera`]), UsdLux Distant/Sphere/Rect/Disk lights ([`UsdLight`]),
//!   metersPerUnit scale and Z-up rotation on the root group.
//!
//! # Not ported (recorded only, or skipped)
//! - `load()`, FileLoader, LoadingManager, ImageLoader, Blob/object URLs,
//!   texture promises: there is only `parse` from bytes. Textures are never
//!   decoded; wrapS/wrapT/repeat/offset/rotation, which the JS applies in the
//!   image onLoad callback, are set eagerly on the record.
//! - Skeletal skinning: `_buildSkeleton`, `_bindSkeletons`,
//!   `_selectTopWeights`, skinIndex/skinWeight attributes, Bone/Skeleton
//!   objects, `group.skeleton`. A skinned Mesh is built as a plain mesh plus
//!   a [`UsdSkin`] record (skeleton target path, `skel:joints`,
//!   `primvars:skel:geomBindTransform`); Skeleton prim paths with joints are
//!   listed in [`UsdScene::skeleton_paths`].
//! - Animation: `_buildAnimations`, `_buildAnimationClip`,
//!   `_buildTransformAnimations` (AnimationClip / KeyframeTrack). The
//!   SkelAnimation prim paths and the time-sampled xformOp attribute paths
//!   the JS would turn into tracks are listed in
//!   [`UsdScene::skel_animation_paths`] and
//!   [`UsdScene::time_sampled_xform_attributes`]; `fps` is recorded.
//!   Static attribute resolution still takes the time-0 (or first) sample.
//! - The legacy `referencedData.isGroup` clone branch (assets here are only
//!   image bytes or parsed layers).
//!
//! # Known deviations
//! - The ZIP is read with `archive::unzip` (stored/deflate, no zip64,
//!   directories skipped); entry order is taken from the central directory.
//! - JS `TypeError`/`RangeError` cases become [`UsdError`] values; a few
//!   JS throws on impossible value shapes are treated leniently and noted in
//!   the code (e.g. non-string connection paths are ignored).
//! - Bounded resources: nesting depth, reference depth (16), value
//!   recursion, LZ4 output (256 MiB), integer arrays (2^26), path-tree work.
//! - N-gon and hole triangulation use the crate `ShapeUtils`
//!   (f32, rejects repeated points) instead of earcut; a failing face emits
//!   no triangles. Primitive prims use the crate primitive geometries; an
//!   invalid size yields an empty geometry.
//! - Numeric material/texture inputs assigned from non-number values are
//!   coerced with `ToNumber` (JS would store the raw value).
//! - Non-array-like `points` / index values are treated as absent.
//! - Attribute arrays whose length is not a multiple of the item size are
//!   truncated to whole items (`BufferAttribute` layout); NaN components
//!   are kept and the geometry is not validated.
//! - Prim nesting is limited to 512 levels, counted across referenced
//!   layers; deeper input returns [`UsdError::Limit`] (JS would overflow its
//!   stack). The uncompressed (< 0.4) USDC path tree keeps the JS cut-off of
//!   1000 recursion steps (children and siblings both count).
//! - As in the JS, the USDA parser reads `variants = {...}` selections but
//!   not `variantSet "x" = {...}` bodies, so USDA variant children are not
//!   composed; USDC variant paths (`/Prim{set=sel}`) are.
//! - Colours are stored as the linear components the JS passes to
//!   `Color.setRGB(..., LinearSRGBColorSpace)`.
use std::collections::BTreeMap;
use std::fmt;

use crate::claude_assets::archive::{self, ArchiveError};
use crate::BufferGeometryData;

mod composer;
mod usda;
mod usdc;
mod value;
mod xmath;

pub use composer::USDComposer;
pub use usda::USDAParser;
pub use usdc::USDCParser;
pub use value::{LayerData, OrderedMap, Spec, UsdValue};

/// Errors of the USD loader.
#[derive(Debug)]
pub enum UsdError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    Archive(ArchiveError),
}

impl fmt::Display for UsdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UsdError::Truncated => write!(f, "USD: truncated data"),
            UsdError::Malformed(m) => write!(f, "USD: malformed data: {m}"),
            UsdError::Unsupported(m) => write!(f, "USD: unsupported: {m}"),
            UsdError::Limit => write!(f, "USD: size or nesting limit exceeded"),
            UsdError::Archive(e) => write!(f, "USD: archive error: {e}"),
        }
    }
}

impl std::error::Error for UsdError {}

impl From<ArchiveError> for UsdError {
    fn from(e: ArchiveError) -> Self {
        UsdError::Archive(e)
    }
}

/// One entry of the composer `assets` map (`parseAssets` result).
#[derive(Clone, Debug, PartialEq)]
pub enum UsdAsset {
    /// Raw png/jpg/jpeg/avif bytes.
    Image(Vec<u8>),
    /// A parsed USD layer (`{ specsByPath }`).
    Layer(LayerData),
}

/// `assets`: file name -> asset, in ZIP entry order.
pub type UsdAssets = OrderedMap<UsdAsset>;

/// Mirrors `Texture.colorSpace` values the composer assigns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UsdColorSpace {
    /// `NoColorSpace` (`''`), the Texture default.
    #[default]
    NoColorSpace,
    /// `SRGBColorSpace`.
    Srgb,
}

/// Mirrors the wrapping constants the composer assigns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UsdWrapping {
    #[default]
    ClampToEdge,
    Repeat,
    MirroredRepeat,
}

/// Where a texture image comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum UsdTextureSource {
    /// Key of an [`UsdAsset::Image`] in the USDZ file map (the JS turns its
    /// bytes into a blob URL).
    Asset(String),
    /// URL string the JS hands to ImageLoader (relative to the layer).
    Url(String),
}

/// Mirrors the `Texture` objects `_createTextureFromData` creates.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdTexture {
    pub source: UsdTextureSource,
    pub color_space: UsdColorSpace,
    pub wrap_s: UsdWrapping,
    pub wrap_t: UsdWrapping,
    pub repeat: [f64; 2],
    pub offset: [f64; 2],
    pub rotation: f64,
    /// `texture.channel` (UV set).
    pub channel: u32,
    /// `texture.userData.scale` (UsdUVTexture `inputs:scale`).
    pub scale: Option<UsdValue>,
    /// `texture.userData.bias` (UsdUVTexture `inputs:bias`).
    pub bias: Option<UsdValue>,
}

impl UsdTexture {
    fn new(source: UsdTextureSource) -> Self {
        Self {
            source,
            color_space: UsdColorSpace::NoColorSpace,
            wrap_s: UsdWrapping::ClampToEdge,
            wrap_t: UsdWrapping::ClampToEdge,
            repeat: [1.0, 1.0],
            offset: [0.0, 0.0],
            rotation: 0.0,
            channel: 0,
            scale: None,
            bias: None,
        }
    }
}

/// Mirrors the `MeshPhysicalMaterial` fields the composer sets (defaults
/// are the three.js defaults). Texture slots index [`UsdScene::textures`].
#[derive(Clone, Debug, PartialEq)]
pub struct UsdMaterial {
    pub color: [f64; 3],
    pub map: Option<usize>,
    pub emissive: [f64; 3],
    pub emissive_intensity: f64,
    pub emissive_map: Option<usize>,
    pub normal_map: Option<usize>,
    pub normal_scale: [f64; 2],
    pub roughness: f64,
    pub roughness_map: Option<usize>,
    pub metalness: f64,
    pub metalness_map: Option<usize>,
    pub ao_map: Option<usize>,
    pub ior: f64,
    pub specular_color: [f64; 3],
    pub specular_color_map: Option<usize>,
    pub specular_intensity: f64,
    pub clearcoat: f64,
    pub clearcoat_roughness: f64,
    pub transmission: f64,
    pub thickness: f64,
    pub attenuation_color: [f64; 3],
    pub attenuation_distance: f64,
    pub iridescence: f64,
    pub iridescence_ior: f64,
    /// Ad-hoc `iridescenceThicknessMinimum` the OpenPBR path assigns.
    pub iridescence_thickness_minimum: Option<f64>,
    /// Ad-hoc `iridescenceThicknessMaximum` the OpenPBR path assigns.
    pub iridescence_thickness_maximum: Option<f64>,
    pub anisotropy: f64,
    pub opacity: f64,
    pub transparent: bool,
    pub alpha_test: f64,
    pub flat_shading: bool,
}

impl Default for UsdMaterial {
    fn default() -> Self {
        Self {
            color: [1.0; 3],
            map: None,
            emissive: [0.0; 3],
            emissive_intensity: 1.0,
            emissive_map: None,
            normal_map: None,
            normal_scale: [1.0, 1.0],
            roughness: 1.0,
            roughness_map: None,
            metalness: 0.0,
            metalness_map: None,
            ao_map: None,
            ior: 1.5,
            specular_color: [1.0; 3],
            specular_color_map: None,
            specular_intensity: 1.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            transmission: 0.0,
            thickness: 0.0,
            attenuation_color: [1.0; 3],
            attenuation_distance: f64::INFINITY,
            iridescence: 0.0,
            iridescence_ior: 1.3,
            iridescence_thickness_minimum: None,
            iridescence_thickness_maximum: None,
            anisotropy: 0.0,
            opacity: 1.0,
            transparent: false,
            alpha_test: 0.0,
            flat_shading: false,
        }
    }
}

/// `mesh.material`: one material or the GeomSubset material array.
#[derive(Clone, Debug, PartialEq)]
pub enum UsdMaterialRef {
    Single(usize),
    Multi(Vec<usize>),
}

/// Skin binding data the JS keeps for `_bindSkeletons` (not bound here).
#[derive(Clone, Debug, PartialEq)]
pub struct UsdSkin {
    pub skeleton_path: Option<String>,
    pub local_joints: Option<UsdValue>,
    pub geom_bind_transform: Option<UsdValue>,
}

/// Mirrors `Mesh` / `SkinnedMesh`.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdMesh {
    pub geometry: BufferGeometryData,
    pub material: UsdMaterialRef,
    /// `Some` where the JS builds a `SkinnedMesh`.
    pub skin: Option<UsdSkin>,
}

/// Mirrors `PerspectiveCamera` / `OrthographicCamera` construction.
#[derive(Clone, Debug, PartialEq)]
pub enum UsdCameraProjection {
    Perspective {
        fov: f64,
        aspect: f64,
        near: f64,
        far: f64,
        film_gauge: f64,
        film_offset: f64,
        focus: f64,
    },
    Orthographic {
        left: f64,
        right: f64,
        top: f64,
        bottom: f64,
        near: f64,
        far: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsdCamera {
    pub projection: UsdCameraProjection,
    /// `userData.fStop`.
    pub f_stop: f64,
    /// `userData.usdProjection`.
    pub usd_projection: String,
    /// `userData.verticalApertureOffset` (perspective, when non-zero).
    pub vertical_aperture_offset: Option<f64>,
}

/// Mirrors the three.js light classes the composer creates.
#[derive(Clone, Debug, PartialEq)]
pub enum UsdLightKind {
    Directional,
    Point {
        distance: f64,
        decay: f64,
    },
    Spot {
        distance: f64,
        angle: f64,
        penumbra: f64,
        decay: f64,
    },
    RectArea {
        width: f64,
        height: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsdLight {
    pub kind: UsdLightKind,
    pub color: [f64; 3],
    pub intensity: f64,
}

/// What an [`UsdNode`] is.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum UsdNodeKind {
    /// `Group` (composition roots and `<primPath>` wrappers).
    Group,
    /// `Object3D` (Xform, Scope, SkelRoot, unknown prims, reference containers).
    Object3D,
    Mesh(UsdMesh),
    Camera(UsdCamera),
    Light(UsdLight),
    /// `light.target` child of a DirectionalLight / SpotLight.
    LightTarget,
}

/// Mirrors an `Object3D` in the returned scene graph. `rotation` is kept
/// in sync with `quaternion` as `Object3D` does (Euler order XYZ).
#[derive(Clone, Debug, PartialEq)]
pub struct UsdNode {
    pub name: String,
    pub kind: UsdNodeKind,
    pub position: [f64; 3],
    pub rotation: [f64; 3],
    pub quaternion: [f64; 4],
    pub scale: [f64; 3],
    /// `obj.pivot` from `xformOp:translate:pivot` in the no-xformOpOrder branch.
    pub pivot: Option<[f64; 3]>,
    /// `userData.isSkelRoot`.
    pub is_skel_root: bool,
    pub children: Vec<UsdNode>,
}

impl UsdNode {
    pub fn new(name: impl Into<String>, kind: UsdNodeKind) -> Self {
        Self {
            name: name.into(),
            kind,
            position: [0.0; 3],
            rotation: [0.0; 3],
            quaternion: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            pivot: None,
            is_skel_root: false,
            children: Vec::new(),
        }
    }
    /// `Object3D.updateMatrix()` result (column-major), without pivot.
    pub fn local_matrix(&self) -> [f64; 16] {
        xmath::compose(self.position, self.quaternion, self.scale)
    }
    pub(crate) fn set_quaternion(&mut self, q: [f64; 4]) {
        self.quaternion = q;
        self.rotation = xmath::euler_xyz_from_quaternion(q);
    }
    pub(crate) fn set_rotation(&mut self, r: [f64; 3]) {
        self.rotation = r;
        self.quaternion = xmath::quaternion_from_euler_xyz(r[0], r[1], r[2]);
    }
    fn is_mesh(&self) -> bool {
        matches!(self.kind, UsdNodeKind::Mesh(_))
    }
}

/// The `Group` returned by `USDLoader.parse`, plus the material/texture
/// pools node records index into.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdScene {
    pub root: UsdNode,
    pub materials: Vec<UsdMaterial>,
    pub textures: Vec<UsdTexture>,
    /// Image bytes of the USDZ file map, for [`UsdTextureSource::Asset`].
    pub images: BTreeMap<String, Vec<u8>>,
    /// `timeCodesPerSecond || framesPerSecond || 24` of the root layer.
    pub fps: f64,
    /// Skeleton prims with joints (skinning itself is not ported).
    pub skeleton_paths: Vec<String>,
    /// SkelAnimation prims the JS turns into AnimationClips (not ported).
    pub skel_animation_paths: Vec<String>,
    /// Time-sampled xformOp attributes the JS turns into a
    /// `TransformAnimation` clip (not ported).
    pub time_sampled_xform_attributes: Vec<String>,
}

fn lowercase_extension(filename: &str) -> String {
    let Some(dot) = filename.rfind('.') else {
        return String::new();
    };
    if filename.rfind('/').is_some_and(|slash| slash > dot) {
        return String::new();
    }
    filename[dot + 1..].to_lowercase()
}

fn is_crate_file(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PXR-USDC")
}

/// Central-directory entry names in archive order (fflate `unzipSync`
/// object key order, directories included).
fn zip_entry_names(input: &[u8]) -> Result<Vec<String>, UsdError> {
    let le16 = |at: usize| -> Result<usize, UsdError> {
        input
            .get(at..at + 2)
            .map(|s| usize::from(u16::from_le_bytes([s[0], s[1]])))
            .ok_or(UsdError::Truncated)
    };
    let le32 = |at: usize| -> Result<usize, UsdError> {
        input
            .get(at..at + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
            .ok_or(UsdError::Truncated)
    };
    if input.len() < 22 {
        return Err(UsdError::Truncated);
    }
    let search_start = input.len().saturating_sub(22 + 65_535);
    let eocd = (search_start..=input.len() - 22)
        .rev()
        .find(|&i| input[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or(UsdError::Malformed("zip: no end of central directory"))?;
    let count = le16(eocd + 10)?;
    let mut at = le32(eocd + 16)?;
    let mut names = Vec::with_capacity(count.min(65_536));
    for _ in 0..count {
        if le32(at)? != 0x0201_4b50 {
            return Err(UsdError::Malformed("zip: central directory entry"));
        }
        let nlen = le16(at + 28)?;
        let elen = le16(at + 30)?;
        let clen = le16(at + 32)?;
        let name = input
            .get(at + 46..at + 46 + nlen)
            .ok_or(UsdError::Truncated)?;
        names.push(String::from_utf8_lossy(name).into_owned());
        at += 46 + nlen + elen + clen;
    }
    Ok(names)
}

/// `USDLoader` (r188). Only `parse` is provided; see the module docs.
#[derive(Clone, Copy, Debug, Default)]
pub struct USDLoader;

impl USDLoader {
    pub fn new() -> Self {
        Self
    }

    /// `parse(buffer)` with `path = ''`.
    pub fn parse(&self, data: &[u8]) -> Result<UsdScene, UsdError> {
        self.parse_with_path(data, "")
    }

    /// `parse(string)`: the standalone USDA string branch.
    pub fn parse_str(&self, text: &str, path: &str) -> Result<UsdScene, UsdError> {
        let layer = USDAParser::new().parse_data(text)?;
        USDComposer::new().compose(&layer, &UsdAssets::new(), &OrderedMap::new(), path)
    }

    /// `parse(buffer, path)`: `path` is the URL base used to resolve
    /// references and textures of standalone layers.
    pub fn parse_with_path(&self, data: &[u8], path: &str) -> Result<UsdScene, UsdError> {
        let composer = USDComposer::new();
        // USDC (standalone)
        if is_crate_file(data) {
            let layer = USDCParser::new().parse_data(data)?;
            return composer.compose(&layer, &UsdAssets::new(), &OrderedMap::new(), path);
        }
        // USDZ
        if data.len() >= 2 && data[0] == 0x50 && data[1] == 0x4b {
            let names = zip_entry_names(data)?;
            let mut zip = archive::unzip(data, archive::MAX_INFLATED)?;
            let mut assets = UsdAssets::new();
            let mut images = BTreeMap::new();
            for name in &names {
                let ext = lowercase_extension(name);
                let Some(bytes) = zip.get(name) else { continue };
                if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "avif") {
                    assets.insert(name.clone(), UsdAsset::Image(bytes.clone()));
                    images.insert(name.clone(), bytes.clone());
                    continue;
                }
                if !matches!(ext.as_str(), "usd" | "usda" | "usdc") {
                    continue;
                }
                let layer = if is_crate_file(bytes) {
                    USDCParser::new().parse_data(bytes)?
                } else {
                    USDAParser::new().parse_data(&archive::decode_text(bytes))?
                };
                assets.insert(name.clone(), UsdAsset::Layer(layer));
            }
            // findUSD: the first ZIP entry is the root layer.
            let first = names.first().cloned().unwrap_or_default();
            let ext = lowercase_extension(&first);
            let valid = match ext.as_str() {
                "usda" | "usdc" => true,
                "usd" => zip.contains_key(&first),
                _ => false,
            };
            if names.is_empty() || !valid {
                return Err(UsdError::Malformed(
                    "USDZ: the first ZIP entry must be a USD layer (.usd/.usda/.usdc)",
                ));
            }
            zip.clear();
            let base_path = first
                .rfind('/')
                .map_or(String::new(), |i| first[..i].to_owned());
            let Some(UsdAsset::Layer(root)) = assets.get(&first) else {
                return Err(UsdError::Malformed("USDZ: failed to parse the root layer"));
            };
            let mut scene = composer.compose(root, &assets, &OrderedMap::new(), &base_path)?;
            scene.images = images;
            return Ok(scene);
        }
        // USDA (standalone, as bytes)
        let text = archive::decode_text(data);
        let layer = USDAParser::new().parse_data(&text)?;
        composer.compose(&layer, &UsdAssets::new(), &OrderedMap::new(), path)
    }
}

/// `USDZLoader` (r188, deprecated since r179): the same parser.
#[derive(Clone, Copy, Debug, Default)]
pub struct USDZLoader(pub USDLoader);

impl USDZLoader {
    pub fn new() -> Self {
        Self(USDLoader::new())
    }
    pub fn parse(&self, data: &[u8]) -> Result<UsdScene, UsdError> {
        self.0.parse(data)
    }
    pub fn parse_str(&self, text: &str, path: &str) -> Result<UsdScene, UsdError> {
        self.0.parse_str(text, path)
    }
    pub fn parse_with_path(&self, data: &[u8], path: &str) -> Result<UsdScene, UsdError> {
        self.0.parse_with_path(data, path)
    }
}
