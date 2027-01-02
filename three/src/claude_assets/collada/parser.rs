//! `ColladaParser` of r188 `examples/jsm/loaders/collada/ColladaParser.js`.
use super::m4;
use super::{
    js_get, js_max, js_parse_float, js_parse_int, js_parse_int_opt, key_null, parse_floats,
    parse_id, parse_ints, parse_strings, srgb_to_linear, ColladaAnimationChannel,
    ColladaAnimationClipData, ColladaAnimationData, ColladaAnimationSampler, ColladaAsset,
    ColladaBindJointAxis, ColladaCameraData, ColladaCameraOptics, ColladaControllerData,
    ColladaEffectData, ColladaEffectExtra, ColladaEffectExtraTechnique, ColladaEffectParameter,
    ColladaEffectParameterValue, ColladaEffectProfile, ColladaEffectSampler, ColladaEffectSurface,
    ColladaEffectTechnique, ColladaEffectTexture, ColladaError, ColladaExtraBump,
    ColladaGeometryData, ColladaImageData, ColladaInput, ColladaKinematicsAttachment,
    ColladaKinematicsJoint, ColladaKinematicsLink, ColladaKinematicsModel, ColladaKinematicsScene,
    ColladaLibrary, ColladaLightData, ColladaLightParameters, ColladaMaterialData, ColladaNodeData,
    ColladaNodeInstance, ColladaPhysicsModel, ColladaPrimitive, ColladaRigidBody, ColladaSkinData,
    ColladaSkinJoints, ColladaSource, ColladaSourceArray, ColladaTextureExtra, ColladaTransform,
    ColladaTransformData, ColladaTransformObject, ColladaVertexWeights, ColladaVisualSceneChild,
    ColladaVisualSceneData, JsMap,
};
use crate::claude_assets::xml::{self, XmlElement};

type R<T> = Result<T, ColladaError>;

pub(super) struct Parsed {
    pub library: ColladaLibrary,
    pub asset: ColladaAsset,
    pub collada: XmlElement,
    pub version: Option<String>,
}

/// Non recursive `getElementsByTagName( xml, name )[ 0 ]`.
pub(super) fn first_child<'a>(x: &'a XmlElement, name: &str) -> Option<&'a XmlElement> {
    x.elements().find(|e| e.name == name)
}
/// Non recursive `getElementsByTagName( xml, name )`.
pub(super) fn children<'a>(
    x: &'a XmlElement,
    name: &'a str,
) -> impl Iterator<Item = &'a XmlElement> + 'a {
    x.elements().filter(move |e| e.name == name)
}
/// Recursive DOM `element.getElementsByTagName( name )` (descendants only).
pub(super) fn descendants<'a>(x: &'a XmlElement, name: &str, out: &mut Vec<&'a XmlElement>) {
    let mut stack: Vec<&XmlElement> = x.elements().collect();
    stack.reverse();
    while let Some(e) = stack.pop() {
        if e.name == name {
            out.push(e);
        }
        let n = stack.len();
        stack.extend(e.elements());
        stack[n..].reverse();
    }
}
fn req_attr<'a>(x: &'a XmlElement, name: &str, what: &'static str) -> R<&'a str> {
    x.attr(name).ok_or(ColladaError::Malformed(what))
}

struct Parser {
    count: usize,
    uuid: usize,
    library: ColladaLibrary,
}

/// `ColladaParser.parse( text )` for non-empty text.
pub(super) fn parse(text: &str) -> R<Parsed> {
    let mut collada = xml::parse(text)?;
    if collada.name != "COLLADA" {
        return Err(ColladaError::Malformed("missing COLLADA root"));
    }
    let version = collada.attr("version").map(str::to_owned);
    let asset = parse_asset(
        first_child(&collada, "asset").ok_or(ColladaError::Malformed("missing asset"))?,
    );
    let mut p = Parser {
        count: 0,
        uuid: 0,
        library: ColladaLibrary::default(),
    };
    p.prepare_nodes(&mut collada);
    let c = &collada;
    p.parse_library(
        c,
        "library_animations",
        "animation",
        Parser::parse_animation,
    )?;
    p.parse_library(
        c,
        "library_animation_clips",
        "animation_clip",
        Parser::parse_animation_clip,
    )?;
    p.parse_library(
        c,
        "library_controllers",
        "controller",
        Parser::parse_controller,
    )?;
    p.parse_library(c, "library_images", "image", Parser::parse_image)?;
    p.parse_library(c, "library_effects", "effect", Parser::parse_effect)?;
    p.parse_library(c, "library_materials", "material", Parser::parse_material)?;
    p.parse_library(c, "library_cameras", "camera", Parser::parse_camera)?;
    p.parse_library(c, "library_lights", "light", Parser::parse_light)?;
    p.parse_library(c, "library_geometries", "geometry", Parser::parse_geometry)?;
    p.parse_library(c, "library_nodes", "node", |p, x| {
        p.parse_node(x).map(|_| ())
    })?;
    p.parse_library(
        c,
        "library_visual_scenes",
        "visual_scene",
        Parser::parse_visual_scene,
    )?;
    p.parse_library(c, "library_joints", "joint", Parser::parse_library_joint)?;
    p.parse_library(
        c,
        "library_kinematics_models",
        "kinematics_model",
        Parser::parse_kinematics_model,
    )?;
    p.parse_library(
        c,
        "library_physics_models",
        "physics_model",
        Parser::parse_physics_model,
    )?;
    p.parse_library(
        c,
        "scene",
        "instance_kinematics_scene",
        Parser::parse_kinematics_scene,
    )?;
    Ok(Parsed {
        library: p.library,
        asset,
        collada,
        version,
    })
}

fn parse_asset(x: &XmlElement) -> ColladaAsset {
    let unit = match first_child(x, "unit").and_then(|u| u.attr("meter")) {
        Some(m) => js_parse_float(m),
        None => 1.0,
    };
    let up_axis = first_child(x, "up_axis").map_or_else(|| "Y_UP".to_owned(), XmlElement::text);
    ColladaAsset { unit, up_axis }
}

/// `parseSource`.
pub(super) fn parse_source(x: &XmlElement) -> ColladaSource {
    let mut data = ColladaSource {
        array: ColladaSourceArray::Floats(Vec::new()),
        stride: 3.0,
    };
    for child in x.elements() {
        match child.name.as_str() {
            "float_array" => data.array = ColladaSourceArray::Floats(parse_floats(&child.text())),
            "Name_array" => data.array = ColladaSourceArray::Names(parse_strings(&child.text())),
            "technique_common" => {
                if let Some(accessor) = first_child(child, "accessor") {
                    data.stride = js_parse_int_opt(accessor.attr("stride"));
                }
            }
            _ => {}
        }
    }
    data
}

/// `new Vector3().fromArray( array )`.
fn vec3(a: &[f64]) -> [f64; 3] {
    [js_get(a, 0.0), js_get(a, 1.0), js_get(a, 2.0)]
}

impl Parser {
    fn generate_id(&mut self) -> String {
        let id = format!("three_default_{}", self.count);
        self.count += 1;
        id
    }

    fn prepare_nodes(&mut self, root: &mut XmlElement) {
        // Document-order walk of all descendants (`getElementsByTagName`).
        fn walk(p: &mut Parser, e: &mut XmlElement) {
            for child in e.children.iter_mut() {
                if let xml::XmlNode::Element(c) = child {
                    if c.name == "node" && c.attr("id").is_none() {
                        let id = p.generate_id();
                        c.attributes.push(("id".to_owned(), id));
                    }
                    walk(p, c);
                }
            }
        }
        walk(self, root);
    }

    fn parse_library(
        &mut self,
        x: &XmlElement,
        library: &str,
        node: &str,
        f: impl Fn(&mut Self, &XmlElement) -> R<()>,
    ) -> R<()> {
        if let Some(lib) = first_child(x, library) {
            for e in children(lib, node) {
                f(self, e)?;
            }
        }
        Ok(())
    }

    // animation

    fn parse_animation(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaAnimationData::default();
        let mut has_children = false;
        for child in x.elements() {
            match child.name.as_str() {
                "source" => data
                    .sources
                    .insert(key_null(child.attr("id")), parse_source(child)),
                "sampler" => data
                    .samplers
                    .insert(key_null(child.attr("id")), parse_animation_sampler(child)?),
                "channel" => data.channels.insert(
                    key_null(child.attr("target")),
                    parse_animation_channel(child)?,
                ),
                "animation" => {
                    self.parse_animation(child)?;
                    has_children = true;
                }
                _ => {}
            }
        }
        if !has_children {
            let id = match x.attr("id") {
                Some(id) if !id.is_empty() => id.to_owned(),
                _ => {
                    let id = format!("three_uuid_{}", self.uuid);
                    self.uuid += 1;
                    id
                }
            };
            self.library.animations.insert(id, data);
        }
        Ok(())
    }

    fn parse_animation_clip(&mut self, x: &XmlElement) -> R<()> {
        let num = |name: &str| match x.attr(name) {
            Some(v) if !v.is_empty() => js_parse_float(v),
            _ => 0.0,
        };
        let mut data = ColladaAnimationClipData {
            name: match x.attr("id") {
                Some(id) if !id.is_empty() => id.to_owned(),
                _ => "default".to_owned(),
            },
            start: num("start"),
            end: num("end"),
            animations: Vec::new(),
        };
        for child in children(x, "instance_animation") {
            data.animations
                .push(parse_id(req_attr(child, "url", "instance_animation url")?));
        }
        self.library.clips.insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // controller

    fn parse_controller(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaControllerData::default();
        for child in x.elements() {
            match child.name.as_str() {
                "skin" => {
                    data.id = Some(parse_id(req_attr(child, "source", "skin source")?));
                    data.skin = Some(parse_skin(child)?);
                }
                "morph" => {
                    data.id = Some(parse_id(req_attr(child, "source", "morph source")?));
                    data.morph = true;
                }
                _ => {}
            }
        }
        self.library
            .controllers
            .insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // image

    fn parse_image(&mut self, x: &XmlElement) -> R<()> {
        let init_from = first_child(x, "init_from")
            .ok_or(ColladaError::Malformed("image without init_from"))?
            .text();
        self.library
            .images
            .insert(key_null(x.attr("id")), ColladaImageData { init_from });
        Ok(())
    }

    // effect

    fn parse_effect(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaEffectData::default();
        for child in children(x, "profile_COMMON") {
            data.profile = Some(parse_effect_profile_common(child));
        }
        self.library.effects.insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // material

    fn parse_material(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaMaterialData {
            name: x.attr("name").map(str::to_owned),
            url: None,
        };
        for child in children(x, "instance_effect") {
            data.url = Some(parse_id(req_attr(child, "url", "instance_effect url")?));
        }
        self.library.materials.insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // camera

    fn parse_camera(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaCameraData {
            name: x.attr("name").map(str::to_owned),
            optics: None,
        };
        for child in children(x, "optics") {
            data.optics = Some(parse_camera_optics(child));
        }
        self.library.cameras.insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // light

    fn parse_light(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaLightData::default();
        for child in children(x, "technique_common") {
            data = parse_light_technique(child);
        }
        self.library.lights.insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // geometry

    fn parse_geometry(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaGeometryData {
            name: x.attr("name").map(str::to_owned),
            ..Default::default()
        };
        let Some(mesh) = first_child(x, "mesh") else {
            return Ok(());
        };
        for child in mesh.elements() {
            let id = child.attr("id");
            match child.name.as_str() {
                "source" => data.sources.insert(key_null(id), parse_source(child)),
                "vertices" => data.vertices = parse_geometry_vertices(child)?,
                "polygons" | "lines" | "linestrips" | "polylist" | "triangles" => {
                    data.primitives.push(parse_geometry_primitive(child)?)
                }
                _ => {}
            }
        }
        self.library.geometries.insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // kinematics

    fn parse_library_joint(&mut self, x: &XmlElement) -> R<()> {
        let j = parse_kinematics_joint(x)?;
        self.library.joints.insert(key_null(x.attr("id")), j);
        Ok(())
    }

    fn parse_kinematics_model(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaKinematicsModel {
            name: x
                .attr("name")
                .filter(|s| !s.is_empty())
                .unwrap_or("")
                .to_owned(),
            ..Default::default()
        };
        for child in children(x, "technique_common") {
            for c in child.elements() {
                match c.name.as_str() {
                    "joint" => data
                        .joints
                        .insert(key_null(c.attr("sid")), parse_kinematics_joint(c)?),
                    "instance_joint" => {
                        let url = parse_id(req_attr(c, "url", "instance_joint url")?);
                        let j = self.library.joints.get(&url).cloned().flatten();
                        data.joints.insert(key_null(c.attr("sid")), j);
                    }
                    "link" => data.links.push(parse_kinematics_link(c)?),
                    _ => {}
                }
            }
        }
        self.library
            .kinematics_models
            .insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // physics

    fn parse_physics_model(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaPhysicsModel {
            name: x.attr("name").unwrap_or("").to_owned(),
            rigid_bodies: JsMap::new(),
        };
        for child in children(x, "rigid_body") {
            let mut body = ColladaRigidBody::default();
            for tc in children(child, "technique_common") {
                for c in tc.elements() {
                    match c.name.as_str() {
                        "inertia" => body.inertia = Some(parse_floats(&c.text())),
                        "mass" => body.mass = parse_floats(&c.text()).first().copied(),
                        _ => {}
                    }
                }
            }
            data.rigid_bodies.insert(key_null(child.attr("name")), body);
        }
        self.library
            .physics_models
            .insert(key_null(x.attr("id")), data);
        Ok(())
    }

    // scene

    fn parse_kinematics_scene(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaKinematicsScene::default();
        for child in children(x, "bind_joint_axis") {
            data.bind_joint_axis
                .push(parse_kinematics_bind_joint_axis(child)?);
        }
        let url = parse_id(req_attr(x, "url", "instance_kinematics_scene url")?);
        self.library.kinematics_scenes.insert(url, data);
        Ok(())
    }

    // nodes

    fn parse_node(&mut self, x: &XmlElement) -> R<ColladaNodeData> {
        let mut data = ColladaNodeData {
            name: x.attr("name").unwrap_or("").to_owned(),
            type_: x.attr("type").map(str::to_owned),
            id: key_null(x.attr("id")),
            sid: x.attr("sid").map(str::to_owned),
            matrix: m4::IDENTITY,
            nodes: Vec::new(),
            instance_cameras: Vec::new(),
            instance_controllers: Vec::new(),
            instance_lights: Vec::new(),
            instance_geometries: Vec::new(),
            instance_nodes: Vec::new(),
            transforms: JsMap::new(),
            transform_data: JsMap::new(),
            transform_order: Vec::new(),
        };
        for child in x.elements() {
            let sid = key_null(child.attr("sid"));
            match child.name.as_str() {
                "node" => {
                    data.nodes.push(key_null(child.attr("id")));
                    self.parse_node(child)?;
                }
                "instance_camera" => data.instance_cameras.push(parse_id(req_attr(
                    child,
                    "url",
                    "instance_camera url",
                )?)),
                "instance_controller" => {
                    data.instance_controllers.push(parse_node_instance(child)?)
                }
                "instance_light" => data.instance_lights.push(parse_id(req_attr(
                    child,
                    "url",
                    "instance_light url",
                )?)),
                "instance_geometry" => data.instance_geometries.push(parse_node_instance(child)?),
                "instance_node" => {
                    data.instance_nodes
                        .push(parse_id(req_attr(child, "url", "instance_node url")?))
                }
                "matrix" => {
                    let array = parse_floats(&child.text());
                    data.matrix =
                        m4::multiply(&data.matrix, &m4::transpose(&m4::from_array(&array)));
                    data.transforms.insert(sid.clone(), child.name.clone());
                    data.transform_data
                        .insert(sid.clone(), ColladaTransformData::Matrix { array });
                    data.transform_order.push(sid);
                }
                "translate" => {
                    let array = parse_floats(&child.text());
                    if array.is_empty() {
                        // `makeTranslation( undefined, ... )` reads `x.isVector3`.
                        return Err(ColladaError::Malformed("empty translate"));
                    }
                    let v = vec3(&array);
                    data.matrix =
                        m4::multiply(&data.matrix, &m4::make_translation(v[0], v[1], v[2]));
                    data.transforms.insert(sid.clone(), child.name.clone());
                    data.transform_data.insert(
                        sid.clone(),
                        ColladaTransformData::Translate {
                            x: v[0],
                            y: v[1],
                            z: v[2],
                        },
                    );
                    data.transform_order.push(sid);
                }
                "rotate" => {
                    let array = parse_floats(&child.text());
                    let angle = m4::deg_to_rad(js_get(&array, 3.0));
                    data.matrix =
                        m4::multiply(&data.matrix, &m4::make_rotation_axis(vec3(&array), angle));
                    data.transforms.insert(sid.clone(), child.name.clone());
                    data.transform_data.insert(
                        sid.clone(),
                        ColladaTransformData::Rotate {
                            axis: vec3(&array),
                            angle: js_get(&array, 3.0),
                        },
                    );
                    data.transform_order.push(sid);
                }
                "scale" => {
                    let array = parse_floats(&child.text());
                    let v = vec3(&array);
                    data.matrix = m4::scale(&data.matrix, v);
                    data.transforms.insert(sid.clone(), child.name.clone());
                    data.transform_data.insert(
                        sid.clone(),
                        ColladaTransformData::Scale {
                            x: v[0],
                            y: v[1],
                            z: v[2],
                        },
                    );
                    data.transform_order.push(sid);
                }
                _ => {}
            }
        }
        // `hasNode`: a duplicate id is excluded from further processing.
        if !self.library.nodes.contains_key(&data.id) {
            self.library.nodes.insert(data.id.clone(), data.clone());
        }
        Ok(data)
    }

    // visual scenes

    fn parse_visual_scene(&mut self, x: &XmlElement) -> R<()> {
        let mut data = ColladaVisualSceneData {
            name: x.attr("name").map(str::to_owned),
            children: Vec::new(),
        };
        for e in children(x, "node") {
            let n = self.parse_node(e)?;
            data.children.push(ColladaVisualSceneChild {
                id: n.id,
                type_: n.type_,
            });
        }
        self.library
            .visual_scenes
            .insert(key_null(x.attr("id")), data);
        Ok(())
    }
}

fn parse_animation_sampler(x: &XmlElement) -> R<ColladaAnimationSampler> {
    let mut data = ColladaAnimationSampler::default();
    for child in children(x, "input") {
        let id = parse_id(req_attr(child, "source", "sampler input source")?);
        data.inputs.insert(key_null(child.attr("semantic")), id);
    }
    Ok(data)
}

fn parse_animation_channel(x: &XmlElement) -> R<ColladaAnimationChannel> {
    let target = req_attr(x, "target", "channel target")?;
    let mut parts = target.split('/');
    let id = parts.next().unwrap_or("").to_owned();
    let mut sid = parts
        .next()
        .ok_or(ColladaError::Malformed("channel target without sid"))?
        .to_owned();
    let array_syntax = sid.contains('(');
    let member_syntax = sid.contains('.');
    let mut member = None;
    let mut indices = None;
    if member_syntax {
        let mut p = sid.split('.');
        let s = p.next().unwrap_or("").to_owned();
        member = p.next().map(str::to_owned);
        sid = s;
    } else if array_syntax {
        let mut p = sid.split('(');
        let s = p.next().unwrap_or("").to_owned();
        indices = Some(p.map(|i| js_parse_int(&i.replacen(')', "", 1))).collect());
        sid = s;
    }
    let sampler = parse_id(req_attr(x, "source", "channel source")?);
    Ok(ColladaAnimationChannel {
        id,
        sid,
        member,
        indices,
        array_syntax,
        member_syntax,
        sampler,
    })
}

fn parse_skin(x: &XmlElement) -> R<ColladaSkinData> {
    let mut data = ColladaSkinData::default();
    for child in x.elements() {
        match child.name.as_str() {
            "bind_shape_matrix" => data.bind_shape_matrix = Some(parse_floats(&child.text())),
            "source" => data
                .sources
                .insert(key_null(child.attr("id")), parse_source(child)),
            "joints" => {
                let mut j = ColladaSkinJoints::default();
                for input in children(child, "input") {
                    let id = parse_id(req_attr(input, "source", "joints input source")?);
                    j.inputs.insert(key_null(input.attr("semantic")), id);
                }
                data.joints = Some(j);
            }
            "vertex_weights" => {
                let mut w = ColladaVertexWeights::default();
                for c in child.elements() {
                    match c.name.as_str() {
                        "input" => {
                            let id =
                                parse_id(req_attr(c, "source", "vertex_weights input source")?);
                            let offset = js_parse_int_opt(c.attr("offset"));
                            w.inputs
                                .insert(key_null(c.attr("semantic")), ColladaInput { id, offset });
                        }
                        "vcount" => w.vcount = Some(parse_ints(&c.text())),
                        "v" => w.v = Some(parse_ints(&c.text())),
                        _ => {}
                    }
                }
                data.vertex_weights = Some(w);
            }
            _ => {}
        }
    }
    Ok(data)
}

fn parse_effect_profile_common(x: &XmlElement) -> ColladaEffectProfile {
    let mut data = ColladaEffectProfile::default();
    for child in x.elements() {
        match child.name.as_str() {
            "newparam" => {
                let sid = key_null(child.attr("sid"));
                for c in child.elements() {
                    match c.name.as_str() {
                        "surface" => {
                            let mut s = ColladaEffectSurface::default();
                            for i in children(c, "init_from") {
                                s.init_from = Some(i.text());
                            }
                            data.surfaces.insert(sid.clone(), s);
                        }
                        "sampler2D" => {
                            let mut s = ColladaEffectSampler::default();
                            for i in children(c, "source") {
                                s.source = Some(i.text());
                            }
                            data.samplers.insert(sid.clone(), s);
                        }
                        _ => {}
                    }
                }
            }
            "technique" => data.technique = Some(parse_effect_technique(child)),
            "extra" => data.extra = Some(parse_effect_extra(child)),
            _ => {}
        }
    }
    data
}

fn parse_effect_technique(x: &XmlElement) -> ColladaEffectTechnique {
    let mut data = ColladaEffectTechnique::default();
    for child in x.elements() {
        match child.name.as_str() {
            "constant" | "lambert" | "blinn" | "phong" => {
                data.type_ = Some(child.name.clone());
                data.parameters = Some(parse_effect_parameters(child));
            }
            "extra" => data.extra = Some(parse_effect_extra(child)),
            _ => {}
        }
    }
    data
}

fn parse_effect_parameters(x: &XmlElement) -> JsMap<ColladaEffectParameterValue> {
    let mut data = JsMap::new();
    for child in x.elements() {
        match child.name.as_str() {
            "emission" | "diffuse" | "specular" | "bump" | "ambient" | "shininess"
            | "transparency" => data.insert(
                child.name.clone(),
                ColladaEffectParameterValue::Parameter(parse_effect_parameter(child)),
            ),
            "transparent" => data.insert(
                child.name.clone(),
                ColladaEffectParameterValue::Transparent {
                    opaque: child.attr("opaque").unwrap_or("A_ONE").to_owned(),
                    data: parse_effect_parameter(child),
                },
            ),
            _ => {}
        }
    }
    data
}

fn parse_effect_parameter(x: &XmlElement) -> ColladaEffectParameter {
    let mut data = ColladaEffectParameter::default();
    for child in x.elements() {
        match child.name.as_str() {
            "color" => data.color = Some(parse_floats(&child.text())),
            "float" => data.float = Some(js_parse_float(&child.text())),
            "texture" => {
                data.texture = Some(ColladaEffectTexture {
                    id: child.attr("texture").map(str::to_owned),
                    texcoord: None,
                    extra: parse_effect_parameter_texture(child),
                })
            }
            _ => {}
        }
    }
    data
}

fn parse_effect_parameter_texture(x: &XmlElement) -> ColladaTextureExtra {
    let mut data = ColladaTextureExtra::default();
    for extra in children(x, "extra") {
        for technique in children(extra, "technique") {
            for child in technique.elements() {
                match child.name.as_str() {
                    "repeatU" | "repeatV" | "offsetU" | "offsetV" => data
                        .technique
                        .insert(child.name.clone(), js_parse_float(&child.text())),
                    "wrapU" | "wrapV" => {
                        let t = child.text();
                        let upper = t.to_uppercase();
                        let v = if upper == "TRUE" {
                            1.0
                        } else if upper == "FALSE" {
                            0.0
                        } else {
                            js_parse_int(&t)
                        };
                        data.technique.insert(child.name.clone(), v);
                    }
                    "bump" => data.bump = Some(parse_effect_extra_technique_bump(child)),
                    _ => {}
                }
            }
        }
    }
    data
}

fn parse_effect_extra(x: &XmlElement) -> ColladaEffectExtra {
    let mut data = ColladaEffectExtra::default();
    for technique in children(x, "technique") {
        let mut t = ColladaEffectExtraTechnique::default();
        for child in technique.elements() {
            match child.name.as_str() {
                "double_sided" => t.double_sided = Some(js_parse_int(&child.text())),
                "bump" => t.bump = Some(parse_effect_extra_technique_bump(child)),
                _ => {}
            }
        }
        data.technique = Some(t);
    }
    data
}

fn parse_effect_extra_technique_bump(x: &XmlElement) -> ColladaExtraBump {
    let mut data = ColladaExtraBump::default();
    for child in children(x, "texture") {
        data.texture = Some(Box::new(ColladaEffectTexture {
            id: child.attr("texture").map(str::to_owned),
            texcoord: child.attr("texcoord").map(str::to_owned),
            extra: parse_effect_parameter_texture(child),
        }));
    }
    data
}

fn parse_camera_optics(x: &XmlElement) -> ColladaCameraOptics {
    if let Some(tc) = first_child(x, "technique_common") {
        let mut data = ColladaCameraOptics::default();
        for child in tc.elements() {
            if child.name == "perspective" || child.name == "orthographic" {
                data.technique = Some(child.name.clone());
                let mut params = JsMap::new();
                for c in child.elements() {
                    if matches!(
                        c.name.as_str(),
                        "xfov" | "yfov" | "xmag" | "ymag" | "znear" | "zfar" | "aspect_ratio"
                    ) {
                        params.insert(c.name.clone(), js_parse_float(&c.text()));
                    }
                }
                data.parameters = Some(params);
            }
        }
        return data;
    }
    ColladaCameraOptics::default()
}

fn parse_light_technique(x: &XmlElement) -> ColladaLightData {
    let mut data = ColladaLightData::default();
    for child in x.elements() {
        if matches!(
            child.name.as_str(),
            "directional" | "point" | "spot" | "ambient"
        ) {
            data.technique = Some(child.name.clone());
            let mut p = ColladaLightParameters::default();
            for c in child.elements() {
                match c.name.as_str() {
                    "color" => {
                        let a = parse_floats(&c.text());
                        p.color = Some(vec3(&a).map(srgb_to_linear));
                    }
                    "falloff_angle" => p.falloff_angle = Some(js_parse_float(&c.text())),
                    "quadratic_attenuation" => {
                        let f = js_parse_float(&c.text());
                        p.distance = Some(if super::truthy(f) {
                            (1.0 / f).sqrt()
                        } else {
                            0.0
                        });
                    }
                    _ => {}
                }
            }
            data.parameters = Some(p);
        }
    }
    data
}

fn parse_geometry_vertices(x: &XmlElement) -> R<JsMap<String>> {
    let mut data = JsMap::new();
    for child in x.elements() {
        let id = parse_id(req_attr(child, "source", "vertices input source")?);
        data.insert(key_null(child.attr("semantic")), id);
    }
    Ok(data)
}

fn parse_geometry_primitive(x: &XmlElement) -> R<ColladaPrimitive> {
    let mut primitive = ColladaPrimitive {
        type_: x.name.clone(),
        material: x.attr("material").map(str::to_owned),
        count: js_parse_int_opt(x.attr("count")),
        inputs: JsMap::new(),
        stride: 0.0,
        has_uv: false,
        vcount: None,
        p: None,
    };
    let mut polygons: Vec<Vec<f64>> = Vec::new();
    for child in x.elements() {
        match child.name.as_str() {
            "input" => {
                let id = parse_id(req_attr(child, "source", "primitive input source")?);
                let semantic = key_null(child.attr("semantic"));
                let offset = js_parse_int_opt(child.attr("offset"));
                let set = js_parse_int_opt(child.attr("set"));
                let inputname = if set > 0.0 {
                    format!(
                        "{semantic}{}",
                        crate::claude_assets::amf::js_int_to_string(set)
                    )
                } else {
                    semantic.clone()
                };
                primitive
                    .inputs
                    .insert(inputname, ColladaInput { id, offset });
                primitive.stride = js_max(primitive.stride, offset + 1.0);
                if semantic == "TEXCOORD" {
                    primitive.has_uv = true;
                }
            }
            "vcount" => primitive.vcount = Some(parse_ints(&child.text())),
            "p" => {
                let p = parse_ints(&child.text());
                polygons.push(p.clone());
                primitive.p = Some(p);
            }
            _ => {}
        }
    }
    if primitive.type_ == "polygons" {
        // each <p> element of <polygons> holds a single polygon
        let stride = primitive.stride;
        primitive.vcount = Some(polygons.iter().map(|p| p.len() as f64 / stride).collect());
        primitive.p = Some(polygons.into_iter().flatten().collect());
    }
    Ok(primitive)
}

fn parse_kinematics_joint(x: &XmlElement) -> R<Option<ColladaKinematicsJoint>> {
    let mut data = None;
    for child in x.elements() {
        if child.name == "prismatic" || child.name == "revolute" {
            data = Some(parse_kinematics_joint_parameter(child)?);
        }
    }
    Ok(data)
}

fn parse_kinematics_joint_parameter(x: &XmlElement) -> R<ColladaKinematicsJoint> {
    let mut data = ColladaKinematicsJoint {
        sid: x.attr("sid").map(str::to_owned),
        name: x.attr("name").unwrap_or("").to_owned(),
        axis: [0.0; 3],
        limits_min: 0.0,
        limits_max: 0.0,
        type_: x.name.clone(),
        static_: false,
        zero_position: 0.0,
        middle_position: 0.0,
    };
    for child in x.elements() {
        match child.name.as_str() {
            "axis" => data.axis = vec3(&parse_floats(&child.text())),
            "limits" => {
                let mut max = Vec::new();
                descendants(child, "max", &mut max);
                let mut min = Vec::new();
                descendants(child, "min", &mut min);
                let max = max
                    .first()
                    .ok_or(ColladaError::Malformed("joint limits without max"))?;
                let min = min
                    .first()
                    .ok_or(ColladaError::Malformed("joint limits without min"))?;
                data.limits_max = js_parse_float(&max.text());
                data.limits_min = js_parse_float(&min.text());
            }
            _ => {}
        }
    }
    if data.limits_min >= data.limits_max {
        data.static_ = true;
    }
    data.middle_position = (data.limits_min + data.limits_max) / 2.0;
    Ok(data)
}

fn parse_kinematics_link(x: &XmlElement) -> R<ColladaKinematicsLink> {
    let mut data = ColladaKinematicsLink {
        sid: x.attr("sid").map(str::to_owned),
        name: x.attr("name").unwrap_or("").to_owned(),
        attachments: Vec::new(),
        transforms: Vec::new(),
    };
    for child in x.elements() {
        match child.name.as_str() {
            "attachment_full" => data.attachments.push(parse_kinematics_attachment(child)?),
            "matrix" | "translate" | "rotate" => {
                data.transforms.push(parse_kinematics_transform(child))
            }
            _ => {}
        }
    }
    Ok(data)
}

fn parse_kinematics_attachment(x: &XmlElement) -> R<ColladaKinematicsAttachment> {
    let joint = req_attr(x, "joint", "attachment joint")?
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_owned();
    let mut data = ColladaKinematicsAttachment {
        joint,
        transforms: Vec::new(),
        links: Vec::new(),
    };
    for child in x.elements() {
        match child.name.as_str() {
            "link" => data.links.push(parse_kinematics_link(child)?),
            "matrix" | "translate" | "rotate" => {
                data.transforms.push(parse_kinematics_transform(child))
            }
            _ => {}
        }
    }
    Ok(data)
}

/// `parseKinematicsTransform` (also the per-element part of `buildTransformList`).
pub(super) fn parse_kinematics_transform(x: &XmlElement) -> ColladaTransform {
    let array = parse_floats(&x.text());
    let (obj, angle) = match x.name.as_str() {
        "matrix" => (
            ColladaTransformObject::Matrix(m4::transpose(&m4::from_array(&array))),
            None,
        ),
        "translate" | "scale" => (ColladaTransformObject::Vector(vec3(&array)), None),
        "rotate" => (
            ColladaTransformObject::Vector(vec3(&array)),
            Some(m4::deg_to_rad(js_get(&array, 3.0))),
        ),
        _ => (ColladaTransformObject::None, None),
    };
    ColladaTransform {
        sid: None,
        type_: x.name.clone(),
        obj,
        angle,
    }
}

fn parse_kinematics_bind_joint_axis(x: &XmlElement) -> R<ColladaBindJointAxis> {
    let target = req_attr(x, "target", "bind_joint_axis target")?
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_owned();
    let mut data = ColladaBindJointAxis {
        target,
        axis: None,
        joint_index: None,
    };
    for child in children(x, "axis") {
        let mut params = Vec::new();
        descendants(child, "param", &mut params);
        let param = params.first().ok_or(ColladaError::Malformed(
            "bind_joint_axis axis without param",
        ))?;
        let axis = param.text();
        let tmp = axis
            .rsplit("inst_")
            .next()
            .unwrap_or("")
            .split("axis")
            .next()
            .unwrap_or("");
        // `substring( 0, length - 1 )` (UTF-16 based; here char based).
        let mut chars: Vec<char> = tmp.chars().collect();
        chars.pop();
        data.joint_index = Some(chars.into_iter().collect());
        data.axis = Some(axis);
    }
    Ok(data)
}

fn parse_node_instance(x: &XmlElement) -> R<ColladaNodeInstance> {
    let mut data = ColladaNodeInstance {
        id: parse_id(req_attr(x, "url", "instance url")?),
        ..Default::default()
    };
    for child in x.elements() {
        match child.name.as_str() {
            "bind_material" => {
                let mut instances = Vec::new();
                descendants(child, "instance_material", &mut instances);
                for instance in instances {
                    let target =
                        parse_id(req_attr(instance, "target", "instance_material target")?);
                    data.materials
                        .insert(key_null(instance.attr("symbol")), target);
                }
            }
            "skeleton" => data.skeletons.push(parse_id(&child.text())),
            _ => {}
        }
    }
    Ok(data)
}
