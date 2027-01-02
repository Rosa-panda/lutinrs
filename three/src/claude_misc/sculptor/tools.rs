//! Port of r188 `examples/jsm/misc/SculptorTools.js` (adapted from SculptGL, MIT;
//! see the parent module for the notice): adaptive subdivision, decimation and
//! the brush deformers.
//!
//! Deviations:
//! - The module-level `SubData`/`DecData` singletons are local structs passed
//!   down the call chain (same fields, same per-pass reset).
//! - Subdivision edge keys are `(low, high)` vertex tuples in a `HashMap`, which
//!   is collision-free like r188's packed-integer / string keys; the
//!   `_edgeKeyStride` / `_stringEdgeKeys` selection is therefore not needed.
//! - Rust-only guard: a subdivision step is skipped (as if no triangle needed a
//!   split) when it could grow the mesh beyond `MAX_SCULPT_ELEMENTS` faces or
//!   vertices, to bound memory.
//! - `getMemory` scratch views are owned `Vec`s; `laplacianSmooth` still
//!   rounds its output to `f32` like the JS `Float32Array`.

use super::mesh::{SculptorMesh, NO_CELL};
use super::utils::{
    falloff, remove_element, replace_element, sqr_dist, tidy, triangle_inside_sphere, TRI_INDEX,
};
use std::collections::HashMap;

fn rd(a: &[f32], i: usize) -> f64 {
    a[i] as f64
}

fn set_ring(rings: &mut Vec<Vec<u32>>, index: usize, value: Vec<u32>) {
    if index >= rings.len() {
        rings.resize(index + 1, Vec::new());
    }
    rings[index] = value;
}

fn set_face_leaf(mesh: &mut SculptorMesh, face: usize, leaf: usize) {
    if face >= mesh.face_leaf.len() {
        mesh.face_leaf.resize(face + 1, NO_CELL);
    }
    mesh.face_leaf[face] = leaf;
}

// Subdivision

/// Mirrors the r188 `SubData` singleton.
#[derive(Default)]
struct SubData {
    vertices_map: HashMap<(u32, u32), u32>,
    center: [f64; 3],
    radius2: f64,
    edge_max2: f64,
}

fn sub_edge_key(iv1: u32, iv2: u32) -> (u32, u32) {
    (iv1.min(iv2), iv1.max(iv2))
}

fn sub_fill_triangle(
    mesh: &mut SculptorMesh,
    i_tri: u32,
    iv1: u32,
    iv2: u32,
    iv3: u32,
    iv_mid: u32,
) {
    let t = i_tri as usize;
    let mut j = t * 4;
    mesh.faces_abcd[j] = iv1;
    mesh.faces_abcd[j + 1] = iv_mid;
    mesh.faces_abcd[j + 2] = iv3;
    mesh.faces_abcd[j + 3] = TRI_INDEX;
    let leaf = mesh.face_leaf.get(t).copied().unwrap_or(NO_CELL);

    mesh.vert_ring_vert[iv_mid as usize].push(iv3);
    mesh.vert_ring_vert[iv3 as usize].push(iv_mid);

    let i_new_tri = mesh.get_nb_triangles() as u32;
    mesh.vert_ring_face[iv_mid as usize].extend_from_slice(&[i_tri, i_new_tri]);

    j = i_new_tri as usize * 4;
    mesh.faces_abcd[j] = iv_mid;
    mesh.faces_abcd[j + 1] = iv2;
    mesh.faces_abcd[j + 2] = iv3;
    mesh.faces_abcd[j + 3] = TRI_INDEX;
    set_face_leaf(mesh, i_new_tri as usize, leaf);
    let leaf_len = if leaf == NO_CELL {
        0
    } else {
        mesh.cells[leaf].i_faces.len()
    };
    mesh.face_pos_in_leaf[i_new_tri as usize] = leaf_len as u32;
    mesh.vert_ring_face[iv3 as usize].push(i_new_tri);
    replace_element(&mut mesh.vert_ring_face[iv2 as usize], i_tri, i_new_tri);
    if leaf != NO_CELL {
        mesh.cells[leaf].i_faces.push(i_new_tri);
    }
    mesh.add_nb_face(1);
}

fn sub_fill_triangles(mesh: &mut SculptorMesh, sub: &SubData, i_tris: &[u32]) -> Vec<u32> {
    let mut i_tris_next = Vec::with_capacity(2 * i_tris.len());
    for &i_tri in i_tris {
        let j = i_tri as usize * 4;
        let (iv1, iv2, iv3) = (
            mesh.faces_abcd[j],
            mesh.faces_abcd[j + 1],
            mesh.faces_abcd[j + 2],
        );
        let val1 = sub.vertices_map.get(&sub_edge_key(iv1, iv2)).copied();
        let val2 = sub.vertices_map.get(&sub_edge_key(iv2, iv3)).copied();
        let val3 = sub.vertices_map.get(&sub_edge_key(iv1, iv3)).copied();
        let vrv = &mesh.vert_ring_vert;
        let (num1, num2, num3) = (
            vrv[iv1 as usize].len(),
            vrv[iv2 as usize].len(),
            vrv[iv3 as usize].len(),
        );
        // JS truthiness of the stored vertex index: a midpoint index is never 0.
        let (b1, b2, b3) = (
            val1.is_some_and(|v| v != 0),
            val2.is_some_and(|v| v != 0),
            val3.is_some_and(|v| v != 0),
        );
        let split = if b1 {
            if b2 {
                if b3 {
                    if num1 < num2 && num1 < num3 {
                        2
                    } else if num2 < num3 {
                        3
                    } else {
                        1
                    }
                } else if num1 < num3 {
                    2
                } else {
                    1
                }
            } else if b3 && num2 < num3 {
                3
            } else {
                1
            }
        } else if b2 {
            if b3 && num2 < num1 {
                3
            } else {
                2
            }
        } else if b3 {
            3
        } else {
            0
        };
        match split {
            1 => sub_fill_triangle(mesh, i_tri, iv1, iv2, iv3, val1.unwrap_or(0)),
            2 => sub_fill_triangle(mesh, i_tri, iv2, iv3, iv1, val2.unwrap_or(0)),
            3 => sub_fill_triangle(mesh, i_tri, iv3, iv1, iv2, val3.unwrap_or(0)),
            _ => continue,
        }
        i_tris_next.push(i_tri);
        i_tris_next.push(mesh.get_nb_triangles() as u32 - 1);
    }
    i_tris_next
}

fn half_edge_split(
    mesh: &mut SculptorMesh,
    sub: &mut SubData,
    i_tri: u32,
    iv1: u32,
    iv2: u32,
    iv3: u32,
) {
    let key = sub_edge_key(iv1, iv2);
    let mut is_new_vertex = false;
    let iv_mid = match sub.vertices_map.get(&key) {
        Some(&v) => v,
        None => {
            let v = mesh.get_nb_vertices() as u32;
            is_new_vertex = true;
            sub.vertices_map.insert(key, v);
            v
        }
    };

    mesh.vert_ring_vert[iv3 as usize].push(iv_mid);
    let mut id = i_tri as usize * 4;
    mesh.faces_abcd[id] = iv1;
    mesh.faces_abcd[id + 1] = iv_mid;
    mesh.faces_abcd[id + 2] = iv3;
    mesh.faces_abcd[id + 3] = TRI_INDEX;

    let i_new_tri = mesh.get_nb_triangles() as u32;
    id = i_new_tri as usize * 4;
    mesh.faces_abcd[id] = iv_mid;
    mesh.faces_abcd[id + 1] = iv2;
    mesh.faces_abcd[id + 2] = iv3;
    mesh.faces_abcd[id + 3] = TRI_INDEX;

    mesh.vert_ring_face[iv3 as usize].push(i_new_tri);
    replace_element(&mut mesh.vert_ring_face[iv2 as usize], i_tri, i_new_tri);
    let leaf = mesh
        .face_leaf
        .get(i_tri as usize)
        .copied()
        .unwrap_or(NO_CELL);
    set_face_leaf(mesh, i_new_tri as usize, leaf);
    let leaf_len = if leaf == NO_CELL {
        0
    } else {
        mesh.cells[leaf].i_faces.len()
    };
    mesh.face_pos_in_leaf[i_new_tri as usize] = leaf_len as u32;
    if leaf != NO_CELL {
        mesh.cells[leaf].i_faces.push(i_new_tri);
    }

    if !is_new_vertex {
        mesh.vert_ring_vert[iv_mid as usize].push(iv3);
        mesh.vert_ring_face[iv_mid as usize].extend_from_slice(&[i_tri, i_new_tri]);
        mesh.add_nb_face(1);
        return;
    }

    let (id1, id2) = (iv1 as usize * 3, iv2 as usize * 3);
    let v_ar = &mesh.vertices_xyz;
    let n_ar = &mesh.normals_xyz;
    let (v1x, v1y, v1z) = (rd(v_ar, id1), rd(v_ar, id1 + 1), rd(v_ar, id1 + 2));
    let (n1x, n1y, n1z) = (rd(n_ar, id1), rd(n_ar, id1 + 1), rd(n_ar, id1 + 2));
    let (v2x, v2y, v2z) = (rd(v_ar, id2), rd(v_ar, id2 + 1), rd(v_ar, id2 + 2));
    let (n2x, n2y, n2z) = (rd(n_ar, id2), rd(n_ar, id2 + 1), rd(n_ar, id2 + 2));

    let (n1n2x, n1n2y, n1n2z) = (n1x + n2x, n1y + n2y, n1z + n2z);
    let idm = iv_mid as usize * 3;
    mesh.normals_xyz[idm] = (n1n2x * 0.5) as f32;
    mesh.normals_xyz[idm + 1] = (n1n2y * 0.5) as f32;
    mesh.normals_xyz[idm + 2] = (n1n2z * 0.5) as f32;

    let (mut nn1x, mut nn1y, mut nn1z) = (n1x, n1y, n1z);
    let mut len = nn1x * nn1x + nn1y * nn1y + nn1z * nn1z;
    if len == 0.0 {
        nn1x = 1.0;
    } else {
        len = 1.0 / len.sqrt();
        nn1x *= len;
        nn1y *= len;
        nn1z *= len;
    }
    let (mut nn2x, mut nn2y, mut nn2z) = (n2x, n2y, n2z);
    len = nn2x * nn2x + nn2y * nn2y + nn2z * nn2z;
    if len == 0.0 {
        nn2x = 1.0;
    } else {
        len = 1.0 / len.sqrt();
        nn2x *= len;
        nn2y *= len;
        nn2z *= len;
    }

    let d = nn1x * nn2x + nn1y * nn2y + nn1z * nn2z;
    let angle = if d <= -1.0 {
        std::f64::consts::PI
    } else if d >= 1.0 {
        0.0
    } else {
        d.acos()
    };

    let (ex, ey, ez) = (v1x - v2x, v1y - v2y, v1z - v2z);
    let mut offset = angle * 0.12 * (ex * ex + ey * ey + ez * ez).sqrt();
    len = n1n2x * n1n2x + n1n2y * n1n2y + n1n2z * n1n2z;
    if len > 0.0 {
        offset /= len.sqrt();
    }
    if (ex * (nn1x - nn2x) + ey * (nn1y - nn2y) + ez * (nn1z - nn2z)) < 0.0 {
        offset = -offset;
    }
    mesh.vertices_xyz[idm] = ((v1x + v2x) * 0.5 + n1n2x * offset) as f32;
    mesh.vertices_xyz[idm + 1] = ((v1y + v2y) * 0.5 + n1n2y * offset) as f32;
    mesh.vertices_xyz[idm + 2] = ((v1z + v2z) * 0.5 + n1n2z * offset) as f32;

    set_ring(
        &mut mesh.vert_ring_vert,
        iv_mid as usize,
        vec![iv1, iv2, iv3],
    );
    set_ring(
        &mut mesh.vert_ring_face,
        iv_mid as usize,
        vec![i_tri, i_new_tri],
    );
    replace_element(&mut mesh.vert_ring_vert[iv1 as usize], iv2, iv_mid);
    replace_element(&mut mesh.vert_ring_vert[iv2 as usize], iv1, iv_mid);
    mesh.add_nb_vertice(1);
    mesh.add_nb_face(1);
}

fn sub_find_split(mesh: &SculptorMesh, sub: &SubData, i_tri: u32, check_inside_sphere: bool) -> u8 {
    let v_ar = &mesh.vertices_xyz;
    let f_ar = &mesh.faces_abcd;
    let id = i_tri as usize * 4;
    let (ind1, ind2, ind3) = (
        f_ar[id] as usize * 3,
        f_ar[id + 1] as usize * 3,
        f_ar[id + 2] as usize * 3,
    );
    let v1 = [rd(v_ar, ind1), rd(v_ar, ind1 + 1), rd(v_ar, ind1 + 2)];
    let v2 = [rd(v_ar, ind2), rd(v_ar, ind2 + 1), rd(v_ar, ind2 + 2)];
    let v3 = [rd(v_ar, ind3), rd(v_ar, ind3 + 1), rd(v_ar, ind3 + 2)];
    if check_inside_sphere && !triangle_inside_sphere(&sub.center, sub.radius2, &v1, &v2, &v3) {
        return 0;
    }
    let (length1, length2, length3) = (sqr_dist(&v1, &v2), sqr_dist(&v2, &v3), sqr_dist(&v1, &v3));
    if length1 > length2 && length1 > length3 {
        u8::from(length1 > sub.edge_max2)
    } else if length2 > length3 {
        if length2 > sub.edge_max2 {
            2
        } else {
            0
        }
    } else if length3 > sub.edge_max2 {
        3
    } else {
        0
    }
}

fn subdivide(mesh: &mut SculptorMesh, sub: &mut SubData, i_tris: Vec<u32>) -> Vec<u32> {
    let nb_verts_init = mesh.get_nb_vertices();
    let nb_tris_init = mesh.get_nb_triangles();
    sub.vertices_map.clear();

    let mut i_tris_subd = Vec::new();
    let mut split_arr = Vec::new();
    for &i_tri in &i_tris {
        let split_num = sub_find_split(mesh, sub, i_tri, true);
        if split_num == 0 {
            continue;
        }
        split_arr.push(split_num);
        i_tris_subd.push(i_tri);
    }

    if i_tris_subd.is_empty() {
        mesh.re_allocate_arrays(0);
        return i_tris;
    }

    if i_tris_subd.len() > 5 {
        i_tris_subd = mesh.expands_faces(&i_tris_subd, 3);
        split_arr.resize(i_tris_subd.len(), 0);
    }

    // Rust-only memory bound (see module doc).
    let growth = split_arr.len().saturating_mul(4);
    if mesh.get_nb_triangles().saturating_add(growth) > super::MAX_SCULPT_ELEMENTS
        || mesh.get_nb_vertices().saturating_add(growth) > super::MAX_SCULPT_ELEMENTS
    {
        mesh.re_allocate_arrays(0);
        return i_tris;
    }

    mesh.re_allocate_arrays(split_arr.len());
    for (i, &i_tri) in i_tris_subd.iter().enumerate() {
        let mut split_num = split_arr[i];
        if split_num == 0 {
            split_num = sub_find_split(mesh, sub, i_tri, false);
        }
        let ind = i_tri as usize * 4;
        let (f0, f1, f2) = (
            mesh.faces_abcd[ind],
            mesh.faces_abcd[ind + 1],
            mesh.faces_abcd[ind + 2],
        );
        match split_num {
            1 => half_edge_split(mesh, sub, i_tri, f0, f1, f2),
            2 => half_edge_split(mesh, sub, i_tri, f1, f2, f0),
            3 => half_edge_split(mesh, sub, i_tri, f2, f0, f1),
            _ => {}
        }
    }

    let nb_new_tris = mesh.get_nb_triangles() - nb_tris_init;
    let new_triangles: Vec<u32> = (0..nb_new_tris)
        .map(|i| (nb_tris_init + i) as u32)
        .collect();
    let mut new_triangles = mesh.expands_faces(&new_triangles, 1);

    let mut all_tris = i_tris;
    all_tris.extend_from_slice(&new_triangles);

    let tag_flag = mesh.next_tag_flag();
    let mut result_tris = Vec::with_capacity(all_tris.len());
    for &i_tri in &all_tris {
        let ftf = &mut mesh.faces_tag_flags[i_tri as usize];
        if *ftf == tag_flag {
            continue;
        }
        *ftf = tag_flag;
        result_tris.push(i_tri);
    }

    // Split neighboring faces to close subdivision cracks.
    let nb_triangles_old = mesh.get_nb_triangles();
    while !new_triangles.is_empty() {
        mesh.re_allocate_arrays(new_triangles.len());
        new_triangles = sub_fill_triangles(mesh, sub, &new_triangles);
    }

    let nb_new_tris = mesh.get_nb_triangles() - nb_triangles_old;
    result_tris.extend((0..nb_new_tris).map(|i| (nb_triangles_old + i) as u32));

    // Smooth neighboring vertices before updating sculpt flags.
    let nb_v_new = mesh.get_nb_vertices() - nb_verts_init;
    let v_new: Vec<u32> = (0..nb_v_new).map(|i| (nb_verts_init + i) as u32).collect();
    let v_new = mesh.expands_vertices(&v_new, 1);
    smooth_tangent_verts(mesh, &v_new[nb_v_new..], 1.0);

    let (cx, cy, cz) = (sub.center[0], sub.center[1], sub.center[2]);
    let sculpt_mask = mesh.get_sculpt_flag();
    for &ind in &v_new {
        let j = ind as usize * 3;
        let v_ar = &mesh.vertices_xyz;
        let (dx, dy, dz) = (rd(v_ar, j) - cx, rd(v_ar, j + 1) - cy, rd(v_ar, j + 2) - cz);
        mesh.vert_sculpt_flags[ind as usize] = if dx * dx + dy * dy + dz * dz < sub.radius2 {
            sculpt_mask
        } else {
            sculpt_mask - 1
        };
    }
    result_tris
}

/// `subdivisionPass`: repeats `subdivide` until the triangle count is stable.
pub fn subdivision_pass(
    mesh: &mut SculptorMesh,
    i_tris: Vec<u32>,
    center: &[f64; 3],
    radius2: f64,
    detail2: f64,
) -> Vec<u32> {
    let mut sub = SubData {
        center: *center,
        radius2,
        edge_max2: detail2,
        ..SubData::default()
    };
    let mut i_tris = i_tris;
    let mut nb_triangles = 0;
    while nb_triangles != mesh.get_nb_triangles() {
        nb_triangles = mesh.get_nb_triangles();
        i_tris = subdivide(mesh, &mut sub, i_tris);
    }
    i_tris
}

// Decimation

/// Mirrors the r188 `DecData` singleton.
#[derive(Default)]
struct DecData {
    i_tris_to_delete: Vec<u32>,
    i_verts_to_delete: Vec<u32>,
    i_verts_decimated: Vec<u32>,
}

fn has_at_least_three_common_elements(a: &[u32], b: &[u32]) -> bool {
    let (mut ai, mut bi, mut count) = (0, 0, 0);
    while ai < a.len() && bi < b.len() {
        if a[ai] < b[bi] {
            ai += 1;
        } else if a[ai] > b[bi] {
            bi += 1;
        } else {
            count += 1;
            if count == 3 {
                return true;
            }
            ai += 1;
            bi += 1;
        }
    }
    false
}

fn dec_delete_triangle(mesh: &mut SculptorMesh, dec: &mut DecData, i_tri: u32) {
    let t = i_tri as usize;
    let old_pos = mesh.face_pos_in_leaf[t] as usize;
    let leaf = mesh.face_leaf.get(t).copied().unwrap_or(NO_CELL);
    if leaf != NO_CELL {
        let i_tris_leaf = &mut mesh.cells[leaf].i_faces;
        if let Some(&last_tri) = i_tris_leaf.last() {
            if i_tri != last_tri {
                if old_pos < i_tris_leaf.len() {
                    i_tris_leaf[old_pos] = last_tri;
                }
                mesh.face_pos_in_leaf[last_tri as usize] = old_pos as u32;
            }
            i_tris_leaf.pop();
        }
    }

    let last_pos = mesh.get_nb_triangles() - 1;
    if last_pos == t {
        mesh.face_leaf.truncate(last_pos);
        mesh.add_nb_face(-1);
        return;
    }

    let id = last_pos * 4;
    let (iv1, iv2, iv3) = (
        mesh.faces_abcd[id],
        mesh.faces_abcd[id + 1],
        mesh.faces_abcd[id + 2],
    );
    for iv in [iv1, iv2, iv3] {
        replace_element(
            &mut mesh.vert_ring_face[iv as usize],
            last_pos as u32,
            i_tri,
        );
    }

    let leaf_last = mesh.face_leaf.get(last_pos).copied().unwrap_or(NO_CELL);
    let pil_last = mesh.face_pos_in_leaf[last_pos];
    if leaf_last != NO_CELL {
        if let Some(slot) = mesh.cells[leaf_last].i_faces.get_mut(pil_last as usize) {
            *slot = i_tri;
        }
    }
    set_face_leaf(mesh, t, leaf_last);
    mesh.face_pos_in_leaf[t] = pil_last;
    mesh.faces_tag_flags[t] = mesh.faces_tag_flags[last_pos];
    let j = t * 4;
    mesh.faces_abcd[j] = iv1;
    mesh.faces_abcd[j + 1] = iv2;
    mesh.faces_abcd[j + 2] = iv3;
    mesh.faces_abcd[j + 3] = TRI_INDEX;
    mesh.face_leaf.truncate(last_pos);
    dec.i_verts_decimated.extend_from_slice(&[iv1, iv2, iv3]);
    mesh.add_nb_face(-1);
}

fn dec_delete_vertex(mesh: &mut SculptorMesh, i_vert: u32) {
    let v = i_vert as usize;
    let last_pos = mesh.get_nb_vertices() - 1;
    if v == last_pos {
        mesh.vert_ring_vert.truncate(last_pos);
        mesh.vert_ring_face.truncate(last_pos);
        mesh.add_nb_vertice(-1);
        return;
    }

    let i_tris = mesh.vert_ring_face[last_pos].clone();
    let ring = mesh.vert_ring_vert[last_pos].clone();
    for &tri in &i_tris {
        let id = tri as usize * 4;
        let f = &mut mesh.faces_abcd;
        if f[id] as usize == last_pos {
            f[id] = i_vert;
        } else if f[id + 1] as usize == last_pos {
            f[id + 1] = i_vert;
        } else {
            f[id + 2] = i_vert;
        }
    }
    for &r in &ring {
        replace_element(
            &mut mesh.vert_ring_vert[r as usize],
            last_pos as u32,
            i_vert,
        );
    }

    mesh.vert_ring_vert[v] = mesh.vert_ring_vert[last_pos].clone();
    mesh.vert_ring_face[v] = mesh.vert_ring_face[last_pos].clone();
    mesh.vert_tag_flags[v] = mesh.vert_tag_flags[last_pos];
    mesh.vert_sculpt_flags[v] = mesh.vert_sculpt_flags[last_pos];
    let (id_last, id) = (last_pos * 3, v * 3);
    for k in 0..3 {
        mesh.vertices_xyz[id + k] = mesh.vertices_xyz[id_last + k];
        mesh.normals_xyz[id + k] = mesh.normals_xyz[id_last + k];
    }
    mesh.vert_ring_vert.truncate(last_pos);
    mesh.vert_ring_face.truncate(last_pos);
    mesh.add_nb_vertice(-1);
}

fn replace_in_face(f_ar: &mut [u32], tri: u32, from: u32, to: u32) {
    let id = tri as usize * 4;
    if f_ar[id] == from {
        f_ar[id] = to;
    } else if f_ar[id + 1] == from {
        f_ar[id + 1] = to;
    } else {
        f_ar[id + 2] = to;
    }
}

#[allow(clippy::too_many_arguments)]
fn dec_edge_collapse(
    mesh: &mut SculptorMesh,
    dec: &mut DecData,
    i_tri1: u32,
    i_tri2: u32,
    iv1: u32,
    iv2: u32,
    iv_opp1: u32,
    iv_opp2: u32,
    i_tris: &mut Vec<u32>,
) {
    let (v1, v2, o1, o2) = (
        iv1 as usize,
        iv2 as usize,
        iv_opp1 as usize,
        iv_opp2 as usize,
    );
    {
        let (vrv, vrf) = (&mesh.vert_ring_vert, &mesh.vert_ring_face);
        if vrv[v1].len() != vrf[v1].len() || vrv[v2].len() != vrf[v2].len() {
            return;
        }
        if vrv[o1].len() != vrf[o1].len() || vrv[o2].len() != vrf[o2].len() {
            return;
        }
        // A tetrahedron cannot collapse without leaving coincident triangles.
        // Check local valence to protect disconnected shells.
        if vrv[v1].len() == 3 && vrv[v2].len() == 3 {
            return;
        }
    }

    mesh.vert_ring_vert[v1].sort_unstable();
    mesh.vert_ring_vert[v2].sort_unstable();

    if has_at_least_three_common_elements(&mesh.vert_ring_vert[v1], &mesh.vert_ring_vert[v2]) {
        // Skip existing diagonals: a flip would leave four triangles sharing an edge.
        if mesh.vert_ring_vert[o1].contains(&iv_opp2) {
            return;
        }
        dec.i_verts_decimated.extend_from_slice(&[iv1, iv2]);
        remove_element(&mut mesh.vert_ring_face[v1], i_tri2);
        remove_element(&mut mesh.vert_ring_face[v2], i_tri1);
        mesh.vert_ring_face[o1].push(i_tri2);
        mesh.vert_ring_face[o2].push(i_tri1);
        replace_in_face(&mut mesh.faces_abcd, i_tri1, iv2, iv_opp2);
        replace_in_face(&mut mesh.faces_abcd, i_tri2, iv1, iv_opp1);
        mesh.compute_ring_vertices(v1);
        mesh.compute_ring_vertices(v2);
        mesh.compute_ring_vertices(o1);
        mesh.compute_ring_vertices(o2);
        mesh.mark_topology_changed();
        return;
    }

    dec.i_verts_decimated.extend_from_slice(&[iv1, iv2]);

    let (id, id2) = (v1 * 3, v2 * 3);
    let n_ar = &mesh.normals_xyz;
    let mut nx = rd(n_ar, id) + rd(n_ar, id2);
    let mut ny = rd(n_ar, id + 1) + rd(n_ar, id2 + 1);
    let mut nz = rd(n_ar, id + 2) + rd(n_ar, id2 + 2);
    let mut len = nx * nx + ny * ny + nz * nz;
    if len == 0.0 {
        nx = 1.0;
    } else {
        len = 1.0 / len.sqrt();
        nx *= len;
        ny *= len;
        nz *= len;
    }
    mesh.normals_xyz[id] = nx as f32;
    mesh.normals_xyz[id + 1] = ny as f32;
    mesh.normals_xyz[id + 2] = nz as f32;

    remove_element(&mut mesh.vert_ring_face[v1], i_tri1);
    remove_element(&mut mesh.vert_ring_face[v1], i_tri2);
    remove_element(&mut mesh.vert_ring_face[v2], i_tri1);
    remove_element(&mut mesh.vert_ring_face[v2], i_tri2);
    remove_element(&mut mesh.vert_ring_face[o1], i_tri1);
    remove_element(&mut mesh.vert_ring_face[o2], i_tri2);

    let tris2 = mesh.vert_ring_face[v2].clone();
    for &tri2 in &tris2 {
        mesh.vert_ring_face[v1].push(tri2);
        replace_in_face(&mut mesh.faces_abcd, tri2, iv2, iv1);
    }
    let ring2 = mesh.vert_ring_vert[v2].clone();
    mesh.vert_ring_vert[v1].extend_from_slice(&ring2);

    mesh.compute_ring_vertices(v1);

    // Project the neighbor average onto the tangent plane.
    let (mut mean_x, mut mean_y, mut mean_z) = (0f64, 0f64, 0f64);
    let nb_ring1 = mesh.vert_ring_vert[v1].len();
    for i in 0..nb_ring1 {
        let Some(&iv_ring) = mesh.vert_ring_vert[v1].get(i) else {
            break;
        };
        mesh.compute_ring_vertices(iv_ring as usize);
        let ivr3 = iv_ring as usize * 3;
        let v_ar = &mesh.vertices_xyz;
        mean_x += rd(v_ar, ivr3);
        mean_y += rd(v_ar, ivr3 + 1);
        mean_z += rd(v_ar, ivr3 + 2);
    }
    let n = nb_ring1 as f64;
    mean_x /= n;
    mean_y /= n;
    mean_z /= n;
    let v_ar = &mesh.vertices_xyz;
    let dot_n = nx * (mean_x - rd(v_ar, id))
        + ny * (mean_y - rd(v_ar, id + 1))
        + nz * (mean_z - rd(v_ar, id + 2));
    mesh.vertices_xyz[id] = (mean_x - nx * dot_n) as f32;
    mesh.vertices_xyz[id + 1] = (mean_y - ny * dot_n) as f32;
    mesh.vertices_xyz[id + 2] = (mean_z - nz * dot_n) as f32;

    mesh.vert_tag_flags[v2] = -1;
    mesh.faces_tag_flags[i_tri1 as usize] = -1;
    mesh.faces_tag_flags[i_tri2 as usize] = -1;
    dec.i_verts_to_delete.push(iv2);
    dec.i_tris_to_delete.extend_from_slice(&[i_tri1, i_tri2]);

    i_tris.extend_from_slice(&mesh.vert_ring_face[v1]);
}

fn dec_decimate_triangles(
    mesh: &mut SculptorMesh,
    dec: &mut DecData,
    i_tri1: u32,
    i_tri2: Option<u32>,
    i_tris: &mut Vec<u32>,
) {
    let Some(i_tri2) = i_tri2 else { return };
    let f_ar = &mesh.faces_abcd;
    let (id1, id2) = (i_tri1 as usize * 4, i_tri2 as usize * 4);
    let (iv11, iv21, iv31) = (f_ar[id1], f_ar[id1 + 1], f_ar[id1 + 2]);
    let (iv12, iv22, iv32) = (f_ar[id2], f_ar[id2 + 1], f_ar[id2 + 2]);
    let (a, b, c, d) = if iv11 == iv12 {
        if iv21 == iv32 {
            (iv11, iv21, iv31, iv22)
        } else {
            (iv11, iv31, iv21, iv32)
        }
    } else if iv11 == iv22 {
        if iv21 == iv12 {
            (iv11, iv21, iv31, iv32)
        } else {
            (iv11, iv31, iv21, iv12)
        }
    } else if iv11 == iv32 {
        if iv21 == iv22 {
            (iv11, iv21, iv31, iv12)
        } else {
            (iv11, iv31, iv21, iv22)
        }
    } else if iv21 == iv12 {
        (iv31, iv21, iv11, iv22)
    } else if iv21 == iv22 {
        (iv31, iv21, iv11, iv32)
    } else {
        (iv31, iv21, iv11, iv12)
    };
    dec_edge_collapse(mesh, dec, i_tri1, i_tri2, a, b, c, d, i_tris);
}

fn dec_find_opposite_triangle(mesh: &SculptorMesh, i_tri: u32, iv1: u32, iv2: u32) -> Option<u32> {
    let i_tris1 = &mesh.vert_ring_face[iv1 as usize];
    let i_tris2 = &mesh.vert_ring_face[iv2 as usize];
    let mut count = 0;
    let mut opposite = None;
    for &candidate in i_tris1 {
        if i_tris2.contains(&candidate) {
            count += 1;
            if candidate != i_tri {
                opposite = Some(candidate);
            }
        }
    }
    if count == 2 {
        opposite
    } else {
        None
    }
}

/// `decimationPass`: collapses edges shorter than `detail2` (scaled by the
/// falloff) around `center`.
pub fn decimation_pass(
    mesh: &mut SculptorMesh,
    i_tris: &[u32],
    center: &[f64; 3],
    radius2: f64,
    detail2: f64,
) -> Vec<u32> {
    let mut dec = DecData::default();
    decimate(mesh, &mut dec, i_tris, center, radius2, detail2)
}

fn decimate(
    mesh: &mut SculptorMesh,
    dec: &mut DecData,
    i_tris: &[u32],
    center: &[f64; 3],
    radius2: f64,
    detail2: f64,
) -> Vec<u32> {
    let radius = radius2.sqrt();
    let (cenx, ceny, cenz) = (center[0], center[1], center[2]);
    let mut dyn_arr = i_tris.to_vec();

    let mut i = 0;
    while i < dyn_arr.len() {
        let i_tri = dyn_arr[i];
        i += 1;
        if mesh.faces_tag_flags[i_tri as usize] < 0 {
            continue;
        }
        let id = i_tri as usize * 4;
        let (iv1, iv2, iv3) = (
            mesh.faces_abcd[id],
            mesh.faces_abcd[id + 1],
            mesh.faces_abcd[id + 2],
        );
        let (ind1, ind2, ind3) = (iv1 as usize * 3, iv2 as usize * 3, iv3 as usize * 3);
        let v_ar = &mesh.vertices_xyz;
        let (v1x, v1y, v1z) = (rd(v_ar, ind1), rd(v_ar, ind1 + 1), rd(v_ar, ind1 + 2));
        let (v2x, v2y, v2z) = (rd(v_ar, ind2), rd(v_ar, ind2 + 1), rd(v_ar, ind2 + 2));
        let (v3x, v3y, v3z) = (rd(v_ar, ind3), rd(v_ar, ind3 + 1), rd(v_ar, ind3 + 2));

        let mut dx = (v1x + v2x + v3x) / 3.0 - cenx;
        let mut dy = (v1y + v2y + v3y) / 3.0 - ceny;
        let mut dz = (v1z + v2z + v3z) / 3.0 - cenz;
        let mut fall_off = dx * dx + dy * dy + dz * dz;
        if fall_off < radius2 {
            fall_off = 1.0;
        } else if fall_off < radius2 * 2.0 {
            fall_off = (fall_off.sqrt() - radius) / (radius * std::f64::consts::SQRT_2 - radius);
            let f2 = fall_off * fall_off;
            fall_off = 3.0 * f2 * f2 - 4.0 * f2 * fall_off + 1.0;
        } else {
            continue;
        }

        dx = v2x - v1x;
        dy = v2y - v1y;
        dz = v2z - v1z;
        let len1 = dx * dx + dy * dy + dz * dz;
        dx = v2x - v3x;
        dy = v2y - v3y;
        dz = v2z - v3z;
        let len2 = dx * dx + dy * dy + dz * dz;
        dx = v1x - v3x;
        dy = v1y - v3y;
        dz = v1z - v3z;
        let len3 = dx * dx + dy * dy + dz * dz;

        if len1 < len2 && len1 < len3 {
            if len1 < detail2 * fall_off {
                let opp = dec_find_opposite_triangle(mesh, i_tri, iv1, iv2);
                dec_decimate_triangles(mesh, dec, i_tri, opp, &mut dyn_arr);
            }
        } else if len2 < len3 {
            if len2 < detail2 * fall_off {
                let opp = dec_find_opposite_triangle(mesh, i_tri, iv2, iv3);
                dec_decimate_triangles(mesh, dec, i_tri, opp, &mut dyn_arr);
            }
        } else if len3 < detail2 * fall_off {
            let opp = dec_find_opposite_triangle(mesh, i_tri, iv1, iv3);
            dec_decimate_triangles(mesh, dec, i_tri, opp, &mut dyn_arr);
        }
    }

    // Delete highest indices first so swaps preserve pending deletion indices.
    tidy(&mut dec.i_tris_to_delete);
    let tris_to_delete = std::mem::take(&mut dec.i_tris_to_delete);
    for &t in tris_to_delete.iter().rev() {
        dec_delete_triangle(mesh, dec, t);
    }
    tidy(&mut dec.i_verts_to_delete);
    let verts_to_delete = std::mem::take(&mut dec.i_verts_to_delete);
    for &v in verts_to_delete.iter().rev() {
        dec_delete_vertex(mesh, v);
    }

    let nb_vertices = mesh.get_nb_vertices();
    let mut tag_flag = mesh.next_tag_flag();
    let mut valid_vertices = Vec::with_capacity(dec.i_verts_decimated.len());
    for &iv in &dec.i_verts_decimated {
        if iv as usize >= nb_vertices || mesh.vert_tag_flags[iv as usize] == tag_flag {
            continue;
        }
        mesh.vert_tag_flags[iv as usize] = tag_flag;
        valid_vertices.push(iv);
    }

    let new_tris = mesh.get_faces_from_vertices(&valid_vertices);
    tag_flag = mesh.next_tag_flag();
    let nb_triangles = mesh.get_nb_triangles();
    let mut valid_tris = Vec::with_capacity(dyn_arr.len() + new_tris.len());
    for &t in dyn_arr.iter().chain(new_tris.iter()) {
        if t as usize >= nb_triangles || mesh.faces_tag_flags[t as usize] == tag_flag {
            continue;
        }
        mesh.faces_tag_flags[t as usize] = tag_flag;
        valid_tris.push(t);
    }
    valid_tris
}

// Tool helpers

/// `laplacianSmooth`: ring average (boundary vertices average boundary
/// neighbours only) written to `smooth_verts`, rounded to `f32`.
pub fn laplacian_smooth(
    mesh: &SculptorMesh,
    i_verts: &[u32],
    smooth_verts: &mut [f32],
    v_field: Option<&[f32]>,
) {
    let vrings = &mesh.vert_ring_vert;
    let vert_on_edge = &mesh.vert_on_edge;
    let v_ar = v_field.unwrap_or(&mesh.vertices_xyz);
    for (i, &idu) in i_verts.iter().enumerate() {
        let i3 = i * 3;
        let id = idu as usize;
        let ring = &vrings[id];
        let vcount = ring.len();
        if vcount <= 2 {
            let idv = id * 3;
            smooth_verts[i3] = v_ar[idv];
            smooth_verts[i3 + 1] = v_ar[idv + 1];
            smooth_verts[i3 + 2] = v_ar[idv + 2];
            continue;
        }
        let (mut avx, mut avy, mut avz) = (0f64, 0f64, 0f64);
        if vert_on_edge[id] == 1 {
            let mut nb_vert_edge = 0u32;
            for &idv in ring {
                if vert_on_edge[idv as usize] == 1 {
                    let idv3 = idv as usize * 3;
                    avx += rd(v_ar, idv3);
                    avy += rd(v_ar, idv3 + 1);
                    avz += rd(v_ar, idv3 + 2);
                    nb_vert_edge += 1;
                }
            }
            if nb_vert_edge >= 2 {
                let n = nb_vert_edge as f64;
                smooth_verts[i3] = (avx / n) as f32;
                smooth_verts[i3 + 1] = (avy / n) as f32;
                smooth_verts[i3 + 2] = (avz / n) as f32;
                continue;
            }
            avx = 0.0;
            avy = 0.0;
            avz = 0.0;
        }
        for &r in ring {
            let idv = r as usize * 3;
            avx += rd(v_ar, idv);
            avy += rd(v_ar, idv + 1);
            avz += rd(v_ar, idv + 2);
        }
        let n = vcount as f64;
        smooth_verts[i3] = (avx / n) as f32;
        smooth_verts[i3 + 1] = (avy / n) as f32;
        smooth_verts[i3 + 2] = (avz / n) as f32;
    }
}

/// `smoothTangentVerts`: Laplacian smoothing projected onto the tangent plane.
pub fn smooth_tangent_verts(mesh: &mut SculptorMesh, i_verts: &[u32], strength: f64) {
    let intensity = strength.min(1.0);
    let mut smooth_verts = vec![0f32; i_verts.len() * 3];
    laplacian_smooth(mesh, i_verts, &mut smooth_verts, None);
    for (i, &v) in i_verts.iter().enumerate() {
        let ind = v as usize * 3;
        let v_ar = &mesh.vertices_xyz;
        let n_ar = &mesh.normals_xyz;
        let (vx, vy, vz) = (rd(v_ar, ind), rd(v_ar, ind + 1), rd(v_ar, ind + 2));
        let (mut nx, mut ny, mut nz) = (rd(n_ar, ind), rd(n_ar, ind + 1), rd(n_ar, ind + 2));
        let mut len = nx * nx + ny * ny + nz * nz;
        if len == 0.0 {
            continue;
        }
        len = 1.0 / len.sqrt();
        nx *= len;
        ny *= len;
        nz *= len;
        let i3 = i * 3;
        let (smx, smy, smz) = (
            smooth_verts[i3] as f64,
            smooth_verts[i3 + 1] as f64,
            smooth_verts[i3 + 2] as f64,
        );
        let d = nx * (smx - vx) + ny * (smy - vy) + nz * (smz - vz);
        mesh.vertices_xyz[ind] = (vx + (smx - nx * d - vx) * intensity) as f32;
        mesh.vertices_xyz[ind + 1] = (vy + (smy - ny * d - vy) * intensity) as f32;
        mesh.vertices_xyz[ind + 2] = (vz + (smz - nz * d - vz) * intensity) as f32;
    }
}

/// `getFrontVertices`: vertices whose normal faces against `eye_dir`.
pub fn get_front_vertices(
    mesh: &SculptorMesh,
    i_verts_in_radius: &[u32],
    eye_dir: &[f64; 3],
) -> Vec<u32> {
    let n_ar = &mesh.normals_xyz;
    let (ex, ey, ez) = (eye_dir[0], eye_dir[1], eye_dir[2]);
    i_verts_in_radius
        .iter()
        .copied()
        .filter(|&id| {
            let j = id as usize * 3;
            rd(n_ar, j) * ex + rd(n_ar, j + 1) * ey + rd(n_ar, j + 2) * ez <= 0.0
        })
        .collect()
}

/// `areaNormal`: normalized sum of vertex normals, `None` when zero.
pub fn area_normal(mesh: &SculptorMesh, i_verts: &[u32]) -> Option<[f64; 3]> {
    let n_ar = &mesh.normals_xyz;
    let (mut anx, mut any, mut anz) = (0f64, 0f64, 0f64);
    for &v in i_verts {
        let ind = v as usize * 3;
        anx += rd(n_ar, ind);
        any += rd(n_ar, ind + 1);
        anz += rd(n_ar, ind + 2);
    }
    let len = (anx * anx + any * any + anz * anz).sqrt();
    if len == 0.0 {
        return None;
    }
    let inv = 1.0 / len;
    Some([anx * inv, any * inv, anz * inv])
}

/// `areaCenter`: mean vertex position (NaN for an empty list, as in JS).
pub fn area_center(mesh: &SculptorMesh, i_verts: &[u32]) -> [f64; 3] {
    let v_ar = &mesh.vertices_xyz;
    let (mut ax, mut ay, mut az) = (0f64, 0f64, 0f64);
    for &v in i_verts {
        let ind = v as usize * 3;
        ax += rd(v_ar, ind);
        ay += rd(v_ar, ind + 1);
        az += rd(v_ar, ind + 2);
    }
    let acc = i_verts.len() as f64;
    [ax / acc, ay / acc, az / acc]
}

fn add_f32(a: &mut [f32], i: usize, d: f64) {
    a[i] = (a[i] as f64 + d) as f32;
}

// Tools

/// `toolBrush`: offsets along `a_normal` with the polynomial falloff.
pub fn tool_brush(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    a_normal: &[f64; 3],
    center: &[f64; 3],
    radius_sq: f64,
    strength: f64,
    negative: bool,
) {
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    let mut deform = strength * radius * 0.1;
    if negative {
        deform = -deform;
    }
    for &v in i_verts {
        let ind = v as usize * 3;
        let (dx, dy, dz) = (
            rd(v_ar, ind) - center[0],
            rd(v_ar, ind + 1) - center[1],
            rd(v_ar, ind + 2) - center[2],
        );
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        if dist >= 1.0 {
            continue;
        }
        let fall_off = falloff(dist) * deform;
        add_f32(v_ar, ind, a_normal[0] * fall_off);
        add_f32(v_ar, ind + 1, a_normal[1] * fall_off);
        add_f32(v_ar, ind + 2, a_normal[2] * fall_off);
    }
}

/// `toolFlatten`: pulls vertices on one side of the plane (`a_center2`,
/// `a_normal`) onto it.
#[allow(clippy::too_many_arguments)]
pub fn tool_flatten(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    a_normal: &[f64; 3],
    a_center2: &[f64; 3],
    center: &[f64; 3],
    radius_sq: f64,
    strength: f64,
    negative: bool,
) {
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    let (anx, any, anz) = (a_normal[0], a_normal[1], a_normal[2]);
    let comp = if negative { -1.0 } else { 1.0 };
    for &v in i_verts {
        let ind = v as usize * 3;
        let (vx, vy, vz) = (rd(v_ar, ind), rd(v_ar, ind + 1), rd(v_ar, ind + 2));
        let dist_to_plane =
            (vx - a_center2[0]) * anx + (vy - a_center2[1]) * any + (vz - a_center2[2]) * anz;
        if dist_to_plane * comp > 0.0 {
            continue;
        }
        let (dx, dy, dz) = (vx - center[0], vy - center[1], vz - center[2]);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        if dist >= 1.0 {
            continue;
        }
        let fall_off = falloff(dist) * dist_to_plane * strength;
        add_f32(v_ar, ind, -(anx * fall_off));
        add_f32(v_ar, ind + 1, -(any * fall_off));
        add_f32(v_ar, ind + 2, -(anz * fall_off));
    }
}

/// `toolInflate`: offsets along each vertex normal.
pub fn tool_inflate(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    center: &[f64; 3],
    radius_sq: f64,
    strength: f64,
    negative: bool,
) {
    let n_ar = &mesh.normals_xyz;
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    let mut deform = strength * radius * 0.1;
    if negative {
        deform = -deform;
    }
    for &v in i_verts {
        let ind = v as usize * 3;
        let (dx, dy, dz) = (
            rd(v_ar, ind) - center[0],
            rd(v_ar, ind + 1) - center[1],
            rd(v_ar, ind + 2) - center[2],
        );
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        if dist >= 1.0 {
            continue;
        }
        let mut fall_off = falloff(dist) * deform;
        let (nx, ny, nz) = (rd(n_ar, ind), rd(n_ar, ind + 1), rd(n_ar, ind + 2));
        let n_len = (nx * nx + ny * ny + nz * nz).sqrt();
        if n_len > 0.0 {
            fall_off /= n_len;
        }
        add_f32(v_ar, ind, nx * fall_off);
        add_f32(v_ar, ind + 1, ny * fall_off);
        add_f32(v_ar, ind + 2, nz * fall_off);
    }
}

/// `toolSmooth`: blends towards the Laplacian average.
pub fn tool_smooth(mesh: &mut SculptorMesh, i_verts: &[u32], strength: f64) {
    let intensity = strength.min(1.0);
    let int_comp = 1.0 - intensity;
    let mut smooth_verts = vec![0f32; i_verts.len() * 3];
    laplacian_smooth(mesh, i_verts, &mut smooth_verts, None);
    let v_ar = &mut mesh.vertices_xyz;
    for (i, &v) in i_verts.iter().enumerate() {
        let ind = v as usize * 3;
        let i3 = i * 3;
        for k in 0..3 {
            v_ar[ind + k] =
                (rd(v_ar, ind + k) * int_comp + smooth_verts[i3 + k] as f64 * intensity) as f32;
        }
    }
}

/// `toolPinch`: pulls vertices towards `center` (no radius cut-off, as in JS).
pub fn tool_pinch(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    center: &[f64; 3],
    radius_sq: f64,
    strength: f64,
    negative: bool,
) {
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    let mut deform = strength * 0.05;
    if negative {
        deform = -deform;
    }
    for &v in i_verts {
        let ind = v as usize * 3;
        let (vx, vy, vz) = (rd(v_ar, ind), rd(v_ar, ind + 1), rd(v_ar, ind + 2));
        let (dx, dy, dz) = (center[0] - vx, center[1] - vy, center[2] - vz);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        let fall_off = falloff(dist) * deform;
        v_ar[ind] = (vx + dx * fall_off) as f32;
        v_ar[ind + 1] = (vy + dy * fall_off) as f32;
        v_ar[ind + 2] = (vz + dz * fall_off) as f32;
    }
}

/// `toolCrease`: pinch plus a sharp brush along `a_normal`.
#[allow(clippy::too_many_arguments)]
pub fn tool_crease(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    a_normal: &[f64; 3],
    center: &[f64; 3],
    radius_sq: f64,
    strength: f64,
    negative: bool,
) {
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    let (anx, any, anz) = (a_normal[0], a_normal[1], a_normal[2]);
    let deform = strength * 0.07;
    let mut brush_factor = deform * radius;
    if negative {
        brush_factor = -brush_factor;
    }
    for &v in i_verts {
        let ind = v as usize * 3;
        let (dx, dy, dz) = (
            center[0] - rd(v_ar, ind),
            center[1] - rd(v_ar, ind + 1),
            center[2] - rd(v_ar, ind + 2),
        );
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        if dist >= 1.0 {
            continue;
        }
        let (vx, vy, vz) = (rd(v_ar, ind), rd(v_ar, ind + 1), rd(v_ar, ind + 2));
        let fall_off = falloff(dist);
        let brush_mod = fall_off.powi(5) * brush_factor;
        let pinch_f = fall_off * deform;
        v_ar[ind] = (vx + dx * pinch_f + anx * brush_mod) as f32;
        v_ar[ind + 1] = (vy + dy * pinch_f + any * brush_mod) as f32;
        v_ar[ind + 2] = (vz + dz * pinch_f + anz * brush_mod) as f32;
    }
}

/// `toolDrag`: moves vertices by `drag_dir` with the falloff (no cut-off).
pub fn tool_drag(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    center: &[f64; 3],
    radius_sq: f64,
    drag_dir: &[f64; 3],
) {
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    for &v in i_verts {
        let ind = v as usize * 3;
        let (vx, vy, vz) = (rd(v_ar, ind), rd(v_ar, ind + 1), rd(v_ar, ind + 2));
        let (dx, dy, dz) = (vx - center[0], vy - center[1], vz - center[2]);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        let fall_off = falloff(dist);
        v_ar[ind] = (vx + drag_dir[0] * fall_off) as f32;
        v_ar[ind + 1] = (vy + drag_dir[1] * fall_off) as f32;
        v_ar[ind + 2] = (vz + drag_dir[2] * fall_off) as f32;
    }
}

/// `toolScale`: scales around `center` by `delta_scale * 0.01` with the falloff.
pub fn tool_scale(
    mesh: &mut SculptorMesh,
    i_verts: &[u32],
    center: &[f64; 3],
    radius_sq: f64,
    delta_scale: f64,
) {
    let v_ar = &mut mesh.vertices_xyz;
    let radius = radius_sq.sqrt();
    let scale = delta_scale * 0.01;
    for &v in i_verts {
        let ind = v as usize * 3;
        let (vx, vy, vz) = (rd(v_ar, ind), rd(v_ar, ind + 1), rd(v_ar, ind + 2));
        let (dx, dy, dz) = (vx - center[0], vy - center[1], vz - center[2]);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt() / radius;
        let fall_off = falloff(dist) * scale;
        v_ar[ind] = (vx + dx * fall_off) as f32;
        v_ar[ind + 1] = (vy + dy * fall_off) as f32;
        v_ar[ind + 2] = (vz + dz * fall_off) as f32;
    }
}
