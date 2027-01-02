//! Port of r188 `examples/jsm/loaders/usd/USDComposer.js` (static scene
//! build). Skeleton binding and animation clips are not built; see the
//! parent module docs for the exact list.
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use super::value::{
    at, at_opt, LayerData, OrderedMap, Spec, UsdValue, SPEC_ATTRIBUTE, SPEC_PRIM, SPEC_RELATIONSHIP,
};
use super::xmath::{self, M4};
use super::{
    UsdAsset, UsdAssets, UsdCamera, UsdCameraProjection, UsdColorSpace, UsdError, UsdLight,
    UsdLightKind, UsdMaterial, UsdMaterialRef, UsdMesh, UsdNode, UsdNodeKind, UsdScene, UsdSkin,
    UsdTexture, UsdTextureSource, UsdWrapping,
};
use crate::{
    BufferAttribute, BufferGeometry, BufferGeometryData, CapsuleGeometry, ConeGeometry,
    CylinderGeometry, ShapeUtils, SphereGeometry, Vector2,
};

const MAX_HIERARCHY_DEPTH: usize = 512;
const MAX_REFERENCE_DEPTH: usize = 16;
const MAX_CONNECTION_DEPTH: usize = 256;
const MAX_SCALARS: usize = 1 << 28;
const MAX_FACE_VERTICES: f64 = (1u32 << 24) as f64;

type Attrs = OrderedMap<UsdValue>;

// UsdGeomCamera fallback values (OpenUSD schema).
const CAM_NEAR: f64 = 1.0;
const CAM_FAR: f64 = 1_000_000.0;
const CAM_H_APERTURE: f64 = 20.955;
const CAM_V_APERTURE: f64 = 15.2908;
const CAM_FOCAL_LENGTH: f64 = 50.0;

/// Shared output pools (the JS objects referenced by meshes).
#[derive(Default)]
struct Out {
    materials: Vec<UsdMaterial>,
    textures: Vec<UsdTexture>,
    skeleton_paths: Vec<String>,
}

/// `USDComposer` (r188).
#[derive(Clone, Copy, Debug, Default)]
pub struct USDComposer;

impl USDComposer {
    pub fn new() -> Self {
        Self
    }

    /// `compose(parsedData, assets, variantSelections, basePath)`.
    pub fn compose(
        &self,
        data: &LayerData,
        assets: &UsdAssets,
        variant_selections: &OrderedMap<UsdValue>,
        base_path: &str,
    ) -> Result<UsdScene, UsdError> {
        let mut out = Out::default();
        let mut c = Composer::new(
            data,
            assets,
            variant_selections.clone(),
            base_path,
            0,
            &mut out,
        );
        let root = c.compose()?;
        let fps = c.fps;
        let (skel_animation_paths, time_sampled) = c.animation_records();
        Ok(UsdScene {
            root,
            materials: out.materials,
            textures: out.textures,
            images: Default::default(),
            fps,
            skeleton_paths: out.skeleton_paths,
            skel_animation_paths,
            time_sampled_xform_attributes: time_sampled,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum TexGetter {
    Preview,
    OpenPbr,
}

#[derive(Clone, Copy)]
enum TexSlot {
    Map,
    Emissive,
    Normal,
    Roughness,
    Metalness,
    Ao,
    SpecularColor,
}

fn slot_mut(m: &mut UsdMaterial, s: TexSlot) -> &mut Option<usize> {
    match s {
        TexSlot::Map => &mut m.map,
        TexSlot::Emissive => &mut m.emissive_map,
        TexSlot::Normal => &mut m.normal_map,
        TexSlot::Roughness => &mut m.roughness_map,
        TexSlot::Metalness => &mut m.metalness_map,
        TexSlot::Ao => &mut m.ao_map,
        TexSlot::SpecularColor => &mut m.specular_color_map,
    }
}

type ValueCb = fn(&mut UsdMaterial, &UsdValue);

struct HoleMap {
    parent_to_holes: HashMap<u64, Vec<f64>>,
    hole_faces: HashSet<u64>,
}

/// SameValueZero key of a JS number for Map/Set lookups.
fn key(x: f64) -> u64 {
    if x == 0.0 {
        0
    } else if x.is_nan() {
        f64::NAN.to_bits()
    } else {
        x.to_bits()
    }
}

/// `Array.from({ length: n }, (_, i) => i)`.
fn identity(n: f64) -> Result<Vec<f64>, UsdError> {
    let n = if n.is_nan() || n <= 0.0 {
        0.0
    } else {
        n.trunc()
    };
    if n > MAX_SCALARS as f64 {
        return Err(UsdError::Limit);
    }
    Ok((0..n as usize).map(|i| i as f64).collect())
}

fn apply_pattern(indices: &[f64], pattern: &[f64]) -> Vec<f64> {
    pattern.iter().map(|&p| at(indices, p)).collect()
}

fn expand(data: &[f64], indices: &[f64], item: usize) -> Result<Vec<f64>, UsdError> {
    let n = indices
        .len()
        .checked_mul(item)
        .filter(|&n| n <= MAX_SCALARS)
        .ok_or(UsdError::Limit)?;
    let mut out = Vec::with_capacity(n);
    for &src in indices {
        for j in 0..item {
            out.push(at(data, src * item as f64 + j as f64));
        }
    }
    Ok(out)
}

fn f32_attr(data: &[f64], item: usize) -> Result<BufferAttribute<f32>, UsdError> {
    let whole = data.len() - data.len() % item;
    BufferAttribute::new(
        data[..whole].iter().map(|&x| x as f32).collect(),
        item,
        false,
    )
    .map_err(|_| UsdError::Limit)
}

fn set_attr(
    g: &mut BufferGeometryData,
    name: &str,
    data: &[f64],
    item: usize,
) -> Result<(), UsdError> {
    let a = f32_attr(data, item)?;
    g.set_attribute(name, a).map_err(|_| UsdError::Limit)?;
    Ok(())
}

/// `_computeVertexNormals(points, indices)` (Float32Array accumulation).
fn compute_vertex_normals(points: &[f64], indices: &[f64]) -> Result<Vec<f64>, UsdError> {
    let nv = points.len() as f64 / 3.0;
    let len = (nv * 3.0).trunc();
    if len > MAX_SCALARS as f64 {
        return Err(UsdError::Limit);
    }
    let mut normals = vec![0f32; len as usize];
    let add = |n: &mut Vec<f32>, i: f64, v: f64| {
        if i >= 0.0 && i.fract() == 0.0 && i < n.len() as f64 {
            let k = i as usize;
            n[k] = (f64::from(n[k]) + v) as f32;
        }
    };
    let mut i = 0;
    while i < indices.len() {
        let a = indices[i];
        let b = indices.get(i + 1).copied().unwrap_or(f64::NAN);
        let c = indices.get(i + 2).copied().unwrap_or(f64::NAN);
        let p = |v: f64, k: f64| at(points, v * 3.0 + k);
        let (ax, ay, az) = (p(a, 0.0), p(a, 1.0), p(a, 2.0));
        let (bx, by, bz) = (p(b, 0.0), p(b, 1.0), p(b, 2.0));
        let (cx, cy, cz) = (p(c, 0.0), p(c, 1.0), p(c, 2.0));
        let (e1x, e1y, e1z) = (bx - ax, by - ay, bz - az);
        let (e2x, e2y, e2z) = (cx - ax, cy - ay, cz - az);
        let nx = e1y * e2z - e1z * e2y;
        let ny = e1z * e2x - e1x * e2z;
        let nz = e1x * e2y - e1y * e2x;
        for v in [a, b, c] {
            add(&mut normals, v * 3.0, nx);
            add(&mut normals, v * 3.0 + 1.0, ny);
            add(&mut normals, v * 3.0 + 2.0, nz);
        }
        i += 3;
    }
    let mut v = 0usize;
    while (v as f64) < nv {
        let k = v * 3;
        if k + 2 < normals.len() {
            let (x, y, z) = (
                f64::from(normals[k]),
                f64::from(normals[k + 1]),
                f64::from(normals[k + 2]),
            );
            let l = (x * x + y * y + z * z).sqrt();
            if l > 0.0 {
                normals[k] = (x / l) as f32;
                normals[k + 1] = (y / l) as f32;
                normals[k + 2] = (z / l) as f32;
            }
        }
        v += 1;
    }
    Ok(normals.into_iter().map(f64::from).collect())
}

type V3 = [f64; 3];

fn v_normalize(v: V3) -> V3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    // divideScalar( length || 1 )
    let d = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    [v[0] / d, v[1] / d, v[2] / d]
}

fn v_cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn v_dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn point(points: &[f64], idx: f64) -> V3 {
    [
        at(points, idx * 3.0),
        at(points, idx * 3.0 + 1.0),
        at(points, idx * 3.0 + 2.0),
    ]
}

/// Newell normal + tangent basis used by both n-gon triangulators.
fn projection_basis(outer: &[V3]) -> (V3, V3) {
    let mut n = [0.0; 3];
    for i in 0..outer.len() {
        let c = outer[i];
        let nx = outer[(i + 1) % outer.len()];
        n[0] += (c[1] - nx[1]) * (c[2] + nx[2]);
        n[1] += (c[2] - nx[2]) * (c[0] + nx[0]);
        n[2] += (c[0] - nx[0]) * (c[1] + nx[1]);
    }
    let n = v_normalize(n);
    let t = if n[1].abs() > 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let b = v_normalize(v_cross(n, t));
    let t = v_normalize(v_cross(b, n));
    (t, b)
}

fn project(p: V3, t: V3, b: V3) -> Vector2 {
    Vector2::new(v_dot(p, t) as f32, v_dot(p, b) as f32)
}

/// `_triangulateNGon`.
fn triangulate_ngon(face: &[f64], points: &[f64]) -> Vec<[f64; 3]> {
    let c3: Vec<V3> = face.iter().map(|&i| point(points, i)).collect();
    let (t, b) = projection_basis(&c3);
    let c2: Vec<Vector2> = c3.iter().map(|&p| project(p, t, b)).collect();
    let tris = ShapeUtils::triangulate_shape(&c2, &[]).unwrap_or_default();
    tris.into_iter()
        .map(|tri| tri.map(|k| face.get(k as usize).copied().unwrap_or(f64::NAN)))
        .collect()
}

/// `_triangulateNGonWithHoles`.
fn triangulate_ngon_with_holes(outer: &[f64], holes: &[Vec<f64>], points: &[f64]) -> Vec<[f64; 3]> {
    let o3: Vec<V3> = outer.iter().map(|&i| point(points, i)).collect();
    let (t, b) = projection_basis(&o3);
    let o2: Vec<Vector2> = o3.iter().map(|&p| project(p, t, b)).collect();
    let h2: Vec<Vec<Vector2>> = holes
        .iter()
        .map(|h| h.iter().map(|&i| project(point(points, i), t, b)).collect())
        .collect();
    let mut all: Vec<f64> = outer.to_vec();
    for h in holes {
        all.extend_from_slice(h);
    }
    let tris = ShapeUtils::triangulate_shape(&o2, &h2).unwrap_or_default();
    tris.into_iter()
        .map(|tri| tri.map(|k| all.get(k as usize).copied().unwrap_or(f64::NAN)))
        .collect()
}

fn build_hole_map(holes: Option<&UsdValue>) -> HoleMap {
    let mut m = HoleMap {
        parent_to_holes: HashMap::new(),
        hole_faces: HashSet::new(),
    };
    let Some(v) = holes
        .filter(|v| v.truthy() && v.has_length())
        .and_then(UsdValue::to_num_vec)
    else {
        return m;
    };
    let mut i = 0;
    while i < v.len() {
        let hole = v[i];
        let parent = v.get(i + 1).copied().unwrap_or(f64::NAN);
        m.hole_faces.insert(key(hole));
        m.parent_to_holes.entry(key(parent)).or_default().push(hole);
        i += 2;
    }
    m
}

/// `_triangulateIndicesWithPattern` -> (indices, pattern).
fn triangulate_with_pattern(
    indices: Option<&[f64]>,
    counts: &[f64],
    points: &[f64],
    holes: &HoleMap,
) -> Result<(Vec<f64>, Vec<f64>), UsdError> {
    let idx = |o: f64| -> Result<f64, UsdError> {
        match indices {
            Some(v) => Ok(at(v, o)),
            None => Err(UsdError::Malformed("Mesh: faceVertexIndices is undefined")),
        }
    };
    let mut face_offsets = Vec::with_capacity(counts.len());
    let mut acc = 0.0;
    for &c in counts {
        face_offsets.push(acc);
        acc += c;
    }
    let mut tri = Vec::new();
    let mut pattern = Vec::new();
    let mut offset = 0.0f64;
    for (i, &count) in counts.iter().enumerate() {
        if tri.len() > MAX_SCALARS {
            return Err(UsdError::Limit);
        }
        if count > MAX_FACE_VERTICES {
            return Err(UsdError::Limit);
        }
        if holes.hole_faces.contains(&key(i as f64)) {
            offset += count;
            continue;
        }
        let face_holes = holes.parent_to_holes.get(&key(i as f64));
        if let Some(face_holes) = face_holes.filter(|h| !h.is_empty() && !points.is_empty()) {
            let mut v2fv: HashMap<u64, f64> = HashMap::new();
            let mut face = Vec::new();
            let mut j = 0.0;
            while j < count {
                let v = idx(offset + j)?;
                face.push(v);
                v2fv.insert(key(v), offset + j);
                j += 1.0;
            }
            let mut contours = Vec::new();
            for &hf in face_holes {
                let hole_offset = at_opt(&face_offsets, hf).unwrap_or(f64::NAN);
                let hole_count = at_opt(counts, hf);
                let mut hidx = Vec::new();
                if let Some(hc) = hole_count {
                    if hc > MAX_FACE_VERTICES {
                        return Err(UsdError::Limit);
                    }
                    let mut j = 0.0;
                    while j < hc {
                        let v = idx(hole_offset + j)?;
                        hidx.push(v);
                        v2fv.insert(key(v), hole_offset + j);
                        j += 1.0;
                    }
                }
                contours.push(hidx);
            }
            for t in triangulate_ngon_with_holes(&face, &contours, points) {
                tri.extend_from_slice(&t);
                for k in t {
                    pattern.push(v2fv.get(&key(k)).copied().unwrap_or(f64::NAN));
                }
            }
        } else if count == 3.0 {
            tri.extend([idx(offset)?, idx(offset + 1.0)?, idx(offset + 2.0)?]);
            pattern.extend([offset, offset + 1.0, offset + 2.0]);
        } else if count == 4.0 {
            tri.extend([
                idx(offset)?,
                idx(offset + 1.0)?,
                idx(offset + 2.0)?,
                idx(offset)?,
                idx(offset + 2.0)?,
                idx(offset + 3.0)?,
            ]);
            pattern.extend([
                offset,
                offset + 1.0,
                offset + 2.0,
                offset,
                offset + 2.0,
                offset + 3.0,
            ]);
        } else if count > 4.0 {
            if !points.is_empty() {
                let mut face = Vec::new();
                let mut j = 0.0;
                while j < count {
                    face.push(idx(offset + j)?);
                    j += 1.0;
                }
                for t in triangulate_ngon(&face, points) {
                    tri.extend_from_slice(&t);
                    for k in t {
                        // faceIndices.indexOf (strict equality, NaN never found).
                        let p = face.iter().position(|&f| f == k).map_or(-1.0, |p| p as f64);
                        pattern.push(offset + p);
                    }
                }
            } else {
                let mut j = 1.0;
                while j < count - 1.0 {
                    tri.extend([idx(offset)?, idx(offset + j)?, idx(offset + j + 1.0)?]);
                    pattern.extend([offset, offset + j, offset + j + 1.0]);
                    j += 1.0;
                }
            }
        }
        offset += count;
    }
    Ok((tri, pattern))
}

/// `_findUVPrimvar(fields)`.
fn find_uv_primvar(attrs: &Attrs) -> (Option<UsdValue>, Option<UsdValue>) {
    for (k, _) in attrs.iter() {
        if !k.starts_with("primvars:") {
            continue;
        }
        if k.ends_with(":typeName") || k.ends_with(":elementSize") || k.ends_with(":indices") {
            continue;
        }
        if k.contains("skel:") {
            continue;
        }
        let tn = attrs.get(&format!("{k}:typeName"));
        if let Some(UsdValue::String(t)) = tn {
            if t.contains("texCoord") {
                return (
                    attrs.get(k).cloned(),
                    attrs.get(&format!("{k}:indices")).cloned(),
                );
            }
        }
    }
    let uvs = truthy(attrs, "primvars:st")
        .or_else(|| truthy(attrs, "primvars:UVMap"))
        .cloned();
    (uvs, attrs.get("primvars:st:indices").cloned())
}

fn get<'x>(attrs: &'x Attrs, k: &str) -> Option<&'x UsdValue> {
    attrs.get(k).filter(|v| !v.is_undefined())
}

fn truthy<'x>(attrs: &'x Attrs, k: &str) -> Option<&'x UsdValue> {
    attrs.get(k).filter(|v| v.truthy())
}

/// Truthy array-like value as numbers.
fn nums(v: Option<&UsdValue>) -> Option<Vec<f64>> {
    v.filter(|v| v.truthy()).and_then(UsdValue::to_num_vec)
}

fn has_len(v: Option<&UsdValue>) -> bool {
    v.is_some_and(|v| v.truthy() && v.has_length())
}

fn parse_number(v: Option<&UsdValue>, fallback: f64) -> f64 {
    let n = v.map_or(f64::NAN, UsdValue::to_number);
    if n.is_finite() {
        n
    } else {
        fallback
    }
}

fn color3(v: &UsdValue) -> [f64; 3] {
    [v.num_at(0), v.num_at(1), v.num_at(2)]
}

/// `_colorTemperature(kelvin)` (Tanner Helland).
fn color_temperature(kelvin: f64) -> [f64; 3] {
    let temp = kelvin / 100.0;
    let (r, g);
    if temp <= 66.0 {
        r = 1.0;
        g = 0.390_081_578_769_019_6 * temp.ln() - 0.631_841_443_788_627_4;
    } else {
        r = 1.292_936_186_062_745 * (temp - 60.0).powf(-0.133_204_759_2);
        g = 1.129_890_860_895_294 * (temp - 60.0).powf(-0.075_514_849_2);
    }
    let b = if temp >= 66.0 {
        1.0
    } else if temp <= 19.0 {
        0.0
    } else {
        0.543_206_789_110_196 * (temp - 10.0).ln() - 1.196_254_089_14
    };
    // Math.min( Math.max( x, 0 ), 1 ) keeps NaN.
    let c = |x: f64| if x.is_nan() { x } else { x.clamp(0.0, 1.0) };
    [c(r), c(g), c(b)]
}

/// LoaderUtils.resolveURL(url, path).
fn resolve_url(url: &str, path: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let lower_path = path.to_ascii_lowercase();
    let mut path = path.to_owned();
    if (lower_path.starts_with("http://") || lower_path.starts_with("https://"))
        && url.starts_with('/')
    {
        let scheme_end = lower_path.find("://").map_or(0, |i| i + 3);
        let host_end = path[scheme_end..]
            .find('/')
            .map_or(path.len(), |i| scheme_end + i);
        path.truncate(host_end);
    }
    let lu = url.to_ascii_lowercase();
    if lu.starts_with("//") || lu.starts_with("http://") || lu.starts_with("https://") {
        return url.to_owned();
    }
    if lu.starts_with("data:") && url[5..].contains(',') && !url.contains(['\n', '\r']) {
        return url.to_owned();
    }
    if lu.starts_with("blob:") && !url.contains(['\n', '\r']) {
        return url.to_owned();
    }
    path + url
}

/// `VARIANT_PATH_REGEX = /^(.+?)\/\{(\w+)=(\w+)\}\/(.+)$/` -> (base, relative).
fn match_variant_path(path: &str) -> Option<(&str, &str)> {
    if path.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let b = path.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 1;
    while i + 1 < b.len() {
        if b[i] == b'/' && b[i + 1] == b'{' {
            let mut j = i + 2;
            let s1 = j;
            while j < b.len() && word(b[j]) {
                j += 1;
            }
            if j > s1 && j < b.len() && b[j] == b'=' {
                j += 1;
                let s2 = j;
                while j < b.len() && word(b[j]) {
                    j += 1;
                }
                if j > s2
                    && b.get(j) == Some(&b'}')
                    && b.get(j + 1) == Some(&b'/')
                    && j + 2 < b.len()
                {
                    return Some((&path[..i], &path[j + 2..]));
                }
            }
        }
        i += 1;
    }
    None
}

/// `/@([^@]+)@(?:<([^>]+)>)?/g` matches: (whole, file, prim).
fn find_refs(s: &str) -> Vec<(String, String, Option<String>)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'@' {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i + 1;
        while j < b.len() && b[j] != b'@' {
            j += 1;
        }
        if j == i + 1 || j >= b.len() {
            i += 1;
            continue;
        }
        let file = s[i + 1..j].to_owned();
        let mut end = j + 1;
        let mut prim = None;
        if b.get(end) == Some(&b'<') {
            let mut k = end + 1;
            while k < b.len() && b[k] != b'>' {
                k += 1;
            }
            if k > end + 1 && k < b.len() {
                prim = Some(s[end + 1..k].to_owned());
                end = k + 1;
            }
        }
        out.push((s[start..end].to_owned(), file, prim));
        i = end;
    }
    out
}

fn is_rotate_triple(op: &str) -> bool {
    matches!(
        op,
        "xformOp:rotateXYZ"
            | "xformOp:rotateXZY"
            | "xformOp:rotateYXZ"
            | "xformOp:rotateYZX"
            | "xformOp:rotateZXY"
            | "xformOp:rotateZYX"
    )
}

fn has_non_identity_transform(o: &UsdNode) -> bool {
    o.position.iter().any(|&v| v != 0.0)
        || o.rotation.iter().any(|&v| v != 0.0)
        || o.scale.iter().any(|&v| v != 1.0)
}

/// `_findSingleMesh(group)` (removes the mesh it returns).
fn find_single_mesh(group: &mut UsdNode) -> Option<UsdNode> {
    if let Some(i) = group.children.iter().position(UsdNode::is_mesh) {
        return Some(group.children.remove(i));
    }
    if group.children.len() == 1 {
        let child = &mut group.children[0];
        if child.children.len() == 1
            && child.children[0].is_mesh()
            && !has_non_identity_transform(child)
        {
            return Some(child.children.remove(0));
        }
    }
    None
}

fn primitive_geometry(
    g: Result<BufferGeometry, crate::GeometryError>,
    axis: &str,
) -> BufferGeometryData {
    let Ok(mut g) = g else {
        return BufferGeometryData::new();
    };
    // USD defaults axis to "Z", three.js uses Y.
    let rotated = match axis {
        "X" => g.rotate_z((-PI / 2.0) as f32).map(|_| ()),
        "Z" => g.rotate_x((PI / 2.0) as f32).map(|_| ()),
        _ => Ok(()),
    };
    if rotated.is_err() {
        return BufferGeometryData::new();
    }
    g.to_typed().unwrap_or_default()
}

struct Composer<'a, 'o> {
    specs: &'a OrderedMap<Spec>,
    assets: &'a UsdAssets,
    external_variants: OrderedMap<UsdValue>,
    base_path: String,
    depth: usize,
    base_depth: usize,
    out: &'o mut Out,
    fps: f64,
    children_by_path: HashMap<String, Vec<(String, String)>>,
    attributes_by_prim: HashMap<String, OrderedMap<()>>,
    materials_by_root: HashMap<String, Vec<String>>,
    shaders_by_material: HashMap<String, Vec<String>>,
    subsets_by_mesh: HashMap<String, Vec<String>>,
    texture_cache: HashMap<String, usize>,
}

impl<'a, 'o> Composer<'a, 'o> {
    fn new(
        data: &'a LayerData,
        assets: &'a UsdAssets,
        external_variants: OrderedMap<UsdValue>,
        base_path: &str,
        depth: usize,
        out: &'o mut Out,
    ) -> Self {
        Self {
            specs: &data.specs_by_path,
            assets,
            external_variants,
            base_path: base_path.to_owned(),
            depth,
            base_depth: 0,
            out,
            fps: 24.0,
            children_by_path: HashMap::new(),
            attributes_by_prim: HashMap::new(),
            materials_by_root: HashMap::new(),
            shaders_by_material: HashMap::new(),
            subsets_by_mesh: HashMap::new(),
            texture_cache: HashMap::new(),
        }
    }

    fn spec(&self, path: &str) -> Option<&'a Spec> {
        self.specs.get(path)
    }

    fn compose(&mut self) -> Result<UsdNode, UsdError> {
        if self.depth > MAX_REFERENCE_DEPTH {
            return Err(UsdError::Limit);
        }
        self.build_indexes();
        let root_fields = self.spec("/").map(|s| &s.fields);
        let rf = |k: &str| {
            root_fields
                .and_then(|f| f.get(k))
                .filter(|v| !v.is_undefined())
        };
        self.fps = rf("timeCodesPerSecond")
            .filter(|v| v.truthy())
            .or_else(|| rf("framesPerSecond").filter(|v| v.truthy()))
            .map_or(24.0, UsdValue::to_number);

        let mut group = UsdNode::new("", UsdNodeKind::Group);
        self.build_hierarchy(&mut group, "/", self.base_depth)?;

        if let Some(mpu) = rf("metersPerUnit") {
            if !mpu.strict_eq_num(1.0) {
                let s = mpu.to_number();
                group.scale = [s, s, s];
            }
        }
        if rf("upAxis").and_then(UsdValue::as_str) == Some("Z") {
            let r = [-PI / 2.0, group.rotation[1], group.rotation[2]];
            group.set_rotation(r);
        }
        Ok(group)
    }

    fn animation_records(&self) -> (Vec<String>, Vec<String>) {
        let mut clips = Vec::new();
        let mut xf = Vec::new();
        for (path, spec) in self.specs.iter() {
            if spec.spec_type != SPEC_PRIM {
                continue;
            }
            let tn = spec.fields.get("typeName").and_then(UsdValue::as_str);
            if tn == Some("SkelAnimation") {
                clips.push(path.to_owned());
            }
            if !matches!(tn, Some("Xform" | "Scope" | "Mesh")) {
                continue;
            }
            for op in [
                "xformOp:orient",
                "xformOp:rotateXYZ",
                "xformOp:translate",
                "xformOp:scale",
            ] {
                let p = format!("{path}.{op}");
                if self
                    .spec(&p)
                    .and_then(|s| s.fields.get("timeSamples"))
                    .is_some_and(UsdValue::truthy)
                {
                    xf.push(p);
                }
            }
            if let Some(attrs) = self.attributes_by_prim.get(path) {
                for prop in attrs.keys() {
                    if !prop.starts_with("xformOp:transform") {
                        continue;
                    }
                    let p = format!("{path}.{prop}");
                    if self
                        .spec(&p)
                        .and_then(|s| s.fields.get("timeSamples"))
                        .is_some_and(UsdValue::truthy)
                    {
                        xf.push(p);
                    }
                }
            }
        }
        (clips, xf)
    }

    // ------------------------------------------------------------------
    // Transforms
    // ------------------------------------------------------------------

    fn apply_transform(
        &self,
        obj: &mut UsdNode,
        fields: &Attrs,
        attrs: &Attrs,
    ) -> Result<(), UsdError> {
        let data = |k: &str| -> Option<&UsdValue> {
            match attrs.get(k) {
                Some(v) => Some(v),
                None => fields.get(k),
            }
            .filter(|v| !v.is_undefined())
        };
        let order = data("xformOpOrder");
        if let Some(order) = order.filter(|v| v.truthy() && v.has_length()) {
            let mut matrix: M4 = xmath::IDENTITY;
            let mut scale_values: Option<[f64; 3]> = None;
            let n = order.length().unwrap_or(0);
            for i in 0..n {
                let op = match order.index(i) {
                    UsdValue::String(s) => s,
                    _ => return Err(UsdError::Malformed("xformOpOrder entry is not a string")),
                };
                let inverse = op.starts_with("!invert!");
                let name = if inverse { &op[8..] } else { op.as_str() };
                let mut temp: Option<M4> = None;
                if name == "xformOp:transform" {
                    if let Some(m) =
                        data("xformOp:transform").filter(|m| m.truthy() && m.length() == Some(16))
                    {
                        let e = |i: usize| m.num_at(i);
                        temp = Some(xmath::set([
                            e(0),
                            e(4),
                            e(8),
                            e(12),
                            e(1),
                            e(5),
                            e(9),
                            e(13),
                            e(2),
                            e(6),
                            e(10),
                            e(14),
                            e(3),
                            e(7),
                            e(11),
                            e(15),
                        ]));
                    }
                } else if name == "xformOp:translate" || name == "xformOp:translate:pivot" {
                    if let Some(t) = data(name).filter(|t| t.truthy()) {
                        temp = Some(xmath::translation(t.num_at(0), t.num_at(1), t.num_at(2)));
                    }
                } else if name == "xformOp:scale" {
                    if let Some(s) = data("xformOp:scale").filter(|s| s.truthy()) {
                        let v = if s.is_js_array() {
                            [s.num_at(0), s.num_at(1), s.num_at(2)]
                        } else {
                            let x = s.to_number();
                            [x, x, x]
                        };
                        temp = Some(xmath::scale(v[0], v[1], v[2]));
                        scale_values = Some(v);
                    }
                } else if is_rotate_triple(name) {
                    if let Some(r) = data(name).filter(|r| r.truthy()) {
                        let order: String = name[name.len() - 3..].chars().rev().collect();
                        temp = Some(xmath::rotation_euler(
                            r.num_at(0) * PI / 180.0,
                            r.num_at(1) * PI / 180.0,
                            r.num_at(2) * PI / 180.0,
                            &order,
                        ));
                    }
                } else if name == "xformOp:rotateX"
                    || name == "xformOp:rotateY"
                    || name == "xformOp:rotateZ"
                {
                    if let Some(r) = data(name) {
                        let a = r.to_number() * PI / 180.0;
                        temp = Some(match name {
                            "xformOp:rotateX" => xmath::rotation_x(a),
                            "xformOp:rotateY" => xmath::rotation_y(a),
                            _ => xmath::rotation_z(a),
                        });
                    }
                } else if name == "xformOp:orient" {
                    if let Some(q) =
                        data("xformOp:orient").filter(|q| q.truthy() && q.length() == Some(4))
                    {
                        temp = Some(xmath::rotation_quaternion([
                            q.num_at(0),
                            q.num_at(1),
                            q.num_at(2),
                            q.num_at(3),
                        ]));
                    }
                }
                if let Some(mut t) = temp {
                    if inverse {
                        t = xmath::invert(&t);
                    }
                    matrix = xmath::multiply(&matrix, &t);
                }
            }
            let (p, q, s) = xmath::decompose(&matrix);
            obj.position = p;
            obj.set_quaternion(q);
            obj.scale = s;
            if let Some(sv) = scale_values {
                let neg = sv.iter().filter(|&&v| v < 0.0).count();
                if neg == 3 {
                    obj.scale = sv;
                    let q = obj.quaternion;
                    obj.set_quaternion([q[0], -q[1], q[2], -q[3]]);
                }
            }
            return Ok(());
        }

        if let Some(t) = data("xformOp:translate").filter(|v| v.truthy()) {
            obj.position = [t.num_at(0), t.num_at(1), t.num_at(2)];
        }
        if let Some(p) = data("xformOp:translate:pivot").filter(|v| v.truthy()) {
            obj.pivot = Some([p.num_at(0), p.num_at(1), p.num_at(2)]);
        }
        if let Some(s) = data("xformOp:scale").filter(|v| v.truthy()) {
            obj.scale = if s.is_js_array() {
                [s.num_at(0), s.num_at(1), s.num_at(2)]
            } else {
                let x = s.to_number();
                [x, x, x]
            };
        }
        if let Some(r) = data("xformOp:rotateXYZ").filter(|v| v.truthy()) {
            obj.set_rotation([
                r.num_at(0) * PI / 180.0,
                r.num_at(1) * PI / 180.0,
                r.num_at(2) * PI / 180.0,
            ]);
        }
        if let Some(q) = data("xformOp:orient").filter(|v| v.truthy()) {
            if q.length() == Some(4) {
                obj.set_quaternion([q.num_at(0), q.num_at(1), q.num_at(2), q.num_at(3)]);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Indexes
    // ------------------------------------------------------------------

    fn build_indexes(&mut self) {
        let specs = self.specs;
        for (path, spec) in specs.iter() {
            if spec.spec_type == SPEC_PRIM {
                let last_slash = path.rfind('/');
                match last_slash {
                    Some(ls) if ls > 0 => {
                        self.children_by_path
                            .entry(path[..ls].to_owned())
                            .or_default()
                            .push((path[ls + 1..].to_owned(), path.to_owned()));
                    }
                    Some(0) if path.len() > 1 => {
                        self.children_by_path
                            .entry("/".to_owned())
                            .or_default()
                            .push((path[1..].to_owned(), path.to_owned()));
                    }
                    _ => {}
                }
                let type_name = spec.fields.get("typeName").and_then(UsdValue::as_str);
                if type_name == Some("Material") {
                    let parts: Vec<&str> = path.split('/').collect();
                    let root = if parts.len() > 1 {
                        format!("/{}", parts[1])
                    } else {
                        "/".to_owned()
                    };
                    self.materials_by_root
                        .entry(root)
                        .or_default()
                        .push(path.to_owned());
                }
                if let Some(ls) = last_slash.filter(|&ls| ls > 0) {
                    if type_name == Some("Shader") {
                        let mut ancestor = &path[..ls];
                        while !ancestor.is_empty() {
                            let is_material = specs.get(ancestor).is_some_and(|s| {
                                s.spec_type == SPEC_PRIM
                                    && s.fields.get("typeName").and_then(UsdValue::as_str)
                                        == Some("Material")
                            });
                            if is_material {
                                self.shaders_by_material
                                    .entry(ancestor.to_owned())
                                    .or_default()
                                    .push(path.to_owned());
                                break;
                            }
                            match ancestor.rfind('/') {
                                Some(s) if s > 0 => ancestor = &ancestor[..s],
                                _ => break,
                            }
                        }
                    }
                    if type_name == Some("GeomSubset") {
                        self.subsets_by_mesh
                            .entry(path[..ls].to_owned())
                            .or_default()
                            .push(path.to_owned());
                    }
                }
            } else if spec.spec_type == SPEC_ATTRIBUTE || spec.spec_type == SPEC_RELATIONSHIP {
                if let Some(dot) = path.rfind('.').filter(|&d| d > 0) {
                    self.attributes_by_prim
                        .entry(path[..dot].to_owned())
                        .or_default()
                        .insert(&path[dot + 1..], ());
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Hierarchy
    // ------------------------------------------------------------------

    /// `_buildHierarchy(parent, parentPath)`. The per-prim work lives in
    /// `build_prim`, which returns before the recursive call so that each
    /// nesting level costs only this small frame.
    fn build_hierarchy(
        &mut self,
        parent: &mut UsdNode,
        parent_path: &str,
        depth: usize,
    ) -> Result<(), UsdError> {
        if depth > MAX_HIERARCHY_DEPTH {
            return Err(UsdError::Limit);
        }
        let entries = self.child_entries(parent_path);
        for (name, path) in entries {
            match self.build_prim(&name, &path, depth)? {
                Built::Skip => {}
                Built::IntoParent => self.build_hierarchy(parent, &path, depth + 1)?,
                Built::Node(mut obj) => {
                    self.build_hierarchy(&mut obj, &path, depth + 1)?;
                    parent.children.push(obj);
                }
            }
        }
        Ok(())
    }

    /// Direct children, then children of the selected variants (deduped).
    #[inline(never)]
    fn child_entries(&self, parent_path: &str) -> Vec<(String, String)> {
        let mut entries: Vec<(String, String)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        if let Some(direct) = self.children_by_path.get(parent_path) {
            for c in direct {
                if seen.insert(c.1.clone()) {
                    entries.push(c.clone());
                }
            }
        }
        for vp in self.variant_paths(parent_path) {
            if let Some(vc) = self.children_by_path.get(&vp) {
                for c in vc {
                    if seen.insert(c.1.clone()) {
                        entries.push(c.clone());
                    }
                }
            }
        }
        entries
    }

    /// Body of the `_buildHierarchy` loop for one child prim.
    #[inline(never)]
    fn build_prim(&mut self, name: &str, path: &str, depth: usize) -> Result<Built, UsdError> {
        let Some(spec) = self.spec(path).filter(|s| s.spec_type == SPEC_PRIM) else {
            return Ok(Built::Skip);
        };
        let type_name = spec
            .fields
            .get("typeName")
            .and_then(UsdValue::as_str)
            .unwrap_or("");
        let type_truthy = spec.fields.get("typeName").is_some_and(UsdValue::truthy);

        let refs = self.references(spec);
        if !refs.is_empty() {
            let local = self.local_variant_selections(&spec.fields);
            let mut groups = Vec::new();
            for r in &refs {
                if let Some(g) = self.resolve_reference(r, &local, depth)? {
                    groups.push(g);
                }
            }
            if !groups.is_empty() {
                let attrs = self.get_attributes(path);
                if groups.len() == 1 {
                    // `_findSingleMesh` removes the mesh from the group even
                    // when the prim type then rejects it (as in the JS).
                    if let Some(mut mesh) = find_single_mesh(&mut groups[0]) {
                        if type_name == "Xform" || !type_truthy {
                            mesh.name = name.to_owned();
                            self.apply_transform(&mut mesh, &spec.fields, &attrs)?;
                            self.apply_material_binding(&mut mesh, path)?;
                            return Ok(Built::Node(mesh));
                        }
                    }
                }
                let mut obj = UsdNode::new(name, UsdNodeKind::Object3D);
                self.apply_transform(&mut obj, &spec.fields, &attrs)?;
                for g in groups {
                    obj.children.extend(g.children);
                }
                return Ok(Built::Node(obj));
            }
        }

        let node = match type_name {
            "SkelRoot" => {
                let mut obj = UsdNode::new(name, UsdNodeKind::Object3D);
                obj.is_skel_root = true;
                let attrs = self.get_attributes(path);
                self.apply_transform(&mut obj, &spec.fields, &attrs)?;
                obj
            }
            "Skeleton" => {
                let attrs = self.get_attributes(path);
                if has_len(attrs.get("joints")) {
                    self.out.skeleton_paths.push(path.to_owned());
                }
                return Ok(Built::IntoParent);
            }
            "SkelAnimation" | "Material" | "Shader" | "GeomSubset" => return Ok(Built::Skip),
            "Mesh" => self.build_mesh(path, spec)?,
            "Camera" | "DistantLight" | "SphereLight" | "RectLight" | "DiskLight" => {
                let mut obj = if type_name == "Camera" {
                    self.build_camera(path)
                } else {
                    self.build_light(path, type_name)
                };
                obj.name = name.to_owned();
                let attrs = self.get_attributes(path);
                self.apply_transform(&mut obj, &spec.fields, &attrs)?;
                obj
            }
            "Cube" | "Sphere" | "Cylinder" | "Cone" | "Capsule" => {
                self.build_geom_primitive(path, spec, type_name)?
            }
            _ => {
                let mut obj = UsdNode::new(name, UsdNodeKind::Object3D);
                let attrs = self.get_attributes(path);
                self.apply_transform(&mut obj, &spec.fields, &attrs)?;
                obj
            }
        };
        Ok(Built::Node(node))
    }

    /// `_getVariantPaths(parentPath)`.
    fn variant_paths(&self, parent_path: &str) -> Vec<String> {
        let mut out = Vec::new();
        let Some(spec) = self.spec(parent_path) else {
            return out;
        };
        let Some(children) = spec
            .fields
            .get("variantSetChildren")
            .filter(|v| v.truthy() && v.has_length())
        else {
            return out;
        };
        let n = children.length().unwrap_or(0);
        for i in 0..n {
            let set = children.index(i).js_to_string();
            let mut selected: Option<String> = self
                .external_variants
                .get(&set)
                .filter(|v| v.truthy())
                .map(UsdValue::js_to_string);
            if selected.is_none() {
                selected = spec
                    .fields
                    .get("variantSelection")
                    .and_then(|vs| vs.prop(&set))
                    .filter(|v| v.truthy())
                    .map(UsdValue::js_to_string);
            }
            if selected.is_none() {
                let set_path = format!("{parent_path}/{{{set}=}}");
                if let Some(vc) = self
                    .spec(&set_path)
                    .and_then(|s| s.fields.get("variantChildren"))
                    .filter(|v| v.truthy())
                {
                    let first = vc.index(0);
                    if first.truthy() {
                        selected = Some(first.js_to_string());
                    }
                }
            }
            if let Some(sel) = selected {
                out.push(format!("{parent_path}/{{{set}={sel}}}"));
            }
        }
        out
    }

    fn resolve_file_path(&self, ref_path: &str) -> String {
        let clean = ref_path.strip_prefix("./").unwrap_or(ref_path);
        if self.base_path.is_empty() {
            return clean.to_owned();
        }
        let base = if self.base_path.ends_with('/') {
            self.base_path.clone()
        } else {
            format!("{}/", self.base_path)
        };
        resolve_url(clean, &base)
    }

    /// `_resolveReference(refValue, localVariants)` -> composed group.
    fn resolve_reference(
        &mut self,
        ref_value: &str,
        local: &OrderedMap<UsdValue>,
        depth: usize,
    ) -> Result<Option<UsdNode>, UsdError> {
        if ref_value.is_empty() {
            return Ok(None);
        }
        let Some((_, file, prim)) = find_refs(ref_value).into_iter().next() else {
            return Ok(None);
        };
        let resolved = self.resolve_file_path(&file);
        let mut merged = OrderedMap::new();
        for (k, v) in local.iter() {
            merged.insert(k, v.clone());
        }
        for (k, v) in self.external_variants.iter() {
            merged.insert(k, v.clone());
        }
        let assets = self.assets;
        let Some(UsdAsset::Layer(layer)) = assets.get(&resolved) else {
            return Ok(None);
        };
        let base = resolved
            .rfind('/')
            .map_or(String::new(), |i| resolved[..i].to_owned());
        let mut nested =
            Composer::new(layer, assets, merged, &base, self.depth + 1, &mut *self.out);
        // The nested build continues this hierarchy's depth budget.
        nested.base_depth = depth + 1;
        let mut group = nested.compose()?;
        if let Some(prim) = prim {
            let prim_name = prim.rsplit('/').next().unwrap_or("").to_owned();
            if let Some(i) = group.children.iter().position(|c| c.name == prim_name) {
                let target = group.children.remove(i);
                let mut wrapper = UsdNode::new("", UsdNodeKind::Group);
                wrapper.children.push(target);
                return Ok(Some(wrapper));
            }
        }
        Ok(Some(group))
    }

    fn local_variant_selections(&self, fields: &Attrs) -> OrderedMap<UsdValue> {
        let mut out = OrderedMap::new();
        if let Some(UsdValue::Dict(vs)) = fields.get("variantSelection") {
            for (k, v) in vs.iter() {
                out.insert(k, v.clone());
            }
        }
        out
    }

    /// `_getReferences(spec)`.
    fn references(&self, spec: &Spec) -> Vec<String> {
        let mut results = Vec::new();
        if let Some(refs) = spec
            .fields
            .get("references")
            .filter(|v| v.truthy() && v.has_length())
        {
            match refs.index(0) {
                UsdValue::String(s) => results.extend(find_refs(&s).into_iter().map(|m| m.0)),
                other => {
                    if let Some(p) = other.prop("assetPath").filter(|v| v.truthy()) {
                        results.push(format!("@{}@", p.js_to_string()));
                    }
                }
            }
        }
        if results.is_empty() {
            if let Some(payload) = spec.fields.get("payload").filter(|v| v.truthy()) {
                match payload {
                    UsdValue::String(s) => results.push(s.clone()),
                    other => {
                        if let Some(p) = other.prop("assetPath").filter(|v| v.truthy()) {
                            results.push(format!("@{}@", p.js_to_string()));
                        }
                    }
                }
            }
        }
        results
    }

    // ------------------------------------------------------------------
    // Attributes
    // ------------------------------------------------------------------

    /// `_resolveAttributeValue(path, visited)`.
    fn resolve_attribute_value(&self, path: &str, visited: &mut Vec<String>) -> Option<UsdValue> {
        if visited.len() > MAX_CONNECTION_DEPTH {
            return None;
        }
        let clean: String = path.chars().filter(|&c| c != '<' && c != '>').collect();
        if visited.contains(&clean) {
            return None;
        }
        let fields = &self.spec(&clean)?.fields;
        visited.push(clean);
        if let Some(conns) = fields.get("connectionPaths").filter(|v| v.truthy()) {
            let n = conns.length().unwrap_or(0);
            for i in 0..n {
                let cp = conns.index(i).js_to_string();
                if let Some(v) = self.resolve_attribute_value(&cp, visited) {
                    visited.pop();
                    return Some(v);
                }
            }
        }
        visited.pop();
        if let Some(d) = fields.get("default").filter(|v| !v.is_undefined()) {
            return Some(d.clone());
        }
        if let Some(UsdValue::TimeSamples { times, values }) = fields.get("timeSamples") {
            if !times.is_empty() {
                let i = times.iter().position(|t| t.strict_eq_num(0.0)).unwrap_or(0);
                return values.get(i).cloned().filter(|v| !v.is_undefined());
            }
        }
        None
    }

    fn get_attributes(&self, path: &str) -> Attrs {
        let mut attrs = Attrs::new();
        self.collect_attributes(path, &mut attrs);
        if let Some((base, relative)) = match_variant_path(path) {
            for vp in self.variant_paths(base) {
                if path.starts_with(&vp) {
                    continue;
                }
                self.collect_attributes(&format!("{vp}/{relative}"), &mut attrs);
            }
        } else {
            let parts: Vec<&str> = path.split('/').collect();
            for i in 1..parts.len().saturating_sub(1) {
                let ancestor = parts[..=i].join("/");
                let relative = parts[i + 1..].join("/");
                for vp in self.variant_paths(&ancestor) {
                    self.collect_attributes(&format!("{vp}/{relative}"), &mut attrs);
                }
            }
        }
        attrs
    }

    fn collect_attributes(&self, path: &str, attrs: &mut Attrs) {
        let Some(map) = self.attributes_by_prim.get(path) else {
            return;
        };
        for name in map.keys() {
            let full = format!("{path}.{name}");
            if let Some(v) = self.resolve_attribute_value(&full, &mut Vec::new()) {
                attrs.insert(name, v);
            }
            let Some(spec) = self.spec(&full) else {
                continue;
            };
            if let Some(es) = spec.fields.get("elementSize").filter(|v| !v.is_undefined()) {
                attrs.insert(format!("{name}:elementSize"), es.clone());
            }
            if name.starts_with("primvars:") {
                if let Some(tn) = spec.fields.get("typeName").filter(|v| !v.is_undefined()) {
                    attrs.insert(format!("{name}:typeName"), tn.clone());
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Prims
    // ------------------------------------------------------------------

    fn build_geom_primitive(
        &mut self,
        path: &str,
        spec: &Spec,
        type_name: &str,
    ) -> Result<UsdNode, UsdError> {
        let attrs = self.get_attributes(path);
        let name = path.rsplit('/').next().unwrap_or("").to_owned();
        let num = |k: &str, d: f64| truthy(&attrs, k).map_or(d, UsdValue::to_number) as f32;
        let g: Result<BufferGeometry, crate::GeometryError> = match type_name {
            "Cube" => {
                let s = num("size", 2.0);
                crate::BoxGeometry::try_new(s, s, s).map(Into::into)
            }
            "Sphere" => SphereGeometry::try_new(num("radius", 1.0), 32, 16).map(Into::into),
            "Cylinder" => {
                let (h, r) = (num("height", 2.0), num("radius", 1.0));
                CylinderGeometry::try_new(r, r, h, 32, 1, false).map(Into::into)
            }
            "Cone" => ConeGeometry::try_new(num("radius", 1.0), num("height", 2.0), 32, 1, false)
                .map(Into::into),
            _ => CapsuleGeometry::try_new(num("radius", 0.5), num("height", 1.0), 16, 32)
                .map(Into::into),
        };
        let axis = truthy(&attrs, "axis").map_or_else(|| "Z".to_owned(), UsdValue::js_to_string);
        let geometry = primitive_geometry(g, &axis);
        let mut material = self.build_material(path, &spec.fields)?;
        apply_display_primvars(std::slice::from_mut(&mut material), &attrs, true);
        let material = self.push_material(material);
        let mut mesh = UsdNode::new(
            name,
            UsdNodeKind::Mesh(UsdMesh {
                geometry,
                material: UsdMaterialRef::Single(material),
                skin: None,
            }),
        );
        self.apply_transform(&mut mesh, &spec.fields, &attrs)?;
        Ok(mesh)
    }

    fn push_material(&mut self, m: UsdMaterial) -> usize {
        self.out.materials.push(m);
        self.out.materials.len() - 1
    }

    fn build_mesh(&mut self, path: &str, spec: &Spec) -> Result<UsdNode, UsdError> {
        let attrs = self.get_attributes(path);
        let non_empty = |k: &str| {
            attrs
                .get(k)
                .is_some_and(|v| v.truthy() && v.length().is_some_and(|n| n > 0))
        };
        let has_skinning =
            non_empty("primvars:skel:jointIndices") && non_empty("primvars:skel:jointWeights");
        let subsets = self.geom_subsets(path);
        let (geometry, mut materials, multi) = if !subsets.is_empty() {
            let geometry = self.build_geometry_with_subsets(&attrs, &subsets)?;
            let mesh_material = self.material_path(path, &spec.fields);
            let mut mats = Vec::new();
            for s in &subsets {
                let mp = s.material_path.clone().or_else(|| mesh_material.clone());
                mats.push(self.build_material_for_path(mp.as_deref())?);
            }
            (geometry, mats, true)
        } else {
            let geometry = self.build_geometry(&attrs)?;
            (
                geometry,
                vec![self.build_material(path, &spec.fields)?],
                false,
            )
        };
        apply_display_primvars(&mut materials, &attrs, subsets.is_empty());
        if !geometry.has_attribute("normal") {
            for m in &mut materials {
                m.flat_shading = true;
            }
        }
        let skin = if has_skinning {
            let binding = self
                .spec(&format!("{path}.skel:skeleton"))
                .or_else(|| self.spec(&format!("{path}.rel skel:skeleton")));
            let mut skeleton_path = None;
            if let Some(b) = binding {
                if let Some(tp) = b
                    .fields
                    .get("targetPaths")
                    .filter(|v| v.truthy() && v.has_length())
                {
                    skeleton_path = Some(tp.index(0).js_to_string());
                } else if let Some(d) = b.fields.get("default").filter(|v| v.truthy()) {
                    skeleton_path = Some(d.js_to_string().replace(['<', '>'], ""));
                }
            }
            Some(UsdSkin {
                skeleton_path,
                local_joints: get(&attrs, "skel:joints").cloned(),
                geom_bind_transform: get(&attrs, "primvars:skel:geomBindTransform").cloned(),
            })
        } else {
            None
        };
        let ids: Vec<usize> = materials
            .into_iter()
            .map(|m| self.push_material(m))
            .collect();
        let material = if multi {
            UsdMaterialRef::Multi(ids)
        } else {
            UsdMaterialRef::Single(ids[0])
        };
        let mut mesh = UsdNode::new(
            path.rsplit('/').next().unwrap_or(""),
            UsdNodeKind::Mesh(UsdMesh {
                geometry,
                material,
                skin,
            }),
        );
        self.apply_transform(&mut mesh, &spec.fields, &attrs)?;
        Ok(mesh)
    }

    fn build_camera(&self, path: &str) -> UsdNode {
        let attrs = self.get_attributes(path);
        let projection = match attrs.get("projection") {
            Some(UsdValue::String(s)) => s.to_lowercase(),
            _ => "perspective".to_owned(),
        };
        let cr = truthy(&attrs, "clippingRange");
        let near = f64::EPSILON.max(parse_number(cr.map(|c| c.index(0)).as_ref(), CAM_NEAR));
        let far = (near + f64::EPSILON).max(parse_number(cr.map(|c| c.index(1)).as_ref(), CAM_FAR));
        let pn = |k: &str, d: f64| parse_number(attrs.get(k), d);
        let ha = pn("horizontalAperture", CAM_H_APERTURE);
        let va = pn("verticalAperture", CAM_V_APERTURE);
        let hao = pn("horizontalApertureOffset", 0.0);
        let vao = pn("verticalApertureOffset", 0.0);
        let focal = pn("focalLength", CAM_FOCAL_LENGTH);
        let focus = pn("focusDistance", 0.0);
        let f_stop = pn("fStop", 0.0);
        let (proj, vertical_aperture_offset) = if projection == "orthographic" {
            let (w, h, ox, oy) = (ha / 10.0, va / 10.0, hao / 10.0, vao / 10.0);
            (
                UsdCameraProjection::Orthographic {
                    left: ox - w * 0.5,
                    right: ox + w * 0.5,
                    top: oy + h * 0.5,
                    bottom: oy - h * 0.5,
                    near,
                    far,
                },
                None,
            )
        } else {
            let safe_va = f64::EPSILON.max(va);
            let safe_focal = f64::EPSILON.max(focal);
            let aspect = ha / safe_va;
            let film_gauge = ha.max(va);
            // PerspectiveCamera.setFocalLength(): fov from the film height.
            let film_height = film_gauge / aspect.max(1.0);
            let fov = 2.0 * (0.5 * film_height / safe_focal).atan() * 180.0 / PI;
            (
                UsdCameraProjection::Perspective {
                    fov,
                    aspect,
                    near,
                    far,
                    film_gauge,
                    film_offset: hao,
                    focus,
                },
                if vao != 0.0 { Some(vao) } else { None },
            )
        };
        UsdNode::new(
            "",
            UsdNodeKind::Camera(UsdCamera {
                projection: proj,
                f_stop,
                usd_projection: projection,
                vertical_aperture_offset,
            }),
        )
    }

    fn build_light(&self, path: &str, type_name: &str) -> UsdNode {
        let attrs = self.get_attributes(path);
        let pn = |k: &str, d: f64| parse_number(attrs.get(k), d);
        let intensity = pn("inputs:intensity", 1.0);
        let mut color = truthy(&attrs, "inputs:color").map_or([1.0; 3], color3);
        let enable_ct = matches!(
            attrs.get("inputs:enableColorTemperature"),
            Some(UsdValue::Bool(true))
        );
        if enable_ct {
            let t = color_temperature(pn("inputs:colorTemperature", 6500.0));
            color = [color[0] * t[0], color[1] * t[1], color[2] * t[2]];
        }
        let mut target = None;
        let kind = match type_name {
            "DistantLight" => {
                target = Some(());
                UsdLightKind::Directional
            }
            "SphereLight" => {
                let cone = pn("inputs:shaping:cone:angle", 0.0);
                if cone > 0.0 {
                    target = Some(());
                    UsdLightKind::Spot {
                        distance: 0.0,
                        angle: cone * PI / 180.0,
                        penumbra: pn("inputs:shaping:cone:softness", 0.0),
                        decay: 2.0,
                    }
                } else {
                    UsdLightKind::Point {
                        distance: 0.0,
                        decay: 2.0,
                    }
                }
            }
            "RectLight" => UsdLightKind::RectArea {
                width: pn("inputs:width", 1.0),
                height: pn("inputs:height", 1.0),
            },
            _ => {
                let side = pn("inputs:radius", 0.5) * 2.0;
                UsdLightKind::RectArea {
                    width: side,
                    height: side,
                }
            }
        };
        let mut node = UsdNode::new(
            "",
            UsdNodeKind::Light(UsdLight {
                kind,
                color,
                intensity,
            }),
        );
        if target.is_some() {
            let mut t = UsdNode::new("", UsdNodeKind::LightTarget);
            t.position = [0.0, 0.0, -1.0];
            node.children.push(t);
        }
        node
    }

    // ------------------------------------------------------------------
    // Subsets and bindings
    // ------------------------------------------------------------------

    fn geom_subsets(&self, mesh_path: &str) -> Vec<Subset> {
        let mut out = Vec::new();
        let Some(paths) = self.subsets_by_mesh.get(mesh_path) else {
            return out;
        };
        for p in paths {
            let attrs = self.get_attributes(p);
            let Some(indices) = nums(attrs.get("indices")).filter(|v| !v.is_empty()) else {
                continue;
            };
            out.push(Subset {
                indices,
                material_path: self.material_binding_target(p),
            });
        }
        out
    }

    fn binding_has_targets(spec: &Spec) -> bool {
        spec.fields
            .get("targetPaths")
            .is_some_and(|v| v.truthy() && v.has_length())
    }

    /// `_getMaterialBindingSpec(primPath)` -> spec path.
    fn material_binding_spec(&self, prim_path: &str) -> Option<String> {
        let direct = format!("{prim_path}.material:binding");
        let mut binding = self.spec(&direct).map(|_| direct);
        let parts: Vec<&str> = prim_path.split('/').collect();
        for i in 1..parts.len() {
            let ancestor = parts[..=i].join("/");
            let relative = parts[i + 1..].join("/");
            for vp in self.variant_paths(&ancestor) {
                let op = if relative.is_empty() {
                    format!("{vp}.material:binding")
                } else {
                    format!("{vp}/{relative}.material:binding")
                };
                if self.spec(&op).is_some_and(Self::binding_has_targets) {
                    binding = Some(op);
                }
            }
        }
        binding
    }

    /// `_getMaterialBindingTarget(primPath)`.
    fn material_binding_target(&self, prim_path: &str) -> Option<String> {
        let parts: Vec<&str> = prim_path.split('/').filter(|p| !p.is_empty()).collect();
        let mut resolved: Option<&Spec> = None;
        for i in 0..parts.len() {
            let ancestor = format!("/{}", parts[..=i].join("/"));
            let Some(bp) = self.material_binding_spec(&ancestor) else {
                continue;
            };
            let Some(b) = self.spec(&bp) else { continue };
            if !Self::binding_has_targets(b) {
                continue;
            }
            let stronger = resolved
                .and_then(|r| r.fields.get("bindMaterialAs"))
                .and_then(UsdValue::as_str)
                == Some("strongerThanDescendants");
            if resolved.is_none() || !stronger {
                resolved = Some(b);
            }
        }
        let first = resolved?.fields.get("targetPaths")?.index(0);
        if first.truthy() {
            Some(first.js_to_string())
        } else {
            None
        }
    }

    /// `_getMaterialPath(meshPath, fields)`.
    fn material_path(&self, mesh_path: &str, fields: &Attrs) -> Option<String> {
        let mut mp = fields
            .get("material:binding")
            .filter(|v| v.truthy())
            .and_then(|b| {
                let v = if b.is_js_array() {
                    b.index(0)
                } else {
                    b.clone()
                };
                if v.truthy() {
                    Some(v.js_to_string())
                } else {
                    None
                }
            });
        if mp.is_none() {
            mp = self.material_binding_target(mesh_path);
        }
        mp
    }

    fn build_material(&mut self, mesh_path: &str, fields: &Attrs) -> Result<UsdMaterial, UsdError> {
        let mut material = UsdMaterial::default();
        let mut mp = self.material_path(mesh_path, fields);
        if mp.is_none() {
            let prefix = format!("{mesh_path}/");
            let mut paths: Vec<UsdValue> = Vec::new();
            for (p, spec) in self.specs.iter() {
                if !p.starts_with(&prefix) || !p.ends_with(".material:binding") {
                    continue;
                }
                if let Some(tp) = spec
                    .fields
                    .get("targetPaths")
                    .filter(|v| v.truthy() && v.has_length())
                {
                    paths.push(tp.index(0));
                }
            }
            if !paths.is_empty() {
                let best = self.pick_best_material(&paths);
                if best.truthy() {
                    mp = Some(best.js_to_string());
                }
            }
        }
        if mp.is_none() {
            let parts: Vec<&str> = mesh_path.split('/').collect();
            let root = format!("/{}", parts.get(1).copied().unwrap_or("undefined"));
            if let Some(list) = self.materials_by_root.get(&root) {
                let looks = format!("{root}/Looks/");
                let mats = format!("{root}/Materials/");
                mp = list
                    .iter()
                    .find(|p| p.starts_with(&looks) || p.starts_with(&mats))
                    .cloned();
            }
        }
        if let Some(mp) = mp {
            self.apply_material(&mut material, &mp)?;
        }
        Ok(material)
    }

    fn build_material_for_path(
        &mut self,
        material_path: Option<&str>,
    ) -> Result<UsdMaterial, UsdError> {
        let mut m = UsdMaterial::default();
        if let Some(p) = material_path.filter(|p| !p.is_empty()) {
            self.apply_material(&mut m, p)?;
        }
        Ok(m)
    }

    /// `_applyMaterialBinding(mesh, primPath)`.
    fn apply_material_binding(
        &mut self,
        mesh: &mut UsdNode,
        prim_path: &str,
    ) -> Result<(), UsdError> {
        let Some(mp) = self.material_binding_target(prim_path) else {
            return Ok(());
        };
        let mp = mp.strip_prefix('<').unwrap_or(&mp);
        let mp = mp.strip_suffix('>').unwrap_or(mp).to_owned();
        let UsdNodeKind::Mesh(m) = &mesh.kind else {
            return Ok(());
        };
        let mut material = UsdMaterial {
            flat_shading: !m.geometry.has_attribute("normal"),
            ..Default::default()
        };
        self.apply_material(&mut material, &mp)?;
        let id = self.push_material(material);
        if let UsdNodeKind::Mesh(m) = &mut mesh.kind {
            m.material = UsdMaterialRef::Single(id);
        }
        Ok(())
    }

    fn pick_best_material(&self, paths: &[UsdValue]) -> UsdValue {
        for p in paths {
            let Some(shaders) = self.shaders_by_material.get(&p.js_to_string()) else {
                continue;
            };
            for s in shaders {
                let attrs = self.get_attributes(s);
                if attrs.get("info:id").and_then(UsdValue::as_str) == Some("UsdUVTexture")
                    && truthy(&attrs, "inputs:file").is_some()
                {
                    return p.clone();
                }
            }
        }
        paths[0].clone()
    }

    fn info_id(&self, attrs: &Attrs, spec: &Spec) -> Option<String> {
        truthy(attrs, "info:id")
            .or_else(|| spec.fields.get("info:id").filter(|v| v.truthy()))
            .map(UsdValue::js_to_string)
    }

    fn apply_material(
        &mut self,
        material: &mut UsdMaterial,
        material_path: &str,
    ) -> Result<(), UsdError> {
        if self.spec(material_path).is_none() {
            return Ok(());
        }
        let Some(shaders) = self.shaders_by_material.get(material_path).cloned() else {
            return Ok(());
        };
        for path in shaders {
            let Some(spec) = self.spec(&path) else {
                continue;
            };
            let attrs = self.get_attributes(&path);
            let info = self.info_id(&attrs, spec);
            match info.as_deref() {
                Some("UsdPreviewSurface" | "ND_UsdPreviewSurface_surfaceshader") => {
                    self.apply_preview_surface(material, &path)?
                }
                Some("arnold:openpbr_surface") => self.apply_open_pbr_surface(material, &path)?,
                _ => {}
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_texture_or_value(
        &mut self,
        material: &mut UsdMaterial,
        shader_path: &str,
        fields: &Attrs,
        attr_name: &str,
        slot: TexSlot,
        color_space: UsdColorSpace,
        value_cb: Option<ValueCb>,
        getter: TexGetter,
    ) -> Result<bool, UsdError> {
        let attr_path = format!("{shader_path}.{attr_name}");
        if let Some(conns) = self
            .spec(&attr_path)
            .and_then(|s| s.fields.get("connectionPaths"))
            .filter(|v| v.truthy() && v.has_length())
        {
            let n = if getter == TexGetter::OpenPbr {
                conns.length().unwrap_or(0)
            } else {
                1
            };
            for i in 0..n {
                // A non-string connection path throws in the JS; ignored here.
                let UsdValue::String(cp) = conns.index(i) else {
                    continue;
                };
                let tex = match getter {
                    TexGetter::Preview => self.texture_from_connection(&cp)?,
                    TexGetter::OpenPbr => self.texture_from_open_pbr_connection(&cp, 0)?,
                };
                if let Some(t) = tex {
                    self.out.textures[t].color_space = color_space;
                    *slot_mut(material, slot) = Some(t);
                    return Ok(true);
                }
            }
        }
        if let (Some(v), Some(cb)) = (get(fields, attr_name), value_cb) {
            cb(material, v);
        }
        Ok(false)
    }

    fn tex_scale(&self, t: Option<usize>) -> Option<UsdValue> {
        t.and_then(|t| self.out.textures[t].scale.clone())
            .filter(UsdValue::truthy)
    }

    fn apply_preview_surface(
        &mut self,
        material: &mut UsdMaterial,
        shader_path: &str,
    ) -> Result<(), UsdError> {
        let fields = self.get_attributes(shader_path);
        material.roughness = 0.5;
        let p = TexGetter::Preview;
        let set_color: ValueCb = |m, c| {
            if c.is_js_array() && c.length().unwrap_or(0) >= 3 {
                m.color = color3(c);
            }
        };
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:diffuseColor",
            TexSlot::Map,
            UsdColorSpace::Srgb,
            Some(set_color),
            p,
        )?;
        if let Some(scale) = self.tex_scale(material.map) {
            if scale.is_js_array() && scale.length().unwrap_or(0) >= 3 {
                material.color = color3(&scale);
            }
        }
        let set_emissive: ValueCb = |m, c| {
            if c.is_js_array() && c.length().unwrap_or(0) >= 3 {
                m.emissive = color3(c);
            }
        };
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:emissiveColor",
            TexSlot::Emissive,
            UsdColorSpace::Srgb,
            Some(set_emissive),
            p,
        )?;
        if material.emissive_map.is_some() {
            if let Some(scale) = self.tex_scale(material.emissive_map) {
                if scale.is_js_array() && scale.length().unwrap_or(0) >= 3 {
                    material.emissive = color3(&scale);
                }
            } else {
                material.emissive = [1.0; 3];
            }
        }
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:normal",
            TexSlot::Normal,
            UsdColorSpace::NoColorSpace,
            None,
            p,
        )?;
        if let Some(scale) = self.tex_scale(material.normal_map) {
            material.normal_scale = [scale.num_at(0) / 2.0, scale.num_at(1) / 2.0];
        }
        let set_rough: ValueCb = |m, v| m.roughness = v.to_number();
        if self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:roughness",
            TexSlot::Roughness,
            UsdColorSpace::NoColorSpace,
            Some(set_rough),
            p,
        )? {
            material.roughness = 1.0;
        }
        let set_metal: ValueCb = |m, v| m.metalness = v.to_number();
        if self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:metallic",
            TexSlot::Metalness,
            UsdColorSpace::NoColorSpace,
            Some(set_metal),
            p,
        )? {
            material.metalness = 1.0;
        }
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:occlusion",
            TexSlot::Ao,
            UsdColorSpace::NoColorSpace,
            None,
            p,
        )?;
        if let Some(ior) = get(&fields, "inputs:ior") {
            material.ior = ior.to_number();
        }
        let set_spec: ValueCb = |m, c| {
            if c.is_js_array() && c.length().unwrap_or(0) >= 3 {
                m.specular_color = color3(c);
            }
        };
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:specularColor",
            TexSlot::SpecularColor,
            UsdColorSpace::Srgb,
            Some(set_spec),
            p,
        )?;
        if let Some(scale) = self.tex_scale(material.specular_color_map) {
            if scale.is_js_array() && scale.length().unwrap_or(0) >= 3 {
                material.specular_color = color3(&scale);
            }
        }
        if let Some(v) = get(&fields, "inputs:clearcoat") {
            material.clearcoat = v.to_number();
        }
        if let Some(v) = get(&fields, "inputs:clearcoatRoughness") {
            material.clearcoat_roughness = v.to_number();
        }
        let threshold = get(&fields, "inputs:opacityThreshold").map_or(0.0, UsdValue::to_number);
        let has_opacity_connection = self
            .spec(&format!("{shader_path}.inputs:opacity"))
            .and_then(|s| s.fields.get("connectionPaths"))
            .is_some_and(|v| v.has_length());
        if has_opacity_connection {
            if threshold > 0.0 {
                material.alpha_test = threshold;
                material.transparent = false;
            } else {
                material.transparent = true;
            }
        } else {
            let opacity = get(&fields, "inputs:opacity").map_or(1.0, UsdValue::to_number);
            if opacity < 1.0 {
                material.transparent = true;
                material.opacity = opacity;
            }
        }
        Ok(())
    }

    fn apply_open_pbr_surface(
        &mut self,
        material: &mut UsdMaterial,
        shader_path: &str,
    ) -> Result<(), UsdError> {
        let fields = self.get_attributes(shader_path);
        let o = TexGetter::OpenPbr;
        let set_color: ValueCb = |m, c| {
            if c.is_js_array() && c.length().unwrap_or(0) >= 3 {
                m.color = color3(c);
            }
        };
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:base_color",
            TexSlot::Map,
            UsdColorSpace::Srgb,
            Some(set_color),
            o,
        )?;
        if let Some(scale) = self.tex_scale(material.map) {
            if scale.is_js_array() && scale.length().unwrap_or(0) >= 3 {
                material.color = color3(&scale);
            }
        }
        let set_metal: ValueCb = |m, v| {
            if let Some(n) = v.as_number() {
                m.metalness = n;
            }
        };
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:base_metalness",
            TexSlot::Metalness,
            UsdColorSpace::NoColorSpace,
            Some(set_metal),
            o,
        )?;
        let set_rough: ValueCb = |m, v| {
            if let Some(n) = v.as_number() {
                m.roughness = n;
            }
        };
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:specular_roughness",
            TexSlot::Roughness,
            UsdColorSpace::NoColorSpace,
            Some(set_rough),
            o,
        )?;
        let set_emissive: ValueCb = |m, c| {
            if c.is_js_array() && c.length().unwrap_or(0) >= 3 {
                m.emissive = color3(c);
            }
        };
        let has_emission_map = self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:emission_color",
            TexSlot::Emissive,
            UsdColorSpace::Srgb,
            Some(set_emissive),
            o,
        )?;
        let num = |k: &str| get(&fields, k).map(UsdValue::to_number);
        if let Some(lum) = num("inputs:emission_luminance").filter(|&l| l > 0.0) {
            if has_emission_map {
                material.emissive_intensity = lum;
            } else {
                material.emissive = material.emissive.map(|c| c * lum);
            }
        }
        if let Some(tw) = num("inputs:transmission_weight").filter(|&w| w > 0.0) {
            material.transmission = tw;
            let depth = get(&fields, "inputs:transmission_depth");
            if let Some(d) = depth {
                material.thickness = d.to_number();
            }
            if let Some(tc) = get(&fields, "inputs:transmission_color").filter(|v| v.is_js_array())
            {
                material.attenuation_color = color3(tc);
                material.attenuation_distance = depth
                    .filter(|d| d.truthy())
                    .map_or(1.0, UsdValue::to_number);
            }
        }
        if let Some(go) = num("inputs:geometry_opacity").filter(|&g| g < 1.0) {
            material.opacity = go;
            material.transparent = true;
        }
        if let Some(ior) = num("inputs:specular_ior") {
            material.ior = ior;
        }
        if let Some(cw) = num("inputs:coat_weight").filter(|&w| w > 0.0) {
            material.clearcoat = cw;
            if let Some(cr) = num("inputs:coat_roughness") {
                material.clearcoat_roughness = cr;
            }
        }
        if let Some(tf) = num("inputs:thin_film_weight").filter(|&w| w > 0.0) {
            material.iridescence = tf;
            if let Some(i) = num("inputs:thin_film_ior") {
                material.iridescence_ior = i;
            }
            if let Some(t) = num("inputs:thin_film_thickness") {
                let nm = t * 1000.0;
                material.iridescence_thickness_minimum = Some(nm);
                material.iridescence_thickness_maximum = Some(nm);
            }
        }
        if let Some(sw) = num("inputs:specular_weight") {
            material.specular_intensity = sw;
        }
        if let Some(sc) = get(&fields, "inputs:specular_color").filter(|v| v.is_js_array()) {
            material.specular_color = color3(sc);
        }
        if let Some(a) = num("inputs:specular_roughness_anisotropy").filter(|&a| a > 0.0) {
            material.anisotropy = a;
        }
        self.apply_texture_or_value(
            material,
            shader_path,
            &fields,
            "inputs:geometry_normal",
            TexSlot::Normal,
            UsdColorSpace::NoColorSpace,
            None,
            o,
        )?;
        Ok(())
    }

    fn first_connection(&self, attr_path: &str) -> Option<String> {
        let conns = self
            .spec(attr_path)?
            .fields
            .get("connectionPaths")
            .filter(|v| v.has_length())?;
        match conns.index(0) {
            UsdValue::String(s) => Some(s),
            _ => None,
        }
    }

    /// `_getTextureFromOpenPBRConnection(connPath)`.
    fn texture_from_open_pbr_connection(
        &mut self,
        conn_path: &str,
        depth: usize,
    ) -> Result<Option<usize>, UsdError> {
        if depth > MAX_CONNECTION_DEPTH {
            return Ok(None);
        }
        let clean: String = conn_path
            .chars()
            .filter(|&c| c != '<' && c != '>')
            .collect();
        let mut split = clean.split('.');
        let shader_path = split.next().unwrap_or("").to_owned();
        let output_name = split
            .next()
            .map_or_else(|| "undefined".to_owned(), str::to_owned);
        let Some(spec) = self.spec(&shader_path) else {
            return Ok(None);
        };
        let attrs = self.get_attributes(&shader_path);
        let info = self.info_id(&attrs, spec);
        let type_name = spec.fields.get("typeName").and_then(UsdValue::as_str);
        if type_name == Some("NodeGraph") {
            let out_path = format!("{shader_path}.{output_name}");
            return match self.first_connection(&out_path) {
                Some(c) => self.texture_from_open_pbr_connection(&c, depth + 1),
                None => Ok(None),
            };
        }
        let follow = |s: &mut Self, input: &str| -> Result<Option<usize>, UsdError> {
            match s.first_connection(&format!("{shader_path}.{input}")) {
                Some(c) => s.texture_from_open_pbr_connection(&c, depth + 1),
                None => Ok(None),
            }
        };
        match info.as_deref() {
            Some("arnold:image") => {
                return Ok(
                    match truthy(&attrs, "inputs:filename").and_then(UsdValue::as_str) {
                        Some(f) => self.load_texture_from_path(f),
                        None => None,
                    },
                );
            }
            Some(i) if i.starts_with("ND_image_") => {
                return Ok(
                    match truthy(&attrs, "inputs:file").and_then(UsdValue::as_str) {
                        Some(f) => self.load_texture_from_path(f),
                        None => None,
                    },
                );
            }
            Some("MayaND_fileTexture_color4") => return follow(self, "inputs:inColor"),
            Some(i) if i.starts_with("ND_convert_") => return follow(self, "inputs:in"),
            Some("arnold:bump2d") => return follow(self, "inputs:bump_map"),
            Some("arnold:color_correct") => return follow(self, "inputs:input"),
            _ => {}
        }
        let parent_path = &shader_path[..shader_path.rfind('/').unwrap_or(0)];
        if !parent_path.is_empty() {
            if let Some(ps) = self.spec(parent_path) {
                let pa = self.get_attributes(parent_path);
                if self.info_id(&pa, ps).as_deref() == Some("arnold:image") {
                    if let Some(f) = truthy(&pa, "inputs:filename").and_then(UsdValue::as_str) {
                        return Ok(self.load_texture_from_path(f));
                    }
                }
            }
        }
        Ok(None)
    }

    fn push_texture(&mut self, t: UsdTexture) -> usize {
        self.out.textures.push(t);
        self.out.textures.len() - 1
    }

    /// `_loadTextureFromPath(filePath)`.
    fn load_texture_from_path(&mut self, file_path: &str) -> Option<usize> {
        if file_path.is_empty() {
            return None;
        }
        if let Some(&t) = self.texture_cache.get(file_path) {
            return Some(t);
        }
        let tex = self.load_texture(file_path, None, None)?;
        let id = self.push_texture(tex);
        self.texture_cache.insert(file_path.to_owned(), id);
        Some(id)
    }

    /// `_getTextureFromConnection(connPath)` (UsdUVTexture chains).
    fn texture_from_connection(&mut self, conn_path: &str) -> Result<Option<usize>, UsdError> {
        let shader_path = conn_path.split('.').next().unwrap_or("");
        let Some(spec) = self.spec(shader_path) else {
            return Ok(None);
        };
        let attrs = self.get_attributes(shader_path);
        if self.info_id(&attrs, spec).as_deref() != Some("UsdUVTexture") {
            return Ok(None);
        }
        // A non-string inputs:file throws in the JS; ignored here.
        let Some(file_path) = truthy(&attrs, "inputs:file")
            .and_then(UsdValue::as_str)
            .map(str::to_owned)
        else {
            return Ok(None);
        };
        let mut transform_attrs: Option<Attrs> = None;
        let mut uv_channel = 0u32;
        if let Some(st_conn) = self.first_connection(&format!("{shader_path}.inputs:st")) {
            let st_clean: String = st_conn.chars().filter(|&c| c != '<' && c != '>').collect();
            let st_path = st_clean.split('.').next().unwrap_or("").to_owned();
            if let Some(st_spec) = self.spec(&st_path) {
                let st_attrs = self.get_attributes(&st_path);
                let st_info = self.info_id(&st_attrs, st_spec);
                let varname_channel =
                    |a: &Attrs| match a.get("inputs:varname").and_then(UsdValue::as_str) {
                        Some("st1") => 1,
                        Some("st2") => 2,
                        _ => 0,
                    };
                if st_info.as_deref() == Some("UsdTransform2d") {
                    if let Some(in_conn) = self.first_connection(&format!("{st_path}.inputs:in")) {
                        let c: String = in_conn.chars().filter(|&c| c != '<' && c != '>').collect();
                        let primvar_path = c.split('.').next().unwrap_or("");
                        let pa = self.get_attributes(primvar_path);
                        let ch = varname_channel(&pa);
                        if ch != 0 {
                            uv_channel = ch;
                        }
                    }
                    transform_attrs = Some(st_attrs);
                } else if st_info.as_deref() == Some("UsdPrimvarReader_float2") {
                    let ch = varname_channel(&st_attrs);
                    if ch != 0 {
                        uv_channel = ch;
                    }
                }
            }
        }
        let scale = truthy(&attrs, "inputs:scale").cloned();
        let bias = truthy(&attrs, "inputs:bias").cloned();
        let join = |v: &UsdValue| {
            if v.length().is_some() {
                v.js_join(",")
            } else {
                v.js_to_string()
            }
        };
        let mut cache_key = file_path.clone();
        if let Some(s) = &scale {
            cache_key.push_str(":s");
            cache_key.push_str(&join(s));
        }
        if let Some(b) = &bias {
            cache_key.push_str(":b");
            cache_key.push_str(&join(b));
        }
        if let Some(&t) = self.texture_cache.get(&cache_key) {
            return Ok(Some(t));
        }
        let Some(mut tex) = self.load_texture(&file_path, Some(&attrs), transform_attrs.as_ref())
        else {
            return Ok(None);
        };
        if scale.is_some() {
            tex.scale = scale;
        }
        if bias.is_some() {
            tex.bias = bias;
        }
        if uv_channel != 0 {
            tex.channel = uv_channel;
        }
        let id = self.push_texture(tex);
        self.texture_cache.insert(cache_key, id);
        Ok(Some(id))
    }

    /// `_loadTexture(filePath, textureAttrs, transformAttrs)`.
    fn load_texture(
        &self,
        file_path: &str,
        texture_attrs: Option<&Attrs>,
        transform_attrs: Option<&Attrs>,
    ) -> Option<UsdTexture> {
        let clean = file_path.strip_prefix('@').unwrap_or(file_path);
        let clean = clean.strip_suffix('@').unwrap_or(clean);
        let resolved = self.resolve_file_path(clean);
        let found = if self.assets.contains_key(&resolved) {
            Some(resolved.clone())
        } else if self.assets.contains_key(clean) {
            Some(clean.to_owned())
        } else {
            None
        };
        let source = match found {
            Some(k) => self.asset_source(&k)?,
            None => {
                let base = clean.rsplit('/').next().unwrap_or("");
                let hit = self
                    .assets
                    .keys()
                    .find(|k| k.ends_with(base))
                    .map(str::to_owned);
                match hit {
                    Some(k) => self.asset_source(&k)?,
                    // Standalone layers: URL relative to basePath; otherwise
                    // the LoadingManager (always present) gets the basename.
                    None if !self.base_path.is_empty() => url_source(&resolved)?,
                    None => url_source(base)?,
                }
            }
        };
        let mut t = UsdTexture::new(source);
        if let Some(a) = texture_attrs {
            t.wrap_s = wrap_mode(a.get("inputs:wrapS"));
            t.wrap_t = wrap_mode(a.get("inputs:wrapT"));
        }
        if let Some(a) = transform_attrs {
            if let Some(s) = truthy(a, "inputs:scale")
                .filter(|v| v.is_js_array() && v.length().unwrap_or(0) >= 2)
            {
                t.repeat = [s.num_at(0), s.num_at(1)];
            }
            if let Some(tr) = truthy(a, "inputs:translation")
                .filter(|v| v.is_js_array() && v.length().unwrap_or(0) >= 2)
            {
                t.offset = [tr.num_at(0), tr.num_at(1)];
            }
            if let Some(r) = a.get("inputs:rotation").and_then(UsdValue::as_number) {
                t.rotation = r * PI / 180.0;
            }
        }
        Some(t)
    }

    fn asset_source(&self, key: &str) -> Option<UsdTextureSource> {
        match self.assets.get(key)? {
            UsdAsset::Image(_) => Some(UsdTextureSource::Asset(key.to_owned())),
            UsdAsset::Layer(_) => None,
        }
    }

    // ------------------------------------------------------------------
    // Geometry
    // ------------------------------------------------------------------

    /// `_buildGeometry(path, fields)` without skinning attributes.
    fn build_geometry(&self, attrs: &Attrs) -> Result<BufferGeometryData, UsdError> {
        let mut g = BufferGeometryData::new();
        let Some(points) = nums(attrs.get("points")).filter(|p| !p.is_empty()) else {
            return Ok(g);
        };
        let fvi = nums(attrs.get("faceVertexIndices"));
        let fvc = nums(attrs.get("faceVertexCounts"));
        let holes = build_hole_map(attrs.get("primvars:arnold:polygon_holes"));

        let mut indices = fvi.clone();
        let mut pattern: Option<Vec<f64>> = None;
        if let Some(fvc) = fvc.as_ref().filter(|c| !c.is_empty()) {
            let (t, p) = triangulate_with_pattern(fvi.as_deref(), fvc, &points, &holes)?;
            indices = Some(t);
            pattern = Some(p);
        }
        let positions = match indices.as_ref().filter(|i| !i.is_empty()) {
            Some(i) => expand(&points, i, 3)?,
            None => points.clone(),
        };
        set_attr(&mut g, "position", &positions, 3)?;

        let normals_v = truthy(attrs, "normals").or_else(|| truthy(attrs, "primvars:normals"));
        let normal_idx = nums(
            truthy(attrs, "normals:indices").or_else(|| truthy(attrs, "primvars:normals:indices")),
        );
        let scheme = attrs.get("subdivisionScheme").and_then(UsdValue::as_str);
        if let Some(normals) = nums(normals_v).filter(|n| !n.is_empty()) {
            let mut data = normals.clone();
            if let (Some(ni), Some(p)) = (
                normal_idx.as_ref().filter(|n| !n.is_empty()),
                pattern.as_ref(),
            ) {
                data = expand(&normals, &apply_pattern(ni, p), 3)?;
            } else if normals.len() == points.len() {
                if let Some(i) = indices.as_ref().filter(|i| !i.is_empty()) {
                    data = expand(&normals, i, 3)?;
                }
            } else if let Some(p) = pattern.as_ref() {
                let id = identity(normals.len() as f64 / 3.0)?;
                data = expand(&normals, &apply_pattern(&id, p), 3)?;
            }
            set_attr(&mut g, "normal", &data, 3)?;
        } else if scheme != Some("none") && scheme != Some("bilinear") {
            let Some(i) = indices.as_ref() else {
                return Err(UsdError::Malformed("Mesh: normals need faceVertexIndices"));
            };
            let vn = compute_vertex_normals(&points, i)?;
            set_attr(&mut g, "normal", &expand(&vn, i, 3)?, 3)?;
        }

        let (uvs, uv_idx) = find_uv_primvar(attrs);
        let nfv = fvi.as_ref().map_or(0.0, |v| v.len() as f64);
        let np = points.len() as f64;
        let uv_set = |g: &mut BufferGeometryData,
                      name: &str,
                      uvs: Option<&UsdValue>,
                      uv_idx: Option<&UsdValue>|
         -> Result<(), UsdError> {
            let Some(uvs) = nums(uvs).filter(|u| !u.is_empty()) else {
                return Ok(());
            };
            let uv_idx = nums(uv_idx);
            let mut data = uvs.clone();
            let nu = uvs.len() as f64;
            if let (Some(ui), Some(p)) =
                (uv_idx.as_ref().filter(|u| !u.is_empty()), pattern.as_ref())
            {
                data = expand(&uvs, &apply_pattern(ui, p), 2)?;
            } else if indices.is_some() && nu / 2.0 == np / 3.0 {
                data = expand(&uvs, indices.as_deref().unwrap_or(&[]), 2)?;
            } else if pattern.is_some() && nu / 2.0 == nfv {
                let id = identity(nfv)?;
                data = expand(
                    &uvs,
                    &apply_pattern(&id, pattern.as_deref().unwrap_or(&[])),
                    2,
                )?;
            }
            set_attr(g, name, &data, 2)
        };
        uv_set(&mut g, "uv", uvs.as_ref(), uv_idx.as_ref())?;
        uv_set(
            &mut g,
            "uv1",
            attrs.get("primvars:st1"),
            attrs.get("primvars:st1:indices"),
        )?;
        Ok(g)
    }

    /// `_buildGeometryWithSubsets(fields, geomSubsets)` without skinning.
    fn build_geometry_with_subsets(
        &self,
        attrs: &Attrs,
        subsets: &[Subset],
    ) -> Result<BufferGeometryData, UsdError> {
        let mut g = BufferGeometryData::new();
        let Some(points) = nums(attrs.get("points")).filter(|p| !p.is_empty()) else {
            return Ok(g);
        };
        let fvi = nums(attrs.get("faceVertexIndices"));
        let Some(fvc) = nums(attrs.get("faceVertexCounts")).filter(|c| !c.is_empty()) else {
            return Ok(g);
        };
        let holes = build_hole_map(attrs.get("primvars:arnold:polygon_holes"));
        let (uvs_v, uv_idx_v) = find_uv_primvar(attrs);
        let uvs = nums(uvs_v.as_ref());
        let uv_idx = nums(uv_idx_v.as_ref());
        let uvs2 = nums(attrs.get("primvars:st1"));
        let uv2_idx = nums(attrs.get("primvars:st1:indices"));
        let normals = nums(truthy(attrs, "normals").or_else(|| truthy(attrs, "primvars:normals")));
        let normal_idx = nums(
            truthy(attrs, "normals:indices").or_else(|| truthy(attrs, "primvars:normals:indices")),
        );

        let mut face_tri_offset = Vec::with_capacity(fvc.len());
        let mut tri_count = 0.0f64;
        for (i, &count) in fvc.iter().enumerate() {
            face_tri_offset.push(tri_count);
            if holes.hole_faces.contains(&key(i as f64)) {
                continue;
            }
            match holes
                .parent_to_holes
                .get(&key(i as f64))
                .filter(|h| !h.is_empty())
            {
                Some(hs) => {
                    let mut total = count;
                    for &h in hs {
                        total += at(&fvc, h);
                    }
                    tri_count += total - 2.0;
                }
                None if count >= 3.0 => tri_count += count - 2.0,
                None => {}
            }
        }
        if !(tri_count >= 0.0 && tri_count.fract() == 0.0) || tri_count * 9.0 > MAX_SCALARS as f64 {
            // Non-integer or negative counts (JS typed-array RangeError or
            // undefined subset slots).
            return Err(UsdError::Malformed(
                "Mesh: invalid triangle count for GeomSubsets",
            ));
        }
        let tc = tri_count as usize;
        let mut tri_to_subset = vec![-1i32; tc];
        for (si, subset) in subsets.iter().enumerate() {
            for &face in &subset.indices {
                if face >= fvc.len() as f64 {
                    continue;
                }
                let start = at(&face_tri_offset, face);
                let count = at(&fvc, face) - 2.0;
                if !(start >= 0.0 && start.fract() == 0.0) {
                    continue;
                }
                let mut t = 0.0;
                while t < count {
                    let k = start + t;
                    if k >= tc as f64 {
                        break;
                    }
                    tri_to_subset[k as usize] = si as i32;
                    t += 1.0;
                }
            }
        }
        let mut sorted: Vec<(usize, i32)> = (0..tc).map(|t| (t, tri_to_subset[t])).collect();
        sorted.sort_by_key(|s| s.1);
        let mut current = sorted.first().map_or(-1, |s| s.1);
        let mut group_start = 0usize;
        #[allow(clippy::needless_range_loop)]
        for i in 0..sorted.len() {
            if sorted[i].1 != current {
                if current >= 0 {
                    g.add_group(group_start * 3, (i - group_start) * 3, current as usize)
                        .map_err(|_| UsdError::Limit)?;
                }
                current = sorted[i].1;
                group_start = i;
            }
        }
        if current >= 0 && sorted.len() > group_start {
            g.add_group(
                group_start * 3,
                (sorted.len() - group_start) * 3,
                current as usize,
            )
            .map_err(|_| UsdError::Limit)?;
        }

        let (orig, pattern) = triangulate_with_pattern(fvi.as_deref(), &fvc, &points, &holes)?;
        let nfv: f64 = fvc.iter().sum();
        let fv_identity = if (uvs.is_some()
            && uv_idx.is_none()
            && uvs.as_ref().map_or(0.0, |u| u.len() as f64) / 2.0 == nfv)
            || (uvs2.is_some()
                && uv2_idx.is_none()
                && uvs2.as_ref().map_or(0.0, |u| u.len() as f64) / 2.0 == nfv)
        {
            Some(apply_pattern(&identity(nfv)?, &pattern))
        } else {
            None
        };
        let orig_uv_idx = match &uv_idx {
            Some(ui) => Some(apply_pattern(ui, &pattern)),
            None if uvs.as_ref().is_some_and(|u| u.len() as f64 / 2.0 == nfv) => {
                fv_identity.clone()
            }
            None => None,
        };
        let orig_uv2_idx = match &uv2_idx {
            Some(ui) => Some(apply_pattern(ui, &pattern)),
            None if uvs2.as_ref().is_some_and(|u| u.len() as f64 / 2.0 == nfv) => {
                fv_identity.clone()
            }
            None => None,
        };
        let has_indexed_normals =
            normals.is_some() && normal_idx.as_ref().is_some_and(|n| !n.is_empty());
        let has_fv_normals = normals
            .as_ref()
            .is_some_and(|n| n.len() as f64 / 3.0 == nfv);
        let orig_normal_idx = if has_indexed_normals {
            normal_idx.as_ref().map(|ni| apply_pattern(ni, &pattern))
        } else if has_fv_normals {
            Some(apply_pattern(&identity(nfv)?, &pattern))
        } else {
            None
        };
        let scheme = attrs.get("subdivisionScheme").and_then(UsdValue::as_str);
        let vertex_normals = if normals.is_none()
            && !orig.is_empty()
            && scheme != Some("none")
            && scheme != Some("bilinear")
        {
            Some(compute_vertex_normals(&points, &orig)?)
        } else {
            None
        };

        let vc = tc * 3;
        let mut positions = vec![0f64; vc * 3];
        let mut uv_data = uvs.as_ref().map(|_| vec![0f64; vc * 2]);
        let mut uv1_data = uvs2.as_ref().map(|_| vec![0f64; vc * 2]);
        let mut normal_data =
            (normals.is_some() || vertex_normals.is_some()).then(|| vec![0f64; vc * 3]);
        let np = points.len() as f64;
        for (i, &(orig_tri, _)) in sorted.iter().enumerate() {
            for v in 0..3 {
                let oi = (orig_tri * 3 + v) as f64;
                let ni = i * 3 + v;
                let pi = at(&orig, oi);
                for k in 0..3 {
                    positions[ni * 3 + k] = at(&points, pi * 3.0 + k as f64);
                }
                for (data, src, idx) in [
                    (uv_data.as_mut(), uvs.as_ref(), orig_uv_idx.as_ref()),
                    (uv1_data.as_mut(), uvs2.as_ref(), orig_uv2_idx.as_ref()),
                ] {
                    let (Some(data), Some(src)) = (data, src) else {
                        continue;
                    };
                    if let Some(idx) = idx {
                        let u = at(idx, oi);
                        data[ni * 2] = at(src, u * 2.0);
                        data[ni * 2 + 1] = at(src, u * 2.0 + 1.0);
                    } else if src.len() as f64 / 2.0 == np / 3.0 {
                        data[ni * 2] = at(src, pi * 2.0);
                        data[ni * 2 + 1] = at(src, pi * 2.0 + 1.0);
                    }
                }
                if let Some(nd) = normal_data.as_mut() {
                    if let (Some(n), Some(idx)) = (normals.as_ref(), orig_normal_idx.as_ref()) {
                        let k = at(idx, oi);
                        for c in 0..3 {
                            nd[ni * 3 + c] = at(n, k * 3.0 + c as f64);
                        }
                    } else if let Some(n) = normals.as_ref().filter(|n| n.len() == points.len()) {
                        for c in 0..3 {
                            nd[ni * 3 + c] = at(n, pi * 3.0 + c as f64);
                        }
                    } else if let Some(vn) = vertex_normals.as_ref() {
                        for c in 0..3 {
                            nd[ni * 3 + c] = at(vn, pi * 3.0 + c as f64);
                        }
                    }
                }
            }
        }
        set_attr(&mut g, "position", &positions, 3)?;
        if let Some(d) = &uv_data {
            set_attr(&mut g, "uv", d, 2)?;
        }
        if let Some(d) = &uv1_data {
            set_attr(&mut g, "uv1", d, 2)?;
        }
        if let Some(d) = &normal_data {
            set_attr(&mut g, "normal", d, 3)?;
        }
        Ok(g)
    }
}

#[allow(clippy::large_enum_variant)]
enum Built {
    Skip,
    Node(UsdNode),
    /// Skeleton: its children are added to the current parent.
    IntoParent,
}

struct Subset {
    indices: Vec<f64>,
    material_path: Option<String>,
}

fn url_source(url: &str) -> Option<UsdTextureSource> {
    if url.is_empty() {
        None
    } else {
        Some(UsdTextureSource::Url(url.to_owned()))
    }
}

fn wrap_mode(v: Option<&UsdValue>) -> UsdWrapping {
    match v.and_then(UsdValue::as_str) {
        Some("mirror") => UsdWrapping::MirroredRepeat,
        Some("clamp") => UsdWrapping::ClampToEdge,
        _ => UsdWrapping::Repeat,
    }
}

/// `_applyDisplayPrimvars(material, attrs, applyOpacity)`.
fn apply_display_primvars(materials: &mut [UsdMaterial], attrs: &Attrs, apply_opacity: bool) {
    if let Some(dc) =
        truthy(attrs, "primvars:displayColor").filter(|v| v.length().unwrap_or(0) >= 3)
    {
        for m in materials.iter_mut() {
            if m.color == [1.0, 1.0, 1.0] && m.map.is_none() {
                m.color = color3(dc);
            }
        }
    }
    if let Some(dop) = truthy(attrs, "primvars:displayOpacity").filter(|v| v.length() == Some(1)) {
        if apply_opacity {
            let opacity = dop.num_at(0);
            for m in materials.iter_mut() {
                if opacity < 1.0 && m.opacity == 1.0 && !m.transparent {
                    m.opacity = opacity;
                    m.transparent = true;
                }
            }
        }
    }
}
