//! Source-level replication of Three.js r188
//! examples/jsm/geometries/TeapotGeometry.js (pinned commit
//! ef8cc6431ec0caea30aa9326dcf5d55d83f77391, MIT). The Newell/Blinn
//! teapot patch and vertex tables are copied verbatim from the source.
//!
//! The source evaluates bicubic Bezier patches with `Matrix4`/`Vector4` in
//! f64 and stores Float32 attributes; this port does the same, including the
//! degenerate-triangle test on the stored Float32 positions.
use crate::{BufferGeometry, GeometryError, Vector2, Vector3};
use std::ops::Deref;

// 32 * 4 * 4 Bezier spline patches
#[rustfmt::skip]
const TEAPOT_PATCHES: [u16; 512] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
    3, 16, 17, 18, 7, 19, 20, 21, 11, 22, 23, 24, 15, 25, 26, 27,
    18, 28, 29, 30, 21, 31, 32, 33, 24, 34, 35, 36, 27, 37, 38, 39,
    30, 40, 41, 0, 33, 42, 43, 4, 36, 44, 45, 8, 39, 46, 47, 12,
    12, 13, 14, 15, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59,
    15, 25, 26, 27, 51, 60, 61, 62, 55, 63, 64, 65, 59, 66, 67, 68,
    27, 37, 38, 39, 62, 69, 70, 71, 65, 72, 73, 74, 68, 75, 76, 77,
    39, 46, 47, 12, 71, 78, 79, 48, 74, 80, 81, 52, 77, 82, 83, 56,
    56, 57, 58, 59, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95,
    59, 66, 67, 68, 87, 96, 97, 98, 91, 99, 100, 101, 95, 102, 103, 104,
    68, 75, 76, 77, 98, 105, 106, 107, 101, 108, 109, 110, 104, 111, 112, 113,
    77, 82, 83, 56, 107, 114, 115, 84, 110, 116, 117, 88, 113, 118, 119, 92,
    120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135,
    123, 136, 137, 120, 127, 138, 139, 124, 131, 140, 141, 128, 135, 142, 143, 132,
    132, 133, 134, 135, 144, 145, 146, 147, 148, 149, 150, 151, 68, 152, 153, 154,
    135, 142, 143, 132, 147, 155, 156, 144, 151, 157, 158, 148, 154, 159, 160, 68,
    161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176,
    164, 177, 178, 161, 168, 179, 180, 165, 172, 181, 182, 169, 176, 183, 184, 173,
    173, 174, 175, 176, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, 195, 196,
    176, 183, 184, 173, 188, 197, 198, 185, 192, 199, 200, 189, 196, 201, 202, 193,
    203, 203, 203, 203, 204, 205, 206, 207, 208, 208, 208, 208, 209, 210, 211, 212,
    203, 203, 203, 203, 207, 213, 214, 215, 208, 208, 208, 208, 212, 216, 217, 218,
    203, 203, 203, 203, 215, 219, 220, 221, 208, 208, 208, 208, 218, 222, 223, 224,
    203, 203, 203, 203, 221, 225, 226, 204, 208, 208, 208, 208, 224, 227, 228, 209,
    209, 210, 211, 212, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240,
    212, 216, 217, 218, 232, 241, 242, 243, 236, 244, 245, 246, 240, 247, 248, 249,
    218, 222, 223, 224, 243, 250, 251, 252, 246, 253, 254, 255, 249, 256, 257, 258,
    224, 227, 228, 209, 252, 259, 260, 229, 255, 261, 262, 233, 258, 263, 264, 237,
    265, 265, 265, 265, 266, 267, 268, 269, 270, 271, 272, 273, 92, 119, 118, 113,
    265, 265, 265, 265, 269, 274, 275, 276, 273, 277, 278, 279, 113, 112, 111, 104,
    265, 265, 265, 265, 276, 280, 281, 282, 279, 283, 284, 285, 104, 103, 102, 95,
    265, 265, 265, 265, 282, 286, 287, 266, 285, 288, 289, 270, 95, 94, 93, 92,
];

#[rustfmt::skip]
const TEAPOT_VERTICES: [f64; 870] = [
    1.4, 0.0, 2.4,
    1.4, -0.784, 2.4,
    0.784, -1.4, 2.4,
    0.0, -1.4, 2.4,
    1.3375, 0.0, 2.53125,
    1.3375, -0.749, 2.53125,
    0.749, -1.3375, 2.53125,
    0.0, -1.3375, 2.53125,
    1.4375, 0.0, 2.53125,
    1.4375, -0.805, 2.53125,
    0.805, -1.4375, 2.53125,
    0.0, -1.4375, 2.53125,
    1.5, 0.0, 2.4,
    1.5, -0.84, 2.4,
    0.84, -1.5, 2.4,
    0.0, -1.5, 2.4,
    -0.784, -1.4, 2.4,
    -1.4, -0.784, 2.4,
    -1.4, 0.0, 2.4,
    -0.749, -1.3375, 2.53125,
    -1.3375, -0.749, 2.53125,
    -1.3375, 0.0, 2.53125,
    -0.805, -1.4375, 2.53125,
    -1.4375, -0.805, 2.53125,
    -1.4375, 0.0, 2.53125,
    -0.84, -1.5, 2.4,
    -1.5, -0.84, 2.4,
    -1.5, 0.0, 2.4,
    -1.4, 0.784, 2.4,
    -0.784, 1.4, 2.4,
    0.0, 1.4, 2.4,
    -1.3375, 0.749, 2.53125,
    -0.749, 1.3375, 2.53125,
    0.0, 1.3375, 2.53125,
    -1.4375, 0.805, 2.53125,
    -0.805, 1.4375, 2.53125,
    0.0, 1.4375, 2.53125,
    -1.5, 0.84, 2.4,
    -0.84, 1.5, 2.4,
    0.0, 1.5, 2.4,
    0.784, 1.4, 2.4,
    1.4, 0.784, 2.4,
    0.749, 1.3375, 2.53125,
    1.3375, 0.749, 2.53125,
    0.805, 1.4375, 2.53125,
    1.4375, 0.805, 2.53125,
    0.84, 1.5, 2.4,
    1.5, 0.84, 2.4,
    1.75, 0.0, 1.875,
    1.75, -0.98, 1.875,
    0.98, -1.75, 1.875,
    0.0, -1.75, 1.875,
    2.0, 0.0, 1.35,
    2.0, -1.12, 1.35,
    1.12, -2.0, 1.35,
    0.0, -2.0, 1.35,
    2.0, 0.0, 0.9,
    2.0, -1.12, 0.9,
    1.12, -2.0, 0.9,
    0.0, -2.0, 0.9,
    -0.98, -1.75, 1.875,
    -1.75, -0.98, 1.875,
    -1.75, 0.0, 1.875,
    -1.12, -2.0, 1.35,
    -2.0, -1.12, 1.35,
    -2.0, 0.0, 1.35,
    -1.12, -2.0, 0.9,
    -2.0, -1.12, 0.9,
    -2.0, 0.0, 0.9,
    -1.75, 0.98, 1.875,
    -0.98, 1.75, 1.875,
    0.0, 1.75, 1.875,
    -2.0, 1.12, 1.35,
    -1.12, 2.0, 1.35,
    0.0, 2.0, 1.35,
    -2.0, 1.12, 0.9,
    -1.12, 2.0, 0.9,
    0.0, 2.0, 0.9,
    0.98, 1.75, 1.875,
    1.75, 0.98, 1.875,
    1.12, 2.0, 1.35,
    2.0, 1.12, 1.35,
    1.12, 2.0, 0.9,
    2.0, 1.12, 0.9,
    2.0, 0.0, 0.45,
    2.0, -1.12, 0.45,
    1.12, -2.0, 0.45,
    0.0, -2.0, 0.45,
    1.5, 0.0, 0.225,
    1.5, -0.84, 0.225,
    0.84, -1.5, 0.225,
    0.0, -1.5, 0.225,
    1.5, 0.0, 0.15,
    1.5, -0.84, 0.15,
    0.84, -1.5, 0.15,
    0.0, -1.5, 0.15,
    -1.12, -2.0, 0.45,
    -2.0, -1.12, 0.45,
    -2.0, 0.0, 0.45,
    -0.84, -1.5, 0.225,
    -1.5, -0.84, 0.225,
    -1.5, 0.0, 0.225,
    -0.84, -1.5, 0.15,
    -1.5, -0.84, 0.15,
    -1.5, 0.0, 0.15,
    -2.0, 1.12, 0.45,
    -1.12, 2.0, 0.45,
    0.0, 2.0, 0.45,
    -1.5, 0.84, 0.225,
    -0.84, 1.5, 0.225,
    0.0, 1.5, 0.225,
    -1.5, 0.84, 0.15,
    -0.84, 1.5, 0.15,
    0.0, 1.5, 0.15,
    1.12, 2.0, 0.45,
    2.0, 1.12, 0.45,
    0.84, 1.5, 0.225,
    1.5, 0.84, 0.225,
    0.84, 1.5, 0.15,
    1.5, 0.84, 0.15,
    -1.6, 0.0, 2.025,
    -1.6, -0.3, 2.025,
    -1.5, -0.3, 2.25,
    -1.5, 0.0, 2.25,
    -2.3, 0.0, 2.025,
    -2.3, -0.3, 2.025,
    -2.5, -0.3, 2.25,
    -2.5, 0.0, 2.25,
    -2.7, 0.0, 2.025,
    -2.7, -0.3, 2.025,
    -3.0, -0.3, 2.25,
    -3.0, 0.0, 2.25,
    -2.7, 0.0, 1.8,
    -2.7, -0.3, 1.8,
    -3.0, -0.3, 1.8,
    -3.0, 0.0, 1.8,
    -1.5, 0.3, 2.25,
    -1.6, 0.3, 2.025,
    -2.5, 0.3, 2.25,
    -2.3, 0.3, 2.025,
    -3.0, 0.3, 2.25,
    -2.7, 0.3, 2.025,
    -3.0, 0.3, 1.8,
    -2.7, 0.3, 1.8,
    -2.7, 0.0, 1.575,
    -2.7, -0.3, 1.575,
    -3.0, -0.3, 1.35,
    -3.0, 0.0, 1.35,
    -2.5, 0.0, 1.125,
    -2.5, -0.3, 1.125,
    -2.65, -0.3, 0.9375,
    -2.65, 0.0, 0.9375,
    -2.0, -0.3, 0.9,
    -1.9, -0.3, 0.6,
    -1.9, 0.0, 0.6,
    -3.0, 0.3, 1.35,
    -2.7, 0.3, 1.575,
    -2.65, 0.3, 0.9375,
    -2.5, 0.3, 1.125,
    -1.9, 0.3, 0.6,
    -2.0, 0.3, 0.9,
    1.7, 0.0, 1.425,
    1.7, -0.66, 1.425,
    1.7, -0.66, 0.6,
    1.7, 0.0, 0.6,
    2.6, 0.0, 1.425,
    2.6, -0.66, 1.425,
    3.1, -0.66, 0.825,
    3.1, 0.0, 0.825,
    2.3, 0.0, 2.1,
    2.3, -0.25, 2.1,
    2.4, -0.25, 2.025,
    2.4, 0.0, 2.025,
    2.7, 0.0, 2.4,
    2.7, -0.25, 2.4,
    3.3, -0.25, 2.4,
    3.3, 0.0, 2.4,
    1.7, 0.66, 0.6,
    1.7, 0.66, 1.425,
    3.1, 0.66, 0.825,
    2.6, 0.66, 1.425,
    2.4, 0.25, 2.025,
    2.3, 0.25, 2.1,
    3.3, 0.25, 2.4,
    2.7, 0.25, 2.4,
    2.8, 0.0, 2.475,
    2.8, -0.25, 2.475,
    3.525, -0.25, 2.49375,
    3.525, 0.0, 2.49375,
    2.9, 0.0, 2.475,
    2.9, -0.15, 2.475,
    3.45, -0.15, 2.5125,
    3.45, 0.0, 2.5125,
    2.8, 0.0, 2.4,
    2.8, -0.15, 2.4,
    3.2, -0.15, 2.4,
    3.2, 0.0, 2.4,
    3.525, 0.25, 2.49375,
    2.8, 0.25, 2.475,
    3.45, 0.15, 2.5125,
    2.9, 0.15, 2.475,
    3.2, 0.15, 2.4,
    2.8, 0.15, 2.4,
    0.0, 0.0, 3.15,
    0.8, 0.0, 3.15,
    0.8, -0.45, 3.15,
    0.45, -0.8, 3.15,
    0.0, -0.8, 3.15,
    0.0, 0.0, 2.85,
    0.2, 0.0, 2.7,
    0.2, -0.112, 2.7,
    0.112, -0.2, 2.7,
    0.0, -0.2, 2.7,
    -0.45, -0.8, 3.15,
    -0.8, -0.45, 3.15,
    -0.8, 0.0, 3.15,
    -0.112, -0.2, 2.7,
    -0.2, -0.112, 2.7,
    -0.2, 0.0, 2.7,
    -0.8, 0.45, 3.15,
    -0.45, 0.8, 3.15,
    0.0, 0.8, 3.15,
    -0.2, 0.112, 2.7,
    -0.112, 0.2, 2.7,
    0.0, 0.2, 2.7,
    0.45, 0.8, 3.15,
    0.8, 0.45, 3.15,
    0.112, 0.2, 2.7,
    0.2, 0.112, 2.7,
    0.4, 0.0, 2.55,
    0.4, -0.224, 2.55,
    0.224, -0.4, 2.55,
    0.0, -0.4, 2.55,
    1.3, 0.0, 2.55,
    1.3, -0.728, 2.55,
    0.728, -1.3, 2.55,
    0.0, -1.3, 2.55,
    1.3, 0.0, 2.4,
    1.3, -0.728, 2.4,
    0.728, -1.3, 2.4,
    0.0, -1.3, 2.4,
    -0.224, -0.4, 2.55,
    -0.4, -0.224, 2.55,
    -0.4, 0.0, 2.55,
    -0.728, -1.3, 2.55,
    -1.3, -0.728, 2.55,
    -1.3, 0.0, 2.55,
    -0.728, -1.3, 2.4,
    -1.3, -0.728, 2.4,
    -1.3, 0.0, 2.4,
    -0.4, 0.224, 2.55,
    -0.224, 0.4, 2.55,
    0.0, 0.4, 2.55,
    -1.3, 0.728, 2.55,
    -0.728, 1.3, 2.55,
    0.0, 1.3, 2.55,
    -1.3, 0.728, 2.4,
    -0.728, 1.3, 2.4,
    0.0, 1.3, 2.4,
    0.224, 0.4, 2.55,
    0.4, 0.224, 2.55,
    0.728, 1.3, 2.55,
    1.3, 0.728, 2.55,
    0.728, 1.3, 2.4,
    1.3, 0.728, 2.4,
    0.0, 0.0, 0.0,
    1.425, 0.0, 0.0,
    1.425, 0.798, 0.0,
    0.798, 1.425, 0.0,
    0.0, 1.425, 0.0,
    1.5, 0.0, 0.075,
    1.5, 0.84, 0.075,
    0.84, 1.5, 0.075,
    0.0, 1.5, 0.075,
    -0.798, 1.425, 0.0,
    -1.425, 0.798, 0.0,
    -1.425, 0.0, 0.0,
    -0.84, 1.5, 0.075,
    -1.5, 0.84, 0.075,
    -1.5, 0.0, 0.075,
    -1.425, -0.798, 0.0,
    -0.798, -1.425, 0.0,
    0.0, -1.425, 0.0,
    -1.5, -0.84, 0.075,
    -0.84, -1.5, 0.075,
    0.0, -1.5, 0.075,
    0.798, -1.425, 0.0,
    1.425, -0.798, 0.0,
    0.84, -1.5, 0.075,
    1.5, -0.84, 0.075,
];

/// Constructor arguments of r188 `TeapotGeometry`, with the same defaults:
/// `size = 50, segments = 10, bottom = lid = body = fitLid = blinn = true`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeapotOptions {
    pub size: f64,
    pub segments: f64,
    pub bottom: bool,
    pub lid: bool,
    pub body: bool,
    pub fit_lid: bool,
    pub blinn: bool,
}
impl Default for TeapotOptions {
    fn default() -> Self {
        Self {
            size: 50.0,
            segments: 10.0,
            bottom: true,
            lid: true,
            body: true,
            fit_lid: true,
            blinn: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TeapotGeometry {
    geometry: BufferGeometry,
    pub parameters: TeapotOptions,
}

const MAX_SEGMENTS: usize = 1024;

impl TeapotGeometry {
    pub const TYPE: &'static str = "TeapotGeometry";
    pub fn new(options: TeapotOptions) -> Result<Self, GeometryError> {
        Ok(Self {
            geometry: build(options)?,
            parameters: options,
        })
    }
    pub fn geometry(&self) -> &BufferGeometry {
        &self.geometry
    }
    pub fn into_geometry(self) -> BufferGeometry {
        self.geometry
    }
}
impl Default for TeapotGeometry {
    fn default() -> Self {
        Self::new(TeapotOptions::default()).expect("default teapot is valid")
    }
}
impl Deref for TeapotGeometry {
    type Target = BufferGeometry;
    fn deref(&self) -> &BufferGeometry {
        &self.geometry
    }
}
impl From<TeapotGeometry> for BufferGeometry {
    fn from(g: TeapotGeometry) -> Self {
        g.geometry
    }
}

type M4 = [[f64; 4]; 4];
fn mul(a: &M4, b: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + a[i][3] * b[3][j];
        }
    }
    r
}
fn transpose(a: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = a[j][i];
        }
    }
    r
}
/// `vector4.applyMatrix4(m).dot(w)` with `m` in row-major `Matrix4.set` order.
fn apply_dot(m: &M4, v: &[f64; 4], w: &[f64; 4]) -> f64 {
    let mut out = 0.0;
    for r in 0..4 {
        let e = m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2] + m[r][3] * v[3];
        out += e * w[r];
    }
    out
}

fn build(o: TeapotOptions) -> Result<BufferGeometry, GeometryError> {
    if !o.size.is_finite() || !o.segments.is_finite() {
        return Err(GeometryError::NonFinite);
    }
    // segments = Math.max( 2, Math.floor( segments ) )
    let segments = o.segments.floor().max(2.0);
    if segments > MAX_SEGMENTS as f64 {
        return Err(GeometryError::TooManyVertices);
    }
    let segments = segments as usize;
    let (bottom, lid, body, fit_lid, blinn) = (o.bottom, o.lid, o.body, o.fit_lid, o.blinn);

    let blinn_scale = 1.3;
    let max_height = 3.15 * if blinn { 1.0 } else { blinn_scale };
    let max_height2 = max_height / 2.0;
    let true_size = o.size / max_height2;

    let mut num_triangles = if bottom {
        (8 * segments - 4) * segments
    } else {
        0
    };
    num_triangles += if lid {
        (16 * segments - 4) * segments
    } else {
        0
    };
    num_triangles += if body { 40 * segments * segments } else { 0 };
    let mut num_vertices = if bottom { 4 } else { 0 };
    num_vertices += if lid { 8 } else { 0 };
    num_vertices += if body { 20 } else { 0 };
    num_vertices *= (segments + 1) * (segments + 1);

    // The source preallocates a Uint32Array of numTriangles * 3 and leaves
    // unused tail entries at 0; the counts are exact for every flag set, so
    // the Vec ends with the same length.
    let mut indices: Vec<u32> = Vec::with_capacity(num_triangles * 3);
    let mut vertices: Vec<Vector3> = Vec::with_capacity(num_vertices);
    let mut normals: Vec<Vector3> = Vec::with_capacity(num_vertices);
    let mut uvs: Vec<Vector2> = Vec::with_capacity(num_vertices);

    let ms: M4 = [
        [-1.0, 3.0, -3.0, 1.0],
        [3.0, -6.0, 3.0, 0.0],
        [-3.0, 3.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
    ];
    let mst = transpose(&ms);
    let mut mgm: [M4; 3] = [[[0.0; 4]; 4]; 3];

    let not_degenerate = |v: &[Vector3], a: usize, b: usize, c: usize| {
        !(v[a] == v[b] || v[a] == v[c] || v[b] == v[c])
    };

    let min_patches = if body { 0 } else { 20 };
    let max_patches = if bottom { 32 } else { 28 };
    let vert_per_row = segments + 1;
    let mut surf_count = 0usize;

    for surf in min_patches..max_patches {
        if !(lid || !(20..28).contains(&surf)) {
            continue;
        }
        for i in 0..3 {
            let mut g = [0.0f64; 16];
            for r in 0..4 {
                for c in 0..4 {
                    g[c * 4 + r] =
                        TEAPOT_VERTICES[TEAPOT_PATCHES[surf * 16 + r * 4 + c] as usize * 3 + i];
                    if fit_lid && (20..28).contains(&surf) && i != 2 {
                        g[c * 4 + r] *= 1.077;
                    }
                    if !blinn && i == 2 {
                        g[c * 4 + r] *= blinn_scale;
                    }
                }
            }
            let gmx: M4 = [
                [g[0], g[1], g[2], g[3]],
                [g[4], g[5], g[6], g[7]],
                [g[8], g[9], g[10], g[11]],
                [g[12], g[13], g[14], g[15]],
            ];
            let tmtx = mul(&gmx, &ms);
            mgm[i] = mul(&mst, &tmtx);
        }
        for sstep in 0..=segments {
            let s = sstep as f64 / segments as f64;
            for tstep in 0..=segments {
                let t = tstep as f64 / segments as f64;
                let (mut sp, mut tp, mut dsp, mut dtp) = ([0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]);
                let (mut sval, mut tval) = (1.0, 1.0);
                let (mut dsval, mut dtval) = (0.0, 0.0);
                for p in (0..4).rev() {
                    sp[p] = sval;
                    tp[p] = tval;
                    sval *= s;
                    tval *= t;
                    if p == 3 {
                        dsp[p] = 0.0;
                        dtp[p] = 0.0;
                        dsval = 1.0;
                        dtval = 1.0;
                    } else {
                        dsp[p] = dsval * (3 - p) as f64;
                        dtp[p] = dtval * (3 - p) as f64;
                        dsval *= s;
                        dtval *= t;
                    }
                }
                let mut vert = [0.0; 3];
                let mut sdir = [0.0; 3];
                let mut tdir = [0.0; 3];
                for i in 0..3 {
                    vert[i] = apply_dot(&mgm[i], &sp, &tp);
                    sdir[i] = apply_dot(&mgm[i], &dsp, &tp);
                    tdir[i] = apply_dot(&mgm[i], &sp, &dtp);
                }
                // norm.crossVectors( vtdir, vsdir ).normalize()
                let mut norm = [
                    tdir[1] * sdir[2] - tdir[2] * sdir[1],
                    tdir[2] * sdir[0] - tdir[0] * sdir[2],
                    tdir[0] * sdir[1] - tdir[1] * sdir[0],
                ];
                let l = (norm[0] * norm[0] + norm[1] * norm[1] + norm[2] * norm[2]).sqrt();
                let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
                norm = norm.map(|x| x / l);
                let norm_out = if vert[0] == 0.0 && vert[1] == 0.0 {
                    [0.0, if vert[2] > max_height2 { 1.0 } else { -1.0 }, 0.0]
                } else {
                    [norm[0], norm[2], -norm[1]]
                };
                vertices.push(Vector3::new(
                    (true_size * vert[0]) as f32,
                    (true_size * (vert[2] - max_height2)) as f32,
                    (-true_size * vert[1]) as f32,
                ));
                normals.push(Vector3::new(
                    norm_out[0] as f32,
                    norm_out[1] as f32,
                    norm_out[2] as f32,
                ));
                uvs.push(Vector2::new((1.0 - t) as f32, (1.0 - s) as f32));
            }
        }
        for sstep in 0..segments {
            for tstep in 0..segments {
                let v1 = surf_count * vert_per_row * vert_per_row + sstep * vert_per_row + tstep;
                let v2 = v1 + 1;
                let v3 = v2 + vert_per_row;
                let v4 = v1 + vert_per_row;
                if not_degenerate(&vertices, v1, v2, v3) {
                    indices.extend_from_slice(&[v1 as u32, v2 as u32, v3 as u32]);
                }
                if not_degenerate(&vertices, v1, v3, v4) {
                    indices.extend_from_slice(&[v1 as u32, v3 as u32, v4 as u32]);
                }
            }
        }
        surf_count += 1;
    }
    // Keep the source's fixed-length Uint32Array: zero padding if fewer
    // triangles were written, dropped writes past the end if more.
    indices.resize(num_triangles * 3, 0);

    let mut geometry = BufferGeometry::new();
    geometry.positions = vertices;
    geometry.normals = normals;
    geometry.uvs = uvs;
    geometry.indices = indices;
    if geometry.positions.is_empty() {
        // All of bottom, lid and body false: the source yields an empty
        // geometry; the crate's BufferGeometry rejects that.
        return Err(GeometryError::Empty);
    }
    geometry.validate()?;
    Ok(geometry)
}
