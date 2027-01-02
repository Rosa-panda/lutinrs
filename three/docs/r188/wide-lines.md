# Wide line addon static data

Pinned r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391. The existing native
ordinary indexed LineGeometry is a different type; its public behavior is
unchanged. Wide-line CPU data does not imply visible thick lines.

## [LineSegmentsGeometry](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineSegmentsGeometry.js)
| Direct symbol | src/wide_line_geometry.rs | Status |
|---|---|---|
| constructor | WideLineSegmentsGeometry::new / template | 部分: fixed original 8 vertices/UV and 18 indices; base geometry and instancing data separate |
| applyMatrix4 | apply_matrix4 | 部分: checked native endpoint transform, no GPU state |
| setPositions | set_positions / set_segments | 部分: finite xyz xyz pairs, max 1,000,000 segments; coincident endpoints retained |
| setColors | set_colors / set_color_pairs | 部分: finite linear RGB pairs, count checked; empty clears; count-changing positions clear inconsistent color data |
| fromWireframeGeometry | from_wireframe_geometry | 部分: uses existing native wireframe line/index order |
| fromEdgesGeometry | from_edges_geometry | 部分: uses existing native edges line/index order |
| fromMesh | from_mesh_geometry | 部分: native ordinary mesh wireframe extraction only |
| fromLineSegments | from_line_segments / from_lines | 部分: native indexed segment order |
| instanceCount | instance_count() | 已实现: number of endpoint pairs |
| instanceStart / instanceEnd | WideLineBuffers::positions (paired typed owner and start/end descriptors) | 部分: native instanced stride 6 |
| instanceColorStart / instanceColorEnd | WideLineBuffers::colors | 部分: optional typed paired stride 6 |
| computeBoundingBox | compute_bounding_box | 部分: endpoint AABB only |
| computeBoundingSphere | compute_bounding_sphere | 部分: endpoint sphere around AABB center, native numeric precision |
| toJSON | upstream TODO | 缺失 upstream; no invented byte format |
| isLineSegmentsGeometry / type | native concrete WideLineSegmentsGeometry | 部分: no JS discriminator |

## [LineGeometry](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineGeometry.js)
| Direct symbol | WideLineGeometry | Status |
|---|---|---|
| constructor | new | 部分: native wrapper ownership, segments exposed |
| setPositions | set_positions | 部分: xyz polyline converted to adjacent pairs |
| setColors | set_colors | 部分: vertex RGB converted to adjacent pairs |
| setFromPoints | set_from_points / set_from_points_2d | 部分: native Vector3 and Vector2 APIs |
| fromLine | from_line | 部分: native authored chain; assumes point order |
| isLineGeometry / type | WideLineGeometry concrete | 部分: distinct from existing ordinary LineGeometry |

## [WireframeGeometry2](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/WireframeGeometry2.js)
| Direct symbol | Native | Status |
|---|---|---|
| constructor | WireframeGeometry2::new | 部分: native ordinary wireframe extraction to wide endpoint records |
| isWireframeGeometry2 / type | Native wrapper | 部分 |

## [LineSegments2](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineSegments2.js)
| Direct symbol / contract | Native | Status |
|---|---|---|
| computeLineDistances | WideLineSegmentsGeometry::compute_line_distances | 部分: cumulative continuation even across disconnected segments, f32 endpoint values |
| instanceDistanceStart / instanceDistanceEnd | WideLineBuffers::distances | 部分: optional typed paired stride 2 |
| constructor / raycast / shader-based line expansion / onBeforeRender | No runtime LineSegments2/WebGPU object | 后续门控 |
| LineMaterial / Line2 / Wireframe / webgpu equivalents | No wide stroke material/object renderer | 后续门控 |

The exact CPU template is sourced from MIT-licensed r188; no renderer or
third-party runtime dependency. Existing geometry, math, local precision,
GPU base and real width/rasterization behavior remain untouched.
No cloud compilation or tests.
