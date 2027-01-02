//! Static part of `ColladaComposer` of r188
//! `examples/jsm/loaders/collada/ColladaComposer.js`.
use std::collections::{HashMap, HashSet};

use super::m4;
use super::parser::{first_child, parse_kinematics_transform};
use super::{
    js_get, key_null, key_undef, parse_id, srgb_to_linear, truthy, ColladaColorSpace,
    ColladaEffectParameter, ColladaEffectParameterValue, ColladaEffectProfile,
    ColladaEffectTexture, ColladaError, ColladaGeometry, ColladaGeometryData, ColladaJointBinding,
    ColladaKinematics, ColladaLibrary, ColladaLight, ColladaLightKind, ColladaMaterial,
    ColladaMaterialData, ColladaMaterialKind, ColladaMatrix, ColladaNodeData, ColladaObject,
    ColladaObjectKind, ColladaPrimitive, ColladaResult, ColladaSide, ColladaSkeleton,
    ColladaSkinData, ColladaSkinJoint, ColladaSource, ColladaSourceArray, ColladaTexture,
    ColladaTextureLoaderKind, ColladaTransform, ColladaWrapping, JsMap,
};
use crate::claude_assets::xml::XmlElement;
use crate::{AttributeData, BufferAttribute, BufferGeometryData, ShapeUtils, Vector2};

type R<T> = Result<T, ColladaError>;

const MAX_OBJECTS: usize = 1_000_000;
const MAX_DEPTH: usize = 512;
const MAX_SCALARS: usize = 1 << 26;
/// 2^53: above this `index ++` no longer advances in JS.
const MAX_SAFE: f64 = 9_007_199_254_740_992.0;
const BONE_LIMIT: usize = 4;
const PIVOT_SIDS: [&str; 6] = [
    "rotatePivot",
    "rotatePivotInverse",
    "rotatePivotTranslation",
    "scalePivot",
    "scalePivotInverse",
    "scalePivotTranslation",
];

/// A fresh `Object3D` of the given class.
pub(super) fn new_object(name: Option<String>, kind: ColladaObjectKind) -> ColladaObject {
    ColladaObject {
        name,
        kind,
        parent: None,
        children: Vec::new(),
        position: [0.0; 3],
        quaternion: [0.0, 0.0, 0.0, 1.0],
        rotation: [0.0; 3],
        scale: [1.0; 3],
        matrix: m4::IDENTITY,
        rotation_axis: None,
    }
}

fn charge(budget: &mut usize, n: usize) -> R<()> {
    if n > *budget {
        return Err(ColladaError::Limit);
    }
    *budget -= n;
    Ok(())
}

/// `build` of `buildController`.
#[derive(Clone)]
struct ControllerBuild {
    id: Option<String>,
    skin: Option<SkinBuild>,
}
/// `build` of `buildSkin` (indices/weights go into the geometry sources).
#[derive(Clone)]
struct SkinBuild {
    joints: Vec<ColladaSkinJoint>,
    bind_matrix: ColladaMatrix,
}

struct Composer<'a> {
    lib: ColladaLibrary,
    collada: &'a XmlElement,
    base: &'a str,
    objects: Vec<ColladaObject>,
    geometries: Vec<ColladaGeometry>,
    materials: Vec<ColladaMaterial>,
    skeletons: Vec<ColladaSkeleton>,
    controller_builds: HashMap<String, ControllerBuild>,
    material_builds: HashMap<String, usize>,
    camera_builds: HashMap<String, (Option<String>, ColladaObjectKind)>,
    light_builds: HashMap<String, ColladaLight>,
    geometry_builds: HashMap<String, Vec<(String, usize)>>,
    node_builds: HashMap<String, usize>,
    building: HashSet<String>,
    visual_scene_builds: HashMap<String, usize>,
    fallback: Option<usize>,
    depth: usize,
    budget: usize,
}

/// `ColladaComposer.compose()`.
pub(super) fn compose(lib: ColladaLibrary, collada: &XmlElement, base: &str) -> R<ColladaResult> {
    let mut c = Composer {
        lib,
        collada,
        base,
        objects: Vec::new(),
        geometries: Vec::new(),
        materials: Vec::new(),
        skeletons: Vec::new(),
        controller_builds: HashMap::new(),
        material_builds: HashMap::new(),
        camera_builds: HashMap::new(),
        light_builds: HashMap::new(),
        geometry_builds: HashMap::new(),
        node_builds: HashMap::new(),
        building: HashSet::new(),
        visual_scene_builds: HashMap::new(),
        fallback: None,
        depth: 0,
        budget: MAX_SCALARS,
    };
    // buildLibrary( animations / clips ): not ported (see module docs).
    for key in c.lib.controllers.keys() {
        let b = c.build_controller(&key)?;
        c.controller_builds.insert(key, b);
    }
    // images and effects: their builds are the data itself.
    for key in c.lib.materials.keys() {
        let data = c.lib.materials.get(&key).cloned().unwrap_or_default();
        let m = build_material(&c.lib, &data, c.base)?;
        let i = c.push_material(m)?;
        c.material_builds.insert(key, i);
    }
    for key in c.lib.cameras.keys() {
        let b = match c.lib.cameras.get(&key) {
            Some(d) => build_camera(d)?,
            None => continue,
        };
        c.camera_builds.insert(key, b);
    }
    for key in c.lib.lights.keys() {
        let b = match c.lib.lights.get(&key) {
            Some(d) => build_light(d)?,
            None => continue,
        };
        c.light_builds.insert(key, b);
    }
    for key in c.lib.geometries.keys() {
        let built = match c.lib.geometries.get(&key) {
            Some(d) => build_geometry(d, &mut c.budget)?,
            None => continue,
        };
        let mut list = Vec::with_capacity(built.len());
        for (t, g) in built {
            list.push((t, c.geometries.len()));
            c.geometries.push(g);
        }
        c.geometry_builds.insert(key, list);
    }
    for key in c.lib.visual_scenes.keys() {
        let o = c.build_visual_scene(&key)?;
        c.visual_scene_builds.insert(key, o);
    }
    // setupAnimations: not ported.
    let kinematics = c.setup_kinematics()?;
    let scene = c.parse_scene()?;
    Ok(ColladaResult {
        scene,
        objects: c.objects,
        geometries: c.geometries,
        materials: c.materials,
        skeletons: c.skeletons,
        kinematics,
        library: Some(c.lib),
        asset: None,
        version: None,
    })
}

impl Composer<'_> {
    // ------------------------------------------------------------------
    // arena

    fn push_object(&mut self, o: ColladaObject) -> R<usize> {
        if self.objects.len() >= MAX_OBJECTS {
            return Err(ColladaError::Limit);
        }
        self.objects.push(o);
        Ok(self.objects.len() - 1)
    }
    fn push_material(&mut self, m: ColladaMaterial) -> R<usize> {
        if self.materials.len() >= MAX_OBJECTS {
            return Err(ColladaError::Limit);
        }
        self.materials.push(m);
        Ok(self.materials.len() - 1)
    }
    /// `parent.add( child )` (removes the child from its previous parent).
    fn add(&mut self, parent: usize, child: usize) {
        if parent == child {
            return;
        }
        if let Some(old) = self.objects[child].parent {
            if let Some(i) = self.objects[old].children.iter().position(|&c| c == child) {
                self.objects[old].children.remove(i);
            }
        }
        self.objects[child].parent = Some(parent);
        self.objects[parent].children.push(child);
    }
    /// `object.clone()` (recursive; geometry, materials and skeleton shared).
    fn clone_subtree(&mut self, src: usize) -> R<usize> {
        let copy = |c: &mut Self, s: usize| -> R<usize> {
            let mut o = c.objects[s].clone();
            o.parent = None;
            o.children.clear();
            c.push_object(o)
        };
        let root = copy(self, src)?;
        let mut stack = vec![(src, root)];
        while let Some((s, d)) = stack.pop() {
            let kids = self.objects[s].children.clone();
            for k in kids {
                let n = copy(self, k)?;
                self.add(d, n);
                stack.push((k, n));
            }
        }
        Ok(root)
    }
    /// `object.traverse` pre-order.
    fn traverse(&self, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(o) = stack.pop() {
            out.push(o);
            stack.extend(self.objects[o].children.iter().rev().copied());
        }
        out
    }
    /// `object.matrix.copy( m ); object.matrix.decompose( ... )`.
    fn set_matrix(&mut self, o: usize, m: ColladaMatrix) {
        let obj = &mut self.objects[o];
        obj.matrix = m;
        let (p, q, s) = m4::decompose(&m);
        obj.position = p;
        obj.quaternion = q;
        obj.rotation = m4::euler_from_quaternion(q);
        obj.scale = s;
    }
    fn light_object(&mut self, light: ColladaLight) -> R<usize> {
        let up = matches!(
            light.kind,
            ColladaLightKind::Directional | ColladaLightKind::Spot
        );
        let mut o = new_object(Some(String::new()), ColladaObjectKind::Light(light));
        if up {
            // `this.position.copy( Object3D.DEFAULT_UP ); this.updateMatrix();`
            o.position = [0.0, 1.0, 0.0];
            o.matrix = m4::compose(o.position, o.quaternion, o.scale);
        }
        self.push_object(o)
    }

    // ------------------------------------------------------------------
    // controllers

    fn build_controller(&mut self, key: &str) -> R<ControllerBuild> {
        let data = self.lib.controllers.get(key).cloned().unwrap_or_default();
        let mut build = ControllerBuild {
            id: data.id.clone(),
            skin: None,
        };
        if let Some(skin) = &data.skin {
            let (skin_build, indices, weights) = build_skin(skin, &mut self.budget)?;
            let geometry = self
                .lib
                .geometries
                .get_mut(&key_undef(build.id.as_deref()))
                .ok_or(ColladaError::Malformed("controller geometry not found"))?;
            // we enhance the 'sources' property of the corresponding geometry with our skin data
            geometry.sources.insert("skinIndices", indices);
            geometry.sources.insert("skinWeights", weights);
            build.skin = Some(skin_build);
        }
        Ok(build)
    }

    // ------------------------------------------------------------------
    // lookups

    fn get_material(&self, id: &str) -> R<usize> {
        self.material_builds
            .get(id)
            .copied()
            .ok_or(ColladaError::Malformed("material not found"))
    }
    fn get_geometry(&self, id: &str) -> R<Vec<(String, usize)>> {
        self.geometry_builds
            .get(id)
            .cloned()
            .ok_or(ColladaError::Malformed("geometry not found"))
    }
    fn fallback_material(&mut self) -> R<usize> {
        if let Some(f) = self.fallback {
            return Ok(f);
        }
        let mut m = default_material(ColladaMaterialKind::MeshBasic);
        m.name = "__DEFAULT".to_owned();
        m.color = [1.0, 0.0, 1.0];
        let i = self.push_material(m)?;
        self.fallback = Some(i);
        Ok(i)
    }

    // ------------------------------------------------------------------
    // nodes

    fn get_node(&mut self, id: &str) -> R<usize> {
        if let Some(&o) = self.node_builds.get(id) {
            return Ok(o);
        }
        let data = self
            .lib
            .nodes
            .get(id)
            .cloned()
            .ok_or(ColladaError::Malformed("node not found"))?;
        if self.depth >= MAX_DEPTH {
            return Err(ColladaError::Limit);
        }
        if !self.building.insert(id.to_owned()) {
            // The JS recurses until the stack overflows.
            return Err(ColladaError::Malformed("recursive node reference"));
        }
        self.depth += 1;
        let r = self.build_node(&data);
        self.depth -= 1;
        self.building.remove(id);
        let o = r?;
        self.node_builds.insert(id.to_owned(), o);
        Ok(o)
    }

    fn build_node(&mut self, data: &ColladaNodeData) -> R<usize> {
        let mut objects = Vec::new();
        for n in &data.nodes {
            objects.push(self.get_node(n)?);
        }
        for id in &data.instance_cameras {
            if let Some((name, kind)) = self.camera_builds.get(id).cloned() {
                objects.push(self.push_object(new_object(name, kind))?);
            }
        }
        for instance in &data.instance_controllers {
            let controller = self
                .controller_builds
                .get(&instance.id)
                .cloned()
                .ok_or(ColladaError::Malformed("controller not found"))?;
            let geometries = self.get_geometry(&key_undef(controller.id.as_deref()))?;
            let new_objects = self.build_objects(&geometries, &instance.materials)?;
            if let Some(skin) = &controller.skin {
                let skeleton = self.build_skeleton(&instance.skeletons, &skin.joints)?;
                for &o in &new_objects {
                    let bound = match &mut self.objects[o].kind {
                        ColladaObjectKind::SkinnedMesh {
                            geometry,
                            skeleton: sk,
                            bind_matrix,
                            bind_matrix_inverse,
                            ..
                        } => {
                            *sk = Some(skeleton);
                            *bind_matrix = skin.bind_matrix;
                            *bind_matrix_inverse = m4::invert(&skin.bind_matrix);
                            Some(*geometry)
                        }
                        _ => None,
                    };
                    if let Some(g) = bound {
                        self.normalize_skin_weights(g);
                    }
                }
            }
            objects.extend(new_objects);
        }
        for id in &data.instance_lights {
            if let Some(light) = self.light_builds.get(id).cloned() {
                objects.push(self.light_object(light)?);
            }
        }
        for instance in &data.instance_geometries {
            let geometries = self.get_geometry(&instance.id)?;
            let new_objects = self.build_objects(&geometries, &instance.materials)?;
            objects.extend(new_objects);
        }
        for id in &data.instance_nodes {
            let n = self.get_node(id)?;
            objects.push(self.clone_subtree(n)?);
        }
        let is_joint = data.type_.as_deref() == Some("JOINT");
        let object = if data.nodes.is_empty() && objects.len() == 1 {
            objects[0]
        } else {
            let o = self.push_object(new_object(
                Some(String::new()),
                if is_joint {
                    ColladaObjectKind::Bone
                } else {
                    ColladaObjectKind::Group
                },
            ))?;
            for &c in &objects {
                self.add(o, c);
            }
            o
        };
        self.objects[object].name = if is_joint {
            data.sid.clone()
        } else {
            Some(data.name.clone())
        };
        if !is_joint && PIVOT_SIDS.iter().any(|s| data.transforms.contains_key(s)) {
            return self.wrap_with_transform_hierarchy(object, data);
        }
        self.set_matrix(object, data.matrix);
        Ok(object)
    }

    fn wrap_with_transform_hierarchy(
        &mut self,
        content: usize,
        data: &ColladaNodeData,
    ) -> R<usize> {
        let root = self.push_object(new_object(
            Some(data.name.clone()),
            ColladaObjectKind::Group,
        ))?;
        let mut current = root;
        for sid in &data.transform_order {
            let mut node = new_object(
                Some(format!("{}_{}", data.name, sid)),
                ColladaObjectKind::Group,
            );
            match data.transform_data.get(sid) {
                Some(super::ColladaTransformData::Translate { x, y, z }) => {
                    node.position = [*x, *y, *z]
                }
                Some(super::ColladaTransformData::Rotate { axis, angle }) => {
                    node.quaternion = m4::quaternion_from_axis_angle(*axis, m4::deg_to_rad(*angle));
                    node.rotation = m4::euler_from_quaternion(node.quaternion);
                    node.rotation_axis = Some(*axis);
                }
                Some(super::ColladaTransformData::Scale { x, y, z }) => node.scale = [*x, *y, *z],
                Some(super::ColladaTransformData::Matrix { array }) => {
                    let m = m4::transpose(&m4::from_array(array));
                    let (p, q, s) = m4::decompose(&m);
                    node.position = p;
                    node.quaternion = q;
                    node.rotation = m4::euler_from_quaternion(q);
                    node.scale = s;
                }
                None => return Err(ColladaError::Malformed("transform data not found")),
            }
            let n = self.push_object(node)?;
            self.add(current, n);
            current = n;
        }
        self.add(current, content);
        Ok(root)
    }

    fn build_objects(
        &mut self,
        geometries: &[(String, usize)],
        instance_materials: &JsMap<String>,
    ) -> R<Vec<usize>> {
        let mut objects = Vec::new();
        for (type_, gi) in geometries {
            let gi = *gi;
            let keys = self.geometries[gi].material_keys.clone();
            let mut materials = Vec::with_capacity(keys.len());
            for k in &keys {
                match instance_materials.get(k) {
                    None => materials.push(self.fallback_material()?),
                    Some(id) => materials.push(self.get_material(id)?),
                }
            }
            let is_line = type_ == "lines" || type_ == "linestrips";
            if materials.is_empty() {
                let kind = if is_line {
                    ColladaMaterialKind::LineBasic
                } else {
                    ColladaMaterialKind::MeshPhong
                };
                materials.push(self.push_material(default_material(kind))?);
            }
            if is_line {
                for m in materials.iter_mut() {
                    let src = &self.materials[*m];
                    if matches!(
                        src.kind,
                        ColladaMaterialKind::MeshPhong | ColladaMaterialKind::MeshLambert
                    ) {
                        let mut line = default_material(ColladaMaterialKind::LineBasic);
                        line.color = src.color;
                        line.opacity = src.opacity;
                        line.transparent = src.transparent;
                        *m = self.push_material(line)?;
                    }
                }
            }
            let skinning = self.geometries[gi]
                .data
                .attributes
                .contains_key("skinIndex");
            let kind = match type_.as_str() {
                "lines" => ColladaObjectKind::LineSegments {
                    geometry: gi,
                    materials,
                },
                "linestrips" => ColladaObjectKind::Line {
                    geometry: gi,
                    materials,
                },
                _ if skinning => ColladaObjectKind::SkinnedMesh {
                    geometry: gi,
                    materials,
                    skeleton: None,
                    bind_matrix: m4::IDENTITY,
                    bind_matrix_inverse: m4::IDENTITY,
                },
                _ => ColladaObjectKind::Mesh {
                    geometry: gi,
                    materials,
                },
            };
            objects.push(self.push_object(new_object(Some(String::new()), kind))?);
        }
        Ok(objects)
    }

    /// `SkinnedMesh.normalizeSkinWeights()` on the shared geometry.
    fn normalize_skin_weights(&mut self, g: usize) {
        if let Some(AttributeData::F32(a)) =
            self.geometries[g].data.attributes.get_mut("skinWeight")
        {
            for v in a.array_mut().as_chunks_mut::<4>().0 {
                let x = [
                    f64::from(v[0]),
                    f64::from(v[1]),
                    f64::from(v[2]),
                    f64::from(v[3]),
                ];
                let scale = 1.0 / (x[0].abs() + x[1].abs() + x[2].abs() + x[3].abs());
                let out = if scale != f64::INFINITY {
                    x.map(|c| c * scale)
                } else {
                    [1.0, 0.0, 0.0, 0.0]
                };
                for i in 0..4 {
                    v[i] = out[i] as f32;
                }
            }
        }
    }

    fn build_skeleton(&mut self, skeletons: &[String], joints: &[ColladaSkinJoint]) -> R<usize> {
        let mut bone_data: Vec<(usize, ColladaMatrix, bool)> = Vec::new();
        for skeleton in skeletons {
            if self.lib.nodes.contains_key(skeleton) {
                let root = self.get_node(skeleton)?;
                self.build_bone_hierarchy(root, joints, &mut bone_data);
            } else if let Some(vs) = self.lib.visual_scenes.get(skeleton) {
                // handle case where the skeleton refers to the visual scene (#13335)
                let kids = vs.children.clone();
                for child in kids {
                    if child.type_.as_deref() == Some("JOINT") {
                        let root = self.get_node(&child.id)?;
                        self.build_bone_hierarchy(root, joints, &mut bone_data);
                    }
                }
            }
            // else: console.error( 'Unable to find root bone of skeleton ...' )
        }
        let mut sorted: Vec<Option<usize>> = Vec::new();
        for (i, joint) in joints.iter().enumerate() {
            for (b, data) in bone_data.iter_mut().enumerate() {
                if joint.name.is_some() && self.objects[data.0].name == joint.name {
                    if sorted.len() <= i {
                        sorted.resize(i + 1, None);
                    }
                    sorted[i] = Some(b);
                    data.2 = true;
                    break;
                }
            }
        }
        for (b, data) in bone_data.iter_mut().enumerate() {
            if !data.2 {
                sorted.push(Some(b));
                data.2 = true;
            }
        }
        let mut skeleton = ColladaSkeleton {
            bones: Vec::with_capacity(sorted.len()),
            bone_inverses: Vec::with_capacity(sorted.len()),
        };
        for s in sorted {
            // A hole in `sortedBoneData` makes the JS read `undefined.bone`.
            let b = s.ok_or(ColladaError::Malformed("skeleton joint without bone"))?;
            skeleton.bones.push(bone_data[b].0);
            skeleton.bone_inverses.push(bone_data[b].1);
        }
        if self.skeletons.len() >= MAX_OBJECTS {
            return Err(ColladaError::Limit);
        }
        self.skeletons.push(skeleton);
        Ok(self.skeletons.len() - 1)
    }

    fn build_bone_hierarchy(
        &self,
        root: usize,
        joints: &[ColladaSkinJoint],
        bone_data: &mut Vec<(usize, ColladaMatrix, bool)>,
    ) {
        for o in self.traverse(root) {
            let obj = &self.objects[o];
            if obj.kind == ColladaObjectKind::Bone {
                let inverse = joints
                    .iter()
                    .find(|j| j.name.is_some() && j.name == obj.name)
                    .map_or(m4::IDENTITY, |j| j.bone_inverse);
                bone_data.push((o, inverse, false));
            }
        }
    }

    // ------------------------------------------------------------------
    // visual scenes

    fn build_visual_scene(&mut self, key: &str) -> R<usize> {
        let data = self.lib.visual_scenes.get(key).cloned().unwrap_or_default();
        let group = self.push_object(new_object(data.name.clone(), ColladaObjectKind::Group))?;
        for child in &data.children {
            let n = self.get_node(&child.id)?;
            self.add(group, n);
        }
        Ok(group)
    }

    fn parse_scene(&self) -> R<usize> {
        let scene =
            first_child(self.collada, "scene").ok_or(ColladaError::Malformed("missing scene"))?;
        let instance = first_child(scene, "instance_visual_scene")
            .ok_or(ColladaError::Malformed("missing instance_visual_scene"))?;
        let url = instance
            .attr("url")
            .ok_or(ColladaError::Malformed("instance_visual_scene url"))?;
        self.visual_scene_builds
            .get(&parse_id(url))
            .copied()
            .ok_or(ColladaError::Malformed("visual scene not found"))
    }

    // ------------------------------------------------------------------
    // kinematics

    fn setup_kinematics(&self) -> R<Option<ColladaKinematics>> {
        let (Some(model_id), Some(scene_id)) = (
            self.lib.kinematics_models.first_key(),
            self.lib.kinematics_scenes.first_key(),
        ) else {
            return Ok(None);
        };
        let model = self
            .lib
            .kinematics_models
            .get(&model_id)
            .cloned()
            .unwrap_or_default();
        let kscene = self
            .lib
            .kinematics_scenes
            .get(&scene_id)
            .cloned()
            .unwrap_or_default();
        let visual_scene = self
            .lib
            .visual_scenes
            .first_key()
            .and_then(|k| self.visual_scene_builds.get(&k).copied())
            .ok_or(ColladaError::Malformed("kinematics without visual scene"))?;
        let mut joint_map = JsMap::new();
        for axis in &kscene.bind_joint_axis {
            check_selector(&axis.target)?;
            if let Some(parent) = find_parent_by_attr(self.collada, "sid", &axis.target) {
                let joint_index = key_undef(axis.joint_index.as_deref());
                let name = parent.attr("name");
                let joint = model.joints.get(&joint_index).cloned().flatten();
                let transforms = self.build_transform_list(parent)?;
                for o in self.traverse(visual_scene) {
                    if self.objects[o].name.as_deref() == name {
                        let joint = joint
                            .clone()
                            .ok_or(ColladaError::Malformed("kinematics joint not found"))?;
                        let position = joint.zero_position;
                        joint_map.insert(
                            joint_index.clone(),
                            ColladaJointBinding {
                                object: o,
                                transforms: transforms.clone(),
                                joint,
                                position,
                            },
                        );
                    }
                }
            }
        }
        Ok(Some(ColladaKinematics {
            joints: model.joints,
            joint_map,
        }))
    }

    fn build_transform_list(&self, node: &XmlElement) -> R<Vec<ColladaTransform>> {
        let id = node.attr("id").unwrap_or("");
        check_selector(id)?;
        let xml = find_parent_by_attr(self.collada, "id", id)
            .and_then(|p| p.elements().find(|e| e.attr("id") == Some(id)))
            .ok_or(ColladaError::Malformed("transform list element not found"))?;
        let mut transforms = Vec::new();
        for child in xml.elements() {
            if matches!(
                child.name.as_str(),
                "matrix" | "translate" | "scale" | "rotate"
            ) {
                let mut t = parse_kinematics_transform(child);
                t.sid = child.attr("sid").map(str::to_owned);
                transforms.push(t);
            }
        }
        Ok(transforms)
    }
}

/// A `'[attr="' + value + '"]'` selector the DOM would reject.
fn check_selector(value: &str) -> R<()> {
    if value.contains(['"', '\\', '\n', '\r', '\u{c}']) {
        return Err(ColladaError::Malformed("invalid attribute selector"));
    }
    Ok(())
}

/// Parent of the first descendant (document order) whose attribute equals
/// `value` (`querySelector( '[attr="value"]' ).parentElement`).
fn find_parent_by_attr<'a>(
    root: &'a XmlElement,
    attr: &str,
    value: &str,
) -> Option<&'a XmlElement> {
    let mut stack: Vec<(&XmlElement, &XmlElement)> = root.elements().map(|e| (e, root)).collect();
    stack.reverse();
    while let Some((e, parent)) = stack.pop() {
        if e.attr(attr) == Some(value) {
            return Some(parent);
        }
        let n = stack.len();
        stack.extend(e.elements().map(|c| (c, e)));
        stack[n..].reverse();
    }
    None
}

// ----------------------------------------------------------------------
// skin

/// Stable merge sort with the JS comparator `b.weight - a.weight` (NaN
/// results count as equal).
fn sort_descending(v: &mut Vec<(f64, f64)>) {
    if v.len() < 2 {
        return;
    }
    let mut width = 1;
    let mut buf = v.clone();
    while width < v.len() {
        let mut i = 0;
        while i < v.len() {
            let mid = (i + width).min(v.len());
            let end = (i + 2 * width).min(v.len());
            let (mut a, mut b, mut k) = (i, mid, i);
            while a < mid && b < end {
                // take the left element unless compare( left, right ) > 0
                if v[b].1 - v[a].1 > 0.0 {
                    buf[k] = v[b];
                    b += 1;
                } else {
                    buf[k] = v[a];
                    a += 1;
                }
                k += 1;
            }
            while a < mid {
                buf[k] = v[a];
                a += 1;
                k += 1;
            }
            while b < end {
                buf[k] = v[b];
                b += 1;
                k += 1;
            }
            i = end;
        }
        std::mem::swap(v, &mut buf);
        width *= 2;
    }
}

fn build_skin(
    data: &ColladaSkinData,
    budget: &mut usize,
) -> R<(SkinBuild, ColladaSource, ColladaSource)> {
    let missing = ColladaError::Malformed("incomplete skin");
    let vertex_weights = data.vertex_weights.as_ref().ok_or(missing.clone())?;
    let vcount = vertex_weights.vcount.as_ref().ok_or(missing.clone())?;
    let v = vertex_weights.v.as_deref();
    let joint_offset = vertex_weights
        .inputs
        .get("JOINT")
        .ok_or(missing.clone())?
        .offset;
    let weight_input = vertex_weights.inputs.get("WEIGHT").ok_or(missing.clone())?;
    let joints = data.joints.as_ref().ok_or(missing.clone())?;
    let joint_source = data
        .sources
        .get(&key_undef(joints.inputs.get("JOINT").map(String::as_str)));
    let inverse_source = data.sources.get(&key_undef(
        joints.inputs.get("INV_BIND_MATRIX").map(String::as_str),
    ));
    let weights = data.sources.get(&weight_input.id).ok_or(missing.clone())?;
    let mut indices = Vec::new();
    let mut weight_array = Vec::new();
    let mut stride = 0.0f64;
    charge(budget, vcount.len().saturating_mul(2 * BONE_LIMIT))?;
    for &joint_count in vcount {
        let mut vertex_skin_data = Vec::new();
        let mut j = 0.0;
        while j < joint_count {
            charge(budget, 1)?;
            let v = v.ok_or(missing.clone())?;
            let skin_index = js_get(v, stride + joint_offset);
            let weight_id = js_get(v, stride + weight_input.offset);
            vertex_skin_data.push((skin_index, weights.num(weight_id)));
            stride += 2.0;
            j += 1.0;
        }
        sort_descending(&mut vertex_skin_data);
        for j in 0..BONE_LIMIT {
            match vertex_skin_data.get(j) {
                Some(&(i, w)) => {
                    indices.push(i);
                    weight_array.push(w);
                }
                None => {
                    indices.push(0.0);
                    weight_array.push(0.0);
                }
            }
        }
    }
    let bind_matrix = match &data.bind_shape_matrix {
        Some(a) => m4::transpose(&m4::from_array(a)),
        None => m4::IDENTITY,
    };
    let joint_source = joint_source.ok_or(missing.clone())?;
    let mut joints_out = Vec::new();
    for i in 0..joint_source.len() {
        let name = match &joint_source.array {
            ColladaSourceArray::Names(n) => Some(n[i].clone()),
            ColladaSourceArray::Floats(_) => None,
        };
        let inverse = inverse_source.ok_or(missing.clone())?;
        let offset = i as f64 * inverse.stride;
        let bone_inverse = m4::transpose(&m4::from_fn(|k| inverse.num(offset + k as f64)));
        joints_out.push(ColladaSkinJoint { name, bone_inverse });
    }
    Ok((
        SkinBuild {
            joints: joints_out,
            bind_matrix,
        },
        ColladaSource {
            array: ColladaSourceArray::Floats(indices),
            stride: BONE_LIMIT as f64,
        },
        ColladaSource {
            array: ColladaSourceArray::Floats(weight_array),
            stride: BONE_LIMIT as f64,
        },
    ))
}

// ----------------------------------------------------------------------
// materials

fn default_material(kind: ColladaMaterialKind) -> ColladaMaterial {
    let phong = kind == ColladaMaterialKind::MeshPhong;
    let emissive = matches!(
        kind,
        ColladaMaterialKind::MeshPhong | ColladaMaterialKind::MeshLambert
    );
    // `new Color( 0x111111 )` is converted from sRGB on construction.
    let spec = srgb_to_linear(17.0 / 255.0);
    ColladaMaterial {
        kind,
        name: String::new(),
        color: [1.0; 3],
        specular: phong.then_some([spec; 3]),
        shininess: phong.then_some(30.0),
        emissive: emissive.then_some([0.0; 3]),
        opacity: 1.0,
        transparent: false,
        side: ColladaSide::Front,
        map: None,
        specular_map: None,
        normal_map: None,
        light_map: None,
        emissive_map: None,
        normal_scale: [1.0, 1.0],
    }
}

/// `Color.fromArray( array )`.
fn color3(a: &[f64]) -> [f64; 3] {
    [js_get(a, 0.0), js_get(a, 1.0), js_get(a, 2.0)]
}

fn get_image(lib: &ColladaLibrary, id: &str) -> Option<String> {
    lib.images.get(id).map(|d| d.init_from.clone())
}

/// `getTexture( textureObject, colorSpace )` of `buildMaterial`.
fn get_texture(
    lib: &ColladaLibrary,
    profile: &ColladaEffectProfile,
    texture: &ColladaEffectTexture,
    color_space: ColladaColorSpace,
    base: &str,
) -> R<Option<ColladaTexture>> {
    let image = match profile.samplers.get(&key_null(texture.id.as_deref())) {
        Some(sampler) => {
            let surface = profile
                .surfaces
                .get(&key_undef(sampler.source.as_deref()))
                .ok_or(ColladaError::Malformed("sampler surface not found"))?;
            get_image(lib, &key_undef(surface.init_from.as_deref()))
        }
        // Undefined sampler. Access image directly (see #12530).
        None => get_image(lib, &key_null(texture.id.as_deref())),
    };
    let Some(image) = image else { return Ok(None) };
    let extension = match image.rfind('.') {
        Some(i) if i > 0 => image[i + 1..].to_lowercase(),
        _ => String::new(),
    };
    let loader = if extension == "tga" {
        ColladaTextureLoaderKind::Tga
    } else {
        ColladaTextureLoaderKind::Texture
    };
    let t = &texture.extra.technique;
    let wrap = |k: &str| {
        if t.get(k).copied().is_some_and(truthy) {
            ColladaWrapping::Repeat
        } else {
            ColladaWrapping::ClampToEdge
        }
    };
    let or = |k: &str, d: f64| t.get(k).copied().filter(|&v| truthy(v)).unwrap_or(d);
    let (wrap_s, wrap_t, offset, repeat) = if !t.is_empty() {
        (
            wrap("wrapU"),
            wrap("wrapV"),
            [or("offsetU", 0.0), or("offsetV", 0.0)],
            [or("repeatU", 1.0), or("repeatV", 1.0)],
        )
    } else {
        (
            ColladaWrapping::Repeat,
            ColladaWrapping::Repeat,
            [0.0, 0.0],
            [1.0, 1.0],
        )
    };
    Ok(Some(ColladaTexture {
        url: format!("{base}{image}"),
        image,
        loader,
        wrap_s,
        wrap_t,
        offset,
        repeat,
        color_space,
    }))
}

fn build_material(
    lib: &ColladaLibrary,
    data: &ColladaMaterialData,
    base: &str,
) -> R<ColladaMaterial> {
    let effect = lib
        .effects
        .get(&key_undef(data.url.as_deref()))
        .ok_or(ColladaError::Malformed("material effect not found"))?;
    let profile = effect
        .profile
        .as_ref()
        .ok_or(ColladaError::Malformed("effect without profile_COMMON"))?;
    let technique = profile
        .technique
        .as_ref()
        .ok_or(ColladaError::Malformed("effect without technique"))?;
    let kind = match technique.type_.as_deref() {
        Some("phong" | "blinn") => ColladaMaterialKind::MeshPhong,
        Some("lambert") => ColladaMaterialKind::MeshLambert,
        _ => ColladaMaterialKind::MeshBasic,
    };
    let mut material = default_material(kind);
    material.name = data.name.clone().unwrap_or_default();
    let tex =
        |t: &ColladaEffectTexture, cs: ColladaColorSpace| get_texture(lib, profile, t, cs, base);
    // `for ( key in undefined )` is a no-op, then `parameters[ 'transparent' ]` throws.
    let parameters = technique
        .parameters
        .as_ref()
        .ok_or(ColladaError::Malformed("technique without parameters"))?;
    for (key, value) in parameters.iter() {
        let ColladaEffectParameterValue::Parameter(parameter) = value else {
            continue;
        };
        match key {
            "diffuse" => {
                if let Some(c) = &parameter.color {
                    material.color = color3(c);
                }
                if let Some(t) = &parameter.texture {
                    material.map = tex(t, ColladaColorSpace::Srgb)?;
                }
            }
            "specular" => {
                if let (Some(c), true) = (&parameter.color, material.specular.is_some()) {
                    material.specular = Some(color3(c));
                }
                if let Some(t) = &parameter.texture {
                    material.specular_map = tex(t, ColladaColorSpace::NoColorSpace)?;
                }
            }
            "bump" => {
                if let Some(t) = &parameter.texture {
                    material.normal_map = tex(t, ColladaColorSpace::NoColorSpace)?;
                }
            }
            "ambient" => {
                if let Some(t) = &parameter.texture {
                    material.light_map = tex(t, ColladaColorSpace::Srgb)?;
                }
            }
            "shininess" => {
                if parameter.float.is_some_and(truthy) && material.shininess.is_some_and(truthy) {
                    material.shininess = parameter.float;
                }
            }
            "emission" => {
                if let (Some(c), true) = (&parameter.color, material.emissive.is_some()) {
                    material.emissive = Some(color3(c));
                }
                if let Some(t) = &parameter.texture {
                    material.emissive_map = tex(t, ColladaColorSpace::Srgb)?;
                }
            }
            _ => {}
        }
    }
    material.color = material.color.map(srgb_to_linear);
    material.specular = material.specular.map(|c| c.map(srgb_to_linear));
    material.emissive = material.emissive.map(|c| c.map(srgb_to_linear));

    let mut transparent = match parameters.get("transparent") {
        Some(ColladaEffectParameterValue::Transparent { opaque, data }) => {
            Some((opaque.clone(), data.clone()))
        }
        _ => None,
    };
    // Some(float) when <transparency> exists.
    let mut transparency = match parameters.get("transparency") {
        Some(ColladaEffectParameterValue::Parameter(p)) => Some(p.float),
        _ => None,
    };
    // <transparency> does not exist but <transparent>
    if transparency.is_none() && transparent.is_some() {
        transparency = Some(Some(1.0));
    }
    // <transparent> does not exist but <transparency>
    if transparent.is_none() && transparency.is_some() {
        transparent = Some((
            "A_ONE".to_owned(),
            ColladaEffectParameter {
                color: Some(vec![1.0, 1.0, 1.0, 1.0]),
                ..Default::default()
            },
        ));
    }
    if let (Some((opaque, data)), Some(float)) = (&transparent, transparency) {
        if data.texture.is_some() {
            // we do not set an alpha map (see #13792)
            material.transparent = true;
        } else {
            let color = data
                .color
                .as_ref()
                .ok_or(ColladaError::Malformed("transparent without color"))?;
            let f = float.unwrap_or(f64::NAN);
            match opaque.as_str() {
                "A_ONE" => material.opacity = js_get(color, 3.0) * f,
                "RGB_ZERO" => material.opacity = 1.0 - js_get(color, 0.0) * f,
                "A_ZERO" => material.opacity = 1.0 - js_get(color, 3.0) * f,
                "RGB_ONE" => material.opacity = js_get(color, 0.0) * f,
                _ => {} // console.warn( 'Invalid opaque type ...' )
            }
            if material.opacity < 1.0 {
                material.transparent = true;
            }
        }
    }
    if let Some(techniques) = technique.extra.as_ref().and_then(|e| e.technique.as_ref()) {
        if let Some(v) = techniques.double_sided {
            material.side = if v == 1.0 {
                ColladaSide::Double
            } else {
                ColladaSide::Front
            };
        }
        if let Some(bump) = &techniques.bump {
            let t = bump
                .texture
                .as_ref()
                .ok_or(ColladaError::Malformed("extra bump without texture"))?;
            material.normal_map = tex(t, ColladaColorSpace::NoColorSpace)?;
            material.normal_scale = [1.0, 1.0];
        }
    }
    Ok(material)
}

// ----------------------------------------------------------------------
// cameras and lights

fn build_camera(data: &super::ColladaCameraData) -> R<(Option<String>, ColladaObjectKind)> {
    let optics = data
        .optics
        .as_ref()
        .ok_or(ColladaError::Malformed("camera without optics"))?;
    let empty = JsMap::new();
    let params = optics.parameters.as_ref().unwrap_or(&empty);
    let g = |k: &str| params.get(k).copied();
    let kind = match optics.technique.as_deref() {
        Some("perspective") => {
            let mut yfov = g("yfov");
            let xfov = g("xfov");
            let aspect = g("aspect_ratio");
            if yfov.is_none() {
                if let (Some(x), Some(a)) = (xfov, aspect) {
                    yfov = Some(m4::rad_to_deg(
                        2.0 * ((m4::deg_to_rad(x) / 2.0).tan() / a).atan(),
                    ));
                }
            }
            ColladaObjectKind::PerspectiveCamera {
                fov: yfov.unwrap_or(50.0),
                aspect: aspect.unwrap_or(1.0),
                near: g("znear").unwrap_or(0.1),
                far: g("zfar").unwrap_or(2000.0),
            }
        }
        Some("orthographic") => {
            let ymag0 = g("ymag");
            let aspect = g("aspect_ratio").unwrap_or(f64::NAN);
            let xmag = g("xmag").unwrap_or_else(|| ymag0.unwrap_or(f64::NAN) * aspect);
            let ymag = ymag0.unwrap_or(xmag / aspect);
            let (x, y) = (xmag * 0.5, ymag * 0.5);
            ColladaObjectKind::OrthographicCamera {
                left: -x,
                right: x,
                top: y,
                bottom: -y,
                near: g("znear").unwrap_or(0.1),
                far: g("zfar").unwrap_or(2000.0),
            }
        }
        _ => ColladaObjectKind::PerspectiveCamera {
            fov: 50.0,
            aspect: 1.0,
            near: 0.1,
            far: 2000.0,
        },
    };
    Ok((Some(data.name.clone().unwrap_or_default()), kind))
}

fn build_light(data: &super::ColladaLightData) -> R<ColladaLight> {
    let kind = match data.technique.as_deref() {
        Some("directional") => ColladaLightKind::Directional,
        Some("point") => ColladaLightKind::Point,
        Some("spot") => ColladaLightKind::Spot,
        Some("ambient") => ColladaLightKind::Ambient,
        _ => return Err(ColladaError::Malformed("light without technique")),
    };
    let params = data
        .parameters
        .as_ref()
        .ok_or(ColladaError::Malformed("light without parameters"))?;
    let point_like = matches!(kind, ColladaLightKind::Point | ColladaLightKind::Spot);
    let spot = kind == ColladaLightKind::Spot;
    let mut light = ColladaLight {
        kind,
        color: [1.0; 3],
        intensity: 1.0,
        distance: point_like.then_some(0.0),
        decay: point_like.then_some(2.0),
        angle: spot.then_some(std::f64::consts::PI / 3.0),
        penumbra: spot.then_some(0.0),
    };
    if let Some(c) = params.color {
        light.color = c;
    }
    // Properties set on classes without them do not survive `clone()`.
    if let Some(d) = params.distance.filter(|&d| truthy(d) && point_like) {
        light.distance = Some(d);
    }
    if let Some(a) = params.falloff_angle.filter(|&a| truthy(a) && spot) {
        light.angle = Some(m4::deg_to_rad(a));
    }
    Ok(light)
}

// ----------------------------------------------------------------------
// geometry

struct Acc {
    array: Vec<f64>,
    stride: f64,
}
impl Acc {
    fn new(stride: f64) -> Self {
        Self {
            array: Vec::new(),
            stride,
        }
    }
}

/// `buildGeometry( data )`: one geometry per primitive type, in first-seen order.
fn build_geometry(
    data: &ColladaGeometryData,
    budget: &mut usize,
) -> R<Vec<(String, ColladaGeometry)>> {
    let mut grouped: Vec<(String, Vec<&ColladaPrimitive>)> = Vec::new();
    for p in &data.primitives {
        match grouped.iter_mut().find(|(t, _)| *t == p.type_) {
            Some((_, list)) => list.push(p),
            None => grouped.push((p.type_.clone(), vec![p])),
        }
    }
    let mut out = Vec::with_capacity(grouped.len());
    for (type_, prims) in grouped {
        // checkUVCoordinates
        let with_uv = prims.iter().filter(|p| p.has_uv).count();
        let uvs_needs_fix = with_uv > 0 && with_uv < prims.len();
        let g = build_geometry_type(&prims, uvs_needs_fix, &data.sources, &data.vertices, budget)?;
        out.push((type_, g));
    }
    Ok(out)
}

fn group_value(v: f64) -> R<usize> {
    if v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= usize::MAX as f64 {
        Ok(v as usize)
    } else {
        Err(ColladaError::Malformed("invalid geometry group range"))
    }
}

fn source<'a>(sources: &'a JsMap<ColladaSource>, id: &str) -> R<&'a ColladaSource> {
    sources
        .get(id)
        .ok_or(ColladaError::Malformed("geometry source not found"))
}

fn build_geometry_type(
    prims: &[&ColladaPrimitive],
    uvs_needs_fix: bool,
    sources: &JsMap<ColladaSource>,
    vertices: &JsMap<String>,
    budget: &mut usize,
) -> R<ColladaGeometry> {
    let mut position = Acc::new(0.0);
    let mut normal = Acc::new(0.0);
    let mut uv = Acc::new(0.0);
    let mut uv1 = Acc::new(0.0);
    let mut color = Acc::new(0.0);
    let mut skin_index = Acc::new(4.0);
    let mut skin_weight = Acc::new(4.0);
    let mut geometry = BufferGeometryData::new();
    let mut material_keys = Vec::new();
    let mut start = 0.0f64;
    for (p, primitive) in prims.iter().enumerate() {
        let inputs = &primitive.inputs;
        // groups
        let mut count = 0.0f64;
        match primitive.type_.as_str() {
            "lines" | "linestrips" => count = primitive.count * 2.0,
            "triangles" => count = primitive.count * 3.0,
            "polygons" | "polylist" if primitive.count > 0.0 => {
                let vcount = primitive
                    .vcount
                    .as_ref()
                    .ok_or(ColladaError::Malformed("polylist without vcount"))?;
                if primitive.count.ceil() > vcount.len() as f64 {
                    // `vcount[ g ]` is undefined: the count becomes NaN.
                    count = f64::NAN;
                } else {
                    for &vc in vcount.iter().take(primitive.count.ceil() as usize) {
                        if vc == 3.0 {
                            count += 3.0;
                        } else if vc == 4.0 {
                            count += 6.0;
                        } else {
                            count += (vc - 2.0) * 3.0;
                        }
                    }
                }
            }
            _ => {}
        }
        geometry.add_group(group_value(start)?, group_value(count)?, p)?;
        start += count;
        // material
        if let Some(m) = primitive.material.as_ref().filter(|m| !m.is_empty()) {
            material_keys.push(m.clone());
        }
        // geometry data
        let position_source = sources.get(&key_undef(vertices.get("POSITION").map(String::as_str)));
        let position_offset = inputs
            .get("VERTEX")
            .ok_or(ColladaError::Malformed("primitive without VERTEX input"))?
            .offset;
        let ctx = Ctx {
            primitive,
            position_source,
            position_offset,
        };
        for (name, input) in inputs.iter() {
            match name {
                "VERTEX" => {
                    for (key, id) in vertices.iter() {
                        match key {
                            "POSITION" => {
                                let prev_length = position.array.len();
                                let s = source(sources, id)?;
                                ctx.build(s, input.offset, &mut position.array, false, budget)?;
                                position.stride = s.stride;
                                if let (Some(w), Some(i)) =
                                    (sources.get("skinWeights"), sources.get("skinIndices"))
                                {
                                    ctx.build(
                                        i,
                                        input.offset,
                                        &mut skin_index.array,
                                        false,
                                        budget,
                                    )?;
                                    ctx.build(
                                        w,
                                        input.offset,
                                        &mut skin_weight.array,
                                        false,
                                        budget,
                                    )?;
                                }
                                // see #3803
                                if !primitive.has_uv && uvs_needs_fix {
                                    let c = (position.array.len() - prev_length) as f64
                                        / position.stride;
                                    if c > 0.0 {
                                        if !c.is_finite() || c > (*budget / 2) as f64 {
                                            return Err(ColladaError::Limit);
                                        }
                                        let n = c.ceil() as usize;
                                        charge(budget, 2 * n)?;
                                        for _ in 0..n {
                                            uv.array.push(0.0);
                                            uv.array.push(0.0);
                                        }
                                    }
                                }
                            }
                            "NORMAL" => {
                                let s = source(sources, id)?;
                                ctx.build(s, input.offset, &mut normal.array, false, budget)?;
                                normal.stride = s.stride;
                            }
                            "COLOR" => {
                                let s = source(sources, id)?;
                                ctx.build(s, input.offset, &mut color.array, true, budget)?;
                                color.stride = s.stride;
                            }
                            "TEXCOORD" => {
                                let s = source(sources, id)?;
                                ctx.build(s, input.offset, &mut uv.array, false, budget)?;
                                uv.stride = s.stride;
                            }
                            "TEXCOORD1" => {
                                let s = source(sources, id)?;
                                ctx.build(s, input.offset, &mut uv1.array, false, budget)?;
                                // r188 assigns the uv stride here.
                                uv.stride = s.stride;
                            }
                            _ => {} // console.warn( 'Semantic "%s" not handled ...' )
                        }
                    }
                }
                "NORMAL" => {
                    let s = source(sources, &input.id)?;
                    ctx.build(s, input.offset, &mut normal.array, false, budget)?;
                    normal.stride = s.stride;
                }
                "COLOR" => {
                    let s = source(sources, &input.id)?;
                    ctx.build(s, input.offset, &mut color.array, true, budget)?;
                    color.stride = s.stride;
                }
                "TEXCOORD" => {
                    let s = source(sources, &input.id)?;
                    ctx.build(s, input.offset, &mut uv.array, false, budget)?;
                    uv.stride = s.stride;
                }
                "TEXCOORD1" => {
                    let s = source(sources, &input.id)?;
                    ctx.build(s, input.offset, &mut uv1.array, false, budget)?;
                    uv1.stride = s.stride;
                }
                _ => {}
            }
        }
    }
    // build geometry
    for (name, acc) in [
        ("position", position),
        ("normal", normal),
        ("color", color),
        ("uv", uv),
        ("uv1", uv1),
        ("skinIndex", skin_index),
        ("skinWeight", skin_weight),
    ] {
        if !acc.array.is_empty() {
            let s = acc.stride;
            if !(s.is_finite() && s >= 1.0 && s.fract() == 0.0 && s <= 1_000_000.0) {
                return Err(ColladaError::Malformed("invalid attribute stride"));
            }
            let array: Vec<f32> = acc.array.iter().map(|&v| v as f32).collect();
            geometry.set_attribute(name, BufferAttribute::new(array, s as usize, false)?)?;
        }
    }
    Ok(ColladaGeometry {
        data: geometry,
        primitive_type: prims.first().map(|p| p.type_.clone()).unwrap_or_default(),
        material_keys,
    })
}

/// The per-primitive state `buildGeometryData` reads.
struct Ctx<'a> {
    primitive: &'a ColladaPrimitive,
    position_source: Option<&'a ColladaSource>,
    position_offset: f64,
}

/// JS `array[ pos ] = value` on a plain array.
fn js_set(array: &mut Vec<f64>, pos: f64, value: f64, budget: &mut usize) -> R<()> {
    if !(pos >= 0.0 && pos.fract() == 0.0 && pos < 4_294_967_295.0) {
        return Ok(()); // a property, not an element
    }
    let i = pos as usize;
    if i < array.len() {
        array[i] = value;
    } else {
        charge(budget, i + 1 - array.len())?;
        array.resize(i, f64::NAN);
        array.push(value);
    }
    Ok(())
}

/// JS 2D polygon area (`ShapeUtils.area`).
fn js_area(c: &[[f64; 2]]) -> f64 {
    let n = c.len();
    let mut a = 0.0;
    if n == 0 {
        return 0.0;
    }
    let mut p = n - 1;
    for q in 0..n {
        a += c[p][0] * c[q][1] - c[q][0] * c[p][1];
        p = q;
    }
    a * 0.5
}

impl Ctx<'_> {
    fn indices(&self) -> R<&[f64]> {
        self.primitive
            .p
            .as_deref()
            .ok_or(ColladaError::Malformed("primitive without p"))
    }

    fn push_vector(
        &self,
        i: f64,
        source: &ColladaSource,
        offset: f64,
        array: &mut Vec<f64>,
        is_color: bool,
        budget: &mut usize,
    ) -> R<()> {
        let indices = self.indices()?;
        let source_stride = source.stride;
        let mut index = js_get(indices, i + offset) * source_stride;
        let length = index + source_stride;
        if index < length {
            if !(index.abs() < MAX_SAFE && length.abs() < MAX_SAFE) {
                return Err(ColladaError::Limit);
            }
            let n = (length - index).ceil();
            if n > *budget as f64 {
                return Err(ColladaError::Limit);
            }
            charge(budget, n as usize)?;
            while index < length {
                array.push(source.num(index));
                index += 1.0;
            }
        }
        if is_color {
            // convert the vertex colors from srgb to linear if present
            let start = array.len() as f64 - source_stride;
            let rgb = [
                js_get(array, start),
                js_get(array, start + 1.0),
                js_get(array, start + 2.0),
            ]
            .map(srgb_to_linear);
            for (k, v) in rgb.into_iter().enumerate() {
                js_set(array, start + k as f64, v, budget)?;
            }
        }
        Ok(())
    }

    /// `buildGeometryData( primitive, source, offset, array, isColor )`.
    fn build(
        &self,
        source: &ColladaSource,
        offset: f64,
        array: &mut Vec<f64>,
        is_color: bool,
        budget: &mut usize,
    ) -> R<()> {
        let stride = self.primitive.stride;
        let push = |i: f64, array: &mut Vec<f64>, budget: &mut usize| {
            self.push_vector(i, source, offset, array, is_color, budget)
        };
        if let Some(vcount) = &self.primitive.vcount {
            let mut index = 0.0f64;
            for &count in vcount {
                if count == 4.0 {
                    let (a, b, c, d) = (
                        index,
                        index + stride,
                        index + stride * 2.0,
                        index + stride * 3.0,
                    );
                    for v in [a, b, d, b, c, d] {
                        push(v, array, budget)?;
                    }
                } else if count == 3.0 {
                    for v in [index, index + stride, index + stride * 2.0] {
                        push(v, array, budget)?;
                    }
                } else if count > 4.0 {
                    let indices = self.indices()?;
                    if count.ceil() > indices.len() as f64 {
                        return Err(ColladaError::Malformed("vcount exceeds p"));
                    }
                    let n = count.ceil() as usize;
                    let ps = self
                        .position_source
                        .ok_or(ColladaError::Malformed("polygon without position source"))?;
                    // prepare vertices which represent the polygon's contour
                    let mut verts = Vec::with_capacity(n);
                    for k in 0..n {
                        let a = index + stride * k as f64 + self.position_offset;
                        let pi = js_get(indices, a) * ps.stride;
                        verts.push([ps.num(pi), ps.num(pi + 1.0), ps.num(pi + 2.0)]);
                    }
                    // determine surface normal (Triangle.getNormal)
                    let (va, vb, vc) = (verts[0], verts[1], verts[2]);
                    let t = [vc[0] - vb[0], vc[1] - vb[1], vc[2] - vb[2]];
                    let u = [va[0] - vb[0], va[1] - vb[1], va[2] - vb[2]];
                    let mut nrm = [
                        t[1] * u[2] - t[2] * u[1],
                        t[2] * u[0] - t[0] * u[2],
                        t[0] * u[1] - t[1] * u[0],
                    ];
                    let lsq = nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2];
                    if lsq > 0.0 {
                        let s = 1.0 / lsq.sqrt();
                        nrm = nrm.map(|c| c * s);
                    } else {
                        nrm = [0.0; 3];
                    }
                    // project to 2D and triangulate
                    let (ax, ay, az) = (nrm[0].abs(), nrm[1].abs(), nrm[2].abs());
                    let mut v2: Vec<[f64; 2]> = if ax > ay && ax > az {
                        verts.iter().map(|v| [v[1], v[2]]).collect()
                    } else if ay > az {
                        verts.iter().map(|v| [v[0], v[2]]).collect()
                    } else {
                        verts.iter().map(|v| [v[0], v[1]]).collect()
                    };
                    let is_clock_wise = js_area(&v2) < 0.0;
                    if is_clock_wise {
                        v2.reverse();
                    }
                    let contour: Vec<Vector2> = v2
                        .iter()
                        .map(|p| Vector2::new(p[0] as f32, p[1] as f32))
                        .collect();
                    let faces = ShapeUtils::triangulate_shape(&contour, &[]).unwrap_or_default();
                    // build indices
                    for face in faces {
                        let f = face.map(f64::from);
                        let (i0, i1, i2) = if !is_clock_wise {
                            (f[0], f[1], f[2])
                        } else {
                            (count - 1.0 - f[0], count - 1.0 - f[2], count - 1.0 - f[1])
                        };
                        for v in [
                            index + stride * i0,
                            index + stride * i1,
                            index + stride * i2,
                        ] {
                            push(v, array, budget)?;
                        }
                    }
                }
                index += stride * count;
            }
        } else {
            let len = self.indices()?.len() as f64;
            let mut i = 0.0f64;
            while i < len {
                push(i, array, budget)?;
                let next = i + stride;
                if next.is_nan() {
                    break;
                }
                if next <= i {
                    // the JS loop never ends
                    return Err(ColladaError::Limit);
                }
                i = next;
            }
        }
        Ok(())
    }
}
