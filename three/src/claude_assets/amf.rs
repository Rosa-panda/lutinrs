//! AMF (Additive Manufacturing File) loader.
//!
//! Reference: Three.js r188 `examples/jsm/loaders/AMFLoader.js`
//! (commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391, blob path
//! `examples/jsm/loaders/AMFLoader.js`). Source-level translation of
//! `AMFLoader.parse`.
//!
//! Ported:
//! - `loadDocument`: `PK` magic detection, unzip (via
//!   [`crate::claude_assets::archive::unzip`] in place of fflate
//!   `unzipSync`), first entry whose lower-cased name ends in `.amf`
//!   (otherwise the last entry, as the JS `for..in` leaves `file` at the
//!   last key), UTF-8 decode, XML parse (via [`crate::claude_assets::xml`]
//!   in place of `DOMParser`), `amf` root check.
//! - `loadDocumentScale`: `unit` attribute, lower-cased, the five known
//!   units, default millimeter / 1.0.
//! - `loadMaterials`, `loadColor`: `metadata type="name"`, `color`
//!   `r/g/b/a` (parseFloat), MeshPhongMaterial record with `flatShading`,
//!   sRGB color converted to linear as `Color.setRGB(..., SRGBColorSpace)`
//!   does, `transparent`/`opacity` when `a !== 1`.
//! - `loadMeshVolume`: `materialid`, `metadata type="name"`, `triangle`
//!   `v1/v2/v3`.
//! - `loadMeshVertices`: `vertex` `coordinates x/y/z` and `normal
//!   nx/ny/nz`.
//! - `loadObject`: `metadata type="name"`, object `color`, `mesh` with
//!   `vertices` (concatenated) and `volume` children.
//! - Top level: `metadata` name/author, `material`, `object` maps
//!   (insertion order, later duplicates replace the value in place as a JS
//!   `Map.set` does), default material (`__DEFAULT`, `0xaaaaff`,
//!   flat shading), per object a Group, per mesh a cloned default material
//!   when the object has a color, per volume one Mesh with the volume's
//!   triangle index, cloned position/normal attributes, the material of
//!   `materialid` when known, and `geometry.scale(s, s, s)`.
//!
//! Extras not in r188 (the JS says "No constellation support (yet)" and
//! never reads vertex colors). They are parsed as data only and are not
//! applied to the output hierarchy:
//! - `constellation` / `instance` records (`objectid`, `deltax/y/z`,
//!   `rx/ry/rz`) in [`AmfGroup::constellations`].
//! - per-vertex `color` (`r/g/b/a`) in [`AmfMeshNode::vertex_colors`]
//!   (raw values, not set as a geometry attribute).
//!
//! Not ported: `load()` / `FileLoader` / manager / URL handling (only
//! `parse` from bytes), `console.log` output.
//!
//! Known deviations:
//! - Zip entries come from a sorted map, so when several entries end in
//!   `.amf` (or none does) the chosen entry follows sorted name order, not
//!   archive order.
//! - Where the JS would throw a TypeError (missing `id`, missing
//!   `x/y/z/nx/ny/nz/v1/v2/v3` children, zip failure, non-AMF root) this
//!   returns [`AmfError`]. Where the JS returns `null` from `loadDocument`
//!   and then throws in `loadDocumentScale`, this returns an error too.
//! - `getElementsByTagName` is approximated by a pre-order search on the
//!   exact qualified tag name.
//! - Vertex/index strings use JS `ToNumber` semantics (as the
//!   `Float32BufferAttribute`/`setIndex` typed-array conversion does); the
//!   index is stored as `u32` after the Uint16/Uint32 wrap chosen by
//!   `arrayNeedsUint32`.
//! - Materials are plain records; the JS `material.clone()` per mesh is a
//!   value copy here.
use super::archive::{self, ArchiveError};
use super::xml::{self, XmlElement, XmlError};
use crate::{AttributeError, BufferAttribute, BufferGeometryData, Color, ColorSpace};
use std::fmt;

/// `Loader.DEFAULT_MATERIAL_NAME` in r188.
pub const DEFAULT_MATERIAL_NAME: &str = "__DEFAULT";

#[derive(Clone, Debug, PartialEq)]
pub enum AmfError {
    Truncated,
    Malformed(&'static str),
    Unsupported(&'static str),
    Limit,
    Archive(ArchiveError),
    Xml(XmlError),
    Attribute(AttributeError),
}
impl fmt::Display for AmfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AMF error: {self:?}")
    }
}
impl std::error::Error for AmfError {}
impl From<ArchiveError> for AmfError {
    fn from(e: ArchiveError) -> Self {
        Self::Archive(e)
    }
}
impl From<XmlError> for AmfError {
    fn from(e: XmlError) -> Self {
        Self::Xml(e)
    }
}
impl From<AttributeError> for AmfError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// Mirrors the r188 `MeshPhongMaterial` fields AMFLoader sets.
/// `color` is linear (working color space), as `Color.setRGB(r, g, b,
/// SRGBColorSpace)` and `new MeshPhongMaterial({ color: 0xaaaaff })` store it.
#[derive(Clone, Debug, PartialEq)]
pub struct AmfMaterial {
    pub name: String,
    pub color: Color,
    pub flat_shading: bool,
    pub transparent: bool,
    pub opacity: f32,
}
impl AmfMaterial {
    fn phong(name: &str, color: Color) -> Self {
        Self {
            name: name.to_owned(),
            color,
            flat_shading: true,
            transparent: false,
            opacity: 1.0,
        }
    }
}

/// Mirrors one r188 `Mesh(newGeometry, material.clone())` per AMF volume.
#[derive(Clone, Debug, PartialEq)]
pub struct AmfMeshNode {
    /// `Mesh.name` (never set by the JS, so always empty).
    pub name: String,
    pub geometry: BufferGeometryData,
    pub material: AmfMaterial,
    /// Extra (not on the JS Mesh): the volume's `metadata type="name"`.
    pub volume_name: String,
    /// Extra (not on the JS Mesh): the volume's `materialid` attribute.
    pub material_id: Option<String>,
    /// Extra, not read by r188: raw per-vertex `color` r/g/b/a of the
    /// parent mesh, in vertex order, when any vertex carried one (missing
    /// ones are white). Not set as a geometry attribute.
    pub vertex_colors: Option<Vec<[f32; 4]>>,
}

/// Mirrors the per-object r188 `Group` (`newObject`).
#[derive(Clone, Debug, PartialEq)]
pub struct AmfObjectGroup {
    /// `part.name || ''` (defaults to `amfobject`).
    pub name: String,
    /// Extra: the AMF object `id` (key of the JS `amfObjects` map).
    pub id: String,
    pub children: Vec<AmfMeshNode>,
}

/// Extra, not in r188: one constellation `instance`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmfInstance {
    pub object_id: Option<String>,
    pub delta: [f64; 3],
    /// Degrees, as written in the file (`rx`, `ry`, `rz`).
    pub rotation: [f64; 3],
}

/// Extra, not in r188: one `constellation` element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmfConstellation {
    pub id: Option<String>,
    pub instances: Vec<AmfInstance>,
}

/// Mirrors the returned r188 `Group` (`sceneObject`).
#[derive(Clone, Debug, PartialEq)]
pub struct AmfGroup {
    pub name: String,
    /// `userData.author`.
    pub author: String,
    /// `userData.loader` (always `"AMF"`).
    pub loader: String,
    /// Unit scale applied to every geometry.
    pub scale: f32,
    pub children: Vec<AmfObjectGroup>,
    /// Extra, not applied (see module docs).
    pub constellations: Vec<AmfConstellation>,
}

/// r188 `AMFLoader`. Only `parse` from bytes is provided.
#[derive(Clone, Copy, Debug, Default)]
pub struct AMFLoader;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rgba {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}
const WHITE: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

struct Volume {
    name: String,
    triangles: Vec<String>,
    material_id: Option<String>,
}
struct MeshData {
    vertices: Vec<String>,
    normals: Vec<String>,
    colors: Vec<Option<Rgba>>,
    volumes: Vec<Volume>,
    color: Option<Rgba>,
}
struct ObjectData {
    name: String,
    meshes: Vec<MeshData>,
}

impl AMFLoader {
    pub fn new() -> Self {
        Self
    }

    /// `AMFLoader.parse(data)`.
    pub fn parse(&self, data: &[u8]) -> Result<AmfGroup, AmfError> {
        let root = load_document(data)?;
        let mut amf_name = String::new();
        let mut amf_author = String::new();
        let amf_scale = load_document_scale(&root);
        let mut amf_materials: Vec<(String, AmfMaterial)> = Vec::new();
        let mut amf_objects: Vec<(String, ObjectData)> = Vec::new();
        let mut constellations = Vec::new();

        for child in root.elements() {
            if child.name == "metadata" {
                if let Some(t) = child.attr("type") {
                    if t == "name" {
                        amf_name = child.text();
                    } else if t == "author" {
                        amf_author = child.text();
                    }
                }
            } else if child.name == "material" {
                let (id, material) = load_materials(child)?;
                map_set(&mut amf_materials, id, material);
            } else if child.name == "object" {
                let (id, obj) = load_object(child)?;
                map_set(&mut amf_objects, id, obj);
            } else if child.name == "constellation" {
                constellations.push(load_constellation(child));
            }
        }

        let default_material = AmfMaterial::phong(DEFAULT_MATERIAL_NAME, Color::hex(0xaaaaff));
        let mut scene = AmfGroup {
            name: amf_name,
            author: amf_author,
            loader: "AMF".to_owned(),
            scale: amf_scale,
            children: Vec::new(),
            constellations,
        };

        for (id, part) in &amf_objects {
            let mut new_object = AmfObjectGroup {
                name: part.name.clone(),
                id: id.clone(),
                children: Vec::new(),
            };
            for mesh in &part.meshes {
                let mut obj_default_material = default_material.clone();
                let vertices = to_f32_attribute(&mesh.vertices, amf_scale, false)?;
                let normals = if mesh.normals.is_empty() {
                    None
                } else {
                    Some(to_f32_attribute(&mesh.normals, 1.0, true)?)
                };
                if let Some(color) = mesh.color {
                    obj_default_material.color =
                        Color::from_rgb(color.r, color.g, color.b, ColorSpace::Srgb);
                    if color.a != 1.0 {
                        obj_default_material.transparent = true;
                        obj_default_material.opacity = color.a;
                    }
                }
                let vertex_colors = if mesh.colors.iter().any(Option::is_some) {
                    Some(
                        mesh.colors
                            .iter()
                            .map(|c| c.unwrap_or(WHITE))
                            .map(|c| [c.r, c.g, c.b, c.a])
                            .collect(),
                    )
                } else {
                    None
                };
                for volume in &mesh.volumes {
                    let mut geometry = BufferGeometryData::new();
                    geometry.set_index(Some(to_index(&volume.triangles)))?;
                    // `geometry.scale(s, s, s)` is folded into the cloned
                    // attributes: positions are multiplied by the scale and
                    // normals are re-normalized by `applyNormalMatrix`.
                    geometry.set_attribute(
                        "position",
                        BufferAttribute::new(vertices.clone(), 3, false)?,
                    )?;
                    if let Some(n) = &normals {
                        geometry
                            .set_attribute("normal", BufferAttribute::new(n.clone(), 3, false)?)?;
                    }
                    let material = volume
                        .material_id
                        .as_ref()
                        .and_then(|id| amf_materials.iter().find(|(k, _)| k == id))
                        .map_or_else(|| obj_default_material.clone(), |(_, m)| m.clone());
                    new_object.children.push(AmfMeshNode {
                        name: String::new(),
                        geometry,
                        material,
                        volume_name: volume.name.clone(),
                        material_id: volume.material_id.clone(),
                        vertex_colors: vertex_colors.clone(),
                    });
                }
            }
            scene.children.push(new_object);
        }
        Ok(scene)
    }
}

fn map_set<V>(map: &mut Vec<(String, V)>, key: String, value: V) {
    if let Some(slot) = map.iter_mut().find(|(k, _)| *k == key) {
        slot.1 = value;
    } else {
        map.push((key, value));
    }
}

fn load_document(data: &[u8]) -> Result<XmlElement, AmfError> {
    let text = if data.len() >= 2 && &data[..2] == b"PK" {
        let zip = archive::unzip(data, archive::MAX_INFLATED)?;
        let chosen = zip
            .iter()
            .find(|(name, _)| name.to_lowercase().ends_with(".amf"))
            .or_else(|| zip.iter().next_back())
            .ok_or(AmfError::Malformed("empty zip archive"))?;
        archive::decode_text(chosen.1)
    } else if data.len() < 2 {
        // `view.getUint8(1)` throws on shorter input.
        return Err(AmfError::Truncated);
    } else {
        archive::decode_text(data)
    };
    let root = xml::parse(&text)?;
    if root.name.to_lowercase() != "amf" {
        return Err(AmfError::Malformed("no AMF document found"));
    }
    Ok(root)
}

fn load_document_scale(root: &XmlElement) -> f32 {
    let unit = root
        .attr("unit")
        .map_or_else(|| "millimeter".to_owned(), str::to_lowercase);
    match unit.as_str() {
        "millimeter" => 1.0,
        "inch" => 25.4,
        "feet" => 304.8,
        "meter" => 1000.0,
        "micron" => 0.001,
        _ => 1.0,
    }
}

fn load_materials(node: &XmlElement) -> Result<(String, AmfMaterial), AmfError> {
    let mut mat_name = "AMF Material".to_owned();
    let mat_id = node
        .attr("id")
        .ok_or(AmfError::Malformed("material without id"))?
        .to_owned();
    let mut color = WHITE;
    for el in node.elements() {
        if el.name == "metadata" && el.attr("type").is_some() {
            if el.attr("type") == Some("name") {
                mat_name = el.text();
            }
        } else if el.name == "color" {
            color = load_color(el);
        }
    }
    let mut material = AmfMaterial::phong(
        &mat_name,
        Color::from_rgb(color.r, color.g, color.b, ColorSpace::Srgb),
    );
    if color.a != 1.0 {
        material.transparent = true;
        material.opacity = color.a;
    }
    Ok((mat_id, material))
}

fn load_color(node: &XmlElement) -> Rgba {
    let mut color = WHITE;
    for el in node.elements() {
        let v = || js_parse_float(&el.text()) as f32;
        match el.name.as_str() {
            "r" => color.r = v(),
            "g" => color.g = v(),
            "b" => color.b = v(),
            "a" => color.a = v(),
            _ => {}
        }
    }
    color
}

fn first_descendant<'a>(node: &'a XmlElement, name: &str) -> Option<&'a XmlElement> {
    for e in node.elements() {
        if e.name == name {
            return Some(e);
        }
        if let Some(found) = first_descendant(e, name) {
            return Some(found);
        }
    }
    None
}

/// `node.getElementsByTagName(name)[0].textContent`; the JS throws when absent.
fn tag_text(node: &XmlElement, name: &str, what: &'static str) -> Result<String, AmfError> {
    first_descendant(node, name)
        .map(XmlElement::text)
        .ok_or(AmfError::Malformed(what))
}

fn load_mesh_volume(node: &XmlElement) -> Result<Volume, AmfError> {
    let mut volume = Volume {
        name: String::new(),
        triangles: Vec::new(),
        material_id: node.attr("materialid").map(str::to_owned),
    };
    for el in node.elements() {
        if el.name == "metadata" {
            if el.attr("type") == Some("name") {
                volume.name = el.text();
            }
        } else if el.name == "triangle" {
            volume
                .triangles
                .push(tag_text(el, "v1", "triangle without v1")?);
            volume
                .triangles
                .push(tag_text(el, "v2", "triangle without v2")?);
            volume
                .triangles
                .push(tag_text(el, "v3", "triangle without v3")?);
        }
    }
    Ok(volume)
}

struct Vertices {
    vertices: Vec<String>,
    normals: Vec<String>,
    colors: Vec<Option<Rgba>>,
}

fn load_mesh_vertices(node: &XmlElement) -> Result<Vertices, AmfError> {
    let mut out = Vertices {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
    };
    for vertex in node.elements() {
        if vertex.name != "vertex" {
            continue;
        }
        let mut color = None;
        for v in vertex.elements() {
            if v.name == "coordinates" {
                out.vertices
                    .push(tag_text(v, "x", "coordinates without x")?);
                out.vertices
                    .push(tag_text(v, "y", "coordinates without y")?);
                out.vertices
                    .push(tag_text(v, "z", "coordinates without z")?);
            } else if v.name == "normal" {
                out.normals.push(tag_text(v, "nx", "normal without nx")?);
                out.normals.push(tag_text(v, "ny", "normal without ny")?);
                out.normals.push(tag_text(v, "nz", "normal without nz")?);
            } else if v.name == "color" {
                // Extra: r188 ignores per-vertex colors.
                color = Some(load_color(v));
            }
        }
        out.colors.push(color);
    }
    Ok(out)
}

fn load_object(node: &XmlElement) -> Result<(String, ObjectData), AmfError> {
    let obj_id = node
        .attr("id")
        .ok_or(AmfError::Malformed("object without id"))?
        .to_owned();
    let mut loaded = ObjectData {
        name: "amfobject".to_owned(),
        meshes: Vec::new(),
    };
    let mut curr_color = None;
    for el in node.elements() {
        if el.name == "metadata" {
            if el.attr("type") == Some("name") {
                loaded.name = el.text();
            }
        } else if el.name == "color" {
            curr_color = Some(load_color(el));
        } else if el.name == "mesh" {
            let mut mesh = MeshData {
                vertices: Vec::new(),
                normals: Vec::new(),
                colors: Vec::new(),
                volumes: Vec::new(),
                color: curr_color,
            };
            for m in el.elements() {
                if m.name == "vertices" {
                    let v = load_mesh_vertices(m)?;
                    mesh.normals.extend(v.normals);
                    mesh.vertices.extend(v.vertices);
                    mesh.colors.extend(v.colors);
                } else if m.name == "volume" {
                    mesh.volumes.push(load_mesh_volume(m)?);
                }
            }
            loaded.meshes.push(mesh);
        }
    }
    Ok((obj_id, loaded))
}

fn load_constellation(node: &XmlElement) -> AmfConstellation {
    let mut out = AmfConstellation {
        id: node.attr("id").map(str::to_owned),
        instances: Vec::new(),
    };
    for inst in node.elements().filter(|e| e.name == "instance") {
        let mut instance = AmfInstance {
            object_id: inst.attr("objectid").map(str::to_owned),
            ..Default::default()
        };
        for c in inst.elements() {
            let v = js_parse_float(&c.text());
            match c.name.as_str() {
                "deltax" => instance.delta[0] = v,
                "deltay" => instance.delta[1] = v,
                "deltaz" => instance.delta[2] = v,
                "rx" => instance.rotation[0] = v,
                "ry" => instance.rotation[1] = v,
                "rz" => instance.rotation[2] = v,
                _ => {}
            }
        }
        out.instances.push(instance);
    }
    out
}

/// `new Float32BufferAttribute(strings, 3)` followed by the effect of
/// `geometry.scale(s, s, s)` on that attribute. For normals (`normalize`)
/// the normal matrix of a uniform scale reduces to re-normalization.
fn to_f32_attribute(values: &[String], scale: f32, normalize: bool) -> Result<Vec<f32>, AmfError> {
    let mut out: Vec<f32> = values.iter().map(|s| js_to_number(s) as f32).collect();
    if !out.len().is_multiple_of(3) {
        // Float32BufferAttribute tolerates a partial item; the crate
        // attribute does not.
        return Err(AmfError::Malformed(
            "vertex component count not a multiple of 3",
        ));
    }
    if normalize {
        for n in out.as_chunks_mut::<3>().0 {
            let (x, y, z) = (f64::from(n[0]), f64::from(n[1]), f64::from(n[2]));
            let len = (x * x + y * y + z * z).sqrt();
            let d = if len == 0.0 || len.is_nan() { 1.0 } else { len };
            n[0] = (x / d) as f32;
            n[1] = (y / d) as f32;
            n[2] = (z / d) as f32;
        }
    } else if scale != 1.0 {
        for v in &mut out {
            *v = (f64::from(*v) * f64::from(scale)) as f32;
        }
    }
    Ok(out)
}

/// `BufferGeometry.setIndex(array)`: Uint16 unless some value `>= 65535`.
fn to_index(values: &[String]) -> Vec<u32> {
    let numbers: Vec<f64> = values.iter().map(|s| js_to_number(s)).collect();
    let needs32 = numbers.iter().any(|&n| n >= 65535.0);
    numbers
        .into_iter()
        .map(|n| {
            let v = js_to_uint32(n);
            if needs32 {
                v
            } else {
                v & 0xffff
            }
        })
        .collect()
}

// ---- JS number conversion helpers (shared with the 3MF port) ----

fn decimal_prefix_len(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if s[i..].starts_with("Infinity") {
        return i + 8;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if digits > 0 || j > f {
            digits += j - f;
            i = j;
        }
    }
    if digits == 0 {
        return 0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let e = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > e {
            i = j;
        }
    }
    i
}

fn parse_decimal(s: &str) -> f64 {
    let (neg, body) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let v = if body == "Infinity" {
        f64::INFINITY
    } else {
        body.parse::<f64>().unwrap_or(f64::NAN)
    };
    if neg {
        -v
    } else {
        v
    }
}

/// JS `parseFloat`.
pub(crate) fn js_parse_float(s: &str) -> f64 {
    let s = s.trim_start();
    let n = decimal_prefix_len(s);
    if n == 0 {
        return f64::NAN;
    }
    parse_decimal(&s[..n])
}

/// JS `ToNumber` on a string (`Number(s)`).
pub(crate) fn js_to_number(s: &str) -> f64 {
    let s = s.trim();
    if s.is_empty() {
        return 0.0;
    }
    let lower = s.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.is_empty() || !rest.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return rest.chars().fold(0.0, |acc, c| {
                acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            });
        }
    }
    if decimal_prefix_len(s) != s.len() {
        return f64::NAN;
    }
    parse_decimal(s)
}

/// JS `parseInt(s, radix)` for radix 10 or 16.
pub(crate) fn js_parse_int(s: &str, radix: u32) -> f64 {
    let s = s.trim_start();
    let (neg, mut body) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if radix == 16 {
        if let Some(rest) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
            body = rest;
        }
    }
    let mut value = 0.0f64;
    let mut any = false;
    for c in body.chars() {
        match c.to_digit(radix) {
            Some(d) => {
                value = value * f64::from(radix) + f64::from(d);
                any = true;
            }
            None => break,
        }
    }
    if !any {
        return f64::NAN;
    }
    if neg {
        -value
    } else {
        value
    }
}

/// JS `ToUint32`.
pub(crate) fn js_to_uint32(n: f64) -> u32 {
    if !n.is_finite() {
        return 0;
    }
    n.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// JS `String(n)` for values produced by `parseInt` (integers or NaN).
pub(crate) fn js_int_to_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".to_owned()
    } else if n.is_infinite() {
        if n > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        }
    } else if n == 0.0 {
        "0".to_owned()
    } else if n.abs() < 1e21 {
        format!("{n}")
    } else {
        format!("{n:e}").replace('e', "e+")
    }
}
