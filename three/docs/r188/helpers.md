# Core helpers: actual r188 direct contracts

Pinned ef8cc6431ec0caea30aa9326dcf5d55d83f77391. All 13 src/helpers files accounted for. Native helper constructors return ordinary owned Group/LineSegments rather than live renderer classes, and new explicit refresh adapters use the existing constructors. No new geometry algorithms, renderer behavior or cloud tests.

## [ArrowHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/ArrowHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs ArrowHelper::new; src/helper_state.rs ArrowHelperState::new / with_default_head | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| setDirection | src/helper_state.rs ArrowHelperState::set_direction | 部分 | Validated authored parameters; transactional rebuild; native wire-outline arrow |
| setLength | src/helper_state.rs ArrowHelperState::set_length | 部分 | Validated authored parameters; transactional rebuild; native wire-outline arrow |
| setColor | src/helper_state.rs ArrowHelperState::set_color | 部分 | Validated authored parameters; transactional rebuild; native wire-outline arrow |
| copy | Native Group / LineSegments / ArrowHelperState Clone | 部分 | Native owned value clone; no JS cross-object references |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| type | ArrowHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| line | src/helpers.rs ArrowHelper::new / ArrowHelperState::group | 部分 | Native ordinary line group; cone is outline shape, no stored component handles |
| cone | src/helpers.rs ArrowHelper::new / ArrowHelperState::group | 部分 | Native ordinary line group; cone is outline shape, no stored component handles |

## [AxesHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/AxesHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs AxesHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| setColors | src/helper_state.rs AxesHelper::set_colors / with_colors | 部分 | Three independent native axis lines, uniform color per axis |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| type | AxesHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |

## [Box3Helper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/Box3Helper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs Box3Helper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| updateMatrixWorld | ordinary Object3D / explicit helper refresh | 部分 | Live subclass matrix hook not implemented; native rebuild from authored inputs |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| box | Box3Helper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| type | Box3Helper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |

## [BoxHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/BoxHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs BoxHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| update | src/helper_state.rs BoxHelper::update | 部分 | Explicit caller refresh using existing constructor, no live binding; grouped refresh replaces children |
| setFromObject | src/helper_state.rs BoxHelper::from_scene_at / update_from_scene_at | 部分 | Scene/path world bounds snapshot |
| copy | Native Group / LineSegments / ArrowHelperState Clone | 部分 | Native owned value clone; no JS cross-object references |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| object | BoxHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| type | BoxHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| matrixAutoUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |

## [CameraHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/CameraHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs CameraHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| setColors | src/helpers.rs CameraHelper::new(color) | 部分 | One uniform frustum wire color only; separate cone/up/target/cross fields/geometry not implemented |
| update | src/helper_state.rs CameraHelper::update | 部分 | Explicit caller refresh using existing constructor, no live binding; grouped refresh replaces children |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| type | CameraHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| camera | CameraHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| matrix | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| matrixAutoUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| pointMap | src/helpers.rs generated ordinary line/group data | 部分 | Partial visual data; no separate mutable component/path or original point map |

## [DirectionalLightHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/DirectionalLightHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs DirectionalLightHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| update | src/helper_state.rs DirectionalLightHelper::update | 部分 | Explicit caller refresh using existing constructor, no live binding; grouped refresh replaces children |
| light | DirectionalLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| matrix | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| matrixAutoUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| color | DirectionalLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| type | DirectionalLightHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| lightPlane | src/helpers.rs generated ordinary line/group data | 部分 | Partial visual data; no separate mutable component/path or original point map |
| targetLine | src/helpers.rs generated ordinary line/group data | 部分 | Partial visual data; no separate mutable component/path or original point map |
| matrixWorldNeedsUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |

## [GridHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/GridHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs GridHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| type | GridHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |

## [HemisphereLightHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/HemisphereLightHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs HemisphereLightHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| update | src/helper_state.rs HemisphereLightHelper::update | 部分 | Explicit caller refresh using existing constructor, no live binding; grouped refresh replaces children |
| light | HemisphereLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| matrix | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| matrixAutoUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| color | HemisphereLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| type | HemisphereLightHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| material | src/helpers.rs generated ordinary line/group data | 部分 | Partial visual data; no separate mutable component/path or original point map |
| matrixWorldNeedsUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |

## [PlaneHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/PlaneHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs PlaneHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| updateMatrixWorld | ordinary Object3D / explicit helper refresh | 部分 | Live subclass matrix hook not implemented; native rebuild from authored inputs |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| type | PlaneHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| plane | PlaneHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| size | PlaneHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |

## [PointLightHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/PointLightHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs PointLightHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| update | src/helper_state.rs PointLightHelper::update | 部分 | Explicit caller refresh using existing constructor, no live binding; grouped refresh replaces children |
| light | PointLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| color | PointLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| type | PointLightHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| matrix | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| matrixAutoUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| matrixWorldNeedsUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |

## [PolarGridHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/PolarGridHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs PolarGridHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| type | PolarGridHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |

## [SkeletonHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/SkeletonHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | — | 后续门控 | Skeleton/animation stage, not started |
| updateMatrixWorld | — | 后续门控 | Skeleton/animation stage, not started |
| setColors | — | 后续门控 | Skeleton/animation stage, not started |
| dispose | — | 后续门控 | Skeleton/animation stage, not started |
| if | — | 后续门控 | Skeleton/animation stage, not started |
| for | — | 后续门控 | Skeleton/animation stage, not started |
| isSkeletonHelper | — | 后续门控 | Skeleton/animation stage, not started |
| type | — | 后续门控 | Skeleton/animation stage, not started |
| root | — | 后续门控 | Skeleton/animation stage, not started |
| bones | — | 后续门控 | Skeleton/animation stage, not started |
| matrix | — | 后续门控 | Skeleton/animation stage, not started |
| matrixAutoUpdate | — | 后续门控 | Skeleton/animation stage, not started |

## [SpotLightHelper](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/helpers/SpotLightHelper.js)

| Direct symbol | Native route | Status | Detail |
|---|---|---|---|
| constructor | src/helpers.rs SpotLightHelper::new | 部分 | Ordinary Group/LineSegments construction; topology/native color differs from renderer helper |
| dispose | Rust ownership | 部分 | No GPU resources in static helper, no JS disposal lifecycle |
| update | src/helper_state.rs SpotLightHelper::update | 部分 | Explicit caller refresh using existing constructor, no live binding; grouped refresh replaces children |
| light | SpotLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| matrixAutoUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |
| color | SpotLightHelper::new / explicit helper refresh input | 部分 | Caller supplies parameters, not persistent live object reference |
| type | SpotLightHelper construction function / ordinary Node type | 部分 | No stored specialized runtime JS flag |
| cone | src/helpers.rs generated ordinary line/group data | 部分 | Partial visual data; no separate mutable component/path or original point map |
| matrixWorldNeedsUpdate | Native ordinary Object3D root / generated world-space geometry | 部分 | Existing Object3D state belongs to caller; no helper-specific live sync flag |

## Ordinary addon helpers

| Source symbol | Native | Status |
|---|---|---|
| VertexNormalsHelper constructor/update/dispose | src/helpers.rs new / update; Rust ownership | 部分 |
| VertexTangentsHelper constructor/update/dispose | src/helpers.rs new / update; Rust ownership | 部分 |
| OctreeHelper / RectAreaLightHelper | src/debug_helpers.rs, [direct audit](debug-helpers.md) | 部分 |
| LightProbeHelper | deprecated r188, does not render; native authored SH data separate | 后续门控 |
| LightProbeGridHelper / LightProbeGridHelperWebGL | static LightProbeGrid data; no renderer helper | 后续门控 |
| AnimationPathHelper / SkeletonHelper | #184 gated | 后续门控 |
| TextureHelper / TextureHelperGPU / ViewHelper / RapierHelper | renderer/platform/physics-specific behavior not implemented in this static scope | 后续门控 |
