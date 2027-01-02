//! `LDrawUtils`, source-level port of Three.js r188
//! `examples/jsm/utils/LDrawUtils.js` (commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391), over the record types of
//! [`crate::claude_assets::ldraw`].
//!
//! Ported:
//! - `LDrawUtils.mergeObject(object)` with its inner `extractGroup`,
//!   `addGeometry` and `permuteAttribute`: pre-order traversal
//!   (`object.traverse`) of [`LDrawGroup`] children with world matrices from
//!   each group's position / quaternion / scale (`updateMatrixWorld`; meshes
//!   and line segments have an identity local matrix in the loader output),
//!   geometry clone, first-two-vertex permutation of `position` and `normal`
//!   when `matrixWorld.determinant() < 0`, `geometry.applyMatrix4(matrixWorld)`
//!   (position, normal with the normal matrix, tangent as a direction),
//!   conditional lines' `control0` / `control1` `applyMatrix4` and `direction`
//!   `applyNormalMatrix`, material-array objects split per group with
//!   `extractGroup` (`min(group.count, floor(len / 3) - group.start)` vertices,
//!   `position` + `normal` for meshes, plus `control0` / `control1` /
//!   `direction` for conditional lines), per-material buckets in first-seen
//!   order for meshes, lines and conditional lines, `mergeGeometries`
//!   without groups, output order meshes, lines, conditional lines, and
//!   `userData.buildingStep = 0`, `userData.numBuildingSteps = 1`.
//! - Three.js core pieces hand-copied (no core `src/` in the reference tree):
//!   `Matrix4.compose`, `Matrix4.multiply`, `Matrix4.determinant`,
//!   `Matrix3.getNormalMatrix` (inverse-transpose, all zeros when singular),
//!   `BufferAttribute.applyMatrix4` (with the `w` divide of
//!   `Vector3.applyMatrix4`), `applyNormalMatrix` (normalized) and
//!   `transformDirection` (normalized). Math is `f64`, written back into the
//!   attribute's own storage type.
//!
//! Output: an [`LDrawGroup`] record mirroring the new `Group`: name empty,
//! identity transform, `user_data` default except `building_step = Some(0)`
//! and `num_building_steps = Some(1)` (so `ldraw_type` is empty), children
//! `LDrawObject::Mesh` / `LineSegments` / `ConditionalLineSegments` with a
//! single material slot each, and the input root's `materials` arena and
//! `warnings` copied so slots stay valid.
//!
//! Not ported / deviations from the JS:
//! - Material identity is `mat.uuid` in JS. Here a bucket key is the
//!   [`LDrawMaterialSlot`]: `Mesh(i)`, `Edge(i)`, `ConditionalEdge(i)`. Since
//!   the loader port copies an `EDGE <code>` edge material by value, two slots
//!   that were one JS object may form two buckets. All `Pending(code)` slots
//!   share one bucket, like the JS `undefined` uuid key of a colour-code
//!   string; its slot is the first one seen (the JS keeps the first `mat`).
//! - A group whose `materialIndex` is past the material array throws a
//!   `TypeError` in JS (`undefined.uuid`); here
//!   [`LDrawUtilsError::Malformed`] is returned.
//! - `extractGroup` sub-arrays share the JS buffers; here they are copies
//!   (crate `remap_attribute`), keeping the storage type; the JS new
//!   `BufferAttribute` drops a `normalized` flag, this copy keeps it.
//! - `permuteAttribute` on a partial last element would write NaN from
//!   out-of-range reads in JS; here that is [`LDrawUtilsError::Malformed`].
//! - `mergeGeometries` returning `null` (incompatible attributes) gives a mesh
//!   with a `null` geometry in JS; here the merge error is returned
//!   ([`LDrawUtilsError::Attribute`]). Buckets larger than the crate merge
//!   limit (1024 inputs) are merged in chunks, which gives the same
//!   concatenation since no groups are kept.
//! - Morph attributes are cloned untransformed, as JS `applyMatrix4` leaves
//!   them; the crate merge then requires them to match.
use crate::claude_assets::ldraw::{
    LDrawGroup, LDrawGroupUserData, LDrawMaterialSlot, LDrawObject, LDrawPrimitive,
};
use crate::{geometry_utils, AttributeData, AttributeError, BufferGeometryData};
use std::collections::HashMap;
use std::fmt;

type M4 = [f64; 16];
const MAX_DEPTH: usize = 512;
const MERGE_CHUNK: usize = 1024;

/// Errors of [`LDrawUtils::merge_object`].
#[derive(Clone, Debug, PartialEq)]
pub enum LDrawUtilsError {
    Malformed(&'static str),
    Limit,
    Attribute(AttributeError),
}
impl fmt::Display for LDrawUtilsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(m) => write!(f, "LDrawUtils: malformed input: {m}"),
            Self::Limit => write!(f, "LDrawUtils: size or depth limit exceeded"),
            Self::Attribute(e) => write!(f, "LDrawUtils: {e}"),
        }
    }
}
impl std::error::Error for LDrawUtilsError {}
impl From<AttributeError> for LDrawUtilsError {
    fn from(e: AttributeError) -> Self {
        Self::Attribute(e)
    }
}

/// Mirrors r188 `LDrawUtils` (static methods only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LDrawUtils;

fn compose(p: [f64; 3], q: [f64; 4], s: [f64; 3]) -> M4 {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    let [sx, sy, sz] = s;
    [
        (1.0 - (yy + zz)) * sx,
        (xy + wz) * sx,
        (xz - wy) * sx,
        0.0,
        (xy - wz) * sy,
        (1.0 - (xx + zz)) * sy,
        (yz + wx) * sy,
        0.0,
        (xz + wy) * sz,
        (yz - wx) * sz,
        (1.0 - (xx + yy)) * sz,
        0.0,
        p[0],
        p[1],
        p[2],
        1.0,
    ]
}
/// `Matrix4.multiplyMatrices(a, b)` (column-major).
fn multiply(a: &M4, b: &M4) -> M4 {
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}
/// `Matrix4.determinant()` (r188 formula).
fn determinant(te: &M4) -> f64 {
    let (n11, n12, n13, n14) = (te[0], te[4], te[8], te[12]);
    let (n21, n22, n23, n24) = (te[1], te[5], te[9], te[13]);
    let (n31, n32, n33, n34) = (te[2], te[6], te[10], te[14]);
    let (n41, n42, n43, n44) = (te[3], te[7], te[11], te[15]);
    let t11 = n23 * n34 - n24 * n33;
    let t12 = n22 * n34 - n24 * n32;
    let t13 = n22 * n33 - n23 * n32;
    let t21 = n21 * n34 - n24 * n31;
    let t22 = n21 * n33 - n23 * n31;
    let t23 = n21 * n32 - n22 * n31;
    n11 * (n42 * t11 - n43 * t12 + n44 * t13) - n12 * (n41 * t11 - n43 * t21 + n44 * t22)
        + n13 * (n41 * t12 - n42 * t21 + n44 * t23)
        - n14 * (n41 * t13 - n42 * t22 + n43 * t23)
}
/// `Matrix3.getNormalMatrix(m)`: `setFromMatrix4(m).invert().transpose()`;
/// `invert` of a singular matrix gives all zeros, as in three.js.
fn normal_matrix(m: &M4) -> [f64; 9] {
    let te = [m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]];
    let (n11, n21, n31) = (te[0], te[1], te[2]);
    let (n12, n22, n32) = (te[3], te[4], te[5]);
    let (n13, n23, n33) = (te[6], te[7], te[8]);
    let t11 = n33 * n22 - n32 * n23;
    let t12 = n32 * n13 - n33 * n12;
    let t13 = n23 * n12 - n22 * n13;
    let det = n11 * t11 + n21 * t12 + n31 * t13;
    if det == 0.0 {
        return [0.0; 9];
    }
    let d = 1.0 / det;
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
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    v.map(|x| x / l)
}

fn read3(a: &AttributeData, i: usize) -> Result<[f64; 3], AttributeError> {
    Ok([
        a.get_component(i, 0)?,
        a.get_component(i, 1)?,
        a.get_component(i, 2)?,
    ])
}
fn write3(a: &mut AttributeData, i: usize, v: [f64; 3]) -> Result<(), AttributeError> {
    for (c, x) in v.into_iter().enumerate() {
        a.set_component(i, c, x)?;
    }
    Ok(())
}
/// `BufferAttribute.applyMatrix4(m)`.
fn apply_matrix4(a: &mut AttributeData, e: &M4) -> Result<(), AttributeError> {
    if a.item_size() < 3 {
        return Err(AttributeError::InvalidLayout);
    }
    for i in 0..a.count() {
        let [x, y, z] = read3(a, i)?;
        let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
        write3(
            a,
            i,
            [
                (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
                (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
                (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
            ],
        )?;
    }
    Ok(())
}
/// `BufferAttribute.applyNormalMatrix(m)` (`applyMatrix3` then normalize).
fn apply_normal_matrix(a: &mut AttributeData, e: &[f64; 9]) -> Result<(), AttributeError> {
    if a.item_size() < 3 {
        return Err(AttributeError::InvalidLayout);
    }
    for i in 0..a.count() {
        let [x, y, z] = read3(a, i)?;
        let v = [
            e[0] * x + e[3] * y + e[6] * z,
            e[1] * x + e[4] * y + e[7] * z,
            e[2] * x + e[5] * y + e[8] * z,
        ];
        write3(a, i, normalize(v))?;
    }
    Ok(())
}
/// `BufferAttribute.transformDirection(m)`.
fn transform_direction(a: &mut AttributeData, e: &M4) -> Result<(), AttributeError> {
    if a.item_size() < 3 {
        return Err(AttributeError::InvalidLayout);
    }
    for i in 0..a.count() {
        let [x, y, z] = read3(a, i)?;
        let v = [
            e[0] * x + e[4] * y + e[8] * z,
            e[1] * x + e[5] * y + e[9] * z,
            e[2] * x + e[6] * y + e[10] * z,
        ];
        write3(a, i, normalize(v))?;
    }
    Ok(())
}
/// `BufferGeometry.applyMatrix4(matrix)`.
fn geometry_apply_matrix4(g: &mut BufferGeometryData, m: &M4) -> Result<(), AttributeError> {
    if let Some(p) = g.attributes.get_mut("position") {
        apply_matrix4(p, m)?;
        p.mark_needs_update()?;
    }
    if let Some(n) = g.attributes.get_mut("normal") {
        apply_normal_matrix(n, &normal_matrix(m))?;
        n.mark_needs_update()?;
    }
    if let Some(t) = g.attributes.get_mut("tangent") {
        transform_direction(t, m)?;
        t.mark_needs_update()?;
    }
    Ok(())
}

/// Inner `permuteAttribute(attribute, elemSize)` over the flat array.
fn permute_attribute(
    attribute: Option<&mut AttributeData>,
    elem_size: usize,
) -> Result<(), LDrawUtilsError> {
    let Some(a) = attribute else { return Ok(()) };
    let size = a.item_size();
    let len = a.count() * size;
    let get = |a: &AttributeData, k: usize| a.get_component(k / size, k % size);
    let num_verts = len / 3;
    let mut offset = 0usize;
    for _ in 0..num_verts {
        if offset >= len {
            break; // every further read/write is out of range: no effect in JS
        }
        if offset + 6 > len {
            return Err(LDrawUtilsError::Malformed(
                "partial element in permuted attribute",
            ));
        }
        let first = [get(a, offset)?, get(a, offset + 1)?, get(a, offset + 2)?];
        let second = [
            get(a, offset + 3)?,
            get(a, offset + 4)?,
            get(a, offset + 5)?,
        ];
        for k in 0..3 {
            a.set_component((offset + k) / size, (offset + k) % size, second[k])?;
            a.set_component((offset + 3 + k) / size, (offset + 3 + k) % size, first[k])?;
        }
        offset += elem_size * 3;
    }
    Ok(())
}

/// Inner `extractGroup(geometry, group, elementSize, isConditionalLine)`.
fn extract_group(
    geometry: &BufferGeometryData,
    start: usize,
    count: usize,
    element_size: usize,
    is_conditional_line: bool,
) -> Result<BufferGeometryData, LDrawUtilsError> {
    let positions = geometry
        .get_attribute("position")
        .ok_or(LDrawUtilsError::Malformed("missing position"))?;
    let vertex_len = (positions.count() * positions.item_size()) / 3;
    let num_verts_group = count.min(vertex_len.saturating_sub(start));
    let end = start + num_verts_group;
    // `subarray(vertStart, vertEnd)` of item-size-3 attributes == items start..end.
    let ids: Vec<u32> = (start..end)
        .map(|i| u32::try_from(i).map_err(|_| LDrawUtilsError::Limit))
        .collect::<Result<_, _>>()?;
    let sub = |name: &'static str| -> Result<AttributeData, LDrawUtilsError> {
        let a = geometry
            .get_attribute(name)
            .ok_or(LDrawUtilsError::Malformed("missing attribute"))?;
        if a.item_size() != 3 {
            return Err(LDrawUtilsError::Malformed("attribute item size"));
        }
        Ok(geometry_utils::remap_attribute(a, &ids)?)
    };
    let mut new_geometry = BufferGeometryData::new();
    new_geometry.set_attribute("position", sub("position")?)?;
    if element_size == 3 {
        new_geometry.set_attribute("normal", sub("normal")?)?;
    }
    if is_conditional_line {
        new_geometry.set_attribute("control0", sub("control0")?)?;
        new_geometry.set_attribute("control1", sub("control1")?)?;
        new_geometry.set_attribute("direction", sub("direction")?)?;
    }
    Ok(new_geometry)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Mesh(usize),
    Edge(usize),
    ConditionalEdge(usize),
    Undefined,
}
fn key(slot: &LDrawMaterialSlot) -> Key {
    match slot {
        LDrawMaterialSlot::Mesh(i) => Key::Mesh(*i),
        LDrawMaterialSlot::Edge(i) => Key::Edge(*i),
        LDrawMaterialSlot::ConditionalEdge(i) => Key::ConditionalEdge(*i),
        LDrawMaterialSlot::Pending(_) => Key::Undefined,
    }
}

/// Insertion-ordered `{ [uuid]: { mat, arr } }` map.
#[derive(Default)]
struct Buckets {
    index: HashMap<Key, usize>,
    list: Vec<(LDrawMaterialSlot, Vec<BufferGeometryData>)>,
}
impl Buckets {
    /// Inner `addGeometry(mat, geometry, geometries)`.
    fn add(&mut self, mat: &LDrawMaterialSlot, geometry: BufferGeometryData) {
        let k = key(mat);
        if let Some(&i) = self.index.get(&k) {
            self.list[i].1.push(geometry);
        } else {
            self.index.insert(k, self.list.len());
            self.list.push((mat.clone(), vec![geometry]));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mesh,
    Lines,
    Conditional,
}

fn merge(arr: &[BufferGeometryData]) -> Result<BufferGeometryData, LDrawUtilsError> {
    if arr.len() <= MERGE_CHUNK {
        let refs: Vec<&BufferGeometryData> = arr.iter().collect();
        return Ok(geometry_utils::merge_geometries(&refs, false)?);
    }
    let mut next = Vec::with_capacity(arr.len().div_ceil(MERGE_CHUNK));
    for chunk in arr.chunks(MERGE_CHUNK) {
        let refs: Vec<&BufferGeometryData> = chunk.iter().collect();
        next.push(geometry_utils::merge_geometries(&refs, false)?);
    }
    merge(&next)
}

impl LDrawUtils {
    /// `LDrawUtils.mergeObject(object)`: merges geometries in the given
    /// object by materials and returns a new group record (see module doc).
    #[doc(alias = "mergeObject")]
    pub fn merge_object(object: &LDrawGroup) -> Result<LDrawGroup, LDrawUtilsError> {
        let mut mesh_geometries = Buckets::default();
        let mut lines_geometries = Buckets::default();
        let mut cond_lines_geometries = Buckets::default();

        fn visit_primitive(
            p: &LDrawPrimitive,
            kind: Kind,
            world: &M4,
            buckets: &mut [&mut Buckets; 3],
        ) -> Result<(), LDrawUtilsError> {
            let elem_size = if kind == Kind::Mesh { 3 } else { 2 };
            let is_conditional = kind == Kind::Conditional;
            let mut geometry = p.geometry.clone();
            let matrix_is_inverted = determinant(world) < 0.0;
            if matrix_is_inverted {
                permute_attribute(geometry.attributes.get_mut("position"), elem_size)?;
                permute_attribute(geometry.attributes.get_mut("normal"), elem_size)?;
            }
            geometry_apply_matrix4(&mut geometry, world)?;
            if is_conditional {
                let missing = LDrawUtilsError::Malformed("conditional line attribute missing");
                apply_matrix4(
                    geometry
                        .attributes
                        .get_mut("control0")
                        .ok_or(missing.clone())?,
                    world,
                )?;
                apply_matrix4(
                    geometry
                        .attributes
                        .get_mut("control1")
                        .ok_or(missing.clone())?,
                    world,
                )?;
                apply_normal_matrix(
                    geometry.attributes.get_mut("direction").ok_or(missing)?,
                    &normal_matrix(world),
                )?;
            }
            let target = match kind {
                Kind::Mesh => 0,
                Kind::Conditional => 2,
                Kind::Lines => 1,
            };
            if p.materials.len() != 1 {
                for group in &geometry.groups {
                    let mat =
                        p.materials
                            .get(group.material_index)
                            .ok_or(LDrawUtilsError::Malformed(
                                "group material index out of range",
                            ))?;
                    let new_geometry = extract_group(
                        &geometry,
                        group.start,
                        group.count,
                        elem_size,
                        is_conditional,
                    )?;
                    buckets[target].add(mat, new_geometry);
                }
            } else {
                let mat = p.materials[0].clone();
                buckets[target].add(&mat, geometry);
            }
            Ok(())
        }
        fn visit_group(
            g: &LDrawGroup,
            parent: &M4,
            depth: usize,
            buckets: &mut [&mut Buckets; 3],
        ) -> Result<(), LDrawUtilsError> {
            if depth > MAX_DEPTH {
                return Err(LDrawUtilsError::Limit);
            }
            let world = multiply(parent, &compose(g.position, g.quaternion, g.scale));
            for child in &g.children {
                match child {
                    LDrawObject::Group(c) => visit_group(c, &world, depth + 1, buckets)?,
                    LDrawObject::Mesh(p) => visit_primitive(p, Kind::Mesh, &world, buckets)?,
                    LDrawObject::LineSegments(p) => {
                        visit_primitive(p, Kind::Lines, &world, buckets)?
                    }
                    LDrawObject::ConditionalLineSegments(p) => {
                        visit_primitive(p, Kind::Conditional, &world, buckets)?
                    }
                }
            }
            Ok(())
        }
        let identity: M4 = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        {
            let mut buckets = [
                &mut mesh_geometries,
                &mut lines_geometries,
                &mut cond_lines_geometries,
            ];
            visit_group(object, &identity, 0, &mut buckets)?;
        }

        // Create object with merged geometries
        let mut merged_object = LDrawGroup {
            user_data: LDrawGroupUserData {
                building_step: Some(0),
                num_building_steps: Some(1),
                ..LDrawGroupUserData::default()
            },
            materials: object.materials.clone(),
            warnings: object.warnings.clone(),
            ..LDrawGroup::default()
        };
        for (mat, arr) in &mesh_geometries.list {
            merged_object
                .children
                .push(LDrawObject::Mesh(LDrawPrimitive {
                    geometry: merge(arr)?,
                    materials: vec![mat.clone()],
                }));
        }
        for (mat, arr) in &lines_geometries.list {
            merged_object
                .children
                .push(LDrawObject::LineSegments(LDrawPrimitive {
                    geometry: merge(arr)?,
                    materials: vec![mat.clone()],
                }));
        }
        for (mat, arr) in &cond_lines_geometries.list {
            merged_object
                .children
                .push(LDrawObject::ConditionalLineSegments(LDrawPrimitive {
                    geometry: merge(arr)?,
                    materials: vec![mat.clone()],
                }));
        }
        Ok(merged_object)
    }
}
