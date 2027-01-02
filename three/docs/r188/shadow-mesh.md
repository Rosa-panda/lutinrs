# ShadowMesh planar projection data

Pinned [r188 ShadowMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/ShadowMesh.js).

| Direct symbol / contract | Native src/shadow_mesh_projection.rs | Status |
|---|---|---|
| update(plane, lightPosition4D) matrix | ShadowMeshProjection::from_r188_plane / compose_world | 部分: exact source sign convention n·x−constant, homogeneous matrix and shadow*world composition; native f64 intermediate/f32 storage, checked nonfinite and degenerate input |
| native mathematical plane | from_native_plane / from_homogeneous_plane | Native adapter: n·x+constant convention, separate explicit homogeneous coefficients |
| meshMatrix | compose_world caller-owned matrix | 部分: no reference mesh tracking |
| constructor / Mesh geometry alias / material | not implemented | 后续门控 |
| frustumCulled=false / matrixAutoUpdate=false | no stored runtime flags | 后续门控 |
| Stencil, opacity, layering, actual projected shadow rendering | not implemented | 后续门控 |

The matrix is singular by definition and is intended as projective data.
There is no modification of native Plane or Matrix4 algorithms, actual
mesh transforms, stencil, material, rendering, or local visual validation.
No cloud compilation or tests.
