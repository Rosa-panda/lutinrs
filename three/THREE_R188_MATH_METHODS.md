# r188 individual math method ledger

Pin ef8cc6431ec0caea30aa9326dcf5d55d83f77391. Public JS class methods identified from the pinned source, compared with Rust method names and explicit Rust traits. “Partial” does not assert equivalent signatures, numerical behavior or tests. Source-only; local compile/testing and exact parity evaluation remain outstanding.

## Vector2

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Vector2.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setScalar | `set_scalar` — partial |
| setX | `set_x` — partial |
| setY | `set_y` — partial |
| setComponent | `set_component` — partial |
| getComponent | `get_component` — partial |
| clone | Rust Clone/Copy/PartialEq traits |
| copy | Rust Clone/Copy/PartialEq traits |
| add | `add_mut` — partial |
| addScalar | `add_scalar` — partial |
| addVectors | `add_vectors` — partial |
| addScaledVector | `add_scaled_vector` — partial |
| sub | `sub_mut` — partial |
| subScalar | `sub_scalar` — partial |
| subVectors | `sub_vectors` — partial |
| multiply | `multiply` — partial |
| multiplyScalar | `multiply_scalar` — partial |
| divide | `divide` — partial |
| divideScalar | `divide_scalar` — partial |
| applyMatrix3 | `apply_matrix3` — partial |
| min | `min` — partial |
| max | `max` — partial |
| clamp | `clamp` — partial |
| clampScalar | `clamp_scalar` — partial |
| clampLength | `clamp_length` — partial |
| floor | `floor` — partial |
| ceil | `ceil` — partial |
| round | `round` — partial |
| roundToZero | `round_to_zero` — partial |
| negate | `negate` — partial |
| dot | `dot` — partial |
| cross | `cross` — partial |
| lengthSq | `length_sq` — partial |
| length | `length` — partial |
| manhattanLength | `manhattan_length` — partial |
| normalize | `normalize` — partial |
| angle | `angle` — partial |
| angleTo | `angle_to` — partial |
| distanceTo | `distance_to` — partial |
| distanceToSquared | `distance_to_squared` — partial |
| manhattanDistanceTo | `manhattan_distance_to` — partial |
| setLength | `set_length` — partial |
| lerp | `lerp` — partial |
| lerpVectors | `lerp_vectors` — partial |
| equals | Rust Clone/Copy/PartialEq traits |
| fromArray | `from_array` — partial |
| toArray | `to_array` — partial |
| fromBufferAttribute | `from_buffer_attribute` — partial; native checked API |
| rotateAround | `rotate_around` — partial |
| random | `random` — partial |

## Vector3

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Vector3.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setScalar | `set_scalar` — partial |
| setX | `set_x` — partial |
| setY | `set_y` — partial |
| setZ | `set_z` — partial |
| setComponent | `set_component` — partial |
| getComponent | `get_component` — partial |
| clone | Rust Clone/Copy/PartialEq traits |
| copy | Rust Clone/Copy/PartialEq traits |
| add | `add_mut` — partial |
| addScalar | `add_scalar` — partial |
| addVectors | `add_vectors` — partial |
| addScaledVector | `add_scaled_vector` — partial |
| sub | `sub_mut` — partial |
| subScalar | `sub_scalar` — partial |
| subVectors | `sub_vectors` — partial |
| multiply | `multiply` — partial |
| multiplyScalar | `multiply_scalar` — partial |
| multiplyVectors | `multiply_vectors` — partial |
| applyEuler | `apply_euler` — partial |
| applyAxisAngle | `apply_axis_angle` — partial |
| applyMatrix3 | `apply_matrix3` — partial |
| applyNormalMatrix | `apply_normal_matrix` — partial |
| applyMatrix4 | `apply_matrix4` — partial |
| applyQuaternion | `apply_quaternion` — partial |
| project | `project` — partial |
| unproject | `unproject` — partial |
| transformDirection | `transform_direction` — partial |
| divide | `divide` — partial |
| divideScalar | `divide_scalar` — partial |
| min | `min` — partial |
| max | `max` — partial |
| clamp | `clamp` — partial |
| clampScalar | `clamp_scalar` — partial |
| clampLength | `clamp_length` — partial |
| floor | `floor` — partial |
| ceil | `ceil` — partial |
| round | `round` — partial |
| roundToZero | `round_to_zero` — partial |
| negate | `negate` — partial |
| dot | `dot` — partial |
| lengthSq | `length_sq` — partial |
| length | `length` — partial |
| manhattanLength | `manhattan_length` — partial |
| normalize | `normalize` — partial |
| setLength | `set_length` — partial |
| lerp | `lerp` — partial |
| lerpVectors | `lerp_vectors` — partial |
| cross | `cross` — partial |
| crossVectors | `cross_vectors` — partial |
| projectOnVector | `project_on_vector` — partial |
| projectOnPlane | `project_on_plane` — partial |
| reflect | `reflect` — partial |
| angleTo | `angle_to` — partial |
| distanceTo | `distance_to` — partial |
| distanceToSquared | `distance_to_squared` — partial |
| manhattanDistanceTo | `manhattan_distance_to` — partial |
| setFromSpherical | `set_from_spherical` — partial |
| setFromSphericalCoords | `set_from_spherical_coords` — partial |
| setFromCylindrical | `set_from_cylindrical` — partial |
| setFromCylindricalCoords | `set_from_cylindrical_coords` — partial |
| setFromMatrixPosition | `set_from_matrix_position` — partial |
| setFromMatrixScale | `set_from_matrix_scale` — partial |
| setFromMatrixColumn | `set_from_matrix_column` — partial |
| setFromMatrix3Column | `set_from_matrix3_column` — partial |
| setFromEuler | `set_from_euler` — partial; native checked API |
| setFromColor | `set_from_color` — partial; native checked API |
| equals | Rust Clone/Copy/PartialEq traits |
| fromArray | `from_array` — partial |
| toArray | `to_array` — partial |
| fromBufferAttribute | `from_buffer_attribute` — partial; native checked API |
| random | `random` — partial |
| randomDirection | `random_direction` — partial |

## Vector4

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Vector4.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setScalar | `set_scalar` — partial |
| setX | `set_x` — partial |
| setY | `set_y` — partial |
| setZ | `set_z` — partial |
| setW | `set_w` — partial |
| setComponent | `set_component` — partial |
| getComponent | `get_component` — partial |
| clone | Rust Clone/Copy/PartialEq traits |
| copy | Rust Clone/Copy/PartialEq traits |
| add | `add_mut` — partial |
| addScalar | `add_scalar` — partial |
| addVectors | `add_vectors` — partial |
| addScaledVector | `add_scaled_vector` — partial |
| sub | `sub_mut` — partial |
| subScalar | `sub_scalar` — partial |
| subVectors | `sub_vectors` — partial |
| multiply | `multiply` — partial |
| multiplyScalar | `multiply_scalar` — partial |
| applyMatrix4 | `apply_matrix4` — partial |
| divide | `divide` — partial |
| divideScalar | `divide_scalar` — partial |
| setAxisAngleFromQuaternion | `set_axis_angle_from_quaternion` — partial |
| setAxisAngleFromRotationMatrix | `set_axis_angle_from_rotation_matrix` — partial |
| setFromMatrixPosition | `set_from_matrix_position` — partial; native checked convention |
| min | `min` — partial |
| max | `max` — partial |
| clamp | `clamp` — partial |
| clampScalar | `clamp_scalar` — partial |
| clampLength | `clamp_length` — partial |
| floor | `floor` — partial |
| ceil | `ceil` — partial |
| round | `round` — partial |
| roundToZero | `round_to_zero` — partial |
| negate | `negate` — partial |
| dot | `dot` — partial |
| lengthSq | `length_sq` — partial |
| length | `length` — partial |
| manhattanLength | `manhattan_length` — partial |
| normalize | `normalize` — partial |
| setLength | `set_length` — partial |
| lerp | `lerp` — partial |
| lerpVectors | `lerp_vectors` — partial |
| equals | Rust Clone/Copy/PartialEq traits |
| fromArray | `from_array` — partial |
| toArray | `to_array` — partial |
| fromBufferAttribute | `from_buffer_attribute` — partial; native checked API |
| random | `random` — partial |

## Matrix2

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Matrix2.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| identity | `identity` — partial |
| fromArray | `from_array` — partial |
| set | `set` — partial |

## Matrix3

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Matrix3.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| identity | `identity` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| extractBasis | `extract_basis` — partial |
| setFromMatrix4 | `set_from_matrix4` — partial |
| multiply | `multiply` — partial |
| premultiply | `premultiply` — partial |
| multiplyMatrices | `multiply_matrices` — partial |
| multiplyScalar | `multiply_scalar` — partial |
| determinant | `determinant` — partial |
| invert | `invert` — partial |
| transpose | `transpose` — partial |
| getNormalMatrix | `normal_matrix` — partial |
| transposeIntoArray | `transpose_into_array` — partial |
| setUvTransform | `set_uv_transform` — partial |
| scale | `scale` — partial |
| rotate | `rotate` — partial |
| translate | `translate` — partial |
| makeTranslation | `make_translation` — partial |
| makeRotation | `make_rotation` — partial |
| makeScale | `make_scale` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| fromArray | `from_array` — partial |
| toArray | `to_array` — partial |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |

## Matrix4

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Matrix4.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| identity | `identity` — partial |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| copyPosition | `copy_position` — partial |
| setFromMatrix3 | `set_from_matrix3` — partial |
| extractBasis | `extract_basis` — partial |
| makeBasis | `make_basis` — partial |
| extractRotation | `extract_rotation` — partial |
| makeRotationFromEuler | `make_rotation_from_euler` — partial |
| makeRotationFromQuaternion | `rotation` — partial |
| lookAt | `look_at` — partial |
| multiply | `multiply` — partial |
| premultiply | `premultiply` — partial |
| multiplyMatrices | `multiply_matrices` — partial |
| multiplyScalar | `multiply_scalar` — partial |
| determinant | `determinant` — partial |
| determinantAffine | `determinant_affine` — partial |
| transpose | `transpose` — partial |
| setPosition | `set_position` — partial |
| invert | `invert` — partial |
| scale | `scale` — partial |
| getMaxScaleOnAxis | `get_max_scale_on_axis` — partial |
| makeTranslation | `translation` — partial |
| makeRotationX | `make_rotation_x` — partial |
| makeRotationY | `make_rotation_y` — partial |
| makeRotationZ | `make_rotation_z` — partial |
| makeRotationAxis | `make_rotation_axis` — partial |
| makeScale | `scale` — partial |
| makeShear | `make_shear` — partial |
| compose | `compose` — partial |
| decompose | `decompose` — partial |
| makePerspective | `perspective` — partial |
| makeOrthographic | `orthographic` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| fromArray | `from_array` — partial |
| toArray | `to_array` — partial |

## Euler

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Euler.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| setFromRotationMatrix | `set_from_rotation_matrix / OrderedEuler::set_from_rotation_matrix` — partial; native checked API |
| setFromQuaternion | `from_quaternion_order` — partial |
| setFromVector3 | `set_from_vector3` — partial; native checked API |
| reorder | `OrderedEuler::reorder` — partial; native checked API |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| fromArray | `from_array / OrderedEuler::from_array` — partial; native checked API |
| toArray | `to_array / OrderedEuler::to_array` — partial; native checked API |
| _onChange | JS mutation callback hook intentionally not provided by owned native value type |
| _onChangeCallback | JS mutation callback hook intentionally not provided by owned native value type |

## Quaternion

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Quaternion.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| static slerpFlat | `slerp_flat` — partial; native checked API |
| static multiplyQuaternionsFlat | `multiply_quaternions_flat` — partial; native checked API |
| set | `set` — partial |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| setFromEuler | `from_euler_order` — partial |
| setFromAxisAngle | `from_axis_angle` — partial |
| setFromRotationMatrix | `from_rotation_matrix` — partial |
| setFromUnitVectors | `from_unit_vectors` — partial |
| angleTo | `angle_to` — partial |
| rotateTowards | `rotate_towards` — partial |
| identity | `identity` — partial |
| invert | `invert` — partial |
| conjugate | `conjugate` — partial |
| dot | `dot` — partial |
| lengthSq | `length_sq` — partial |
| length | `length` — partial |
| normalize | `normalize` — partial |
| multiply | `multiply` — partial |
| premultiply | `premultiply` — partial |
| multiplyQuaternions | `multiply_quaternions` — partial; native checked API |
| slerp | `slerp` — partial |
| slerpQuaternions | `slerp_quaternions` — partial; native checked API |
| random | `random_with` — partial; native checked API |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| fromArray | `from_array` — partial; native checked API |
| toArray | `to_array` — partial |
| fromBufferAttribute | `from_buffer_attribute` — partial; native checked API |
| toJSON | `to_json` — partial; native checked convention |
| _onChange | JS mutation callback hook intentionally not provided by owned native value type |
| _onChangeCallback | JS mutation callback hook intentionally not provided by owned native value type |

## Color

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Color.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `function Object() { [native code] }` — partial; native checked API |
| set | `set` — partial; native checked convention |
| setScalar | `set_scalar` — partial |
| setHex | `set_hex` — partial |
| setRGB | `set_rgb` — partial; native checked API |
| setHSL | `from_hsl` — partial |
| setStyle | `set_style` — partial |
| setColorName | `set_color_name` — partial |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| copySRGBToLinear | `copy_srgb_to_linear` — partial; native checked API |
| copyLinearToSRGB | `copy_linear_to_srgb` — partial; native checked API |
| convertSRGBToLinear | `convert_srgb_to_linear` — partial; native checked API |
| convertLinearToSRGB | `convert_linear_to_srgb` — partial; native checked API |
| getHex | `to_hex` — partial |
| getHexString | `to_hex_string` — partial |
| getHSL | `to_hsl` — partial |
| getRGB | `get_rgb` — partial; native checked API |
| getStyle | `to_style` — partial |
| offsetHSL | `offset_hsl` — partial; native checked API |
| add | `add` — partial |
| addColors | `add_colors` — partial; native checked API |
| addScalar | `add_scalar` — partial |
| sub | `sub` — partial |
| multiply | `multiply` — partial |
| multiplyScalar | `multiply_scalar` — partial |
| lerp | `lerp` — partial |
| lerpColors | `lerp_colors` — partial; native checked API |
| lerpHSL | `lerp_hsl` — partial; native checked API |
| setFromVector3 | `set_from_vector3` — partial |
| applyMatrix3 | `apply_matrix3` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| fromArray | `from_array` — partial; native checked API |
| toArray | `to_array` — partial |
| fromBufferAttribute | `from_buffer_attribute` — partial; native checked API |
| toJSON | `to_json` — partial; native checked convention |

## Box2

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Box2.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setFromPoints | `set_from_points` — partial; native checked convention |
| setFromCenterAndSize | `set_from_center_and_size` — partial |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| makeEmpty | `make_empty` — partial |
| isEmpty | `is_empty` — partial |
| getCenter | `center` — partial |
| getSize | `size` — partial |
| expandByPoint | `expand_by_point` — partial |
| expandByVector | `expand_by_vector` — partial |
| expandByScalar | `expand_by_scalar` — partial |
| containsPoint | `contains_point` — partial |
| containsBox | `contains_box` — partial |
| getParameter | `get_parameter` — partial |
| intersectsBox | `intersects_box` — partial |
| clampPoint | `clamp_point` — partial |
| distanceToPoint | `distance_to_point` — partial |
| intersect | `intersect` — partial |
| union | `union` — partial |
| translate | `translate` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |

## Box3

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Box3.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setFromArray | `set_from_array` — partial; native checked API |
| setFromBufferAttribute | `set_from_buffer_attribute` — partial; native checked API |
| setFromPoints | `set_from_points` — partial |
| setFromCenterAndSize | `set_from_center_and_size` — partial |
| setFromObject | `set_from_scene` — partial; native checked API |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| makeEmpty | `make_empty` — partial |
| isEmpty | `is_empty` — partial |
| getCenter | `center` — partial |
| getSize | `size` — partial |
| expandByPoint | `expand_by_point` — partial |
| expandByVector | `expand_by_vector` — partial |
| expandByScalar | `expand_by_scalar` — partial |
| expandByObject | `expand_by_object` — partial; native checked API |
| containsPoint | `contains_point` — partial |
| containsBox | `contains_box` — partial |
| getParameter | `get_parameter` — partial |
| intersectsBox | `intersects_box` — partial |
| intersectsSphere | `intersects_sphere` — partial |
| intersectsPlane | `intersects_plane` — partial |
| intersectsTriangle | `intersects_triangle` — partial |
| clampPoint | `clamp_point` — partial |
| distanceToPoint | `distance_to_point` — partial |
| getBoundingSphere | `bounding_sphere` — partial |
| intersect | `intersect` — partial |
| union | `union` — partial |
| applyMatrix4 | `apply_matrix4` — partial |
| translate | `translate` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| toJSON | `to_json` — partial; native checked convention |
| fromJSON | `from_json / set_from_json` — partial; native checked convention |

## Sphere

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Sphere.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setFromPoints | `set_from_points` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| isEmpty | `is_empty` — partial |
| makeEmpty | `make_empty` — partial |
| containsPoint | `contains_point` — partial |
| distanceToPoint | `distance_to_point` — partial |
| intersectsSphere | `intersects_sphere` — partial |
| intersectsBox | `intersects_box` — partial |
| intersectsPlane | `intersects_plane` — partial |
| clampPoint | `clamp_point` — partial |
| getBoundingBox | `bounding_box` — partial |
| applyMatrix4 | `apply_matrix4` — partial |
| translate | `translate` — partial |
| expandByPoint | `expand_by_point` — partial |
| union | `union` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| toJSON | `to_json` — partial; native checked convention |
| fromJSON | `from_json / set_from_json` — partial; native checked convention |

## Plane

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Plane.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| setComponents | `set_components` — partial; native checked API |
| setFromNormalAndCoplanarPoint | `from_normal_and_coplanar_point` — partial |
| setFromCoplanarPoints | `from_points` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| normalize | `normalize` — partial |
| negate | `negate` — partial |
| distanceToPoint | `distance_to_point` — partial |
| distanceToSphere | `distance_to_sphere` — partial |
| projectPoint | `project_point` — partial |
| intersectLine | `intersect_line` — partial |
| intersectsLine | `intersects_line` — partial |
| intersectsBox | `intersects_box` — partial |
| intersectsSphere | `intersects_sphere` — partial |
| coplanarPoint | `coplanar_point` — partial |
| applyMatrix4 | `apply_matrix4` — partial |
| translate | `translate` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| toJSON | `to_json` — partial; native checked convention |
| fromJSON | `from_json / set_from_json` — partial; native checked convention |

## Ray

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Ray.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| at | `at` — partial |
| lookAt | `look_at` — partial |
| recast | `recast` — partial |
| closestPointToPoint | `closest_point` — partial |
| distanceToPoint | `distance_to_point` — partial |
| distanceSqToPoint | `distance_sq_to_point` — partial |
| distanceSqToSegment | `distance_sq_to_segment` — partial |
| intersectSphere | `intersect_sphere` — partial |
| intersectsSphere | `intersects_sphere` — partial |
| distanceToPlane | `distance_to_plane` — partial |
| intersectPlane | `intersect_plane` — partial |
| intersectsPlane | `intersects_plane` — partial |
| intersectBox | `intersect_box` — partial |
| intersectsBox | `intersects_box` — partial |
| intersectTriangle | `intersect_triangle` — partial |
| applyMatrix4 | `apply_matrix4` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |

## Triangle

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Triangle.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| static getNormal | `normal` — partial |
| static getBarycoord | `barycentric` — partial |
| static containsPoint | `contains_point` — partial |
| static getInterpolation | `interpolate_vector2 / interpolate_vector3 / interpolate_vector4` — partial; native checked API |
| static getInterpolatedAttribute | `interpolate_attribute` — partial; native checked API |
| static isFrontFacing | `is_front_facing` — partial |
| set | `set` — partial |
| setFromPointsAndIndices | `from_points_and_indices` — partial |
| setFromAttributeAndIndices | `set_from_attribute_and_indices` — partial; native checked convention |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| getArea | `area` — partial |
| getMidpoint | `midpoint` — partial |
| getNormal | `normal` — partial |
| getPlane | `plane` — partial |
| getBarycoord | `barycentric` — partial |
| getInterpolation | `interpolate_vector2 / interpolate_vector3 / interpolate_vector4` — partial; native checked API |
| containsPoint | `contains_point` — partial |
| isFrontFacing | `is_front_facing` — partial |
| intersectsBox | `intersects_box` — partial |
| closestPointToPoint | `closest_point` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |

## Line3

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Line3.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| getCenter | `center` — partial |
| delta | `delta` — partial |
| distanceSq | `distance_sq` — partial |
| distance | `distance` — partial |
| at | `at` — partial |
| closestPointToPointParameter | `closest_point_to_point_parameter` — partial |
| closestPointToPoint | `closest_point` — partial |
| distanceSqToLine3 | `distance_sq_to_line3` — partial; native checked API |
| applyMatrix4 | `apply_matrix4` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |

## Spherical

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Spherical.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| makeSafe | `make_safe` — partial |
| setFromVector3 | `set_from_vector3` — partial |
| setFromCartesianCoords | `set_from_cartesian_coords` — partial; native checked convention |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |

## Cylindrical

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Cylindrical.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| setFromVector3 | `set_from_vector3` — partial |
| setFromCartesianCoords | `set_from_cartesian_coords` — partial; native checked convention |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |

## SphericalHarmonics3

[Source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/SphericalHarmonics3.js)

| JS method | Rust equivalent or remaining gap |
| --- | --- |
| constructor | `new` — partial |
| set | `set` — partial |
| zero | `zero` — partial |
| getAt | `get_at` — partial |
| getIrradianceAt | `irradiance_at` — partial |
| add | `add` — partial |
| addScaledSH | `add_scaled` — partial |
| scale | `scale` — partial |
| lerp | `lerp` — partial |
| equals | Rust Clone/Copy/PartialEq traits, value semantics |
| copy | Rust Clone/Copy/PartialEq traits, value semantics |
| clone | Rust Clone/Copy/PartialEq traits, value semantics |
| fromArray | `from_array` — partial; native checked API |
| toArray | `to_array` — partial; native checked API |
| static getBasisAt | `basis_at` — partial; native checked API |

