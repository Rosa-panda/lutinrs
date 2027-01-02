# Ordinary static debug helper addons

Pinned source:
- [helpers/OctreeHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/OctreeHelper.js)
- [helpers/RectAreaLightHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/RectAreaLightHelper.js)

| Symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| OctreeHelper constructor / update | src/debug_helpers.rs / OctreeHelper::new / update | 部分 | actual child octant boxes in build order, omit degenerate zero-length edges, update preserves native line transform/material; source root excluded |
| OctreeHelper.octree / color | src/debug_helpers.rs / OctreeHelper::new / line.material | 部分 | tree borrowed per update, color native material |
| RectAreaLightHelper constructor / updateMatrixWorld | src/debug_helpers.rs / RectAreaLightHelper::new / update | 部分 | actual rectangle outline/backside plane, light-derived or overridden color and world pose without scale, independent world-space root rather than JS child |
| RectAreaLightHelper.color | src/debug_helpers.rs / RectAreaLightHelper::color | 已实现 | explicit optional override |
| both dispose | Rust ownership | 部分 | owned line/mesh drop; no GPU disposal event |

Pure geometry descriptions. No actual renderer, device, local geometry repair or cloud tests.
