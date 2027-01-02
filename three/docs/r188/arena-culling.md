# Native snapshot frustum planning

Source: r188 [Object3D.frustumCulled](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Object3D.js)
and ordinary per-object renderer admission in WebGLRenderer projectObject.

| Source contract | Native mapping | Status |
|---|---|---|
| Object3D.frustumCulled | src/arena_culling.rs FrustumCullBounds::{Disabled,Unknown,WorldBox,WorldSphere}; ArenaWorldSnapshot::plan_frustum / plan_frustum_array | 部分: explicit per-entry callback policy uses caller-owned current conservative world bounds; no stored Object3D flag, no renderer integration |

The snapshot's preexisting ancestor visibility and per-entry layers are
preserved. A culled parent's bounds do not hide visible descendants. Finite
nonempty known box/sphere bounds are culled only when no supplied frustum
intersects; unknown/disabled/malformed/empty bounds are kept conservatively.
Return stable NodeIds in snapshot order. This does not compute geometry,
sprite, deformed or instance bounds, and does not claim draw-list/render
parity. No cloud compilation or tests.
