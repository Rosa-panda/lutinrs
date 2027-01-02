# ColorManagement / ordinary Extras direct source audit

Pinned source: r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391.
This is a source-only static data/API audit, not numeric or renderer parity.

| Source / symbol | Native source / contract | Status |
|---|---|---|
| [ColorManagement.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/math/ColorManagement.js) enabled | Native explicit conversion; no process-global switch | 部分 |
| workingColorSpace | src/math.rs Color linear sRGB fixed native convention | 部分 |
| spaces | src/math_extended.rs ColorSpace closed enum + src/math_foundations.rs ColorSpaceInfo | 部分 |
| convert | src/math_extended.rs ColorManagement::convert | 部分: explicit f32 transfer/matrix; not numeric parity |
| workingToColorSpace | convert with explicit LinearSrgb source | 部分: explicit call |
| colorSpaceToWorking | convert with explicit LinearSrgb target | 部分: explicit call |
| getPrimaries | math_foundations.rs ColorManagement::get_primaries | 已实现: native Rec709 and r188 addon P3 |
| getTransfer | math_foundations.rs ColorManagement::get_transfer | 已实现: typed linear/sRGB including NoColorSpace |
| getLuminanceCoefficients | math_foundations.rs ColorManagement::get_luminance_coefficients | 已实现: linear RGB coefficient metadata |
| define | No mutable custom color-space registration | 缺失: native closed enum; custom matrix/transfer contracts future |
| getToneMappingMode | Existing src/tone_mapping.rs chooses tone mapping independently | 部分: color-space output configuration not implemented |
| SRGBToLinear / LinearToSRGB | src/utils.rs ImageUtils::srgb_to_linear / linear_to_srgb; math_extended.rs ColorManagement conversion | 部分: unit-bounded public scalar helpers and native f32 |
| examples/jsm/math/ColorSpaces.js DisplayP3ColorSpaceImpl / LinearDisplayP3ColorSpaceImpl | math_foundations.rs ColorSpaceInfo (primaries, white point, transfer, luminance) and math_extended.rs conversion | 部分: no dynamic registry/render-output config |
| examples/jsm/math/ColorSpaces.js LinearRec2020ColorSpaceImpl | no native Rec2020 enum | 缺失: color transform/visual accuracy assigned locally |
| [DataUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/DataUtils.js) toHalfFloat / fromHalfFloat | src/utils.rs DataUtils::{to_half_float,from_half_float,to_half_float_ieee} | 部分: native round and finite saturation policy, not JS bitwise comparison |
| ImageUtils.js sRGBToLinear | utils.rs ImageUtils::srgb8_to_linear, srgb_to_linear | 部分: explicit bytes/channels instead of image DOM |
| ImageUtils.js getDataURL | asset-worker static export/codec work; DOM canvas contract not applicable | 部分: no browser DOM adapter |
| TextureUtils.js contain / cover / fill | utils.rs TextureUtils::{contain,cover,fill}, TextureFit | 部分: pure UV fit data returned instead of JS texture mutation |
| TextureUtils.js getByteLength | utils.rs TextureUtils::get_byte_length | 部分: typed TextureLayout and checked size |
| extras/core/Interpolations.js CatmullRom / QuadraticBezier / CubicBezier | [curves.md](curves.md) concrete curve evaluators; no standalone scalar exports | 部分: actual exports checked, numerical parity belongs to local geometry work |
| extras/ShapeUtils.js area / isClockWise / triangulateShape | src/utils.rs ShapeUtils | 部分: finite/bounded native; triangulation local geometry parity |
| extras/Earcut.js, extras/lib/earcut.js | src/shape_earcut_r188.rs | 本地专项: exact geometry/topology delegated |
| extras/BackgroundBlurGenerator.js / CubeMapGenerator.js / PMREMGenerator.js | no renderer parity asserted | 本地专项 / 后续门控 |
| extras/Controls.js | platform controls not implemented by this static model audit | 后续门控 |

No renderer/GPU state or global color context was introduced. Primary and luminance metadata for native P3 follows [pinned r188 ColorSpaces.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/ColorSpaces.js), not an inferred coefficient set.
