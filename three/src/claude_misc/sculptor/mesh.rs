//! Port of r188 `examples/jsm/misc/SculptorMesh.js` (adapted from SculptGL, MIT;
//! see the parent module for the notice): welded triangle topology, per-face
//! bounds/normals and a loose octree.
//!
//! Storage mirrors the JS typed arrays: positions, normals and face data are
//! `Vec<f32>` (Float32Array), indices `Vec<u32>`, flags `Vec<i32>`; every value
//! is read into `f64` for arithmetic and rounded back on store, as JS does. Array
//! lengths are capacities, grown by [`SculptorMesh::re_allocate_arrays`] exactly
//! like `_resizeArray` (new length `2 * required`).
//!
//! Deviations:
//! - `OctreeCell` objects live in an arena (`Vec<OctreeCell>`) addressed by index;
//!   `_parent`/`_children`/`_faceLeaf` hold indices. Cells dropped by
//!   `pruneIfPossible` are recycled only after `balanceOctree` finishes (so no
//!   queued index is reused mid-loop); `_computeOctree` clears the arena.
//! - The shared `OCTREE_STACK` is a local `Vec` with identical push/pop order.
//! - `getMemory` views are owned `Vec`s (see `utils`).
//! - Index values are `u32` and always integers, so the JS `Number.isInteger` and
//!   normalized/itemSize index checks reduce to a bounds check.

use super::utils::{MAX_FLAG, TRI_INDEX};
use super::SculptorError;
use crate::BufferGeometryData;
use std::collections::HashMap;

/// `OCTREE_MAX_DEPTH`.
pub const OCTREE_MAX_DEPTH: u32 = 8;
/// `OCTREE_MAX_FACES`.
pub const OCTREE_MAX_FACES: usize = 100;
const RELATIVE_WELD_TOLERANCE: f64 = 1e-7;
/// Sentinel for "no octree cell" (`null`/`undefined` in JS).
pub const NO_CELL: usize = usize::MAX;

/// ECMAScript `ToInt32`, used by `Math.imul` on the cell coordinates.
fn to_int32(v: f64) -> u32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(4_294_967_296.0) as u64 as u32
}

fn hash_position(x: f64, y: f64, z: f64) -> u32 {
    let mut hash = to_int32(x).wrapping_mul(0x85eb_ca6b);
    hash = (hash ^ (hash >> 13) ^ to_int32(y)).wrapping_mul(0xc2b2_ae35);
    hash = (hash ^ (hash >> 16) ^ to_int32(z)).wrapping_mul(0x27d4_eb2d);
    hash ^ (hash >> 15)
}

fn reset_tag_flags(flags: &mut [i32], active_count: usize) {
    let active = active_count.min(flags.len());
    for f in &mut flags[..active] {
        if *f >= 0 {
            *f = 0;
        }
    }
    for f in &mut flags[active..] {
        *f = 0;
    }
}

struct SourceElements {
    element_count: usize,
    source_indices: Option<Vec<u32>>,
    referenced_vertices: Option<Vec<u8>>,
}

fn read_source_elements(
    index: Option<&[u32]>,
    source_vertex_count: usize,
) -> Result<SourceElements, SculptorError> {
    let element_count = index.map_or(source_vertex_count, <[u32]>::len);
    if element_count == 0 || !element_count.is_multiple_of(3) {
        return Err(SculptorError::Malformed("SculptorMesh: The geometry must contain triangles with a complete, non-empty element list."));
    }
    let Some(index) = index else {
        return Ok(SourceElements {
            element_count,
            source_indices: None,
            referenced_vertices: None,
        });
    };
    let mut referenced_vertices = vec![0u8; source_vertex_count];
    for &source_index in index {
        let Some(slot) = referenced_vertices.get_mut(source_index as usize) else {
            return Err(SculptorError::Malformed(
                "SculptorMesh: Triangle indices must reference valid positions.",
            ));
        };
        *slot = 1;
    }
    Ok(SourceElements {
        element_count,
        source_indices: Some(index.to_vec()),
        referenced_vertices: Some(referenced_vertices),
    })
}

fn read_source_positions(
    position: &crate::AttributeData,
    referenced_vertices: Option<&[u8]>,
) -> Result<(Vec<f32>, [f64; 6]), SculptorError> {
    let source_vertex_count = position.count();
    let mut positions = vec![0f32; source_vertex_count * 3];
    let (mut min_x, mut min_y, mut min_z) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y, mut max_z) =
        (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let read = |i: usize, c: usize| {
        position.get_component(i, c).map_err(|_| {
            SculptorError::Malformed("SculptorMesh: The position attribute must be CPU-accessible.")
        })
    };
    for i in 0..source_vertex_count {
        if referenced_vertices.is_some_and(|r| r[i] == 0) {
            continue;
        }
        let (source_x, source_y, source_z) = (read(i, 0)?, read(i, 1)?, read(i, 2)?);
        if !source_x.is_finite() || !source_y.is_finite() || !source_z.is_finite() {
            return Err(SculptorError::Malformed(
                "SculptorMesh: Position values must be finite.",
            ));
        }
        let (x, y, z) = (source_x as f32, source_y as f32, source_z as f32);
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err(SculptorError::Malformed(
                "SculptorMesh: Position values must fit in Float32 storage.",
            ));
        }
        let offset = i * 3;
        positions[offset] = x;
        positions[offset + 1] = y;
        positions[offset + 2] = z;
        let (x, y, z) = (x as f64, y as f64, z as f64);
        if x < min_x {
            min_x = x;
        }
        if y < min_y {
            min_y = y;
        }
        if z < min_z {
            min_z = z;
        }
        if x > max_x {
            max_x = x;
        }
        if y > max_y {
            max_y = y;
        }
        if z > max_z {
            max_z = z;
        }
    }
    Ok((positions, [min_x, min_y, min_z, max_x, max_y, max_z]))
}

fn weld_positions(
    source_positions: &[f32],
    referenced_vertices: Option<&[u8]>,
    bounds: &[f64; 6],
) -> (Vec<f64>, Vec<u32>) {
    let source_vertex_count = source_positions.len() / 3;
    let extent = (bounds[3] - bounds[0])
        .max(bounds[4] - bounds[1])
        .max(bounds[5] - bounds[2]);
    let tolerance = extent * RELATIVE_WELD_TOLERANCE;
    let tolerance_squared = tolerance * tolerance;
    // Cells twice the weld radius only need the current and nearest neighboring
    // cell in each dimension. Exact distances resolve spatial-hash collisions.
    let inverse_cell_size = if tolerance > 0.0 {
        0.5 / tolerance
    } else {
        0.0
    };
    let mut cell_heads: HashMap<u32, u32> = HashMap::new();
    let mut next_hash_entry: Vec<Option<u32>> = Vec::new();
    let mut merged_positions: Vec<f64> = Vec::new();
    let mut vertex_map = vec![0u32; source_vertex_count];
    let search_cell_count = if inverse_cell_size > 0.0 { 2 } else { 1 };

    for i in 0..source_vertex_count {
        if referenced_vertices.is_some_and(|r| r[i] == 0) {
            continue;
        }
        let offset = i * 3;
        let x = source_positions[offset] as f64;
        let y = source_positions[offset + 1] as f64;
        let z = source_positions[offset + 2] as f64;
        let grid_x = (x - bounds[0]) * inverse_cell_size;
        let grid_y = (y - bounds[1]) * inverse_cell_size;
        let grid_z = (z - bounds[2]) * inverse_cell_size;
        let cell_x = grid_x.floor();
        let cell_y = grid_y.floor();
        let cell_z = grid_z.floor();
        let neighbor_x = cell_x + if grid_x - cell_x < 0.5 { -1.0 } else { 1.0 };
        let neighbor_y = cell_y + if grid_y - cell_y < 0.5 { -1.0 } else { 1.0 };
        let neighbor_z = cell_z + if grid_z - cell_z < 0.5 { -1.0 } else { 1.0 };
        let mut merged_index: Option<u32> = None;
        let mut closest_distance_squared = f64::INFINITY;

        'search_cells: for iz in 0..search_cell_count {
            let search_z = if iz == 0 { cell_z } else { neighbor_z };
            for iy in 0..search_cell_count {
                let search_y = if iy == 0 { cell_y } else { neighbor_y };
                for ix in 0..search_cell_count {
                    let search_x = if ix == 0 { cell_x } else { neighbor_x };
                    let mut candidate = cell_heads
                        .get(&hash_position(search_x, search_y, search_z))
                        .copied();
                    while let Some(c) = candidate {
                        let candidate_offset = c as usize * 3;
                        let dx = merged_positions[candidate_offset] - x;
                        let dy = merged_positions[candidate_offset + 1] - y;
                        let dz = merged_positions[candidate_offset + 2] - z;
                        let distance_squared = dx * dx + dy * dy + dz * dz;
                        if distance_squared == 0.0 {
                            merged_index = Some(c);
                            break 'search_cells;
                        }
                        if distance_squared <= tolerance_squared
                            && distance_squared < closest_distance_squared
                        {
                            merged_index = Some(c);
                            closest_distance_squared = distance_squared;
                        }
                        candidate = next_hash_entry.get(c as usize).copied().flatten();
                    }
                }
            }
        }

        let merged = match merged_index {
            Some(m) => m,
            None => {
                let m = (merged_positions.len() / 3) as u32;
                let hash = hash_position(cell_x, cell_y, cell_z);
                next_hash_entry.push(cell_heads.get(&hash).copied());
                cell_heads.insert(hash, m);
                merged_positions.extend_from_slice(&[x, y, z]);
                m
            }
        };
        vertex_map[i] = merged;
    }
    (merged_positions, vertex_map)
}

fn build_triangle_buffers(
    element_count: usize,
    source_indices: Option<&[u32]>,
    vertex_map: &[u32],
    positions: &[f64],
) -> Result<(Vec<u32>, Vec<u32>), SculptorError> {
    let triangle_count = element_count / 3;
    let mut faces = vec![0u32; triangle_count * 4];
    let mut triangles = vec![0u32; element_count];
    for i in 0..triangle_count {
        let triangle_offset = i * 3;
        let (a, b, c) = match source_indices {
            None => (
                vertex_map[triangle_offset],
                vertex_map[triangle_offset + 1],
                vertex_map[triangle_offset + 2],
            ),
            Some(s) => (
                vertex_map[s[triangle_offset] as usize],
                vertex_map[s[triangle_offset + 1] as usize],
                vertex_map[s[triangle_offset + 2] as usize],
            ),
        };
        if a == b || b == c || c == a {
            return Err(SculptorError::Malformed(
                "SculptorMesh: Welding produced a degenerate triangle.",
            ));
        }
        let (a3, b3, c3) = (a as usize * 3, b as usize * 3, c as usize * 3);
        let abx = positions[b3] - positions[a3];
        let aby = positions[b3 + 1] - positions[a3 + 1];
        let abz = positions[b3 + 2] - positions[a3 + 2];
        let acx = positions[c3] - positions[a3];
        let acy = positions[c3 + 1] - positions[a3 + 1];
        let acz = positions[c3 + 2] - positions[a3 + 2];
        let normal_x = (aby * acz - abz * acy) as f32;
        let normal_y = (abz * acx - abx * acz) as f32;
        let normal_z = (abx * acy - aby * acx) as f32;
        if !normal_x.is_finite() || !normal_y.is_finite() || !normal_z.is_finite() {
            return Err(SculptorError::Malformed(
                "SculptorMesh: Triangle normals must fit in Float32 storage.",
            ));
        }
        if normal_x == 0.0 && normal_y == 0.0 && normal_z == 0.0 {
            return Err(SculptorError::Malformed("SculptorMesh: The geometry contains a zero-area triangle at Float32 precision after welding."));
        }
        let face_offset = i * 4;
        faces[face_offset] = a;
        faces[face_offset + 1] = b;
        faces[face_offset + 2] = c;
        faces[face_offset + 3] = TRI_INDEX;
        triangles[triangle_offset] = a;
        triangles[triangle_offset + 1] = b;
        triangles[triangle_offset + 2] = c;
    }
    Ok((faces, triangles))
}

/// Mirrors r188 `OctreeCell` (arena entry; links are arena indices).
#[derive(Clone, Debug)]
pub struct OctreeCell {
    pub(crate) parent: usize,
    pub(crate) depth: u32,
    /// `_children`: `None` for length 0, `Some` for the 8 children.
    pub(crate) children: Option<[usize; 8]>,
    pub(crate) aabb_loose: [f64; 6],
    pub(crate) aabb_split: [f64; 6],
    pub(crate) i_faces: Vec<u32>,
    pub(crate) queued_for_update: bool,
}
impl OctreeCell {
    fn new(parent: usize, depth: u32) -> Self {
        Self {
            parent,
            depth,
            children: None,
            aabb_loose: [
                f64::INFINITY,
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            aabb_split: [
                f64::INFINITY,
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            i_faces: Vec::new(),
            queued_for_update: false,
        }
    }
    pub fn parent(&self) -> Option<usize> {
        (self.parent != NO_CELL).then_some(self.parent)
    }
    pub fn depth(&self) -> u32 {
        self.depth
    }
    pub fn children(&self) -> Option<[usize; 8]> {
        self.children
    }
    pub fn aabb_loose(&self) -> [f64; 6] {
        self.aabb_loose
    }
    pub fn aabb_split(&self) -> [f64; 6] {
        self.aabb_split
    }
    pub fn faces(&self) -> &[u32] {
        &self.i_faces
    }
}

/// Mirrors r188 `SculptorMesh`: mesh topology and spatial queries.
#[derive(Clone, Debug, Default)]
pub struct SculptorMesh {
    pub(crate) nb_vertices: usize,
    pub(crate) nb_faces: usize,
    pub(crate) vertices_xyz: Vec<f32>,
    pub(crate) normals_xyz: Vec<f32>,
    pub(crate) render_normals_xyz: Vec<f32>,
    pub(crate) faces_abcd: Vec<u32>,
    pub(crate) triangles_abc: Vec<u32>,
    pub(crate) vert_ring_vert: Vec<Vec<u32>>,
    pub(crate) vert_ring_face: Vec<Vec<u32>>,
    pub(crate) vert_on_edge: Vec<u8>,
    pub(crate) face_normals: Vec<f32>,
    pub(crate) face_boxes: Vec<f32>,
    pub(crate) face_centers: Vec<f32>,
    pub(crate) face_pos_in_leaf: Vec<u32>,
    pub(crate) face_leaf: Vec<usize>,
    pub(crate) vert_tag_flags: Vec<i32>,
    pub(crate) vert_sculpt_flags: Vec<i32>,
    pub(crate) faces_tag_flags: Vec<i32>,
    pub(crate) cells: Vec<OctreeCell>,
    pub(crate) octree: Option<usize>,
    free_cells: Vec<usize>,
    pending_free_cells: Vec<usize>,
    pub(crate) leaves_to_update: Vec<usize>,
    pub(crate) topology_version: u64,
    tag_flag: i32,
    sculpt_flag: i32,
    /// Bumped whenever `vertices_xyz`, `render_normals_xyz` or `triangles_abc`
    /// is reallocated; stands in for the JS typed-array identity check.
    pub(crate) generations: [u64; 3],
}

impl SculptorMesh {
    pub fn new() -> Self {
        Self {
            tag_flag: 1,
            sculpt_flag: 1,
            ..Self::default()
        }
    }

    pub fn get_nb_vertices(&self) -> usize {
        self.nb_vertices
    }
    pub fn get_nb_faces(&self) -> usize {
        self.nb_faces
    }
    pub fn get_nb_triangles(&self) -> usize {
        self.nb_faces
    }
    pub fn get_vertices(&self) -> &[f32] {
        &self.vertices_xyz
    }
    pub fn get_normals(&self) -> &[f32] {
        &self.normals_xyz
    }
    pub fn get_render_normals(&self) -> &[f32] {
        &self.render_normals_xyz
    }
    pub fn get_faces(&self) -> &[u32] {
        &self.faces_abcd
    }
    pub fn get_triangles(&self) -> &[u32] {
        &self.triangles_abc
    }
    pub fn get_vertices_ring_vert(&self) -> &[Vec<u32>] {
        &self.vert_ring_vert
    }
    pub fn get_vertices_ring_face(&self) -> &[Vec<u32>] {
        &self.vert_ring_face
    }
    pub fn get_vertices_on_edge(&self) -> &[u8] {
        &self.vert_on_edge
    }
    pub fn get_vertices_tag_flags(&self) -> &[i32] {
        &self.vert_tag_flags
    }
    pub fn get_vertices_sculpt_flags(&self) -> &[i32] {
        &self.vert_sculpt_flags
    }
    pub fn get_face_normals(&self) -> &[f32] {
        &self.face_normals
    }
    pub fn get_face_boxes(&self) -> &[f32] {
        &self.face_boxes
    }
    pub fn get_face_centers(&self) -> &[f32] {
        &self.face_centers
    }
    pub fn get_face_pos_in_leaf(&self) -> &[u32] {
        &self.face_pos_in_leaf
    }
    /// `getFaceLeaf`: arena indices, [`NO_CELL`] for none.
    pub fn get_face_leaf(&self) -> &[usize] {
        &self.face_leaf
    }
    pub fn get_faces_tag_flags(&self) -> &[i32] {
        &self.faces_tag_flags
    }
    pub fn get_topology_version(&self) -> u64 {
        self.topology_version
    }
    pub fn get_sculpt_flag(&self) -> i32 {
        self.sculpt_flag
    }
    /// Octree arena and root index (Rust-only accessors).
    pub fn octree_cells(&self) -> &[OctreeCell] {
        &self.cells
    }
    pub fn octree_root(&self) -> Option<usize> {
        self.octree
    }

    pub fn next_tag_flag(&mut self) -> i32 {
        if self.tag_flag == MAX_FLAG {
            // Preserve pending deletion sentinels across tag rollover.
            reset_tag_flags(&mut self.vert_tag_flags, self.nb_vertices);
            reset_tag_flags(&mut self.faces_tag_flags, self.nb_faces);
            self.tag_flag = 1;
        } else {
            self.tag_flag += 1;
        }
        self.tag_flag
    }

    pub fn next_sculpt_flag(&mut self) -> i32 {
        if self.sculpt_flag == MAX_FLAG {
            self.vert_sculpt_flags.fill(0);
            self.sculpt_flag = 1;
        } else {
            self.sculpt_flag += 1;
        }
        self.sculpt_flag
    }

    pub fn add_nb_vertice(&mut self, nb: isize) {
        self.nb_vertices = self.nb_vertices.saturating_add_signed(nb);
    }
    pub fn add_nb_face(&mut self, nb: isize) {
        self.nb_faces = self.nb_faces.saturating_add_signed(nb);
        self.topology_version += 1;
    }
    pub fn mark_topology_changed(&mut self) {
        self.topology_version += 1;
    }

    /// `initFromGeometry`: reads `position` (item size 3) and the optional index,
    /// welds coincident positions, and builds topology, normals and the octree.
    pub fn init_from_geometry(
        &mut self,
        geometry: &BufferGeometryData,
    ) -> Result<(), SculptorError> {
        self.tag_flag = 1;
        self.sculpt_flag = 1;
        let pos_attr = match geometry.get_attribute("position") {
            Some(p) if p.item_size() == 3 && p.count() != 0 => p,
            _ => {
                return Err(SculptorError::Malformed(
                    "SculptorMesh: A non-empty position attribute with itemSize 3 is required.",
                ))
            }
        };
        let source_vertex_count = pos_attr.count();
        if source_vertex_count >= TRI_INDEX as usize {
            return Err(SculptorError::Limit);
        }
        let elements = read_source_elements(geometry.get_index(), source_vertex_count)?;
        if elements.element_count / 3 > super::MAX_SCULPT_ELEMENTS {
            return Err(SculptorError::Limit);
        }
        let (source_positions, bounds) =
            read_source_positions(pos_attr, elements.referenced_vertices.as_deref())?;
        let (welded_positions, vertex_map) = weld_positions(
            &source_positions,
            elements.referenced_vertices.as_deref(),
            &bounds,
        );
        let (faces, triangles) = build_triangle_buffers(
            elements.element_count,
            elements.source_indices.as_deref(),
            &vertex_map,
            &welded_positions,
        )?;
        let vertex_count = welded_positions.len() / 3;
        let triangle_count = elements.element_count / 3;
        let vertex_data_length = vertex_count * 3;

        self.nb_vertices = vertex_count;
        self.nb_faces = triangle_count;
        self.topology_version = 0;
        self.leaves_to_update.clear();

        self.vertices_xyz = welded_positions.iter().map(|&v| v as f32).collect();
        self.normals_xyz = vec![0.0; vertex_data_length];
        self.render_normals_xyz = vec![0.0; vertex_data_length];
        self.faces_abcd = faces;
        self.triangles_abc = triangles;
        self.vert_on_edge = vec![0; vertex_count];
        self.vert_tag_flags = vec![0; vertex_count];
        self.vert_sculpt_flags = vec![0; vertex_count];
        self.faces_tag_flags = vec![0; triangle_count];
        self.face_boxes = vec![0.0; triangle_count * 6];
        self.face_normals = vec![0.0; triangle_count * 3];
        self.face_centers = vec![0.0; triangle_count * 3];
        self.face_pos_in_leaf = vec![0; triangle_count];
        self.face_leaf = vec![NO_CELL; triangle_count];
        for g in &mut self.generations {
            *g += 1;
        }

        self.init_topology();
        self.update_geometry(None, None);
        Ok(())
    }

    fn init_topology(&mut self) {
        let nb_vertices = self.nb_vertices;
        self.vert_ring_vert = vec![Vec::new(); nb_vertices];
        self.vert_ring_face = vec![Vec::new(); nb_vertices];
        for i in 0..self.nb_faces {
            let j = i * 3;
            for k in 0..3 {
                let v = self.triangles_abc[j + k] as usize;
                self.vert_ring_face[v].push(i as u32);
            }
        }
        for i in 0..nb_vertices {
            self.compute_ring_vertices(i);
            self.vert_on_edge[i] =
                u8::from(self.vert_ring_face[i].len() != self.vert_ring_vert[i].len());
        }
    }

    /// `_computeRingVertices`.
    pub fn compute_ring_vertices(&mut self, i_vert: usize) {
        let tag_flag = self.next_tag_flag();
        let f_ar = &self.faces_abcd;
        let vflags = &mut self.vert_tag_flags;
        let Some(fring) = self.vert_ring_face.get(i_vert) else {
            return;
        };
        let Some(vring) = self.vert_ring_vert.get_mut(i_vert) else {
            return;
        };
        vring.clear();
        let iv = i_vert as u32;
        for &f in fring {
            let ind = f as usize * 4;
            let mut i_ver1 = f_ar[ind];
            let mut i_ver2 = f_ar[ind + 1];
            if i_ver1 == iv {
                i_ver1 = f_ar[ind + 2];
            } else if i_ver2 == iv {
                i_ver2 = f_ar[ind + 2];
            }
            if vflags[i_ver1 as usize] != tag_flag {
                vflags[i_ver1 as usize] = tag_flag;
                vring.push(i_ver1);
            }
            if vflags[i_ver2 as usize] != tag_flag {
                vflags[i_ver2 as usize] = tag_flag;
                vring.push(i_ver2);
            }
        }
    }

    /// `_updateGeometry(iFaces, iVerts)`; `None` means the whole mesh.
    pub fn update_geometry(&mut self, i_faces: Option<&[u32]>, i_verts: Option<&[u32]>) {
        let owned;
        let i_verts = match (i_verts, i_faces) {
            (None, Some(f)) => {
                owned = self.get_vertices_from_faces(f);
                Some(&owned[..])
            }
            (v, _) => v,
        };
        self.update_faces_aabb_and_normal(i_faces);
        self.update_vertices_normal(i_verts);
        self.update_octree(i_faces);
    }

    fn update_faces_aabb_and_normal(&mut self, i_faces: Option<&[u32]>) {
        let v_ar = &self.vertices_xyz;
        let f_ar = &self.faces_abcd;
        let nb_faces = i_faces.map_or(self.nb_faces, <[u32]>::len);
        for i in 0..nb_faces {
            let ind = i_faces.map_or(i, |f| f[i] as usize);
            let id_tri = ind * 3;
            let id_face = ind * 4;
            let id_box = ind * 6;
            let ind1 = f_ar[id_face] as usize * 3;
            let ind2 = f_ar[id_face + 1] as usize * 3;
            let ind3 = f_ar[id_face + 2] as usize * 3;
            let (v1x, v1y, v1z) = (
                v_ar[ind1] as f64,
                v_ar[ind1 + 1] as f64,
                v_ar[ind1 + 2] as f64,
            );
            let (v2x, v2y, v2z) = (
                v_ar[ind2] as f64,
                v_ar[ind2 + 1] as f64,
                v_ar[ind2 + 2] as f64,
            );
            let (v3x, v3y, v3z) = (
                v_ar[ind3] as f64,
                v_ar[ind3 + 1] as f64,
                v_ar[ind3 + 2] as f64,
            );
            let (ax, ay, az) = (v2x - v1x, v2y - v1y, v2z - v1z);
            let (bx, by, bz) = (v3x - v1x, v3y - v1y, v3z - v1z);
            self.face_normals[id_tri] = (ay * bz - az * by) as f32;
            self.face_normals[id_tri + 1] = (az * bx - ax * bz) as f32;
            self.face_normals[id_tri + 2] = (ax * by - ay * bx) as f32;
            let min3 = |a: f64, b: f64, c: f64| {
                if a < b {
                    if a < c {
                        a
                    } else {
                        c
                    }
                } else if b < c {
                    b
                } else {
                    c
                }
            };
            let max3 = |a: f64, b: f64, c: f64| {
                if a > b {
                    if a > c {
                        a
                    } else {
                        c
                    }
                } else if b > c {
                    b
                } else {
                    c
                }
            };
            let (xmin, xmax) = (min3(v1x, v2x, v3x), max3(v1x, v2x, v3x));
            let (ymin, ymax) = (min3(v1y, v2y, v3y), max3(v1y, v2y, v3y));
            let (zmin, zmax) = (min3(v1z, v2z, v3z), max3(v1z, v2z, v3z));
            let b = &mut self.face_boxes[id_box..id_box + 6];
            b[0] = xmin as f32;
            b[1] = ymin as f32;
            b[2] = zmin as f32;
            b[3] = xmax as f32;
            b[4] = ymax as f32;
            b[5] = zmax as f32;
            self.face_centers[id_tri] = ((xmin + xmax) * 0.5) as f32;
            self.face_centers[id_tri + 1] = ((ymin + ymax) * 0.5) as f32;
            self.face_centers[id_tri + 2] = ((zmin + zmax) * 0.5) as f32;
        }
    }

    fn update_vertices_normal(&mut self, i_verts: Option<&[u32]>) {
        let nb_verts = i_verts.map_or(self.nb_vertices, <[u32]>::len);
        for i in 0..nb_verts {
            let ind = i_verts.map_or(i, |v| v[i] as usize);
            let vrf = &self.vert_ring_face[ind];
            let (mut nx, mut ny, mut nz) = (0f64, 0f64, 0f64);
            for &f in vrf {
                let id = f as usize * 3;
                nx += self.face_normals[id] as f64;
                ny += self.face_normals[id + 1] as f64;
                nz += self.face_normals[id + 2] as f64;
            }
            let inverse_count = if !vrf.is_empty() {
                1.0 / vrf.len() as f64
            } else {
                0.0
            };
            let ind3 = ind * 3;
            nx *= inverse_count;
            ny *= inverse_count;
            nz *= inverse_count;
            self.normals_xyz[ind3] = nx as f32;
            self.normals_xyz[ind3 + 1] = ny as f32;
            self.normals_xyz[ind3 + 2] = nz as f32;
            let length = (nx * nx + ny * ny + nz * nz).sqrt();
            let inv_length = if length > 0.0 { 1.0 / length } else { 0.0 };
            self.render_normals_xyz[ind3] = (nx * inv_length) as f32;
            self.render_normals_xyz[ind3 + 1] = (ny * inv_length) as f32;
            self.render_normals_xyz[ind3 + 2] = (nz * inv_length) as f32;
        }
    }

    fn update_octree(&mut self, i_faces: Option<&[u32]>) {
        match i_faces {
            None => self.compute_octree(),
            Some(f) => {
                let moved = self.update_octree_remove(f);
                self.update_octree_add(&moved);
            }
        }
    }

    fn compute_octree(&mut self) {
        let v_ar = &self.vertices_xyz;
        let (mut xmin, mut ymin, mut zmin) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let (mut xmax, mut ymax, mut zmax) =
            (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for i in (0..self.nb_vertices * 3).step_by(3) {
            let (x, y, z) = (v_ar[i] as f64, v_ar[i + 1] as f64, v_ar[i + 2] as f64);
            if x < xmin {
                xmin = x;
            }
            if x > xmax {
                xmax = x;
            }
            if y < ymin {
                ymin = y;
            }
            if y > ymax {
                ymax = y;
            }
            if z < zmin {
                zmin = z;
            }
            if z > zmax {
                zmax = z;
            }
        }
        let dx = xmax - xmin;
        let dy = ymax - ymin;
        let dz = zmax - zmin;
        let thickness = super::utils::hypot3(dx, dy, dz) * 0.2;
        if dx == 0.0 {
            xmin -= thickness;
            xmax += thickness;
        }
        if dy == 0.0 {
            ymin -= thickness;
            ymax += thickness;
        }
        if dz == 0.0 {
            zmin -= thickness;
            zmax += thickness;
        }

        self.cells.clear();
        self.free_cells.clear();
        self.pending_free_cells.clear();
        let root = self.new_cell(NO_CELL);
        self.cells[root].i_faces = (0..self.nb_faces as u32).collect();
        self.cells[root].aabb_loose = [xmin, ymin, zmin, xmax, ymax, zmax];
        self.cells[root].aabb_split = [
            xmin - dx * 0.3,
            ymin - dy * 0.3,
            zmin - dz * 0.3,
            xmax + dx * 0.3,
            ymax + dy * 0.3,
            zmax + dz * 0.3,
        ];
        self.octree = Some(root);
        self.cell_build(root);
        // The old cells (and their queued flags) were dropped with the arena.
        self.leaves_to_update.clear();
    }

    fn queue_leaf(&mut self, leaf: usize) {
        let cell = &mut self.cells[leaf];
        if cell.queued_for_update {
            return;
        }
        cell.queued_for_update = true;
        self.leaves_to_update.push(leaf);
    }

    fn set_face_leaf(&mut self, face: usize, leaf: usize) {
        if face >= self.face_leaf.len() {
            self.face_leaf.resize(face + 1, NO_CELL);
        }
        self.face_leaf[face] = leaf;
    }

    fn update_octree_remove(&mut self, i_faces: &[u32]) -> Vec<u32> {
        let mut faces_to_move = Vec::with_capacity(i_faces.len());
        for &i_face in i_faces {
            let f = i_face as usize;
            let leaf = self.face_leaf.get(f).copied().unwrap_or(NO_CELL);
            let id_center = f * 3;
            if leaf == NO_CELL {
                faces_to_move.push(i_face);
                continue;
            }
            let split = self.cells[leaf].aabb_split;
            let x = self.face_centers[id_center] as f64;
            let y = self.face_centers[id_center + 1] as f64;
            let z = self.face_centers[id_center + 2] as f64;
            if x <= split[0]
                || y <= split[1]
                || z <= split[2]
                || x > split[3]
                || y > split[4]
                || z > split[5]
            {
                faces_to_move.push(i_face);
                let position = self.face_pos_in_leaf[f] as usize;
                let faces_in_leaf = &mut self.cells[leaf].i_faces;
                if let Some(&last_face) = faces_in_leaf.last() {
                    if position < faces_in_leaf.len() {
                        faces_in_leaf[position] = last_face;
                    }
                    self.face_pos_in_leaf[last_face as usize] = position as u32;
                    faces_in_leaf.pop();
                }
                self.queue_leaf(leaf);
            } else {
                let id_box = f * 6;
                let b = &self.face_boxes;
                let bb = [
                    b[id_box] as f64,
                    b[id_box + 1] as f64,
                    b[id_box + 2] as f64,
                    b[id_box + 3] as f64,
                    b[id_box + 4] as f64,
                    b[id_box + 5] as f64,
                ];
                self.cell_expand_aabb_loose(leaf, bb);
            }
        }
        faces_to_move
    }

    fn update_octree_add(&mut self, i_faces: &[u32]) {
        for &i_face in i_faces {
            let f = i_face as usize;
            let id_box = f * 6;
            let id_center = f * 3;
            let b = &self.face_boxes;
            let bb = [
                b[id_box] as f64,
                b[id_box + 1] as f64,
                b[id_box + 2] as f64,
                b[id_box + 3] as f64,
                b[id_box + 4] as f64,
                b[id_box + 5] as f64,
            ];
            let c = &self.face_centers;
            let center = [
                c[id_center] as f64,
                c[id_center + 1] as f64,
                c[id_center + 2] as f64,
            ];
            let new_leaf = match self.octree {
                Some(root) => self.cell_add_face(root, i_face, bb, center),
                None => None,
            };
            let Some(new_leaf) = new_leaf else {
                self.compute_octree();
                return;
            };
            self.set_face_leaf(f, new_leaf);
            self.face_pos_in_leaf[f] = (self.cells[new_leaf].i_faces.len() - 1) as u32;
            self.queue_leaf(new_leaf);
        }
    }

    // Octree cells (r188 `OctreeCell` methods, addressed by arena index).

    fn new_cell(&mut self, parent: usize) -> usize {
        let depth = if parent == NO_CELL {
            0
        } else {
            self.cells[parent].depth + 1
        };
        let cell = OctreeCell::new(parent, depth);
        if let Some(i) = self.free_cells.pop() {
            self.cells[i] = cell;
            i
        } else {
            self.cells.push(cell);
            self.cells.len() - 1
        }
    }

    /// `OctreeCell.build`.
    fn cell_build(&mut self, root: usize) {
        let mut stack = vec![root];
        let mut leaves = Vec::new();
        while let Some(cell) = stack.pop() {
            let nb_faces = self.cells[cell].i_faces.len();
            if nb_faces > OCTREE_MAX_FACES && self.cells[cell].depth < OCTREE_MAX_DEPTH {
                let children = self.cell_construct_children(cell);
                stack.extend_from_slice(&children);
            } else if nb_faces > 0 {
                leaves.push(cell);
            }
        }
        for leaf in leaves {
            self.cell_construct_leaf(leaf);
        }
    }

    fn cell_construct_leaf(&mut self, cell: usize) {
        let (mut bxmin, mut bymin, mut bzmin) = (f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let (mut bxmax, mut bymax, mut bzmax) =
            (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let i_faces = std::mem::take(&mut self.cells[cell].i_faces);
        for (i, &id) in i_faces.iter().enumerate() {
            let f = id as usize;
            self.set_face_leaf(f, cell);
            self.face_pos_in_leaf[f] = i as u32;
            let id6 = f * 6;
            let b = &self.face_boxes;
            if (b[id6] as f64) < bxmin {
                bxmin = b[id6] as f64;
            }
            if (b[id6 + 1] as f64) < bymin {
                bymin = b[id6 + 1] as f64;
            }
            if (b[id6 + 2] as f64) < bzmin {
                bzmin = b[id6 + 2] as f64;
            }
            if (b[id6 + 3] as f64) > bxmax {
                bxmax = b[id6 + 3] as f64;
            }
            if (b[id6 + 4] as f64) > bymax {
                bymax = b[id6 + 4] as f64;
            }
            if (b[id6 + 5] as f64) > bzmax {
                bzmax = b[id6 + 5] as f64;
            }
        }
        self.cells[cell].i_faces = i_faces;
        self.cell_expand_aabb_loose(cell, [bxmin, bymin, bzmin, bxmax, bymax, bzmax]);
    }

    fn cell_construct_children(&mut self, cell: usize) -> [usize; 8] {
        let split = self.cells[cell].aabb_split;
        let (xmin, ymin, zmin, xmax, ymax, zmax) =
            (split[0], split[1], split[2], split[3], split[4], split[5]);
        let (xcen, ycen, zcen) = (
            (xmax + xmin) * 0.5,
            (ymax + ymin) * 0.5,
            (zmax + zmin) * 0.5,
        );
        let mut children = [NO_CELL; 8];
        for c in &mut children {
            *c = self.new_cell(cell);
        }
        let i_faces = std::mem::take(&mut self.cells[cell].i_faces);
        for &i_face in &i_faces {
            let id = i_face as usize * 3;
            let fc = &self.face_centers;
            let (cx, cy, cz) = (fc[id] as f64, fc[id + 1] as f64, fc[id + 2] as f64);
            let slot = if cx > xcen {
                if cy > ycen {
                    if cz > zcen {
                        6
                    } else {
                        5
                    }
                } else if cz > zcen {
                    2
                } else {
                    1
                }
            } else if cy > ycen {
                if cz > zcen {
                    7
                } else {
                    4
                }
            } else if cz > zcen {
                3
            } else {
                0
            };
            self.cells[children[slot]].i_faces.push(i_face);
        }
        self.cells[children[0]].aabb_split = [xmin, ymin, zmin, xcen, ycen, zcen];
        self.cells[children[1]].aabb_split = [xcen, ymin, zmin, xmax, ycen, zcen];
        self.cells[children[2]].aabb_split = [xcen, ymin, zcen, xmax, ycen, zmax];
        self.cells[children[3]].aabb_split = [xmin, ymin, zcen, xcen, ycen, zmax];
        self.cells[children[4]].aabb_split = [xmin, ycen, zmin, xcen, ymax, zcen];
        self.cells[children[5]].aabb_split = [xcen, ycen, zmin, xmax, ymax, zcen];
        self.cells[children[6]].aabb_split = [xcen, ycen, zcen, xmax, ymax, zmax];
        self.cells[children[7]].aabb_split = [xmin, ycen, zcen, xcen, ymax, zmax];
        self.cells[cell].children = Some(children);
        // `this._iFaces.length = 0` (the taken vector is dropped).
        children
    }

    /// `OctreeCell.collectIntersectRay`.
    fn cell_collect_intersect_ray(
        &mut self,
        root: usize,
        v_near: &[f64; 3],
        eye_dir: &[f64; 3],
        collect_leaves: bool,
    ) -> Vec<u32> {
        let (vx, vy, vz) = (v_near[0], v_near[1], v_near[2]);
        let (irx, iry, irz) = (1.0 / eye_dir[0], 1.0 / eye_dir[1], 1.0 / eye_dir[2]);
        let mut collect = Vec::new();
        let mut stack = vec![root];
        while let Some(cell) = stack.pop() {
            let loose = self.cells[cell].aabb_loose;
            let (t1, t2) = ((loose[0] - vx) * irx, (loose[3] - vx) * irx);
            let (t3, t4) = ((loose[1] - vy) * iry, (loose[4] - vy) * iry);
            let (t5, t6) = ((loose[2] - vz) * irz, (loose[5] - vz) * irz);
            let tmin = js_max(js_max(js_min(t1, t2), js_min(t3, t4)), js_min(t5, t6));
            let tmax = js_min(js_min(js_max(t1, t2), js_max(t3, t4)), js_max(t5, t6));
            if tmax < 0.0 || tmin > tmax {
                continue;
            }
            if let Some(children) = self.cells[cell].children {
                stack.extend_from_slice(&children);
            } else {
                if collect_leaves {
                    self.queue_leaf(cell);
                }
                collect.extend_from_slice(&self.cells[cell].i_faces);
            }
        }
        collect
    }

    /// `OctreeCell.collectIntersectSphere`.
    fn cell_collect_intersect_sphere(
        &mut self,
        root: usize,
        vert: &[f64; 3],
        radius_squared: f64,
        collect_leaves: bool,
    ) -> Vec<u32> {
        let (vx, vy, vz) = (vert[0], vert[1], vert[2]);
        let mut collect = Vec::new();
        let mut stack = vec![root];
        while let Some(cell) = stack.pop() {
            let loose = self.cells[cell].aabb_loose;
            let (mut dx, mut dy, mut dz) = (0.0, 0.0, 0.0);
            if loose[0] > vx {
                dx = loose[0] - vx;
            } else if loose[3] < vx {
                dx = loose[3] - vx;
            }
            if loose[1] > vy {
                dy = loose[1] - vy;
            } else if loose[4] < vy {
                dy = loose[4] - vy;
            }
            if loose[2] > vz {
                dz = loose[2] - vz;
            } else if loose[5] < vz {
                dz = loose[5] - vz;
            }
            if dx * dx + dy * dy + dz * dz > radius_squared {
                continue;
            }
            if let Some(children) = self.cells[cell].children {
                stack.extend_from_slice(&children);
            } else {
                if collect_leaves {
                    self.queue_leaf(cell);
                }
                collect.extend_from_slice(&self.cells[cell].i_faces);
            }
        }
        collect
    }

    /// `OctreeCell.addFace`: returns the receiving leaf, or `None` when the
    /// center falls outside every split box.
    fn cell_add_face(
        &mut self,
        root: usize,
        face_id: u32,
        b: [f64; 6],
        c: [f64; 3],
    ) -> Option<usize> {
        let (cx, cy, cz) = (c[0], c[1], c[2]);
        let mut stack = vec![root];
        while let Some(cell) = stack.pop() {
            let s = self.cells[cell].aabb_split;
            if cx <= s[0] || cy <= s[1] || cz <= s[2] || cx > s[3] || cy > s[4] || cz > s[5] {
                continue;
            }
            let loose = &mut self.cells[cell].aabb_loose;
            if b[0] < loose[0] {
                loose[0] = b[0];
            }
            if b[1] < loose[1] {
                loose[1] = b[1];
            }
            if b[2] < loose[2] {
                loose[2] = b[2];
            }
            if b[3] > loose[3] {
                loose[3] = b[3];
            }
            if b[4] > loose[4] {
                loose[4] = b[4];
            }
            if b[5] > loose[5] {
                loose[5] = b[5];
            }
            if let Some(children) = self.cells[cell].children {
                stack.extend_from_slice(&children);
            } else {
                self.cells[cell].i_faces.push(face_id);
                return Some(cell);
            }
        }
        None
    }

    /// `OctreeCell._expandAabbLoose`: grows the loose box up the parent chain
    /// while it keeps changing.
    fn cell_expand_aabb_loose(&mut self, cell: usize, b: [f64; 6]) {
        let mut parent = cell;
        while parent != NO_CELL {
            let p = &mut self.cells[parent].aabb_loose;
            let mut proceed = false;
            if b[0] < p[0] {
                p[0] = b[0];
                proceed = true;
            }
            if b[1] < p[1] {
                p[1] = b[1];
                proceed = true;
            }
            if b[2] < p[2] {
                p[2] = b[2];
                proceed = true;
            }
            if b[3] > p[3] {
                p[3] = b[3];
                proceed = true;
            }
            if b[4] > p[4] {
                p[4] = b[4];
                proceed = true;
            }
            if b[5] > p[5] {
                p[5] = b[5];
                proceed = true;
            }
            parent = if proceed {
                self.cells[parent].parent
            } else {
                NO_CELL
            };
        }
    }

    /// `OctreeCell.pruneIfPossible`.
    fn cell_prune_if_possible(&mut self, cell: usize) {
        let mut cell = cell;
        while self.cells[cell].parent != NO_CELL {
            let parent = self.cells[cell].parent;
            let Some(children) = self.cells[parent].children else {
                return;
            };
            for &child in &children {
                if !self.cells[child].i_faces.is_empty() || self.cells[child].children.is_some() {
                    return;
                }
            }
            self.cells[parent].children = None;
            self.pending_free_cells.extend_from_slice(&children);
            cell = parent;
        }
    }

    // Mesh queries

    /// `intersectRay`: candidate faces from leaves whose loose box the ray hits.
    pub fn intersect_ray(&mut self, v_near: &[f64; 3], eye_dir: &[f64; 3]) -> Vec<u32> {
        match self.octree {
            Some(root) => self.cell_collect_intersect_ray(root, v_near, eye_dir, false),
            None => Vec::new(),
        }
    }

    /// `intersectSphere`; `collect_leaves` queues the visited leaves for
    /// [`Self::balance_octree`].
    pub fn intersect_sphere(
        &mut self,
        center: &[f64; 3],
        radius_sq: f64,
        collect_leaves: bool,
    ) -> Vec<u32> {
        match self.octree {
            Some(root) => {
                self.cell_collect_intersect_sphere(root, center, radius_sq, collect_leaves)
            }
            None => Vec::new(),
        }
    }

    pub fn get_vertices_from_faces(&mut self, i_faces: &[u32]) -> Vec<u32> {
        let tag_flag = self.next_tag_flag();
        let vtf = &mut self.vert_tag_flags;
        let f_ar = &self.faces_abcd;
        let mut verts = Vec::with_capacity(i_faces.len() * 3);
        for &f in i_faces {
            let ind = f as usize * 4;
            for k in 0..3 {
                let iv = f_ar[ind + k];
                if vtf[iv as usize] != tag_flag {
                    vtf[iv as usize] = tag_flag;
                    verts.push(iv);
                }
            }
        }
        verts
    }

    pub fn get_faces_from_vertices(&mut self, i_verts: &[u32]) -> Vec<u32> {
        let tag_flag = self.next_tag_flag();
        let ftf = &mut self.faces_tag_flags;
        let mut faces = Vec::new();
        for &v in i_verts {
            for &i_face in &self.vert_ring_face[v as usize] {
                if ftf[i_face as usize] != tag_flag {
                    ftf[i_face as usize] = tag_flag;
                    faces.push(i_face);
                }
            }
        }
        faces
    }

    pub fn expands_faces(&mut self, i_faces: &[u32], mut n_ring: u32) -> Vec<u32> {
        let tag_flag = self.next_tag_flag();
        let mut nb_faces = i_faces.len();
        let ftf = &mut self.faces_tag_flags;
        let f_ar = &self.faces_abcd;
        let ring_faces = &self.vert_ring_face;
        let mut expanded = i_faces.to_vec();
        for &f in &expanded {
            ftf[f as usize] = tag_flag;
        }
        let mut i_begin = 0;
        while n_ring > 0 {
            n_ring -= 1;
            for i in i_begin..nb_faces {
                let ind = expanded[i] as usize * 4;
                for j in 0..3 {
                    let idv = f_ar[ind + j] as usize;
                    for &id in &ring_faces[idv] {
                        if ftf[id as usize] == tag_flag {
                            continue;
                        }
                        ftf[id as usize] = tag_flag;
                        expanded.push(id);
                    }
                }
            }
            i_begin = nb_faces;
            nb_faces = expanded.len();
        }
        expanded
    }

    pub fn expands_vertices(&mut self, i_verts: &[u32], mut n_ring: u32) -> Vec<u32> {
        let tag_flag = self.next_tag_flag();
        let mut nb_verts = i_verts.len();
        let vrings = &self.vert_ring_vert;
        let vtf = &mut self.vert_tag_flags;
        let mut expanded = i_verts.to_vec();
        for &v in &expanded {
            vtf[v as usize] = tag_flag;
        }
        let mut i_begin = 0;
        while n_ring > 0 {
            n_ring -= 1;
            for i in i_begin..nb_verts {
                for &id in &vrings[expanded[i] as usize] {
                    if vtf[id as usize] == tag_flag {
                        continue;
                    }
                    vtf[id as usize] = tag_flag;
                    expanded.push(id);
                }
            }
            i_begin = nb_verts;
            nb_verts = expanded.len();
        }
        expanded
    }

    // Dynamic topology

    pub fn update_render_triangles(&mut self, i_faces: Option<&[u32]>) {
        let nb_faces = i_faces.map_or(self.nb_faces, <[u32]>::len);
        for i in 0..nb_faces {
            let id = i_faces.map_or(i, |f| f[i] as usize);
            let (idt, idf) = (id * 3, id * 4);
            self.triangles_abc[idt] = self.faces_abcd[idf];
            self.triangles_abc[idt + 1] = self.faces_abcd[idf + 1];
            self.triangles_abc[idt + 2] = self.faces_abcd[idf + 2];
        }
    }

    pub fn update_vertices_on_edge(&mut self, i_verts: Option<&[u32]>) {
        let nb_verts = i_verts.map_or(self.nb_vertices, <[u32]>::len);
        for i in 0..nb_verts {
            let id = i_verts.map_or(i, |v| v[i] as usize);
            self.vert_on_edge[id] =
                u8::from(self.vert_ring_vert[id].len() != self.vert_ring_face[id].len());
        }
    }

    pub fn update_topology(&mut self, i_faces: Option<&[u32]>, i_verts: Option<&[u32]>) {
        self.update_render_triangles(i_faces);
        self.update_vertices_on_edge(i_verts);
    }

    /// `reAllocateArrays`: grows (or shrinks when over 4x) face and vertex
    /// buffers to hold `nb_add_elements` more of each.
    pub fn re_allocate_arrays(&mut self, nb_add_elements: usize) {
        fn resize<T: Copy + Default>(array: &mut Vec<T>, required_length: usize) {
            let mut resized = vec![T::default(); required_length * 2];
            let n = array.len().min(resized.len());
            resized[..n].copy_from_slice(&array[..n]);
            *array = resized;
        }
        let capacity = self.faces_abcd.len() / 4;
        let required = self.nb_faces + nb_add_elements;
        if capacity < required || capacity > required * 4 {
            resize(&mut self.faces_abcd, required * 4);
            resize(&mut self.triangles_abc, required * 3);
            resize(&mut self.face_boxes, required * 6);
            resize(&mut self.face_normals, required * 3);
            resize(&mut self.face_centers, required * 3);
            resize(&mut self.faces_tag_flags, required);
            resize(&mut self.face_pos_in_leaf, required);
            self.generations[2] += 1;
        }
        let capacity = self.vertices_xyz.len() / 3;
        let required = self.nb_vertices + nb_add_elements;
        if capacity < required || capacity > required * 4 {
            resize(&mut self.vertices_xyz, required * 3);
            resize(&mut self.normals_xyz, required * 3);
            resize(&mut self.render_normals_xyz, required * 3);
            resize(&mut self.vert_on_edge, required);
            resize(&mut self.vert_tag_flags, required);
            resize(&mut self.vert_sculpt_flags, required);
            self.generations[0] += 1;
            self.generations[1] += 1;
        }
    }

    /// `balanceOctree`: prunes empty leaves and splits overfull ones queued by
    /// the last stroke.
    pub fn balance_octree(&mut self) {
        let leaves = std::mem::take(&mut self.leaves_to_update);
        for leaf in leaves {
            self.cells[leaf].queued_for_update = false;
            let n = self.cells[leaf].i_faces.len();
            if n == 0 {
                self.cell_prune_if_possible(leaf);
            } else if n > OCTREE_MAX_FACES && self.cells[leaf].depth < OCTREE_MAX_DEPTH {
                self.cell_build(leaf);
            }
        }
        let pending = std::mem::take(&mut self.pending_free_cells);
        self.free_cells.extend(pending);
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
