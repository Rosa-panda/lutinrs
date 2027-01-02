//! Port of r188 `LWOLoader.js` class `MaterialParser`. Materials become
//! [`LwoMaterial`] parameter records; textures become [`LwoTexture`]
//! records holding the resolved URL string (no `TextureLoader`, no image I/O).
use super::iff::{is_undefined, strict_eq, to_number, truthy, IffTree, IffValue, JsMap, ROOT};
use super::{
    LwoError, ADD_OPERATION, BACK_SIDE, CLAMP_TO_EDGE_WRAPPING, DOUBLE_SIDE,
    EQUIRECTANGULAR_REFLECTION_MAPPING, EQUIRECTANGULAR_REFRACTION_MAPPING, FRONT_SIDE,
    MIRRORED_REPEAT_WRAPPING, REPEAT_WRAPPING, UV_MAPPING,
};

/// A `Texture` as returned by `TextureLoader.load( path )` and then adjusted
/// by MaterialParser. `url` is `( resourcePath || path ) + fileName`, as
/// `ImageLoader` would request it.
#[derive(Clone, Debug, PartialEq)]
pub struct LwoTexture {
    pub url: String,
    /// The LWO file name the URL was built from.
    pub file_name: String,
    /// `texture.wrapS`; `None` where JS assigns `undefined`
    /// (`getWrappingType` of an unknown mode). Default `ClampToEdgeWrapping`.
    pub wrap_s: Option<i32>,
    pub wrap_t: Option<i32>,
    /// `texture.colorSpace`: `""` (NoColorSpace) or `"srgb"`.
    pub color_space: &'static str,
    /// `texture.mapping`: `UVMapping` or an equirectangular mapping for envMap.
    pub mapping: i32,
}

/// The material class MaterialParser instantiates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LwoMaterialKind {
    MeshPhong,
    MeshStandard,
    MeshPhysical,
}

/// A `MeshPhongMaterial` / `MeshStandardMaterial` / `MeshPhysicalMaterial`
/// after `new materialType( params )`. `None` means the loader did not set
/// the property (or `setValues` skipped it because the value was
/// `undefined` or the property does not exist on that material class), so
/// the three.js default of that class applies. Colors are the linear
/// working-space values `Color.set` stores (hex inputs are sRGB-decoded).
#[derive(Clone, Debug, PartialEq)]
pub struct LwoMaterial {
    pub kind: LwoMaterialKind,
    pub name: String,
    /// `FrontSide` 0, `BackSide` 1, `DoubleSide` 2 (FrontSide when getSide
    /// returned `undefined`).
    pub side: i32,
    pub flat_shading: bool,
    pub color: [f64; 3],
    pub opacity: Option<f64>,
    pub transparent: Option<bool>,
    pub map: Option<LwoTexture>,
    pub ao_map: Option<LwoTexture>,
    pub alpha_map: Option<LwoTexture>,
    pub bump_map: Option<LwoTexture>,
    pub bump_scale: Option<f64>,
    pub normal_map: Option<LwoTexture>,
    pub normal_scale: Option<[f64; 2]>,
    pub emissive: Option<[f64; 3]>,
    pub emissive_intensity: Option<f64>,
    pub emissive_map: Option<LwoTexture>,
    pub env_map: Option<LwoTexture>,
    /// Phong only.
    pub specular: Option<[f64; 3]>,
    /// Phong only.
    pub specular_map: Option<LwoTexture>,
    /// Phong only.
    pub shininess: Option<f64>,
    /// Phong only (`AddOperation`).
    pub combine: Option<i32>,
    /// Phong; on Physical this is the `reflectivity` accessor (which sets `ior`).
    pub reflectivity: Option<f64>,
    /// Phong only (deleted for PBR materials by the loader).
    pub refraction_ratio: Option<f64>,
    /// Standard / Physical only.
    pub roughness: Option<f64>,
    pub roughness_map: Option<LwoTexture>,
    pub metalness: Option<f64>,
    pub metalness_map: Option<LwoTexture>,
    /// Physical only.
    pub clearcoat: Option<f64>,
    /// Physical only.
    pub clearcoat_roughness: Option<f64>,
}

/// A color-valued parameter before `Color.set`: a hex number or a Color.
#[derive(Clone, Copy, Debug)]
enum ParamColor {
    Hex(u32),
    Rgb([f64; 3]),
}
impl ParamColor {
    fn resolve(self) -> [f64; 3] {
        match self {
            ParamColor::Rgb(c) => c,
            ParamColor::Hex(h) => hex_to_linear(h),
        }
    }
}
/// `new Color( hex )` / `Color.setHex` with `SRGBColorSpace` input.
fn hex_to_linear(hex: u32) -> [f64; 3] {
    let c = |v: u32| srgb_to_linear(f64::from(v & 255) / 255.0);
    [c(hex >> 16), c(hex >> 8), c(hex)]
}
fn srgb_to_linear(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.077_399_380_8
    } else {
        (c * 0.947_867_298_6 + 0.052_132_701_4).powf(2.4)
    }
}

/// The `maps` object of `parseTextureNodes` / `parseAttributeImageMaps`.
#[derive(Clone, Debug, Default)]
struct Maps {
    map: Option<LwoTexture>,
    roughness_map: Option<LwoTexture>,
    roughness: Option<f64>,
    specular_map: Option<LwoTexture>,
    specular: Option<ParamColor>,
    emissive_map: Option<LwoTexture>,
    emissive: Option<ParamColor>,
    metalness_map: Option<LwoTexture>,
    metalness: Option<f64>,
    alpha_map: Option<LwoTexture>,
    transparent: Option<bool>,
    normal_map: Option<LwoTexture>,
    normal_scale: Option<[f64; 2]>,
    bump_map: Option<LwoTexture>,
    ao_map: Option<LwoTexture>,
    env_map: Option<LwoTexture>,
}

/// The `params` object of `parseAttributes`. `Option<Option<f64>>` fields
/// are properties assigned straight from an attribute `.value`: the outer
/// level is "key present", the inner `None` is a present-but-`undefined`
/// value (which still wins in `Object.assign` and is then skipped by
/// `setValues`).
#[derive(Clone, Debug)]
struct Params {
    color: [f64; 3],
    opacity: Option<f64>,
    transparent: Option<bool>,
    bump_scale: Option<f64>,
    clearcoat: Option<Option<f64>>,
    clearcoat_roughness: Option<f64>,
    emissive_intensity: Option<Option<f64>>,
    emissive: Option<ParamColor>,
    roughness: Option<Option<f64>>,
    metalness: Option<Option<f64>>,
    refraction_ratio: Option<f64>,
    reflectivity: Option<Option<f64>>,
    combine: Option<i32>,
    specular: Option<[f64; 3]>,
    shininess: Option<f64>,
}

/// `materialConnections` of `parseConnections`.
struct Connections<'t> {
    maps: JsMap<Option<&'t IffValue>>,
    attributes: Option<&'t IffValue>,
    env_map: Option<&'t IffValue>,
}

/// Assignment of a raw attribute value: `undefined` stays unset; other
/// values are coerced with `ToNumber` (JS would store the raw value).
fn raw(v: Option<&IffValue>) -> Option<f64> {
    if is_undefined(v) {
        None
    } else {
        Some(to_number(v))
    }
}

pub(super) struct MaterialParser<'t> {
    tree: &'t IffTree,
    base_path: &'t str,
}

impl<'t> MaterialParser<'t> {
    pub(super) fn new(tree: &'t IffTree, base_path: &'t str) -> Self {
        Self { tree, base_path }
    }

    fn get(&self, base: Option<&IffValue>, key: &str) -> Result<Option<&'t IffValue>, LwoError> {
        self.tree.get_prop(base, key)
    }

    /// `MaterialParser.parse`.
    pub(super) fn parse(&self) -> Result<Vec<LwoMaterial>, LwoError> {
        let root = IffValue::Object(ROOT);
        let materials = match self.get(Some(&root), "materials")? {
            Some(IffValue::Object(id)) => self
                .tree
                .object(*id)
                .ok_or(LwoError::Malformed("dangling object"))?,
            _ => return Err(LwoError::Malformed("lwoTree.materials is not an object")),
        };
        let lwo3 = self.tree.format() == Some("LWO3");
        let mut out = Vec::new();
        for (name, data) in materials.iter_js() {
            out.push(if lwo3 {
                self.parse_material(data, name)?
            } else {
                self.parse_material_lwo2(data, name)?
            });
        }
        Ok(out)
    }

    fn parse_material(&self, data: &IffValue, name: &str) -> Result<LwoMaterial, LwoError> {
        let attributes = self.get(Some(data), "attributes")?;
        let side = self.get_side(attributes)?;
        let flat_shading = self.get_smooth(attributes)?;
        let connections = self.parse_connections(
            self.get(Some(data), "connections")?,
            self.get(Some(data), "nodes")?,
        )?;
        let mut maps = self.parse_texture_nodes(&connections.maps)?;
        self.parse_attribute_image_maps(connections.attributes, &mut maps)?;
        let mut params = self.parse_attributes(connections.attributes, &maps)?;
        self.parse_env_map(&connections, &mut maps, &mut params)?;
        let kind = self.get_material_type(connections.attributes)?;
        if kind != LwoMaterialKind::MeshPhong {
            params.refraction_ratio = None;
        }
        Ok(build_material(kind, name, side, flat_shading, maps, params))
    }

    fn parse_material_lwo2(&self, data: &IffValue, name: &str) -> Result<LwoMaterial, LwoError> {
        let attributes = self.get(Some(data), "attributes")?;
        let side = self.get_side(attributes)?;
        let flat_shading = self.get_smooth(attributes)?;
        let params = self.parse_attributes(attributes, &Maps::default())?;
        Ok(build_material(
            LwoMaterialKind::MeshPhong,
            name,
            side,
            flat_shading,
            Maps::default(),
            params,
        ))
    }

    /// `getSide`: LWO sides are swapped because x was mirrored.
    fn get_side(&self, attributes: Option<&IffValue>) -> Result<Option<i32>, LwoError> {
        let side = self.get(attributes, "side")?;
        if !truthy(side) {
            return Ok(Some(BACK_SIDE));
        }
        Ok(match side {
            Some(IffValue::Number(n)) if *n == 0.0 || *n == 1.0 => Some(BACK_SIDE),
            Some(IffValue::Number(n)) if *n == 2.0 => Some(FRONT_SIDE),
            Some(IffValue::Number(n)) if *n == 3.0 => Some(DOUBLE_SIDE),
            _ => None,
        })
    }

    /// `getSmooth` (the result is used as `flatShading`).
    fn get_smooth(&self, attributes: Option<&IffValue>) -> Result<bool, LwoError> {
        Ok(!truthy(self.get(attributes, "smooth")?))
    }

    fn string_array(&self, v: Option<&'t IffValue>) -> Result<&'t [String], LwoError> {
        match v {
            Some(IffValue::StringArray(a)) => Ok(a),
            _ => Err(LwoError::Malformed(
                "surface connection list is not an array",
            )),
        }
    }

    fn parse_connections(
        &self,
        connections: Option<&IffValue>,
        nodes: Option<&'t IffValue>,
    ) -> Result<Connections<'t>, LwoError> {
        let input_name = self.get(connections, "inputName")?;
        let input_node_name = self.get(connections, "inputNodeName")?;
        let node_name = self.get(connections, "nodeName")?;
        let mut out = Connections {
            maps: JsMap::new(),
            attributes: None,
            env_map: None,
        };
        let mut material_name: Option<String> = None;
        let input_names = self.string_array(input_name)?;
        for (index, name) in input_names.iter().enumerate() {
            if name == "Material" {
                let ref_name = self.tree.index_value(input_node_name, index)?;
                let mat_node = self.get_node_by_ref_name(ref_name.as_ref(), nodes)?;
                out.attributes = self.get(mat_node, "attributes")?;
                out.env_map = self.get(mat_node, "fileName")?;
                material_name = match ref_name {
                    Some(IffValue::String(s)) => Some(s),
                    _ => None,
                };
            }
        }
        for (index, name) in self.string_array(node_name)?.iter().enumerate() {
            if material_name.as_deref() == Some(name.as_str()) {
                let key = input_names
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| "undefined".to_owned());
                let ref_name = self.tree.index_value(input_node_name, index)?;
                let node = self.get_node_by_ref_name(ref_name.as_ref(), nodes)?;
                out.maps.insert(key, node);
            }
        }
        Ok(out)
    }

    fn get_node_by_ref_name(
        &self,
        ref_name: Option<&IffValue>,
        nodes: Option<&'t IffValue>,
    ) -> Result<Option<&'t IffValue>, LwoError> {
        let Some(IffValue::Object(id)) = nodes else {
            return Ok(None);
        };
        let nodes = self
            .tree
            .object(*id)
            .ok_or(LwoError::Malformed("dangling object"))?;
        for (_, node) in nodes.iter_js() {
            if strict_eq(self.get(Some(node), "refName")?, ref_name) {
                return Ok(Some(node));
            }
        }
        Ok(None)
    }

    fn path_of(&self, v: Option<&IffValue>) -> Result<String, LwoError> {
        match v {
            Some(IffValue::String(s)) => Ok(s.clone()),
            _ => Err(LwoError::Unsupported("texture file name is not a string")),
        }
    }

    /// `loadTexture( path )` without the actual load; `path` is truthy.
    fn load_texture(&self, path: String) -> LwoTexture {
        LwoTexture {
            url: format!("{}{}", self.base_path, path),
            file_name: path,
            wrap_s: Some(CLAMP_TO_EDGE_WRAPPING),
            wrap_t: Some(CLAMP_TO_EDGE_WRAPPING),
            color_space: "",
            mapping: UV_MAPPING,
        }
    }

    /// `getWrappingType` (0 = Reset is reported as ClampToEdge).
    fn get_wrapping_type(v: Option<&IffValue>) -> Option<i32> {
        match v {
            Some(IffValue::Number(n)) if *n == 0.0 || *n == 3.0 => Some(CLAMP_TO_EDGE_WRAPPING),
            Some(IffValue::Number(n)) if *n == 1.0 => Some(REPEAT_WRAPPING),
            Some(IffValue::Number(n)) if *n == 2.0 => Some(MIRRORED_REPEAT_WRAPPING),
            _ => None,
        }
    }

    /// `parseTextureNodes`. A node without `fileName` makes JS return
    /// `undefined` for the whole map set, after which `parseMaterial`
    /// always throws (`Object.assign( undefined, … )`); reported as an error.
    fn parse_texture_nodes(&self, nodes: &JsMap<Option<&'t IffValue>>) -> Result<Maps, LwoError> {
        let mut maps = Maps::default();
        for (name, node) in nodes.iter_js() {
            let path = self.get(*node, "fileName")?;
            if !truthy(path) {
                return Err(LwoError::Malformed("texture node without fileName"));
            }
            let mut texture = self.load_texture(self.path_of(path)?);
            let wm = self.get(*node, "widthWrappingMode")?;
            if !is_undefined(wm) {
                texture.wrap_s = Self::get_wrapping_type(wm);
            }
            let hm = self.get(*node, "heightWrappingMode")?;
            if !is_undefined(hm) {
                texture.wrap_t = Self::get_wrapping_type(hm);
            }
            match name {
                "Color" => {
                    texture.color_space = "srgb";
                    maps.map = Some(texture);
                }
                "Roughness" => {
                    maps.roughness_map = Some(texture);
                    maps.roughness = Some(1.0);
                }
                "Specular" => {
                    texture.color_space = "srgb";
                    maps.specular_map = Some(texture);
                    maps.specular = Some(ParamColor::Hex(0xffffff));
                }
                "Luminous" => {
                    texture.color_space = "srgb";
                    maps.emissive_map = Some(texture);
                    maps.emissive = Some(ParamColor::Hex(0x808080));
                }
                "Luminous Color" => maps.emissive = Some(ParamColor::Hex(0x808080)),
                "Metallic" => {
                    maps.metalness_map = Some(texture);
                    maps.metalness = Some(1.0);
                }
                "Transparency" | "Alpha" => {
                    maps.alpha_map = Some(texture);
                    maps.transparent = Some(true);
                }
                "Normal" => {
                    maps.normal_map = Some(texture);
                    let amplitude = self.get(*node, "amplitude")?;
                    if !is_undefined(amplitude) {
                        let a = to_number(amplitude);
                        maps.normal_scale = Some([a, a]);
                    }
                }
                "Bump" => maps.bump_map = Some(texture),
                _ => {}
            }
        }
        if maps.roughness_map.is_some() && maps.specular_map.is_some() {
            maps.specular_map = None;
        }
        Ok(maps)
    }

    /// `parseAttributeImageMaps`.
    fn parse_attribute_image_maps(
        &self,
        attributes: Option<&'t IffValue>,
        maps: &mut Maps,
    ) -> Result<(), LwoError> {
        // for ... in over undefined / primitives / arrays never reaches a
        // named attribute, so only objects matter.
        let Some(IffValue::Object(id)) = attributes else {
            return Ok(());
        };
        let attributes = self
            .tree
            .object(*id)
            .ok_or(LwoError::Malformed("dangling object"))?;
        for (name, attribute) in attributes.iter_js() {
            let attribute_maps = self.get(Some(attribute), "maps")?;
            if !truthy(attribute_maps) {
                continue;
            }
            let map_data = self.tree.index_value(attribute_maps, 0)?;
            let image_index = self.get(map_data.as_ref(), "imageIndex")?;
            let path = self.get_texture_path_by_index(image_index)?;
            if !truthy(path.as_ref()) {
                return Ok(());
            }
            let mut texture = self.load_texture(self.path_of(path.as_ref())?);
            let wrap = self.get(map_data.as_ref(), "wrap")?;
            if !is_undefined(wrap) {
                texture.wrap_s = Self::get_wrapping_type(self.get(wrap, "w")?);
                texture.wrap_t = Self::get_wrapping_type(self.get(wrap, "h")?);
            }
            match name {
                "Color" => {
                    texture.color_space = "srgb";
                    maps.map = Some(texture);
                }
                "Diffuse" => maps.ao_map = Some(texture),
                "Roughness" => {
                    maps.roughness_map = Some(texture);
                    maps.roughness = Some(1.0);
                }
                "Specular" => {
                    texture.color_space = "srgb";
                    maps.specular_map = Some(texture);
                    maps.specular = Some(ParamColor::Hex(0xffffff));
                }
                "Luminosity" => {
                    texture.color_space = "srgb";
                    maps.emissive_map = Some(texture);
                    maps.emissive = Some(ParamColor::Hex(0x808080));
                }
                "Metallic" => {
                    maps.metalness_map = Some(texture);
                    maps.metalness = Some(1.0);
                }
                "Transparency" | "Alpha" => {
                    maps.alpha_map = Some(texture);
                    maps.transparent = Some(true);
                }
                "Normal" => maps.normal_map = Some(texture),
                "Bump" => maps.bump_map = Some(texture),
                _ => {}
            }
        }
        Ok(())
    }

    /// `getTexturePathByIndex`: the last matching top-level texture wins.
    fn get_texture_path_by_index(
        &self,
        index: Option<&IffValue>,
    ) -> Result<Option<IffValue>, LwoError> {
        let root = IffValue::Object(ROOT);
        let textures = self.get(Some(&root), "textures")?;
        if !truthy(textures) {
            return Ok(Some(IffValue::String(String::new())));
        }
        let Some(IffValue::ObjectArray(list)) = textures else {
            return Err(LwoError::Malformed("lwoTree.textures is not an array"));
        };
        let mut file_name = Some(IffValue::String(String::new()));
        for &t in list {
            let texture = IffValue::Object(t);
            if strict_eq(self.get(Some(&texture), "index")?, index) {
                file_name = self.get(Some(&texture), "fileName")?.cloned();
            }
        }
        Ok(file_name)
    }

    /// `parseAttributes` with `parsePhysicalAttributes`,
    /// `parseStandardAttributes` and `parsePhongAttributes`.
    fn parse_attributes(
        &self,
        attributes: Option<&IffValue>,
        maps: &Maps,
    ) -> Result<Params, LwoError> {
        let a = |key: &str| self.get(attributes, key);
        let value = |v: Option<&IffValue>| self.get(v, "value");
        let mut p = Params {
            color: [1.0; 3],
            opacity: None,
            transparent: None,
            bump_scale: None,
            clearcoat: None,
            clearcoat_roughness: None,
            emissive_intensity: None,
            emissive: None,
            roughness: None,
            metalness: None,
            refraction_ratio: None,
            reflectivity: None,
            combine: None,
            specular: None,
            shininess: None,
        };
        let color = a("Color")?;
        if truthy(color) && maps.map.is_none() {
            p.color = self.color_from_array(value(color)?)?;
        }
        let transparency = a("Transparency")?;
        if truthy(transparency) {
            let v = value(transparency)?;
            if !matches!(v, Some(IffValue::Number(n)) if *n == 0.0) {
                p.opacity = Some(1.0 - to_number(v));
                p.transparent = Some(true);
            }
        }
        let bump = a("Bump Height")?;
        if truthy(bump) {
            p.bump_scale = Some(to_number(value(bump)?) * 0.1);
        }

        // parsePhysicalAttributes
        let clearcoat = a("Clearcoat")?;
        if truthy(clearcoat) && to_number(value(clearcoat)?) > 0.0 {
            p.clearcoat = Some(raw(value(clearcoat)?));
            let gloss = a("Clearcoat Gloss")?;
            if truthy(gloss) {
                p.clearcoat_roughness = Some(0.5 * (1.0 - to_number(value(gloss)?)));
            }
        }

        // parseStandardAttributes
        let luminous = a("Luminous")?;
        if truthy(luminous) {
            p.emissive_intensity = Some(raw(value(luminous)?));
            let luminous_color = a("Luminous Color")?;
            p.emissive = Some(if truthy(luminous_color) && maps.emissive.is_none() {
                ParamColor::Rgb(self.color_from_array(value(luminous_color)?)?)
            } else {
                ParamColor::Rgb(hex_to_linear(0x808080))
            });
        }
        let roughness = a("Roughness")?;
        if truthy(roughness) && maps.roughness_map.is_none() {
            p.roughness = Some(raw(value(roughness)?));
        }
        let metallic = a("Metallic")?;
        if truthy(metallic) && maps.metalness_map.is_none() {
            p.metalness = Some(raw(value(metallic)?));
        }

        // parsePhongAttributes
        let refraction = a("Refraction Index")?;
        if truthy(refraction) {
            p.refraction_ratio = Some(0.98 / to_number(value(refraction)?));
        }
        let diffuse = a("Diffuse")?;
        if truthy(diffuse) {
            let s = to_number(value(diffuse)?);
            for c in &mut p.color {
                *c *= s;
            }
        }
        let reflection = a("Reflection")?;
        if truthy(reflection) {
            p.reflectivity = Some(raw(value(reflection)?));
            p.combine = Some(ADD_OPERATION);
        }
        let luminosity = a("Luminosity")?;
        if truthy(luminosity) {
            p.emissive_intensity = Some(raw(value(luminosity)?));
            p.emissive = Some(if maps.emissive_map.is_none() && maps.map.is_none() {
                ParamColor::Rgb(p.color)
            } else {
                ParamColor::Rgb(hex_to_linear(0x808080))
            });
        }
        let specular = a("Specular")?;
        if !truthy(roughness) && truthy(specular) && maps.specular_map.is_none() {
            let s = to_number(value(specular)?);
            let highlight = a("Color Highlight")?;
            p.specular = Some(if truthy(highlight) {
                let alpha = to_number(value(highlight)?);
                let target = p.color.map(|c| c * s);
                let mut out = [s; 3];
                for (o, t) in out.iter_mut().zip(target) {
                    *o += (t - *o) * alpha;
                }
                out
            } else {
                [s; 3]
            });
        }
        let glossiness = a("Glossiness")?;
        if p.specular.is_some() && truthy(glossiness) {
            p.shininess = Some(7.0 + 2f64.powf(to_number(value(glossiness)?) * 12.0 + 2.0));
        }
        Ok(p)
    }

    /// `new Color().fromArray( array )`: missing or non-numeric elements
    /// become NaN (JS stores `undefined` / the raw element).
    fn color_from_array(&self, v: Option<&IffValue>) -> Result<[f64; 3], LwoError> {
        let mut out = [f64::NAN; 3];
        for (i, c) in out.iter_mut().enumerate() {
            *c = match self.tree.index_value(v, i)? {
                Some(IffValue::Number(n)) => n,
                _ => f64::NAN,
            };
        }
        Ok(out)
    }

    /// `parseEnvMap`.
    fn parse_env_map(
        &self,
        connections: &Connections<'t>,
        maps: &mut Maps,
        p: &mut Params,
    ) -> Result<(), LwoError> {
        if !truthy(connections.env_map) {
            return Ok(());
        }
        let mut env_map = self.load_texture(self.path_of(connections.env_map)?);
        if p.transparent == Some(true) && p.opacity.is_some_and(|o| o < 0.999) {
            env_map.mapping = EQUIRECTANGULAR_REFRACTION_MAPPING;
            if matches!(p.reflectivity, Some(Some(_))) {
                p.reflectivity = None;
                p.combine = None;
            }
            if matches!(p.metalness, Some(Some(_))) {
                p.metalness = Some(Some(1.0));
            }
            p.opacity = Some(1.0);
        } else {
            env_map.mapping = EQUIRECTANGULAR_REFLECTION_MAPPING;
        }
        maps.env_map = Some(env_map);
        Ok(())
    }

    /// `getMaterialType`.
    fn get_material_type(&self, node_data: Option<&IffValue>) -> Result<LwoMaterialKind, LwoError> {
        let clearcoat = self.get(node_data, "Clearcoat")?;
        if truthy(clearcoat) && to_number(self.get(clearcoat, "value")?) > 0.0 {
            return Ok(LwoMaterialKind::MeshPhysical);
        }
        if truthy(self.get(node_data, "Roughness")?) {
            return Ok(LwoMaterialKind::MeshStandard);
        }
        Ok(LwoMaterialKind::MeshPhong)
    }
}

/// `Object.assign( maps, params )`, `Object.assign( params, attributes )`
/// and `new materialType( params )` (`Material.setValues`, which skips
/// `undefined` values and properties the class does not have).
fn build_material(
    kind: LwoMaterialKind,
    name: &str,
    side: Option<i32>,
    flat_shading: bool,
    maps: Maps,
    p: Params,
) -> LwoMaterial {
    let phong = kind == LwoMaterialKind::MeshPhong;
    let pbr = !phong;
    let physical = kind == LwoMaterialKind::MeshPhysical;
    let merge = |attr: Option<Option<f64>>, map: Option<f64>| match attr {
        Some(v) => v,
        None => map,
    };
    fn keep<T>(on: bool, v: Option<T>) -> Option<T> {
        if on {
            v
        } else {
            None
        }
    }
    LwoMaterial {
        kind,
        name: name.to_owned(),
        side: side.unwrap_or(FRONT_SIDE),
        flat_shading,
        color: p.color,
        opacity: p.opacity,
        transparent: p.transparent.or(maps.transparent),
        map: maps.map,
        ao_map: maps.ao_map,
        alpha_map: maps.alpha_map,
        bump_map: maps.bump_map,
        bump_scale: p.bump_scale,
        normal_map: maps.normal_map,
        normal_scale: maps.normal_scale,
        emissive: p.emissive.or(maps.emissive).map(ParamColor::resolve),
        emissive_intensity: p.emissive_intensity.flatten(),
        emissive_map: maps.emissive_map,
        env_map: maps.env_map,
        specular: keep(
            phong,
            p.specular
                .map(ParamColor::Rgb)
                .or(maps.specular)
                .map(ParamColor::resolve),
        ),
        specular_map: keep(phong, maps.specular_map),
        shininess: keep(phong, p.shininess),
        combine: keep(phong, p.combine),
        reflectivity: keep(phong || physical, p.reflectivity.flatten()),
        refraction_ratio: keep(phong, p.refraction_ratio),
        roughness: keep(pbr, merge(p.roughness, maps.roughness)),
        roughness_map: keep(pbr, maps.roughness_map),
        metalness: keep(pbr, merge(p.metalness, maps.metalness)),
        metalness_map: keep(pbr, maps.metalness_map),
        clearcoat: keep(physical, p.clearcoat.flatten()),
        clearcoat_roughness: keep(physical, p.clearcoat_roughness),
    }
}
