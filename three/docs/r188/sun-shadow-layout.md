# SunLight / SunLightShadow static cascade layout

Pinned [r188 SunLightShadow.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/SunLightShadow.js)
and [SunLight.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/SunLight.js).

| Source contract | Native | Status |
|---|---|---|
| SunLight constructor / copy / toJSON / dispose | No SunLight renderer object or actual cascade map | 后续门控 |
| SunLightShadow constructor | src/sun_shadow_layout.rs SunShadowCascadeLayout::r188_default | 部分: fixed two-cascade layout, far500 / tile1024 / radius1 defaults |
| updateMatrices split and viewport preparation | SunShadowCascadeLayout::new | 部分: effective far clamp, uniform/log practical split, 10% fade overlap, guarded two horizontal atlas viewports, effective usable resolution |
| _cascadeSplits / _cascadeData | splits / cascades, SunShadowCascade selection and fit intervals | 部分: finite checked depth math, native f64 explicit layout |
| cameraNear / cameraFar bounds | explicit input, finite shadow far cap (allows infinite positive view far) | 部分 |
| getCamera / getMatrix / getFrustum | actual fitted shadow cameras not produced | 后续门控 |
| updateMatrices view-fit / light orientation / snap / caster extension | not part of this static module | 本地专项 / 后续门控 |
| SunLightNode actual shading and cascade blending | no GPU/renderer integration | 后续门控 |

Viewport fields are tile-space units, not normalized atlas UV. No shadow
texture allocation, shadow render, sampling, scene mutation or local
matrix/lookAt changes. No cloud compilation/tests.
