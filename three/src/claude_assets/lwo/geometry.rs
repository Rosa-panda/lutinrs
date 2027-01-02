//! Port of r188 `LWOLoader.js` classes `LWOTreeParser` and `GeometryParser`.
use std::collections::HashMap;

use super::iff::{strict_eq, truthy, IffTree, IffValue, ROOT};
use super::material::{LwoMaterial, LwoTexture, MaterialParser};
use super::{LwoError, LwoResult};
use crate::{AttributeData, BufferAttribute, BufferGeometryData};

/// Total output scalars (positions, normals, uvs, morphs, indices) one parse
/// may produce; guards against small files that expand (many layers or morph
/// targets over one large point list, far-out-of-range UV indices).
const MAX_OUTPUT_SCALARS: usize = 64 * 1024 * 1024;
/// Maximum mesh nesting depth (the JS hierarchy is unbounded).
const MAX_DEPTH: usize = 1024;

/// Which object `parseMesh` creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LwoMeshKind {
    Mesh,
    Points,
    LineSegments,
}

/// `PointsMaterial( { color: mat.color, size: 0.1, map: mat.map } )`.
#[derive(Clone, Debug, PartialEq)]
pub struct LwoPointsMaterial {
    pub color: [f64; 3],
    pub size: f64,
    pub map: Option<LwoTexture>,
}
/// `LineBasicMaterial( { color: mat.color } )`.
#[derive(Clone, Debug, PartialEq)]
pub struct LwoLineMaterial {
    pub color: [f64; 3],
}

/// One entry of the material array built by `getMaterials`.
#[derive(Clone, Debug, PartialEq)]
pub enum LwoMaterialSlot {
    /// Index into [`LwoResult::materials`] (`getMaterialByName`).
    Surface(usize),
    Points(LwoPointsMaterial),
    Line(LwoLineMaterial),
}
/// `mesh.material`: a single material when exactly one entry is truthy,
/// otherwise the array (which may hold `undefined` entries as `None`).
#[derive(Clone, Debug, PartialEq)]
pub enum LwoMeshMaterial {
    Single(LwoMaterialSlot),
    Array(Vec<Option<LwoMaterialSlot>>),
}

/// A `Mesh` / `Points` / `LineSegments` produced for one LWO layer.
#[derive(Clone, Debug, PartialEq)]
pub struct LwoMesh {
    pub kind: LwoMeshKind,
    pub name: String,
    /// position, normal (computeVertexNormals), uv, groups, index and
    /// `morphAttributes.position` (named by morph map, `morphTargetsRelative`
    /// false).
    pub geometry: BufferGeometryData,
    /// `geometry.userData.matNames` (`None` = `undefined`).
    pub mat_names: Vec<Option<String>>,
    pub material: LwoMeshMaterial,
    /// `mesh.pivot`, set only when the layer pivot is non-zero.
    pub pivot: Option<[f64; 3]>,
    pub children: Vec<LwoMesh>,
}

struct Budget(usize);
impl Budget {
    fn take(&mut self, n: usize) -> Result<(), LwoError> {
        self.0 = self
            .0
            .checked_add(n)
            .filter(|&t| t <= MAX_OUTPUT_SCALARS)
            .ok_or(LwoError::Limit)?;
        Ok(())
    }
}

/// `LWOTreeParser.parse( modelName )`.
pub(super) fn parse_tree(
    tree: &IffTree,
    base_path: &str,
    model_name: &str,
) -> Result<LwoResult, LwoError> {
    let materials = MaterialParser::new(tree, base_path).parse()?;
    let meshes = parse_layers(tree, &materials, model_name)?;
    Ok(LwoResult { materials, meshes })
}

struct Node {
    mesh: LwoMesh,
    children: Vec<usize>,
    depth: usize,
}

/// `parseLayers`: builds every layer mesh and the parent/child hierarchy
/// (`meshes[ layer.parent ].add( mesh )`).
fn parse_layers(
    tree: &IffTree,
    materials: &[LwoMaterial],
    model_name: &str,
) -> Result<Vec<LwoMesh>, LwoError> {
    let root = IffValue::Object(ROOT);
    let layers = match tree.get_prop(Some(&root), "layers")? {
        Some(IffValue::ObjectArray(l)) => l.clone(),
        _ => return Err(LwoError::Malformed("lwoTree.layers is not an array")),
    };
    let mut budget = Budget(0);
    let mut nodes: Vec<Node> = Vec::new();
    let mut by_number: HashMap<u64, usize> = HashMap::new();
    let mut finals: Vec<usize> = Vec::new();
    for layer_id in layers {
        let layer = IffValue::Object(layer_id);
        let geo = tree.get_prop(Some(&layer), "geometry")?;
        let (geometry, mat_names) = GeometryParser {
            tree,
            budget: &mut budget,
        }
        .parse(geo, &layer)?;
        let mesh = parse_mesh(tree, materials, model_name, geometry, mat_names, &layer)?;
        let idx = nodes.len();
        let number = tree.get_prop(Some(&layer), "number")?;
        let parent = tree.get_prop(Some(&layer), "parent")?;
        nodes.push(Node {
            mesh,
            children: Vec::new(),
            depth: 0,
        });
        by_number.insert(number_key(number)?, idx);
        if matches!(parent, Some(IffValue::Number(n)) if *n == -1.0) {
            finals.push(idx);
        } else {
            let p = *by_number
                .get(&number_key(parent)?)
                .ok_or(LwoError::Malformed("layer parent is not a previous layer"))?;
            // Object3D.add( this ) only logs an error.
            if p != idx {
                let depth = nodes[p].depth + 1;
                if depth > MAX_DEPTH {
                    return Err(LwoError::Limit);
                }
                nodes[idx].depth = depth;
                nodes[p].children.push(idx);
            }
        }
    }
    // Children are always created after their parent, so build bottom-up.
    let mut built: Vec<Option<LwoMesh>> = Vec::with_capacity(nodes.len());
    let mut child_lists = Vec::with_capacity(nodes.len());
    for node in nodes {
        built.push(Some(node.mesh));
        child_lists.push(node.children);
    }
    for i in (0..built.len()).rev() {
        let mut children = Vec::with_capacity(child_lists[i].len());
        for &c in &child_lists[i] {
            if let Some(m) = built[c].take() {
                children.push(m);
            }
        }
        if let Some(m) = built[i].as_mut() {
            m.children = children;
        }
    }
    Ok(finals.into_iter().filter_map(|i| built[i].take()).collect())
}

/// Key of the sparse `meshes[]` array (a JS number).
fn number_key(v: Option<&IffValue>) -> Result<u64, LwoError> {
    match v {
        Some(IffValue::Number(n)) => Ok(n.to_bits()),
        _ => Err(LwoError::Malformed("layer number is not a number")),
    }
}

/// JS `String( number )` for the layer numbers (u16 integers).
fn js_number_string(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `parseMesh` + `getMaterials` + `getMaterialByName`.
fn parse_mesh(
    tree: &IffTree,
    materials: &[LwoMaterial],
    model_name: &str,
    geometry: BufferGeometryData,
    mat_names: Vec<Option<String>>,
    layer: &IffValue,
) -> Result<LwoMesh, LwoError> {
    let geo = tree.get_prop(Some(layer), "geometry")?;
    let ty = tree.get_prop(geo, "type")?;
    let kind = match ty {
        Some(IffValue::String(s)) if s == "points" => LwoMeshKind::Points,
        Some(IffValue::String(s)) if s == "lines" => LwoMeshKind::LineSegments,
        _ => LwoMeshKind::Mesh,
    };
    let mut slots: Vec<Option<LwoMaterialSlot>> = mat_names
        .iter()
        .map(|name| {
            name.as_ref()
                .and_then(|n| materials.iter().position(|m| &m.name == n))
                .map(LwoMaterialSlot::Surface)
        })
        .collect();
    if kind != LwoMeshKind::Mesh {
        for slot in &mut slots {
            let Some(LwoMaterialSlot::Surface(i)) = *slot else {
                return Err(LwoError::Malformed(
                    "points/lines layer references an unknown surface",
                ));
            };
            let mat = &materials[i];
            *slot = Some(if kind == LwoMeshKind::Points {
                LwoMaterialSlot::Points(LwoPointsMaterial {
                    color: mat.color,
                    size: 0.1,
                    map: mat.map.clone(),
                })
            } else {
                LwoMaterialSlot::Line(LwoLineMaterial { color: mat.color })
            });
        }
    }
    let truthy_count = slots.iter().filter(|s| s.is_some()).count();
    let material = if truthy_count == 1 {
        LwoMeshMaterial::Single(
            slots
                .into_iter()
                .flatten()
                .next()
                .ok_or(LwoError::Malformed("material slot"))?,
        )
    } else {
        LwoMeshMaterial::Array(slots)
    };
    let name = match tree.get_prop(Some(layer), "name")? {
        v if truthy(v) => match v {
            Some(IffValue::String(s)) => s.clone(),
            _ => return Err(LwoError::Malformed("layer name is not a string")),
        },
        _ => {
            let number = match tree.get_prop(Some(layer), "number")? {
                Some(IffValue::Number(n)) => *n,
                _ => f64::NAN,
            };
            format!("{model_name}_layer_{}", js_number_string(number))
        }
    };
    let pivot = match tree.get_prop(Some(layer), "pivot")? {
        Some(IffValue::F32Array(p)) if p.len() >= 3 => {
            if p[0] != 0.0 || p[1] != 0.0 || p[2] != 0.0 {
                Some([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            } else {
                None
            }
        }
        _ => return Err(LwoError::Malformed("layer pivot")),
    };
    Ok(LwoMesh {
        kind,
        name,
        geometry,
        mat_names,
        material,
        pivot,
        children: Vec::new(),
    })
}

struct GeometryParser<'t, 'b> {
    tree: &'t IffTree,
    budget: &'b mut Budget,
}

fn index_array<'t>(
    v: Option<&'t IffValue>,
    what: &'static str,
) -> Result<Option<&'t [u32]>, LwoError> {
    match v {
        None | Some(IffValue::Undefined) => Ok(None),
        Some(IffValue::IndexArray(a)) => Ok(Some(a)),
        _ => Err(LwoError::Malformed(what)),
    }
}
fn f32_array<'t>(
    v: Option<&'t IffValue>,
    what: &'static str,
) -> Result<Option<&'t [f32]>, LwoError> {
    match v {
        None | Some(IffValue::Undefined) => Ok(None),
        Some(IffValue::F32Array(a)) => Ok(Some(a)),
        _ => Err(LwoError::Malformed(what)),
    }
}
fn attr(array: Vec<f32>, item_size: usize) -> Result<BufferAttribute<f32>, LwoError> {
    BufferAttribute::new(array, item_size, false).map_err(LwoError::Attribute)
}

impl GeometryParser<'_, '_> {
    /// `GeometryParser.parse( geoData, layer )`.
    fn parse(
        &mut self,
        geo: Option<&IffValue>,
        layer: &IffValue,
    ) -> Result<(BufferGeometryData, Vec<Option<String>>), LwoError> {
        let tree = self.tree;
        // new Float32BufferAttribute( geoData.points, 3 ): undefined -> empty.
        let positions: Vec<f32> = f32_array(tree.get_prop(geo, "points")?, "geometry points")?
            .map_or_else(Vec::new, <[f32]>::to_vec);
        self.budget.take(positions.len())?;
        let dims = index_array(
            tree.get_prop(geo, "polygonDimensions")?,
            "polygonDimensions",
        )?
        .ok_or(LwoError::Malformed("polygonDimensions is undefined"))?;
        let vertex_indices = index_array(tree.get_prop(geo, "vertexIndices")?, "vertexIndices")?;
        let indices = self.split_indices(vertex_indices, dims)?;

        let mut geometry = BufferGeometryData::new();
        let vertex_count = positions.len() / 3;
        let ty = tree.get_prop(geo, "type")?;
        let material_indices =
            index_array(tree.get_prop(geo, "materialIndices")?, "materialIndices")?;
        let mat_names = self.parse_groups(&mut geometry, ty, dims, material_indices)?;

        let normals = compute_vertex_normals(&positions, &indices);
        self.budget.take(normals.len())?;
        let uvs = self.parse_uvs(layer, vertex_count)?;
        let morphs = self.parse_morph_targets(layer, &positions)?;

        geometry
            .set_attribute("position", attr(positions, 3)?)
            .map_err(LwoError::Attribute)?;
        geometry
            .set_index(Some(indices))
            .map_err(LwoError::Attribute)?;
        geometry
            .set_attribute("normal", attr(normals, 3)?)
            .map_err(LwoError::Attribute)?;
        geometry
            .set_attribute("uv", attr(uvs, 2)?)
            .map_err(LwoError::Attribute)?;
        if !morphs.is_empty() {
            let mut list = Vec::with_capacity(morphs.len());
            for (name, points) in morphs {
                let mut a = attr(points, 3)?;
                a.name = name;
                list.push(AttributeData::from(a));
            }
            geometry
                .morph_attributes
                .insert("position".to_owned(), list);
        }
        geometry.morph_targets_relative = false;
        Ok((geometry, mat_names))
    }

    /// `splitIndices`: triangles/lines/points as is, quads as two triangles,
    /// larger polygons as a fan. Missing entries become 0 (Uint16/32 array
    /// conversion of `undefined`).
    fn split_indices(
        &mut self,
        indices: Option<&[u32]>,
        dims: &[u32],
    ) -> Result<Vec<u32>, LwoError> {
        let mut out = Vec::new();
        let at = |i: usize| -> Result<u32, LwoError> {
            let list = indices.ok_or(LwoError::Malformed("vertexIndices is undefined"))?;
            Ok(list.get(i).copied().unwrap_or(0))
        };
        let mut i = 0usize;
        for &dim in dims {
            let d = dim as usize;
            let added = if d < 4 { d } else { 3 * (d - 2) };
            self.budget.take(added)?;
            if d < 4 {
                for k in 0..d {
                    out.push(at(i + k)?);
                }
            } else if d == 4 {
                out.extend([
                    at(i)?,
                    at(i + 1)?,
                    at(i + 2)?,
                    at(i)?,
                    at(i + 2)?,
                    at(i + 3)?,
                ]);
            } else {
                // JS warns: polygons with greater than 4 sides are not supported.
                for k in 1..d - 1 {
                    out.extend([at(i)?, at(i + k)?, at(i + k + 1)?]);
                }
            }
            i += d;
        }
        Ok(out)
    }

    /// `parseGroups` (assumes PTAG pairs are in polygon order, as JS does,
    /// including its `indexPairs[ tag ]` truthiness test that treats a
    /// remembered slot 0 as absent).
    fn parse_groups(
        &mut self,
        geometry: &mut BufferGeometryData,
        ty: Option<&IffValue>,
        dims: &[u32],
        material_indices: Option<&[u32]>,
    ) -> Result<Vec<Option<String>>, LwoError> {
        let root = IffValue::Object(ROOT);
        let tags_value = self.tree.get_prop(Some(&root), "tags")?;
        let tag = |mi: Option<u32>| -> Result<Option<String>, LwoError> {
            let Some(IffValue::StringArray(tags)) = tags_value else {
                return Err(LwoError::Malformed("lwoTree.tags is not an array"));
            };
            Ok(mi.and_then(|m| tags.get(m as usize).cloned()))
        };
        let key = |t: &Option<String>| t.clone().unwrap_or_else(|| "undefined".to_owned());
        let elem_size = match ty {
            Some(IffValue::String(s)) if s == "lines" => 2,
            Some(IffValue::String(s)) if s == "points" => 1,
            _ => 3,
        };
        let remapped = self.split_material_indices(dims, material_indices)?;
        let mut mat_names: Vec<Option<String>> = Vec::new();
        let set_name = |names: &mut Vec<Option<String>>, i: usize, v: Option<String>| {
            if i < names.len() {
                names[i] = v;
            } else {
                names.resize(i, None);
                names.push(v);
            }
        };
        let mut index_num = 0usize;
        let mut index_pairs: HashMap<String, usize> = HashMap::new();
        // `prevMaterialIndex` (None = undefined, re-seeded while undefined).
        let mut prev: Option<u32> = None;
        let mut material_index: Option<u32> = None;
        let mut prev_start = 0usize;
        let mut current_count = 0usize;
        let mut groups = 0usize;
        for (pair, i) in (0..remapped.len()).step_by(2).enumerate() {
            material_index = remapped.get(i + 1).copied().flatten();
            if pair == 0 {
                set_name(&mut mat_names, index_num, tag(material_index)?);
            }
            if prev.is_none() {
                prev = material_index;
            }
            let prev_mi = prev;
            if material_index != prev_mi {
                let prev_tag = tag(prev_mi)?;
                let current_index = match index_pairs.get(&key(&prev_tag)) {
                    Some(&n) if n != 0 => n,
                    _ => {
                        index_pairs.insert(key(&prev_tag), index_num);
                        set_name(&mut mat_names, index_num, prev_tag);
                        index_num += 1;
                        index_num - 1
                    }
                };
                geometry
                    .add_group(prev_start, current_count, current_index)
                    .map_err(LwoError::Attribute)?;
                groups += 1;
                prev_start += current_count;
                prev = material_index;
                current_count = 0;
            }
            current_count += elem_size;
        }
        if groups > 0 {
            let last_tag = tag(material_index)?;
            let current_index = match index_pairs.get(&key(&last_tag)) {
                Some(&n) if n != 0 => n,
                _ => {
                    index_pairs.insert(key(&last_tag), index_num);
                    set_name(&mut mat_names, index_num, last_tag);
                    index_num
                }
            };
            geometry
                .add_group(prev_start, current_count, current_index)
                .map_err(LwoError::Attribute)?;
        }
        Ok(mat_names)
    }

    /// `splitMaterialIndices`: one (polygon, material) pair per output
    /// triangle; pairs past the PTAG data are `undefined`.
    fn split_material_indices(
        &mut self,
        dims: &[u32],
        indices: Option<&[u32]>,
    ) -> Result<Vec<Option<u32>>, LwoError> {
        let mut out = Vec::new();
        for (i, &dim) in dims.iter().enumerate() {
            let list = indices.ok_or(LwoError::Malformed("PTAG SURF missing for polygons"))?;
            let a = list.get(i * 2).copied();
            let b = list.get(i * 2 + 1).copied();
            let repeat = if dim <= 3 {
                1
            } else if dim == 4 {
                2
            } else {
                dim as usize - 2
            };
            self.budget.take(repeat * 2)?;
            for _ in 0..repeat {
                out.extend([a, b]);
            }
        }
        Ok(out)
    }

    /// `parseUVs`: VMAP UVs of all maps merged into one `uv` attribute (later
    /// maps overwrite earlier ones), zero elsewhere. VMADs are ignored as in
    /// JS. An index past the vertex count grows the plain JS array; the holes
    /// become NaN in the Float32Array.
    fn parse_uvs(&mut self, layer: &IffValue, vertex_count: usize) -> Result<Vec<f32>, LwoError> {
        let tree = self.tree;
        let mut remapped = vec![0f32; vertex_count * 2];
        self.budget.take(remapped.len())?;
        if let Some(IffValue::Object(id)) = tree.get_prop(Some(layer), "uvs")? {
            let maps = tree
                .object(*id)
                .ok_or(LwoError::Malformed("dangling object"))?;
            for (_, entry) in maps.iter_js() {
                let uvs = f32_array(tree.get_prop(Some(entry), "uvs")?, "uvs")?;
                let uv_indices =
                    index_array(tree.get_prop(Some(entry), "uvIndices")?, "uvIndices")?
                        .ok_or(LwoError::Malformed("uvIndices is undefined"))?;
                for (j, &i) in uv_indices.iter().enumerate() {
                    let uvs = uvs.ok_or(LwoError::Malformed("uvs is undefined"))?;
                    let base = i as usize * 2;
                    if base + 2 > remapped.len() {
                        self.budget.take(base + 2 - remapped.len())?;
                        remapped.resize(base + 2, f32::NAN);
                    }
                    remapped[base] = uvs.get(j * 2).copied().unwrap_or(f32::NAN);
                    remapped[base + 1] = uvs.get(j * 2 + 1).copied().unwrap_or(f32::NAN);
                }
            }
        }
        Ok(remapped)
    }

    /// `parseMorphTargets`: one absolute morph position attribute per map.
    fn parse_morph_targets(
        &mut self,
        layer: &IffValue,
        positions: &[f32],
    ) -> Result<Vec<(String, Vec<f32>)>, LwoError> {
        let tree = self.tree;
        let mut out = Vec::new();
        let Some(IffValue::Object(id)) = tree.get_prop(Some(layer), "morphTargets")? else {
            return Ok(out);
        };
        let targets = tree
            .object(*id)
            .ok_or(LwoError::Malformed("dangling object"))?;
        for (name, entry) in targets.iter_js() {
            self.budget.take(positions.len())?;
            let mut remapped = positions.to_vec();
            let points = f32_array(tree.get_prop(Some(entry), "points")?, "morph points")?;
            let indices = index_array(tree.get_prop(Some(entry), "indices")?, "morph indices")?
                .ok_or(LwoError::Malformed("morph indices is undefined"))?;
            let relative = strict_eq(
                tree.get_prop(Some(entry), "type")?,
                Some(&IffValue::String("relative".into())),
            );
            for (j, &i) in indices.iter().enumerate() {
                let points = points.ok_or(LwoError::Malformed("morph points is undefined"))?;
                for c in 0..3 {
                    let v = points.get(j * 3 + c).copied().unwrap_or(f32::NAN);
                    // Typed-array writes outside the array are ignored.
                    if let Some(slot) = remapped.get_mut(i as usize * 3 + c) {
                        if relative {
                            *slot += v;
                        } else {
                            *slot = v;
                        }
                    }
                }
            }
            out.push((name.to_owned(), remapped));
        }
        Ok(out)
    }
}

/// `BufferGeometry.computeVertexNormals` for an indexed geometry followed by
/// `normalizeNormals`, with the JS out-of-range behaviour: reads outside the
/// position/normal arrays (or past the index end for non-triangle index
/// counts) are NaN, writes outside are dropped. Accumulation is rounded to
/// f32 per write like the Float32Array attribute.
fn compute_vertex_normals(positions: &[f32], index: &[u32]) -> Vec<f32> {
    let mut normals = vec![0f32; positions.len()];
    let read = |a: &[f32], v: Option<u32>| -> [f64; 3] {
        match v.map(|v| v as usize * 3) {
            Some(b) if b + 2 < a.len() => {
                [f64::from(a[b]), f64::from(a[b + 1]), f64::from(a[b + 2])]
            }
            _ => [f64::NAN; 3],
        }
    };
    let mut i = 0usize;
    while i < index.len() {
        let va = index.get(i).copied();
        let vb = index.get(i + 1).copied();
        let vc = index.get(i + 2).copied();
        let pa = read(positions, va);
        let pb = read(positions, vb);
        let pc = read(positions, vc);
        let cb = [pc[0] - pb[0], pc[1] - pb[1], pc[2] - pb[2]];
        let ab = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
        let n = [
            cb[1] * ab[2] - cb[2] * ab[1],
            cb[2] * ab[0] - cb[0] * ab[2],
            cb[0] * ab[1] - cb[1] * ab[0],
        ];
        let na = read(&normals, va);
        let nb = read(&normals, vb);
        let nc = read(&normals, vc);
        for (v, old) in [(va, na), (vb, nb), (vc, nc)] {
            if let Some(b) = v.map(|v| v as usize * 3) {
                if b + 2 < normals.len() {
                    for c in 0..3 {
                        normals[b + c] = (old[c] + n[c]) as f32;
                    }
                }
            }
        }
        i += 3;
    }
    for chunk in normals.as_chunks_mut::<3>().0 {
        let v = chunk.map(f64::from);
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
        let s = 1.0 / len;
        for c in 0..3 {
            chunk[c] = (v[c] * s) as f32;
        }
    }
    normals
}
