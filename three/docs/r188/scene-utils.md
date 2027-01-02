# SceneUtils ordinary static addon

Pinned source: [r188 examples/jsm/utils/SceneUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SceneUtils.js).

| r188 symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| createMeshesFromInstancedMesh | src/scene_utils.rs / SceneUtils::create_meshes_from_instanced_mesh | 部分 | bounded owned mesh expansion, preserves parent and exact manual transform, native instance RGB factor; typed instance expansion also available as TypedInstancedMesh::to_group |
| createMeshesFromMultiMaterialMesh | src/objects.rs / TypedMesh::to_group | 部分 | native typed material group conversion; richer exact upstream attribute expansion/order pending local |
| createMultiMaterialObject | src/scene_utils.rs / SceneUtils::create_multi_material_object | 已实现 | entire native geometry cloned per material, with allocation budget |
| reduceVertices | — | 本地专项 | full heterogeneous object/posed vertex traversal and exact semantics require local verification |
| sortInstancedMesh | src/scene_utils.rs / SceneUtils::sort_instanced_mesh / sort_typed_instanced_mesh | 部分 | stable source index permutation of local transform, sparse color, typed static morph rows; arbitrary custom GPU instance attribute storage deferred |
| traverseGenerator | src/scene_utils.rs / SceneUtils::traverse_generator | 已实现 | lazy native preorder borrowed node iterator |
| traverseVisibleGenerator | src/scene_utils.rs / SceneUtils::traverse_visible_generator | 已实现 | hidden node prunes whole branch |
| traverseAncestorsGenerator | src/scene_utils.rs / SceneUtils::traverse_ancestors_generator | 部分 | nearest parent first, native Scene container separate from Node |

No actual rendering, GPU, animation, or cloud tests. Local difficult geometry repair unchanged.
