//! Bounded instance visibility compute: frustum culling of bounding spheres
//! and distance-based LOD selection for ordinary 3D scene instances.
//!
//! One fixed kernel `gpu_visibility` per [`VisibilityConfig`] is lowered to
//! SPIR-V 1.0 (Vulkan GLCompute) and Metal Shading Language. Callers supply no
//! source, expression or address: the kernel reads application-owned instance
//! spheres (and optionally LOD origins and the previous frame's result) from
//! fixed bindings and writes exactly one `u32` record per instance. It does not
//! compact, count, or drive indirect draws.
//!
//! Semantics follow three.js r188:
//! - `Frustum.intersectsSphere`: an instance is culled when any plane's
//!   `normal · center + constant < -radius`;
//! - `LOD.update` (with `transition = false`): `distance = |camera - origin| /
//!   zoom`, level `i` (from 1) is taken while `distance >= distance_i`, where
//!   `distance_i` is reduced by `distance_i * hysteresis_i` when level `i` was
//!   the level selected last frame.
//!
//! Source-level only; module declaration and native dispatch belong to the GPU
//! integration line. See `VISIBILITY_COMPUTE.md`.

use crate::{BufferDescriptor, BufferUsage, GpuError};
use std::fmt::Write as _;

/// Largest instance count a single dispatch accepts.
pub const MAX_INSTANCES: u32 = 1 << 22;
/// Largest LOD level count (level 0 plus up to seven switch distances).
pub const MAX_LOD_LEVELS: u8 = 8;
/// Size, in bytes, of the parameter uniform block.
pub const PARAMS_SIZE: u64 = 192;
/// Element stride of sphere and origin buffers (`vec4`).
pub const SPHERE_STRIDE: u64 = 16;
/// Element stride of result and previous-result buffers (`u32`).
pub const RECORD_STRIDE: u64 = 4;
/// Tolerance on plane normal length accepted by [`VisibilityParams::validate`].
pub const PLANE_NORMAL_TOLERANCE: f32 = 1e-3;

/// Result bit: the sphere intersects or lies inside all six planes.
pub const RECORD_VISIBLE: u32 = 1;
/// Result bit: the instance's sphere (or LOD origin) was nonfinite or had a
/// negative radius. Such an instance is never visible and gets LOD 0.
pub const RECORD_INVALID: u32 = 2;
/// Shift of the selected LOD level in the result word (8 bits).
pub const RECORD_LOD_SHIFT: u32 = 8;

/// Extract the LOD level from a result word.
pub const fn record_lod(record: u32) -> u32 {
    (record >> RECORD_LOD_SHIFT) & 0xff
}

/// What the kernel computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibilityConfig {
    lod_levels: u8,
    separate_lod_origin: bool,
    hysteresis: bool,
    workgroup_size: u32,
}

impl VisibilityConfig {
    /// `lod_levels` 0 or 1 disables LOD selection (always level 0).
    /// `separate_lod_origin` measures LOD distance from a per-instance origin
    /// buffer instead of the sphere center (three.js measures from the LOD
    /// object's world position). `hysteresis` reads the previous frame's
    /// result records to apply per-level hysteresis.
    pub fn new(
        lod_levels: u8,
        separate_lod_origin: bool,
        hysteresis: bool,
        workgroup_size: u32,
    ) -> Result<Self, GpuError> {
        if lod_levels > MAX_LOD_LEVELS {
            return Err(GpuError::InvalidDescriptor(
                "LOD level count exceeds the unrolled kernel bound",
            ));
        }
        if lod_levels <= 1 && (separate_lod_origin || hysteresis) {
            return Err(GpuError::InvalidDescriptor(
                "LOD origin or hysteresis requires at least two LOD levels",
            ));
        }
        if !(1..=128).contains(&workgroup_size) {
            return Err(GpuError::InvalidDescriptor(
                "visibility workgroup size must be 1..128",
            ));
        }
        Ok(Self {
            lod_levels,
            separate_lod_origin,
            hysteresis,
            workgroup_size,
        })
    }

    pub const fn lod_levels(self) -> u8 {
        self.lod_levels
    }
    pub const fn separate_lod_origin(self) -> bool {
        self.separate_lod_origin
    }
    pub const fn hysteresis(self) -> bool {
        self.hysteresis
    }
    pub const fn workgroup_size(self) -> u32 {
        self.workgroup_size
    }
    const fn selects_lod(self) -> bool {
        self.lod_levels > 1
    }

    /// Roles bound by this configuration, in binding order.
    pub fn roles(self) -> Vec<VisibilityRole> {
        VisibilityRole::ALL
            .into_iter()
            .filter(|role| role.used_by(self))
            .collect()
    }
}

/// A fixed buffer role; binding numbers never change with the configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibilityRole {
    /// Uniform block, see [`pack_params`] for the byte layout.
    Params,
    /// Storage `vec4[instance_count]`: world-space center `xyz`, radius `w`.
    Spheres,
    /// Storage `vec4[instance_count]`: world-space LOD origin `xyz` (`w` ignored).
    LodOrigins,
    /// Storage `u32[instance_count]`: last frame's result records.
    Previous,
    /// Storage `u32[instance_count]`: written result records.
    Records,
}

impl VisibilityRole {
    pub const ALL: [Self; 5] = [
        Self::Params,
        Self::Spheres,
        Self::LodOrigins,
        Self::Previous,
        Self::Records,
    ];

    pub const fn binding(self) -> u8 {
        match self {
            Self::Params => 0,
            Self::Spheres => 1,
            Self::LodOrigins => 2,
            Self::Previous => 3,
            Self::Records => 4,
        }
    }

    pub const fn is_uniform(self) -> bool {
        matches!(self, Self::Params)
    }
    pub const fn is_written(self) -> bool {
        matches!(self, Self::Records)
    }

    pub const fn used_by(self, config: VisibilityConfig) -> bool {
        match self {
            Self::Params | Self::Spheres | Self::Records => true,
            Self::LodOrigins => config.separate_lod_origin,
            Self::Previous => config.hysteresis,
        }
    }

    const fn element_stride(self) -> u64 {
        match self {
            Self::Params => PARAMS_SIZE,
            Self::Spheres | Self::LodOrigins => SPHERE_STRIDE,
            Self::Previous | Self::Records => RECORD_STRIDE,
        }
    }

    const fn msl_name(self) -> &'static str {
        match self {
            Self::Params => "params",
            Self::Spheres => "spheres",
            Self::LodOrigins => "lod_origins",
            Self::Previous => "previous",
            Self::Records => "records",
        }
    }
}

/// Per-dispatch uniform values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisibilityParams {
    /// Six world-space planes `(normal.xyz, constant)`, normalized, in
    /// three.js order (left, right, bottom, top, far, near); see
    /// [`frustum_planes`].
    pub planes: [[f32; 4]; 6],
    /// Camera world position.
    pub camera_position: [f32; 3],
    /// `camera.zoom`; must be finite and positive.
    pub zoom: f32,
    /// `lod_distances[i - 1]` is level `i`'s switch distance, for `i` in
    /// `1..lod_levels`. Must be finite, non-negative and non-decreasing.
    pub lod_distances: [f32; 7],
    /// `lod_hysteresis[i - 1]` for level `i`; finite, in `0..=1`.
    pub lod_hysteresis: [f32; 7],
    pub instance_count: u32,
}

impl VisibilityParams {
    pub fn validate(&self, config: VisibilityConfig) -> Result<(), GpuError> {
        if self.instance_count == 0 || self.instance_count > MAX_INSTANCES {
            return Err(GpuError::InvalidDescriptor(
                "instance count outside 1..MAX_INSTANCES",
            ));
        }
        for plane in &self.planes {
            if plane.iter().any(|v| !v.is_finite()) {
                return Err(GpuError::InvalidDescriptor("nonfinite frustum plane"));
            }
            let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2]).sqrt();
            if (length - 1.0).abs() > PLANE_NORMAL_TOLERANCE {
                return Err(GpuError::InvalidDescriptor(
                    "frustum plane normal is not normalized",
                ));
            }
        }
        if !config.selects_lod() {
            return Ok(());
        }
        if self.camera_position.iter().any(|v| !v.is_finite())
            || !self.zoom.is_finite()
            || self.zoom <= 0.0
        {
            return Err(GpuError::InvalidDescriptor(
                "camera position nonfinite or zoom not positive",
            ));
        }
        let used = usize::from(config.lod_levels) - 1;
        let mut previous = 0.0f32;
        for &distance in &self.lod_distances[..used] {
            if !distance.is_finite() || distance < previous {
                return Err(GpuError::InvalidDescriptor(
                    "LOD distances must be finite, non-negative and non-decreasing",
                ));
            }
            previous = distance;
        }
        if config.hysteresis
            && self.lod_hysteresis[..used]
                .iter()
                .any(|h| !h.is_finite() || !(0.0..=1.0).contains(h))
        {
            return Err(GpuError::InvalidDescriptor("LOD hysteresis outside 0..1"));
        }
        Ok(())
    }
}

/// Native descriptors per role; unused roles must be `None`.
#[derive(Clone, Copy, Debug, Default)]
pub struct VisibilityBuffers {
    pub params: Option<BufferDescriptor>,
    pub spheres: Option<BufferDescriptor>,
    pub lod_origins: Option<BufferDescriptor>,
    pub previous: Option<BufferDescriptor>,
    pub records: Option<BufferDescriptor>,
}

impl VisibilityBuffers {
    pub const fn get(&self, role: VisibilityRole) -> Option<BufferDescriptor> {
        match role {
            VisibilityRole::Params => self.params,
            VisibilityRole::Spheres => self.spheres,
            VisibilityRole::LodOrigins => self.lod_origins,
            VisibilityRole::Previous => self.previous,
            VisibilityRole::Records => self.records,
        }
    }
}

/// Lowered visibility kernel.
#[derive(Clone, Debug)]
pub struct VisibilityShader {
    config: VisibilityConfig,
    spirv: Vec<u32>,
    metal: String,
}

impl VisibilityShader {
    pub fn new(config: VisibilityConfig) -> Self {
        Self {
            config,
            spirv: emit_spirv(config),
            metal: emit_metal(config),
        }
    }

    pub const fn config(&self) -> VisibilityConfig {
        self.config
    }
    pub fn spirv(&self) -> &[u32] {
        &self.spirv
    }
    pub fn metal(&self) -> &str {
        &self.metal
    }
    pub const fn entry_point(&self) -> &'static str {
        "gpu_visibility"
    }
    pub fn into_sources(self) -> (Vec<u32>, String) {
        (self.spirv, self.metal)
    }

    pub fn dispatch_groups(&self, instance_count: u32) -> Result<[u32; 3], GpuError> {
        if instance_count == 0 || instance_count > MAX_INSTANCES {
            return Err(GpuError::InvalidDescriptor(
                "instance count outside 1..MAX_INSTANCES",
            ));
        }
        let groups = instance_count.div_ceil(self.config.workgroup_size);
        if groups > 65_535 {
            return Err(GpuError::InvalidDescriptor(
                "visibility dispatch exceeds portable group count",
            ));
        }
        Ok([groups, 1, 1])
    }

    /// Exact byte length each bound role needs for `instance_count`.
    pub fn required_bytes(
        &self,
        role: VisibilityRole,
        instance_count: u32,
    ) -> Result<u64, GpuError> {
        if !role.used_by(self.config) {
            return Err(GpuError::InvalidDescriptor(
                "role is not bound by this visibility kernel",
            ));
        }
        let elements = if role.is_uniform() {
            1
        } else {
            u64::from(instance_count)
        };
        elements
            .checked_mul(role.element_stride())
            .ok_or(GpuError::SizeOverflow)
    }

    /// Check values, usages and ranges before a native adapter binds buffers.
    /// The adapter must still check device identity and that `Records` does
    /// not alias `Previous` (ping-pong two record buffers across frames).
    pub fn validate_buffers(
        &self,
        params: &VisibilityParams,
        buffers: &VisibilityBuffers,
    ) -> Result<(), GpuError> {
        params.validate(self.config)?;
        self.dispatch_groups(params.instance_count)?;
        for role in VisibilityRole::ALL {
            let buffer = buffers.get(role);
            if !role.used_by(self.config) {
                if buffer.is_some() {
                    return Err(GpuError::InvalidDescriptor(
                        "buffer given for a role this kernel does not bind",
                    ));
                }
                continue;
            }
            let buffer = buffer.ok_or(GpuError::InvalidDescriptor("missing visibility buffer"))?;
            let usage = if role.is_uniform() {
                BufferUsage::UNIFORM
            } else {
                BufferUsage::STORAGE
            };
            if !buffer.usage().contains(usage) {
                return Err(GpuError::InvalidDescriptor(
                    "visibility buffer usage mismatch",
                ));
            }
            buffer.validate_range(0, self.required_bytes(role, params.instance_count)?)?;
        }
        Ok(())
    }
}

// ---- CPU helpers ----

/// Clip-space convention of a projection matrix, as in three.js.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSpace {
    /// Depth −1..1 (`WebGLCoordinateSystem`).
    NegativeOneToOne,
    /// Depth 0..1 (`WebGPUCoordinateSystem`).
    ZeroToOne,
}

fn normalized_plane(a: f32, b: f32, c: f32, d: f32) -> [f32; 4] {
    let inverse = 1.0 / (a * a + b * b + c * c).sqrt();
    [a * inverse, b * inverse, c * inverse, d * inverse]
}

/// r188 `Frustum.setFromProjectionMatrix` for a column-major
/// `projectionMatrix * matrixWorldInverse`.
pub fn frustum_planes(m: &[f32; 16], clip: ClipSpace, reversed_depth: bool) -> [[f32; 4]; 6] {
    let e = m;
    let (far, near) = if reversed_depth {
        (
            normalized_plane(e[2], e[6], e[10], e[14]),
            normalized_plane(e[3] - e[2], e[7] - e[6], e[11] - e[10], e[15] - e[14]),
        )
    } else {
        let near = match clip {
            ClipSpace::NegativeOneToOne => {
                normalized_plane(e[3] + e[2], e[7] + e[6], e[11] + e[10], e[15] + e[14])
            }
            ClipSpace::ZeroToOne => normalized_plane(e[2], e[6], e[10], e[14]),
        };
        (
            normalized_plane(e[3] - e[2], e[7] - e[6], e[11] - e[10], e[15] - e[14]),
            near,
        )
    };
    [
        normalized_plane(e[3] - e[0], e[7] - e[4], e[11] - e[8], e[15] - e[12]),
        normalized_plane(e[3] + e[0], e[7] + e[4], e[11] + e[8], e[15] + e[12]),
        normalized_plane(e[3] + e[1], e[7] + e[5], e[11] + e[9], e[15] + e[13]),
        normalized_plane(e[3] - e[1], e[7] - e[5], e[11] - e[9], e[15] - e[13]),
        far,
        near,
    ]
}

/// r188 `Sphere.applyMatrix4`: transform the center (affine, column-major)
/// and scale the radius by `Matrix4.getMaxScaleOnAxis`.
pub fn world_sphere(center: [f32; 3], radius: f32, m: &[f32; 16]) -> ([f32; 3], f32) {
    let [x, y, z] = center;
    let w = 1.0 / (m[3] * x + m[7] * y + m[11] * z + m[15]);
    let out = [
        (m[0] * x + m[4] * y + m[8] * z + m[12]) * w,
        (m[1] * x + m[5] * y + m[9] * z + m[13]) * w,
        (m[2] * x + m[6] * y + m[10] * z + m[14]) * w,
    ];
    let sx = m[0] * m[0] + m[1] * m[1] + m[2] * m[2];
    let sy = m[4] * m[4] + m[5] * m[5] + m[6] * m[6];
    let sz = m[8] * m[8] + m[9] * m[9] + m[10] * m[10];
    (out, radius * sx.max(sy).max(sz).sqrt())
}

fn sphere_is_valid(sphere: [f32; 4]) -> bool {
    sphere[..3].iter().all(|v| v.is_finite()) && sphere[3].is_finite() && sphere[3] >= 0.0
}

/// CPU reference with the kernel's operation order. Results near a plane or
/// an LOD distance may differ from the GPU in the last bit of the compared
/// value (driver FMA/reassociation of the dot products).
pub fn visibility_reference(
    config: VisibilityConfig,
    params: &VisibilityParams,
    spheres: &[[f32; 4]],
    lod_origins: Option<&[[f32; 4]]>,
    previous: Option<&[u32]>,
) -> Result<Vec<u32>, GpuError> {
    params.validate(config)?;
    let count = params.instance_count as usize;
    if spheres.len() != count
        || lod_origins.map(<[_]>::len) != config.separate_lod_origin.then_some(count)
        || previous.map(<[_]>::len) != config.hysteresis.then_some(count)
    {
        return Err(GpuError::InvalidDescriptor(
            "visibility input lengths do not match configuration",
        ));
    }
    let mut records = Vec::with_capacity(count);
    for index in 0..count {
        let sphere = spheres[index];
        let origin = lod_origins.map_or(sphere, |origins| origins[index]);
        let origin_ok = origin[..3].iter().all(|v| v.is_finite());
        if !sphere_is_valid(sphere) || !origin_ok {
            records.push(RECORD_INVALID);
            continue;
        }
        let mut visible = true;
        for plane in &params.planes {
            let distance =
                plane[0] * sphere[0] + plane[1] * sphere[1] + plane[2] * sphere[2] + plane[3];
            visible &= distance >= -sphere[3];
        }
        let mut lod = 0u32;
        if config.selects_lod() {
            let d = [
                origin[0] - params.camera_position[0],
                origin[1] - params.camera_position[1],
                origin[2] - params.camera_position[2],
            ];
            let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / params.zoom;
            let last = previous.map(|previous| record_lod(previous[index]));
            let mut going = true;
            for level in 1..u32::from(config.lod_levels) {
                let mut threshold = params.lod_distances[level as usize - 1];
                if last == Some(level) {
                    threshold -= threshold * params.lod_hysteresis[level as usize - 1];
                }
                going &= distance >= threshold;
                if going {
                    lod = level;
                }
            }
        }
        records.push(u32::from(visible) | (lod << RECORD_LOD_SHIFT));
    }
    Ok(records)
}

// ---- Byte packing ----

/// Params uniform block (192 bytes, std140):
/// `vec4 planes[6]` @0, `vec4 camera` @96 (`xyz` position, `w` zoom),
/// `vec4 lod_distance[2]` @112, `vec4 lod_hysteresis[2]` @144 (level `i` at
/// flat lane `i - 1`), `uvec4 counts` @176 (`x` instance count).
pub fn pack_params(params: &VisibilityParams) -> [u8; 192] {
    let mut floats = [0f32; 44];
    for (plane, out) in params
        .planes
        .iter()
        .zip(floats.as_chunks_mut::<4>().0.iter_mut())
    {
        *out = *plane;
    }
    floats[24..27].copy_from_slice(&params.camera_position);
    floats[27] = params.zoom;
    floats[28..35].copy_from_slice(&params.lod_distances);
    floats[36..43].copy_from_slice(&params.lod_hysteresis);
    let mut out = [0u8; 192];
    for (value, bytes) in floats.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        *bytes = value.to_le_bytes();
    }
    out[176..180].copy_from_slice(&params.instance_count.to_le_bytes());
    out
}

/// Spheres or LOD origins as `vec4`.
pub fn pack_spheres(spheres: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(spheres.len() * 16);
    for sphere in spheres {
        for value in sphere {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    out
}

pub fn pack_records(records: &[u32]) -> Vec<u8> {
    records
        .iter()
        .flat_map(|record| record.to_le_bytes())
        .collect()
}

pub fn unpack_records(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect()
}

// ---- MSL lowering ----

fn emit_metal(config: VisibilityConfig) -> String {
    let mut s = String::from(
        "#include <metal_stdlib>\nusing namespace metal;\n\nstruct VisibilityParams {\n    float4 planes[6];\n    float4 camera;\n    float4 lod_distance[2];\n    float4 lod_hysteresis[2];\n    uint4 counts;\n};\n\n",
    );
    s.push_str("kernel void gpu_visibility(constant VisibilityParams& params [[buffer(0)]]");
    for role in config.roles().into_iter().skip(1) {
        let element = match role {
            VisibilityRole::Spheres | VisibilityRole::LodOrigins => "float4",
            _ => "uint",
        };
        let access = if role.is_written() {
            "device"
        } else {
            "device const"
        };
        let _ = write!(
            s,
            ",\n    {access} {element}* {} [[buffer({})]]",
            role.msl_name(),
            role.binding()
        );
    }
    let _ = write!(
        s,
        ",\n    uint gid [[thread_position_in_grid]]) {{\n    const uint count = params.counts.x;\n    if (count > {MAX_INSTANCES}u || gid >= count) return;\n    const float4 sphere = spheres[gid];\n"
    );
    if config.separate_lod_origin {
        s.push_str("    const float4 origin = lod_origins[gid];\n");
    } else {
        s.push_str("    const float4 origin = sphere;\n");
    }
    s.push_str(
        "    const bool valid = all(isfinite(sphere)) && sphere.w >= 0.0 && all(isfinite(origin.xyz));\n    if (!valid) { records[gid] = 2u; return; }\n    bool visible = true;\n    for (uint i = 0; i < 6; ++i) {\n        const float distance = dot(params.planes[i].xyz, sphere.xyz) + params.planes[i].w;\n        visible = visible && distance >= -sphere.w;\n    }\n    uint lod = 0u;\n",
    );
    if config.selects_lod() {
        s.push_str("    const float3 d = origin.xyz - params.camera.xyz;\n    const float distance = sqrt(dot(d, d)) / params.camera.w;\n    bool going = true;\n");
        if config.hysteresis {
            s.push_str("    const uint last = (previous[gid] >> 8u) & 255u;\n");
        }
        for level in 1..u32::from(config.lod_levels) {
            let slot = (level - 1) / 4;
            let lane = ["x", "y", "z", "w"][((level - 1) % 4) as usize];
            let _ = writeln!(
                s,
                "    {{\n        float threshold = params.lod_distance[{slot}].{lane};"
            );
            if config.hysteresis {
                let _ = writeln!(s, "        if (last == {level}u) threshold -= threshold * params.lod_hysteresis[{slot}].{lane};");
            }
            let _ = writeln!(s, "        going = going && distance >= threshold;\n        if (going) lod = {level}u;\n    }}");
        }
    }
    s.push_str("    records[gid] = (visible ? 1u : 0u) | (lod << 8u);\n}\n");
    s
}

// ---- SPIR-V lowering ----

mod op {
    pub const EXT_INST_IMPORT: u16 = 11;
    pub const EXT_INST: u16 = 12;
    pub const MEMORY_MODEL: u16 = 14;
    pub const ENTRY_POINT: u16 = 15;
    pub const EXECUTION_MODE: u16 = 16;
    pub const CAPABILITY: u16 = 17;
    pub const TYPE_VOID: u16 = 19;
    pub const TYPE_BOOL: u16 = 20;
    pub const TYPE_INT: u16 = 21;
    pub const TYPE_FLOAT: u16 = 22;
    pub const TYPE_VECTOR: u16 = 23;
    pub const TYPE_ARRAY: u16 = 28;
    pub const TYPE_RUNTIME_ARRAY: u16 = 29;
    pub const TYPE_STRUCT: u16 = 30;
    pub const TYPE_POINTER: u16 = 32;
    pub const TYPE_FUNCTION: u16 = 33;
    pub const CONSTANT: u16 = 43;
    pub const CONSTANT_COMPOSITE: u16 = 44;
    pub const FUNCTION: u16 = 54;
    pub const FUNCTION_END: u16 = 56;
    pub const VARIABLE: u16 = 59;
    pub const LOAD: u16 = 61;
    pub const STORE: u16 = 62;
    pub const ACCESS_CHAIN: u16 = 65;
    pub const DECORATE: u16 = 71;
    pub const MEMBER_DECORATE: u16 = 72;
    pub const ARRAY_LENGTH: u16 = 68;
    pub const VECTOR_SHUFFLE: u16 = 79;
    pub const COMPOSITE_EXTRACT: u16 = 81;
    pub const FNEGATE: u16 = 127;
    pub const FADD: u16 = 129;
    pub const FSUB: u16 = 131;
    pub const FMUL: u16 = 133;
    pub const FDIV: u16 = 136;
    pub const DOT: u16 = 148;
    pub const ANY: u16 = 154;
    pub const IS_NAN: u16 = 156;
    pub const IS_INF: u16 = 157;
    pub const LOGICAL_OR: u16 = 166;
    pub const LOGICAL_AND: u16 = 167;
    pub const LOGICAL_NOT: u16 = 168;
    pub const SELECT: u16 = 169;
    pub const IEQUAL: u16 = 170;
    pub const ULESS_THAN: u16 = 176;
    pub const ULESS_THAN_EQUAL: u16 = 178;
    pub const FORD_LESS_THAN: u16 = 184;
    pub const FORD_GREATER_THAN_EQUAL: u16 = 190;
    pub const SHIFT_RIGHT_LOGICAL: u16 = 194;
    pub const SHIFT_LEFT_LOGICAL: u16 = 196;
    pub const BITWISE_OR: u16 = 197;
    pub const BITWISE_AND: u16 = 199;
    pub const SELECTION_MERGE: u16 = 247;
    pub const LABEL: u16 = 248;
    pub const BRANCH: u16 = 249;
    pub const BRANCH_CONDITIONAL: u16 = 250;
    pub const RETURN: u16 = 253;
}

const DEC_BLOCK: u32 = 2;
const DEC_BUFFER_BLOCK: u32 = 3;
const DEC_ARRAY_STRIDE: u32 = 6;
const DEC_BUILT_IN: u32 = 11;
const DEC_NON_WRITABLE: u32 = 24;
const DEC_BINDING: u32 = 33;
const DEC_DESCRIPTOR_SET: u32 = 34;
const DEC_OFFSET: u32 = 35;
const BUILT_IN_GLOBAL_INVOCATION_ID: u32 = 28;
const STORAGE_INPUT: u32 = 1;
const STORAGE_UNIFORM: u32 = 2;
const GLSL_SQRT: u32 = 31;

fn inst(words: &mut Vec<u32>, opcode: u16, operands: &[u32]) {
    words.push(((operands.len() as u32 + 1) << 16) | u32::from(opcode));
    words.extend_from_slice(operands);
}

fn string_words(text: &str) -> Vec<u32> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes.resize(bytes.len().div_ceil(4) * 4, 0);
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect()
}

struct Builder {
    bound: u32,
    annotations: Vec<u32>,
    globals: Vec<u32>,
    body: Vec<u32>,
    uints: Vec<(u32, u32)>,
    floats: Vec<(u32, u32)>,
    uint: u32,
    float: u32,
    boolean: u32,
}

impl Builder {
    fn id(&mut self) -> u32 {
        let id = self.bound;
        self.bound += 1;
        id
    }

    fn uint_const(&mut self, value: u32) -> u32 {
        if let Some(&(_, id)) = self.uints.iter().find(|(v, _)| *v == value) {
            return id;
        }
        let id = self.id();
        inst(&mut self.globals, op::CONSTANT, &[self.uint, id, value]);
        self.uints.push((value, id));
        id
    }

    fn float_const(&mut self, value: f32) -> u32 {
        let bits = value.to_bits();
        if let Some(&(_, id)) = self.floats.iter().find(|(v, _)| *v == bits) {
            return id;
        }
        let id = self.id();
        inst(&mut self.globals, op::CONSTANT, &[self.float, id, bits]);
        self.floats.push((bits, id));
        id
    }

    fn value(&mut self, opcode: u16, result_type: u32, operands: &[u32]) -> u32 {
        let id = self.id();
        let mut all = vec![result_type, id];
        all.extend_from_slice(operands);
        inst(&mut self.body, opcode, &all);
        id
    }

    fn and(&mut self, a: u32, b: u32) -> u32 {
        let boolean = self.boolean;
        self.value(op::LOGICAL_AND, boolean, &[a, b])
    }
}

fn emit_spirv(config: VisibilityConfig) -> Vec<u32> {
    let mut b = Builder {
        bound: 1,
        annotations: Vec::new(),
        globals: Vec::new(),
        body: Vec::new(),
        uints: Vec::new(),
        floats: Vec::new(),
        uint: 0,
        float: 0,
        boolean: 0,
    };
    let ext = b.id();

    let void = b.id();
    inst(&mut b.globals, op::TYPE_VOID, &[void]);
    let function_type = b.id();
    inst(&mut b.globals, op::TYPE_FUNCTION, &[function_type, void]);
    b.boolean = b.id();
    inst(&mut b.globals, op::TYPE_BOOL, &[b.boolean]);
    b.float = b.id();
    inst(&mut b.globals, op::TYPE_FLOAT, &[b.float, 32]);
    b.uint = b.id();
    inst(&mut b.globals, op::TYPE_INT, &[b.uint, 32, 0]);
    let (uint, float, boolean) = (b.uint, b.float, b.boolean);
    let vec4 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[vec4, float, 4]);
    let uvec4 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[uvec4, uint, 4]);
    let uvec3 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[uvec3, uint, 3]);
    let bvec4 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[bvec4, boolean, 4]);

    let u0 = b.uint_const(0);
    let u1 = b.uint_const(1);
    let u2 = b.uint_const(2);
    let u3 = b.uint_const(3);
    let u4 = b.uint_const(4);
    let u6 = b.uint_const(6);
    let u8c = b.uint_const(RECORD_LOD_SHIFT);
    let u255 = b.uint_const(0xff);
    let f0 = b.float_const(0.0);
    let zero4 = b.id();
    inst(
        &mut b.globals,
        op::CONSTANT_COMPOSITE,
        &[vec4, zero4, f0, f0, f0, f0],
    );

    // Params uniform block.
    let planes_array = b.id();
    inst(&mut b.globals, op::TYPE_ARRAY, &[planes_array, vec4, u6]);
    let pair_array = b.id();
    inst(&mut b.globals, op::TYPE_ARRAY, &[pair_array, vec4, u2]);
    let params_struct = b.id();
    inst(
        &mut b.globals,
        op::TYPE_STRUCT,
        &[
            params_struct,
            planes_array,
            vec4,
            pair_array,
            pair_array,
            uvec4,
        ],
    );
    inst(
        &mut b.annotations,
        op::DECORATE,
        &[planes_array, DEC_ARRAY_STRIDE, 16],
    );
    inst(
        &mut b.annotations,
        op::DECORATE,
        &[pair_array, DEC_ARRAY_STRIDE, 16],
    );
    inst(
        &mut b.annotations,
        op::DECORATE,
        &[params_struct, DEC_BLOCK],
    );
    for (member, offset) in [0u32, 96, 112, 144, 176].into_iter().enumerate() {
        inst(
            &mut b.annotations,
            op::MEMBER_DECORATE,
            &[params_struct, member as u32, DEC_OFFSET, offset],
        );
    }
    let params_pointer = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[params_pointer, STORAGE_UNIFORM, params_struct],
    );
    let ptr_vec4 = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[ptr_vec4, STORAGE_UNIFORM, vec4],
    );
    let ptr_uvec4 = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[ptr_uvec4, STORAGE_UNIFORM, uvec4],
    );
    let ptr_uint = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[ptr_uint, STORAGE_UNIFORM, uint],
    );

    // Storage blocks: read-only vec4, read-only uint, written uint.
    let storage_block = |b: &mut Builder, element: u32, stride: u32, written: bool| -> u32 {
        let (array, block, pointer) = (b.id(), b.id(), b.id());
        inst(&mut b.globals, op::TYPE_RUNTIME_ARRAY, &[array, element]);
        inst(&mut b.globals, op::TYPE_STRUCT, &[block, array]);
        inst(
            &mut b.globals,
            op::TYPE_POINTER,
            &[pointer, STORAGE_UNIFORM, block],
        );
        inst(
            &mut b.annotations,
            op::DECORATE,
            &[array, DEC_ARRAY_STRIDE, stride],
        );
        inst(&mut b.annotations, op::DECORATE, &[block, DEC_BUFFER_BLOCK]);
        inst(
            &mut b.annotations,
            op::MEMBER_DECORATE,
            &[block, 0, DEC_OFFSET, 0],
        );
        if !written {
            inst(
                &mut b.annotations,
                op::MEMBER_DECORATE,
                &[block, 0, DEC_NON_WRITABLE],
            );
        }
        pointer
    };
    let vec4_block = storage_block(&mut b, vec4, 16, false);
    let uint_read_block = config
        .hysteresis
        .then(|| storage_block(&mut b, uint, 4, false));
    let uint_write_block = storage_block(&mut b, uint, 4, true);

    let mut variables = [0u32; 5];
    for role in config.roles() {
        let pointer = match role {
            VisibilityRole::Params => params_pointer,
            VisibilityRole::Spheres | VisibilityRole::LodOrigins => vec4_block,
            VisibilityRole::Previous => uint_read_block.unwrap_or(uint_write_block),
            VisibilityRole::Records => uint_write_block,
        };
        let variable = b.id();
        inst(
            &mut b.globals,
            op::VARIABLE,
            &[pointer, variable, STORAGE_UNIFORM],
        );
        inst(
            &mut b.annotations,
            op::DECORATE,
            &[variable, DEC_DESCRIPTOR_SET, 0],
        );
        inst(
            &mut b.annotations,
            op::DECORATE,
            &[variable, DEC_BINDING, u32::from(role.binding())],
        );
        variables[usize::from(role.binding())] = variable;
    }
    let var = |role: VisibilityRole| variables[usize::from(role.binding())];
    let ptr_input_uvec3 = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[ptr_input_uvec3, STORAGE_INPUT, uvec3],
    );
    let gid = b.id();
    inst(
        &mut b.globals,
        op::VARIABLE,
        &[ptr_input_uvec3, gid, STORAGE_INPUT],
    );
    inst(
        &mut b.annotations,
        op::DECORATE,
        &[gid, DEC_BUILT_IN, BUILT_IN_GLOBAL_INVOCATION_ID],
    );

    let main = b.id();
    let (entry, then_label, merge_label) = (b.id(), b.id(), b.id());
    inst(&mut b.body, op::LABEL, &[entry]);
    let gid_value = b.value(op::LOAD, uvec3, &[gid]);
    let index = b.value(op::COMPOSITE_EXTRACT, uint, &[gid_value, 0]);
    let counts_pointer = b.value(
        op::ACCESS_CHAIN,
        ptr_uvec4,
        &[var(VisibilityRole::Params), u4],
    );
    let counts = b.value(op::LOAD, uvec4, &[counts_pointer]);
    let count = b.value(op::COMPOSITE_EXTRACT, uint, &[counts, 0]);
    let max = b.uint_const(MAX_INSTANCES);
    let mut guard = b.value(op::ULESS_THAN, boolean, &[index, count]);
    let bounded = b.value(op::ULESS_THAN_EQUAL, boolean, &[count, max]);
    guard = b.and(guard, bounded);
    for role in [
        VisibilityRole::Spheres,
        VisibilityRole::LodOrigins,
        VisibilityRole::Previous,
        VisibilityRole::Records,
    ] {
        if !role.used_by(config) {
            continue;
        }
        let length = b.value(op::ARRAY_LENGTH, uint, &[var(role), 0]);
        let inside = b.value(op::ULESS_THAN, boolean, &[index, length]);
        guard = b.and(guard, inside);
    }
    inst(&mut b.body, op::SELECTION_MERGE, &[merge_label, 0]);
    inst(
        &mut b.body,
        op::BRANCH_CONDITIONAL,
        &[guard, then_label, merge_label],
    );
    inst(&mut b.body, op::LABEL, &[then_label]);

    let load_vec4 = |b: &mut Builder, role: VisibilityRole| {
        let pointer = b.value(op::ACCESS_CHAIN, ptr_vec4, &[var(role), u0, index]);
        b.value(op::LOAD, vec4, &[pointer])
    };
    let sphere = load_vec4(&mut b, VisibilityRole::Spheres);
    let origin = if config.separate_lod_origin {
        load_vec4(&mut b, VisibilityRole::LodOrigins)
    } else {
        sphere
    };
    let radius = b.value(op::COMPOSITE_EXTRACT, float, &[sphere, 3]);
    // xyz with w = 0, so vec4 dot products ignore the fourth lane.
    let center = b.value(op::VECTOR_SHUFFLE, vec4, &[sphere, zero4, 0, 1, 2, 4]);
    let origin3 = b.value(op::VECTOR_SHUFFLE, vec4, &[origin, zero4, 0, 1, 2, 4]);

    // Validity: finite sphere, non-negative radius, finite origin.
    let nonfinite = |b: &mut Builder, v: u32| {
        let nan = b.value(op::IS_NAN, bvec4, &[v]);
        let inf = b.value(op::IS_INF, bvec4, &[v]);
        let any_nan = b.value(op::ANY, boolean, &[nan]);
        let any_inf = b.value(op::ANY, boolean, &[inf]);
        b.value(op::LOGICAL_OR, boolean, &[any_nan, any_inf])
    };
    let bad_sphere = nonfinite(&mut b, sphere);
    let bad_origin = nonfinite(&mut b, origin3);
    let negative = b.value(op::FORD_LESS_THAN, boolean, &[radius, f0]);
    let bad = b.value(op::LOGICAL_OR, boolean, &[bad_sphere, bad_origin]);
    let bad = b.value(op::LOGICAL_OR, boolean, &[bad, negative]);
    let valid = b.value(op::LOGICAL_NOT, boolean, &[bad]);

    // Frustum: every plane distance >= -radius.
    let negative_radius = b.value(op::FNEGATE, float, &[radius]);
    let mut visible = valid;
    for plane in 0..6 {
        let plane_index = b.uint_const(plane);
        let pointer = b.value(
            op::ACCESS_CHAIN,
            ptr_vec4,
            &[var(VisibilityRole::Params), u0, plane_index],
        );
        let plane_value = b.value(op::LOAD, vec4, &[pointer]);
        let normal = b.value(op::VECTOR_SHUFFLE, vec4, &[plane_value, zero4, 0, 1, 2, 4]);
        let constant = b.value(op::COMPOSITE_EXTRACT, float, &[plane_value, 3]);
        let dot = b.value(op::DOT, float, &[normal, center]);
        let distance = b.value(op::FADD, float, &[dot, constant]);
        let inside = b.value(
            op::FORD_GREATER_THAN_EQUAL,
            boolean,
            &[distance, negative_radius],
        );
        visible = b.and(visible, inside);
    }

    let mut lod = u0;
    if config.selects_lod() {
        let camera_pointer = b.value(
            op::ACCESS_CHAIN,
            ptr_vec4,
            &[var(VisibilityRole::Params), u1],
        );
        let camera = b.value(op::LOAD, vec4, &[camera_pointer]);
        let zoom = b.value(op::COMPOSITE_EXTRACT, float, &[camera, 3]);
        let camera3 = b.value(op::VECTOR_SHUFFLE, vec4, &[camera, zero4, 0, 1, 2, 4]);
        let delta = b.value(op::FSUB, vec4, &[origin3, camera3]);
        let squared = b.value(op::DOT, float, &[delta, delta]);
        let length = b.value(op::EXT_INST, float, &[ext, GLSL_SQRT, squared]);
        let distance = b.value(op::FDIV, float, &[length, zoom]);
        let last = if config.hysteresis {
            let pointer = b.value(
                op::ACCESS_CHAIN,
                ptr_uint,
                &[var(VisibilityRole::Previous), u0, index],
            );
            let record = b.value(op::LOAD, uint, &[pointer]);
            let shifted = b.value(op::SHIFT_RIGHT_LOGICAL, uint, &[record, u8c]);
            Some(b.value(op::BITWISE_AND, uint, &[shifted, u255]))
        } else {
            None
        };
        let mut distances = Vec::new();
        let mut hysteresis = Vec::new();
        for slot in [u0, u1] {
            let pointer = b.value(
                op::ACCESS_CHAIN,
                ptr_vec4,
                &[var(VisibilityRole::Params), u2, slot],
            );
            distances.push(b.value(op::LOAD, vec4, &[pointer]));
            if config.hysteresis {
                let pointer = b.value(
                    op::ACCESS_CHAIN,
                    ptr_vec4,
                    &[var(VisibilityRole::Params), u3, slot],
                );
                hysteresis.push(b.value(op::LOAD, vec4, &[pointer]));
            }
        }
        let mut going = valid;
        for level in 1..u32::from(config.lod_levels) {
            let (slot, lane) = (((level - 1) / 4) as usize, (level - 1) % 4);
            let mut threshold = b.value(op::COMPOSITE_EXTRACT, float, &[distances[slot], lane]);
            if let Some(last) = last {
                let factor = b.value(op::COMPOSITE_EXTRACT, float, &[hysteresis[slot], lane]);
                let cut = b.value(op::FMUL, float, &[threshold, factor]);
                let reduced = b.value(op::FSUB, float, &[threshold, cut]);
                let level_id = b.uint_const(level);
                let was = b.value(op::IEQUAL, boolean, &[last, level_id]);
                threshold = b.value(op::SELECT, float, &[was, reduced, threshold]);
            }
            let far_enough = b.value(op::FORD_GREATER_THAN_EQUAL, boolean, &[distance, threshold]);
            going = b.and(going, far_enough);
            let level_id = b.uint_const(level);
            lod = b.value(op::SELECT, uint, &[going, level_id, lod]);
        }
    }

    let visible_bit = b.value(op::SELECT, uint, &[visible, u1, u0]);
    let invalid_bit = b.value(op::SELECT, uint, &[valid, u0, u2]);
    let lod_bits = b.value(op::SHIFT_LEFT_LOGICAL, uint, &[lod, u8c]);
    let flags = b.value(op::BITWISE_OR, uint, &[visible_bit, invalid_bit]);
    let record = b.value(op::BITWISE_OR, uint, &[flags, lod_bits]);
    let out = b.value(
        op::ACCESS_CHAIN,
        ptr_uint,
        &[var(VisibilityRole::Records), u0, index],
    );
    inst(&mut b.body, op::STORE, &[out, record]);
    inst(&mut b.body, op::BRANCH, &[merge_label]);
    inst(&mut b.body, op::LABEL, &[merge_label]);
    inst(&mut b.body, op::RETURN, &[]);
    inst(&mut b.body, op::FUNCTION_END, &[]);

    let mut words = vec![0x0723_0203, 0x0001_0000, 0, b.bound, 0];
    inst(&mut words, op::CAPABILITY, &[1]);
    let mut import = vec![ext];
    import.extend(string_words("GLSL.std.450"));
    inst(&mut words, op::EXT_INST_IMPORT, &import);
    inst(&mut words, op::MEMORY_MODEL, &[0, 1]);
    let mut entry_point = vec![5, main];
    entry_point.extend(string_words("gpu_visibility"));
    entry_point.push(gid);
    inst(&mut words, op::ENTRY_POINT, &entry_point);
    inst(
        &mut words,
        op::EXECUTION_MODE,
        &[main, 17, config.workgroup_size, 1, 1],
    );
    words.extend(b.annotations);
    words.extend(b.globals);
    inst(&mut words, op::FUNCTION, &[void, main, 0, function_type]);
    words.extend(b.body);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    // Structural checks only (no device): instruction word counts walk the
    // module exactly.
    fn walk(words: &[u32]) -> usize {
        assert_eq!(words[0], 0x0723_0203);
        let mut at = 5;
        let mut count = 0;
        while at < words.len() {
            let length = (words[at] >> 16) as usize;
            assert!(length > 0 && at + length <= words.len());
            at += length;
            count += 1;
        }
        count
    }

    #[test]
    fn every_configuration_lowers_to_well_formed_words() {
        for levels in [0u8, 1, 2, 5, MAX_LOD_LEVELS] {
            for origin in [false, true] {
                for hysteresis in [false, true] {
                    let Ok(config) = VisibilityConfig::new(levels, origin, hysteresis, 64) else {
                        continue;
                    };
                    let shader = VisibilityShader::new(config);
                    assert!(walk(shader.spirv()) > 0);
                    assert!(shader.metal().contains("kernel void gpu_visibility"));
                }
            }
        }
    }

    #[test]
    fn params_layout_matches_documented_offsets() {
        let params = VisibilityParams {
            planes: [[1.0, 0.0, 0.0, 2.0]; 6],
            camera_position: [3.0, 4.0, 5.0],
            zoom: 6.0,
            lod_distances: [7.0; 7],
            lod_hysteresis: [0.5; 7],
            instance_count: 9,
        };
        let bytes = pack_params(&params);
        assert_eq!(f32::from_le_bytes(bytes[96..100].try_into().unwrap()), 3.0);
        assert_eq!(f32::from_le_bytes(bytes[108..112].try_into().unwrap()), 6.0);
        assert_eq!(f32::from_le_bytes(bytes[112..116].try_into().unwrap()), 7.0);
        assert_eq!(f32::from_le_bytes(bytes[144..148].try_into().unwrap()), 0.5);
        assert_eq!(u32::from_le_bytes(bytes[176..180].try_into().unwrap()), 9);
    }
}
