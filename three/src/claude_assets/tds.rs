//! 3DS (3D Studio) loader, source-level port of Three.js r188
//! `examples/jsm/loaders/TDSLoader.js` (reference commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391, blob path
//! `examples/jsm/loaders/TDSLoader.js`), itself based on lib3ds.
//!
//! Ported:
//! - the `Chunk` reader (little-endian id/size header, `readChunk`,
//!   `endOfChunk`, `readByte`/`readWord`/`readDWord`/`readShort`/`readFloat`/
//!   `readString`), including the JS quirks: sub-chunks are not clipped to
//!   their parent, reads are bounded only by the whole buffer, `readFloat`
//!   past the end yields `0` without advancing, a failing chunk header makes
//!   `readChunk` return null;
//! - `readFile` (MLIBMAGIC / CMAGIC / M3DMAGIC, M3D_VERSION, MDATA),
//!   `readMeshData` (MESH_VERSION, MASTER_SCALE -> group scale, NAMED_OBJECT,
//!   MAT_ENTRY), `readNamedObject` (N_TRI_OBJECT), `readMesh` (POINT_ARRAY,
//!   FACE_ARRAY, TEX_VERTS, MESH_MATRIX with the same element shuffle,
//!   transpose, inverse applied to the geometry and decomposition into
//!   position/quaternion/scale, then `computeVertexNormals`),
//!   `readFaceArray` (index, visibility word skipped, MSH_MAT_GROUP groups
//!   with `count = faces * 3` and running `start`/`materialIndex`, material
//!   array with the length-1 collapse), `readMaterialEntry` (name, wire,
//!   wire size, two-sided, additive, diffuse/specular/ambient colours,
//!   shininess, transparency, colour/bump/opacity/specular maps, diffuse map
//!   forcing white colour), `readMap` (MAT_MAPNAME, U/V offset, U/V scale),
//!   `readMaterialGroup`, `readColor` (COLOR_24 / LIN_COLOR_24 / COLOR_F /
//!   LIN_COLOR_F, all decoded as sRGB like the JS), `readPercentage`;
//! - the chunk-id constants the JS actually uses (the commented-out ones are
//!   omitted).
//!
//! Not ported:
//! - `load()`, `FileLoader`, `LoadingManager`, `TextureLoader`/image loading:
//!   textures are kept as [`TdsTexture`] records holding the file name, the
//!   URL the JS `TextureLoader` would request (`(resourcePath || path) +
//!   name`) and the offset/repeat/colour-space parameters. No I/O.
//! - `debug`/`debugMessage` console output (no effect on the result).
//! - Smoothing groups (SMOOTH_GROUP 0x4150), MAT_MAP_TILING, MAT_MAP_ANG
//!   (rotation), MAT_SHADING, self-illumination, keyframe data (KFDATA),
//!   lights, cameras, viewports: the r188 JS ignores all of them (their
//!   constants are commented out), so they are ignored here too. Normals are
//!   always the smooth `computeVertexNormals` result, as in the JS.
//!
//! Deviations from JS:
//! - A chunk with size 0 makes the JS loop forever; here it returns
//!   [`TdsError::Malformed`].
//! - Reads of bytes/words/dwords/strings past the end of the buffer throw a
//!   `RangeError` in JS; here they return [`TdsError::Truncated`]. A null
//!   sub-chunk where the JS dereferences it (`readColor`, `readPercentage`,
//!   `readFaceArray`) and setting a texture offset/repeat before any
//!   MAT_MAPNAME (a `TypeError` on `{}` in JS) return
//!   [`TdsError::Malformed`].
//! - The total number of output scalars (positions, uvs, indices) is capped
//!   (`MAX_OUTPUT_SCALARS`) because the JS zero-fill of `readFloat` can make
//!   tiny files expand to huge arrays; exceeding it returns [`TdsError::Limit`].
//! - JS stores materials with `this.materials[name] = material` on an Array;
//!   names that collide with Array properties (`length`, `push`, ...) behave
//!   oddly in JS. Here the lookup is a plain name map (last entry with a given
//!   name wins, like the JS). All material entries are kept in
//!   [`TdsGroup::materials`] in file order (the JS `Group` does not expose
//!   them); meshes reference them by index.
//! - Matrix/normal arithmetic is done in f64 with f32 storage for attribute
//!   arrays, mirroring JS number/Float32Array behaviour; `Matrix4.invert`,
//!   `determinant`, `decompose` and `Quaternion.setFromRotationMatrix` are
//!   transcribed locally from the r188 core so singular matrices behave like
//!   JS (zero inverse, non-finite decomposition) instead of erroring.
//! - The mesh transform is exposed as position/quaternion/scale plus the
//!   source `matrix` that was decomposed (identity when no MESH_MATRIX); no
//!   scene graph integration.

use crate::{AttributeData, BufferAttribute, BufferGeometryData, GeometryGroup};
use std::collections::HashMap;
use std::fmt;

// Chunk ids used by the r188 JS.
const M3DMAGIC: u16 = 0x4D4D;
const MLIBMAGIC: u16 = 0x3DAA;
const CMAGIC: u16 = 0xC23D;
const M3D_VERSION: u16 = 0x0002;
const COLOR_F: u16 = 0x0010;
const COLOR_24: u16 = 0x0011;
const LIN_COLOR_24: u16 = 0x0012;
const LIN_COLOR_F: u16 = 0x0013;
const INT_PERCENTAGE: u16 = 0x0030;
const FLOAT_PERCENTAGE: u16 = 0x0031;
const MDATA: u16 = 0x3D3D;
const MESH_VERSION: u16 = 0x3D3E;
const MASTER_SCALE: u16 = 0x0100;
const MAT_ENTRY: u16 = 0xAFFF;
const MAT_NAME: u16 = 0xA000;
const MAT_AMBIENT: u16 = 0xA010;
const MAT_DIFFUSE: u16 = 0xA020;
const MAT_SPECULAR: u16 = 0xA030;
const MAT_SHININESS: u16 = 0xA040;
const MAT_TRANSPARENCY: u16 = 0xA050;
const MAT_TWO_SIDE: u16 = 0xA081;
const MAT_ADDITIVE: u16 = 0xA083;
const MAT_WIRE: u16 = 0xA085;
const MAT_WIRE_SIZE: u16 = 0xA087;
const MAT_TEXMAP: u16 = 0xA200;
const MAT_OPACMAP: u16 = 0xA210;
const MAT_BUMPMAP: u16 = 0xA230;
const MAT_SPECMAP: u16 = 0xA204;
const MAT_MAPNAME: u16 = 0xA300;
const MAT_MAP_USCALE: u16 = 0xA354;
const MAT_MAP_VSCALE: u16 = 0xA356;
const MAT_MAP_UOFFSET: u16 = 0xA358;
const MAT_MAP_VOFFSET: u16 = 0xA35A;
const NAMED_OBJECT: u16 = 0x4000;
const N_TRI_OBJECT: u16 = 0x4100;
const POINT_ARRAY: u16 = 0x4110;
const FACE_ARRAY: u16 = 0x4120;
const MSH_MAT_GROUP: u16 = 0x4130;
const TEX_VERTS: u16 = 0x4140;
const MESH_MATRIX: u16 = 0x4160;

/// Cap on positions + uvs + indices produced for one file.
const MAX_OUTPUT_SCALARS: usize = 1 << 25;

/// Errors from [`TDSLoader::parse`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TdsError {
    /// A read past the end of the buffer (JS `RangeError`).
    Truncated,
    /// Structurally invalid data (JS `TypeError` or an endless loop).
    Malformed(&'static str),
    /// Output size cap exceeded.
    Limit,
    /// Building the geometry container failed.
    Geometry(crate::AttributeError),
}
impl fmt::Display for TdsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "3ds: unexpected end of data"),
            Self::Malformed(m) => write!(f, "3ds: malformed data: {m}"),
            Self::Limit => write!(f, "3ds: output size limit exceeded"),
            Self::Geometry(e) => write!(f, "3ds: geometry error: {e}"),
        }
    }
}
impl std::error::Error for TdsError {}
impl From<crate::AttributeError> for TdsError {
    fn from(e: crate::AttributeError) -> Self {
        Self::Geometry(e)
    }
}

/// Mirrors three.js `side` values used by the loader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TdsSide {
    /// `FrontSide` (MeshPhongMaterial default).
    #[default]
    Front,
    /// `DoubleSide` (MAT_TWO_SIDE).
    Double,
}

/// Mirrors three.js `blending` values used by the loader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TdsBlending {
    /// `NormalBlending` (default).
    #[default]
    Normal,
    /// `AdditiveBlending` (MAT_ADDITIVE).
    Additive,
}

/// Mirrors a texture's `colorSpace`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TdsColorSpace {
    /// `NoColorSpace` (Texture default).
    #[default]
    NoColorSpace,
    /// `SRGBColorSpace` (set on the colour map).
    Srgb,
}

/// Mirrors the `Texture` returned by the JS `readMap` (from
/// `TextureLoader.load(name)`), or the plain `{}` object it returns when no
/// MAT_MAPNAME sub-chunk is present (`name == None`). No image is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct TdsTexture {
    /// MAT_MAPNAME string; `None` for the JS `{}` placeholder.
    pub name: Option<String>,
    /// URL the JS TextureLoader would request: `(resourcePath || path) + name`.
    pub url: Option<String>,
    /// `texture.offset` (MAT_MAP_UOFFSET, MAT_MAP_VOFFSET); default `[0,0]`.
    pub offset: [f64; 2],
    /// `texture.repeat` (MAT_MAP_USCALE, MAT_MAP_VSCALE); default `[1,1]`.
    pub repeat: [f64; 2],
    /// `texture.colorSpace`.
    pub color_space: TdsColorSpace,
}
impl TdsTexture {
    fn placeholder() -> Self {
        Self {
            name: None,
            url: None,
            offset: [0.0; 2],
            repeat: [1.0; 2],
            color_space: TdsColorSpace::NoColorSpace,
        }
    }
}

/// Mirrors the r188 `MeshPhongMaterial` fields the loader sets; all other
/// fields keep three.js defaults and are not represented. Colours are linear
/// working-space RGB (three.js `Color` after `setRGB(..., SRGBColorSpace)`).
#[derive(Clone, Debug, PartialEq)]
pub struct TdsMaterial {
    pub name: String,
    /// `color`, default white.
    pub color: [f64; 3],
    /// `specular`, default `0x111111`.
    pub specular: [f64; 3],
    /// `shininess`, default 30.
    pub shininess: f64,
    /// `opacity`, default 1.
    pub opacity: f64,
    pub transparent: bool,
    pub wireframe: bool,
    /// `wireframeLinewidth`, default 1.
    pub wireframe_linewidth: f64,
    pub side: TdsSide,
    pub blending: TdsBlending,
    /// `map` (MAT_TEXMAP), colour space sRGB.
    pub map: Option<TdsTexture>,
    /// `bumpMap` (MAT_BUMPMAP).
    pub bump_map: Option<TdsTexture>,
    /// `alphaMap` (MAT_OPACMAP).
    pub alpha_map: Option<TdsTexture>,
    /// `specularMap` (MAT_SPECMAP).
    pub specular_map: Option<TdsTexture>,
}
impl Default for TdsMaterial {
    fn default() -> Self {
        let s = srgb_to_linear(f64::from(0x11u8) / 255.0);
        Self {
            name: String::new(),
            color: [1.0; 3],
            specular: [s; 3],
            shininess: 30.0,
            opacity: 1.0,
            transparent: false,
            wireframe: false,
            wireframe_linewidth: 1.0,
            side: TdsSide::Front,
            blending: TdsBlending::Normal,
            map: None,
            bump_map: None,
            alpha_map: None,
            specular_map: None,
        }
    }
}

/// Mirrors `mesh.material` after `readMesh`.
#[derive(Clone, Debug, PartialEq)]
pub enum TdsMeshMaterial {
    /// The fresh `new MeshPhongMaterial()` created by `readMesh`
    /// (equal to `TdsMaterial::default()`), when no MSH_MAT_GROUP was read.
    Default,
    /// A single shared material (the JS length-1 array collapse); index into
    /// [`TdsGroup::materials`].
    Single(usize),
    /// A material array (possibly empty); indices into [`TdsGroup::materials`].
    Array(Vec<usize>),
}

/// Mirrors a JS `Mesh` produced by `readMesh`/`readNamedObject`.
#[derive(Clone, Debug, PartialEq)]
pub struct TdsMesh {
    /// NAMED_OBJECT name.
    pub name: String,
    /// BufferGeometry: `position`, `uv`, `normal` attributes, index, groups.
    pub geometry: BufferGeometryData,
    pub material: TdsMeshMaterial,
    /// MSH_MAT_GROUP names in the order the groups were added (one per
    /// geometry group, including names whose material was not found).
    pub group_material_names: Vec<String>,
    /// MESH_MATRIX after the JS shuffle + transpose (column-major, as
    /// `Matrix4.elements`); identity if absent.
    pub matrix: [f64; 16],
    /// `mesh.position` from `matrix.decompose`.
    pub position: [f64; 3],
    /// `mesh.quaternion` (x, y, z, w) from `matrix.decompose`.
    pub quaternion: [f64; 4],
    /// `mesh.scale` from `matrix.decompose`.
    pub scale: [f64; 3],
}

/// Mirrors the JS `Group` returned by `TDSLoader.parse`.
#[derive(Clone, Debug, PartialEq)]
pub struct TdsGroup {
    /// `group.scale` (MASTER_SCALE), default `[1,1,1]`.
    pub scale: [f64; 3],
    /// Meshes in the order they were added to the group.
    pub meshes: Vec<TdsMesh>,
    /// Every MAT_ENTRY read, in file order (loader-internal in JS).
    pub materials: Vec<TdsMaterial>,
}

/// Port of r188 `TDSLoader`. Only parsing from bytes is provided; see the
/// module docs for what `load()` parts are omitted.
#[derive(Clone, Debug, Default)]
pub struct TDSLoader {
    resource_path: String,
}
impl TDSLoader {
    pub fn new() -> Self {
        Self::default()
    }
    /// `setResourcePath`: prefix for texture URLs (overrides `path`).
    pub fn set_resource_path(&mut self, path: impl Into<String>) -> &mut Self {
        self.resource_path = path.into();
        self
    }
    /// `parse(arraybuffer)` with an empty asset path.
    pub fn parse(&self, data: &[u8]) -> Result<TdsGroup, TdsError> {
        self.parse_with_path(data, "")
    }
    /// `parse(arraybuffer, path)`: `path` is used for texture URLs when no
    /// resource path is set.
    pub fn parse_with_path(&self, data: &[u8], path: &str) -> Result<TdsGroup, TdsError> {
        let tex_path = if self.resource_path.is_empty() {
            path.to_string()
        } else {
            self.resource_path.clone()
        };
        let mut p = Parser {
            data,
            tex_path,
            scale: [1.0; 3],
            materials: Vec::new(),
            by_name: HashMap::new(),
            meshes: Vec::new(),
            budget: 0,
        };
        p.read_file()?;
        Ok(TdsGroup {
            scale: p.scale,
            meshes: p.meshes,
            materials: p.materials,
        })
    }
}

struct Chunk<'a> {
    data: &'a [u8],
    id: u16,
    size: u64,
    position: u64,
    end: u64,
}
impl<'a> Chunk<'a> {
    fn new(data: &'a [u8], position: u64) -> Result<Self, TdsError> {
        let mut c = Self {
            data,
            id: 0,
            size: 0,
            position,
            end: 0,
        };
        c.id = c.read_word()?;
        c.size = u64::from(c.read_dword()?);
        c.end = position + c.size;
        Ok(c)
    }
    fn end_of_chunk(&self) -> bool {
        self.position >= self.end
    }
    fn read_chunk(&mut self) -> Result<Option<Chunk<'a>>, TdsError> {
        if self.end_of_chunk() {
            return Ok(None);
        }
        match Chunk::new(self.data, self.position) {
            Ok(next) => {
                if next.size == 0 {
                    return Err(TdsError::Malformed("zero-size chunk"));
                }
                self.position += next.size;
                Ok(Some(next))
            }
            Err(_) => Ok(None),
        }
    }
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], TdsError> {
        let start = usize::try_from(self.position).map_err(|_| TdsError::Truncated)?;
        let end = start.checked_add(N).ok_or(TdsError::Truncated)?;
        let slice = self.data.get(start..end).ok_or(TdsError::Truncated)?;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        self.position += N as u64;
        Ok(out)
    }
    fn read_byte(&mut self) -> Result<u8, TdsError> {
        Ok(self.bytes::<1>()?[0])
    }
    fn read_word(&mut self) -> Result<u16, TdsError> {
        Ok(u16::from_le_bytes(self.bytes()?))
    }
    fn read_short(&mut self) -> Result<i16, TdsError> {
        Ok(i16::from_le_bytes(self.bytes()?))
    }
    fn read_dword(&mut self) -> Result<u32, TdsError> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    /// JS `readFloat` swallows the RangeError and returns 0 without advancing.
    fn read_float(&mut self) -> f32 {
        self.bytes::<4>().map(f32::from_le_bytes).unwrap_or(0.0)
    }
    /// NUL-terminated string, one char per byte (`String.fromCharCode`).
    fn read_string(&mut self) -> Result<String, TdsError> {
        let mut s = String::new();
        let mut c = self.read_byte()?;
        while c != 0 {
            s.push(char::from(c));
            c = self.read_byte()?;
        }
        Ok(s)
    }
}

enum MatState {
    Default,
    Single(usize),
    Array(Vec<usize>),
}

struct MeshState {
    positions: Option<Vec<f32>>,
    uvs: Option<Vec<f32>>,
    index: Option<Vec<u32>>,
    groups: Vec<GeometryGroup>,
    material: MatState,
    group_names: Vec<String>,
    matrix: [f64; 16],
    position: [f64; 3],
    quaternion: [f64; 4],
    scale: [f64; 3],
}

struct Parser<'a> {
    data: &'a [u8],
    tex_path: String,
    scale: [f64; 3],
    materials: Vec<TdsMaterial>,
    by_name: HashMap<String, usize>,
    meshes: Vec<TdsMesh>,
    budget: usize,
}

impl<'a> Parser<'a> {
    fn spend(&mut self, n: usize) -> Result<(), TdsError> {
        self.budget = self
            .budget
            .checked_add(n)
            .filter(|&b| b <= MAX_OUTPUT_SCALARS)
            .ok_or(TdsError::Limit)?;
        Ok(())
    }

    fn read_file(&mut self) -> Result<(), TdsError> {
        let mut chunk = Chunk::new(self.data, 0)?;
        if chunk.id == MLIBMAGIC || chunk.id == CMAGIC || chunk.id == M3DMAGIC {
            let mut next = chunk.read_chunk()?;
            while let Some(mut n) = next {
                if n.id == M3D_VERSION {
                    let _version = n.read_dword()?;
                } else if n.id == MDATA {
                    self.read_mesh_data(&mut n)?;
                }
                next = chunk.read_chunk()?;
            }
        }
        Ok(())
    }

    fn read_mesh_data(&mut self, chunk: &mut Chunk<'a>) -> Result<(), TdsError> {
        let mut next = chunk.read_chunk()?;
        while let Some(mut n) = next {
            if n.id == MESH_VERSION {
                let _version = n.read_dword()?;
            } else if n.id == MASTER_SCALE {
                let scale = f64::from(n.read_float());
                self.scale = [scale; 3];
            } else if n.id == NAMED_OBJECT {
                self.read_named_object(&mut n)?;
            } else if n.id == MAT_ENTRY {
                self.read_material_entry(&mut n)?;
            }
            next = chunk.read_chunk()?;
        }
        Ok(())
    }

    fn read_named_object(&mut self, chunk: &mut Chunk<'a>) -> Result<(), TdsError> {
        let name = chunk.read_string()?;
        let mut next = chunk.read_chunk()?;
        while let Some(mut n) = next {
            if n.id == N_TRI_OBJECT {
                let mut mesh = self.read_mesh(&mut n)?;
                mesh.name = name.clone();
                self.meshes.push(mesh);
            }
            next = chunk.read_chunk()?;
        }
        Ok(())
    }

    fn read_material_entry(&mut self, chunk: &mut Chunk<'a>) -> Result<(), TdsError> {
        let mut next = chunk.read_chunk()?;
        let mut material = TdsMaterial::default();
        while let Some(mut n) = next {
            match n.id {
                MAT_NAME => material.name = n.read_string()?,
                MAT_WIRE => material.wireframe = true,
                MAT_WIRE_SIZE => material.wireframe_linewidth = f64::from(n.read_byte()?),
                MAT_TWO_SIDE => material.side = TdsSide::Double,
                MAT_ADDITIVE => material.blending = TdsBlending::Additive,
                MAT_DIFFUSE => material.color = read_color(&mut n)?,
                MAT_SPECULAR => material.specular = read_color(&mut n)?,
                MAT_AMBIENT => material.color = read_color(&mut n)?,
                MAT_SHININESS => {
                    let shininess = read_percentage(&mut n)?;
                    material.shininess = shininess * 100.0;
                }
                MAT_TRANSPARENCY => {
                    let transparency = read_percentage(&mut n)?;
                    material.opacity = 1.0 - transparency;
                    material.transparent = material.opacity < 1.0;
                }
                MAT_TEXMAP => {
                    let mut map = self.read_map(&mut n)?;
                    map.color_space = TdsColorSpace::Srgb;
                    material.map = Some(map);
                }
                MAT_BUMPMAP => material.bump_map = Some(self.read_map(&mut n)?),
                MAT_OPACMAP => material.alpha_map = Some(self.read_map(&mut n)?),
                MAT_SPECMAP => material.specular_map = Some(self.read_map(&mut n)?),
                _ => {}
            }
            next = chunk.read_chunk()?;
        }
        // in 3ds Max, a diffuse map replaces the diffuse color instead of being multiplied by it
        if material.map.is_some() {
            material.color = [1.0; 3];
        }
        let index = self.materials.len();
        self.by_name.insert(material.name.clone(), index);
        self.materials.push(material);
        Ok(())
    }

    fn read_mesh(&mut self, chunk: &mut Chunk<'a>) -> Result<TdsMesh, TdsError> {
        let mut next = chunk.read_chunk()?;
        let mut m = MeshState {
            positions: None,
            uvs: None,
            index: None,
            groups: Vec::new(),
            material: MatState::Default,
            group_names: Vec::new(),
            matrix: IDENTITY,
            position: [0.0; 3],
            quaternion: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        };
        while let Some(mut n) = next {
            if n.id == POINT_ARRAY {
                let points = usize::from(n.read_word()?);
                self.spend(points * 3)?;
                let mut vertices = Vec::with_capacity(points * 3);
                for _ in 0..points {
                    vertices.push(n.read_float());
                    vertices.push(n.read_float());
                    vertices.push(n.read_float());
                }
                m.positions = Some(vertices);
            } else if n.id == FACE_ARRAY {
                self.read_face_array(&mut n, &mut m)?;
            } else if n.id == TEX_VERTS {
                let texels = usize::from(n.read_word()?);
                self.spend(texels * 2)?;
                let mut uvs = Vec::with_capacity(texels * 2);
                for _ in 0..texels {
                    uvs.push(n.read_float());
                    uvs.push(n.read_float());
                }
                m.uvs = Some(uvs);
            } else if n.id == MESH_MATRIX {
                let mut values = [0.0f64; 12];
                for v in &mut values {
                    *v = f64::from(n.read_float());
                }
                let mut e = [0.0f64; 16];
                // X Line
                e[0] = values[0];
                e[1] = values[6];
                e[2] = values[3];
                e[3] = values[9];
                // Y Line
                e[4] = values[2];
                e[5] = values[8];
                e[6] = values[5];
                e[7] = values[11];
                // Z Line
                e[8] = values[1];
                e[9] = values[7];
                e[10] = values[4];
                e[11] = values[10];
                // W Line
                e[12] = 0.0;
                e[13] = 0.0;
                e[14] = 0.0;
                e[15] = 1.0;
                let matrix = transpose(e);
                let inverse = invert(matrix);
                if let Some(p) = m.positions.as_mut() {
                    apply_matrix4(p, &inverse);
                }
                let (pos, quat, scale) = decompose(&matrix);
                m.matrix = matrix;
                m.position = pos;
                m.quaternion = quat;
                m.scale = scale;
            }
            next = chunk.read_chunk()?;
        }
        finish_mesh(m)
    }

    fn read_face_array(
        &mut self,
        chunk: &mut Chunk<'a>,
        m: &mut MeshState,
    ) -> Result<(), TdsError> {
        let faces = usize::from(chunk.read_word()?);
        self.spend(faces * 3)?;
        let mut index = Vec::with_capacity(faces * 3);
        for _ in 0..faces {
            index.push(u32::from(chunk.read_word()?));
            index.push(u32::from(chunk.read_word()?));
            index.push(u32::from(chunk.read_word()?));
            chunk.read_word()?; // visibility
        }
        m.index = Some(index);

        // The rest of the FACE_ARRAY chunk is subchunks
        let mut material_index = 0usize;
        let mut start = 0usize;
        while !chunk.end_of_chunk() {
            let mut sub = chunk
                .read_chunk()?
                .ok_or(TdsError::Malformed("unreadable face array sub-chunk"))?;
            if sub.id == MSH_MAT_GROUP {
                let (name, face_count) = read_material_group(&mut sub)?;
                let count = face_count * 3; // assuming successive indices
                m.groups.push(GeometryGroup {
                    start,
                    count,
                    material_index,
                });
                start += count;
                material_index += 1;
                if !matches!(m.material, MatState::Array(_)) {
                    m.material = MatState::Array(Vec::new());
                }
                if let (Some(&found), MatState::Array(list)) =
                    (self.by_name.get(&name), &mut m.material)
                {
                    list.push(found);
                }
                m.group_names.push(name);
            }
        }
        if let MatState::Array(list) = &m.material {
            if list.len() == 1 {
                m.material = MatState::Single(list[0]); // for backwards compatibility
            }
        }
        Ok(())
    }

    fn read_map(&mut self, chunk: &mut Chunk<'a>) -> Result<TdsTexture, TdsError> {
        let mut next = chunk.read_chunk()?;
        let mut texture = TdsTexture::placeholder();
        while let Some(mut n) = next {
            match n.id {
                MAT_MAPNAME => {
                    let name = n.read_string()?;
                    texture = TdsTexture {
                        url: Some(format!("{}{}", self.tex_path, name)),
                        name: Some(name),
                        offset: [0.0; 2],
                        repeat: [1.0; 2],
                        color_space: TdsColorSpace::NoColorSpace,
                    };
                }
                MAT_MAP_UOFFSET => *texture_param(&mut texture)?.0 = f64::from(n.read_float()),
                MAT_MAP_VOFFSET => *texture_param(&mut texture)?.1 = f64::from(n.read_float()),
                MAT_MAP_USCALE => *texture_param(&mut texture)?.2 = f64::from(n.read_float()),
                MAT_MAP_VSCALE => *texture_param(&mut texture)?.3 = f64::from(n.read_float()),
                _ => {}
            }
            next = chunk.read_chunk()?;
        }
        Ok(texture)
    }
}

/// Access (offset.x, offset.y, repeat.x, repeat.y); JS throws a TypeError on
/// the `{}` placeholder.
fn texture_param(t: &mut TdsTexture) -> Result<(&mut f64, &mut f64, &mut f64, &mut f64), TdsError> {
    if t.name.is_none() {
        return Err(TdsError::Malformed("texture parameter before MAT_MAPNAME"));
    }
    let [ox, oy] = &mut t.offset;
    let [rx, ry] = &mut t.repeat;
    Ok((ox, oy, rx, ry))
}

fn read_material_group(chunk: &mut Chunk<'_>) -> Result<(String, usize), TdsError> {
    let name = chunk.read_string()?;
    let num_faces = usize::from(chunk.read_word()?);
    for _ in 0..num_faces {
        chunk.read_word()?;
    }
    Ok((name, num_faces))
}

fn read_color(chunk: &mut Chunk<'_>) -> Result<[f64; 3], TdsError> {
    let mut sub = chunk
        .read_chunk()?
        .ok_or(TdsError::Malformed("missing color sub-chunk"))?;
    if sub.id == COLOR_24 || sub.id == LIN_COLOR_24 {
        let r = f64::from(sub.read_byte()?);
        let g = f64::from(sub.read_byte()?);
        let b = f64::from(sub.read_byte()?);
        Ok([
            srgb_to_linear(r / 255.0),
            srgb_to_linear(g / 255.0),
            srgb_to_linear(b / 255.0),
        ])
    } else if sub.id == COLOR_F || sub.id == LIN_COLOR_F {
        let r = f64::from(sub.read_float());
        let g = f64::from(sub.read_float());
        let b = f64::from(sub.read_float());
        Ok([srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)])
    } else {
        Ok([1.0; 3]) // new Color()
    }
}

fn read_percentage(chunk: &mut Chunk<'_>) -> Result<f64, TdsError> {
    let mut sub = chunk
        .read_chunk()?
        .ok_or(TdsError::Malformed("missing percentage sub-chunk"))?;
    match sub.id {
        INT_PERCENTAGE => Ok(f64::from(sub.read_short()?) / 100.0),
        FLOAT_PERCENTAGE => Ok(f64::from(sub.read_float())),
        _ => Ok(0.0),
    }
}

/// three.js `SRGBToLinear`.
fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.0773993808
    } else {
        (c * 0.9478672986 + 0.0521327014).powf(2.4)
    }
}

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn transpose(e: [f64; 16]) -> [f64; 16] {
    std::array::from_fn(|i| e[(i % 4) * 4 + i / 4])
}

/// three.js `Matrix4.invert` (zero matrix when the determinant is 0).
fn invert(te: [f64; 16]) -> [f64; 16] {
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

/// three.js `Matrix4.determinant`.
fn determinant(te: &[f64; 16]) -> f64 {
    let (n11, n12, n13, n14) = (te[0], te[4], te[8], te[12]);
    let (n21, n22, n23, n24) = (te[1], te[5], te[9], te[13]);
    let (n31, n32, n33, n34) = (te[2], te[6], te[10], te[14]);
    let (n41, n42, n43, n44) = (te[3], te[7], te[11], te[15]);
    n41 * (n14 * n23 * n32 - n13 * n24 * n32 - n14 * n22 * n33 + n12 * n24 * n33 + n13 * n22 * n34
        - n12 * n23 * n34)
        + n42
            * (n11 * n23 * n34 - n11 * n24 * n33 + n14 * n21 * n33 - n13 * n21 * n34
                + n13 * n24 * n31
                - n14 * n23 * n31)
        + n43
            * (n11 * n24 * n32 - n11 * n22 * n34 - n14 * n21 * n32
                + n12 * n21 * n34
                + n14 * n22 * n31
                - n12 * n24 * n31)
        + n44
            * (-n13 * n22 * n31 - n11 * n23 * n32 + n11 * n22 * n33 + n13 * n21 * n32
                - n12 * n21 * n33
                + n12 * n23 * n31)
}

/// three.js `Matrix4.decompose` + `Quaternion.setFromRotationMatrix`.
fn decompose(te: &[f64; 16]) -> ([f64; 3], [f64; 4], [f64; 3]) {
    let len = |a: f64, b: f64, c: f64| (a * a + b * b + c * c).sqrt();
    let mut sx = len(te[0], te[1], te[2]);
    let sy = len(te[4], te[5], te[6]);
    let sz = len(te[8], te[9], te[10]);
    if determinant(te) < 0.0 {
        sx = -sx;
    }
    let position = [te[12], te[13], te[14]];
    let mut m = *te;
    let (ix, iy, iz) = (1.0 / sx, 1.0 / sy, 1.0 / sz);
    for i in 0..3 {
        m[i] *= ix;
        m[4 + i] *= iy;
        m[8 + i] *= iz;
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

/// `BufferAttribute.applyMatrix4` on an f32 position array (`Vector3.applyMatrix4`).
fn apply_matrix4(p: &mut [f32], e: &[f64; 16]) {
    for v in p.as_chunks_mut::<3>().0 {
        let (x, y, z) = (f64::from(v[0]), f64::from(v[1]), f64::from(v[2]));
        let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
        v[0] = ((e[0] * x + e[4] * y + e[8] * z + e[12]) * w) as f32;
        v[1] = ((e[1] * x + e[5] * y + e[9] * z + e[13]) * w) as f32;
        v[2] = ((e[2] * x + e[6] * y + e[10] * z + e[14]) * w) as f32;
    }
}

/// three.js `BufferGeometry.computeVertexNormals` + `normalizeNormals`.
/// Out-of-range vertex reads yield NaN and out-of-range writes are ignored,
/// like JS typed arrays.
fn compute_vertex_normals(pos: &[f32], index: Option<&[u32]>) -> Vec<f32> {
    let count = pos.len() / 3;
    let mut normal = vec![0.0f32; count * 3];
    let read = |a: &[f32], i: usize| -> [f64; 3] {
        if i < count {
            [
                f64::from(a[i * 3]),
                f64::from(a[i * 3 + 1]),
                f64::from(a[i * 3 + 2]),
            ]
        } else {
            [f64::NAN; 3]
        }
    };
    let face = |pa: [f64; 3], pb: [f64; 3], pc: [f64; 3]| -> [f64; 3] {
        let cb = [pc[0] - pb[0], pc[1] - pb[1], pc[2] - pb[2]];
        let ab = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
        [
            cb[1] * ab[2] - cb[2] * ab[1],
            cb[2] * ab[0] - cb[0] * ab[2],
            cb[0] * ab[1] - cb[1] * ab[0],
        ]
    };
    let write = |n: &mut [f32], i: usize, v: [f64; 3]| {
        if i < count {
            n[i * 3] = v[0] as f32;
            n[i * 3 + 1] = v[1] as f32;
            n[i * 3 + 2] = v[2] as f32;
        }
    };
    match index {
        Some(idx) => {
            let mut i = 0;
            while i < idx.len() {
                let get = |k: usize| idx.get(k).map_or(usize::MAX, |&v| v as usize);
                let (va, vb, vc) = (get(i), get(i + 1), get(i + 2));
                let cb = face(read(pos, va), read(pos, vb), read(pos, vc));
                for v in [va, vb, vc] {
                    let n = read(&normal, v);
                    write(&mut normal, v, [n[0] + cb[0], n[1] + cb[1], n[2] + cb[2]]);
                }
                i += 3;
            }
        }
        None => {
            let mut i = 0;
            while i < count {
                let cb = face(read(pos, i), read(pos, i + 1), read(pos, i + 2));
                write(&mut normal, i, cb);
                write(&mut normal, i + 1, cb);
                write(&mut normal, i + 2, cb);
                i += 3;
            }
        }
    }
    for v in normal.as_chunks_mut::<3>().0 {
        let (x, y, z) = (f64::from(v[0]), f64::from(v[1]), f64::from(v[2]));
        let l = (x * x + y * y + z * z).sqrt();
        let l = if l == 0.0 || l.is_nan() { 1.0 } else { l }; // `length() || 1`
        let s = 1.0 / l;
        v[0] = (x * s) as f32;
        v[1] = (y * s) as f32;
        v[2] = (z * s) as f32;
    }
    normal
}

fn finish_mesh(m: MeshState) -> Result<TdsMesh, TdsError> {
    let mut geometry = BufferGeometryData::new();
    let normals = m
        .positions
        .as_deref()
        .map(|p| compute_vertex_normals(p, m.index.as_deref()));
    if let Some(p) = m.positions {
        geometry.attributes.insert(
            "position".into(),
            AttributeData::from(BufferAttribute::new(p, 3, false)?),
        );
    }
    if let Some(uv) = m.uvs {
        geometry.attributes.insert(
            "uv".into(),
            AttributeData::from(BufferAttribute::new(uv, 2, false)?),
        );
    }
    if let Some(n) = normals {
        geometry.attributes.insert(
            "normal".into(),
            AttributeData::from(BufferAttribute::new(n, 3, false)?),
        );
    }
    geometry.index = m.index;
    geometry.groups = m.groups;
    let material = match m.material {
        MatState::Default => TdsMeshMaterial::Default,
        MatState::Single(i) => TdsMeshMaterial::Single(i),
        MatState::Array(v) => TdsMeshMaterial::Array(v),
    };
    Ok(TdsMesh {
        name: "mesh".into(),
        geometry,
        material,
        group_material_names: m.group_names,
        matrix: m.matrix,
        position: m.position,
        quaternion: m.quaternion,
        scale: m.scale,
    })
}
