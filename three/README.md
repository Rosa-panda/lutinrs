# lutinrs-three

Dependency-free Rust procedural modeling and CPU preview. No Android bridge,
window, browser, GPU or external image codec. Coordinate system: right-handed
+Y up, local angles in radians, colors linear internally (hex input is sRGB).

## Package and API discovery

Cargo package **lutinrs-three**, Rust import **`lutinrs_three`**. See [API.md](API.md) and machine-readable [API.json](API.json) for source-declared public names, [ARCHITECTURE.md](ARCHITECTURE.md) for boundaries/platform expectations, and [llms.txt](llms.txt) for focused ordinary 3D navigation. No integration into the repository-wide `cargo api` index is included yet. The enlarged draft is source-only, not a verified complete Three.js implementation.

The package is pure std, intended for Rust 1.99 on Windows/Linux/macOS and native Android/iOS targets; no window/display/device integration is implied. The local team validates the current head. Historical c9b847c target checks do not certify later code.

## Coming from Three.js

In a Cargo project, depend on your checkout:

```toml
[dependencies]
lutinrs-three = { path = "../lutinrs/three" }
```

Complete `src/main.rs`:

```rust
use lutinrs_three::*;
use std::{error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let mut scene = Scene::new();
    let mut pose = Group::new();
    pose.name = "pose_a".into();
    pose.rotation.y = 0.35;
    let mut head = Mesh::new(
        SphereGeometry::new(0.5, 32, 16),
        MeshStandardMaterial {
            color: Color::hex(0xbc6133),
            roughness: 0.8,
            ..Default::default()
        },
    );
    head.name = "head".into();
    head.position.set(0.0, 1.2, 0.3); // relative to pose
    pose.add(head); // owned child; inherits pose transform
    scene.add(pose);
    fs::write("model.glb", export_glb(&scene)?)?;
    fs::write("model.png", render_four_views(&scene, 512, 512)?.to_png()?)?;
    Ok(())
}
```

The sheet is 1024×1024 (four independently fitted 512² views): front, right,
back, isometric in row order. For AA use `render_four_views_with_settings`
and `StudioSettings { antialias: true, ..Default::default() }`.
For an explicit `CameraNode`, use `render_camera_with_settings(&scene, &camera, 512, 512,
CameraRenderSettings { antialias: true, ..Default::default() })?.image`. The original
`render_camera` remains single-sample. AA uses a 2×2 supersampled raster, resolves
in display-linear space after transparency, and charges the enlarged raster against
work limits (1024² maximum square output with AA). The CPU preview prefilters HDR
radiance by roughness, with a working cube of up to 128 pixels per face edge and
separate clearcoat lookup. This is not a byte-identical GPU PMREM texture.

`Matrix4::look_at(eye, target, up)` returns orientation only. Use
`Matrix4::look_at_view` for the translated world-to-camera transform.

Names and constructor order follow Three.js where practical; methods
snake_case with doc aliases. Ownership is explicit: edit before insertion,
via `add`'s returned node, or `scene.find_named_mut("head")`.
No `Rc<RefCell<_>>` or cyclic parent pointers.

| Geometry | Key constructor differences |
| --- | --- |
| Box, Plane | `new` simple defaults; checked segmented constructor variants |
| Cylinder | top radius, bottom radius, height, radial/height segments, open_ended; false caps ends |
| Capsule | radius, length **excluding caps**, cap/radial segments |
| Torus | radius, tube, radial/tubular segments; XY plane; checked arc/angular options |
| RoundedBox | width, height, depth, intervals per curved edge, radius |
| Polyhedra | radius, detail; each original face yields `(detail + 1)²` triangles |

The solid `BufferGeometry` paths omit collapsed pole triangles. For the exact
r188 index grids, use `CapsuleGeometry::with_height_segments_typed` or
`LatheGeometry::try_new_typed`. For independent corners without an index, use
`RoundedBoxGeometry::try_new_typed` or the polyhedron's `to_typed()`.
Compare position, normal, UV and index arrays in order with Node 24:
`node three/tests/r188_parity.mjs --three-source <clean-r188-checkout>` from the
repository root. Include upstream `src` and `examples/jsm/geometries` in sparse checkouts.

See rustdoc for signatures/defaults; use `try_new` for untrusted parameters
and `new` for fixed known dimensions.

## Implemented

- All listed basic shapes: Box, Sphere, Cylinder, Cone, Capsule, Torus,
  TorusKnot, Plane, Circle, Ring, tetra/octa/icosa/dodecahedron, RoundedBox.
- `Path`/ `Shape`: lines, quadratic/cubic Bézier, circular arcs;
  `ExtrudeGeometry` with simple non-touching holes and outward bevels
  enabled by default. Complex self-intersections are not supported.
  Lathe radial-height profiles and transported centripetal CatmullRom tubes;
  partial/open sweeps intentionally uncapped.
- Typed indexed `BufferGeometry` positions/normals/UV/RGB/index, validation,
  merge, transforms (including mirrored winding), flat/area-weighted normals,
  bounds and exact-position welded topology reports.
- Owned scene/group/mesh names and TRS; `InstancedMesh` holds a single
  geometry/material plus independently editable TRS instances. GLB shares
  its mesh via standard nodes; import expands into ordinary owned meshes.
- `Sdf` implicit sphere/capsule/ellipsoid/cuboid; smooth color blending, field
  union/intersection/difference with cut color. Uniform marching tetrahedra,
  shared edges, checked closure; approximate at grid resolution, not exact
  triangle-mesh CSG. Ellipsoid has exact zero set, approximate distance.
- `MeshStandardMaterial` linear colors, metal/roughness, emissive, alpha,
  vertex colors, flat/double-sided; `MeshPhysicalMaterial` clearcoat.
  GLB export retains named hierarchy/materials, deduplicates materials, writes
  aligned accessors. Import supports embedded static triangle scenes with
  f32 vector attributes and unsigned indices, checked lengths and offsets.
  Unsupported named fields, extensions and attributes identify their names.
  Flat shading duplicates face normals; clearcoat uses a Khronos extension.
- Owned Ambient/Hemisphere/Directional/Point/Spot light nodes; procedural
  EnvironmentLight extension; explicit targets, range, decay, cone/penumbra;
  standard GLB punctual lights and namespaced extras for local round-trip.
- CPU orthographic studio: GGX/Smith/Schlick direct illumination, key/fill,
  hemispheric ambient and a roughness-filtered analytic studio reflection environment,
  a monotonic tone shoulder, sRGB, optional soft 2D
  grounding, clearcoat, per-pixel sorted display-linear alpha (not refraction),
  optional 2×2 supersampling, PNG (stored DEFLATE) and PPM.
  `inspect_studio` reports bounds, per-mesh closure, degenerate triangles,
  winding and normal faults; it **does not** detect self-intersection.
- `SeededRandom` deterministic SplitMix64; topology of regular shapes is based
  on integer segment counts. Floating-point geometry may vary across CPUs.

### Expanded foundational API (code-only r188 parity pass)

The current draft has a broader portable Rust surface than the initial preview:

- Six Euler-order operations, vectors/matrices 2–4, boxes/spheres/rays/planes/frusta,
  triangle/line/coordinate helpers, color-space conversion and SH evaluation.
- Generic typed/normed attribute storage, interleaved/instanced storage, ranges,
  groups and morph data; strict conversion to triangle geometry. All 21 r188
  core geometry constructor families have named Rust entry points, with
  advanced constructor/options tracked separately. Curve families and paths
  provide reusable sampled curve operations.
- Perspective/orthographic/stereo/array/cube camera math and ray construction;
  scene node layers, visibility, traversal, local matrices and mesh/line/point
  ray queries. LOD, batch geometry registry, clipping group, sprite, lines and
  points use owned data.
- All 18 conventional material names; basic/normal/depth/distance/Lambert/
  Phong/Toon CPU shading, texture maps and explicit unsupported for advanced
  state/shader operations. CPU-oriented 2D/cube/array/volume/depth texture
  data, sampler/wrapping state, and external texture descriptors.
- Helper line geometry, event/timer/clock/uniform data, bounded render-target
  storage, local byte cache/load manager and GLB/triangular OBJ/binary STL
  parsers. No implicit network/platform access.
- Auto-fit studio renders triangle meshes, lines/point/sprite and fog/scene
  color, with depth and basic alpha blending. GLB retains native line and
  point primitive modes as well as triangles and supported scene metadata.
  Embedded PNG base-color, normal, occlusion, emissive and packed metallic/roughness
  maps use standard glTF image/texture/sampler records; advanced texture formats/maps remain gaps.
  Explicit perspective and orthographic camera rendering supports clipped triangle meshes,
  perspective-correct interpolation and camera-space fog and line/point/sprite paths. Authored cube/equirectangular
  environment texture and sampled area/SH lights provide approximate lighting.
  Explicit shadow-casting and
  receiver flags enable bounded BVH visibility; optional static AO is an extension.

The expanded implementation is **not yet compiled or cloud-tested** at this
draft head, at the maintainer's request. The initial verified milestone
`c9b847c` passed 27 tests on Linux, macOS and Windows with Android/iOS
cross-target checks and actual model previews. It does not validate the
subsequent code-only parity pass. Local maintainers should compile and fill
the explicitly recorded gaps.

## Examples / tests

```sh
cargo run -p lutinrs-three --example model -- model-output
cargo run -p lutinrs-three --example pollen_scout -- model-output
cargo run --release -p lutinrs-three --example studio_benchmark
cargo test -p lutinrs-three
```

First: procedural fox, seeded rooted tree, desk geometry and material
reference (GLB export → import → PNG). Pollen Scout is an independently
authored consumer example with articulated named shoulder/elbow groups.
Benchmark: 96,768 triangles, four 512² views, render only. CI validates GLB/PNG
with an independent Python stdlib decoder and produces artifacts.

## Limits / references

No complete GLTF texture/animation/skin import (embedded RGB/RGBA8 PNG standard PBR maps and scalar KHR physical data only),
external URIs, GPU submission, fully general scene clipping, explicit-camera
GPU-accurate primitive rasterization, exact area-light/LTC integration and filtered soft shadows,
GPU PMREM export or exact Three.js/Bevy visual parity. No
arbitrary concave/holed bevel or robust arbitrary triangle-mesh booleans: SDF
operations remain approximate. Advanced features either fail explicitly or
are separately documented data-only contracts. Source-level feature and
stage inventory is in [THREE_R188.md](THREE_R188.md) and the linked export
manifests; an API name is not an assertion of one-to-one behavior.

Conventions: [Three.js](https://threejs.org/docs/), [glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html),
[PNG](https://www.w3.org/TR/png/), RFC 1950/1951, and
[Manifold design notes](https://github.com/elalish/manifold/wiki/Manifold-Library)
for the stricter topology invariants required by exact mesh boolean algorithms.
Original Rust, no copied third-party implementation. See [r188 source comparison](THREE_R188.md) and [local handoff](HANDOFF.md).

## Local examples

- `cargo run -p lutinrs-three --example model -- output`: original model GLB and four-view outputs.
- `cargo run -p lutinrs-three --example pollen_scout -- output`: complete public API consumer example.
- `cargo run -p lutinrs-three --example packed_assets -- output`: synthetic named-pose meshes and leaf/tint/glow material grouping.
- `cargo run --release -p lutinrs-three --example studio_benchmark`: local preview measurement.

These are suggested local commands; no current exact-head cloud test is asserted.

- `cargo run -p lutinrs-three --example mesh_cut -- output`: local original nonconvex torus plane-cut example with annular cap hole, separate source and cut material groups. Added as source, not executed in cloud.
