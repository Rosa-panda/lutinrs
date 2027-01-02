//! Source-level replication of Three.js r188
//! examples/jsm/modifiers/CurveModifier.js (`Flow`, `InstancedFlow`; pinned
//! commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391, MIT; original
//! zz85/threejs-path-flow).
//!
//! The source has two halves:
//! - CPU: a 1024 x (4 * curves) RGBA half-float spline texture holding, per
//!   curve, arc-length spaced points and Frenet tangents, normals and
//!   binormals. Ported here bit for bit in intent: f64 curve math, the r188
//!   Float32-then-truncating `DataUtils.toHalfFloat` table, same layout.
//! - GPU: an `onBeforeCompile` vertex-shader rewrite. Native materials have
//!   no shader hook, so this file gives (a) the same GLSL text rewrite as a
//!   pure string function for a GL backend, and (b) a CPU evaluation of the
//!   rewritten vertex math (`deform_vertex`, `deform_geometry`) that samples
//!   the texture the way `LinearFilter` + `RepeatWrapping` would.
//!
//! Known gaps are listed in docs/r188/claude-addons.md.
use crate::{BufferGeometry, Curve, CurveError, DataUtils, GeometryError, Vector3};
use std::fmt;

pub const CURVE_FLOW_CHANNELS: usize = 4;
pub const CURVE_FLOW_TEXTURE_WIDTH: usize = 1024;
pub const CURVE_FLOW_TEXTURE_HEIGHT: usize = 4;
const MAX_CURVES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlowError {
    /// `Flow: Index out of range.`
    IndexOutOfRange,
    /// `InstancedFlow: Curve index being set is Not a Number (NaN).`
    NotANumber,
    InvalidParameter,
    Curve(CurveError),
    Geometry(GeometryError),
}
impl fmt::Display for FlowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexOutOfRange => write!(f, "Flow: Index out of range."),
            Self::NotANumber => write!(
                f,
                "InstancedFlow: Curve index being set is Not a Number (NaN)."
            ),
            other => write!(f, "curve flow: {other:?}"),
        }
    }
}
impl std::error::Error for FlowError {}
impl From<CurveError> for FlowError {
    fn from(e: CurveError) -> Self {
        Self::Curve(e)
    }
}
impl From<GeometryError> for FlowError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}

/// r188 `DataUtils.toHalfFloat`: clamp, store as Float32, then the
/// base/shift table lookup (truncating, unlike the crate's ties-to-even
/// `DataUtils::to_half_float`).
pub(crate) fn r188_to_half_float(val: f64) -> u16 {
    let val = if val.is_nan() {
        val
    } else {
        val.clamp(-65504.0, 65504.0)
    };
    let f = (val as f32).to_bits();
    let e = ((f >> 23) & 0x1ff) as usize;
    let (base, shift) = half_table(e);
    (base + ((f & 0x007f_ffff) >> shift)) as u16
}
fn half_table(index: usize) -> (u32, u32) {
    let i = (index & 0xff) as i32;
    let sign = if index & 0x100 != 0 { 0x8000 } else { 0 };
    let e = i - 127;
    if e < -27 {
        (sign, 24)
    } else if e < -14 {
        ((0x0400 >> (-e - 14)) | sign, (-e - 1) as u32)
    } else if e <= 15 {
        ((((e + 15) as u32) << 10) | sign, 13)
    } else if e < 128 {
        (0x7c00 | sign, 24)
    } else {
        (0x7c00 | sign, 13)
    }
}

/// The `DataTexture` of `initSplineTexture`: RGBA, HalfFloatType,
/// `wrapS = RepeatWrapping`, (`wrapY` in the source, a typo that leaves
/// `wrapT` at its ClampToEdge default), Linear mag/min filters.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowSplineTexture {
    pub width: usize,
    pub height: usize,
    /// Row-major RGBA half-float bits, `width * height * 4` entries.
    pub data: Vec<u16>,
    /// Set by init/update, like `texture.needsUpdate = true`.
    pub needs_update: bool,
}
impl FlowSplineTexture {
    /// `initSplineTexture( numberOfCurves = 1 )`.
    pub fn new(number_of_curves: usize) -> Result<Self, FlowError> {
        if number_of_curves > MAX_CURVES {
            return Err(FlowError::InvalidParameter);
        }
        let height = CURVE_FLOW_TEXTURE_HEIGHT * number_of_curves;
        Ok(Self {
            width: CURVE_FLOW_TEXTURE_WIDTH,
            height,
            data: vec![0; CURVE_FLOW_TEXTURE_WIDTH * height * CURVE_FLOW_CHANNELS],
            needs_update: true,
        })
    }
    /// `setTextureValue( texture, index, x, y, z, o )`.
    fn set_value(&mut self, index: usize, x: f64, y: f64, z: f64, o: usize) {
        let i = CURVE_FLOW_CHANNELS * CURVE_FLOW_TEXTURE_WIDTH * o;
        let at = index * CURVE_FLOW_CHANNELS + i;
        if at + 3 >= self.data.len() {
            // Typed-array writes past the end are ignored in JavaScript.
            return;
        }
        self.data[at] = r188_to_half_float(x);
        self.data[at + 1] = r188_to_half_float(y);
        self.data[at + 2] = r188_to_half_float(z);
        self.data[at + 3] = r188_to_half_float(1.0);
    }
    /// `updateSplineTexture( texture, splineCurve, offset = 0 )`.
    pub fn update<C: Curve<Point = Vector3> + ?Sized>(
        &mut self,
        spline_curve: &C,
        offset: usize,
    ) -> Result<(), FlowError> {
        let number_of_points = CURVE_FLOW_TEXTURE_WIDTH * (CURVE_FLOW_TEXTURE_HEIGHT / 4);
        // splineCurve.arcLengthDivisions = numberOfPoints / 2; updateArcLengths()
        let table = ArcLengths::new(spline_curve, number_of_points / 2)?;
        let points: Vec<D3> = (0..=number_of_points)
            .map(|i| table.point_at(spline_curve, i as f64 / number_of_points as f64))
            .collect::<Result<_, _>>()?;
        let frames = compute_frenet_frames(spline_curve, &table, number_of_points, true)?;
        for i in 0..number_of_points {
            let row_offset = i / CURVE_FLOW_TEXTURE_WIDTH;
            let row_index = i % CURVE_FLOW_TEXTURE_WIDTH;
            let base = row_offset + CURVE_FLOW_TEXTURE_HEIGHT * offset;
            let p = points[i];
            self.set_value(row_index, p[0], p[1], p[2], base);
            let p = frames.tangents[i];
            self.set_value(row_index, p[0], p[1], p[2], 1 + base);
            let p = frames.normals[i];
            self.set_value(row_index, p[0], p[1], p[2], 2 + base);
            let p = frames.binormals[i];
            self.set_value(row_index, p[0], p[1], p[2], 3 + base);
        }
        self.needs_update = true;
        Ok(())
    }
    /// GL `texture2D` with LinearFilter and RepeatWrapping on S, at texel
    /// row `row` (the shader always samples row centers). xyz only.
    pub fn sample(&self, s: f32, row: usize) -> [f32; 3] {
        if self.height == 0 {
            return [0.0; 3];
        }
        let row = row.min(self.height - 1);
        let w = self.width as f32;
        let x = s * w - 0.5;
        let x0 = x.floor();
        let f = x - x0;
        let i0 = (x0 as i64).rem_euclid(self.width as i64) as usize;
        let i1 = (i0 + 1) % self.width;
        let texel = |i: usize| -> [f32; 3] {
            let at = (row * self.width + i) * CURVE_FLOW_CHANNELS;
            [0, 1, 2].map(|k| DataUtils::from_half_float(self.data[at + k]))
        };
        let (a, b) = (texel(i0), texel(i1));
        [0, 1, 2].map(|k| a[k] * (1.0 - f) + b[k] * f)
    }
}

/// `getUniforms( splineTexture )` values (the texture is held by `Flow`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowUniforms {
    /// time of path curve
    pub path_offset: f32,
    /// fractional length of path
    pub path_segment: f32,
    pub spine_offset: f32,
    pub spine_length: f32,
    pub flow: i32,
}
impl Default for FlowUniforms {
    fn default() -> Self {
        Self {
            path_offset: 0.0,
            path_segment: 1.0,
            spine_offset: 161.0,
            spine_length: 400.0,
            flow: 1,
        }
    }
}

/// `new Flow( mesh, numberOfCurves = 1 )`. `object3d` is the caller's cloned
/// mesh value; the source also clones each material and patches its shader,
/// which here is `Flow::modify_vertex_shader` for a GL backend.
pub struct Flow<T> {
    pub object3d: T,
    pub spline_texture: FlowSplineTexture,
    pub uniforms: FlowUniforms,
    pub curve_array: Vec<Option<Box<dyn Curve<Point = Vector3> + Send + Sync>>>,
    /// `undefined` entries in the source are `None`.
    pub curve_length_array: Vec<Option<f32>>,
    number_of_curves: usize,
}
impl<T: fmt::Debug> fmt::Debug for Flow<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Flow")
            .field("object3d", &self.object3d)
            .field("uniforms", &self.uniforms)
            .field("curve_length_array", &self.curve_length_array)
            .field("number_of_curves", &self.number_of_curves)
            .finish_non_exhaustive()
    }
}

impl<T> Flow<T> {
    pub fn new(mesh: T, number_of_curves: usize) -> Result<Self, FlowError> {
        let spline_texture = FlowSplineTexture::new(number_of_curves)?;
        Ok(Self {
            object3d: mesh,
            spline_texture,
            uniforms: FlowUniforms::default(),
            curve_array: (0..number_of_curves).map(|_| None).collect(),
            curve_length_array: vec![None; number_of_curves],
            number_of_curves,
        })
    }
    pub fn number_of_curves(&self) -> usize {
        self.number_of_curves
    }
    /// `updateCurve( index, curve )`.
    pub fn update_curve(
        &mut self,
        index: usize,
        curve: Box<dyn Curve<Point = Vector3> + Send + Sync>,
    ) -> Result<(), FlowError> {
        if index >= self.curve_array.len() {
            return Err(FlowError::IndexOutOfRange);
        }
        // curve.getLength() with the default arcLengthDivisions (200). A JS
        // curve object passed a second time keeps the 512 set below.
        let curve_length = ArcLengths::new(curve.as_ref(), 200)?.total() as f32;
        self.uniforms.spine_length = curve_length;
        self.curve_length_array[index] = Some(curve_length);
        self.spline_texture.update(curve.as_ref(), index)?;
        self.curve_array[index] = Some(curve);
        Ok(())
    }
    /// `moveAlongCurve( amount )`.
    pub fn move_along_curve(&mut self, amount: f32) {
        self.uniforms.path_offset += amount;
    }

    /// The rewritten vertex stage, evaluated on the CPU. `world_pos` is
    /// `modelMatrix * position`; `instance` is the instance matrix
    /// translation for `USE_INSTANCING`. Returns `transformed` (which the
    /// shader then multiplies by `modelViewMatrix`, as in the source) and
    /// `basis * objectNormal` (before `normalMatrix`).
    pub fn deform_vertex(
        &self,
        world_pos: Vector3,
        object_normal: Vector3,
        instance: Option<Vector3>,
    ) -> (Vector3, Vector3) {
        let u = &self.uniforms;
        let texture_layers = (CURVE_FLOW_TEXTURE_HEIGHT * self.number_of_curves) as f32;
        let texture_stacks = (CURVE_FLOW_TEXTURE_HEIGHT / 4) as f32;
        let bend = u.flow > 0;
        let x_weight = if bend { 0.0 } else { 1.0 };
        let mut mt = match instance {
            Some(m) => {
                let path_offset_from_instance_matrix = m.z;
                let spine_length_from_instance_matrix = m.x;
                let spine_portion = if bend {
                    (world_pos.x + u.spine_offset) / spine_length_from_instance_matrix
                } else {
                    0.0
                };
                (spine_portion * u.path_segment + u.path_offset + path_offset_from_instance_matrix)
                    * texture_stacks
            }
            None => {
                let spine_portion = if bend {
                    (world_pos.x + u.spine_offset) / u.spine_length
                } else {
                    0.0
                };
                (spine_portion * u.path_segment + u.path_offset) * texture_stacks
            }
        };
        // GLSL mod(x, y) = x - y * floor(x / y)
        mt -= texture_stacks * (mt / texture_stacks).floor();
        let mut row_offset = mt.floor();
        if let Some(m) = instance {
            row_offset += m.y * CURVE_FLOW_TEXTURE_HEIGHT as f32;
        }
        // v = (k + rowOffset + 0.5) / textureLayers is the center of texel row
        // k + rowOffset; wrapT is ClampToEdge (the source sets `wrapY`).
        let row = |k: f32| -> usize {
            let r = (k + row_offset).floor();
            if r.is_finite() && r >= 0.0 {
                (r as usize).min((texture_layers as usize).saturating_sub(1))
            } else {
                0
            }
        };
        let spine_pos = self.spline_texture.sample(mt, row(0.0));
        let a = self.spline_texture.sample(mt, row(1.0));
        let b = self.spline_texture.sample(mt, row(2.0));
        let c = self.spline_texture.sample(mt, row(3.0));
        // mat3(a, b, c) has columns a, b, c.
        let basis = |v: [f32; 3]| {
            Vector3::new(
                a[0] * v[0] + b[0] * v[1] + c[0] * v[2],
                a[1] * v[0] + b[1] * v[1] + c[1] * v[2],
                a[2] * v[0] + b[2] * v[1] + c[2] * v[2],
            )
        };
        let t = basis([world_pos.x * x_weight, world_pos.y * 1.0, world_pos.z * 1.0]);
        let transformed = Vector3::new(t.x + spine_pos[0], t.y + spine_pos[1], t.z + spine_pos[2]);
        let normal = basis([object_normal.x, object_normal.y, object_normal.z]);
        (transformed, normal)
    }

    /// Bakes the flow into a static copy of `geometry`, taking the model
    /// matrix as identity (world position = position) and normalizing the
    /// bent normals as the fragment stage would.
    pub fn deform_geometry(&self, geometry: &BufferGeometry) -> Result<BufferGeometry, FlowError> {
        deform_with(self, geometry, None)
    }

    /// The `onBeforeCompile` rewrite of r188 `modifyShader`, as text.
    pub fn modify_vertex_shader(vertex_shader: &str, number_of_curves: usize) -> String {
        modify_vertex_shader(vertex_shader, number_of_curves)
    }
}

fn deform_with<T>(
    flow: &Flow<T>,
    geometry: &BufferGeometry,
    instance: Option<Vector3>,
) -> Result<BufferGeometry, FlowError> {
    geometry.validate()?;
    let mut out = geometry.clone();
    for i in 0..out.positions.len() {
        let n = out.normals.get(i).copied().unwrap_or(Vector3::ZERO);
        let (p, n) = flow.deform_vertex(out.positions[i], n, instance);
        out.positions[i] = p;
        if i < out.normals.len() {
            out.normals[i] = n.normalized();
        }
    }
    if out.positions.iter().any(|p| !p.is_finite()) {
        return Err(FlowError::Geometry(GeometryError::NonFinite));
    }
    Ok(out)
}

/// `new InstancedFlow( count, curveCount, geometry, material )`. The source
/// builds an `InstancedMesh` (DynamicDrawUsage, frustumCulled = false); here
/// the caller passes the instanced mesh value and its instance count.
pub struct InstancedFlow<T> {
    pub flow: Flow<T>,
    pub offsets: Vec<f32>,
    pub which_curve: Vec<usize>,
    /// Column-major instance matrices (`setMatrixAt`), identity at start.
    pub instance_matrices: Vec<[f32; 16]>,
    /// `instanceMatrix.needsUpdate`.
    pub instance_matrix_needs_update: bool,
}
const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];
impl<T> InstancedFlow<T> {
    pub fn new(count: usize, curve_count: usize, instanced_mesh: T) -> Result<Self, FlowError> {
        if count > 1 << 24 {
            return Err(FlowError::InvalidParameter);
        }
        Ok(Self {
            flow: Flow::new(instanced_mesh, curve_count)?,
            offsets: vec![0.0; count],
            which_curve: vec![0; count],
            instance_matrices: vec![IDENTITY; count],
            instance_matrix_needs_update: false,
        })
    }
    /// `writeChanges( index )`: `makeTranslation( curveLength, whichCurve, offset )`.
    pub fn write_changes(&mut self, index: usize) -> Result<(), FlowError> {
        if index >= self.instance_matrices.len() {
            return Err(FlowError::IndexOutOfRange);
        }
        let which = self.which_curve[index];
        let length = self
            .flow
            .curve_length_array
            .get(which)
            .copied()
            .flatten()
            .unwrap_or(f32::NAN);
        let mut m = IDENTITY;
        m[12] = length;
        m[13] = which as f32;
        m[14] = self.offsets[index];
        self.instance_matrices[index] = m;
        self.instance_matrix_needs_update = true;
        Ok(())
    }
    /// `moveIndividualAlongCurve( index, offset )`.
    pub fn move_individual_along_curve(
        &mut self,
        index: usize,
        offset: f32,
    ) -> Result<(), FlowError> {
        if index >= self.offsets.len() {
            return Err(FlowError::IndexOutOfRange);
        }
        self.offsets[index] += offset;
        self.write_changes(index)
    }
    /// `setCurve( index, curveNo )`. The NaN check is kept for callers
    /// passing floats; non-integer values are rejected as well.
    pub fn set_curve(&mut self, index: usize, curve_no: f64) -> Result<(), FlowError> {
        if curve_no.is_nan() {
            return Err(FlowError::NotANumber);
        }
        if index >= self.which_curve.len() {
            return Err(FlowError::IndexOutOfRange);
        }
        if curve_no < 0.0 || curve_no.fract() != 0.0 || curve_no > usize::MAX as f64 {
            return Err(FlowError::InvalidParameter);
        }
        self.which_curve[index] = curve_no as usize;
        self.write_changes(index)
    }
    fn translation(&self, index: usize) -> Option<Vector3> {
        self.instance_matrices
            .get(index)
            .map(|m| Vector3::new(m[12], m[13], m[14]))
    }
    /// CPU evaluation of the instanced vertex stage for instance `index`.
    pub fn deform_vertex(
        &self,
        index: usize,
        world_pos: Vector3,
        object_normal: Vector3,
    ) -> Result<(Vector3, Vector3), FlowError> {
        let t = self.translation(index).ok_or(FlowError::IndexOutOfRange)?;
        Ok(self.flow.deform_vertex(world_pos, object_normal, Some(t)))
    }
    /// Bakes instance `index` into a static geometry (identity model matrix).
    pub fn deform_geometry(
        &self,
        index: usize,
        geometry: &BufferGeometry,
    ) -> Result<BufferGeometry, FlowError> {
        let t = self.translation(index).ok_or(FlowError::IndexOutOfRange)?;
        deform_with(&self.flow, geometry, Some(t))
    }
}

type D3 = [f64; 3];
fn d3(v: Vector3) -> D3 {
    [v.x as f64, v.y as f64, v.z as f64]
}

/// `Curve.getLengths( divisions )` and `getUtoTmapping` in f64.
struct ArcLengths {
    lengths: Vec<f64>,
}
impl ArcLengths {
    fn new<C: Curve<Point = Vector3> + ?Sized>(
        curve: &C,
        divisions: usize,
    ) -> Result<Self, FlowError> {
        if divisions == 0 {
            return Err(FlowError::InvalidParameter);
        }
        let mut lengths = Vec::with_capacity(divisions + 1);
        let mut last = d3(curve.get_point(0.0)?);
        let mut sum = 0.0;
        lengths.push(0.0);
        for p in 1..=divisions {
            let current = d3(curve.get_point((p as f64 / divisions as f64) as f32)?);
            let d = [
                current[0] - last[0],
                current[1] - last[1],
                current[2] - last[2],
            ];
            sum += (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            lengths.push(sum);
            last = current;
        }
        if !sum.is_finite() {
            return Err(FlowError::Curve(CurveError::InvalidParameter));
        }
        Ok(Self { lengths })
    }
    fn total(&self) -> f64 {
        *self.lengths.last().unwrap_or(&0.0)
    }
    fn u_to_t(&self, u: f64) -> f64 {
        let arc = &self.lengths;
        let il = arc.len();
        let target = u * arc[il - 1];
        let (mut low, mut high): (i64, i64) = (0, il as i64 - 1);
        while low <= high {
            let i = low + (high - low) / 2;
            let comparison = arc[i as usize] - target;
            if comparison < 0.0 {
                low = i + 1;
            } else if comparison > 0.0 {
                high = i - 1;
            } else {
                high = i;
                break;
            }
        }
        let i = high.max(0) as usize;
        if arc[i] == target {
            return i as f64 / (il - 1) as f64;
        }
        let before = arc[i];
        let after = arc.get(i + 1).copied().unwrap_or(before);
        let segment = after - before;
        let fraction = (target - before) / segment;
        (i as f64 + fraction) / (il - 1) as f64
    }
    fn t_param(&self, u: f64) -> Result<f32, FlowError> {
        let t = self.u_to_t(u);
        if !t.is_finite() {
            return Err(FlowError::Curve(CurveError::InvalidParameter));
        }
        Ok((t as f32).clamp(0.0, 1.0))
    }
    fn point_at<C: Curve<Point = Vector3> + ?Sized>(
        &self,
        curve: &C,
        u: f64,
    ) -> Result<D3, FlowError> {
        Ok(d3(curve.get_point(self.t_param(u)?)?))
    }
}

struct Frames {
    tangents: Vec<D3>,
    normals: Vec<D3>,
    binormals: Vec<D3>,
}
fn cross(a: D3, b: D3) -> D3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn length(a: D3) -> f64 {
    dot(a, a).sqrt()
}
fn normalize(a: D3) -> D3 {
    let l = length(a);
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    a.map(|x| x / l)
}
/// `Matrix4.makeRotationAxis( axis, angle )` applied to a direction.
fn rotate_axis(v: D3, axis: D3, angle: f64) -> D3 {
    let (c, s) = (angle.cos(), angle.sin());
    let t = 1.0 - c;
    let (x, y, z) = (axis[0], axis[1], axis[2]);
    let (tx, ty) = (t * x, t * y);
    let m = [
        [tx * x + c, tx * y - s * z, tx * z + s * y],
        [tx * y + s * z, ty * y + c, ty * z - s * x],
        [tx * z - s * y, ty * z + s * x, t * z * z + c],
    ];
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
/// r188 `Curve.computeFrenetFrames( segments, closed )`, f64.
fn compute_frenet_frames<C: Curve<Point = Vector3> + ?Sized>(
    curve: &C,
    table: &ArcLengths,
    segments: usize,
    closed: bool,
) -> Result<Frames, FlowError> {
    let mut tangents = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let u = i as f64 / segments as f64;
        // getTangentAt( u ) = getTangent( getUtoTmapping( u ) )
        tangents.push(d3(curve.get_tangent(table.t_param(u)?)?));
    }
    let t0 = tangents[0];
    let mut min = f64::MAX;
    let (tx, ty, tz) = (t0[0].abs(), t0[1].abs(), t0[2].abs());
    let mut normal = [0.0; 3];
    if tx <= min {
        min = tx;
        normal = [1.0, 0.0, 0.0];
    }
    if ty <= min {
        min = ty;
        normal = [0.0, 1.0, 0.0];
    }
    if tz <= min {
        normal = [0.0, 0.0, 1.0];
    }
    let vec = normalize(cross(t0, normal));
    let mut normals = vec![cross(t0, vec)];
    let mut binormals = vec![cross(t0, normals[0])];
    for i in 1..=segments {
        let mut n = normals[i - 1];
        let v = cross(tangents[i - 1], tangents[i]);
        if length(v) > f64::EPSILON {
            let v = normalize(v);
            let theta = dot(tangents[i - 1], tangents[i]).clamp(-1.0, 1.0).acos();
            n = rotate_axis(n, v, theta);
        }
        normals.push(n);
        binormals.push(cross(tangents[i], n));
    }
    if closed {
        let mut theta = dot(normals[0], normals[segments]).clamp(-1.0, 1.0).acos();
        theta /= segments as f64;
        if dot(tangents[0], cross(normals[0], normals[segments])) > 0.0 {
            theta = -theta;
        }
        for i in 1..=segments {
            normals[i] = rotate_axis(normals[i], tangents[i], theta * i as f64);
            binormals[i] = cross(tangents[i], normals[i]);
        }
    }
    Ok(Frames {
        tangents,
        normals,
        binormals,
    })
}

/// r188 `modifyShader` vertex rewrite as text. Replaces the three chunk
/// includes and the `void main() {` opener (first match of
/// `void\s*main\s*\(\)\s*\{`) and `#include <project_vertex>`, each once,
/// like `String.prototype.replace` with a string or non-global pattern.
pub fn modify_vertex_shader(vertex_shader: &str, number_of_curves: usize) -> String {
    let layers = CURVE_FLOW_TEXTURE_HEIGHT * number_of_curves;
    let stacks = CURVE_FLOW_TEXTURE_HEIGHT / 4;
    let h = CURVE_FLOW_TEXTURE_HEIGHT;
    let mut s = format!(
        "\n\t\tuniform sampler2D spineTexture;\n\t\tuniform float pathOffset;\n\t\tuniform float pathSegment;\n\t\tuniform float spineOffset;\n\t\tuniform float spineLength;\n\t\tuniform int flow;\n\n\t\tfloat textureLayers = {layers}.;\n\t\tfloat textureStacks = {stacks}.;\n\n\t\t{vertex_shader}\n\t\t"
    );
    s = s.replacen("#include <beginnormal_vertex>", "", 1);
    s = s.replacen("#include <defaultnormal_vertex>", "", 1);
    s = s.replacen("#include <begin_vertex>", "", 1);
    let main = format!(
        "\nvoid main() {{\n#include <beginnormal_vertex>\n\nvec4 worldPos = modelMatrix * vec4(position, 1.);\n\nbool bend = flow > 0;\nfloat xWeight = bend ? 0. : 1.;\n\n#ifdef USE_INSTANCING\nfloat pathOffsetFromInstanceMatrix = instanceMatrix[3][2];\nfloat spineLengthFromInstanceMatrix = instanceMatrix[3][0];\nfloat spinePortion = bend ? (worldPos.x + spineOffset) / spineLengthFromInstanceMatrix : 0.;\nfloat mt = (spinePortion * pathSegment + pathOffset + pathOffsetFromInstanceMatrix)*textureStacks;\n#else\nfloat spinePortion = bend ? (worldPos.x + spineOffset) / spineLength : 0.;\nfloat mt = (spinePortion * pathSegment + pathOffset)*textureStacks;\n#endif\n\nmt = mod(mt, textureStacks);\nfloat rowOffset = floor(mt);\n\n#ifdef USE_INSTANCING\nrowOffset += instanceMatrix[3][1] * {h}.;\n#endif\n\nvec3 spinePos = texture2D(spineTexture, vec2(mt, (0. + rowOffset + 0.5) / textureLayers)).xyz;\nvec3 a =        texture2D(spineTexture, vec2(mt, (1. + rowOffset + 0.5) / textureLayers)).xyz;\nvec3 b =        texture2D(spineTexture, vec2(mt, (2. + rowOffset + 0.5) / textureLayers)).xyz;\nvec3 c =        texture2D(spineTexture, vec2(mt, (3. + rowOffset + 0.5) / textureLayers)).xyz;\nmat3 basis = mat3(a, b, c);\n\nvec3 transformed = basis\n\t* vec3(worldPos.x * xWeight, worldPos.y * 1., worldPos.z * 1.)\n\t+ spinePos;\n\nvec3 transformedNormal = normalMatrix * (basis * objectNormal);\n\t\t\t"
    );
    if let Some((start, end)) = find_void_main(&s) {
        s.replace_range(start..end, &main);
    }
    s.replacen(
        "#include <project_vertex>",
        "vec4 mvPosition = modelViewMatrix * vec4( transformed, 1.0 );\n\t\t\t\tgl_Position = projectionMatrix * mvPosition;",
        1,
    )
}

/// First match of `/void\s*main\s*\(\)\s*\{/`.
fn find_void_main(s: &str) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let ws = |i: &mut usize| {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            *i += 1;
        }
    };
    let mut from = 0;
    while let Some(off) = s[from..].find("void") {
        let start = from + off;
        let mut i = start + 4;
        ws(&mut i);
        if s[i..].starts_with("main") {
            i += 4;
            ws(&mut i);
            if b.get(i) == Some(&b'(') {
                i += 1;
                if b.get(i) == Some(&b')') {
                    i += 1;
                    ws(&mut i);
                    if b.get(i) == Some(&b'{') {
                        return Some((start, i + 1));
                    }
                }
            }
        }
        from = start + 4;
    }
    None
}
