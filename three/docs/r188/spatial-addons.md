# Ordinary spatial and color addon direct-symbol audit
Pinned r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391. This is API/source mapping,
not exact numeric results; native ownership/checked limits differ from mutable JS objects.

## [ColorUtils](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/ColorUtils.js)
| Symbol | Native | Status |
|---|---|---|
| setKelvin | src/color_addons.rs ColorUtils::set_kelvin / from_kelvin | 部分: finite temperature clamp 1000–40000 K, r188 approximate channel formula and explicit sRGB conversion into native linear color |

## [OBB](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/OBB.js)
| Symbol | src/spatial_shapes.rs OBB native | Status |
|---|---|---|
| constructor | new | 部分: checked half sizes/orthonormal rotation |
| center | center() | 已实现: readonly native accessor |
| halfSize | half_size() | 已实现: readonly native accessor |
| rotation | rotation() | 已实现: readonly native accessor |
| set | set | 部分: checked |
| copy | copy | 部分: value |
| clone | Clone/Copy | 部分: native value |
| getSize | get_size | 部分: checked full extents |
| clampPoint | clamp_point | 部分: checked native value |
| containsPoint | contains_point | 部分: native numeric |
| intersectsBox3 | intersects_box3 | 部分: native numeric |
| intersectsSphere | intersects_sphere | 部分: native numeric |
| intersectsOBB | intersects_obb | 部分: checked epsilon |
| intersectsPlane | intersects_plane | 部分: native numeric |
| intersectRay | intersect_ray | 部分: checked optional intersection |
| intersectsRay | intersects_ray | 部分: checked bool |
| fromBox3 | from_box3 | 部分: checked construction |
| equals | equals | 已实现: native value equality |
| applyMatrix4 | apply_matrix4 | 部分: checked representable OBB transform, not arbitrary shear |

## [Capsule](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Capsule.js)
| Symbol | src/spatial_shapes.rs Capsule native | Status |
|---|---|---|
| constructor | new | 部分: checked |
| start | start() | 已实现: readonly value |
| end | end() | 已实现: readonly value |
| radius | radius() | 已实现: readonly value |
| clone | native Clone/Copy | 部分 |
| set | set | 部分: checked |
| copy | copy | 部分: value |
| getCenter | get_center | 部分: native result |
| translate | translate | 部分: checked |
| intersectsBox | intersects_box | 部分: native geometric predicate |

## [MeshSurfaceSampler](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/MeshSurfaceSampler.js)
| Symbol | src/surface_sampler.rs MeshSurfaceSampler | Status |
|---|---|---|
| constructor | new(&BufferGeometryData) | 部分: borrows immutable local-space geometry |
| setWeightAttribute | set_weight_attribute | 部分: checked typed attribute, invalidates distribution |
| build | build | 部分: bounded f64 face-area distribution |
| setRandomGenerator | sample_with | 部分: inject explicit callback per sampling call, not ambient stored RNG |
| sample | sample / sample_with / sample_face | 部分: SurfaceSample contains vertex IDs, local position, normal, optional color/alpha/UV |

## [ConvexHull](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/ConvexHull.js)
| Symbol | src/hull.rs ConvexHull | Status |
|---|---|---|
| constructor | new | 已实现: empty native hull |
| setFromPoints | set_from_points | 部分: bounded incremental hull rather than upstream Quickhull internals |
| setFromObject | set_from_object / set_from_scene | 部分: static transformed geometry |
| containsPoint | contains_point | 部分: native numeric |
| intersectRay | intersect_ray | 部分: optional checked result |
| intersectsRay | intersects_ray | 部分: checked bool |
| makeEmpty | make_empty | 已实现 |
| Face / HalfEdge / VertexNode / VertexList exports | HullFace public triangle record, private native builder | 缺失: no upstream mutable half-edge graph contract; substantial topology algorithm left local |

## [Octree](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Octree.js)
| Symbol | src/spatial.rs Octree native | Status |
|---|---|---|
| constructor | new / with_options | 部分: checked optional bounds |
| addTriangle | add_triangle | 部分 |
| calcBox | calc_box | 部分 |
| split | build private partition | 部分: no direct mutable node splitting API |
| build | build | 部分: checked bounded tree |
| getRayTriangles | get_ray_triangles | 部分: bounded triangle indices |
| getSphereTriangles | get_sphere_triangles | 部分: bounded indices |
| getBoxTriangles | get_box_triangles | 部分: bounded indices |
| getCapsuleTriangles | get_capsule_triangles | 部分: bounded indices |
| triangleCapsuleIntersect | overlap_capsule | 部分: overlap predicate only, no contact depth/normal |
| triangleBoxIntersect | overlap_box | 部分: overlap predicate only |
| triangleSphereIntersect | overlap_sphere | 部分: overlap predicate only |
| boxIntersect | overlap_box | 部分: matching index set, not aggregate penetration result |
| sphereIntersect | overlap_sphere | 部分: matching index set, not aggregate penetration result |
| capsuleIntersect | overlap_capsule | 部分: matching index set, not aggregate penetration result |
| rayIntersect | ray_intersect | 部分: nearest ray hit, backface and work limit explicit |
| fromGraphNode | from_graph_node | 部分: bounded authored static geometry |
| clear | clear | 已实现: native state reset |

Contact resolution/penetration vectors, exact numerical behavior and topology remain local validation/implementation, not inferred from similar overlap names.
