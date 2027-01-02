# MathUtils 逐符号对照

Source: [r188 src/math/MathUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/MathUtils.js).

| r188 symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| DEG2RAD / RAD2DEG | src/math_foundations.rs / MathUtils::{DEG2RAD,RAD2DEG} | 已实现 | f64 constants |
| generateUUID | src/arena.rs, src/three_json.rs / NodeId, static record IDs | 部分 | native generational identity and deterministic record identifiers, not global random JS UUID generator |
| clamp | src/math_extended.rs / MathUtils::clamp | 部分 | f32 native numeric semantics, not JS NaN behavior |
| euclideanModulo | src/math_extended.rs / MathUtils::euclidean_modulo | 部分 | f32 rem_euclid, positive modulus ordinary use |
| mapLinear | src/math_ops.rs / MathUtils::map_linear | 部分 | checked degenerate interval |
| inverseLerp | src/math_extended.rs / MathUtils::inverse_lerp | 已实现 | ordinary f32 calculation |
| lerp | src/math_extended.rs / MathUtils::lerp | 已实现 | ordinary f32 calculation |
| damp | src/math_extended.rs / MathUtils::damp | 已实现 | exponential interpolation |
| pingpong | src/math_ops.rs / MathUtils::ping_pong | 部分 | checked finite positive length |
| smoothstep | src/math_extended.rs / MathUtils::smoothstep | 已实现 | ordinary f32 interpolation domain |
| smootherstep | src/math_extended.rs / MathUtils::smootherstep | 已实现 | ordinary f32 interpolation domain |
| randInt | src/math_foundations.rs / R188SeededRandom::rand_int | 部分 | caller-owned deterministic generator, inclusive i32 range; not global Math.random |
| randFloat | src/math_foundations.rs / R188SeededRandom::rand_float | 部分 | caller-owned generator, finite range |
| randFloatSpread | src/math_foundations.rs / R188SeededRandom::rand_float_spread | 部分 | caller-owned generator, finite nonnegative range |
| seededRandom | src/math_foundations.rs / R188SeededRandom::next_f64 / reseed | 已实现 | Mulberry32 wrapping 32-bit state, default 1234567, caller-owned rather than module-global; non-cryptographic modeling sampling |
| degToRad | src/math_extended.rs / MathUtils::deg_to_rad | 已实现 | native f32 conversion |
| radToDeg | src/math_extended.rs / MathUtils::rad_to_deg | 已实现 | native f32 conversion |
| isPowerOfTwo | src/math_extended.rs / MathUtils::is_power_of_two | 已实现 | u32 domain |
| ceilPowerOfTwo | src/math_extended.rs / MathUtils::ceil_power_of_two | 部分 | checked u32 overflow |
| floorPowerOfTwo | src/math_ops.rs / MathUtils::floor_power_of_two | 部分 | checked u32 zero |
| setQuaternionFromProperEuler | src/math_foundations.rs / MathUtils::set_quaternion_from_proper_euler / quaternion_from_proper_euler | 已实现 | all six proper repeated-axis orders, upstream half-angle formula, finite native inputs; independent of Tait-Bryan EulerOrder |
| normalize / denormalize | src/attributes.rs / AttributeScalar::encode / decode | 部分 | typed normalized scalar conversion, rejects out-of-range rather than JS coercion |
| getNormalizationScale (internal) | src/attributes.rs / AttributeScalar integer implementation | 部分 | typed integer scale in encode/decode, no JS constructor introspection |

No modifications to Matrix4.lookAt or local geometry repair. No cloud tests. This table does not imply complete math class audit.
