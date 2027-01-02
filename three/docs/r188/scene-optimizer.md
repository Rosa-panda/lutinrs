# SceneOptimizer static empty-group cleanup

Pinned [r188 SceneOptimizer.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SceneOptimizer.js).

| Source symbol | Native src/scene_optimizer.rs | Status |
|---|---|---|
| constructor / scene / options | SceneOptimizer explicit caller-owned Scene/Group argument | 部分: no live scene object or implicit optimizer workflow |
| removeEmptyNodes | remove_empty_nodes / remove_empty_nodes_in_group | 部分: bounded 100k nodes/depth128 postorder; only empty default Object3D native Group leaves removed, default parent may become empty; authored nondefault metadata/transforms preserved; LOD slots/clipping objects preserved |
| disposeMeshes | not implemented | 本地专项: native resource/ownership semantics differ |
| toBatchedMesh | existing BatchedMesh static data but no automatic scene optimizer | 本地专项 |
| toInstancingMesh | existing native InstancedMesh/scene tools but no automatic optimizer | 本地专项 |

The original JS removes empty Group/Object3D nodes more broadly; this native
variation deliberately preserves meaningful authored state. Relative sibling
order is retained, positional NodePath caches need rebuilding, no automatic
scene/resource disposal or renderer action. No cloud tests.
