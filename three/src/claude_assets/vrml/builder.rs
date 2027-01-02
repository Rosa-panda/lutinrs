//! Scene construction of r188 `VRMLLoader.js` (`parseTree`, `buildNodeMap`,
//! `getNode`, `buildNode`, the `build*Node` functions and `resolveUSE`).
//!
//! The JS caches each build on the node object and hands out that same
//! object on later direct `getNode` calls, while `resolveUSE` clones
//! Object3D / Material / Texture builds. Later in-place mutations
//! (`material.side`, `material.vertexColors`, `material.map.*`,
//! `delete material.map.__type`) therefore affect what a subsequent `USE`
//! clones. This is reproduced by writing mutated values back into the cache
//! of the node they came from. Builds are only kept in the cache for nodes
//! that `nodeMap` can reach (i.e. the node a DEF name maps to).

use super::geom::{
    at, attribute_from_face_data, attribute_from_indexed, attribute_from_line_data, check_len,
    compute_normal_attribute, convert_colors_to_linear, expand_line_data, expand_line_index,
    f32_array, flatten_data, normalize, paint_faces, sphere_buffers, srgb_to_linear,
    to_non_indexed, triangulate_face_data, triangulate_face_index, SphereBuffers,
};
use super::js::{self, Jv};
use super::{
    VrmlAuxRecord, VrmlBoxParams, VrmlCamera, VrmlCameraKind, VrmlConeParams, VrmlCylinderParams,
    VrmlError, VrmlFieldType, VrmlFilter, VrmlGeometry, VrmlGeometryKind, VrmlLight, VrmlLightKind,
    VrmlMaterial, VrmlMaterialKind, VrmlNode, VrmlObject, VrmlObjectKind, VrmlPrimitiveType,
    VrmlSide, VrmlSphereParams, VrmlTexture, VrmlTextureSource, VrmlTree, VrmlValue, VrmlViewpoint,
    VrmlWorldInfo, VrmlWrapping, MAX_DEPTH, MAX_OUTPUT_SCALARS, MAX_PIXEL_BYTES,
};
use crate::{BufferAttribute, BufferGeometryData, ShapeUtils, Vector2};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// Nodes in the JS `// node not supported yet` case list.
const UNSUPPORTED: [&str; 29] = [
    "Billboard",
    "Inline",
    "LOD",
    "Switch",
    "AudioClip",
    "DirectionalLight",
    "PointLight",
    "Script",
    "Sound",
    "SpotLight",
    "CylinderSensor",
    "PlaneSensor",
    "ProximitySensor",
    "SphereSensor",
    "TimeSensor",
    "TouchSensor",
    "VisibilitySensor",
    "Text",
    "FontStyle",
    "MovieTexture",
    "ColorInterpolator",
    "CoordinateInterpolator",
    "NormalInterpolator",
    "OrientationInterpolator",
    "PositionInterpolator",
    "ScalarInterpolator",
    "Fog",
    "NavigationInfo",
    "Viewpoint",
];

/// `materialData` object of `buildMaterialNode`.
#[derive(Clone, Debug)]
struct MaterialData {
    diffuse: Option<[f32; 3]>,
    emissive: Option<[f32; 3]>,
    specular: Option<[f32; 3]>,
    shininess: Jv,
    transparency: Jv,
}

/// `transformData` object of `buildTextureTransformNode`.
#[derive(Clone, Debug)]
struct TransformData {
    center: [f64; 2],
    rotation: f64,
    scale: [f64; 2],
    translation: [f64; 2],
}

/// A JS build result (`undefined` is `None` at the use sites).
#[derive(Clone, Debug)]
enum Built {
    Object(VrmlObject),
    Material(VrmlMaterial),
    Texture(VrmlTexture),
    Geometry(Arc<VrmlGeometry>),
    MaterialData(MaterialData),
    TransformData(TransformData),
    /// `node.fields[ 0 ].values` of a Color/Coordinate/Normal/TextureCoordinate node.
    Values(usize),
    WorldInfo(VrmlWorldInfo),
}

enum Slot {
    Unbuilt,
    Building,
    Done(Option<Box<Built>>),
    /// Built and handed out; not reachable again (no DEF in `nodeMap`).
    Taken,
}

type Got = (Option<Built>, Option<usize>);

struct Builder<'t> {
    tree: &'t VrmlTree,
    node_map: HashMap<&'t str, usize>,
    cache: Vec<Slot>,
    depth: usize,
    base: String,
    warnings: Vec<String>,
    unsupported: Vec<String>,
}

fn n(v: &[VrmlValue], i: usize) -> f64 {
    js::to_number(v.get(i))
}
fn jv(v: &[VrmlValue]) -> Jv {
    Jv::from(v.first())
}
fn is_null(v: &[VrmlValue]) -> bool {
    matches!(v.first(), Some(VrmlValue::Null))
}
fn nonempty(v: Option<&[VrmlValue]>) -> Option<&[VrmlValue]> {
    v.filter(|s| !s.is_empty())
}
fn srgb3(v: &[VrmlValue]) -> [f32; 3] {
    [
        srgb_to_linear(n(v, 0)) as f32,
        srgb_to_linear(n(v, 1)) as f32,
        srgb_to_linear(n(v, 2)) as f32,
    ]
}
fn solid_of(v: &Jv) -> Option<bool> {
    if *v == Jv::Undef {
        None
    } else {
        Some(v.truthy())
    }
}
/// `Quaternion.setFromAxisAngle( axis, angle )` -> `[x, y, z, w]`.
fn quat_from_axis_angle(axis: [f64; 3], angle: f64) -> [f64; 4] {
    let half = angle / 2.0;
    let s = half.sin();
    [axis[0] * s, axis[1] * s, axis[2] * s, half.cos()]
}
/// `Vector3.applyQuaternion( q )`
fn apply_quaternion(v: [f64; 3], q: [f64; 4]) -> [f64; 3] {
    let (vx, vy, vz) = (v[0], v[1], v[2]);
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let tx = 2.0 * (qy * vz - qz * vy);
    let ty = 2.0 * (qz * vx - qx * vz);
    let tz = 2.0 * (qx * vy - qy * vx);
    [
        vx + qw * tx + qy * tz - qz * ty,
        vy + qw * ty + qz * tx - qx * tz,
        vz + qw * tz + qx * ty - qy * tx,
    ]
}
/// `array[ index ]` of a raw values array with a JS number index.
fn val_at(v: &[VrmlValue], index: f64) -> Option<&VrmlValue> {
    if index >= 0.0 && index.fract() == 0.0 && index < v.len() as f64 {
        v.get(index as usize)
    } else {
        None
    }
}
fn to_f64s(v: &[VrmlValue]) -> Vec<f64> {
    v.iter().map(|x| js::to_number(Some(x))).collect()
}
fn set_attr(
    g: &mut BufferGeometryData,
    name: &str,
    mut v: Vec<f32>,
    size: usize,
) -> Result<(), VrmlError> {
    let whole = v.len() - v.len() % size;
    v.truncate(whole);
    g.set_attribute(name, BufferAttribute::new(v, size, false)?)?;
    Ok(())
}
fn mesh_geometry(data: BufferGeometryData, solid: &Jv) -> VrmlGeometry {
    VrmlGeometry {
        name: String::new(),
        kind: VrmlGeometryKind::Buffer {
            data,
            primitive: Some(VrmlPrimitiveType::Mesh),
            solid: solid_of(solid),
        },
    }
}
fn texture_record(source: VrmlTextureSource) -> VrmlTexture {
    VrmlTexture {
        name: String::new(),
        source,
        wrap_s: VrmlWrapping::ClampToEdge,
        wrap_t: VrmlWrapping::ClampToEdge,
        srgb: false,
        center: [0.0; 2],
        rotation: 0.0,
        repeat: [1.0; 2],
        offset: [0.0; 2],
        flip_y: true,
        generate_mipmaps: true,
        mag_filter: VrmlFilter::Linear,
        min_filter: VrmlFilter::LinearMipmapLinear,
        texture_type: None,
    }
}
/// `new Color( r, g, b )` entries of `toColorArray` (working space, no conversion);
/// a lone trailing value goes through `Color.set( r )`.
fn to_color_array(v: &[VrmlValue]) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(v.len().div_ceil(3));
    let mut i = 0;
    while i < v.len() {
        if v.get(i + 1).is_none() && v.get(i + 2).is_none() {
            out.push(match v.get(i) {
                // Color.setHex( hex, SRGBColorSpace )
                Some(VrmlValue::Number(x)) => {
                    let hex = js::to_int32(x.floor());
                    let c = |shift: i32| srgb_to_linear(((hex >> shift) & 255) as f64 / 255.0);
                    [c(16), c(8), c(0)]
                }
                // Non-number arguments leave the default white (see module docs).
                _ => [1.0; 3],
            });
        } else {
            out.push([n(v, i), n(v, i + 1), n(v, i + 2)]);
        }
        i += 3;
    }
    out
}
/// JS `String.prototype.substring( a, b )` on code points.
fn substring(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}
/// `parseHexColor( hex, textureType, color )`
fn parse_hex_color(
    hex: Option<&VrmlValue>,
    texture_type: Option<u8>,
    color: &mut [f64; 4],
) -> Result<(), VrmlError> {
    let hex_str = || match hex {
        Some(VrmlValue::String(s) | VrmlValue::Hex(s)) => Ok(s.as_str()),
        _ => Err(VrmlError::Malformed(
            "PixelTexture pixel value is not a hex string",
        )),
    };
    let part = |s: &str, a: usize, b: usize| js::parse_int(&format!("0x{}", substring(s, a, b)));
    match texture_type {
        Some(1) => {
            let value = js::parse_int(&js::to_js_string(&Jv::from(hex)));
            *color = [value, value, value, 1.0];
        }
        Some(2) => {
            let s = hex_str()?;
            let value = part(s, 2, 4);
            *color = [value, value, value, part(s, 4, 6)];
        }
        Some(3) => {
            let s = hex_str()?;
            *color = [part(s, 2, 4), part(s, 4, 6), part(s, 6, 8), 1.0];
        }
        Some(4) => {
            let s = hex_str()?;
            *color = [part(s, 2, 4), part(s, 4, 6), part(s, 6, 8), part(s, 8, 10)];
        }
        _ => {}
    }
    Ok(())
}

/// Builds an indexed `SphereGeometry` data record, optionally with colors.
pub(super) fn sphere_data(
    b: SphereBuffers,
    colors: Option<Vec<f32>>,
) -> Result<BufferGeometryData, VrmlError> {
    let mut g = BufferGeometryData::new();
    g.set_index(Some(b.indices))?;
    set_attr(&mut g, "position", b.positions, 3)?;
    set_attr(&mut g, "normal", b.normals, 3)?;
    set_attr(&mut g, "uv", b.uvs, 2)?;
    if let Some(c) = colors {
        set_attr(&mut g, "color", c, 3)?;
    }
    Ok(g)
}

impl<'t> Builder<'t> {
    fn warn_field(&mut self, name: &str) {
        self.warnings
            .push(format!("THREE.VRMLLoader: Unknown field: {name}"));
    }

    /// `buildNodeMap( node )`
    fn build_node_map(&mut self, id: usize) {
        let node = &self.tree.nodes[id];
        if let Some(def) = &node.def {
            self.node_map.insert(def.as_str(), id);
        }
        for f in &node.fields {
            if f.field_type == Some(VrmlFieldType::Node) {
                for v in &f.values {
                    if let VrmlValue::Node(c) = v {
                        self.build_node_map(*c);
                    }
                }
            }
        }
    }

    fn retained(&self, id: usize) -> bool {
        self.tree.nodes[id]
            .def
            .as_deref()
            .is_some_and(|d| self.node_map.get(d) == Some(&id))
    }

    /// `getNode( node )` for a node object. The second value says whether the
    /// returned build is the cached (shared) instance.
    fn get_id(&mut self, id: usize) -> Result<(Option<Built>, bool), VrmlError> {
        match &self.cache[id] {
            Slot::Done(b) => return Ok((b.as_deref().cloned(), true)),
            Slot::Building => return Err(VrmlError::Malformed("recursive USE")),
            Slot::Taken => return Err(VrmlError::Malformed("node built twice")),
            Slot::Unbuilt => {}
        }
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(VrmlError::Limit);
        }
        self.cache[id] = Slot::Building;
        let built = self.build_node(id);
        self.depth -= 1;
        let mut built = built?;
        if let Some(def) = &self.tree.nodes[id].def {
            match &mut built {
                Some(Built::Object(o)) => o.name = def.clone(),
                Some(Built::Material(m)) => m.name = def.clone(),
                Some(Built::Texture(t)) => t.name = def.clone(),
                Some(Built::Geometry(g)) => {
                    if let Some(g) = Arc::get_mut(g) {
                        g.name = def.clone();
                    }
                }
                _ => {}
            }
        }
        if self.retained(id) {
            self.cache[id] = Slot::Done(built.clone().map(Box::new));
            Ok((built, true))
        } else {
            self.cache[id] = Slot::Taken;
            Ok((built, false))
        }
    }

    /// `resolveUSE( identifier )`
    fn resolve_use(&mut self, name: &str) -> Result<Option<Built>, VrmlError> {
        let id = *self
            .node_map
            .get(name)
            .ok_or(VrmlError::Malformed("USE of an unknown DEF name"))?;
        let (built, _) = self.get_id(id)?;
        Ok(built.map(|b| match b {
            // Texture.clone() does not copy the ad-hoc `__type` property.
            Built::Texture(mut t) => {
                t.texture_type = None;
                Built::Texture(t)
            }
            other => other,
        }))
    }

    /// `getNode( fieldValues[ i ] )`; the index is set when the returned
    /// value is the shared cached instance of that node.
    fn get_value(&mut self, v: Option<&VrmlValue>) -> Result<Got, VrmlError> {
        match v {
            Some(VrmlValue::Node(id)) => {
                let (b, shared) = self.get_id(*id)?;
                Ok((b, shared.then_some(*id)))
            }
            Some(VrmlValue::Use(name)) => Ok((self.resolve_use(name)?, None)),
            _ => Err(VrmlError::Malformed("node field value is not a node")),
        }
    }

    fn write_back(&mut self, id: usize, built: Built) {
        if let Slot::Done(Some(_)) = self.cache[id] {
            self.cache[id] = Slot::Done(Some(Box::new(built)));
        }
    }

    /// Geometric property array (Color / Coordinate / Normal / TextureCoordinate).
    fn data(&mut self, v: &[VrmlValue]) -> Result<Option<Vec<f64>>, VrmlError> {
        let (b, _) = self.get_value(v.first())?;
        match b {
            None => Ok(None),
            Some(Built::Values(id)) => Ok(Some(to_f64s(&self.tree.nodes[id].fields[0].values))),
            Some(_) => Err(VrmlError::Malformed(
                "expected a Color/Coordinate/Normal/TextureCoordinate node",
            )),
        }
    }

    /// `buildNode( node )`
    fn build_node(&mut self, id: usize) -> Result<Option<Built>, VrmlError> {
        let tree = self.tree;
        let node = &tree.nodes[id];
        let name = node.name.as_str();
        Ok(match name {
            "Anchor" | "Group" | "Transform" | "Collision" => {
                Some(Built::Object(self.grouping(node)?))
            }
            "Background" => Some(Built::Object(self.background(node)?)),
            "Shape" => Some(Built::Object(self.shape(node)?)),
            "Appearance" => Some(Built::Material(self.appearance(node)?)),
            "Material" => Some(Built::MaterialData(self.material(node))),
            "ImageTexture" => self.image_texture(node).map(Built::Texture),
            "PixelTexture" => self.pixel_texture(node)?.map(Built::Texture),
            "TextureTransform" => Some(Built::TransformData(self.texture_transform(node))),
            "IndexedFaceSet" => Some(Built::Geometry(Arc::new(self.indexed_face_set(node)?))),
            "IndexedLineSet" => Some(Built::Geometry(Arc::new(self.indexed_line_set(node)?))),
            "PointSet" => Some(Built::Geometry(Arc::new(self.point_set(node)?))),
            "Box" => Some(Built::Geometry(Arc::new(self.box_node(node)))),
            "Cone" => Some(Built::Geometry(Arc::new(self.cone_node(node)))),
            "Cylinder" => Some(Built::Geometry(Arc::new(self.cylinder_node(node)))),
            "Sphere" => Some(Built::Geometry(Arc::new(self.sphere_node(node)))),
            "ElevationGrid" => Some(Built::Geometry(Arc::new(self.elevation_grid(node)?))),
            "Extrusion" => Some(Built::Geometry(Arc::new(self.extrusion(node)?))),
            "Color" | "Coordinate" | "Normal" | "TextureCoordinate" => {
                // `node.fields[ 0 ].values` throws in JS without fields.
                if node.fields.is_empty() {
                    return Err(VrmlError::Malformed(
                        "geometric property node without fields",
                    ));
                }
                Some(Built::Values(id))
            }
            "WorldInfo" => Some(Built::WorldInfo(self.world_info(node))),
            "OrthographicCamera" => Some(Built::Object(
                self.camera(node, VrmlCameraKind::Orthographic),
            )),
            "PerspectiveCamera" => Some(Built::Object(
                self.camera(node, VrmlCameraKind::Perspective),
            )),
            _ if UNSUPPORTED.contains(&name) => {
                if !self.unsupported.iter().any(|u| u == name) {
                    self.unsupported.push(name.to_string());
                }
                None
            }
            _ => {
                self.warnings
                    .push(format!("THREE.VRMLLoader: Unknown node: {name}"));
                None
            }
        })
    }

    /// `buildGroupingNode( node )`
    fn grouping(&mut self, node: &'t VrmlNode) -> Result<VrmlObject, VrmlError> {
        let mut object = VrmlObject::new(VrmlObjectKind::Group);
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "bboxCenter" | "bboxSize" | "center" | "description" | "collide" | "parameter"
                | "scaleOrientation" | "proxy" | "url" => {}
                "children" => {
                    // parseFieldChildren
                    for c in v {
                        if let (Some(Built::Object(o)), _) = self.get_value(Some(c))? {
                            object.children.push(o);
                        }
                    }
                }
                "rotation" => {
                    let axis = normalize([n(v, 0), n(v, 1), n(v, 2)]);
                    object.quaternion = quat_from_axis_angle(axis, n(v, 3));
                }
                "scale" => object.scale = [n(v, 0), n(v, 1), n(v, 2)],
                "translation" => object.position = [n(v, 0), n(v, 1), n(v, 2)],
                other => self.warn_field(other),
            }
        }
        Ok(object)
    }

    /// `buildBackgroundNode( node )`
    fn background(&mut self, node: &'t VrmlNode) -> Result<VrmlObject, VrmlError> {
        let mut ground_angle = None;
        let mut ground_color = None;
        let mut sky_angle = None;
        let mut sky_color = None;
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "groundAngle" => ground_angle = Some(v),
                "groundColor" => ground_color = Some(v),
                "backUrl" | "bottomUrl" | "frontUrl" | "leftUrl" | "rightUrl" | "topUrl" => {}
                "skyAngle" => sky_angle = Some(v),
                "skyColor" => sky_color = Some(v),
                other => self.warn_field(other),
            }
        }
        let radius = 10000.0;
        let mut group = VrmlObject::new(VrmlObjectKind::Group);
        let background_material = || {
            let mut m = VrmlMaterial::base(VrmlMaterialKind::MeshBasic, [1.0; 3]);
            m.fog = false;
            m.side = VrmlSide::Back;
            m.depth_write = false;
            m.depth_test = false;
            m
        };
        let sky_mesh = |data: BufferGeometryData, material: VrmlMaterial| {
            let geometry = Arc::new(VrmlGeometry {
                name: String::new(),
                kind: VrmlGeometryKind::Buffer {
                    data,
                    primitive: None,
                    solid: None,
                },
            });
            VrmlObject::new(VrmlObjectKind::Mesh { geometry, material })
        };
        if let Some(sky) = sky_color {
            let sphere = sphere_buffers(radius, 32.0, 16.0, 0.0, 2.0 * PI, 0.0, PI)?;
            let mut material = background_material();
            let colors = if sky.len() > 3 {
                let c = paint_faces(&sphere, radius, sky_angle, &to_color_array(sky), true)?;
                material.vertex_colors = true;
                Some(c)
            } else {
                material.color = srgb3(sky);
                None
            };
            group
                .children
                .push(sky_mesh(sphere_data(sphere, colors)?, material));
        }
        if let Some(ground) = ground_color {
            if !ground.is_empty() {
                let sphere = sphere_buffers(radius, 32.0, 16.0, 0.0, 2.0 * PI, 0.5 * PI, 1.5 * PI)?;
                let mut material = background_material();
                let colors = if ground.len() > 3 {
                    let c = paint_faces(
                        &sphere,
                        radius,
                        ground_angle,
                        &to_color_array(ground),
                        false,
                    )?;
                    material.vertex_colors = true;
                    Some(c)
                } else {
                    material.color = srgb3(ground);
                    None
                };
                group
                    .children
                    .push(sky_mesh(sphere_data(sphere, colors)?, material));
            }
        }
        group.render_order = f64::NEG_INFINITY;
        Ok(group)
    }

    /// `buildShapeNode( node )`
    fn shape(&mut self, node: &'t VrmlNode) -> Result<VrmlObject, VrmlError> {
        // `None` = JS `undefined` (getNode returned nothing).
        let mut material = Some(VrmlMaterial::default_unlit());
        let mut material_shared = None;
        let mut geometry: Option<Arc<VrmlGeometry>> = None;
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "appearance" => {
                    if !is_null(v) {
                        let (b, shared) = self.get_value(v.first())?;
                        match b {
                            Some(Built::Material(m)) => {
                                material = Some(m);
                                material_shared = shared;
                            }
                            None => {
                                material = None;
                                material_shared = None;
                            }
                            Some(_) => {
                                return Err(VrmlError::Malformed(
                                    "Shape.appearance does not resolve to an Appearance",
                                ))
                            }
                        }
                    }
                }
                "geometry" => {
                    if !is_null(v) {
                        match self.get_value(v.first())?.0 {
                            Some(Built::Geometry(g)) => geometry = Some(g),
                            None => geometry = None,
                            Some(_) => {
                                return Err(VrmlError::Malformed(
                                    "Shape.geometry does not resolve to a geometry",
                                ))
                            }
                        }
                    }
                }
                other => self.warn_field(other),
            }
        }
        let geometry = geometry.filter(|g| g.has_position());
        let Some(geometry) = geometry else {
            // if the geometry field is NULL or no vertices are defined the object is not drawn
            let mut object = VrmlObject::new(VrmlObjectKind::Object3D);
            object.visible = false;
            return Ok(object);
        };
        let material =
            material.ok_or(VrmlError::Malformed("Shape.appearance resolves to nothing"))?;
        let kind = match geometry.primitive() {
            Some(p @ (VrmlPrimitiveType::Points | VrmlPrimitiveType::Line)) => {
                let kind = if p == VrmlPrimitiveType::Points {
                    VrmlMaterialKind::Points
                } else {
                    VrmlMaterialKind::LineBasic
                };
                let mut m = VrmlMaterial::base(kind, [1.0; 3]);
                m.name = "default".into();
                m.opacity = material.opacity;
                m.transparent = material.transparent;
                if geometry.has_color() {
                    m.vertex_colors = true;
                } else if material.kind == VrmlMaterialKind::MeshPhong {
                    // the emissiveColor of the material is used to draw points / lines
                    m.color = material.emissive;
                }
                if p == VrmlPrimitiveType::Points {
                    VrmlObjectKind::Points {
                        geometry,
                        material: m,
                    }
                } else {
                    VrmlObjectKind::LineSegments {
                        geometry,
                        material: m,
                    }
                }
            }
            _ => {
                let mut material = material;
                if let Some(solid) = geometry.solid() {
                    material.side = if solid {
                        VrmlSide::Front
                    } else {
                        VrmlSide::Double
                    };
                }
                if geometry.has_color() {
                    material.vertex_colors = true;
                }
                if let Some(id) = material_shared {
                    self.write_back(id, Built::Material(material.clone()));
                }
                VrmlObjectKind::Mesh { geometry, material }
            }
        };
        Ok(VrmlObject::new(kind))
    }

    /// `buildAppearanceNode( node )`
    fn appearance(&mut self, node: &'t VrmlNode) -> Result<VrmlMaterial, VrmlError> {
        let mut material = VrmlMaterial::base(VrmlMaterialKind::MeshPhong, [1.0; 3]);
        let mut map_shared = None;
        let mut transform: Option<TransformData> = None;
        let mut transform_invalid = false;
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "material" => {
                    if !is_null(v) {
                        match self.get_value(v.first())?.0 {
                            Some(Built::MaterialData(md)) => {
                                let phong = material.kind == VrmlMaterialKind::MeshPhong;
                                if let Some(c) = md.diffuse {
                                    material.color = c;
                                }
                                if let Some(c) = md.emissive {
                                    if !phong {
                                        return Err(VrmlError::Malformed(
                                            "emissiveColor applied to an unlit material",
                                        ));
                                    }
                                    material.emissive = c;
                                }
                                if md.shininess.truthy() {
                                    material.shininess = md.shininess.num();
                                }
                                if let Some(c) = md.specular {
                                    if !phong {
                                        return Err(VrmlError::Malformed(
                                            "specularColor applied to an unlit material",
                                        ));
                                    }
                                    material.specular = c;
                                }
                                if md.transparency.truthy() {
                                    material.opacity = 1.0 - md.transparency.num();
                                }
                                if md.transparency.num() > 0.0 {
                                    material.transparent = true;
                                }
                            }
                            None => {
                                return Err(VrmlError::Malformed(
                                    "Appearance.material resolves to nothing",
                                ))
                            }
                            // property reads on another kind of build are all undefined
                            Some(_) => {}
                        }
                    } else {
                        // if the material field is NULL, lighting is off and the unlit object color is (0, 0, 0)
                        material = VrmlMaterial::default_unlit();
                        map_shared = None;
                    }
                }
                "texture" => {
                    if !is_null(v) {
                        let (b, shared) = self.get_value(v.first())?;
                        match b {
                            Some(Built::Texture(t)) => {
                                material.map = Some(t);
                                map_shared = shared;
                            }
                            // MovieTexture not supported yet
                            None => {}
                            Some(_) => {
                                return Err(VrmlError::Malformed(
                                    "Appearance.texture does not resolve to a texture",
                                ))
                            }
                        }
                    }
                }
                "textureTransform" => {
                    if !is_null(v) {
                        match self.get_value(v.first())?.0 {
                            Some(Built::TransformData(t)) => {
                                transform = Some(t);
                                transform_invalid = false;
                            }
                            None => {
                                transform = None;
                                transform_invalid = false;
                            }
                            Some(_) => {
                                transform = None;
                                transform_invalid = true;
                            }
                        }
                    }
                }
                other => self.warn_field(other),
            }
        }
        // only apply texture transform data if a texture was defined
        if material.map.is_some() {
            let texture_type = material.map.as_ref().and_then(|m| m.texture_type);
            if let Some(tt) = texture_type {
                match tt {
                    2 => material.opacity = 1.0,
                    3 => material.color = [1.0; 3],
                    4 => {
                        material.color = [1.0; 3];
                        material.opacity = 1.0;
                    }
                    _ => {}
                }
            }
            if transform_invalid {
                return Err(VrmlError::Malformed(
                    "Appearance.textureTransform does not resolve to a TextureTransform",
                ));
            }
            if let Some(map) = material.map.as_mut() {
                map.texture_type = None;
                if let Some(t) = &transform {
                    map.center = [
                        -(t.center[0] + t.translation[0]),
                        -(t.center[1] + t.translation[1]),
                    ];
                    map.rotation = -t.rotation;
                    map.repeat = t.scale;
                    map.offset = t.translation;
                }
                if let Some(id) = map_shared {
                    let map = map.clone();
                    self.write_back(id, Built::Texture(map));
                }
            }
        }
        Ok(material)
    }

    /// `buildMaterialNode( node )`
    fn material(&mut self, node: &'t VrmlNode) -> MaterialData {
        let mut md = MaterialData {
            diffuse: None,
            emissive: None,
            specular: None,
            shininess: Jv::Undef,
            transparency: Jv::Undef,
        };
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "ambientIntensity" => {}
                "diffuseColor" => md.diffuse = Some(srgb3(v)),
                "emissiveColor" => md.emissive = Some(srgb3(v)),
                "shininess" => md.shininess = jv(v),
                "specularColor" => md.specular = Some(srgb3(v)),
                "transparency" => md.transparency = jv(v),
                other => self.warn_field(other),
            }
        }
        md
    }

    /// `buildPixelTextureNode( node )`
    fn pixel_texture(&mut self, node: &'t VrmlNode) -> Result<Option<VrmlTexture>, VrmlError> {
        let mut texture = None;
        let mut wrap_s = VrmlWrapping::Repeat;
        let mut wrap_t = VrmlWrapping::Repeat;
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "image" => {
                    let width = n(v, 0);
                    let height = n(v, 1);
                    // getTextureType: `switch` compares strictly with 1..4
                    let texture_type = match v.get(2) {
                        Some(VrmlValue::Number(c)) if *c == 1.0 => Some(1),
                        Some(VrmlValue::Number(c)) if *c == 2.0 => Some(2),
                        Some(VrmlValue::Number(c)) if *c == 3.0 => Some(3),
                        Some(VrmlValue::Number(c)) if *c == 4.0 => Some(4),
                        _ => None,
                    };
                    // new Uint8Array( 4 * width * height ): ToIndex
                    let size = 4.0 * width * height;
                    let size = if size.is_nan() { 0.0 } else { size.trunc() };
                    if size < 0.0 {
                        return Err(VrmlError::Malformed("negative PixelTexture size"));
                    }
                    if size > MAX_PIXEL_BYTES as f64 {
                        return Err(VrmlError::Limit);
                    }
                    let mut data = vec![0u8; size as usize];
                    let mut color = [0.0f64; 4];
                    for (k, j) in (3..v.len()).enumerate() {
                        parse_hex_color(v.get(j), texture_type, &mut color)?;
                        let stride = k.saturating_mul(4);
                        for (c, value) in color.iter().enumerate() {
                            if let Some(slot) = data.get_mut(stride.saturating_add(c)) {
                                *slot = js::to_uint8(*value);
                            }
                        }
                    }
                    let mut t = texture_record(VrmlTextureSource::Data {
                        width,
                        height,
                        data,
                    });
                    t.srgb = true;
                    t.flip_y = false;
                    t.generate_mipmaps = false;
                    t.mag_filter = VrmlFilter::Nearest;
                    t.min_filter = VrmlFilter::Nearest;
                    t.texture_type = texture_type;
                    texture = Some(t);
                }
                "repeatS" => {
                    if jv(v).is_false() {
                        wrap_s = VrmlWrapping::ClampToEdge;
                    }
                }
                "repeatT" => {
                    if jv(v).is_false() {
                        wrap_t = VrmlWrapping::ClampToEdge;
                    }
                }
                other => self.warn_field(other),
            }
        }
        if let Some(t) = &mut texture {
            t.wrap_s = wrap_s;
            t.wrap_t = wrap_t;
        }
        Ok(texture)
    }

    /// `buildImageTextureNode( node )` (URL record only).
    fn image_texture(&mut self, node: &'t VrmlNode) -> Option<VrmlTexture> {
        let mut texture = None;
        let mut wrap_s = VrmlWrapping::Repeat;
        let mut wrap_t = VrmlWrapping::Repeat;
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "url" => {
                    let url = jv(v);
                    if url.truthy() {
                        let url = js::to_js_string(&url);
                        let resolved_url = format!("{}{}", self.base, url);
                        texture = Some(texture_record(VrmlTextureSource::Image {
                            url,
                            resolved_url,
                        }));
                    }
                }
                "repeatS" => {
                    if jv(v).is_false() {
                        wrap_s = VrmlWrapping::ClampToEdge;
                    }
                }
                "repeatT" => {
                    if jv(v).is_false() {
                        wrap_t = VrmlWrapping::ClampToEdge;
                    }
                }
                other => self.warn_field(other),
            }
        }
        if let Some(t) = &mut texture {
            t.wrap_s = wrap_s;
            t.wrap_t = wrap_t;
            t.srgb = true;
        }
        texture
    }

    /// `buildTextureTransformNode( node )`
    fn texture_transform(&mut self, node: &'t VrmlNode) -> TransformData {
        let mut t = TransformData {
            center: [0.0; 2],
            rotation: 0.0,
            scale: [1.0; 2],
            translation: [0.0; 2],
        };
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "center" => t.center = [n(v, 0), n(v, 1)],
                "rotation" => t.rotation = n(v, 0),
                "scale" => t.scale = [n(v, 0), n(v, 1)],
                "translation" => t.translation = [n(v, 0), n(v, 1)],
                other => self.warn_field(other),
            }
        }
        t
    }

    /// `buildWorldInfoNode( node )`
    fn world_info(&mut self, node: &'t VrmlNode) -> VrmlWorldInfo {
        let mut w = VrmlWorldInfo::default();
        for f in &node.fields {
            match f.name.as_str() {
                "title" => w.title = f.values.first().cloned(),
                "info" => w.info = Some(f.values.clone()),
                other => self.warn_field(other),
            }
        }
        w
    }

    /// `buildCamera( node, type )` (no window: aspect = 1).
    fn camera(&mut self, node: &'t VrmlNode, kind: VrmlCameraKind) -> VrmlObject {
        let mut camera = match kind {
            VrmlCameraKind::Perspective => VrmlCamera {
                kind,
                fov: Some(50.0),
                aspect: Some(1.0),
                near: 0.1,
                far: 2000.0,
                frustum: None,
                focal_distance: None,
            },
            VrmlCameraKind::Orthographic => VrmlCamera {
                kind,
                fov: None,
                aspect: None,
                near: 0.1,
                far: 2000.0,
                frustum: Some([-1.0, 1.0, 1.0, -1.0]),
                focal_distance: None,
            },
        };
        let aspect = 1.0;
        let mut position = [0.0; 3];
        let mut quaternion = [0.0, 0.0, 0.0, 1.0];
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "position" => position = [n(v, 0), n(v, 1), n(v, 2)],
                "orientation" => {
                    let axis = normalize([n(v, 0), n(v, 1), n(v, 2)]);
                    quaternion = quat_from_axis_angle(axis, n(v, 3));
                }
                "focalDistance" => camera.focal_distance = Some(n(v, 0)),
                "heightAngle" => {
                    camera.fov = Some(n(v, 0) * (180.0 / PI));
                    camera.aspect = Some(aspect);
                }
                "height" => {
                    let half_height = n(v, 0) / 2.0;
                    let half_width = half_height * aspect;
                    camera.frustum = Some([-half_width, half_width, half_height, -half_height]);
                }
                other => self.warn_field(other),
            }
        }
        let mut object = VrmlObject::new(VrmlObjectKind::Camera(camera));
        object.position = position;
        object.quaternion = quaternion;
        object
    }

    /// `buildIndexedFaceSetNode( node )`
    fn indexed_face_set(&mut self, node: &'t VrmlNode) -> Result<VrmlGeometry, VrmlError> {
        let (mut color, mut coord, mut normal, mut tex_coord) = (None, None, None, None);
        let (mut ccw, mut solid, mut crease_angle) = (Jv::Bool(true), Jv::Bool(true), Jv::Num(0.0));
        let mut color_index: Option<&[VrmlValue]> = None;
        let mut coord_index: Option<&[VrmlValue]> = None;
        let mut normal_index: Option<&[VrmlValue]> = None;
        let mut tex_coord_index: Option<&[VrmlValue]> = None;
        let (mut color_per_vertex, mut normal_per_vertex) = (Jv::Bool(true), Jv::Bool(true));
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "color" => {
                    if !is_null(v) {
                        color = self.data(v)?;
                    }
                }
                "coord" => {
                    if !is_null(v) {
                        coord = self.data(v)?;
                    }
                }
                "normal" => {
                    if !is_null(v) {
                        normal = self.data(v)?;
                    }
                }
                "texCoord" => {
                    if !is_null(v) {
                        tex_coord = self.data(v)?;
                    }
                }
                "ccw" => ccw = jv(v),
                "colorIndex" => color_index = Some(v),
                "colorPerVertex" => color_per_vertex = jv(v),
                "convex" => {}
                "coordIndex" => coord_index = Some(v),
                "creaseAngle" => crease_angle = jv(v),
                "normalIndex" => normal_index = Some(v),
                "normalPerVertex" => normal_per_vertex = jv(v),
                "solid" => solid = jv(v),
                "texCoordIndex" => tex_coord_index = Some(v),
                other => self.warn_field(other),
            }
        }
        let Some(coord_index) = coord_index else {
            self.warnings
                .push("THREE.VRMLLoader: Missing coordIndex.".into());
            // handle VRML files with incomplete geometry definition
            return Ok(VrmlGeometry {
                name: String::new(),
                kind: VrmlGeometryKind::Buffer {
                    data: BufferGeometryData::new(),
                    primitive: None,
                    solid: None,
                },
            });
        };
        let ccw_t = ccw.truthy();
        let tri = triangulate_face_index(coord_index, ccw_t)?;

        let mut color_attribute = None;
        if let Some(color) = &color {
            let mut c = if color_per_vertex.is_true() {
                if let Some(ci) = nonempty(color_index) {
                    let tci = triangulate_face_index(ci, ccw_t)?;
                    attribute_from_indexed(tri.len(), &tci, color, 3)?
                } else {
                    to_non_indexed(&tri, &f32_array(color), 3)?
                }
            } else if let Some(ci) = nonempty(color_index) {
                let flat = flatten_data(color, ci)?;
                let faces = triangulate_face_data(&flat, coord_index)?;
                attribute_from_face_data(tri.len(), &faces)?
            } else {
                let faces = triangulate_face_data(color, coord_index)?;
                attribute_from_face_data(tri.len(), &faces)?
            };
            convert_colors_to_linear(&mut c);
            color_attribute = Some(c);
        }

        let normal_attribute = if let Some(normal) = &normal {
            if normal_per_vertex.is_true() {
                if let Some(ni) = nonempty(normal_index) {
                    let tni = triangulate_face_index(ni, ccw_t)?;
                    attribute_from_indexed(tri.len(), &tni, normal, 3)?
                } else {
                    to_non_indexed(&tri, &f32_array(normal), 3)?
                }
            } else if let Some(ni) = nonempty(normal_index) {
                let flat = flatten_data(normal, ni)?;
                let faces = triangulate_face_data(&flat, coord_index)?;
                attribute_from_face_data(tri.len(), &faces)?
            } else {
                let faces = triangulate_face_data(normal, coord_index)?;
                attribute_from_face_data(tri.len(), &faces)?
            }
        } else {
            compute_normal_attribute(&tri, coord.as_deref(), &crease_angle)?
        };

        let mut uv_attribute = None;
        if let Some(t) = &tex_coord {
            uv_attribute = Some(if let Some(ti) = nonempty(tex_coord_index) {
                let tti = triangulate_face_index(ti, ccw_t)?;
                attribute_from_indexed(tri.len(), &tti, t, 2)?
            } else {
                to_non_indexed(&tri, &f32_array(t), 2)?
            });
        }

        let position = to_non_indexed(&tri, &f32_array(coord.as_deref().unwrap_or(&[])), 3)?;
        let mut g = BufferGeometryData::new();
        set_attr(&mut g, "position", position, 3)?;
        set_attr(&mut g, "normal", normal_attribute, 3)?;
        if let Some(c) = color_attribute {
            set_attr(&mut g, "color", c, 3)?;
        }
        if let Some(uv) = uv_attribute {
            set_attr(&mut g, "uv", uv, 2)?;
        }
        Ok(mesh_geometry(g, &solid))
    }

    /// `buildIndexedLineSetNode( node )`
    fn indexed_line_set(&mut self, node: &'t VrmlNode) -> Result<VrmlGeometry, VrmlError> {
        let (mut color, mut coord) = (None, None);
        let (mut color_index, mut coord_index): (Option<&[VrmlValue]>, Option<&[VrmlValue]>) =
            (None, None);
        let mut color_per_vertex = Jv::Bool(true);
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "color" => {
                    if !is_null(v) {
                        color = self.data(v)?;
                    }
                }
                "coord" => {
                    if !is_null(v) {
                        coord = self.data(v)?;
                    }
                }
                "colorIndex" => color_index = Some(v),
                "colorPerVertex" => color_per_vertex = jv(v),
                "coordIndex" => coord_index = Some(v),
                other => self.warn_field(other),
            }
        }
        // `expandLineIndex( undefined )` throws in JS.
        let coord_index =
            coord_index.ok_or(VrmlError::Malformed("IndexedLineSet without coordIndex"))?;
        let expanded = expand_line_index(coord_index)?;
        let mut color_attribute = None;
        if let Some(color) = &color {
            let mut c = if color_per_vertex.is_true() {
                if let Some(ci) = nonempty(color_index) {
                    let eci = expand_line_index(ci)?;
                    attribute_from_indexed(expanded.len(), &eci, color, 3)?
                } else {
                    to_non_indexed(&expanded, &f32_array(color), 3)?
                }
            } else if let Some(ci) = nonempty(color_index) {
                let flat = flatten_data(color, ci)?;
                let lines = expand_line_data(&flat, coord_index)?;
                attribute_from_line_data(expanded.len(), &lines)?
            } else {
                let lines = expand_line_data(color, coord_index)?;
                attribute_from_line_data(expanded.len(), &lines)?
            };
            convert_colors_to_linear(&mut c);
            color_attribute = Some(c);
        }
        let position = to_non_indexed(&expanded, &f32_array(coord.as_deref().unwrap_or(&[])), 3)?;
        let mut g = BufferGeometryData::new();
        set_attr(&mut g, "position", position, 3)?;
        if let Some(c) = color_attribute {
            set_attr(&mut g, "color", c, 3)?;
        }
        Ok(VrmlGeometry {
            name: String::new(),
            kind: VrmlGeometryKind::Buffer {
                data: g,
                primitive: Some(VrmlPrimitiveType::Line),
                solid: None,
            },
        })
    }

    /// `buildPointSetNode( node )`
    fn point_set(&mut self, node: &'t VrmlNode) -> Result<VrmlGeometry, VrmlError> {
        let (mut color, mut coord) = (None, None);
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "color" => {
                    if !is_null(v) {
                        color = self.data(v)?;
                    }
                }
                "coord" => {
                    if !is_null(v) {
                        coord = self.data(v)?;
                    }
                }
                other => self.warn_field(other),
            }
        }
        let mut g = BufferGeometryData::new();
        let position = f32_array(coord.as_deref().unwrap_or(&[]));
        check_len(position.len())?;
        set_attr(&mut g, "position", position, 3)?;
        if let Some(color) = &color {
            let mut c = f32_array(color);
            check_len(c.len())?;
            c.truncate(c.len() - c.len() % 3);
            convert_colors_to_linear(&mut c);
            set_attr(&mut g, "color", c, 3)?;
        }
        Ok(VrmlGeometry {
            name: String::new(),
            kind: VrmlGeometryKind::Buffer {
                data: g,
                primitive: Some(VrmlPrimitiveType::Points),
                solid: None,
            },
        })
    }

    /// `buildBoxNode( node )`
    fn box_node(&mut self, node: &'t VrmlNode) -> VrmlGeometry {
        let (mut x, mut y, mut z) = (Jv::Num(2.0), Jv::Num(2.0), Jv::Num(2.0));
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "size" => {
                    x = Jv::from(v.first());
                    y = Jv::from(v.get(1));
                    z = Jv::from(v.get(2));
                }
                other => self.warn_field(other),
            }
        }
        // BoxGeometry( width = 1, height = 1, depth = 1 )
        let params = VrmlBoxParams {
            width: x.num_or(1.0),
            height: y.num_or(1.0),
            depth: z.num_or(1.0),
        };
        VrmlGeometry {
            name: String::new(),
            kind: VrmlGeometryKind::Box(params),
        }
    }

    /// `buildConeNode( node )`
    fn cone_node(&mut self, node: &'t VrmlNode) -> VrmlGeometry {
        let (mut radius, mut height, mut open_ended) = (Jv::Num(1.0), Jv::Num(2.0), false);
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "bottom" => open_ended = !jv(v).truthy(),
                "bottomRadius" => radius = jv(v),
                "height" => height = jv(v),
                "side" => {}
                other => self.warn_field(other),
            }
        }
        // ConeGeometry( radius = 1, height = 1, ... )
        let params = VrmlConeParams {
            radius: radius.num_or(1.0),
            height: height.num_or(1.0),
            radial_segments: 16,
            height_segments: 1,
            open_ended,
            theta_start: PI / 2.0,
            theta_length: 2.0 * PI,
            rotate_y: PI / 2.0,
        };
        VrmlGeometry {
            name: String::new(),
            kind: VrmlGeometryKind::Cone(params),
        }
    }

    /// `buildCylinderNode( node )`
    fn cylinder_node(&mut self, node: &'t VrmlNode) -> VrmlGeometry {
        let (mut radius, mut height) = (Jv::Num(1.0), Jv::Num(2.0));
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "bottom" | "side" | "top" => {}
                "radius" => radius = jv(v),
                "height" => height = jv(v),
                other => self.warn_field(other),
            }
        }
        // CylinderGeometry( radiusTop = 1, radiusBottom = 1, height = 1, ... )
        let params = VrmlCylinderParams {
            radius_top: radius.num_or(1.0),
            radius_bottom: radius.num_or(1.0),
            height: height.num_or(1.0),
            radial_segments: 16,
            height_segments: 1,
            open_ended: false,
            theta_start: PI / 2.0,
            theta_length: 2.0 * PI,
            rotate_y: PI / 2.0,
        };
        VrmlGeometry {
            name: String::new(),
            kind: VrmlGeometryKind::Cylinder(params),
        }
    }

    /// `buildSphereNode( node )`
    fn sphere_node(&mut self, node: &'t VrmlNode) -> VrmlGeometry {
        let mut radius = Jv::Num(1.0);
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "radius" => radius = jv(v),
                other => self.warn_field(other),
            }
        }
        // SphereGeometry( radius = 1, 16, 16, - Math.PI / 2 )
        let params = VrmlSphereParams {
            radius: radius.num_or(1.0),
            width_segments: 16.0,
            height_segments: 16.0,
            phi_start: -PI / 2.0,
            phi_length: 2.0 * PI,
            theta_start: 0.0,
            theta_length: PI,
        };
        VrmlGeometry {
            name: String::new(),
            kind: VrmlGeometryKind::Sphere(params),
        }
    }

    /// `buildElevationGridNode( node )`
    fn elevation_grid(&mut self, node: &'t VrmlNode) -> Result<VrmlGeometry, VrmlError> {
        let (mut color, mut normal, mut tex_coord) = (None, None, None);
        let mut height: Option<&[VrmlValue]> = None;
        let (mut color_per_vertex, mut normal_per_vertex, mut solid, mut ccw) = (
            Jv::Bool(true),
            Jv::Bool(true),
            Jv::Bool(true),
            Jv::Bool(true),
        );
        let mut crease_angle = Jv::Num(0.0);
        let (mut x_dimension, mut z_dimension, mut x_spacing, mut z_spacing) =
            (Jv::Num(2.0), Jv::Num(2.0), Jv::Num(1.0), Jv::Num(1.0));
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "color" => {
                    if !is_null(v) {
                        color = self.data(v)?;
                    }
                }
                "normal" => {
                    if !is_null(v) {
                        normal = self.data(v)?;
                    }
                }
                "texCoord" => {
                    if !is_null(v) {
                        tex_coord = self.data(v)?;
                    }
                }
                "height" => height = Some(v),
                "ccw" => ccw = jv(v),
                "colorPerVertex" => color_per_vertex = jv(v),
                "creaseAngle" => crease_angle = jv(v),
                "normalPerVertex" => normal_per_vertex = jv(v),
                "solid" => solid = jv(v),
                "xDimension" => x_dimension = jv(v),
                "xSpacing" => x_spacing = jv(v),
                "zDimension" => z_dimension = jv(v),
                "zSpacing" => z_spacing = jv(v),
                other => self.warn_field(other),
            }
        }
        let (xd, zd, xs, zs) = (
            x_dimension.num(),
            z_dimension.num(),
            x_spacing.num(),
            z_spacing.num(),
        );
        let (nx, nz) = (js::loop_count(xd), js::loop_count(zd));
        if nx * nz * 3.0 > MAX_OUTPUT_SCALARS as f64 {
            return Err(VrmlError::Limit);
        }
        let (nx, nz) = (nx as usize, nz as usize);
        let mut vertices = Vec::with_capacity(nx * nz * 3);
        let mut normals = Vec::new();
        let mut colors = Vec::new();
        let mut uvs = Vec::with_capacity(nx * nz * 2);
        for i in 0..nz {
            for j in 0..nx {
                // compute a row major index
                let index = (i as f64) * xd + j as f64;
                let h = height.ok_or(VrmlError::Malformed("ElevationGrid without height"))?;
                vertices.extend([
                    xs * j as f64,
                    js::to_number(val_at(h, index)),
                    zs * i as f64,
                ]);
                if let Some(color) = &color {
                    if color_per_vertex.is_true() {
                        colors.extend([
                            at(color, index * 3.0),
                            at(color, index * 3.0 + 1.0),
                            at(color, index * 3.0 + 2.0),
                        ]);
                    }
                }
                if let Some(normal) = &normal {
                    if normal_per_vertex.is_true() {
                        normals.extend([
                            at(normal, index * 3.0),
                            at(normal, index * 3.0 + 1.0),
                            at(normal, index * 3.0 + 2.0),
                        ]);
                    }
                }
                if let Some(t) = &tex_coord {
                    uvs.extend([at(t, index * 2.0), at(t, index * 2.0 + 1.0)]);
                } else {
                    uvs.extend([j as f64 / (xd - 1.0), i as f64 / (zd - 1.0)]);
                }
            }
        }
        let (qx, qz) = (js::loop_count(xd - 1.0), js::loop_count(zd - 1.0));
        if qx * qz * 18.0 > MAX_OUTPUT_SCALARS as f64 {
            return Err(VrmlError::Limit);
        }
        let (qx, qz) = (qx as usize, qz as usize);
        let mut indices = Vec::with_capacity(qx * qz * 6);
        for i in 0..qx {
            for j in 0..qz {
                let (fi, fj) = (i as f64, j as f64);
                let a = fi + fj * xd;
                let b = fi + (fj + 1.0) * xd;
                let c = (fi + 1.0) + (fj + 1.0) * xd;
                let d = (fi + 1.0) + fj * xd;
                if ccw.is_true() {
                    indices.extend([a, b, c, c, d, a]);
                } else {
                    indices.extend([a, c, b, c, a, d]);
                }
            }
        }
        let position = to_non_indexed(&indices, &f32_array(&vertices), 3)?;
        let uv = to_non_indexed(&indices, &f32_array(&uvs), 2)?;
        let mut color_attribute = None;
        if let Some(color) = &color {
            let mut c = if color_per_vertex.is_false() {
                for i in 0..qx {
                    for j in 0..qz {
                        let index = i as f64 + j as f64 * (xd - 1.0);
                        let rgb = [
                            at(color, index * 3.0),
                            at(color, index * 3.0 + 1.0),
                            at(color, index * 3.0 + 2.0),
                        ];
                        // one color per quad
                        for _ in 0..6 {
                            colors.extend(rgb);
                        }
                    }
                }
                f32_array(&colors)
            } else {
                to_non_indexed(&indices, &f32_array(&colors), 3)?
            };
            convert_colors_to_linear(&mut c);
            color_attribute = Some(c);
        }
        let normal_attribute = if let Some(normal) = &normal {
            if normal_per_vertex.is_false() {
                for i in 0..qx {
                    for j in 0..qz {
                        let index = i as f64 + j as f64 * (xd - 1.0);
                        let xyz = [
                            at(normal, index * 3.0),
                            at(normal, index * 3.0 + 1.0),
                            at(normal, index * 3.0 + 2.0),
                        ];
                        // one normal per quad
                        for _ in 0..6 {
                            normals.extend(xyz);
                        }
                    }
                }
                f32_array(&normals)
            } else {
                to_non_indexed(&indices, &f32_array(&normals), 3)?
            }
        } else {
            compute_normal_attribute(&indices, Some(&vertices), &crease_angle)?
        };
        let mut g = BufferGeometryData::new();
        set_attr(&mut g, "position", position, 3)?;
        set_attr(&mut g, "normal", normal_attribute, 3)?;
        set_attr(&mut g, "uv", uv, 2)?;
        if let Some(c) = color_attribute {
            set_attr(&mut g, "color", c, 3)?;
        }
        Ok(mesh_geometry(g, &solid))
    }

    /// `buildExtrusionNode( node )`
    fn extrusion(&mut self, node: &'t VrmlNode) -> Result<VrmlGeometry, VrmlError> {
        static CROSS_SECTION: [VrmlValue; 10] = [
            VrmlValue::Number(1.0),
            VrmlValue::Number(1.0),
            VrmlValue::Number(1.0),
            VrmlValue::Number(-1.0),
            VrmlValue::Number(-1.0),
            VrmlValue::Number(-1.0),
            VrmlValue::Number(-1.0),
            VrmlValue::Number(1.0),
            VrmlValue::Number(1.0),
            VrmlValue::Number(1.0),
        ];
        static SPINE: [VrmlValue; 6] = [
            VrmlValue::Number(0.0),
            VrmlValue::Number(0.0),
            VrmlValue::Number(0.0),
            VrmlValue::Number(0.0),
            VrmlValue::Number(1.0),
            VrmlValue::Number(0.0),
        ];
        static SCALE: [VrmlValue; 2] = [VrmlValue::Number(1.0), VrmlValue::Number(1.0)];
        static ORIENTATION: [VrmlValue; 4] = [
            VrmlValue::Number(0.0),
            VrmlValue::Number(0.0),
            VrmlValue::Number(1.0),
            VrmlValue::Number(0.0),
        ];
        let mut cross_section: &[VrmlValue] = &CROSS_SECTION;
        let mut spine: &[VrmlValue] = &SPINE;
        let mut scale: &[VrmlValue] = &SCALE;
        let mut orientation: &[VrmlValue] = &ORIENTATION;
        let (mut begin_cap, mut ccw, mut end_cap, mut solid) = (
            Jv::Bool(true),
            Jv::Bool(true),
            Jv::Bool(true),
            Jv::Bool(true),
        );
        let mut crease_angle = Jv::Num(0.0);
        for f in &node.fields {
            let v = f.values.as_slice();
            match f.name.as_str() {
                "beginCap" => begin_cap = jv(v),
                "ccw" => ccw = jv(v),
                "convex" => {}
                "creaseAngle" => crease_angle = jv(v),
                "crossSection" => cross_section = v,
                "endCap" => end_cap = jv(v),
                "orientation" => orientation = v,
                "scale" => scale = v,
                "solid" => solid = jv(v),
                // only extrusion along the Y-axis are supported so far
                "spine" => spine = v,
                other => self.warn_field(other),
            }
        }
        let cl = cross_section.len();
        let cross_section_closed = js::strict_eq(
            cross_section.first(),
            cl.checked_sub(2).and_then(|i| cross_section.get(i)),
        ) && js::strict_eq(
            cross_section.get(1),
            cl.checked_sub(1).and_then(|i| cross_section.get(i)),
        );
        let (cs, sp, sc, or) = (
            to_f64s(cross_section),
            to_f64s(spine),
            to_f64s(scale),
            to_f64s(orientation),
        );

        // vertices
        let rings = spine.len().div_ceil(3);
        let per_ring = cl.div_ceil(2);
        if (rings as f64) * (per_ring as f64) * 3.0 > MAX_OUTPUT_SCALARS as f64 {
            return Err(VrmlError::Limit);
        }
        let mut vertices = Vec::with_capacity(rings * per_ring * 3);
        let (mut i, mut j, mut o) = (0usize, 0usize, 0usize);
        while i < spine.len() {
            let fi = i as f64;
            let spine_vector = [at(&sp, fi), at(&sp, fi + 1.0), at(&sp, fi + 2.0)];
            // a single scale or orientation value is applied at all spine points
            let s = if scale.len() == 2 { 0.0 } else { j as f64 };
            let r = if orientation.len() == 4 {
                0.0
            } else {
                o as f64
            };
            let scaling = [at(&sc, s), 1.0, at(&sc, s + 1.0)];
            let axis = [at(&or, r), at(&or, r + 1.0), at(&or, r + 2.0)];
            let angle = at(&or, r + 3.0);
            let q = quat_from_axis_angle(axis, angle);
            let mut k = 0usize;
            while k < cl {
                let fk = k as f64;
                let vertex = [
                    at(&cs, fk) * scaling[0],
                    0.0 * scaling[1],
                    at(&cs, fk + 1.0) * scaling[2],
                ];
                let vertex = apply_quaternion(vertex, q);
                vertices.extend([
                    vertex[0] + spine_vector[0],
                    vertex[1] + spine_vector[1],
                    vertex[2] + spine_vector[2],
                ]);
                k += 2;
            }
            i += 3;
            j += 2;
            o += 4;
        }

        // indices
        let spine_count = spine.len() as f64 / 3.0;
        let cross_section_count = cl as f64 / 2.0;
        let (li, lj) = (
            js::loop_count(spine_count - 1.0),
            js::loop_count(cross_section_count - 1.0),
        );
        if li * lj * 6.0 * 3.0 > MAX_OUTPUT_SCALARS as f64 {
            return Err(VrmlError::Limit);
        }
        let mut indices = Vec::new();
        for i in 0..li as usize {
            for j in 0..lj as usize {
                let (fi, fj) = (i as f64, j as f64);
                let a = fj + fi * cross_section_count;
                let mut b = (fj + 1.0) + fi * cross_section_count;
                let c = fj + (fi + 1.0) * cross_section_count;
                let mut d = (fj + 1.0) + (fi + 1.0) * cross_section_count;
                if fj == cross_section_count - 2.0 && cross_section_closed {
                    b = fi * cross_section_count;
                    d = (fi + 1.0) * cross_section_count;
                }
                if ccw.is_true() {
                    indices.extend([a, b, c, c, b, d]);
                } else {
                    indices.extend([a, c, b, c, d, b]);
                }
            }
        }

        // triangulate cap
        if begin_cap.is_true() || end_cap.is_true() {
            let mut contour = Vec::with_capacity(per_ring);
            let mut i = 0usize;
            while i < cl {
                contour.push(Vector2::new(
                    at(&cs, i as f64) as f32,
                    at(&cs, i as f64 + 1.0) as f32,
                ));
                i += 2;
            }
            let faces = match ShapeUtils::triangulate_shape(&contour, &[]) {
                Ok(f) => f,
                Err(_) => {
                    self.warnings.push("VRMLLoader (Rust port): Extrusion cap triangulation rejected the crossSection; caps omitted".into());
                    Vec::new()
                }
            };
            check_len(
                indices
                    .len()
                    .saturating_add(faces.len().saturating_mul(6))
                    .saturating_mul(3),
            )?;
            if begin_cap.is_true() {
                for face in &faces {
                    let [f0, f1, f2] = face.map(f64::from);
                    if ccw.is_true() {
                        indices.extend([f0, f1, f2]);
                    } else {
                        indices.extend([f0, f2, f1]);
                    }
                }
            }
            if end_cap.is_true() {
                // references to the first vertex of the last cross section
                let offset = cross_section_count * (spine_count - 1.0);
                for face in &faces {
                    let [f0, f1, f2] = face.map(f64::from);
                    if ccw.is_true() {
                        indices.extend([offset + f0, offset + f2, offset + f1]);
                    } else {
                        indices.extend([offset + f0, offset + f1, offset + f2]);
                    }
                }
            }
        }

        let position = to_non_indexed(&indices, &f32_array(&vertices), 3)?;
        let normal = compute_normal_attribute(&indices, Some(&vertices), &crease_angle)?;
        let mut g = BufferGeometryData::new();
        set_attr(&mut g, "position", position, 3)?;
        set_attr(&mut g, "normal", normal, 3)?;
        // no uvs yet
        Ok(mesh_geometry(g, &solid))
    }
}

/// `parseTree( tree )`: returns `(scene.children, scene.userData.worldInfo,
/// unsupported node names, warnings)`.
#[allow(clippy::type_complexity)]
pub(super) fn build_scene(
    tree: &VrmlTree,
    base: &str,
) -> Result<
    (
        Vec<VrmlObject>,
        Option<VrmlWorldInfo>,
        Vec<String>,
        Vec<String>,
    ),
    VrmlError,
> {
    let mut b = Builder {
        tree,
        node_map: HashMap::new(),
        cache: (0..tree.nodes.len()).map(|_| Slot::Unbuilt).collect(),
        depth: 0,
        base: base.to_string(),
        warnings: Vec::new(),
        unsupported: Vec::new(),
    };
    // first iteration: build nodemap based on DEF statements
    for &root in &tree.roots {
        b.build_node_map(root);
    }
    // second iteration: build nodes
    let mut children = Vec::new();
    let mut world_info = None;
    for &root in &tree.roots {
        let (built, _) = b.get_id(root)?;
        match built {
            Some(Built::Object(o)) => children.push(o),
            Some(Built::WorldInfo(w)) if tree.nodes[root].name == "WorldInfo" => {
                world_info = Some(w)
            }
            _ => {}
        }
    }
    Ok((children, world_info, b.unsupported, b.warnings))
}

fn nums<const N: usize>(v: &[VrmlValue]) -> [f64; N] {
    std::array::from_fn(|i| n(v, i))
}

/// Viewpoint / light records (not built by the JS; VRML97 defaults).
pub(super) fn aux_records(tree: &VrmlTree) -> Vec<VrmlAuxRecord> {
    let mut out = Vec::new();
    for (id, node) in tree.nodes.iter().enumerate() {
        match node.name.as_str() {
            "Viewpoint" => {
                let mut vp = VrmlViewpoint {
                    node: id,
                    def: node.def.clone(),
                    field_of_view: std::f64::consts::FRAC_PI_4,
                    jump: true,
                    orientation: [0.0, 0.0, 1.0, 0.0],
                    position: [0.0, 0.0, 10.0],
                    description: String::new(),
                };
                for f in &node.fields {
                    let v = f.values.as_slice();
                    match f.name.as_str() {
                        "fieldOfView" => vp.field_of_view = n(v, 0),
                        "jump" => vp.jump = jv(v).truthy(),
                        "orientation" => vp.orientation = nums(v),
                        "position" => vp.position = nums(v),
                        "description" => vp.description = js::to_js_string(&jv(v)),
                        _ => {}
                    }
                }
                out.push(VrmlAuxRecord::Viewpoint(vp));
            }
            "DirectionalLight" | "PointLight" | "SpotLight" => {
                let kind = match node.name.as_str() {
                    "DirectionalLight" => VrmlLightKind::Directional,
                    "PointLight" => VrmlLightKind::Point,
                    _ => VrmlLightKind::Spot,
                };
                let mut l = VrmlLight {
                    node: id,
                    def: node.def.clone(),
                    kind,
                    ambient_intensity: 0.0,
                    color: [1.0; 3],
                    intensity: 1.0,
                    on: true,
                    direction: [0.0, 0.0, -1.0],
                    location: [0.0; 3],
                    attenuation: [1.0, 0.0, 0.0],
                    radius: 100.0,
                    beam_width: std::f64::consts::FRAC_PI_2,
                    cut_off_angle: std::f64::consts::FRAC_PI_4,
                };
                for f in &node.fields {
                    let v = f.values.as_slice();
                    match f.name.as_str() {
                        "ambientIntensity" => l.ambient_intensity = n(v, 0),
                        "color" => l.color = nums(v),
                        "intensity" => l.intensity = n(v, 0),
                        "on" => l.on = jv(v).truthy(),
                        "direction" => l.direction = nums(v),
                        "location" => l.location = nums(v),
                        "attenuation" => l.attenuation = nums(v),
                        "radius" => l.radius = n(v, 0),
                        "beamWidth" => l.beam_width = n(v, 0),
                        "cutOffAngle" => l.cut_off_angle = n(v, 0),
                        _ => {}
                    }
                }
                out.push(VrmlAuxRecord::Light(l));
            }
            _ => {}
        }
    }
    out
}
