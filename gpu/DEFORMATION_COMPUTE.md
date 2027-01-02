# Mesh deformation compute (skinning + morph targets)

Owner of this ledger: Claude (cloud). Source-level only: nothing here has been
run on a Vulkan or Metal device, and no SPIR-V validator has been run. Native
acceptance (spirv-val, MSL compile, dispatch, numeric comparison with the CPU
reference) belongs to the local line.

File: `gpu/src/deform_compute.rs`. Not declared in `lib.rs`; the GPU
integration line adds `pub mod deform_compute;` when it connects the module.

## What it is

One fixed, typed kernel `gpu_deform` per `DeformConfig`, lowered to:

- SPIR-V 1.0, `GLCompute`, `LocalSize(workgroup_size, 1, 1)`, capability
  `Shader` only, no extended instruction set, no extensions.
- MSL `kernel void gpu_deform(...)`.

No source text, expression graph or address is accepted from callers. It does
not reuse or duplicate `shader.rs` map/zip or the shader graph.

`DeformConfig::new(skinning, morph_targets, normals, morph_relative, workgroup_size)`:

- at least one of skinning or `morph_targets > 0`;
- `morph_targets <= 32` (unrolled in the kernel);
- `workgroup_size` 1..128.

## Semantics

Order and formulas follow three.js r188 `morphtarget_vertex`,
`morphnormal_vertex`, `skinning_vertex`, `skinnormal_vertex`, and glTF 2.0
skins/morph targets:

1. `p = vec4(base.xyz, 1)`, `n = vec4(normal.xyz, 0)`.
2. Morph, relative (`morph_relative = true`, glTF and
   `morphTargetsRelative`): `p += delta_t * w_t`, same for normals.
   Absolute (`false`): `p.xyz *= 1 - Σw`, `n *= 1 - Σw`, then add
   `target_t * w_t` (r188 `morphTargetBaseInfluence`).
3. Skinning: `p = Σ_i w_i * (palette[j_i] * p)`, `n = Σ_i w_i * (palette[j_i] * n)`
   over the four influences; result `w` forced back to 1 / 0.
4. Outputs are written as `vec4` with `w = 1` (positions) and `w = 0` (normals).

The palette entries are expected to be
`bindMatrixInverse * boneMatrix[i] * bindMatrix` with
`boneMatrix[i] = bone.matrixWorld * boneInverses[i]`. CPU helpers:
`bone_matrices` (r188 `Skeleton.update`, missing bone → identity) and
`skin_palette`.

Deliberate r188 behaviour kept:

- normals use the same blended matrix as positions, not its inverse transpose;
- normals are not renormalized (three.js normalizes later in `normal_vertex`);
- weights are not normalized in the kernel; `normalize_skin_weights` mirrors
  `SkinnedMesh.normalizeSkinWeights` for the CPU side.

## Bindings

Vulkan descriptor set 0 binding n; Metal `[[buffer(n)]]`. Numbers are fixed
per role; roles the configuration doesn't use are absent.

| n | Role | Kind | Element | Bytes needed |
|---|---|---|---|---|
| 0 | Params | uniform buffer (`Block`) | `uvec4(vertex_count, joint_count, 0, 0)` | 16 |
| 1 | BasePositions | storage read (`BufferBlock`, NonWritable) | `vec4`, w ignored | 16·V |
| 2 | BaseNormals | storage read | `vec4`, w ignored | 16·V |
| 3 | Joints | storage read | `uvec4` (JOINTS_0 widened to u32) | 16·V |
| 4 | Weights | storage read | `vec4` (WEIGHTS_0) | 16·V |
| 5 | Palette | storage read | `mat4` column-major, MatrixStride 16 | 64·J |
| 6 | MorphWeights | storage read | `vec4`, target t at lane t % 4 | 16·⌈T/4⌉ |
| 7 | MorphPositions | storage read | `vec4`, index `t·V + v` | 16·T·V |
| 8 | MorphNormals | storage read | `vec4`, index `t·V + v` | 16·T·V |
| 9 | OutPositions | storage write | `vec4` | 16·V |
| 10 | OutNormals | storage write | `vec4` | 16·V |

Packing helpers produce these exact byte layouts: `pack_params`, `pack_vec3s`,
`pack_joints`, `pack_weights`, `pack_palette`, `pack_morph_weights`,
`pack_morph_deltas`.

## Bounds

- `DeformShader::validate_counts`: `1 <= V <= 2^23`; skinning needs
  `1 <= J <= 1024`, otherwise `J = 0`.
- `DeformShader::dispatch_groups`: `[ceil(V / workgroup), 1, 1]`, at most
  65 535 groups.
- `DeformShader::validate_buffers`: every used role present and no unused role
  given, usage `UNIFORM` / `STORAGE`, and each range covers `required_bytes`.
- SPIR-V kernel: the whole body is skipped unless `index < V`, `V <= 2^23`,
  `index < OpArrayLength` of every per-vertex buffer, palette length ≥ 1,
  morph weight length ≥ ⌈T/4⌉, and `T·V <=` each morph delta length (no wrap:
  V ≤ 2^23, T ≤ 32). A joint index `>= min(J, palette length)` contributes
  weight 0 (uses matrix 0).
- MSL kernel: Metal has no runtime array lengths, so it only checks
  `gid < V` and `V <= 2^23`, and clamps joints against `J`. It relies on
  `validate_buffers` having been called with the same counts.
- CPU mesh validation (`DeformMesh::validate`): lengths, finite values,
  joints `< J`, weights non-negative and summing to 1 ± 1e-3.

The native adapter still has to check device identity, descriptor types
(uniform vs storage buffer), and that outputs alias no input.

## CPU reference

`deform_reference(config, mesh, palette, morph_weights)` uses the same
operation order as the kernels. GPU results can differ in the last bits
(FMA, driver reassociation), so comparisons need a tolerance.

## Not supported / left out

- More than 4 influences per vertex (JOINTS_1/WEIGHTS_1), dual-quaternion
  skinning, more than 32 morph targets, morph targets on tangents, colors or
  UVs (r188 `morphcolor_vertex`), tangent skinning.
- `BatchedMesh`/instanced skinning, bone textures, GPU computation of
  `boneMatrix` from a joint hierarchy (done on CPU by `bone_matrices`).
- Packed 8/16-bit joint or weight buffers and f16 data on the GPU side
  (inputs are widened by the packing helpers).
- Native pipeline creation, descriptor set writes, dispatch, barriers between
  deformation and draw: owned by the GPU integration line.

## Still to verify (local)

- `spirv-val --target-env vulkan1.1` on each configuration (every combination
  of skinning / 0, 1, 5, 32 targets / normals / relative).
- MSL compile on macOS and iOS.
- Numeric match against `deform_reference` on a glTF skinned + morphed sample
  (e.g. Khronos `RiggedFigure`, `AnimatedMorphCube`).
- Confirm r188 semantics on a real three.js scene if needed: order of morph
  then skin, absolute morph base influence, normal transform.
