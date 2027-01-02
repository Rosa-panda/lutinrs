# SelectionBox ordinary static scene query

Pinned source: [r188 examples/jsm/interactive/SelectionBox.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/interactive/SelectionBox.js).

| Symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor / startPoint / endPoint | src/selection_box.rs / SelectionBox::new / start / end | 部分 | NDC rectangle values; caller supplies camera and scene to select, not stored object references |
| select / collection / instances / batches | src/selection_box.rs / SelectionBox::select / SelectionHit | 部分 | actual ordinary center-point selection and instance/batch IDs, stable NodePath until hierarchy edits; native clip depth and optional axial max_depth |
| deep / _updateFrustum | src/selection_box.rs / max_depth and Query::point | 部分 | clip-space projection query, not exact upstream perspective far corner-plane construction; exact frustum semantics left to local |
| _searchChildInFrustum | src/selection_box.rs / Query::visit | 部分 | ordinary mesh/typed mesh, line, points, multi mesh, instances and batches; no actual device/renderer and no GPU visibility/occlusion |

Visible-only optional; default includes hidden objects like upstream search. Degenerate rectangles select exact coordinate instead of epsilon expansion. No cloud tests.
