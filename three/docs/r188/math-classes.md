# r188 ordinary math classes: direct symbol source cross-reference

Pinned upstream ef8cc6431ec0caea30aa9326dcf5d55d83f77391. Each method row is extracted from the actual class source; native symbols were located in actual implementation bodies. Conservative partial status does not imply exact behavioral parity; direct methods/properties below now have explicit source mappings or local/gated gaps; indirect/inherited behavioral contracts remain unaudited, and no compilation/runtime test was performed. ColorManagement and animation interpolants remain separate.

## Box2

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Box2.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Box2::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Box2::set | 部分 | Native f32/checked; exact JS edges unverified |
| setFromPoints | src/math_ops.rs / Box2::from_points | 部分 | Construct value from all points; no distinct mutable alias |
| setFromCenterAndSize | src/math_ops.rs / Box2::set_from_center_and_size | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Box2 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Box2 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| makeEmpty | src/math_ops.rs / Box2::make_empty | 部分 | Native f32/checked; exact JS edges unverified |
| isEmpty | src/math_extended.rs / Box2::is_empty | 部分 | Native f32/checked; exact JS edges unverified |
| getCenter | src/math_extended.rs / Box2::center | 部分 | Native f32/checked; exact JS edges unverified |
| getSize | src/math_ops.rs / Box2::size | 部分 | Native f32/checked; exact JS edges unverified |
| expandByPoint | src/math_extended.rs / Box2::expand_by_point | 部分 | Native f32/checked; exact JS edges unverified |
| expandByVector | src/math_ops.rs / Box2::expand_by_vector | 部分 | Native f32/checked; exact JS edges unverified |
| expandByScalar | src/math_ops.rs / Box2::expand_by_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| containsPoint | src/math_extended.rs / Box2::contains_point | 部分 | Native f32/checked; exact JS edges unverified |
| containsBox | src/math_ops.rs / Box2::contains_box | 部分 | Native f32/checked; exact JS edges unverified |
| getParameter | src/math_ops.rs / Box2::get_parameter | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_extended.rs / Box2::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| clampPoint | src/math_ops.rs / Box2::clamp_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToPoint | src/math_ops.rs / Box2::distance_to_point | 部分 | Native f32/checked; exact JS edges unverified |
| intersect | src/math_ops.rs / Box2::intersect | 部分 | Native f32/checked; exact JS edges unverified |
| union | src/math_ops.rs / Box2::union | 部分 | Native f32/checked; exact JS edges unverified |
| translate | src/math_ops.rs / Box2::translate | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Box2 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| isBox2 | Rust static type Box2 | 部分 | Static type replaces JS runtime marker |
| min | src/math_extended.rs / Box2::min | 已实现 | Native public field |
| max | src/math_extended.rs / Box2::max | 已实现 | Native public field |

## Box3

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Box3.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Box3::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Box3::set | 部分 | Native f32/checked; exact JS edges unverified |
| setFromArray | src/math_ops.rs / Box3::set_from_array | 部分 | Native f32/checked; exact JS edges unverified |
| setFromBufferAttribute | src/math_ops.rs / Box3::set_from_buffer_attribute | 部分 | Native f32/checked; exact JS edges unverified |
| setFromPoints | src/math_ops.rs / Box3::set_from_points | 部分 | Native f32/checked; exact JS edges unverified |
| setFromCenterAndSize | src/math_ops.rs / Box3::set_from_center_and_size | 部分 | Native f32/checked; exact JS edges unverified |
| setFromObject | src/math_ops.rs / Box3::set_from_scene | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Box3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Box3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| makeEmpty | src/math_ops.rs / Box3::make_empty | 部分 | Native f32/checked; exact JS edges unverified |
| isEmpty | src/math_extended.rs / Box3::is_empty | 部分 | Native f32/checked; exact JS edges unverified |
| getCenter | src/math_extended.rs / Box3::center | 部分 | Native f32/checked; exact JS edges unverified |
| getSize | src/math_extended.rs / Box3::size | 部分 | Native f32/checked; exact JS edges unverified |
| expandByPoint | src/math_extended.rs / Box3::expand_by_point | 部分 | Native f32/checked; exact JS edges unverified |
| expandByVector | src/math_ops.rs / Box3::expand_by_vector | 部分 | Native f32/checked; exact JS edges unverified |
| expandByScalar | src/math_ops.rs / Box3::expand_by_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| expandByObject | src/math_ops.rs / Box3::expand_by_object | 部分 | Native f32/checked; exact JS edges unverified |
| containsPoint | src/math_extended.rs / Box3::contains_point | 部分 | Native f32/checked; exact JS edges unverified |
| containsBox | src/math_extended.rs / Box3::contains_box | 部分 | Native f32/checked; exact JS edges unverified |
| getParameter | src/math_ops.rs / Box3::get_parameter | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_extended.rs / Box3::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsSphere | src/math_extended.rs / Box3::intersects_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsPlane | src/math_ops.rs / Box3::intersects_plane | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsTriangle | src/math_ops.rs / Box3::intersects_triangle | 部分 | Native f32/checked; exact JS edges unverified |
| clampPoint | src/math_extended.rs / Box3::clamp_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToPoint | src/math_ops.rs / Box3::distance_to_point | 部分 | Native f32/checked; exact JS edges unverified |
| getBoundingSphere | src/math_ops.rs / Box3::bounding_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| intersect | src/math_ops.rs / Box3::intersect | 部分 | Native f32/checked; exact JS edges unverified |
| union | src/math_extended.rs / Box3::union | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_ops.rs / Box3::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| translate | src/math_ops.rs / Box3::translate | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Box3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| toJSON | src/math_foundations.rs / Box3::to_three_json | 部分 | r188 record shape; finite native values, no null sentinel |
| fromJSON | src/math_foundations.rs / Box3::from_three_json / set_from_three_json | 部分 | 4096-byte bounded JSON, exact vector arity, finite f32, transactional update |
| isBox3 | Rust static type Box3 | 部分 | Static type replaces JS runtime marker |
| min | src/math_extended.rs / Box3::min | 已实现 | Native public field |
| max | src/math_extended.rs / Box3::max | 已实现 | Native public field |

## Color

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Color.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math.rs / Color::linear / Color::hex / Default | 部分 | Explicit native linear and encoded RGB constructors; no JS overloaded constructor |
| set | src/math_ops.rs / Color::set_rgb / set_hex; src/color_style.rs / Color::set_style | 部分 | Typed color inputs rather than one dynamic JS overload |
| setScalar | src/color_style.rs / Color::set_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| setHex | src/math_ops.rs / Color::set_hex | 部分 | Native f32/checked; exact JS edges unverified |
| setRGB | src/math_ops.rs / Color::set_rgb | 部分 | Native f32/checked; exact JS edges unverified |
| setHSL | src/math_ops.rs / Color::from_hsl | 部分 | Native f32/checked; exact JS edges unverified |
| setStyle | src/color_style.rs / Color::set_style | 部分 | Native f32/checked; exact JS edges unverified |
| setColorName | src/color_style.rs / Color::set_color_name | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Color native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Color native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copySRGBToLinear | src/math_adapters.rs / Color::copy_srgb_to_linear | 部分 | Native f32/checked; exact JS edges unverified |
| copyLinearToSRGB | src/math_adapters.rs / Color::copy_linear_to_srgb | 部分 | Native f32/checked; exact JS edges unverified |
| convertSRGBToLinear | src/math_adapters.rs / Color::convert_srgb_to_linear | 部分 | Native f32/checked; exact JS edges unverified |
| convertLinearToSRGB | src/math_adapters.rs / Color::convert_linear_to_srgb | 部分 | Native f32/checked; exact JS edges unverified |
| getHex | src/math_ops.rs / Color::to_hex | 部分 | Native f32/checked; exact JS edges unverified |
| getHexString | src/math_ops.rs / Color::to_hex_string | 部分 | Native f32/checked; exact JS edges unverified |
| getHSL | src/math_ops.rs / Color::to_hsl | 部分 | Native f32/checked; exact JS edges unverified |
| getRGB | src/math_adapters.rs / Color::get_rgb | 部分 | Native f32/checked; exact JS edges unverified |
| getStyle | src/color_style.rs / Color::to_style | 部分 | Native f32/checked; exact JS edges unverified |
| offsetHSL | src/math_ops.rs / Color::offset_hsl | 部分 | Native f32/checked; exact JS edges unverified |
| add | src/math_ops.rs / Color::add | 部分 | Native f32/checked; exact JS edges unverified |
| addColors | src/math_adapters.rs / Color::add_colors | 部分 | Native f32/checked; exact JS edges unverified |
| addScalar | src/math_ops.rs / Color::add_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| sub | src/math_ops.rs / Color::sub | 部分 | Native f32/checked; exact JS edges unverified |
| multiply | src/math_ops.rs / Color::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyScalar | src/math_ops.rs / Color::multiply_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| lerp | src/math_ops.rs / Color::lerp | 部分 | Native f32/checked; exact JS edges unverified |
| lerpColors | src/math_adapters.rs / Color::lerp_colors | 部分 | Native f32/checked; exact JS edges unverified |
| lerpHSL | src/math_adapters.rs / Color::lerp_hsl | 部分 | Native f32/checked; exact JS edges unverified |
| setFromVector3 | src/color_style.rs / Color::set_from_vector3 | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix3 | src/color_style.rs / Color::apply_matrix3 | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Color native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| fromArray | src/math_adapters.rs / Color::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math.rs / Color::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| fromBufferAttribute | src/math_adapters.rs / Color::from_buffer_attribute | 部分 | Typed checked normalized reads |
| toJSON | src/math_foundations.rs / Color::to_three_json | 部分 | r188 record shape; finite native values, no null sentinel |
| isColor | Rust static type Color | 部分 | Static type replaces JS runtime marker |
| r | src/math.rs / Color::r | 已实现 | Native public field |
| g | src/math.rs / Color::g | 已实现 | Native public field |
| b | src/math.rs / Color::b | 已实现 | Native public field |

## Cylindrical

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Cylindrical.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_ops.rs / Cylindrical::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Cylindrical::set | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Cylindrical native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| setFromVector3 | src/math_ops.rs / Cylindrical::set_from_vector3 | 部分 | Native f32/checked; exact JS edges unverified |
| setFromCartesianCoords | src/math_ops.rs / Cylindrical::set_from_vector3 | 部分 | Explicit Vector3 value adapter |
| clone | Cylindrical native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| radius | src/math_extended.rs / Cylindrical::radius | 已实现 | Native public field |
| theta | src/math_extended.rs / Cylindrical::theta | 已实现 | Native public field |
| y | src/math_extended.rs / Cylindrical::y | 已实现 | Native public field |

## Euler

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Euler.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math.rs / Euler::new | 部分 | Native f32/checked; exact JS edges unverified |
| x | src/math.rs / Euler::x | 已实现 | Native public component field; no JS on-change callback |
| y | src/math.rs / Euler::y | 已实现 | Native public component field; no JS on-change callback |
| z | src/math.rs / Euler::z | 已实现 | Native public component field; no JS on-change callback |
| order | src/math_ops.rs / OrderedEuler | 部分 | Explicit order wrapper, not JS mutable Euler object |
| set | src/math.rs / Euler::set | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Euler native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Euler native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| setFromRotationMatrix | src/math_ops.rs / OrderedEuler | 部分 | Explicit order wrapper, not JS mutable Euler object |
| setFromQuaternion | src/math_extended.rs / Euler::from_quaternion_order; src/math_ops.rs / OrderedEuler::from_quaternion | 部分 | Explicit order value conversion, no implicit JS mutation |
| setFromVector3 | src/math_adapters.rs / Euler::set_from_vector3 | 部分 | Native f32/checked; exact JS edges unverified |
| reorder | src/math_ops.rs / OrderedEuler | 部分 | Explicit order wrapper, not JS mutable Euler object |
| equals | Euler native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| fromArray | src/math_adapters.rs / Euler::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math_adapters.rs / Euler::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| isEuler | Rust static type Euler | 部分 | Static type replaces JS runtime marker |

## Frustum

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Frustum.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Frustum { planes } / from_projection_matrix | 部分 | Native public six-plane record; no JS default-plane constructor |
| set | src/math_extended.rs / Frustum::planes | 部分 | Explicit assignment of six plane values; no chained JS setter |
| copy | Frustum native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| setFromProjectionMatrix | src/math_extended.rs / Frustum::from_projection_matrix | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsObject | src/core.rs / Scene::intersects_frustum_at; src/arena_culling.rs / ArenaWorldSnapshot::plan_frustum | 部分 | World bounding box/caller bounds adapter, not runtime object-specific sphere contract |
| intersectsSprite | — | 后续门控 | Camera/billboard geometry renderer contract |
| intersectsSphere | src/math_extended.rs / Frustum::intersects_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_extended.rs / Frustum::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| containsPoint | src/math_extended.rs / Frustum::contains_point | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Frustum native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| planes | src/math_extended.rs / Frustum::planes | 已实现 | Native public field |

## FrustumArray

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/FrustumArray.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_foundations.rs / FrustumArray::new | 部分 | Native f32/checked; exact JS edges unverified |
| setFromArrayCamera | src/math_foundations.rs / FrustumArray::set_from_array_camera | 部分 | Native camera/bounds adapter; no renderer or sprite path |
| getFrustum | src/math_foundations.rs / FrustumArray::get_frustum | 部分 | Native camera/bounds adapter; no renderer or sprite path |
| intersectsObject | src/math_foundations.rs / FrustumArray::intersects_scene_at | 部分 | Native camera/bounds adapter; no renderer or sprite path |
| intersectsSprite | — | 后续门控 | Camera-specific billboard test not established; no false mapping to box |
| intersectsSphere | src/math_foundations.rs / FrustumArray::intersects_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_extended.rs / FrustumArray::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| containsPoint | src/math_extended.rs / FrustumArray::contains_point | 部分 | Native f32/checked; exact JS edges unverified |
| copy | FrustumArray native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| clone | FrustumArray native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| coordinateSystem | src/math_foundations.rs / FrustumArray::set_from_array_camera | 部分 | Uses each camera clip_space as source does; native omits explicitly unused aggregate flag |

## Line3

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Line3.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Line3::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Line3::set | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Line3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| getCenter | src/math_ops.rs / Line3::center | 部分 | Native f32/checked; exact JS edges unverified |
| delta | src/math_extended.rs / Line3::delta | 部分 | Native f32/checked; exact JS edges unverified |
| distanceSq | src/math_ops.rs / Line3::distance_sq | 部分 | Native f32/checked; exact JS edges unverified |
| distance | src/math_extended.rs / Line3::distance | 部分 | Native f32/checked; exact JS edges unverified |
| at | src/math_extended.rs / Line3::at | 部分 | Native f32/checked; exact JS edges unverified |
| closestPointToPointParameter | src/math_ops.rs / Line3::closest_point_to_point_parameter | 部分 | Native f32/checked; exact JS edges unverified |
| closestPointToPoint | src/math_extended.rs / Line3::closest_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceSqToLine3 | src/math_ops.rs / Line3::distance_sq_to_line3 | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_ops.rs / Line3::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Line3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| clone | Line3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| start | src/math_extended.rs / Line3::start | 已实现 | Native public field |
| end | src/math_extended.rs / Line3::end | 已实现 | Native public field |

## Matrix2

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Matrix2.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Matrix2::new | 部分 | Native f32/checked; exact JS edges unverified |
| identity | src/math_extended.rs / Matrix2::identity | 部分 | Native f32/checked; exact JS edges unverified |
| fromArray | src/math_extended.rs / Matrix2::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_extended.rs / Matrix2::set | 部分 | Native f32/checked; exact JS edges unverified |
| elements | src/math_extended.rs / Matrix2::elements | 已实现 | Column-major native array |

## Matrix3

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Matrix3.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Matrix3::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_extended.rs / Matrix3::set | 部分 | Native f32/checked; exact JS edges unverified |
| identity | src/math_extended.rs / Matrix3::identity | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Matrix3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| extractBasis | src/math_ops.rs / Matrix3::extract_basis | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrix4 | src/math_extended.rs / Matrix3::set_from_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| multiply | src/math_extended.rs / Matrix3::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| premultiply | src/math_extended.rs / Matrix3::premultiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyMatrices | src/math_extended.rs / Matrix3::multiply_matrices | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyScalar | src/math_extended.rs / Matrix3::multiply_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| determinant | src/math_extended.rs / Matrix3::determinant | 部分 | Native f32/checked; exact JS edges unverified |
| invert | src/math_extended.rs / Matrix3::invert | 部分 | Native f32/checked; exact JS edges unverified |
| transpose | src/math_extended.rs / Matrix3::transpose | 部分 | Native f32/checked; exact JS edges unverified |
| getNormalMatrix | src/math_extended.rs / Matrix3::normal_matrix | 部分 | Native f32/checked; exact JS edges unverified |
| transposeIntoArray | src/math_ops.rs / Matrix3::transpose_into_array | 部分 | Native f32/checked; exact JS edges unverified |
| setUvTransform | src/math_ops.rs / Matrix3::set_uv_transform | 部分 | Native f32/checked; exact JS edges unverified |
| scale | src/math_ops.rs / Matrix3::scale | 部分 | Native f32/checked; exact JS edges unverified |
| rotate | src/math_ops.rs / Matrix3::rotate | 部分 | Native f32/checked; exact JS edges unverified |
| translate | src/math_ops.rs / Matrix3::translate | 部分 | Native f32/checked; exact JS edges unverified |
| makeTranslation | src/math_ops.rs / Matrix3::make_translation | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotation | src/math_ops.rs / Matrix3::make_rotation | 部分 | Native f32/checked; exact JS edges unverified |
| makeScale | src/math_ops.rs / Matrix3::make_scale | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Matrix3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| fromArray | src/math_extended.rs / Matrix3::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math_extended.rs / Matrix3::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Matrix3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| elements | src/math_extended.rs / Matrix3::elements | 已实现 | Column-major native array |

## Matrix4

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Matrix4.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Matrix4::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_extended.rs / Matrix4::set | 部分 | Native f32/checked; exact JS edges unverified |
| identity | src/math_extended.rs / Matrix4::identity | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Matrix4 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Matrix4 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copyPosition | src/math_ops.rs / Matrix4::copy_position | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrix3 | src/math_ops.rs / Matrix4::set_from_matrix3 | 部分 | Native f32/checked; exact JS edges unverified |
| extractBasis | src/math_ops.rs / Matrix4::extract_basis | 部分 | Native f32/checked; exact JS edges unverified |
| makeBasis | src/math_ops.rs / Matrix4::make_basis | 部分 | Native f32/checked; exact JS edges unverified |
| extractRotation | src/math_ops.rs / Matrix4::extract_rotation | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotationFromEuler | src/math_ops.rs / Matrix4::make_rotation_from_euler | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotationFromQuaternion | src/math_extended.rs / Matrix4::rotation | 部分 | Native f32/checked; exact JS edges unverified |
| lookAt | src/math_extended.rs / Matrix4::look_at | 本地专项 | Orientation vs view matrix migration delegated |
| multiply | src/math_extended.rs / Matrix4::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| premultiply | src/math_extended.rs / Matrix4::premultiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyMatrices | src/math_extended.rs / Matrix4::multiply_matrices | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyScalar | src/math_extended.rs / Matrix4::multiply_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| determinant | src/math_extended.rs / Matrix4::determinant | 部分 | Native f32/checked; exact JS edges unverified |
| determinantAffine | src/math_ops.rs / Matrix4::determinant_affine | 部分 | Native f32/checked; exact JS edges unverified |
| transpose | src/math_extended.rs / Matrix4::transpose | 部分 | Native f32/checked; exact JS edges unverified |
| setPosition | src/math_ops.rs / Matrix4::set_position | 部分 | Native f32/checked; exact JS edges unverified |
| invert | src/math_extended.rs / Matrix4::invert | 部分 | Native f32/checked; exact JS edges unverified |
| scale | src/math_ops.rs / Matrix4::apply_scale | 部分 | Native f32/checked; exact JS edges unverified |
| getMaxScaleOnAxis | src/math_ops.rs / Matrix4::get_max_scale_on_axis | 部分 | Native f32/checked; exact JS edges unverified |
| makeTranslation | src/math_extended.rs / Matrix4::translation | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotationX | src/math_ops.rs / Matrix4::make_rotation_x | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotationY | src/math_ops.rs / Matrix4::make_rotation_y | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotationZ | src/math_ops.rs / Matrix4::make_rotation_z | 部分 | Native f32/checked; exact JS edges unverified |
| makeRotationAxis | src/math_ops.rs / Matrix4::make_rotation_axis | 部分 | Native f32/checked; exact JS edges unverified |
| makeScale | src/math_extended.rs / Matrix4::scale | 部分 | Native f32/checked; exact JS edges unverified |
| makeShear | src/math_ops.rs / Matrix4::make_shear | 部分 | Native f32/checked; exact JS edges unverified |
| compose | src/math_extended.rs / Matrix4::compose | 部分 | Native f32/checked; exact JS edges unverified |
| decompose | src/math_extended.rs / Matrix4::decompose | 部分 | Native f32/checked; exact JS edges unverified |
| makePerspective | src/math_extended.rs / Matrix4::perspective | 部分 | Native f32/checked; exact JS edges unverified |
| makeOrthographic | src/math_extended.rs / Matrix4::orthographic | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Matrix4 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| fromArray | src/math_extended.rs / Matrix4::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math_extended.rs / Matrix4::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| elements | src/math_extended.rs / Matrix4::elements | 已实现 | Column-major native array |

## Plane

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Plane.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Plane::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Plane::set | 部分 | Native f32/checked; exact JS edges unverified |
| setComponents | src/math_ops.rs / Plane::set_components | 部分 | Native f32/checked; exact JS edges unverified |
| setFromNormalAndCoplanarPoint | src/math_ops.rs / Plane::set_from_normal_and_coplanar_point | 部分 | Native f32/checked; exact JS edges unverified |
| setFromCoplanarPoints | src/math_ops.rs / Plane::set_from_coplanar_points | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Plane native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| normalize | src/math_ops.rs / Plane::normalize | 部分 | Native f32/checked; exact JS edges unverified |
| negate | src/math_ops.rs / Plane::negate | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToPoint | src/math_extended.rs / Plane::distance_to_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToSphere | src/math_ops.rs / Plane::distance_to_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| projectPoint | src/math_extended.rs / Plane::project_point | 部分 | Native f32/checked; exact JS edges unverified |
| intersectLine | src/math_extended.rs / Plane::intersect_line | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsLine | src/math_ops.rs / Plane::intersects_line | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_ops.rs / Plane::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsSphere | src/math_ops.rs / Plane::intersects_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| coplanarPoint | src/math_ops.rs / Plane::coplanar_point | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_ops.rs / Plane::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| translate | src/math_ops.rs / Plane::translate | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Plane native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| clone | Plane native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| toJSON | src/math_foundations.rs / Plane::to_three_json | 部分 | r188 record shape; finite native values, no null sentinel |
| fromJSON | src/math_foundations.rs / Plane::from_three_json / set_from_three_json | 部分 | 4096-byte bounded JSON, exact vector arity, finite f32, transactional update |
| isPlane | Rust static type Plane | 部分 | Static type replaces JS runtime marker |
| normal | src/math_extended.rs / Plane::normal | 已实现 | Native public field |
| constant | src/math_extended.rs / Plane::constant | 已实现 | Native public field |

## Quaternion

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Quaternion.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Quaternion::new | 部分 | Native f32/checked; exact JS edges unverified |
| slerpFlat | src/math_adapters.rs / Quaternion::slerp_flat | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyQuaternionsFlat | src/math_adapters.rs / Quaternion::multiply_quaternions_flat | 部分 | Native f32/checked; exact JS edges unverified |
| x | src/math.rs / Quaternion::x | 已实现 | Native public component field; no JS on-change callback |
| y | src/math.rs / Quaternion::y | 已实现 | Native public component field; no JS on-change callback |
| z | src/math.rs / Quaternion::z | 已实现 | Native public component field; no JS on-change callback |
| w | src/math.rs / Quaternion::w | 已实现 | Native public component field; no JS on-change callback |
| set | src/math_ops.rs / Quaternion::set | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Quaternion native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Quaternion native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| setFromEuler | src/math.rs / Quaternion::from_euler; src/math_extended.rs / Quaternion::from_euler_order | 部分 | Native explicit order value conversion; numeric/default edge parity local |
| setFromAxisAngle | src/math_extended.rs / Quaternion::from_axis_angle | 部分 | Native f32/checked; exact JS edges unverified |
| setFromRotationMatrix | src/math_extended.rs / Quaternion::from_rotation_matrix | 部分 | Native f32/checked; exact JS edges unverified |
| setFromUnitVectors | src/math_extended.rs / Quaternion::from_unit_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| angleTo | src/math_extended.rs / Quaternion::angle_to | 部分 | Native f32/checked; exact JS edges unverified |
| rotateTowards | src/math_extended.rs / Quaternion::rotate_towards | 部分 | Native f32/checked; exact JS edges unverified |
| identity | src/math_ops.rs / Quaternion::identity | 部分 | Native f32/checked; exact JS edges unverified |
| invert | src/math_ops.rs / Quaternion::invert | 部分 | Native f32/checked; exact JS edges unverified |
| conjugate | src/math_ops.rs / Quaternion::conjugate | 部分 | Native f32/checked; exact JS edges unverified |
| dot | src/math_extended.rs / Quaternion::dot | 部分 | Native f32/checked; exact JS edges unverified |
| lengthSq | src/math_ops.rs / Quaternion::length_sq | 部分 | Native f32/checked; exact JS edges unverified |
| length | src/math_ops.rs / Quaternion::length | 部分 | Native f32/checked; exact JS edges unverified |
| normalize | src/math_ops.rs / Quaternion::normalize | 部分 | Native f32/checked; exact JS edges unverified |
| multiply | src/math_extended.rs / Quaternion::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| premultiply | src/math_extended.rs / Quaternion::premultiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyQuaternions | src/math_ops.rs / Quaternion::multiply_quaternions | 部分 | Native f32/checked; exact JS edges unverified |
| slerp | src/math_extended.rs / Quaternion::slerp | 部分 | Native f32/checked; exact JS edges unverified |
| slerpQuaternions | src/math_ops.rs / Quaternion::slerp_quaternions | 部分 | Native f32/checked; exact JS edges unverified |
| random | src/math_ops.rs / Quaternion::random_with | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Quaternion native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| fromArray | src/math_ops.rs / Quaternion::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math.rs / Quaternion::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| fromBufferAttribute | src/math_adapters.rs / Quaternion::from_buffer_attribute | 部分 | Typed checked normalized reads |
| toJSON | src/math_foundations.rs / Quaternion::to_three_json | 部分 | r188 record shape; finite native values, no null sentinel |
| isQuaternion | Rust static type Quaternion | 部分 | Static type replaces JS runtime marker |

## Ray

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Ray.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Ray::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Ray::set | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Ray native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| at | src/math_extended.rs / Ray::at | 部分 | Native f32/checked; exact JS edges unverified |
| lookAt | src/math_ops.rs / Ray::look_at | 部分 | Native f32/checked; exact JS edges unverified |
| recast | src/math_ops.rs / Ray::recast | 部分 | Native f32/checked; exact JS edges unverified |
| closestPointToPoint | src/math_extended.rs / Ray::closest_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToPoint | src/math_extended.rs / Ray::distance_to_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceSqToPoint | src/math_ops.rs / Ray::distance_sq_to_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceSqToSegment | src/math_ops.rs / Ray::distance_sq_to_segment | 部分 | Native f32/checked; exact JS edges unverified |
| intersectSphere | src/math_extended.rs / Ray::intersect_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsSphere | src/math_ops.rs / Ray::intersects_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToPlane | src/math_ops.rs / Ray::distance_to_plane | 部分 | Native f32/checked; exact JS edges unverified |
| intersectPlane | src/math_extended.rs / Ray::intersect_plane | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsPlane | src/math_ops.rs / Ray::intersects_plane | 部分 | Native f32/checked; exact JS edges unverified |
| intersectBox | src/math_extended.rs / Ray::intersect_box | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_ops.rs / Ray::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| intersectTriangle | src/math_extended.rs / Ray::intersect_triangle | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_ops.rs / Ray::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Ray native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| clone | Ray native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| origin | src/math_extended.rs / Ray::origin | 已实现 | Native public field |
| direction | src/math_extended.rs / Ray::direction | 已实现 | Native public field |

## Sphere

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Sphere.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Sphere::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Sphere::set | 部分 | Native f32/checked; exact JS edges unverified |
| setFromPoints | src/math_ops.rs / Sphere::set_from_points | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Sphere native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| isEmpty | src/math_extended.rs / Sphere::is_empty | 部分 | Native f32/checked; exact JS edges unverified |
| makeEmpty | src/math_ops.rs / Sphere::make_empty | 部分 | Native f32/checked; exact JS edges unverified |
| containsPoint | src/math_extended.rs / Sphere::contains_point | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToPoint | src/math_ops.rs / Sphere::distance_to_point | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsSphere | src/math_extended.rs / Sphere::intersects_sphere | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_ops.rs / Sphere::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsPlane | src/math_ops.rs / Sphere::intersects_plane | 部分 | Native f32/checked; exact JS edges unverified |
| clampPoint | src/math_ops.rs / Sphere::clamp_point | 部分 | Native f32/checked; exact JS edges unverified |
| getBoundingBox | src/math_extended.rs / Sphere::bounding_box | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_ops.rs / Sphere::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| translate | src/math_ops.rs / Sphere::translate | 部分 | Native f32/checked; exact JS edges unverified |
| expandByPoint | src/math_ops.rs / Sphere::expand_by_point | 部分 | Native f32/checked; exact JS edges unverified |
| union | src/math_ops.rs / Sphere::union | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Sphere native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| clone | Sphere native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| toJSON | src/math_foundations.rs / Sphere::to_three_json | 部分 | r188 record shape; finite native values, no null sentinel |
| fromJSON | src/math_foundations.rs / Sphere::from_three_json / set_from_three_json | 部分 | 4096-byte bounded JSON, exact vector arity, finite f32, transactional update |
| isSphere | Rust static type Sphere | 部分 | Static type replaces JS runtime marker |
| center | src/math_extended.rs / Sphere::center | 已实现 | Native public field |
| radius | src/math_extended.rs / Sphere::radius | 已实现 | Native public field |

## Spherical

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Spherical.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_ops.rs / Spherical::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Spherical::set | 部分 | Native f32/checked; exact JS edges unverified |
| copy | Spherical native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| makeSafe | src/math_ops.rs / Spherical::make_safe | 部分 | Native f32/checked; exact JS edges unverified |
| setFromVector3 | src/math_ops.rs / Spherical::set_from_vector3 | 部分 | Native f32/checked; exact JS edges unverified |
| setFromCartesianCoords | src/math_ops.rs / Spherical::set_from_vector3 | 部分 | Explicit Vector3 value adapter |
| clone | Spherical native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| radius | src/math_extended.rs / Spherical::radius | 已实现 | Native public field |
| phi | src/math_extended.rs / Spherical::phi | 已实现 | Native public field |
| theta | src/math_extended.rs / Spherical::theta | 已实现 | Native public field |

## SphericalHarmonics3

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/SphericalHarmonics3.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_ops.rs / SphericalHarmonics3::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / SphericalHarmonics3::set | 部分 | Native f32/checked; exact JS edges unverified |
| zero | src/math_ops.rs / SphericalHarmonics3::zero | 部分 | Native f32/checked; exact JS edges unverified |
| getAt | src/math_extended.rs / SphericalHarmonics3::get_at | 部分 | Native f32/checked; exact JS edges unverified |
| getIrradianceAt | src/math_ops.rs / SphericalHarmonics3::irradiance_at | 部分 | Native f32/checked; exact JS edges unverified |
| add | src/math_ops.rs / SphericalHarmonics3::add | 部分 | Native f32/checked; exact JS edges unverified |
| addScaledSH | src/math_ops.rs / SphericalHarmonics3::add_scaled | 部分 | Native f32/checked; exact JS edges unverified |
| scale | src/math_ops.rs / SphericalHarmonics3::scale | 部分 | Native f32/checked; exact JS edges unverified |
| lerp | src/math_ops.rs / SphericalHarmonics3::lerp | 部分 | Native f32/checked; exact JS edges unverified |
| equals | SphericalHarmonics3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | SphericalHarmonics3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| clone | SphericalHarmonics3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| fromArray | src/math_ops.rs / SphericalHarmonics3::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math_ops.rs / SphericalHarmonics3::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| getBasisAt | src/math_ops.rs / SphericalHarmonics3::basis_at | 部分 | Native f32/checked; exact JS edges unverified |
| isSphericalHarmonics3 | Rust static type SphericalHarmonics3 | 部分 | Static type replaces JS runtime marker |
| coefficients | src/math_extended.rs / SphericalHarmonics3::coefficients | 已实现 | Native public field |

## Triangle

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Triangle.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Triangle::new | 部分 | Native f32/checked; exact JS edges unverified |
| getNormal | src/math_extended.rs / Triangle::normal | 部分 | Native f32/checked; exact JS edges unverified |
| getBarycoord | src/math_extended.rs / Triangle::barycentric | 部分 | Native f32/checked; exact JS edges unverified |
| containsPoint | src/math_ops.rs / Triangle::contains_point | 部分 | Native f32/checked; exact JS edges unverified |
| getInterpolation | src/math_adapters.rs / Triangle::interpolate_vector3 | 部分 | Native f32/checked; exact JS edges unverified |
| getInterpolatedAttribute | src/math_adapters.rs / Triangle::interpolate_attribute | 部分 | Native f32/checked; exact JS edges unverified |
| isFrontFacing | src/math_ops.rs / Triangle::is_front_facing | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_ops.rs / Triangle::set | 部分 | Native f32/checked; exact JS edges unverified |
| setFromPointsAndIndices | src/math_ops.rs / Triangle::from_points_and_indices | 部分 | Checked value constructor; no chained setter |
| setFromAttributeAndIndices | src/math_foundations.rs / Triangle::set_from_attribute_and_indices | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Triangle native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | Triangle native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| getArea | src/math_extended.rs / Triangle::area | 部分 | Native f32/checked; exact JS edges unverified |
| getMidpoint | src/math_extended.rs / Triangle::midpoint | 部分 | Native f32/checked; exact JS edges unverified |
| getPlane | src/math_ops.rs / Triangle::plane | 部分 | Native f32/checked; exact JS edges unverified |
| intersectsBox | src/math_ops.rs / Triangle::intersects_box | 部分 | Native f32/checked; exact JS edges unverified |
| closestPointToPoint | src/math_ops.rs / Triangle::closest_point | 部分 | Native f32/checked; exact JS edges unverified |
| equals | Triangle native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| a | src/math_extended.rs / Triangle::a | 已实现 | Native public field |
| b | src/math_extended.rs / Triangle::b | 已实现 | Native public field |
| c | src/math_extended.rs / Triangle::c | 已实现 | Native public field |

## Vector2

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Vector2.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math.rs / Vector2::new | 部分 | Native f32/checked; exact JS edges unverified |
| width | src/vector_ops.rs / Vector2::width | 部分 | Native f32/checked; exact JS edges unverified |
| height | src/vector_ops.rs / Vector2::height | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math.rs / Vector2::set | 部分 | Native f32/checked; exact JS edges unverified |
| setScalar | src/vector_ops.rs / Vector2::set_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| setX | src/vector_ops.rs / Vector2::set_x | 部分 | Native f32/checked; exact JS edges unverified |
| setY | src/vector_ops.rs / Vector2::set_y | 部分 | Native f32/checked; exact JS edges unverified |
| setComponent | src/vector_ops.rs / Vector2::set_component | 部分 | Native f32/checked; exact JS edges unverified |
| getComponent | src/vector_ops.rs / Vector2::get_component | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Vector2 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | src/vector_ops.rs / Vector2::copy_from | 部分 | Native f32/checked; exact JS edges unverified |
| add | src/vector_ops.rs / Vector2::add_mut | 部分 | Native f32/checked; exact JS edges unverified |
| addScalar | src/vector_ops.rs / Vector2::add_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| addVectors | src/vector_ops.rs / Vector2::add_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| addScaledVector | src/vector_ops.rs / Vector2::add_scaled_vector | 部分 | Native f32/checked; exact JS edges unverified |
| sub | src/vector_ops.rs / Vector2::sub_mut | 部分 | Native f32/checked; exact JS edges unverified |
| subScalar | src/vector_ops.rs / Vector2::sub_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| subVectors | src/vector_ops.rs / Vector2::sub_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| multiply | src/vector_ops.rs / Vector2::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyScalar | src/vector_ops.rs / Vector2::multiply_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| divide | src/vector_ops.rs / Vector2::divide | 部分 | Native f32/checked; exact JS edges unverified |
| divideScalar | src/vector_ops.rs / Vector2::divide_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix3 | src/vector_ops.rs / Vector2::apply_matrix3 | 部分 | Native f32/checked; exact JS edges unverified |
| min | src/vector_ops.rs / Vector2::min | 部分 | Native f32/checked; exact JS edges unverified |
| max | src/vector_ops.rs / Vector2::max | 部分 | Native f32/checked; exact JS edges unverified |
| clamp | src/vector_ops.rs / Vector2::clamp | 部分 | Native f32/checked; exact JS edges unverified |
| clampScalar | src/vector_ops.rs / Vector2::clamp_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| clampLength | src/vector_ops.rs / Vector2::clamp_length | 部分 | Native f32/checked; exact JS edges unverified |
| floor | src/vector_ops.rs / Vector2::floor | 部分 | Native f32/checked; exact JS edges unverified |
| ceil | src/vector_ops.rs / Vector2::ceil | 部分 | Native f32/checked; exact JS edges unverified |
| round | src/vector_ops.rs / Vector2::round | 部分 | Native f32/checked; exact JS edges unverified |
| roundToZero | src/vector_ops.rs / Vector2::round_to_zero | 部分 | Native f32/checked; exact JS edges unverified |
| negate | src/vector_ops.rs / Vector2::negate | 部分 | Native f32/checked; exact JS edges unverified |
| dot | src/math_extended.rs / Vector2::dot | 部分 | Native f32/checked; exact JS edges unverified |
| cross | src/vector_ops.rs / Vector2::cross | 部分 | Native f32/checked; exact JS edges unverified |
| lengthSq | src/vector_ops.rs / Vector2::length_sq | 部分 | Native f32/checked; exact JS edges unverified |
| length | src/math_extended.rs / Vector2::length | 部分 | Native f32/checked; exact JS edges unverified |
| manhattanLength | src/vector_ops.rs / Vector2::manhattan_length | 部分 | Native f32/checked; exact JS edges unverified |
| normalize | src/vector_ops.rs / Vector2::normalize | 部分 | Native f32/checked; exact JS edges unverified |
| angle | src/vector_ops.rs / Vector2::angle | 部分 | Native f32/checked; exact JS edges unverified |
| angleTo | src/vector_ops.rs / Vector2::angle_to | 部分 | Native f32/checked; exact JS edges unverified |
| distanceTo | src/math_extended.rs / Vector2::distance_to | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToSquared | src/vector_ops.rs / Vector2::distance_to_squared | 部分 | Native f32/checked; exact JS edges unverified |
| manhattanDistanceTo | src/vector_ops.rs / Vector2::manhattan_distance_to | 部分 | Native f32/checked; exact JS edges unverified |
| setLength | src/vector_ops.rs / Vector2::set_length | 部分 | Native f32/checked; exact JS edges unverified |
| lerp | src/math_extended.rs / Vector2::lerp | 部分 | Native f32/checked; exact JS edges unverified |
| lerpVectors | src/vector_ops.rs / Vector2::lerp_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| equals | src/vector_ops.rs / Vector2::equals | 部分 | Native f32/checked; exact JS edges unverified |
| fromArray | src/vector_ops.rs / Vector2::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/vector_ops.rs / Vector2::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| fromBufferAttribute | src/math_adapters.rs / Vector2::from_buffer_attribute | 部分 | Typed checked normalized reads |
| rotateAround | src/vector_ops.rs / Vector2::rotate_around | 部分 | Native f32/checked; exact JS edges unverified |
| random | src/vector_ops.rs / Vector2::random | 部分 | Native f32/checked; exact JS edges unverified |
| x | src/math.rs / Vector2::x | 已实现 | Native public field |
| y | src/math.rs / Vector2::y | 已实现 | Native public field |

## Vector3

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Vector3.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math.rs / Vector3::new | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math.rs / Vector3::set | 部分 | Native f32/checked; exact JS edges unverified |
| setScalar | src/vector_ops.rs / Vector3::set_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| setX | src/vector_ops.rs / Vector3::set_x | 部分 | Native f32/checked; exact JS edges unverified |
| setY | src/vector_ops.rs / Vector3::set_y | 部分 | Native f32/checked; exact JS edges unverified |
| setZ | src/vector_ops.rs / Vector3::set_z | 部分 | Native f32/checked; exact JS edges unverified |
| setComponent | src/vector_ops.rs / Vector3::set_component | 部分 | Native f32/checked; exact JS edges unverified |
| getComponent | src/vector_ops.rs / Vector3::get_component | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Vector3 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | src/vector_ops.rs / Vector3::copy_from | 部分 | Native f32/checked; exact JS edges unverified |
| add | src/vector_ops.rs / Vector3::add_mut | 部分 | Native f32/checked; exact JS edges unverified |
| addScalar | src/vector_ops.rs / Vector3::add_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| addVectors | src/vector_ops.rs / Vector3::add_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| addScaledVector | src/vector_ops.rs / Vector3::add_scaled_vector | 部分 | Native f32/checked; exact JS edges unverified |
| sub | src/vector_ops.rs / Vector3::sub_mut | 部分 | Native f32/checked; exact JS edges unverified |
| subScalar | src/vector_ops.rs / Vector3::sub_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| subVectors | src/vector_ops.rs / Vector3::sub_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| multiply | src/vector_ops.rs / Vector3::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyScalar | src/vector_ops.rs / Vector3::multiply_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyVectors | src/vector_ops.rs / Vector3::multiply_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| applyEuler | src/vector_ops.rs / Vector3::apply_euler | 部分 | Native f32/checked; exact JS edges unverified |
| applyAxisAngle | src/vector_ops.rs / Vector3::apply_axis_angle | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix3 | src/math_extended.rs / Vector3::apply_matrix3 | 部分 | Native f32/checked; exact JS edges unverified |
| applyNormalMatrix | src/vector_ops.rs / Vector3::apply_normal_matrix | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_extended.rs / Vector3::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| applyQuaternion | src/vector_ops.rs / Vector3::apply_quaternion | 部分 | Native f32/checked; exact JS edges unverified |
| project | src/vector_ops.rs / Vector3::project | 部分 | Native f32/checked; exact JS edges unverified |
| unproject | src/vector_ops.rs / Vector3::unproject | 部分 | Native f32/checked; exact JS edges unverified |
| transformDirection | src/vector_ops.rs / Vector3::transform_direction | 部分 | Native f32/checked; exact JS edges unverified |
| divide | src/vector_ops.rs / Vector3::divide | 部分 | Native f32/checked; exact JS edges unverified |
| divideScalar | src/vector_ops.rs / Vector3::divide_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| min | src/vector_ops.rs / Vector3::min | 部分 | Native f32/checked; exact JS edges unverified |
| max | src/vector_ops.rs / Vector3::max | 部分 | Native f32/checked; exact JS edges unverified |
| clamp | src/vector_ops.rs / Vector3::clamp | 部分 | Native f32/checked; exact JS edges unverified |
| clampScalar | src/vector_ops.rs / Vector3::clamp_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| clampLength | src/vector_ops.rs / Vector3::clamp_length | 部分 | Native f32/checked; exact JS edges unverified |
| floor | src/vector_ops.rs / Vector3::floor | 部分 | Native f32/checked; exact JS edges unverified |
| ceil | src/vector_ops.rs / Vector3::ceil | 部分 | Native f32/checked; exact JS edges unverified |
| round | src/vector_ops.rs / Vector3::round | 部分 | Native f32/checked; exact JS edges unverified |
| roundToZero | src/vector_ops.rs / Vector3::round_to_zero | 部分 | Native f32/checked; exact JS edges unverified |
| negate | src/vector_ops.rs / Vector3::negate | 部分 | Native f32/checked; exact JS edges unverified |
| dot | src/math.rs / Vector3::dot | 部分 | Native f32/checked; exact JS edges unverified |
| lengthSq | src/vector_ops.rs / Vector3::length_sq | 部分 | Native f32/checked; exact JS edges unverified |
| length | src/math.rs / Vector3::length | 部分 | Native f32/checked; exact JS edges unverified |
| manhattanLength | src/vector_ops.rs / Vector3::manhattan_length | 部分 | Native f32/checked; exact JS edges unverified |
| normalize | src/vector_ops.rs / Vector3::normalize | 部分 | Native f32/checked; exact JS edges unverified |
| setLength | src/vector_ops.rs / Vector3::set_length | 部分 | Native f32/checked; exact JS edges unverified |
| lerp | src/math_extended.rs / Vector3::lerp | 部分 | Native f32/checked; exact JS edges unverified |
| lerpVectors | src/vector_ops.rs / Vector3::lerp_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| cross | src/math.rs / Vector3::cross | 部分 | Native f32/checked; exact JS edges unverified |
| crossVectors | src/vector_ops.rs / Vector3::cross_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| projectOnVector | src/vector_ops.rs / Vector3::project_on_vector | 部分 | Native f32/checked; exact JS edges unverified |
| projectOnPlane | src/vector_ops.rs / Vector3::project_on_plane | 部分 | Native f32/checked; exact JS edges unverified |
| reflect | src/math_extended.rs / Vector3::reflect | 部分 | Native f32/checked; exact JS edges unverified |
| angleTo | src/vector_ops.rs / Vector3::angle_to | 部分 | Native f32/checked; exact JS edges unverified |
| distanceTo | src/math_extended.rs / Vector3::distance_to | 部分 | Native f32/checked; exact JS edges unverified |
| distanceToSquared | src/vector_ops.rs / Vector3::distance_to_squared | 部分 | Native f32/checked; exact JS edges unverified |
| manhattanDistanceTo | src/vector_ops.rs / Vector3::manhattan_distance_to | 部分 | Native f32/checked; exact JS edges unverified |
| setFromSpherical | src/vector_ops.rs / Vector3::set_from_spherical | 部分 | Native f32/checked; exact JS edges unverified |
| setFromSphericalCoords | src/vector_ops.rs / Vector3::set_from_spherical_coords | 部分 | Native f32/checked; exact JS edges unverified |
| setFromCylindrical | src/vector_ops.rs / Vector3::set_from_cylindrical | 部分 | Native f32/checked; exact JS edges unverified |
| setFromCylindricalCoords | src/vector_ops.rs / Vector3::set_from_cylindrical_coords | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrixPosition | src/vector_ops.rs / Vector3::set_from_matrix_position | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrixScale | src/vector_ops.rs / Vector3::set_from_matrix_scale | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrixColumn | src/vector_ops.rs / Vector3::set_from_matrix_column | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrix3Column | src/vector_ops.rs / Vector3::set_from_matrix3_column | 部分 | Native f32/checked; exact JS edges unverified |
| setFromEuler | src/math_adapters.rs / Vector3::set_from_euler | 部分 | Native f32/checked; exact JS edges unverified |
| setFromColor | src/math_adapters.rs / Vector3::set_from_color | 部分 | Native f32/checked; exact JS edges unverified |
| equals | src/vector_ops.rs / Vector3::equals | 部分 | Native f32/checked; exact JS edges unverified |
| fromArray | src/vector_ops.rs / Vector3::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math.rs / Vector3::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| fromBufferAttribute | src/math_adapters.rs / Vector3::from_buffer_attribute | 部分 | Typed checked normalized reads |
| random | src/vector_ops.rs / Vector3::random | 部分 | Native f32/checked; exact JS edges unverified |
| randomDirection | src/vector_ops.rs / Vector3::random_direction | 部分 | Native f32/checked; exact JS edges unverified |
| x | src/math.rs / Vector3::x | 已实现 | Native public field |
| y | src/math.rs / Vector3::y | 已实现 | Native public field |
| z | src/math.rs / Vector3::z | 已实现 | Native public field |

## Vector4

[r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/Vector4.js)

| Direct symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| constructor | src/math_extended.rs / Vector4::new | 部分 | Native f32/checked; exact JS edges unverified |
| width | src/vector_ops.rs / Vector4::width | 部分 | Native f32/checked; exact JS edges unverified |
| height | src/vector_ops.rs / Vector4::height | 部分 | Native f32/checked; exact JS edges unverified |
| set | src/math_extended.rs / Vector4::set | 部分 | Native f32/checked; exact JS edges unverified |
| setScalar | src/vector_ops.rs / Vector4::set_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| setX | src/vector_ops.rs / Vector4::set_x | 部分 | Native f32/checked; exact JS edges unverified |
| setY | src/vector_ops.rs / Vector4::set_y | 部分 | Native f32/checked; exact JS edges unverified |
| setZ | src/vector_ops.rs / Vector4::set_z | 部分 | Native f32/checked; exact JS edges unverified |
| setW | src/vector_ops.rs / Vector4::set_w | 部分 | Native f32/checked; exact JS edges unverified |
| setComponent | src/vector_ops.rs / Vector4::set_component | 部分 | Native f32/checked; exact JS edges unverified |
| getComponent | src/vector_ops.rs / Vector4::get_component | 部分 | Native f32/checked; exact JS edges unverified |
| clone | Vector4 native value semantics | 部分 | Rust ownership/trait or explicit assignment adaptation; not JS chaining |
| copy | src/vector_ops.rs / Vector4::copy_from | 部分 | Native f32/checked; exact JS edges unverified |
| add | src/vector_ops.rs / Vector4::add_mut | 部分 | Native f32/checked; exact JS edges unverified |
| addScalar | src/vector_ops.rs / Vector4::add_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| addVectors | src/vector_ops.rs / Vector4::add_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| addScaledVector | src/vector_ops.rs / Vector4::add_scaled_vector | 部分 | Native f32/checked; exact JS edges unverified |
| sub | src/vector_ops.rs / Vector4::sub_mut | 部分 | Native f32/checked; exact JS edges unverified |
| subScalar | src/vector_ops.rs / Vector4::sub_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| subVectors | src/vector_ops.rs / Vector4::sub_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| multiply | src/vector_ops.rs / Vector4::multiply | 部分 | Native f32/checked; exact JS edges unverified |
| multiplyScalar | src/vector_ops.rs / Vector4::multiply_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| applyMatrix4 | src/math_extended.rs / Vector4::apply_matrix4 | 部分 | Native f32/checked; exact JS edges unverified |
| divide | src/vector_ops.rs / Vector4::divide | 部分 | Native f32/checked; exact JS edges unverified |
| divideScalar | src/vector_ops.rs / Vector4::divide_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| setAxisAngleFromQuaternion | src/vector_ops.rs / Vector4::set_axis_angle_from_quaternion | 部分 | Native f32/checked; exact JS edges unverified |
| setAxisAngleFromRotationMatrix | src/vector_ops.rs / Vector4::set_axis_angle_from_rotation_matrix | 部分 | Native f32/checked; exact JS edges unverified |
| setFromMatrixPosition | src/math_foundations.rs / Vector4::set_from_matrix_position | 部分 | Native f32/checked; exact JS edges unverified |
| min | src/vector_ops.rs / Vector4::min | 部分 | Native f32/checked; exact JS edges unverified |
| max | src/vector_ops.rs / Vector4::max | 部分 | Native f32/checked; exact JS edges unverified |
| clamp | src/vector_ops.rs / Vector4::clamp | 部分 | Native f32/checked; exact JS edges unverified |
| clampScalar | src/vector_ops.rs / Vector4::clamp_scalar | 部分 | Native f32/checked; exact JS edges unverified |
| clampLength | src/vector_ops.rs / Vector4::clamp_length | 部分 | Native f32/checked; exact JS edges unverified |
| floor | src/vector_ops.rs / Vector4::floor | 部分 | Native f32/checked; exact JS edges unverified |
| ceil | src/vector_ops.rs / Vector4::ceil | 部分 | Native f32/checked; exact JS edges unverified |
| round | src/vector_ops.rs / Vector4::round | 部分 | Native f32/checked; exact JS edges unverified |
| roundToZero | src/vector_ops.rs / Vector4::round_to_zero | 部分 | Native f32/checked; exact JS edges unverified |
| negate | src/vector_ops.rs / Vector4::negate | 部分 | Native f32/checked; exact JS edges unverified |
| dot | src/math_extended.rs / Vector4::dot | 部分 | Native f32/checked; exact JS edges unverified |
| lengthSq | src/vector_ops.rs / Vector4::length_sq | 部分 | Native f32/checked; exact JS edges unverified |
| length | src/math_extended.rs / Vector4::length | 部分 | Native f32/checked; exact JS edges unverified |
| manhattanLength | src/vector_ops.rs / Vector4::manhattan_length | 部分 | Native f32/checked; exact JS edges unverified |
| normalize | src/vector_ops.rs / Vector4::normalize | 部分 | Native f32/checked; exact JS edges unverified |
| setLength | src/vector_ops.rs / Vector4::set_length | 部分 | Native f32/checked; exact JS edges unverified |
| lerp | src/math_extended.rs / Vector4::lerp | 部分 | Native f32/checked; exact JS edges unverified |
| lerpVectors | src/vector_ops.rs / Vector4::lerp_vectors | 部分 | Native f32/checked; exact JS edges unverified |
| equals | src/vector_ops.rs / Vector4::equals | 部分 | Native f32/checked; exact JS edges unverified |
| fromArray | src/vector_ops.rs / Vector4::from_array | 部分 | Native f32/checked; exact JS edges unverified |
| toArray | src/math_extended.rs / Vector4::to_array | 部分 | Native f32/checked; exact JS edges unverified |
| fromBufferAttribute | src/math_adapters.rs / Vector4::from_buffer_attribute | 部分 | Typed checked normalized reads |
| random | src/vector_ops.rs / Vector4::random | 部分 | Native f32/checked; exact JS edges unverified |
| x | src/math_extended.rs / Vector4::x | 已实现 | Native public field |
| y | src/math_extended.rs / Vector4::y | 已实现 | Native public field |
| z | src/math_extended.rs / Vector4::z | 已实现 | Native public field |
| w | src/math_extended.rs / Vector4::w | 已实现 | Native public field |
