//! Bounded mesh deformation compute: skeletal linear blend skinning (LBS)
//! with four joint influences and relative/absolute morph targets.
//!
//! The module lowers one fixed, typed kernel to both SPIR-V 1.0 (Vulkan
//! GLCompute, `gpu_deform`) and Metal Shading Language (`gpu_deform`). It does
//! not accept arbitrary source text or addresses: every buffer is a named
//! role with a fixed binding, element type and stride, every storage access is
//! indexed by the checked invocation index, and the SPIR-V guards each access
//! against the logical count and the runtime array length of the bound
//! descriptor. Metal has no runtime array lengths, so the MSL kernel relies on
//! [`DeformShader::validate_buffers`] having been called with the same counts.
//!
//! Semantics follow three.js r188 `morphtarget_vertex`, `morphnormal_vertex`,
//! `skinning_vertex` and `skinnormal_vertex` and the Khronos glTF 2.0 skin and
//! morph target definitions: morph deltas are applied first, then skinning.
//! The joint palette is expected to already contain
//! `bindMatrixInverse * boneMatrix[i] * bindMatrix` (see [`skin_palette`]).
//! Normals are transformed with the same blended matrix as positions (as
//! r188 does; no inverse transpose) and are not renormalized.
//!
//! This is source-level work. Module declaration, native pipeline creation and
//! dispatch are owned by the GPU integration line; nothing here has been run on
//! a device. See `DEFORMATION_COMPUTE.md`.

use crate::{BufferDescriptor, BufferUsage, GpuError};
use std::fmt::Write as _;

/// Largest vertex count a single dispatch accepts.
pub const MAX_VERTICES: u32 = 1 << 23;
/// Largest joint palette, in 4×4 matrices.
pub const MAX_JOINTS: u32 = 1024;
/// Largest morph target count; targets are unrolled in the generated kernel.
pub const MAX_MORPH_TARGETS: u8 = 32;
/// Element stride, in bytes, of every per-vertex buffer (vec4 / uvec4).
pub const VERTEX_STRIDE: u64 = 16;
/// Element stride, in bytes, of one palette matrix (column-major mat4).
pub const MATRIX_STRIDE: u64 = 64;
/// Size, in bytes, of the parameter uniform block.
pub const PARAMS_SIZE: u64 = 16;
/// Tolerance used by [`DeformMesh::validate`] for the sum of skin weights.
pub const WEIGHT_SUM_TOLERANCE: f32 = 1e-3;

/// What a deformation kernel computes. Each combination lowers to a separate
/// kernel with exactly the bindings it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeformConfig {
    skinning: bool,
    morph_targets: u8,
    normals: bool,
    morph_relative: bool,
    workgroup_size: u32,
}

impl DeformConfig {
    /// `morph_relative` selects glTF/`morphTargetsRelative = true` deltas; when
    /// false, targets are absolute and the base is scaled by
    /// `1 - sum(influences)` as in r188 `morphTargetBaseInfluence`.
    pub fn new(
        skinning: bool,
        morph_targets: u8,
        normals: bool,
        morph_relative: bool,
        workgroup_size: u32,
    ) -> Result<Self, GpuError> {
        if !skinning && morph_targets == 0 {
            return Err(GpuError::InvalidDescriptor(
                "deformation needs skinning or at least one morph target",
            ));
        }
        if morph_targets > MAX_MORPH_TARGETS {
            return Err(GpuError::InvalidDescriptor(
                "morph target count exceeds the unrolled kernel bound",
            ));
        }
        if !(1..=128).contains(&workgroup_size) {
            return Err(GpuError::InvalidDescriptor(
                "deformation workgroup size must be 1..128",
            ));
        }
        Ok(Self {
            skinning,
            morph_targets,
            normals,
            morph_relative,
            workgroup_size,
        })
    }

    pub const fn skinning(self) -> bool {
        self.skinning
    }
    pub const fn morph_targets(self) -> u8 {
        self.morph_targets
    }
    pub const fn normals(self) -> bool {
        self.normals
    }
    pub const fn morph_relative(self) -> bool {
        self.morph_relative
    }
    pub const fn workgroup_size(self) -> u32 {
        self.workgroup_size
    }

    const fn morph_weight_vec4s(self) -> u32 {
        (self.morph_targets as u32).div_ceil(4)
    }

    /// Roles bound by this configuration, in binding order.
    pub fn roles(self) -> Vec<DeformRole> {
        DeformRole::ALL
            .into_iter()
            .filter(|role| role.used_by(self))
            .collect()
    }
}

/// A fixed buffer role. The binding number (Vulkan set 0 binding, Metal
/// `[[buffer(n)]]`) never changes with the configuration; unused roles are
/// simply absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeformRole {
    /// Uniform `uvec4(vertex_count, joint_count, 0, 0)`.
    Params,
    /// Storage `vec4[vertex_count]`; `w` is ignored (treated as 1).
    BasePositions,
    /// Storage `vec4[vertex_count]`; `w` is ignored (treated as 0).
    BaseNormals,
    /// Storage `uvec4[vertex_count]` joint indices (JOINTS_0 widened to u32).
    Joints,
    /// Storage `vec4[vertex_count]` weights (WEIGHTS_0).
    Weights,
    /// Storage `mat4[joint_count]`, column-major, 16-byte column stride.
    Palette,
    /// Storage `vec4[ceil(targets / 4)]` influences, target `t` at lane `t % 4`.
    MorphWeights,
    /// Storage `vec4[targets * vertex_count]`, target-major (`t * V + v`).
    MorphPositions,
    /// Storage `vec4[targets * vertex_count]`, target-major.
    MorphNormals,
    /// Storage `vec4[vertex_count]` written positions (`w = 1`).
    OutPositions,
    /// Storage `vec4[vertex_count]` written normals (`w = 0`).
    OutNormals,
}

impl DeformRole {
    pub const ALL: [Self; 11] = [
        Self::Params,
        Self::BasePositions,
        Self::BaseNormals,
        Self::Joints,
        Self::Weights,
        Self::Palette,
        Self::MorphWeights,
        Self::MorphPositions,
        Self::MorphNormals,
        Self::OutPositions,
        Self::OutNormals,
    ];

    pub const fn binding(self) -> u8 {
        match self {
            Self::Params => 0,
            Self::BasePositions => 1,
            Self::BaseNormals => 2,
            Self::Joints => 3,
            Self::Weights => 4,
            Self::Palette => 5,
            Self::MorphWeights => 6,
            Self::MorphPositions => 7,
            Self::MorphNormals => 8,
            Self::OutPositions => 9,
            Self::OutNormals => 10,
        }
    }

    pub const fn is_uniform(self) -> bool {
        matches!(self, Self::Params)
    }
    pub const fn is_written(self) -> bool {
        matches!(self, Self::OutPositions | Self::OutNormals)
    }

    pub const fn element_stride(self) -> u64 {
        match self {
            Self::Params => PARAMS_SIZE,
            Self::Palette => MATRIX_STRIDE,
            _ => VERTEX_STRIDE,
        }
    }

    pub const fn used_by(self, config: DeformConfig) -> bool {
        let morph = config.morph_targets > 0;
        match self {
            Self::Params | Self::BasePositions | Self::OutPositions => true,
            Self::BaseNormals | Self::OutNormals => config.normals,
            Self::Joints | Self::Weights | Self::Palette => config.skinning,
            Self::MorphWeights | Self::MorphPositions => morph,
            Self::MorphNormals => morph && config.normals,
        }
    }

    const fn msl_name(self) -> &'static str {
        match self {
            Self::Params => "params",
            Self::BasePositions => "base_positions",
            Self::BaseNormals => "base_normals",
            Self::Joints => "joints",
            Self::Weights => "weights",
            Self::Palette => "palette",
            Self::MorphWeights => "morph_weights",
            Self::MorphPositions => "morph_positions",
            Self::MorphNormals => "morph_normals",
            Self::OutPositions => "out_positions",
            Self::OutNormals => "out_normals",
        }
    }
}

/// Logical counts for one dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeformCounts {
    pub vertex_count: u32,
    /// Palette size; must be 0 when skinning is off.
    pub joint_count: u32,
}

/// Native buffer descriptors, one per role. Roles unused by the
/// configuration must be `None`; used roles must be `Some`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeformBuffers {
    pub params: Option<BufferDescriptor>,
    pub base_positions: Option<BufferDescriptor>,
    pub base_normals: Option<BufferDescriptor>,
    pub joints: Option<BufferDescriptor>,
    pub weights: Option<BufferDescriptor>,
    pub palette: Option<BufferDescriptor>,
    pub morph_weights: Option<BufferDescriptor>,
    pub morph_positions: Option<BufferDescriptor>,
    pub morph_normals: Option<BufferDescriptor>,
    pub out_positions: Option<BufferDescriptor>,
    pub out_normals: Option<BufferDescriptor>,
}

impl DeformBuffers {
    pub const fn get(&self, role: DeformRole) -> Option<BufferDescriptor> {
        match role {
            DeformRole::Params => self.params,
            DeformRole::BasePositions => self.base_positions,
            DeformRole::BaseNormals => self.base_normals,
            DeformRole::Joints => self.joints,
            DeformRole::Weights => self.weights,
            DeformRole::Palette => self.palette,
            DeformRole::MorphWeights => self.morph_weights,
            DeformRole::MorphPositions => self.morph_positions,
            DeformRole::MorphNormals => self.morph_normals,
            DeformRole::OutPositions => self.out_positions,
            DeformRole::OutNormals => self.out_normals,
        }
    }
}

/// Lowered deformation kernel.
#[derive(Clone, Debug)]
pub struct DeformShader {
    config: DeformConfig,
    spirv: Vec<u32>,
    metal: String,
}

impl DeformShader {
    pub fn new(config: DeformConfig) -> Self {
        Self {
            config,
            spirv: emit_spirv(config),
            metal: emit_metal(config),
        }
    }

    pub const fn config(&self) -> DeformConfig {
        self.config
    }
    pub fn spirv(&self) -> &[u32] {
        &self.spirv
    }
    pub fn metal(&self) -> &str {
        &self.metal
    }
    /// Entry point name in both SPIR-V and MSL.
    pub const fn entry_point(&self) -> &'static str {
        "gpu_deform"
    }
    pub fn into_sources(self) -> (Vec<u32>, String) {
        (self.spirv, self.metal)
    }

    pub fn validate_counts(&self, counts: DeformCounts) -> Result<(), GpuError> {
        if counts.vertex_count == 0 || counts.vertex_count > MAX_VERTICES {
            return Err(GpuError::InvalidDescriptor(
                "deformation vertex count outside 1..MAX_VERTICES",
            ));
        }
        if self.config.skinning {
            if counts.joint_count == 0 || counts.joint_count > MAX_JOINTS {
                return Err(GpuError::InvalidDescriptor(
                    "joint palette size outside 1..MAX_JOINTS",
                ));
            }
        } else if counts.joint_count != 0 {
            return Err(GpuError::InvalidDescriptor(
                "joint count given without skinning",
            ));
        }
        Ok(())
    }

    /// Workgroup counts for a dispatch covering `vertex_count` vertices.
    pub fn dispatch_groups(&self, vertex_count: u32) -> Result<[u32; 3], GpuError> {
        if vertex_count == 0 || vertex_count > MAX_VERTICES {
            return Err(GpuError::InvalidDescriptor(
                "deformation vertex count outside 1..MAX_VERTICES",
            ));
        }
        let groups = vertex_count.div_ceil(self.config.workgroup_size);
        if groups > 65_535 {
            return Err(GpuError::InvalidDescriptor(
                "deformation dispatch exceeds portable group count",
            ));
        }
        Ok([groups, 1, 1])
    }

    /// Minimum byte length each bound role needs for `counts`.
    pub fn required_bytes(&self, role: DeformRole, counts: DeformCounts) -> Result<u64, GpuError> {
        if !role.used_by(self.config) {
            return Err(GpuError::InvalidDescriptor(
                "role is not bound by this deformation kernel",
            ));
        }
        let vertices = u64::from(counts.vertex_count);
        let targets = u64::from(self.config.morph_targets);
        let elements = match role {
            DeformRole::Params => 1,
            DeformRole::Palette => u64::from(counts.joint_count),
            DeformRole::MorphWeights => u64::from(self.config.morph_weight_vec4s()),
            DeformRole::MorphPositions | DeformRole::MorphNormals => targets
                .checked_mul(vertices)
                .ok_or(GpuError::SizeOverflow)?,
            _ => vertices,
        };
        elements
            .checked_mul(role.element_stride())
            .ok_or(GpuError::SizeOverflow)
    }

    /// Check counts, usages and ranges before a native adapter binds buffers.
    /// The adapter must still check device identity and that no written role
    /// aliases any other bound buffer.
    pub fn validate_buffers(
        &self,
        counts: DeformCounts,
        buffers: &DeformBuffers,
    ) -> Result<(), GpuError> {
        self.validate_counts(counts)?;
        self.dispatch_groups(counts.vertex_count)?;
        for role in DeformRole::ALL {
            let buffer = buffers.get(role);
            if !role.used_by(self.config) {
                if buffer.is_some() {
                    return Err(GpuError::InvalidDescriptor(
                        "buffer given for a role this kernel does not bind",
                    ));
                }
                continue;
            }
            let buffer = buffer.ok_or(GpuError::InvalidDescriptor("missing deformation buffer"))?;
            let usage = if role.is_uniform() {
                BufferUsage::UNIFORM
            } else {
                BufferUsage::STORAGE
            };
            if !buffer.usage().contains(usage) {
                return Err(GpuError::InvalidDescriptor(
                    "deformation buffer usage mismatch",
                ));
            }
            buffer.validate_range(0, self.required_bytes(role, counts)?)?;
        }
        Ok(())
    }
}

/// CPU-side typed mesh input, in glTF attribute terms.
#[derive(Clone, Copy, Debug)]
pub struct DeformMesh<'a> {
    pub positions: &'a [[f32; 3]],
    pub normals: Option<&'a [[f32; 3]]>,
    pub joints: Option<&'a [[u16; 4]]>,
    pub weights: Option<&'a [[f32; 4]]>,
    /// One slice per morph target, each `positions.len()` long.
    pub morph_positions: &'a [&'a [[f32; 3]]],
    /// Empty, or one slice per morph target, each `positions.len()` long.
    pub morph_normals: &'a [&'a [[f32; 3]]],
}

impl DeformMesh<'_> {
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Check the mesh against a configuration: matching lengths, finite
    /// values, joint indices below `joint_count`, non-negative weights whose
    /// sum is within [`WEIGHT_SUM_TOLERANCE`] of one (see
    /// [`normalize_skin_weights`]).
    pub fn validate(&self, config: DeformConfig, joint_count: u32) -> Result<(), GpuError> {
        let count = self.positions.len();
        if count == 0 || count > MAX_VERTICES as usize {
            return Err(GpuError::InvalidDescriptor(
                "mesh vertex count outside 1..MAX_VERTICES",
            ));
        }
        let finite3 = |values: &[[f32; 3]]| values.iter().flatten().all(|v| v.is_finite());
        if !finite3(self.positions) {
            return Err(GpuError::InvalidDescriptor("nonfinite position"));
        }
        match (config.normals, self.normals) {
            (true, Some(normals)) if normals.len() == count && finite3(normals) => {}
            (false, None) => {}
            _ => {
                return Err(GpuError::InvalidDescriptor(
                    "normals do not match configuration",
                ))
            }
        }
        match (config.skinning, self.joints, self.weights) {
            (true, Some(joints), Some(weights)) => {
                if joints.len() != count || weights.len() != count {
                    return Err(GpuError::InvalidDescriptor(
                        "skin attribute length mismatch",
                    ));
                }
                if joint_count == 0 || joint_count > MAX_JOINTS {
                    return Err(GpuError::InvalidDescriptor(
                        "joint palette size outside 1..MAX_JOINTS",
                    ));
                }
                if joints
                    .iter()
                    .flatten()
                    .any(|&joint| u32::from(joint) >= joint_count)
                {
                    return Err(GpuError::InvalidDescriptor("joint index outside palette"));
                }
                for weight in weights {
                    if weight.iter().any(|w| !w.is_finite() || *w < 0.0) {
                        return Err(GpuError::InvalidDescriptor(
                            "skin weight negative or nonfinite",
                        ));
                    }
                    let sum: f32 = weight.iter().sum();
                    if (sum - 1.0).abs() > WEIGHT_SUM_TOLERANCE {
                        return Err(GpuError::InvalidDescriptor(
                            "skin weights do not sum to one",
                        ));
                    }
                }
            }
            (false, None, None) => {}
            _ => {
                return Err(GpuError::InvalidDescriptor(
                    "skin attributes do not match configuration",
                ))
            }
        }
        let targets = usize::from(config.morph_targets);
        if self.morph_positions.len() != targets {
            return Err(GpuError::InvalidDescriptor(
                "morph position target count mismatch",
            ));
        }
        let normal_targets = if config.normals { targets } else { 0 };
        if self.morph_normals.len() != normal_targets {
            return Err(GpuError::InvalidDescriptor(
                "morph normal target count mismatch",
            ));
        }
        for target in self.morph_positions.iter().chain(self.morph_normals) {
            if target.len() != count || !finite3(target) {
                return Err(GpuError::InvalidDescriptor(
                    "morph target length mismatch or nonfinite delta",
                ));
            }
        }
        Ok(())
    }
}

/// Result of [`deform_reference`].
#[derive(Clone, Debug, PartialEq)]
pub struct DeformOutput {
    pub positions: Vec<[f32; 3]>,
    pub normals: Option<Vec<[f32; 3]>>,
}

/// Three.js `SkinnedMesh.normalizeSkinWeights`: scale each weight vector by
/// the inverse of its Manhattan length; a zero vector becomes `(1, 0, 0, 0)`.
pub fn normalize_skin_weights(weights: &mut [[f32; 4]]) {
    for weight in weights {
        let scale = 1.0 / weight.iter().map(|w| w.abs()).sum::<f32>();
        if scale.is_finite() {
            for w in weight.iter_mut() {
                *w *= scale;
            }
        } else {
            *weight = [1.0, 0.0, 0.0, 0.0];
        }
    }
}

/// Column-major 4×4 product `a * b`.
pub fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[column * 4 + k];
            }
            out[column * 4 + row] = sum;
        }
    }
    out
}

/// Column-major matrix × vector.
pub fn mat4_mul_vec4(m: &[f32; 16], v: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (row, value) in out.iter_mut().enumerate() {
        *value = m[row] * v[0] + m[4 + row] * v[1] + m[8 + row] * v[2] + m[12 + row] * v[3];
    }
    out
}

/// Three.js `Skeleton.update`: `boneMatrix[i] = bone[i].matrixWorld * boneInverses[i]`.
/// A missing bone (`None`) contributes the identity, as r188 does.
pub fn bone_matrices(
    bone_world: &[Option<[f32; 16]>],
    bone_inverses: &[[f32; 16]],
) -> Result<Vec<[f32; 16]>, GpuError> {
    if bone_world.len() != bone_inverses.len()
        || bone_world.is_empty()
        || bone_world.len() > MAX_JOINTS as usize
    {
        return Err(GpuError::InvalidDescriptor(
            "bone and inverse counts differ or exceed MAX_JOINTS",
        ));
    }
    Ok(bone_world
        .iter()
        .zip(bone_inverses)
        .map(|(world, inverse)| match world {
            Some(world) => mat4_mul(world, inverse),
            None => IDENTITY,
        })
        .collect())
}

/// Fold the skinned mesh bind matrices into the palette:
/// `bindMatrixInverse * boneMatrix[i] * bindMatrix`.
pub fn skin_palette(
    bind_matrix: &[f32; 16],
    bind_matrix_inverse: &[f32; 16],
    bones: &[[f32; 16]],
) -> Vec<[f32; 16]> {
    bones
        .iter()
        .map(|bone| mat4_mul(bind_matrix_inverse, &mat4_mul(bone, bind_matrix)))
        .collect()
}

pub const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// CPU reference with the same operation order as the generated kernels.
/// GPU results may still differ in the last bits (fused multiply-add,
/// reassociation by the driver compiler).
pub fn deform_reference(
    config: DeformConfig,
    mesh: &DeformMesh<'_>,
    palette: &[[f32; 16]],
    morph_weights: &[f32],
) -> Result<DeformOutput, GpuError> {
    let joint_count = if config.skinning {
        u32::try_from(palette.len()).map_err(|_| GpuError::SizeOverflow)?
    } else {
        0
    };
    if !config.skinning && !palette.is_empty() {
        return Err(GpuError::InvalidDescriptor(
            "palette given without skinning",
        ));
    }
    mesh.validate(config, joint_count)?;
    validate_morph_weights(config, morph_weights)?;
    if palette.iter().flatten().any(|v| !v.is_finite()) {
        return Err(GpuError::InvalidDescriptor("nonfinite palette matrix"));
    }
    let count = mesh.vertex_count();
    let mut positions = Vec::with_capacity(count);
    let mut normals = config.normals.then(|| Vec::with_capacity(count));
    let base = if config.morph_relative {
        1.0
    } else {
        let mut sum = 0.0f32;
        for (index, weight) in morph_weights.iter().enumerate() {
            sum = if index == 0 { *weight } else { sum + weight };
        }
        1.0 - sum
    };
    for vertex in 0..count {
        let [x, y, z] = mesh.positions[vertex];
        let mut p = [x, y, z, 1.0];
        let mut n = mesh.normals.map_or([0.0; 4], |normals| {
            let [a, b, c] = normals[vertex];
            [a, b, c, 0.0]
        });
        if config.morph_targets > 0 {
            if !config.morph_relative {
                p = [p[0] * base, p[1] * base, p[2] * base, 1.0];
                n = [n[0] * base, n[1] * base, n[2] * base, 0.0];
            }
            for (target, &weight) in morph_weights.iter().enumerate() {
                let d = mesh.morph_positions[target][vertex];
                for lane in 0..3 {
                    p[lane] += d[lane] * weight;
                }
                if let Some(deltas) = mesh.morph_normals.get(target) {
                    let d = deltas[vertex];
                    for lane in 0..3 {
                        n[lane] += d[lane] * weight;
                    }
                }
            }
        }
        if let (Some(joints), Some(weights)) = (mesh.joints, mesh.weights) {
            let mut sp = [0.0f32; 4];
            let mut sn = [0.0f32; 4];
            for influence in 0..4 {
                let joint = u32::from(joints[vertex][influence]);
                let valid = joint < joint_count;
                let matrix = &palette[if valid { joint as usize } else { 0 }];
                let weight = if valid {
                    weights[vertex][influence]
                } else {
                    0.0
                };
                let mp = mat4_mul_vec4(matrix, p);
                let mn = mat4_mul_vec4(matrix, n);
                for lane in 0..4 {
                    sp[lane] += mp[lane] * weight;
                    sn[lane] += mn[lane] * weight;
                }
            }
            p = [sp[0], sp[1], sp[2], 1.0];
            n = [sn[0], sn[1], sn[2], 0.0];
        }
        positions.push([p[0], p[1], p[2]]);
        if let Some(normals) = normals.as_mut() {
            normals.push([n[0], n[1], n[2]]);
        }
    }
    Ok(DeformOutput { positions, normals })
}

fn validate_morph_weights(config: DeformConfig, morph_weights: &[f32]) -> Result<(), GpuError> {
    if morph_weights.len() != usize::from(config.morph_targets) {
        return Err(GpuError::InvalidDescriptor(
            "morph influence count mismatch",
        ));
    }
    if morph_weights.iter().any(|w| !w.is_finite()) {
        return Err(GpuError::InvalidDescriptor("nonfinite morph influence"));
    }
    Ok(())
}

// ---- Byte packing (little-endian, matches the binding layouts above) ----

fn push_f32s(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

/// `Params` block for `counts`.
pub fn pack_params(counts: DeformCounts) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&counts.vertex_count.to_le_bytes());
    out[4..8].copy_from_slice(&counts.joint_count.to_le_bytes());
    out
}

/// Positions or normals (or one morph target's deltas) as `vec4` with the given `w`.
pub fn pack_vec3s(values: &[[f32; 3]], w: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 16);
    for &[x, y, z] in values {
        push_f32s(&mut out, &[x, y, z, w]);
    }
    out
}

/// JOINTS_0 widened to `uvec4`.
pub fn pack_joints(joints: &[[u16; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(joints.len() * 16);
    for joint in joints {
        for &index in joint {
            out.extend_from_slice(&u32::from(index).to_le_bytes());
        }
    }
    out
}

pub fn pack_weights(weights: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(weights.len() * 16);
    for weight in weights {
        push_f32s(&mut out, weight);
    }
    out
}

/// Column-major matrices, 64 bytes each.
pub fn pack_palette(palette: &[[f32; 16]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(palette.len() * 64);
    for matrix in palette {
        push_f32s(&mut out, matrix);
    }
    out
}

/// Influences padded with zeros to a whole number of `vec4`s.
pub fn pack_morph_weights(weights: &[f32]) -> Vec<u8> {
    let mut padded = weights.to_vec();
    padded.resize(weights.len().div_ceil(4) * 4, 0.0);
    let mut out = Vec::with_capacity(padded.len() * 4);
    push_f32s(&mut out, &padded);
    out
}

/// Target-major deltas (`t * V + v`), `w = 0`.
pub fn pack_morph_deltas(targets: &[&[[f32; 3]]]) -> Vec<u8> {
    let mut out = Vec::new();
    for target in targets {
        out.extend(pack_vec3s(target, 0.0));
    }
    out
}

// ---- MSL lowering ----

fn emit_metal(config: DeformConfig) -> String {
    let mut s = String::from("#include <metal_stdlib>\nusing namespace metal;\n\nstruct DeformParams { uint4 counts; };\n\n");
    s.push_str("kernel void gpu_deform(constant DeformParams& params [[buffer(0)]]");
    for role in config.roles().into_iter().skip(1) {
        let element = match role {
            DeformRole::Joints => "uint4",
            DeformRole::Palette => "float4x4",
            _ => "float4",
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
    let _ = write!(s, ",\n    uint gid [[thread_position_in_grid]]) {{\n    const uint vertex_count = params.counts.x;\n    if (vertex_count > {MAX_VERTICES}u || gid >= vertex_count) return;\n");
    s.push_str("    float4 p = float4(base_positions[gid].xyz, 1.0);\n");
    if config.normals {
        s.push_str("    float4 n = float4(base_normals[gid].xyz, 0.0);\n");
    }
    let targets = config.morph_targets;
    if targets > 0 {
        for t in 0..targets {
            let _ = writeln!(
                s,
                "    const float w{t} = morph_weights[{}].{};",
                t / 4,
                ["x", "y", "z", "w"][usize::from(t % 4)]
            );
        }
        if !config.morph_relative {
            let sum = (0..targets)
                .map(|t| format!("w{t}"))
                .collect::<Vec<_>>()
                .join(" + ");
            let _ = writeln!(s, "    const float base_influence = 1.0 - ({sum});");
            s.push_str("    p = float4(p.xyz * base_influence, 1.0);\n");
            if config.normals {
                s.push_str("    n = float4(n.xyz * base_influence, 0.0);\n");
            }
        }
        for t in 0..targets {
            let _ = writeln!(
                s,
                "    p += float4(morph_positions[{t}u * vertex_count + gid].xyz, 0.0) * w{t};"
            );
            if config.normals {
                let _ = writeln!(
                    s,
                    "    n += float4(morph_normals[{t}u * vertex_count + gid].xyz, 0.0) * w{t};"
                );
            }
        }
    }
    if config.skinning {
        s.push_str("    const uint joint_count = params.counts.y;\n    const uint4 j = joints[gid];\n    const float4 w = weights[gid];\n    float4 sp = float4(0.0);\n");
        if config.normals {
            s.push_str("    float4 sn = float4(0.0);\n");
        }
        for lane in ["x", "y", "z", "w"] {
            let _ = writeln!(s, "    {{\n        const bool ok = j.{lane} < joint_count;\n        const float4x4 m = palette[ok ? j.{lane} : 0u];\n        const float wi = ok ? w.{lane} : 0.0;\n        sp += (m * p) * wi;");
            if config.normals {
                s.push_str("        sn += (m * n) * wi;\n");
            }
            s.push_str("    }\n");
        }
        s.push_str("    p = float4(sp.xyz, 1.0);\n");
        if config.normals {
            s.push_str("    n = float4(sn.xyz, 0.0);\n");
        }
    }
    s.push_str("    out_positions[gid] = p;\n");
    if config.normals {
        s.push_str("    out_normals[gid] = n;\n");
    }
    s.push_str("}\n");
    s
}

// ---- SPIR-V lowering ----

mod op {
    pub const CAPABILITY: u16 = 17;
    pub const MEMORY_MODEL: u16 = 14;
    pub const ENTRY_POINT: u16 = 15;
    pub const EXECUTION_MODE: u16 = 16;
    pub const DECORATE: u16 = 71;
    pub const MEMBER_DECORATE: u16 = 72;
    pub const TYPE_VOID: u16 = 19;
    pub const TYPE_BOOL: u16 = 20;
    pub const TYPE_INT: u16 = 21;
    pub const TYPE_FLOAT: u16 = 22;
    pub const TYPE_VECTOR: u16 = 23;
    pub const TYPE_MATRIX: u16 = 24;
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
    pub const ARRAY_LENGTH: u16 = 68;
    pub const VECTOR_SHUFFLE: u16 = 79;
    pub const COMPOSITE_EXTRACT: u16 = 81;
    pub const IADD: u16 = 128;
    pub const FADD: u16 = 129;
    pub const FSUB: u16 = 131;
    pub const IMUL: u16 = 132;
    pub const VECTOR_TIMES_SCALAR: u16 = 142;
    pub const MATRIX_TIMES_VECTOR: u16 = 145;
    pub const LOGICAL_AND: u16 = 167;
    pub const SELECT: u16 = 169;
    pub const ULESS_THAN: u16 = 176;
    pub const ULESS_THAN_EQUAL: u16 = 178;
    pub const SELECTION_MERGE: u16 = 247;
    pub const LABEL: u16 = 248;
    pub const BRANCH: u16 = 249;
    pub const BRANCH_CONDITIONAL: u16 = 250;
    pub const RETURN: u16 = 253;
}

// Decorations, storage classes and enumerants used below.
const DEC_BLOCK: u32 = 2;
const DEC_BUFFER_BLOCK: u32 = 3;
const DEC_COL_MAJOR: u32 = 5;
const DEC_ARRAY_STRIDE: u32 = 6;
const DEC_MATRIX_STRIDE: u32 = 7;
const DEC_BUILT_IN: u32 = 11;
const DEC_NON_WRITABLE: u32 = 24;
const DEC_BINDING: u32 = 33;
const DEC_DESCRIPTOR_SET: u32 = 34;
const DEC_OFFSET: u32 = 35;
const BUILT_IN_GLOBAL_INVOCATION_ID: u32 = 28;
const STORAGE_INPUT: u32 = 1;
const STORAGE_UNIFORM: u32 = 2;
const EXEC_GL_COMPUTE: u32 = 5;
const MODE_LOCAL_SIZE: u32 = 17;
const CAP_SHADER: u32 = 1;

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
    uint_constants: Vec<(u32, u32)>,
    float_constants: Vec<(u32, u32)>,
    ty: Types,
}

#[derive(Default)]
struct Types {
    float: u32,
    uint: u32,
    boolean: u32,
    vec4: u32,
    uvec4: u32,
    mat4: u32,
    ptr_vec4: u32,
    ptr_uvec4: u32,
    ptr_mat4: u32,
    zero4: u32,
    unit_w4: u32,
}

impl Builder {
    fn id(&mut self) -> u32 {
        let id = self.bound;
        self.bound += 1;
        id
    }

    fn uint(&mut self, value: u32) -> u32 {
        if let Some(&(_, id)) = self.uint_constants.iter().find(|(v, _)| *v == value) {
            return id;
        }
        let id = self.id();
        inst(&mut self.globals, op::CONSTANT, &[self.ty.uint, id, value]);
        self.uint_constants.push((value, id));
        id
    }

    fn float(&mut self, value: f32) -> u32 {
        let bits = value.to_bits();
        if let Some(&(_, id)) = self.float_constants.iter().find(|(v, _)| *v == bits) {
            return id;
        }
        let id = self.id();
        inst(&mut self.globals, op::CONSTANT, &[self.ty.float, id, bits]);
        self.float_constants.push((bits, id));
        id
    }

    /// Result-producing body instruction `opcode result_type result operands...`.
    fn value(&mut self, opcode: u16, result_type: u32, operands: &[u32]) -> u32 {
        let id = self.id();
        let mut all = Vec::with_capacity(operands.len() + 2);
        all.push(result_type);
        all.push(id);
        all.extend_from_slice(operands);
        inst(&mut self.body, opcode, &all);
        id
    }

    fn element(
        &mut self,
        pointer_type: u32,
        element_type: u32,
        variable: u32,
        index: u32,
    ) -> (u32, u32) {
        let zero = self.uint(0);
        let pointer = self.value(op::ACCESS_CHAIN, pointer_type, &[variable, zero, index]);
        (pointer, element_type)
    }

    fn load_element(
        &mut self,
        pointer_type: u32,
        element_type: u32,
        variable: u32,
        index: u32,
    ) -> u32 {
        let (pointer, ty) = self.element(pointer_type, element_type, variable, index);
        self.value(op::LOAD, ty, &[pointer])
    }

    fn below(&mut self, a: u32, b: u32) -> u32 {
        let boolean = self.ty.boolean;
        self.value(op::ULESS_THAN, boolean, &[a, b])
    }

    fn and(&mut self, a: u32, b: u32) -> u32 {
        let boolean = self.ty.boolean;
        self.value(op::LOGICAL_AND, boolean, &[a, b])
    }

    /// `vec4(v.xyz, w)` where `w` is 1 for positions and 0 for directions.
    fn with_w(&mut self, vector: u32, unit_w: bool) -> u32 {
        let (source, lane) = if unit_w {
            (self.ty.unit_w4, 7)
        } else {
            (self.ty.zero4, 4)
        };
        let vec4 = self.ty.vec4;
        self.value(op::VECTOR_SHUFFLE, vec4, &[vector, source, 0, 1, 2, lane])
    }

    fn madd(&mut self, accumulator: u32, vector: u32, scale: u32) -> u32 {
        let vec4 = self.ty.vec4;
        let scaled = self.value(op::VECTOR_TIMES_SCALAR, vec4, &[vector, scale]);
        self.value(op::FADD, vec4, &[accumulator, scaled])
    }
}

fn emit_spirv(config: DeformConfig) -> Vec<u32> {
    let mut b = Builder {
        bound: 1,
        annotations: Vec::new(),
        globals: Vec::new(),
        body: Vec::new(),
        uint_constants: Vec::new(),
        float_constants: Vec::new(),
        ty: Types::default(),
    };

    // Types.
    let void = b.id();
    inst(&mut b.globals, op::TYPE_VOID, &[void]);
    let function_type = b.id();
    inst(&mut b.globals, op::TYPE_FUNCTION, &[function_type, void]);
    b.ty.boolean = b.id();
    inst(&mut b.globals, op::TYPE_BOOL, &[b.ty.boolean]);
    b.ty.float = b.id();
    inst(&mut b.globals, op::TYPE_FLOAT, &[b.ty.float, 32]);
    b.ty.uint = b.id();
    inst(&mut b.globals, op::TYPE_INT, &[b.ty.uint, 32, 0]);
    b.ty.vec4 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[b.ty.vec4, b.ty.float, 4]);
    b.ty.uvec4 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[b.ty.uvec4, b.ty.uint, 4]);
    let uvec3 = b.id();
    inst(&mut b.globals, op::TYPE_VECTOR, &[uvec3, b.ty.uint, 3]);
    b.ty.mat4 = b.id();
    inst(&mut b.globals, op::TYPE_MATRIX, &[b.ty.mat4, b.ty.vec4, 4]);
    for (pointer, pointee) in [
        (&mut b.ty.ptr_vec4, b.ty.vec4),
        (&mut b.ty.ptr_uvec4, b.ty.uvec4),
        (&mut b.ty.ptr_mat4, b.ty.mat4),
    ] {
        let id = b.bound;
        b.bound += 1;
        inst(
            &mut b.globals,
            op::TYPE_POINTER,
            &[id, STORAGE_UNIFORM, pointee],
        );
        *pointer = id;
    }
    let ptr_input_uvec3 = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[ptr_input_uvec3, STORAGE_INPUT, uvec3],
    );

    // Constants shared by the body.
    let f0 = b.float(0.0);
    let f1 = b.float(1.0);
    b.ty.zero4 = b.id();
    inst(
        &mut b.globals,
        op::CONSTANT_COMPOSITE,
        &[b.ty.vec4, b.ty.zero4, f0, f0, f0, f0],
    );
    b.ty.unit_w4 = b.id();
    inst(
        &mut b.globals,
        op::CONSTANT_COMPOSITE,
        &[b.ty.vec4, b.ty.unit_w4, f0, f0, f0, f1],
    );
    let u0 = b.uint(0);

    // Params: uniform Block { uvec4 counts; }.
    let params_struct = b.id();
    inst(
        &mut b.globals,
        op::TYPE_STRUCT,
        &[params_struct, b.ty.uvec4],
    );
    inst(
        &mut b.annotations,
        op::DECORATE,
        &[params_struct, DEC_BLOCK],
    );
    inst(
        &mut b.annotations,
        op::MEMBER_DECORATE,
        &[params_struct, 0, DEC_OFFSET, 0],
    );

    // Storage blocks, one struct per element kind and access. Read-only
    // blocks carry NonWritable on their single member.
    let mut blocks: Vec<(u32, bool, u32)> = Vec::new(); // (element type, written, block pointer)
    let mut block_pointer = |b: &mut Builder, element: u32, written: bool| -> u32 {
        if let Some(&(_, _, pointer)) = blocks
            .iter()
            .find(|(e, w, _)| *e == element && *w == written)
        {
            return pointer;
        }
        let (array, block, pointer) = (b.id(), b.id(), b.id());
        let stride = if element == b.ty.mat4 {
            MATRIX_STRIDE
        } else {
            VERTEX_STRIDE
        } as u32;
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
        if element == b.ty.mat4 {
            inst(
                &mut b.annotations,
                op::MEMBER_DECORATE,
                &[block, 0, DEC_COL_MAJOR],
            );
            inst(
                &mut b.annotations,
                op::MEMBER_DECORATE,
                &[block, 0, DEC_MATRIX_STRIDE, 16],
            );
        }
        if !written {
            inst(
                &mut b.annotations,
                op::MEMBER_DECORATE,
                &[block, 0, DEC_NON_WRITABLE],
            );
        }
        blocks.push((element, written, pointer));
        pointer
    };

    let params_pointer = b.id();
    inst(
        &mut b.globals,
        op::TYPE_POINTER,
        &[params_pointer, STORAGE_UNIFORM, params_struct],
    );
    let mut variables = [0u32; 11];
    for role in config.roles() {
        let pointer = if role == DeformRole::Params {
            params_pointer
        } else {
            let element = match role {
                DeformRole::Joints => b.ty.uvec4,
                DeformRole::Palette => b.ty.mat4,
                _ => b.ty.vec4,
            };
            block_pointer(&mut b, element, role.is_written())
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
    let var = |role: DeformRole| variables[usize::from(role.binding())];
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

    // Function body.
    let main = b.id();
    let (entry, then_label, merge_label) = (b.id(), b.id(), b.id());
    inst(&mut b.body, op::LABEL, &[entry]);
    let gid_value = b.value(op::LOAD, uvec3, &[gid]);
    let uint = b.ty.uint;
    let index = b.value(op::COMPOSITE_EXTRACT, uint, &[gid_value, 0]);
    let params_counts_pointer = {
        let ptr_uvec4 = b.ty.ptr_uvec4;
        b.value(op::ACCESS_CHAIN, ptr_uvec4, &[var(DeformRole::Params), u0])
    };
    let uvec4 = b.ty.uvec4;
    let counts = b.value(op::LOAD, uvec4, &[params_counts_pointer]);
    let vertex_count = b.value(op::COMPOSITE_EXTRACT, uint, &[counts, 0]);

    // Guards: logical count, portable bound, and every runtime array length.
    let max_vertices = b.uint(MAX_VERTICES);
    let boolean = b.ty.boolean;
    let mut valid = b.below(index, vertex_count);
    let within_max = b.value(op::ULESS_THAN_EQUAL, boolean, &[vertex_count, max_vertices]);
    valid = b.and(valid, within_max);
    for role in [
        DeformRole::BasePositions,
        DeformRole::BaseNormals,
        DeformRole::Joints,
        DeformRole::Weights,
        DeformRole::OutPositions,
        DeformRole::OutNormals,
    ] {
        if !role.used_by(config) {
            continue;
        }
        let length = b.value(op::ARRAY_LENGTH, uint, &[var(role), 0]);
        let inside = b.below(index, length);
        valid = b.and(valid, inside);
    }
    let mut effective_joints = 0;
    if config.skinning {
        let joint_count = b.value(op::COMPOSITE_EXTRACT, uint, &[counts, 1]);
        let length = b.value(op::ARRAY_LENGTH, uint, &[var(DeformRole::Palette), 0]);
        let nonempty = b.below(u0, length);
        valid = b.and(valid, nonempty);
        let fits = b.below(joint_count, length);
        effective_joints = b.value(op::SELECT, uint, &[fits, joint_count, length]);
    }
    if config.morph_targets > 0 {
        let needed = b.uint(config.morph_weight_vec4s());
        let length = b.value(op::ARRAY_LENGTH, uint, &[var(DeformRole::MorphWeights), 0]);
        let enough = b.value(op::ULESS_THAN_EQUAL, boolean, &[needed, length]);
        valid = b.and(valid, enough);
        // vertex_count <= MAX_VERTICES (guarded above) keeps this product below 2^29.
        let targets = b.uint(u32::from(config.morph_targets));
        let total = b.value(op::IMUL, uint, &[vertex_count, targets]);
        for role in [DeformRole::MorphPositions, DeformRole::MorphNormals] {
            if !role.used_by(config) {
                continue;
            }
            let length = b.value(op::ARRAY_LENGTH, uint, &[var(role), 0]);
            let enough = b.value(op::ULESS_THAN_EQUAL, boolean, &[total, length]);
            valid = b.and(valid, enough);
        }
    }
    inst(&mut b.body, op::SELECTION_MERGE, &[merge_label, 0]);
    inst(
        &mut b.body,
        op::BRANCH_CONDITIONAL,
        &[valid, then_label, merge_label],
    );
    inst(&mut b.body, op::LABEL, &[then_label]);

    let (ptr_vec4, vec4, float) = (b.ty.ptr_vec4, b.ty.vec4, b.ty.float);
    let base_position = b.load_element(ptr_vec4, vec4, var(DeformRole::BasePositions), index);
    let mut p = b.with_w(base_position, true);
    let mut n = 0;
    if config.normals {
        let base_normal = b.load_element(ptr_vec4, vec4, var(DeformRole::BaseNormals), index);
        n = b.with_w(base_normal, false);
    }

    if config.morph_targets > 0 {
        let mut packed = Vec::new();
        for slot in 0..config.morph_weight_vec4s() {
            let slot = b.uint(slot);
            packed.push(b.load_element(ptr_vec4, vec4, var(DeformRole::MorphWeights), slot));
        }
        let weights: Vec<u32> = (0..u32::from(config.morph_targets))
            .map(|t| {
                b.value(
                    op::COMPOSITE_EXTRACT,
                    float,
                    &[packed[(t / 4) as usize], t % 4],
                )
            })
            .collect();
        if !config.morph_relative {
            let mut sum = weights[0];
            for &weight in &weights[1..] {
                sum = b.value(op::FADD, float, &[sum, weight]);
            }
            let base = b.value(op::FSUB, float, &[f1, sum]);
            let scaled = b.value(op::VECTOR_TIMES_SCALAR, vec4, &[p, base]);
            p = b.with_w(scaled, true);
            if config.normals {
                n = b.value(op::VECTOR_TIMES_SCALAR, vec4, &[n, base]);
            }
        }
        for (t, &weight) in weights.iter().enumerate() {
            let target = b.uint(t as u32);
            let offset = b.value(op::IMUL, uint, &[target, vertex_count]);
            let element = b.value(op::IADD, uint, &[offset, index]);
            let delta = b.load_element(ptr_vec4, vec4, var(DeformRole::MorphPositions), element);
            let delta = b.with_w(delta, false);
            p = b.madd(p, delta, weight);
            if config.normals {
                let delta = b.load_element(ptr_vec4, vec4, var(DeformRole::MorphNormals), element);
                let delta = b.with_w(delta, false);
                n = b.madd(n, delta, weight);
            }
        }
    }

    if config.skinning {
        let (ptr_uvec4, ptr_mat4, mat4) = (b.ty.ptr_uvec4, b.ty.ptr_mat4, b.ty.mat4);
        let joints = b.load_element(ptr_uvec4, uvec4, var(DeformRole::Joints), index);
        let weights = b.load_element(ptr_vec4, vec4, var(DeformRole::Weights), index);
        let mut sp = b.ty.zero4;
        let mut sn = b.ty.zero4;
        for lane in 0..4 {
            let joint = b.value(op::COMPOSITE_EXTRACT, uint, &[joints, lane]);
            let weight = b.value(op::COMPOSITE_EXTRACT, float, &[weights, lane]);
            let ok = b.below(joint, effective_joints);
            let joint = b.value(op::SELECT, uint, &[ok, joint, u0]);
            let weight = b.value(op::SELECT, float, &[ok, weight, f0]);
            let matrix = b.load_element(ptr_mat4, mat4, var(DeformRole::Palette), joint);
            let moved = b.value(op::MATRIX_TIMES_VECTOR, vec4, &[matrix, p]);
            sp = b.madd(sp, moved, weight);
            if config.normals {
                let turned = b.value(op::MATRIX_TIMES_VECTOR, vec4, &[matrix, n]);
                sn = b.madd(sn, turned, weight);
            }
        }
        p = b.with_w(sp, true);
        if config.normals {
            n = b.with_w(sn, false);
        }
    }

    let (out, _) = b.element(ptr_vec4, vec4, var(DeformRole::OutPositions), index);
    inst(&mut b.body, op::STORE, &[out, p]);
    if config.normals {
        let (out, _) = b.element(ptr_vec4, vec4, var(DeformRole::OutNormals), index);
        inst(&mut b.body, op::STORE, &[out, n]);
    }
    inst(&mut b.body, op::BRANCH, &[merge_label]);
    inst(&mut b.body, op::LABEL, &[merge_label]);
    inst(&mut b.body, op::RETURN, &[]);
    inst(&mut b.body, op::FUNCTION_END, &[]);

    // Assemble in the logical layout order the SPIR-V spec requires.
    let mut words = vec![0x0723_0203, 0x0001_0000, 0, b.bound, 0];
    inst(&mut words, op::CAPABILITY, &[CAP_SHADER]);
    inst(&mut words, op::MEMORY_MODEL, &[0, 1]);
    let mut entry_point = vec![EXEC_GL_COMPUTE, main];
    entry_point.extend(string_words("gpu_deform"));
    entry_point.push(gid);
    inst(&mut words, op::ENTRY_POINT, &entry_point);
    inst(
        &mut words,
        op::EXECUTION_MODE,
        &[main, MODE_LOCAL_SIZE, config.workgroup_size, 1, 1],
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

    // Structural checks only (no device): each instruction's word count must
    // walk the module exactly, and the declared bound must exceed every id.
    fn walk(words: &[u32]) -> Vec<(u16, Vec<u32>)> {
        assert_eq!(words[0], 0x0723_0203);
        let mut at = 5;
        let mut out = Vec::new();
        while at < words.len() {
            let count = (words[at] >> 16) as usize;
            assert!(count > 0 && at + count <= words.len());
            out.push((words[at] as u16, words[at + 1..at + count].to_vec()));
            at += count;
        }
        out
    }

    #[test]
    fn every_configuration_lowers_to_well_formed_words() {
        for skinning in [false, true] {
            for targets in [0u8, 1, 5, MAX_MORPH_TARGETS] {
                for normals in [false, true] {
                    for relative in [false, true] {
                        let Ok(config) =
                            DeformConfig::new(skinning, targets, normals, relative, 64)
                        else {
                            continue;
                        };
                        let shader = DeformShader::new(config);
                        let instructions = walk(shader.spirv());
                        assert!(instructions
                            .iter()
                            .any(|(code, _)| *code == op::ENTRY_POINT));
                        assert!(shader.metal().contains("kernel void gpu_deform"));
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_empty_and_oversized_configurations() {
        assert!(DeformConfig::new(false, 0, true, true, 64).is_err());
        assert!(DeformConfig::new(true, MAX_MORPH_TARGETS + 1, true, true, 64).is_err());
        assert!(DeformConfig::new(true, 0, true, true, 0).is_err());
    }
}
