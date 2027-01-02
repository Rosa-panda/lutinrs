# Authored LightProbeGrid foundation

Pinned [r188 LightProbeGrid.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/LightProbeGrid.js) and
[LightProbeGridNode.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/tsl/lighting/LightProbeGridNode.js).

| Direct symbol or protocol | src/light_probe_grid.rs LightProbeGrid | Status |
|---|---|---|
| constructor | new(size, resolution) | 部分: dimensions, default round/max1 resolution; bounded 131,072 authored SH entries; no Object3D/Light inheritance or texture |
| width / height / depth | size / set_size | 部分: finite positive dimensions only |
| resolution | resolution | 已实现: fixed native axis counts |
| boundingBox / updateBoundingBox | bounding_box / set_position / set_size | 部分: transactional axis-aligned world bounds |
| getProbePosition | get_probe_position | 部分: same half-cell center formula, explicit checked indices |
| bake start/count logical order | index_of / coordinates_of / set_probe_range | 部分: X, then Z, then Y authored coefficient replacements; no rendering or baking |
| texture | probes / get_probe / set_probe | 部分: CPU-owned raw radiance SH values, not packed GPU atlas |
| LightProbeGridNode interpolation | sample / sample_clamped | 部分: native trilinear SH coefficient data sampling; no shader normalization, normal offset, bias or irradiance evaluation |
| priority / overlap resolution | no renderer selection | 后续门控 |
| bake / incremental GPU passes / indirect bounces | not implemented | 后续门控 |
| dispose | ordinary Rust ownership | 部分: no native GPU resources |
| LightProbeGridWebGL / voxel baker / grid helper renderer | not implemented | 后续门控 |

No changes to CPU studio materials, PMREM, core geometry or other renderer paths.
No cloud compilation or tests. Explicit authored data API, not a claim that
probe baking or rendered indirect illumination is complete.
