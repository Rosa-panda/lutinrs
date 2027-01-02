# Gyroscope static world transform

Pinned [r188 Gyroscope.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/Gyroscope.js).

| Source symbol | Native src/gyroscope.rs | Status |
|---|---|---|
| constructor | Gyroscope static entrypoints | 部分: no specialized Object3D instance |
| updateMatrixWorld | world_matrix(local,parent), world_matrix_from_object | 部分: parent*local translation/scale and local rotation; no-parent finite local copied; native checked decomposition policy, unsupported shear/singularity rejected when decomposition required |
| matrixAutoUpdate / matrixWorldNeedsUpdate / force / descendant propagation | ordinary caller-owned scene transform state | 后续门控 / native adaptation: no live specialized subclass or automatic propagation |

No sensor or device access. Pure authored transform data only, uses existing
Matrix4 composition/decomposition without modifying those algorithms.
No cloud tests.
