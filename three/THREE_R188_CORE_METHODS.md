# r188 ordinary foundational class method ledger

Pinned official source: ef8cc6431ec0caea30aa9326dcf5d55d83f77391. Each direct class method is listed with actual Rust method name if identified, or explicitly pending. Inherited JS methods map to the relevant Rust owned object/value/trait; name alone does not establish complete signature or behavior. The table is source inventory, **not compiled or behavioral evidence**. Private JS browser/GPU internals remain later backend adapters.

## ArrayCamera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/ArrayCamera.js) — Rust `ArrayCamera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |

## Camera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/Camera.js) — Rust `Camera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| get reversedDepth | Rust field/typed method where available; property behavior pending review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| getWorldDirection | `get_world_direction / get_world_direction_with_parent` — partial, native checked API |
| updateMatrixWorld | `world_matrix / Scene::world_matrix_at (on demand)` — partial; explicit native ownership / signature differences |
| updateWorldMatrix | `world_matrix / Scene::world_matrix_at (on demand)` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |

## CubeCamera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/CubeCamera.js) — Rust `CubeCamera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| updateCoordinateSystem | Renderer coordinate-system adaptation belongs to later rendering stage |
| update | `update` — partial, compare signature and semantics |

## OrthographicCamera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/OrthographicCamera.js) — Rust `OrthographicCamera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| setViewOffset | `set_view_offset` — partial, compare signature and semantics |
| clearViewOffset | `clear_view_offset` — partial, compare signature and semantics |
| updateProjectionMatrix | `update_projection_matrix` — partial, compare signature and semantics |
| toJSON | `export_three_json camera node` — partial; explicit native ownership / signature differences |

## PerspectiveCamera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/PerspectiveCamera.js) — Rust `PerspectiveCamera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| setFocalLength | `set_focal_length` — partial, compare signature and semantics |
| getFocalLength | `focal_length` — partial, native checked API |
| getEffectiveFOV | `effective_fov` — partial, compare signature and semantics |
| getFilmWidth | `film_width` — partial, compare signature and semantics |
| getFilmHeight | `film_height` — partial, compare signature and semantics |
| getViewBounds | `view_bounds` — partial, native checked API |
| getViewSize | `view_size` — partial, compare signature and semantics |
| setViewOffset | `set_view_offset` — partial, compare signature and semantics |
| clearViewOffset | `clear_view_offset` — partial, compare signature and semantics |
| updateProjectionMatrix | `update_projection_matrix` — partial, compare signature and semantics |
| toJSON | `export_three_json camera node` — partial; explicit native ownership / signature differences |

## StereoCamera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/StereoCamera.js) — Rust `StereoCamera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| update | `update` — partial, compare signature and semantics |

## BufferAttribute

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/BufferAttribute.js) — Rust `BufferAttribute`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| onUploadCallback | Later real-time renderer/platform contract; not executed in #182 |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| setUsage | `set_usage` — partial; explicit native ownership / signature differences |
| addUpdateRange | `add_update_range` — partial; explicit native ownership / signature differences |
| clearUpdateRanges | `clear_update_ranges` — partial; explicit native ownership / signature differences |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copyAt | `copy_at` — partial, compare signature and semantics |
| copyArray | `copy_array` — partial; explicit native ownership / signature differences |
| applyMatrix3 | `apply_matrix3` — partial, compare signature and semantics |
| applyMatrix4 | `apply_matrix4` — partial, compare signature and semantics |
| applyNormalMatrix | `apply_normal_matrix` — partial, compare signature and semantics |
| transformDirection | `transform_direction` — partial, compare signature and semantics |
| set | `set` — partial, compare signature and semantics |
| getComponent | `get_component` — partial, compare signature and semantics |
| setComponent | `set_component` — partial, compare signature and semantics |
| getX | `get_x` — partial, compare signature and semantics |
| setX | `set_x` — partial, compare signature and semantics |
| getY | `get_y` — partial, compare signature and semantics |
| setY | `set_y` — partial, compare signature and semantics |
| getZ | `get_z` — partial, compare signature and semantics |
| setZ | `set_z` — partial, compare signature and semantics |
| getW | `get_w` — partial, compare signature and semantics |
| setW | `set_w` — partial, compare signature and semantics |
| setXY | `set_xy` — partial; explicit native ownership / signature differences |
| setXYZ | `set_xyz` — partial; explicit native ownership / signature differences |
| setXYZW | `set_xyzw` — partial; explicit native ownership / signature differences |
| onUpload | Later real-time renderer/platform contract; not executed in #182 |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `BufferGeometryData::to_three_json_record attribute records` — partial; explicit native ownership / signature differences |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |
| _denormalize | Internal JS mechanism; native equivalent or renderer adapter pending |
| _normalize | Internal JS mechanism; native equivalent or renderer adapter pending |

## BufferGeometry

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/BufferGeometry.js) — Rust `BufferGeometry`, `BufferGeometryData`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| getIndex | `get_index` — partial; explicit native ownership / signature differences |
| setIndex | `set_index` — partial, compare signature and semantics |
| setIndirect | Later real-time renderer/platform contract; not executed in #182 |
| getIndirect | Later real-time renderer/platform contract; not executed in #182 |
| getAttribute | `get_attribute` — partial, compare signature and semantics |
| setAttribute | `set_attribute` — partial, compare signature and semantics |
| deleteAttribute | `delete_attribute` — partial, compare signature and semantics |
| hasAttribute | `has_attribute` — partial, compare signature and semantics |
| addGroup | `add_group` — partial, compare signature and semantics |
| clearGroups | `clear_groups` — partial, compare signature and semantics |
| setDrawRange | `set_draw_range` — partial, compare signature and semantics |
| applyMatrix4 | `apply_matrix4` — partial, compare signature and semantics |
| applyQuaternion | `apply_quaternion` — partial; explicit native ownership / signature differences |
| rotateX | `rotate_x` — partial, compare signature and semantics |
| rotateY | `rotate_y` — partial, compare signature and semantics |
| rotateZ | `rotate_z` — partial, compare signature and semantics |
| translate | `translate` — partial, compare signature and semantics |
| scale | `scale` — partial, compare signature and semantics |
| lookAt | `look_at` — partial; explicit native ownership / signature differences |
| center | `center` — partial, compare signature and semantics |
| setFromPoints | `set_from_points` — partial; explicit native ownership / signature differences |
| computeBoundingBox | `compute_bounding_box` — partial, compare signature and semantics |
| computeBoundingSphere | `compute_bounding_sphere` — partial, compare signature and semantics |
| computeTangents | `compute_tangents` — partial, compare signature and semantics |
| computeVertexNormals | `compute_vertex_normals` — partial, compare signature and semantics |
| normalizeNormals | `normalize_normals` — partial, compare signature and semantics |
| toNonIndexed | `to_non_indexed` — partial, compare signature and semantics |
| toJSON | `to_three_json_record` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |

## Clock

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Clock.js) — Rust `Clock`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| start | `start` — partial, compare signature and semantics |
| stop | `stop` — partial, compare signature and semantics |
| getElapsedTime | `get_elapsed_time` — partial, compare signature and semantics |
| getDelta | `get_delta` — partial, compare signature and semantics |

## EventDispatcher

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/EventDispatcher.js) — Rust `EventDispatcher`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| addEventListener | `add_event_listener` — partial, compare signature and semantics |
| hasEventListener | `has_event_listener` — partial, compare signature and semantics |
| removeEventListener | `remove_event_listener` — partial, compare signature and semantics |
| dispatchEvent | `dispatch_event` — partial, compare signature and semantics |

## InstancedBufferAttribute

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedBufferAttribute.js) — Rust `InstancedBufferAttribute`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` / `to_three_json_record` — local typed records; caller UUID, no GPU upload |

## InstancedBufferGeometry

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedBufferGeometry.js) — Rust `InstancedBufferGeometry`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` / `to_three_json_record` — local typed records; caller UUID, no GPU upload |

## InstancedInterleavedBuffer

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedInterleavedBuffer.js) — Rust `InstancedInterleavedBuffer`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` / `to_three_json_record` — local typed records; caller UUID, no GPU upload |

## InterleavedBuffer

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InterleavedBuffer.js) — Rust `InterleavedBuffer`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| onUploadCallback | Later real-time renderer/platform contract; not executed in #182 |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| setUsage | `set_usage` — partial; explicit native ownership / signature differences |
| addUpdateRange | `add_update_range` — partial; explicit native ownership / signature differences |
| clearUpdateRanges | `clear_update_ranges` — partial; explicit native ownership / signature differences |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copyAt | `copy_at` — partial; explicit native ownership / signature differences |
| set | `set` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| onUpload | Later real-time renderer/platform contract; not executed in #182 |
| toJSON | `to_three_json` / `to_three_json_record` — local typed records; caller UUID, no GPU upload |

## InterleavedBufferAttribute

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InterleavedBufferAttribute.js) — Rust `InterleavedBufferAttribute`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | Rust constructors on corresponding owned type; inspect signature |
| get count | Rust field/typed method where available; property behavior pending review |
| get array | Rust field/typed method where available; property behavior pending review |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| applyMatrix4 | `apply_matrix4` — partial, compare signature and semantics |
| applyNormalMatrix | `apply_normal_matrix` — partial, compare signature and semantics |
| transformDirection | `transform_direction` — partial, compare signature and semantics |
| getComponent | `get_component` — partial, compare signature and semantics |
| setComponent | `set_component` — partial, compare signature and semantics |
| setX | `set_x` — partial, compare signature and semantics |
| setY | `set_y` — partial, compare signature and semantics |
| setZ | `set_z` — partial, compare signature and semantics |
| setW | `set_w` — partial, compare signature and semantics |
| getX | `get_x` — partial, compare signature and semantics |
| getY | `get_y` — partial, compare signature and semantics |
| getZ | `get_z` — partial, compare signature and semantics |
| getW | `get_w` — partial, compare signature and semantics |
| setXY | `set_xy` — partial; explicit native ownership / signature differences |
| setXYZ | `set_xyz` — partial; explicit native ownership / signature differences |
| setXYZW | `set_xyzw` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` / `to_three_json_record` — local typed records; caller UUID, no GPU upload |
| _denormalize | Internal JS mechanism; native equivalent or renderer adapter pending |
| _normalize | Internal JS mechanism; native equivalent or renderer adapter pending |

## Layers

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Layers.js) — Rust `Layers`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial, compare signature and semantics |
| enable | `enable` — partial, compare signature and semantics |
| enableAll | `enable_all` — partial, compare signature and semantics |
| toggle | `toggle` — partial, compare signature and semantics |
| disable | `disable` — partial, compare signature and semantics |
| disableAll | `disable_all` — partial, compare signature and semantics |
| test | `test` — partial, compare signature and semantics |
| isEnabled | `is_enabled` — partial, compare signature and semantics |

## Object3D

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Object3D.js) — Rust `Object3D`, `Scene`, `Node`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| onBeforeShadow | Later real-time renderer/platform contract; not executed in #182 |
| onAfterShadow | Later real-time renderer/platform contract; not executed in #182 |
| onBeforeRender | Later real-time renderer/platform contract; not executed in #182 |
| onAfterRender | Later real-time renderer/platform contract; not executed in #182 |
| applyMatrix4 | `apply_matrix4` — partial, compare signature and semantics |
| applyQuaternion | `apply_quaternion` — partial; explicit native ownership / signature differences |
| setRotationFromAxisAngle | `set_rotation_from_axis_angle` — partial, compare signature and semantics |
| setRotationFromEuler | `set_rotation_from_euler / set_rotation_from_ordered_euler` — partial; explicit native ownership / signature differences |
| setRotationFromMatrix | `set_rotation_from_matrix` — partial; explicit native ownership / signature differences |
| setRotationFromQuaternion | `set_rotation_from_quaternion` — partial, compare signature and semantics |
| rotateOnAxis | `rotate_on_axis` — partial, compare signature and semantics |
| rotateOnWorldAxis | `rotate_on_world_axis / Scene::rotate_on_world_axis_at` — partial; explicit native ownership / signature differences |
| rotateX | `rotate_x` — partial, compare signature and semantics |
| rotateY | `rotate_y` — partial, compare signature and semantics |
| rotateZ | `rotate_z` — partial, compare signature and semantics |
| translateOnAxis | `translate_on_axis` — partial, compare signature and semantics |
| translateX | `translate_x` — partial, compare signature and semantics |
| translateY | `translate_y` — partial, compare signature and semantics |
| translateZ | `translate_z` — partial, compare signature and semantics |
| localToWorld | `local_to_world` — partial, compare signature and semantics |
| worldToLocal | `world_to_local` — partial, compare signature and semantics |
| lookAt | `look_at` — partial, compare signature and semantics |
| add | `add` — partial, compare signature and semantics |
| remove | `detach` — partial, compare signature and semantics |
| removeFromParent | `Scene::detach / SceneArena::remove_subtree` — partial; explicit native ownership / signature differences |
| clear | `Group::clear / Scene::clear_children` — partial; explicit native ownership / signature differences |
| attach | `attach_preserving_world` — partial, compare signature and semantics |
| getObjectById | `SceneArena::get(NodeId)` — partial; explicit native ownership / signature differences |
| getObjectByName | `find_named_mut` — partial, compare signature and semantics |
| getObjectByProperty | `Scene::find_path_by` — partial; explicit native ownership / signature differences |
| getObjectsByProperty | `Scene::find_paths_by` — partial; explicit native ownership / signature differences |
| getWorldPosition | `world_position` — partial, compare signature and semantics |
| getWorldQuaternion | `world_quaternion` — partial, compare signature and semantics |
| getWorldScale | `world_scale` — partial, compare signature and semantics |
| getWorldDirection | `world_direction` — partial, compare signature and semantics |
| raycast | `Raycaster::intersect_object` — partial; explicit native ownership / signature differences |
| intersectsFrustum | `Scene::intersects_frustum_at` — partial; explicit native ownership / signature differences |
| traverse | `traverse` — partial, compare signature and semantics |
| traverseVisible | `traverse_visible` — partial, compare signature and semantics |
| traverseAncestors | `Scene::traverse_ancestors` — partial; explicit native ownership / signature differences |
| updateMatrix | `update_matrix` — partial, compare signature and semantics |
| updateMatrixWorld | `Scene::world_matrix_at (on demand)` — partial; explicit native ownership / signature differences |
| updateWorldMatrix | `Scene::world_matrix_at (on demand)` — partial; explicit native ownership / signature differences |
| toJSON | `export_three_json scene graph` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |
| static get DEFAULT_MATRIX_AUTO_UPDATE | Explicit native per-object matrix_auto_update / on-demand scene world matrices, no process-global mutable defaults |
| static set DEFAULT_MATRIX_AUTO_UPDATE | Explicit native per-object matrix_auto_update / on-demand scene world matrices, no process-global mutable defaults |
| static get DEFAULT_MATRIX_WORLD_AUTO_UPDATE | Explicit native per-object matrix_auto_update / on-demand scene world matrices, no process-global mutable defaults |
| static set DEFAULT_MATRIX_WORLD_AUTO_UPDATE | Explicit native per-object matrix_auto_update / on-demand scene world matrices, no process-global mutable defaults |

## Raycaster

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Raycaster.js) — Rust `Raycaster`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial, compare signature and semantics |
| setFromCamera | `set_from_camera` — partial, compare signature and semantics |
| setFromXRController | Later real-time renderer/platform contract; not executed in #182 |
| intersectObject | `intersect_scene` — partial, compare signature and semantics |
| intersectObjects | `intersect_scene` — partial, compare signature and semantics |

## Timer

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Timer.js) — Rust `Timer`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| connect | Host document visibility adapter; native Timer has explicit set_visible / reset |
| disconnect | Host document visibility adapter; native Timer has explicit set_visible / reset |
| getDelta | `get_delta` — partial, compare signature and semantics |
| getElapsed | `get_elapsed` — partial, compare signature and semantics |
| getTimescale | `get_timescale` — partial, compare signature and semantics |
| setTimescale | `set_timescale` — partial, compare signature and semantics |
| reset | `reset` — partial, compare signature and semantics |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |
| update | `update` — partial, compare signature and semantics |

## Uniform

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Uniform.js) — Rust `Uniform`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |

## UniformsGroup

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/UniformsGroup.js) — Rust `UniformsGroup`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| add | `add` — partial, compare signature and semantics |
| remove | `remove` — partial, compare signature and semantics |
| setName | `set_name` — partial; explicit native ownership / signature differences |
| setUsage | `set_usage` — partial; explicit native ownership / signature differences |
| dispose | `clear + Rust Drop` — partial; explicit native ownership / signature differences |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |

## Curve

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Curve.js) — Rust `Curve`, `Curve3Ext`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | Rust constructors on corresponding owned type; inspect signature |
| getPoint | `get_point` — partial, compare signature and semantics |
| getPointAt | `get_point_at` — partial, compare signature and semantics |
| getPoints | `get_points` — partial, compare signature and semantics |
| getSpacedPoints | `get_spaced_points` — partial, compare signature and semantics |
| getLength | `get_length` — partial, compare signature and semantics |
| getLengths | `arc_lengths` — partial, compare signature and semantics |
| updateArcLengths | `Curve::arc_length_table` / `ArcLengthTable::new` — explicit borrowed cache instead of implicit JS mutation |
| getUtoTmapping | `get_u_to_t_mapping` — partial, compare signature and semantics |
| getTangent | `get_tangent` — partial, compare signature and semantics |
| getTangentAt | `get_tangent_at` — partial, compare signature and semantics |
| computeFrenetFrames | `compute_frenet_frames` — partial, compare signature and semantics |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `CurveRecord3` / `CurvePathRecord3` known 3D types; Path/Shape known 2D. Generic user trait objects lack schema |
| fromJSON | `CurveRecord3` / `CurvePathRecord3` known 3D types; custom/nested path records unsupported |

## CurvePath

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/CurvePath.js) — Rust `CurvePath`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| add | `add` — partial, compare signature and semantics |
| closePath | `close_path` — partial, compare signature and semantics |
| getPoint | `Curve::get_point` — native sampling/borrowed table, semantics partial |
| getLength | `Curve::get_length` — native sampling/borrowed table, semantics partial |
| updateArcLengths | `ArcLengthTable::new` — native sampling/borrowed table, semantics partial |
| getCurveLengths | `curve_lengths` — partial, compare signature and semantics |
| getSpacedPoints | `Curve::get_spaced_points` — native sampling/borrowed table, semantics partial |
| getPoints | `Curve::get_points` — native sampling/borrowed table, semantics partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `CurveRecord3` / `CurvePathRecord3` known 3D types; Path/Shape known 2D. Generic user trait objects lack schema |
| fromJSON | `CurveRecord3` / `CurvePathRecord3` known 3D types; custom/nested path records unsupported |

## Path

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Path.js) — Rust `Path`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| setFromPoints | `set_from_points` / `from_points` — bounded replacement |
| moveTo | `move_to` — partial, compare signature and semantics |
| lineTo | `line_to` — partial, compare signature and semantics |
| quadraticCurveTo | `quadratic_curve_to` — partial, compare signature and semantics |
| bezierCurveTo | `bezier_curve_to` — partial, compare signature and semantics |
| splineThru | `spline_thru` — partial, compare signature and semantics |
| arc | `arc` — partial, compare signature and semantics |
| absarc | `absarc` — partial, compare signature and semantics |
| ellipse | `ellipse` — partial, compare signature and semantics |
| absellipse | `absellipse` — partial, compare signature and semantics |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` — supported r188 static 2D curve record subset |
| fromJSON | `from_three_json` — bounded known 2D curves; caller UUID for Shape |

## Shape

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Shape.js) — Rust `Shape`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| getPointsHoles | `get_points_holes` — bounded sample lists |
| extractPoints | `extract_points` — typed ShapePoints |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` — supported r188 static 2D curve record subset |
| fromJSON | `from_three_json` — bounded known 2D curves; caller UUID for Shape |

## ShapePath

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/ShapePath.js) — Rust `ShapePath`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| moveTo | `move_to` — partial, compare signature and semantics |
| lineTo | `line_to` — partial, compare signature and semantics |
| quadraticCurveTo | `quadratic_curve_to` — partial, compare signature and semantics |
| bezierCurveTo | `bezier_curve_to` — partial, compare signature and semantics |
| splineThru | `spline_thru` — delegates to current native Path |
| toShapes | `to_shapes` — partial, compare signature and semantics |

## Material

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/Material.js) — Rust `Material`, `MeshStandardMaterial`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| get alphaTest | Rust field/typed method where available; property behavior pending review |
| set alphaTest | Rust field/typed method where available; property behavior pending review |
| onBeforeRender | Later real-time renderer/platform contract; not executed in #182 |
| onBeforeCompile | Later real-time renderer/platform contract; not executed in #182 |
| customProgramCacheKey | Later real-time renderer/platform contract; not executed in #182 |
| setValues | `set_values` with `MaterialPatch` — native typed partial updates; no arbitrary JavaScript property assignment |
| toJSON | `MeshStandardMaterial::to_three_json_record` — partial; explicit native ownership / signature differences |
| fromJSON | `MaterialLoader::parse_with_textures` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |

## MeshPhysicalMaterial

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshPhysicalMaterial.js) — Rust `MeshPhysicalMaterial`, `PhysicalParameters`, `MeshStandardMaterial`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | Rust constructors on corresponding owned type; inspect signature |
| get anisotropy | Rust field/typed method where available; property behavior pending review |
| set anisotropy | Rust field/typed method where available; property behavior pending review |
| get clearcoat | Rust field/typed method where available; property behavior pending review |
| set clearcoat | Rust field/typed method where available; property behavior pending review |
| get diffuseRoughness | Rust field/typed method where available; property behavior pending review |
| set diffuseRoughness | Rust field/typed method where available; property behavior pending review |
| get iridescence | Rust field/typed method where available; property behavior pending review |
| set iridescence | Rust field/typed method where available; property behavior pending review |
| get dispersion | Rust field/typed method where available; property behavior pending review |
| set dispersion | Rust field/typed method where available; property behavior pending review |
| get reflectivity | Rust field/typed method where available; property behavior pending review |
| set reflectivity | Rust field/typed method where available; property behavior pending review |
| get retroreflectivity | Rust field/typed method where available; property behavior pending review |
| set retroreflectivity | Rust field/typed method where available; property behavior pending review |
| get sheen | Rust field/typed method where available; property behavior pending review |
| set sheen | Rust field/typed method where available; property behavior pending review |
| get transmission | Rust field/typed method where available; property behavior pending review |
| set transmission | Rust field/typed method where available; property behavior pending review |
| get iridescenceThicknessRange | Rust field/typed method where available; property behavior pending review |
| set iridescenceThicknessRange | Rust field/typed method where available; property behavior pending review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |

## MeshStandardMaterial

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshStandardMaterial.js) — Rust `MeshStandardMaterial`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | Rust constructors on corresponding owned type; inspect signature |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |

## BatchedMesh

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/BatchedMesh.js) — Rust `BatchedMesh`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| push | Internal MultiDrawRenderList helper in upstream file, not public BatchedMesh API; GPU stage |
| reset | Internal MultiDrawRenderList reset, not a public BatchedMesh method; GPU stage |
| get maxInstanceCount | Rust field/typed method where available; property behavior pending review |
| get instanceCount | Rust field/typed method where available; property behavior pending review |
| get unusedVertexCount | Rust field/typed method where available; property behavior pending review |
| get unusedIndexCount | Rust field/typed method where available; property behavior pending review |
| _getIndirectTexture | Internal JS mechanism; native equivalent or renderer adapter pending |
| _createIndirectTexture | Internal JS mechanism; native equivalent or renderer adapter pending |
| _initMatricesTexture | Internal JS mechanism; native equivalent or renderer adapter pending |
| _initColorsTexture | Internal JS mechanism; native equivalent or renderer adapter pending |
| _initializeGeometry | Internal JS mechanism; native equivalent or renderer adapter pending |
| _validateGeometry | Internal JS mechanism; native equivalent or renderer adapter pending |
| validateInstanceId | `validate_instance_id` — partial; explicit native ownership / signature differences |
| validateGeometryId | `validate_geometry_id` — partial; explicit native ownership / signature differences |
| setCustomSort | Later real-time renderer/platform contract; not executed in #182 |
| computeBoundingBox | `compute_bounding_box` — partial; explicit native ownership / signature differences |
| computeBoundingSphere | `compute_bounding_sphere` — partial; explicit native ownership / signature differences |
| addInstance | `add_instance` — partial, compare signature and semantics |
| addGeometry | `add_geometry` — partial, compare signature and semantics |
| setGeometryAt | `set_geometry_at` — partial; explicit native ownership / signature differences |
| deleteGeometry | `delete_geometry` — partial, compare signature and semantics |
| deleteInstance | `delete_instance` — partial, compare signature and semantics |
| optimize | `optimize` (trims empty native slot tails; no GPU packing) — partial; explicit native ownership / signature differences |
| getBoundingBoxAt | `get_bounding_box_at` — partial; explicit native ownership / signature differences |
| getBoundingSphereAt | `get_bounding_sphere_at` — partial; explicit native ownership / signature differences |
| setMatrixAt | `set_matrix_at` — partial, compare signature and semantics |
| getMatrixAt | `get_matrix_at` — partial; explicit native ownership / signature differences |
| setColorAt | `set_color_at` — partial; explicit native ownership / signature differences |
| getColorAt | `get_color_at` — partial; explicit native ownership / signature differences |
| setVisibleAt | `set_visible_at` — partial, compare signature and semantics |
| getVisibleAt | `get_visible_at` — partial; explicit native ownership / signature differences |
| setGeometryIdAt | `set_geometry_id_at` — partial, compare signature and semantics |
| getGeometryIdAt | `get_geometry_id_at` — partial; explicit native ownership / signature differences |
| getGeometryRangeAt | Later real-time renderer/platform contract; not executed in #182 |
| setInstanceCount | `set_instance_count` — partial; explicit native ownership / signature differences |
| setGeometrySize | `set_geometry_size` — partial; explicit native ownership / signature differences |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |
| _disposeIndirectTextures | Internal JS mechanism; native equivalent or renderer adapter pending |
| _updateDrawParameters | Internal JS mechanism; native equivalent or renderer adapter pending |
| onBeforeRender | Later real-time renderer/platform contract; not executed in #182 |
| onBeforeShadow | Later real-time renderer/platform contract; not executed in #182 |

## ClippingGroup

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/ClippingGroup.js) — Rust `ClippingGroup`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |

## Group

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Group.js) — Rust `Group`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |

## InstancedMesh

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/InstancedMesh.js) — Rust `InstancedMesh`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| computeBoundingBox | `compute_bounding_box` — partial, native checked API |
| computeBoundingSphere | `compute_bounding_sphere` — partial; explicit native ownership / signature differences |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| getColorAt | `get_color_at` — partial, native checked API |
| getMatrixAt | `instance_mut` — partial, compare signature and semantics |
| getMorphAt | `TypedInstancedMesh::get_morph_at` — independent typed static instance authoring, CPU expansion explicit |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| setColorAt | `set_color_at` — partial, native checked API |
| setMatrixAt | `set_matrix_at` — partial, native checked API |
| setMorphAt | `TypedInstancedMesh::set_morph_at` — independent typed static instance authoring, CPU expansion explicit |
| updateMorphTargets | `TypedInstancedMesh::update_morph_targets` — independent typed static instance authoring, CPU expansion explicit |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |

## LOD

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LOD.js) — Rust `Lod`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| addLevel | `add_level` — partial, compare signature and semantics |
| removeLevel | `remove_level` — partial; explicit native ownership / signature differences |
| getCurrentLevel | `get_current_level` — partial; explicit native ownership / signature differences |
| getTransitionProgress | `get_transition_progress / selected_pair` — CPU authoring weights; real-time blend pending; studio rejects transition mode |
| getObjectForDistance | `get_object_for_distance` — partial, compare signature and semantics |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| update | `update` — partial, compare signature and semantics |
| toJSON | `Lod::to_three_json / ObjectLoader::parse` — UUID-linked owned child level records; runtime progress not serialized |

## Line

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Line.js) — Rust `Line`, `LineObject`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| computeLineDistances | `compute_line_distances` — partial, compare signature and semantics |
| intersectsFrustum | `Scene::intersects_frustum_at` — partial; explicit native ownership / signature differences |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| updateMorphTargets | `TypedLine::update_morph_targets` — typed static authoring; explicit baked legacy view, animation/render later |

## LineLoop

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LineLoop.js) — Rust `LineLoop`, `LineObject`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |

## LineSegments

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LineSegments.js) — Rust `LineSegments`, `LineObject`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| computeLineDistances | `compute_line_distances` — partial, compare signature and semantics |

## Mesh

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Mesh.js) — Rust `Mesh`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| updateMorphTargets | `BufferGeometryData::morph_target_count / TypedMesh static weights/names` — partial, native checked API |
| getVertexPosition | `Mesh::get_vertex_position` / `TypedMesh::get_vertex_position` — static morphs on typed geometry; skinning later |
| getVertexAttribute | `get_vertex_attribute` — raw local attribute and typed static influences |
| intersectsFrustum | `Scene::intersects_frustum_at` — partial; explicit native ownership / signature differences |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| _computeIntersections | Internal JS mechanism; native equivalent or renderer adapter pending |

## Points

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Points.js) — Rust `Points`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| intersectsFrustum | `Scene::intersects_frustum_at` — partial; explicit native ownership / signature differences |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| updateMorphTargets | `TypedPoints::update_morph_targets` — typed static authoring; explicit baked legacy view, animation/render later |

## Sprite

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Sprite.js) — Rust `Sprite`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| intersectsFrustum | `Scene::intersects_frustum_at` — partial; explicit native ownership / signature differences |
| raycast | `Raycaster scene query` — partial; explicit native ownership / signature differences |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `export_three_json` — partial; explicit native ownership / signature differences |

## Fog

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/Fog.js) — Rust `Fog`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` — native caller name |

## FogExp2

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/FogExp2.js) — Rust `FogExp2`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` — native caller name |

## Scene

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/Scene.js) — Rust `Scene`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | `to_three_json` — partial; explicit native ownership / signature differences |

## CubeDepthTexture

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/textures/CubeDepthTexture.js) — Rust `CubeDepthTexture`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| get images | Rust field/typed method where available; property behavior pending review |
| set images | Rust field/typed method where available; property behavior pending review |

## Texture

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/textures/Texture.js) — Rust `Texture`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| get width | Rust field/typed method where available; property behavior pending review |
| get height | Rust field/typed method where available; property behavior pending review |
| get depth | Rust field/typed method where available; property behavior pending review |
| get image | Rust field/typed method where available; property behavior pending review |
| set image | Rust field/typed method where available; property behavior pending review |
| updateMatrix | `update_matrix` — partial, compare signature and semantics |
| addUpdateRange | `add_update_range` — partial; explicit native ownership / signature differences |
| clearUpdateRanges | `clear_update_ranges` — partial; explicit native ownership / signature differences |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| setValues | `set_values` with `TexturePatch` — native typed partial updates; no arbitrary JavaScript property assignment |
| toJSON | `to_three_json` / `from_three_json` — bounded native raw image/cube records; no external resource resolving |
| dispose | Native ownership/Drop, GPU resource disposal later renderer stage |
| transformUv | `transform_uv` — partial, compare signature and semantics |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| set needsPMREMUpdate | Rust field/typed method where available; property behavior pending review |

## TextureSource

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/textures/TextureSource.js) — Rust `Source`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| getSize | `Source::get_size` — checked native base dimensions |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| toJSON | `to_three_json` / `from_three_json` — bounded native raw image/cube records; no external resource resolving |

