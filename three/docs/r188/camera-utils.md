# CameraUtils ordinary static addon

Pinned source: [r188 examples/jsm/utils/CameraUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/CameraUtils.js).

| Symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| frameCorners | src/camera_utils.rs / CameraUtils::frame_corners | 部分 | off-axis projection and inverse, rotation from rectangle basis, optional conservative FOV estimate; native explicit clip range; malformed rectangles/manual or pivoted non-unit-scale camera rejected; parentless camera |

No renderer or device required. No cloud tests or Matrix4.lookAt/view migration. Exact numerical comparison and unusual display/transform cases left to local maintainer.
