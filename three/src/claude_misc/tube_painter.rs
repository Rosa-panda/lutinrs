//! Port of Three.js r188 `examples/jsm/misc/TubePainter.js`
//! (blob `ef8cc6431ec0caea30aa9326dcf5d55d83f77391:examples/jsm/misc/TubePainter.js`).
//!
//! Ported (the whole CPU part, same order of writes):
//! - the three dynamic `BufferAttribute`s (`position`, `normal`, `color`,
//!   `BUFFER_SIZE = 1000000 * 3` floats each, `DynamicDrawUsage`) and
//!   `geometry.drawRange.count` starting at 0;
//! - `getPoints`, `addCap` (start and end round caps, 4 latitude segments,
//!   degenerate second triangle skipped when `r2 <= 0.001`), `updateEndCap`
//!   (in-place rewrite of the end cap plus its `addUpdateRange`s), `stroke`,
//!   `calculateRMF` (rotation-minimizing frame with 0.3 smoothing),
//!   `moveTo`, `lineTo`, `setSize`, `setColor`, `update` (update ranges +
//!   `needsUpdate` since the last `update` count).
//!
//! Rust shape:
//! - The object returned by the JS factory is the [`TubePainter`] struct with
//!   methods `move_to`, `line_to`, `set_size`, `set_color`, `update`; the
//!   closure variables are private fields.
//! - `mesh` is the [`TubePainterMesh`] record (geometry, `material`
//!   [`TubePainterMaterial`] mirroring `MeshStandardMaterial( { vertexColors:
//!   true } )`, `frustum_culled = false`), read through [`TubePainter::mesh`].
//!
//! Not ported / deviations:
//! - No GPU upload, scene graph or renderer; `needsUpdate` is
//!   `mark_needs_update` (version bump) on the crate attribute.
//! - Math runs in `f64` like JS and is stored as `f32`. `Matrix3`/`Matrix4`
//!   helpers are private hand-copies of r188 core (`makeBasis`,
//!   `getNormalMatrix`, `applyMatrix4`, `applyNormalMatrix`).
//! - Writes past the end of the fixed buffers are dropped element by element,
//!   as a JS `Float32Array` ignores out-of-range stores (`drawRange.count` can
//!   still grow past the buffer, as in JS). Update ranges are clamped to the
//!   buffer length because the crate rejects out-of-range update ranges (JS
//!   records them unchecked); an empty clamped range is not recorded.
//! - `setColor` takes a crate [`Color`] (linear, like three.js `Color`
//!   internals); the default color is `Color( 0xffffff )` = linear white.

use crate::{
    AttributeData, AttributeError, BufferAttribute, BufferGeometryData, BufferUsage, Color,
};
use std::f64::consts::PI;

/// `BUFFER_SIZE = 1000000 * 3`.
pub const TUBE_PAINTER_BUFFER_SIZE: usize = 1_000_000 * 3;

/// Record of the r188 `MeshStandardMaterial( { vertexColors: true } )`.
#[derive(Clone, Debug, PartialEq)]
pub struct TubePainterMaterial {
    pub vertex_colors: bool,
}

/// Record of the r188 `Mesh( geometry, material )` with `frustumCulled = false`.
#[derive(Clone, Debug, PartialEq)]
pub struct TubePainterMesh {
    pub geometry: BufferGeometryData,
    pub material: TubePainterMaterial,
    pub frustum_culled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct V3 {
    x: f64,
    y: f64,
    z: f64,
}
impl V3 {
    const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    fn add(self, v: Self) -> Self {
        Self::new(self.x + v.x, self.y + v.y, self.z + v.z)
    }
    fn sub(self, v: Self) -> Self {
        Self::new(self.x - v.x, self.y - v.y, self.z - v.z)
    }
    fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    fn dot(self, v: Self) -> f64 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }
    fn cross(a: Self, b: Self) -> Self {
        Self::new(
            a.y * b.z - a.z * b.y,
            a.z * b.x - a.x * b.z,
            a.x * b.y - a.y * b.x,
        )
    }
    fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
    /// `normalize()`: `divideScalar( this.length() || 1 )`.
    fn normalize(self) -> Self {
        let l = self.length();
        let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
        self.scale(1.0 / l)
    }
    fn lerp(self, v: Self, alpha: f64) -> Self {
        Self::new(
            self.x + (v.x - self.x) * alpha,
            self.y + (v.y - self.y) * alpha,
            self.z + (v.z - self.z) * alpha,
        )
    }
    fn distance_to_squared(self, v: Self) -> f64 {
        let d = self.sub(v);
        d.x * d.x + d.y * d.y + d.z * d.z
    }
    fn apply_matrix4(self, e: &[f64; 16]) -> Self {
        let (x, y, z) = (self.x, self.y, self.z);
        let w = 1.0 / (e[3] * x + e[7] * y + e[11] * z + e[15]);
        Self::new(
            (e[0] * x + e[4] * y + e[8] * z + e[12]) * w,
            (e[1] * x + e[5] * y + e[9] * z + e[13]) * w,
            (e[2] * x + e[6] * y + e[10] * z + e[14]) * w,
        )
    }
    /// `applyNormalMatrix( m )` = `applyMatrix3( m ).normalize()`.
    fn apply_normal_matrix(self, e: &[f64; 9]) -> Self {
        let (x, y, z) = (self.x, self.y, self.z);
        Self::new(
            e[0] * x + e[3] * y + e[6] * z,
            e[1] * x + e[4] * y + e[7] * z,
            e[2] * x + e[5] * y + e[8] * z,
        )
        .normalize()
    }
}

const IDENTITY4: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// `Matrix4.makeBasis( xAxis, yAxis, zAxis )`.
fn make_basis(x: V3, y: V3, z: V3) -> [f64; 16] {
    [
        x.x, x.y, x.z, 0.0, y.x, y.y, y.z, 0.0, z.x, z.y, z.z, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

/// `Matrix3.getNormalMatrix( m )`: `setFromMatrix4( m ).invert().transpose()`.
fn get_normal_matrix(me: &[f64; 16]) -> [f64; 9] {
    // setFromMatrix4 (column-major upper-left 3x3)
    let te = [
        me[0], me[1], me[2], me[4], me[5], me[6], me[8], me[9], me[10],
    ];
    // invert
    let (n11, n21, n31) = (te[0], te[1], te[2]);
    let (n12, n22, n32) = (te[3], te[4], te[5]);
    let (n13, n23, n33) = (te[6], te[7], te[8]);
    let t11 = n33 * n22 - n32 * n23;
    let t12 = n32 * n13 - n33 * n12;
    let t13 = n23 * n12 - n22 * n13;
    let det = n11 * t11 + n21 * t12 + n31 * t13;
    let inv = if det == 0.0 {
        [0.0; 9]
    } else {
        let d = 1.0 / det;
        [
            t11 * d,
            (n31 * n23 - n33 * n21) * d,
            (n32 * n21 - n31 * n22) * d,
            t12 * d,
            (n33 * n11 - n31 * n13) * d,
            (n31 * n12 - n32 * n11) * d,
            t13 * d,
            (n21 * n13 - n23 * n11) * d,
            (n22 * n11 - n21 * n12) * d,
        ]
    };
    // transpose
    [
        inv[0], inv[3], inv[6], inv[1], inv[4], inv[7], inv[2], inv[5], inv[8],
    ]
}

/// `getPoints( size )`: 15 points on a circle of radius `0.01 * size`.
fn get_points(size: f64) -> Vec<V3> {
    let pi2 = PI * 2.0;
    let sides = 15;
    let radius = 0.01 * size;
    (0..sides)
        .map(|i| {
            let angle = (i as f64 / sides as f64) * pi2;
            V3::new(angle.sin() * radius, angle.cos() * radius, 0.0)
        })
        .collect()
}

/// Mutable views of the three attributes; stores past the end are dropped
/// like `Float32Array` stores.
struct Buffers<'a> {
    positions: &'a mut BufferAttribute<f32>,
    normals: &'a mut BufferAttribute<f32>,
    colors: &'a mut BufferAttribute<f32>,
}
fn store(attribute: &mut BufferAttribute<f32>, vertex: usize, v: [f64; 3]) {
    let Some(offset) = vertex.checked_mul(3) else {
        return;
    };
    let array = attribute.array_mut();
    for (k, value) in v.into_iter().enumerate() {
        if let Some(slot) = offset.checked_add(k).and_then(|i| array.get_mut(i)) {
            *slot = value as f32;
        }
    }
}
impl Buffers<'_> {
    fn position(&mut self, vertex: usize, v: V3) {
        store(self.positions, vertex, [v.x, v.y, v.z]);
    }
    fn normal(&mut self, vertex: usize, v: V3) {
        store(self.normals, vertex, [v.x, v.y, v.z]);
    }
    fn color(&mut self, vertex: usize, c: [f64; 3]) {
        store(self.colors, vertex, c);
    }
}

fn clamped_range(
    attribute: &mut BufferAttribute<f32>,
    start: usize,
    count: usize,
) -> Result<(), AttributeError> {
    let len = attribute.array().len();
    let start = start.min(len);
    let count = count.min(len - start);
    if count == 0 {
        return Ok(());
    }
    attribute.add_update_range(start, count)
}

/// r188 `TubePainter`: paints tube-like meshes along a sequence of points.
#[derive(Clone, Debug)]
pub struct TubePainter {
    mesh: TubePainterMesh,

    vector: V3,
    color1: [f64; 3],
    color2: [f64; 3],
    size1: f64,
    size2: f64,

    direction: V3,
    normal: V3,
    side: V3,
    point1: V3,
    point2: V3,
    matrix1: [f64; 16],
    matrix2: [f64; 16],
    last_normal: V3,
    prev_direction: V3,
    rotation_axis: V3,
    is_first_segment: bool,
    end_cap_start_index: Option<usize>,
    end_cap_vertex_count: usize,

    /// `count` of `update()` (vertices already flagged for upload).
    update_count: usize,
}

impl Default for TubePainter {
    fn default() -> Self {
        Self::new()
    }
}

impl TubePainter {
    /// Allocates the three `BUFFER_SIZE` dynamic attributes (36 MB in all, as
    /// in JS).
    pub fn new() -> Self {
        let mut geometry = BufferGeometryData::new();
        for name in ["position", "normal", "color"] {
            // BUFFER_SIZE is a multiple of 3 and below the crate scalar limit.
            if let Ok(mut attribute) =
                BufferAttribute::new(vec![0f32; TUBE_PAINTER_BUFFER_SIZE], 3, false)
            {
                attribute.set_usage(BufferUsage::Dynamic);
                let _ = geometry.set_attribute(name, attribute);
            }
        }
        geometry.draw_range.count = Some(0);
        Self {
            mesh: TubePainterMesh {
                geometry,
                material: TubePainterMaterial {
                    vertex_colors: true,
                },
                frustum_culled: false,
            },
            vector: V3::default(),
            color1: [1.0, 1.0, 1.0],
            color2: [1.0, 1.0, 1.0],
            size1: 1.0,
            size2: 1.0,
            direction: V3::default(),
            normal: V3::default(),
            side: V3::default(),
            point1: V3::default(),
            point2: V3::default(),
            matrix1: IDENTITY4,
            matrix2: IDENTITY4,
            last_normal: V3::default(),
            prev_direction: V3::default(),
            rotation_axis: V3::default(),
            is_first_segment: true,
            end_cap_start_index: None,
            end_cap_vertex_count: 0,
            update_count: 0,
        }
    }

    /// The painted tube mesh (`painter.mesh`).
    pub fn mesh(&self) -> &TubePainterMesh {
        &self.mesh
    }

    /// Takes the mesh record out of the painter.
    pub fn into_mesh(self) -> TubePainterMesh {
        self.mesh
    }

    /// `geometry.drawRange.count`.
    pub fn draw_count(&self) -> usize {
        self.mesh.geometry.draw_range.count.unwrap_or(0)
    }

    fn set_draw_count(&mut self, count: usize) {
        self.mesh.geometry.draw_range.count = Some(count);
    }

    fn buffers(geometry: &mut BufferGeometryData) -> Option<Buffers<'_>> {
        let (mut p, mut n, mut c) = (None, None, None);
        for (name, attribute) in geometry.attributes.iter_mut() {
            if let AttributeData::F32(a) = attribute {
                match name.as_str() {
                    "position" => p = Some(a),
                    "normal" => n = Some(a),
                    "color" => c = Some(a),
                    _ => {}
                }
            }
        }
        Some(Buffers {
            positions: p?,
            normals: n?,
            colors: c?,
        })
    }

    /// `addCap( position, matrix, isEndCap, capSize )`.
    fn add_cap(&mut self, position: V3, matrix: [f64; 16], is_end_cap: bool, cap_size: f64) {
        let mut count = self.draw_count();
        let color1 = self.color1;

        let points = get_points(cap_size);
        let sides = points.len();
        let radius = 0.01 * cap_size;
        let lat_segments = 4;
        let direction_sign = if is_end_cap { -1.0 } else { 1.0 };

        let normal_matrix = get_normal_matrix(&matrix);

        let Some(mut b) = Self::buffers(&mut self.mesh.geometry) else {
            return;
        };

        for lat in 0..lat_segments {
            let phi1 = (lat as f64 / lat_segments as f64) * PI * 0.5;
            let phi2 = ((lat + 1) as f64 / lat_segments as f64) * PI * 0.5;

            let z1 = phi1.sin() * radius * direction_sign;
            let r1 = phi1.cos() * radius;

            let z2 = phi2.sin() * radius * direction_sign;
            let r2 = phi2.cos() * radius;

            for i in 0..sides {
                let theta1 = (i as f64 / sides as f64) * PI * 2.0;
                let theta2 = ((i + 1) as f64 / sides as f64) * PI * 2.0;

                // First ring
                let x1 = theta1.sin() * r1;
                let y1 = theta1.cos() * r1;

                let x2 = theta2.sin() * r1;
                let y2 = theta2.cos() * r1;

                // Second ring
                let x3 = theta1.sin() * r2;
                let y3 = theta1.cos() * r2;

                let x4 = theta2.sin() * r2;
                let y4 = theta2.cos() * r2;

                // Transform to world space
                let vector1 = V3::new(x1, y1, z1).apply_matrix4(&matrix).add(position);
                let vector2 = V3::new(x2, y2, z1).apply_matrix4(&matrix).add(position);
                let vector3 = V3::new(x3, y3, z2).apply_matrix4(&matrix).add(position);
                let vector4 = V3::new(x4, y4, z2).apply_matrix4(&matrix).add(position);

                // First triangle
                self.normal = V3::new(x1, y1, z1).apply_normal_matrix(&normal_matrix);
                self.vector = V3::new(x2, y2, z1).apply_normal_matrix(&normal_matrix);
                self.side = V3::new(x3, y3, z2).apply_normal_matrix(&normal_matrix);

                if is_end_cap {
                    b.position(count, vector1);
                    b.position(count + 1, vector2);
                    b.position(count + 2, vector3);

                    b.normal(count, self.normal);
                    b.normal(count + 1, self.vector);
                    b.normal(count + 2, self.side);
                } else {
                    b.position(count, vector1);
                    b.position(count + 1, vector3);
                    b.position(count + 2, vector2);

                    b.normal(count, self.normal);
                    b.normal(count + 1, self.side);
                    b.normal(count + 2, self.vector);
                }

                b.color(count, color1);
                b.color(count + 1, color1);
                b.color(count + 2, color1);

                count += 3;

                // Second triangle
                if r2 > 0.001 {
                    self.normal = V3::new(x2, y2, z1).apply_normal_matrix(&normal_matrix);
                    self.vector = V3::new(x4, y4, z2).apply_normal_matrix(&normal_matrix);
                    self.side = V3::new(x3, y3, z2).apply_normal_matrix(&normal_matrix);

                    if is_end_cap {
                        b.position(count, vector2);
                        b.position(count + 1, vector4);
                        b.position(count + 2, vector3);

                        b.normal(count, self.normal);
                        b.normal(count + 1, self.vector);
                        b.normal(count + 2, self.side);
                    } else {
                        b.position(count, vector3);
                        b.position(count + 1, vector4);
                        b.position(count + 2, vector2);

                        b.normal(count, self.side);
                        b.normal(count + 1, self.vector);
                        b.normal(count + 2, self.normal);
                    }

                    b.color(count, color1);
                    b.color(count + 1, color1);
                    b.color(count + 2, color1);

                    count += 3;
                }
            }
        }

        self.set_draw_count(count);
    }

    /// `updateEndCap( position, matrix, capSize )`.
    fn update_end_cap(
        &mut self,
        position: V3,
        matrix: [f64; 16],
        cap_size: f64,
    ) -> Result<(), AttributeError> {
        let Some(end_cap_start_index) = self.end_cap_start_index else {
            return Ok(());
        };
        let end_cap_vertex_count = self.end_cap_vertex_count;
        let color1 = self.color1;

        let points = get_points(cap_size);
        let sides = points.len();
        let radius = 0.01 * cap_size;
        let lat_segments = 4;

        let normal_matrix = get_normal_matrix(&matrix);

        let mut count = end_cap_start_index;

        let Some(mut b) = Self::buffers(&mut self.mesh.geometry) else {
            return Ok(());
        };

        for lat in 0..lat_segments {
            let phi1 = (lat as f64 / lat_segments as f64) * PI * 0.5;
            let phi2 = ((lat + 1) as f64 / lat_segments as f64) * PI * 0.5;

            let z1 = -phi1.sin() * radius;
            let r1 = phi1.cos() * radius;

            let z2 = -phi2.sin() * radius;
            let r2 = phi2.cos() * radius;

            for i in 0..sides {
                let theta1 = (i as f64 / sides as f64) * PI * 2.0;
                let theta2 = ((i + 1) as f64 / sides as f64) * PI * 2.0;

                // First ring
                let x1 = theta1.sin() * r1;
                let y1 = theta1.cos() * r1;

                let x2 = theta2.sin() * r1;
                let y2 = theta2.cos() * r1;

                // Second ring
                let x3 = theta1.sin() * r2;
                let y3 = theta1.cos() * r2;

                let x4 = theta2.sin() * r2;
                let y4 = theta2.cos() * r2;

                // Transform positions to world space
                let vector1 = V3::new(x1, y1, z1).apply_matrix4(&matrix).add(position);
                let vector2 = V3::new(x2, y2, z1).apply_matrix4(&matrix).add(position);
                let vector3 = V3::new(x3, y3, z2).apply_matrix4(&matrix).add(position);
                let vector4 = V3::new(x4, y4, z2).apply_matrix4(&matrix).add(position);

                // Transform normals to world space
                self.normal = V3::new(x1, y1, z1).apply_normal_matrix(&normal_matrix);
                self.vector = V3::new(x2, y2, z1).apply_normal_matrix(&normal_matrix);
                self.side = V3::new(x3, y3, z2).apply_normal_matrix(&normal_matrix);

                // First triangle
                b.position(count, vector1);
                b.position(count + 1, vector2);
                b.position(count + 2, vector3);

                b.normal(count, self.normal);
                b.normal(count + 1, self.vector);
                b.normal(count + 2, self.side);

                b.color(count, color1);
                b.color(count + 1, color1);
                b.color(count + 2, color1);

                count += 3;

                // Second triangle
                if r2 > 0.001 {
                    self.normal = V3::new(x2, y2, z1).apply_normal_matrix(&normal_matrix);
                    self.vector = V3::new(x4, y4, z2).apply_normal_matrix(&normal_matrix);
                    self.side = V3::new(x3, y3, z2).apply_normal_matrix(&normal_matrix);

                    b.position(count, vector2);
                    b.position(count + 1, vector4);
                    b.position(count + 2, vector3);

                    b.normal(count, self.normal);
                    b.normal(count + 1, self.vector);
                    b.normal(count + 2, self.side);

                    b.color(count, color1);
                    b.color(count + 1, color1);
                    b.color(count + 2, color1);

                    count += 3;
                }
            }
        }

        let start = end_cap_start_index.saturating_mul(3);
        let len = end_cap_vertex_count.saturating_mul(3);
        clamped_range(b.positions, start, len)?;
        clamped_range(b.normals, start, len)?;
        clamped_range(b.colors, start, len)?;
        Ok(())
    }

    /// `stroke( position1, position2, matrix1, matrix2, size1, size2 )`.
    fn stroke(
        &mut self,
        position1: V3,
        position2: V3,
        matrix1: [f64; 16],
        matrix2: [f64; 16],
        size1: f64,
        size2: f64,
    ) {
        if position1.distance_to_squared(position2) == 0.0 {
            return;
        }

        let mut count = self.draw_count();
        let (color1, color2) = (self.color1, self.color2);

        let points1 = get_points(size1);
        let points2 = get_points(size2);

        let normal_matrix1 = get_normal_matrix(&matrix1);
        let normal_matrix2 = get_normal_matrix(&matrix2);

        let Some(mut b) = Self::buffers(&mut self.mesh.geometry) else {
            return;
        };

        let il = points2.len();
        for i in 0..il {
            let vertex1_2 = points2[i];
            let vertex2_2 = points2[(i + 1) % il];
            let vertex1_1 = points1[i];
            let vertex2_1 = points1[(i + 1) % il];

            let vector1 = vertex1_2.apply_matrix4(&matrix2).add(position2);
            let vector2 = vertex2_2.apply_matrix4(&matrix2).add(position2);
            let vector3 = vertex2_1.apply_matrix4(&matrix1).add(position1);
            let vector4 = vertex1_1.apply_matrix4(&matrix1).add(position1);

            b.position(count, vector1);
            b.position(count + 1, vector2);
            b.position(count + 2, vector4);

            b.position(count + 3, vector2);
            b.position(count + 4, vector3);
            b.position(count + 5, vector4);

            let vector1 = vertex1_2.apply_normal_matrix(&normal_matrix2);
            let vector2 = vertex2_2.apply_normal_matrix(&normal_matrix2);
            let vector3 = vertex2_1.apply_normal_matrix(&normal_matrix1);
            let vector4 = vertex1_1.apply_normal_matrix(&normal_matrix1);

            b.normal(count, vector1);
            b.normal(count + 1, vector2);
            b.normal(count + 2, vector4);

            b.normal(count + 3, vector2);
            b.normal(count + 4, vector3);
            b.normal(count + 5, vector4);

            b.color(count, color2);
            b.color(count + 1, color2);
            b.color(count + 2, color1);

            b.color(count + 3, color2);
            b.color(count + 4, color1);
            b.color(count + 5, color1);

            count += 6;
        }

        self.set_draw_count(count);
    }

    /// `calculateRMF()`.
    fn calculate_rmf(&mut self) {
        let direction = self.direction;
        if self.is_first_segment {
            if direction.y.abs() < 0.99 {
                self.vector = direction.scale(direction.y);
                self.normal = V3::new(0.0, 1.0, 0.0).sub(self.vector).normalize();
            } else {
                self.vector = direction.scale(direction.x);
                self.normal = V3::new(1.0, 0.0, 0.0).sub(self.vector).normalize();
            }
        } else {
            self.rotation_axis = V3::cross(self.prev_direction, direction);

            let rot_axis_length = self.rotation_axis.length();

            if rot_axis_length > 0.0001 {
                self.rotation_axis = self.rotation_axis.scale(1.0 / rot_axis_length);
                self.vector = self.prev_direction.add(direction);
                let c1 = -2.0 / (1.0 + self.prev_direction.dot(direction));
                let dot = self.last_normal.dot(self.vector);
                self.normal = self.last_normal.add(self.vector.scale(c1 * dot));
            } else {
                self.normal = self.last_normal;
            }
        }

        self.side = V3::cross(direction, self.normal).normalize();
        self.normal = V3::cross(self.side, direction).normalize();

        if !self.is_first_segment {
            let smooth_factor = 0.3;

            self.normal = self
                .normal
                .lerp(self.last_normal, smooth_factor)
                .normalize();
            self.side = V3::cross(direction, self.normal).normalize();
            self.normal = V3::cross(self.side, direction).normalize();
        }

        self.last_normal = self.normal;
        self.prev_direction = direction;

        self.vector = direction.scale(-1.0);
        self.matrix1 = make_basis(self.side, self.normal, self.vector);
    }

    /// `moveTo( position )`: moves the current painting position.
    pub fn move_to(&mut self, position: [f64; 3]) {
        self.point2 = V3::new(position[0], position[1], position[2]);

        self.last_normal = V3::new(0.0, 1.0, 0.0);

        self.is_first_segment = true;

        self.end_cap_start_index = None;
        self.end_cap_vertex_count = 0;
    }

    /// `lineTo( position )`: draws a stroke from the current position.
    pub fn line_to(&mut self, position: [f64; 3]) -> Result<(), AttributeError> {
        self.point1 = V3::new(position[0], position[1], position[2]);

        self.direction = self.point1.sub(self.point2);

        let length = self.direction.length();

        if length == 0.0 {
            return Ok(());
        }

        self.direction = self.direction.normalize();

        self.calculate_rmf();

        if self.is_first_segment {
            self.color2 = self.color1;
            self.size2 = self.size1;

            self.matrix2 = self.matrix1;

            self.add_cap(self.point2, self.matrix2, false, self.size2);

            // End cap is added immediately after start cap and updated in-place
            let start = self.draw_count();
            self.end_cap_start_index = Some(start);
            self.add_cap(self.point1, self.matrix1, true, self.size1);
            self.end_cap_vertex_count = self.draw_count() - start;
        }

        self.stroke(
            self.point1,
            self.point2,
            self.matrix1,
            self.matrix2,
            self.size1,
            self.size2,
        );

        self.update_end_cap(self.point1, self.matrix1, self.size1)?;

        self.point2 = self.point1;
        self.matrix2 = self.matrix1;

        self.color2 = self.color1;
        self.size2 = self.size1;

        self.is_first_segment = false;
        Ok(())
    }

    /// `setSize( value )`: size of newly painted segments.
    pub fn set_size(&mut self, value: f64) {
        self.size1 = value;
    }

    /// `setColor( value )`: color of newly painted segments.
    pub fn set_color(&mut self, value: Color) {
        self.color1 = [value.r as f64, value.g as f64, value.b as f64];
    }

    /// `update()`: records update ranges for the vertices painted since the
    /// last call and flags the attributes (`needsUpdate = true`).
    pub fn update(&mut self) -> Result<(), AttributeError> {
        let start = self.update_count;
        let end = self.draw_count();

        if start == end {
            return Ok(());
        }

        let Some(b) = Self::buffers(&mut self.mesh.geometry) else {
            return Ok(());
        };
        // `drawRange.count` never decreases, so `end >= start` as in JS.
        let (s, n) = (
            start.saturating_mul(3),
            end.saturating_sub(start).saturating_mul(3),
        );

        clamped_range(b.positions, s, n)?;
        b.positions.mark_needs_update()?;

        clamped_range(b.normals, s, n)?;
        b.normals.mark_needs_update()?;

        clamped_range(b.colors, s, n)?;
        b.colors.mark_needs_update()?;

        self.update_count = end;
        Ok(())
    }
}
