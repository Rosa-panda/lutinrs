//! Source-level port of the Three.js r188 LWO loader (deprecated upstream
//! since r185), reference commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391:
//! - `examples/jsm/loaders/LWOLoader.js` (`LWOLoader`, `LWOTreeParser`,
//!   `MaterialParser`, `GeometryParser`, `extractParentUrl`)
//! - `examples/jsm/loaders/lwo/IFFParser.js` (`IFFParser`, `DataViewReader`,
//!   `stringOffset`) -> [`iff`]
//! - `examples/jsm/loaders/lwo/LWO2Parser.js` -> `lwo2`
//! - `examples/jsm/loaders/lwo/LWO3Parser.js` -> `lwo3`
//!
//! Ported:
//! - the full IFF chunk/FORM walk for LWO2 and LWO3 into the same
//!   intermediate `lwoTree` ([`IffTree`]), including the JS pointer
//!   semantics of `currentForm` / `parentForm` / `currentFormEnd` /
//!   `currentNode` / `currentSurface` / `currentLayer`, the LWO2 16-bit
//!   length fallback, skipped chunk/FORM lists, unknown chunks stored as
//!   strings on the current form, layers, points (x -> -x), polygons,
//!   TAGS/PTAG(SURF), VMAP/VMAD TXUV (`uvs` / `discontinuousUVs`), MORF/SPOT
//!   morph maps (z -> -z, as JS), surfaces with LWO2 attributes, nodes,
//!   connections, entry/value forms, image maps, texture node attributes,
//!   clips/images/XREF, OTAG, XVAL/XVAL3 forms;
//! - `LWOTreeParser`: one mesh per layer (`Mesh` / `Points` /
//!   `LineSegments` kind), default layer names, pivot, parent hierarchy;
//! - `GeometryParser`: quad split and >4-gon fan exactly as JS, groups per
//!   surface (with the JS `indexPairs` quirks), `computeVertexNormals`, merged
//!   VMAP UVs into `uv`, absolute morph position targets;
//! - `MaterialParser`: LWO3 node materials (Phong/Standard/Physical choice,
//!   texture nodes, attribute image maps, env map, attribute mapping) and
//!   LWO2 Phong materials, as parameter records with `setValues` filtering.
//!
//! Not ported (replaced by nothing): `load()` / `FileLoader` / manager /
//! `TextureLoader` / image loading (textures are [`LwoTexture`] records with
//! the URL string `( resourcePath || path ) + fileName`), `setCrossOrigin`,
//! the IFF `Debugger`, console warnings. Animation: none exists in JS; ENVL
//! forms are skipped by JS and therefore absent from the tree. VMAD
//! (`discontinuousUVs`), the second UV set, VMAP NORM/WGHT/RGB(A) and PTAG
//! PART/SMGP/COLR are, as in JS, either kept only in the tree or skipped;
//! the output geometry has no `uv1`/`uv2` and no authored normals.
//!
//! Known deviations from JS:
//! - JS `TypeError`/`RangeError` (e.g. reading past the buffer, writing to an
//!   undefined `currentForm`, a layer without POLS, a surface without
//!   connection lists in LWO3) make `parse` throw; here they are `Err`.
//! - Type-confused trees (a well-known key such as `tags` overwritten by an
//!   unknown chunk of that name, writes into primitives or arrays, non-string
//!   texture file names) return `Malformed`/`Unsupported` instead of JS
//!   coercion; keys inherited from `Object.prototype` are not modelled.
//! - A texture node without `fileName` returns `Malformed` (JS returns
//!   `undefined` maps and then always throws in `Object.assign`).
//! - Attribute `.value`s assigned directly to material properties are
//!   coerced with JS `ToNumber` (JS stores the raw value).
//! - Output bounded by `MAX_INPUT_BYTES`, a 64 Mi scalar output budget and a
//!   mesh nesting depth of 1024 (`Limit`). The BufferGeometryData is not
//!   validated: as in JS, normals may contain NaN and the uv attribute may be
//!   longer than the positions when UV indices are out of range.
mod geometry;
pub mod iff;
mod lwo2;
mod lwo3;
mod material;

use std::fmt;

pub use geometry::{
    LwoLineMaterial, LwoMaterialSlot, LwoMesh, LwoMeshKind, LwoMeshMaterial, LwoPointsMaterial,
};
pub use iff::{IffObject, IffTree, IffValue, JsMap, ObjId};
pub use material::{LwoMaterial, LwoMaterialKind, LwoTexture};

/// Largest accepted input file.
pub const MAX_INPUT_BYTES: usize = 128 * 1024 * 1024;

pub const FRONT_SIDE: i32 = 0;
pub const BACK_SIDE: i32 = 1;
pub const DOUBLE_SIDE: i32 = 2;
pub const ADD_OPERATION: i32 = 2;
pub const REPEAT_WRAPPING: i32 = 1000;
pub const CLAMP_TO_EDGE_WRAPPING: i32 = 1001;
pub const MIRRORED_REPEAT_WRAPPING: i32 = 1002;
pub const UV_MAPPING: i32 = 300;
pub const EQUIRECTANGULAR_REFLECTION_MAPPING: i32 = 303;
pub const EQUIRECTANGULAR_REFRACTION_MAPPING: i32 = 304;

#[derive(Clone, Debug, PartialEq)]
pub enum LwoError {
    /// A read past the end of the buffer (JS RangeError).
    Truncated,
    /// Structurally invalid data (JS TypeError or a guarded type confusion).
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    Attribute(crate::AttributeError),
}
impl fmt::Display for LwoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "LWO: unexpected end of data"),
            Self::Malformed(m) => write!(f, "LWO: malformed data: {m}"),
            Self::Unsupported(m) => write!(f, "LWO: unsupported: {m}"),
            Self::Limit => write!(f, "LWO: size limit exceeded"),
            Self::Attribute(e) => write!(f, "LWO: {e}"),
        }
    }
}
impl std::error::Error for LwoError {}

/// The JS result object `{ materials, meshes }`.
#[derive(Clone, Debug, PartialEq)]
pub struct LwoResult {
    pub materials: Vec<LwoMaterial>,
    /// Top-level meshes (layers with parent -1); child layers are nested in
    /// [`LwoMesh::children`].
    pub meshes: Vec<LwoMesh>,
}

/// `LWOLoader`. Parsing only; no file or network access.
#[derive(Clone, Debug, Default)]
pub struct LWOLoader {
    /// `Loader.path`, used by [`LWOLoader::parse_url`] like `load()`.
    pub path: String,
    /// `Loader.resourcePath`; when non-empty it replaces the `path`
    /// argument as texture base (`this.resourcePath || path`).
    pub resource_path: String,
}

impl LWOLoader {
    pub fn new() -> Self {
        Self::default()
    }
    /// `setPath`.
    pub fn set_path(&mut self, path: &str) -> &mut Self {
        self.path = path.to_owned();
        self
    }
    /// `setResourcePath`.
    pub fn set_resource_path(&mut self, path: &str) -> &mut Self {
        self.resource_path = path.to_owned();
        self
    }

    /// Only the IFF stage: `new IFFParser().parse( buffer )`.
    pub fn parse_tree(&self, data: &[u8]) -> Result<IffTree, LwoError> {
        if data.len() > MAX_INPUT_BYTES {
            return Err(LwoError::Limit);
        }
        iff::IffParser::parse(data)
    }

    /// `parse( iffBuffer, path )` called without `modelName`, exactly as JS:
    /// unnamed layers become `"undefined_layer_N"`. `path` is the texture
    /// base path (used when no resource path is set).
    pub fn parse(&self, data: &[u8], path: &str) -> Result<LwoResult, LwoError> {
        self.parse_with_model_name(data, path, None)
    }

    /// `parse( iffBuffer, path, modelName )`.
    pub fn parse_with_model_name(
        &self,
        data: &[u8],
        path: &str,
        model_name: Option<&str>,
    ) -> Result<LwoResult, LwoError> {
        let tree = self.parse_tree(data)?;
        let base = if self.resource_path.is_empty() {
            path
        } else {
            self.resource_path.as_str()
        };
        geometry::parse_tree(&tree, base, model_name.unwrap_or("undefined"))
    }

    /// What `load( url )` passes to `parse`: the base path is `this.path`, or
    /// the part of `url` before `"Objects"` (`"./"` if absent), and the model
    /// name is the file name of `url` without extension.
    pub fn parse_url(&self, data: &[u8], url: &str) -> Result<LwoResult, LwoError> {
        let path = if self.path.is_empty() {
            extract_parent_url(url, "Objects")
        } else {
            self.path.clone()
        };
        let model_name = model_name_from_url(url, &path)?;
        self.parse_with_model_name(data, &path, Some(&model_name))
    }
}

/// `extractParentUrl( url, dir )`.
pub fn extract_parent_url(url: &str, dir: &str) -> String {
    match url.find(dir) {
        Some(i) => url[..i].to_owned(),
        None => "./".to_owned(),
    }
}

/// `url.split( path ).pop().split( '.' )[ 0 ]`.
fn model_name_from_url(url: &str, path: &str) -> Result<String, LwoError> {
    let last = if path.is_empty() {
        // String.prototype.split( '' ) yields UTF-16 units; pop() of [] is undefined.
        let units: Vec<u16> = url.encode_utf16().collect();
        let unit = units.last().ok_or(LwoError::Malformed("empty url"))?;
        String::from_utf16_lossy(&[*unit])
    } else {
        url.rsplit(path).next().unwrap_or(url).to_owned()
    };
    Ok(last.split('.').next().unwrap_or("").to_owned())
}
