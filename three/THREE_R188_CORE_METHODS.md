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
| updateMatrixWorld | Pending exact equivalent or additional source review |
| updateWorldMatrix | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |

## CubeCamera

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/CubeCamera.js) — Rust `CubeCamera`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| updateCoordinateSystem | Pending exact equivalent or additional source review |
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
| toJSON | Pending exact equivalent or additional source review |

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
| toJSON | Pending exact equivalent or additional source review |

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
| onUploadCallback | Pending exact equivalent or additional source review |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| setUsage | Pending exact equivalent or additional source review |
| addUpdateRange | Pending exact equivalent or additional source review |
| clearUpdateRanges | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copyAt | `copy_at` — partial, compare signature and semantics |
| copyArray | Pending exact equivalent or additional source review |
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
| setXY | Pending exact equivalent or additional source review |
| setXYZ | Pending exact equivalent or additional source review |
| setXYZW | Pending exact equivalent or additional source review |
| onUpload | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |
| dispose | Pending exact equivalent or additional source review |
| _denormalize | Internal JS mechanism; native equivalent or renderer adapter pending |
| _normalize | Internal JS mechanism; native equivalent or renderer adapter pending |

## BufferGeometry

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/BufferGeometry.js) — Rust `BufferGeometry`, `BufferGeometryData`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| getIndex | Pending exact equivalent or additional source review |
| setIndex | `set_index` — partial, compare signature and semantics |
| setIndirect | Pending exact equivalent or additional source review |
| getIndirect | Pending exact equivalent or additional source review |
| getAttribute | `get_attribute` — partial, compare signature and semantics |
| setAttribute | `set_attribute` — partial, compare signature and semantics |
| deleteAttribute | `delete_attribute` — partial, compare signature and semantics |
| hasAttribute | `has_attribute` — partial, compare signature and semantics |
| addGroup | `add_group` — partial, compare signature and semantics |
| clearGroups | `clear_groups` — partial, compare signature and semantics |
| setDrawRange | `set_draw_range` — partial, compare signature and semantics |
| applyMatrix4 | `apply_matrix4` — partial, compare signature and semantics |
| applyQuaternion | Pending exact equivalent or additional source review |
| rotateX | `rotate_x` — partial, compare signature and semantics |
| rotateY | `rotate_y` — partial, compare signature and semantics |
| rotateZ | `rotate_z` — partial, compare signature and semantics |
| translate | `translate` — partial, compare signature and semantics |
| scale | `scale` — partial, compare signature and semantics |
| lookAt | Pending exact equivalent or additional source review |
| center | `center` — partial, compare signature and semantics |
| setFromPoints | Pending exact equivalent or additional source review |
| computeBoundingBox | `compute_bounding_box` — partial, compare signature and semantics |
| computeBoundingSphere | `compute_bounding_sphere` — partial, compare signature and semantics |
| computeTangents | `compute_tangents` — partial, compare signature and semantics |
| computeVertexNormals | `compute_vertex_normals` — partial, compare signature and semantics |
| normalizeNormals | `normalize_normals` — partial, compare signature and semantics |
| toNonIndexed | `to_non_indexed` — partial, compare signature and semantics |
| toJSON | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Pending exact equivalent or additional source review |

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
| toJSON | Pending exact equivalent or additional source review |

## InstancedBufferGeometry

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedBufferGeometry.js) — Rust `InstancedBufferGeometry`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |

## InstancedInterleavedBuffer

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedInterleavedBuffer.js) — Rust `InstancedInterleavedBuffer`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |

## InterleavedBuffer

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InterleavedBuffer.js) — Rust `InterleavedBuffer`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| onUploadCallback | Pending exact equivalent or additional source review |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| setUsage | Pending exact equivalent or additional source review |
| addUpdateRange | Pending exact equivalent or additional source review |
| clearUpdateRanges | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copyAt | Pending exact equivalent or additional source review |
| set | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| onUpload | Pending exact equivalent or additional source review |
| toJSON | Pending exact equivalent or additional source review |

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
| setXY | Pending exact equivalent or additional source review |
| setXYZ | Pending exact equivalent or additional source review |
| setXYZW | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |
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
| onBeforeShadow | Pending exact equivalent or additional source review |
| onAfterShadow | Pending exact equivalent or additional source review |
| onBeforeRender | Pending exact equivalent or additional source review |
| onAfterRender | Pending exact equivalent or additional source review |
| applyMatrix4 | `apply_matrix4` — partial, compare signature and semantics |
| applyQuaternion | Pending exact equivalent or additional source review |
| setRotationFromAxisAngle | `set_rotation_from_axis_angle` — partial, compare signature and semantics |
| setRotationFromEuler | Pending exact equivalent or additional source review |
| setRotationFromMatrix | Pending exact equivalent or additional source review |
| setRotationFromQuaternion | `set_rotation_from_quaternion` — partial, compare signature and semantics |
| rotateOnAxis | `rotate_on_axis` — partial, compare signature and semantics |
| rotateOnWorldAxis | Pending exact equivalent or additional source review |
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
| removeFromParent | Pending exact equivalent or additional source review |
| clear | Pending exact equivalent or additional source review |
| attach | `attach_preserving_world` — partial, compare signature and semantics |
| getObjectById | Pending exact equivalent or additional source review |
| getObjectByName | `find_named_mut` — partial, compare signature and semantics |
| getObjectByProperty | Pending exact equivalent or additional source review |
| getObjectsByProperty | Pending exact equivalent or additional source review |
| getWorldPosition | `world_position` — partial, compare signature and semantics |
| getWorldQuaternion | `world_quaternion` — partial, compare signature and semantics |
| getWorldScale | `world_scale` — partial, compare signature and semantics |
| getWorldDirection | `world_direction` — partial, compare signature and semantics |
| raycast | Pending exact equivalent or additional source review |
| intersectsFrustum | Pending exact equivalent or additional source review |
| traverse | `traverse` — partial, compare signature and semantics |
| traverseVisible | `traverse_visible` — partial, compare signature and semantics |
| traverseAncestors | Pending exact equivalent or additional source review |
| updateMatrix | `update_matrix` — partial, compare signature and semantics |
| updateMatrixWorld | Pending exact equivalent or additional source review |
| updateWorldMatrix | Pending exact equivalent or additional source review |
| toJSON | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Pending exact equivalent or additional source review |
| static get DEFAULT_MATRIX_AUTO_UPDATE | Pending exact equivalent or additional source review |
| static set DEFAULT_MATRIX_AUTO_UPDATE | Pending exact equivalent or additional source review |
| static get DEFAULT_MATRIX_WORLD_AUTO_UPDATE | Pending exact equivalent or additional source review |
| static set DEFAULT_MATRIX_WORLD_AUTO_UPDATE | Pending exact equivalent or additional source review |

## Raycaster

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Raycaster.js) — Rust `Raycaster`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial, compare signature and semantics |
| setFromCamera | `set_from_camera` — partial, compare signature and semantics |
| setFromXRController | Pending exact equivalent or additional source review |
| intersectObject | `intersect_scene` — partial, compare signature and semantics |
| intersectObjects | `intersect_scene` — partial, compare signature and semantics |

## Timer

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Timer.js) — Rust `Timer`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| connect | Pending exact equivalent or additional source review |
| disconnect | Pending exact equivalent or additional source review |
| getDelta | `get_delta` — partial, compare signature and semantics |
| getElapsed | `get_elapsed` — partial, compare signature and semantics |
| getTimescale | `get_timescale` — partial, compare signature and semantics |
| setTimescale | `set_timescale` — partial, compare signature and semantics |
| reset | `reset` — partial, compare signature and semantics |
| dispose | Pending exact equivalent or additional source review |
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
| setName | Pending exact equivalent or additional source review |
| setUsage | Pending exact equivalent or additional source review |
| dispose | Pending exact equivalent or additional source review |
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
| updateArcLengths | Pending exact equivalent or additional source review |
| getUtoTmapping | `get_u_to_t_mapping` — partial, compare signature and semantics |
| getTangent | `get_tangent` — partial, compare signature and semantics |
| getTangentAt | `get_tangent_at` — partial, compare signature and semantics |
| computeFrenetFrames | `compute_frenet_frames` — partial, compare signature and semantics |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |
| fromJSON | Pending exact equivalent or additional source review |

## CurvePath

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/CurvePath.js) — Rust `CurvePath`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| add | `add` — partial, compare signature and semantics |
| closePath | `close_path` — partial, compare signature and semantics |
| getPoint | Pending exact equivalent or additional source review |
| getLength | Pending exact equivalent or additional source review |
| updateArcLengths | Pending exact equivalent or additional source review |
| getCurveLengths | `curve_lengths` — partial, compare signature and semantics |
| getSpacedPoints | Pending exact equivalent or additional source review |
| getPoints | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |
| fromJSON | Pending exact equivalent or additional source review |

## Path

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Path.js) — Rust `Path`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| setFromPoints | Pending exact equivalent or additional source review |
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
| toJSON | Pending exact equivalent or additional source review |
| fromJSON | Pending exact equivalent or additional source review |

## Shape

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Shape.js) — Rust `Shape`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| getPointsHoles | Pending exact equivalent or additional source review |
| extractPoints | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |
| fromJSON | Pending exact equivalent or additional source review |

## ShapePath

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/ShapePath.js) — Rust `ShapePath`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| moveTo | `move_to` — partial, compare signature and semantics |
| lineTo | `line_to` — partial, compare signature and semantics |
| quadraticCurveTo | `quadratic_curve_to` — partial, compare signature and semantics |
| bezierCurveTo | `bezier_curve_to` — partial, compare signature and semantics |
| splineThru | Pending exact equivalent or additional source review |
| toShapes | `to_shapes` — partial, compare signature and semantics |

## Material

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/Material.js) — Rust `Material`, `MeshStandardMaterial`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| get alphaTest | Rust field/typed method where available; property behavior pending review |
| set alphaTest | Rust field/typed method where available; property behavior pending review |
| onBeforeRender | Pending exact equivalent or additional source review |
| onBeforeCompile | Pending exact equivalent or additional source review |
| customProgramCacheKey | Pending exact equivalent or additional source review |
| setValues | Pending exact equivalent or additional source review |
| toJSON | Pending exact equivalent or additional source review |
| fromJSON | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Pending exact equivalent or additional source review |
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
| push | Pending exact equivalent or additional source review |
| reset | Pending exact equivalent or additional source review |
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
| validateInstanceId | Pending exact equivalent or additional source review |
| validateGeometryId | Pending exact equivalent or additional source review |
| setCustomSort | Pending exact equivalent or additional source review |
| computeBoundingBox | Pending exact equivalent or additional source review |
| computeBoundingSphere | Pending exact equivalent or additional source review |
| addInstance | `add_instance` — partial, compare signature and semantics |
| addGeometry | `add_geometry` — partial, compare signature and semantics |
| setGeometryAt | Pending exact equivalent or additional source review |
| deleteGeometry | `delete_geometry` — partial, compare signature and semantics |
| deleteInstance | `delete_instance` — partial, compare signature and semantics |
| optimize | Pending exact equivalent or additional source review |
| getBoundingBoxAt | Pending exact equivalent or additional source review |
| getBoundingSphereAt | Pending exact equivalent or additional source review |
| setMatrixAt | `set_matrix_at` — partial, compare signature and semantics |
| getMatrixAt | Pending exact equivalent or additional source review |
| setColorAt | Pending exact equivalent or additional source review |
| getColorAt | Pending exact equivalent or additional source review |
| setVisibleAt | `set_visible_at` — partial, compare signature and semantics |
| getVisibleAt | Pending exact equivalent or additional source review |
| setGeometryIdAt | `set_geometry_id_at` — partial, compare signature and semantics |
| getGeometryIdAt | Pending exact equivalent or additional source review |
| getGeometryRangeAt | Pending exact equivalent or additional source review |
| setInstanceCount | Pending exact equivalent or additional source review |
| setGeometrySize | Pending exact equivalent or additional source review |
| raycast | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| dispose | Pending exact equivalent or additional source review |
| _disposeIndirectTextures | Internal JS mechanism; native equivalent or renderer adapter pending |
| _updateDrawParameters | Internal JS mechanism; native equivalent or renderer adapter pending |
| onBeforeRender | Pending exact equivalent or additional source review |
| onBeforeShadow | Pending exact equivalent or additional source review |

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
| computeBoundingSphere | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| getColorAt | `get_color_at` — partial, native checked API |
| getMatrixAt | `instance_mut` — partial, compare signature and semantics |
| getMorphAt | Pending exact equivalent or additional source review |
| raycast | Pending exact equivalent or additional source review |
| setColorAt | `set_color_at` — partial, native checked API |
| setMatrixAt | `set_matrix_at` — partial, native checked API |
| setMorphAt | Pending exact equivalent or additional source review |
| updateMorphTargets | Pending exact equivalent or additional source review |
| dispose | Pending exact equivalent or additional source review |

## LOD

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LOD.js) — Rust `Lod`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| addLevel | `add_level` — partial, compare signature and semantics |
| removeLevel | Pending exact equivalent or additional source review |
| getCurrentLevel | Pending exact equivalent or additional source review |
| getTransitionProgress | Pending exact equivalent or additional source review |
| getObjectForDistance | `get_object_for_distance` — partial, compare signature and semantics |
| raycast | Pending exact equivalent or additional source review |
| update | `update` — partial, compare signature and semantics |
| toJSON | Pending exact equivalent or additional source review |

## Line

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Line.js) — Rust `Line`, `LineObject`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| computeLineDistances | `compute_line_distances` — partial, compare signature and semantics |
| intersectsFrustum | Pending exact equivalent or additional source review |
| raycast | Pending exact equivalent or additional source review |
| updateMorphTargets | Pending exact equivalent or additional source review |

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
| getVertexPosition | Pending exact equivalent or additional source review |
| getVertexAttribute | Pending exact equivalent or additional source review |
| intersectsFrustum | Pending exact equivalent or additional source review |
| raycast | Pending exact equivalent or additional source review |
| _computeIntersections | Internal JS mechanism; native equivalent or renderer adapter pending |

## Points

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Points.js) — Rust `Points`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| intersectsFrustum | Pending exact equivalent or additional source review |
| raycast | Pending exact equivalent or additional source review |
| updateMorphTargets | Pending exact equivalent or additional source review |

## Sprite

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Sprite.js) — Rust `Sprite`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| intersectsFrustum | Pending exact equivalent or additional source review |
| raycast | Pending exact equivalent or additional source review |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |

## Fog

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/Fog.js) — Rust `Fog`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |

## FogExp2

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/FogExp2.js) — Rust `FogExp2`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |

## Scene

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/Scene.js) — Rust `Scene`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| toJSON | Pending exact equivalent or additional source review |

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
| addUpdateRange | Pending exact equivalent or additional source review |
| clearUpdateRanges | Pending exact equivalent or additional source review |
| clone | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| copy | Rust Clone/Copy/PartialEq where type supports owned cloning; method parity partial |
| setValues | Pending exact equivalent or additional source review |
| toJSON | Pending exact equivalent or additional source review |
| dispose | Pending exact equivalent or additional source review |
| transformUv | `transform_uv` — partial, compare signature and semantics |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| set needsPMREMUpdate | Rust field/typed method where available; property behavior pending review |

## TextureSource

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/textures/TextureSource.js) — Rust `Source`.

| JS direct method | Rust state / follow-up |
| --- | --- |
| constructor | `new` — partial |
| getSize | Pending exact equivalent or additional source review |
| set needsUpdate | Rust field/typed method where available; property behavior pending review |
| toJSON | Pending exact equivalent or additional source review |

