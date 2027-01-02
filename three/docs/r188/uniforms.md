# UniformsUtils: ordinary typed uniform foundations

Source: [r188 src/renderers/shaders/UniformsUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/renderers/shaders/UniformsUtils.js).

| r188 symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| cloneUniforms | src/runtime.rs / UniformsUtils::clone_uniforms | 部分 | typed CPU value copy, independent texture wrapper/shared Source, arrays copied; arbitrary JS property metadata and render-target ownership absent |
| mergeUniforms | src/runtime.rs / UniformsUtils::merge_uniforms | 部分 | complete later definition overrides, final values copied; native bounds |
| cloneUniformsGroups | src/runtime.rs / UniformsUtils::clone_uniforms_groups | 部分 | fresh typed native groups with new versions; nested arbitrary JS uniform arrays not represented |
| UniformsUtils.clone | src/runtime.rs / UniformsUtils::clone_uniforms | 部分 | Rust named method |
| UniformsUtils.merge | src/runtime.rs / UniformsUtils::merge_uniforms | 部分 | Rust named method |
| getUnlitUniformColorSpace | — | 后续门控 | renderer target/working color space selection; actual renderer not part of this stage |

No GPU uniform binding, renderer, render-target texture clone, shader execution or device access is claimed. No cloud tests.
