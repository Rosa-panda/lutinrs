# lutinrs-three

Dependency-free Rust procedural modeling and CPU preview. No Android bridge,
window, browser, GPU or external image codec. Coordinate system: right-handed
+Y up, local angles in radians, colors linear internally (hex input is sRGB).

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

Names and constructor order follow Three.js where practical; methods
snake_case with doc aliases. Ownership is explicit: edit before insertion,
via `add`'s returned node, or `scene.find_named_mut("head")`.
No `Rc<RefCell<_>>` or cyclic parent pointers.

| Geometry | Key constructor differences |
| --- | --- |
| Box, Plane | Width/height/depth; one quad per face |
| Cylinder | top radius, bottom radius, height, radial/height segments, open_ended; false caps ends |
| Capsule | radius, length **excluding caps**, cap/radial segments |
| Torus | radius, tube, radial/tubular segments; XY plane |
| RoundedBox | width, height, depth, intervals per curved edge, radius |
| Polyhedra | radius, detail; recursive 4-way subdivision, not linear detail |

See rustdoc for signatures/defaults; use `try_new` for untrusted parameters
and `new` for fixed known dimensions.

## Implemented

- All listed basic shapes: Box, Sphere, Cylinder, Cone, Capsule, Torus,
  TorusKnot, Plane, Circle, Ring, tetra/octa/icosa/dodecahedron, RoundedBox.
- `Path`/ `Shape`: lines, quadratic/cubic Bézier, circular arcs;
  `ExtrudeGeometry` with simple non-touching holes, inset rounded convex
  single-contour bevel (defaults off). Self-intersections fail.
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

No texture images, animation, sparse/normalized import attributes, arbitrary
node matrices, external URIs, perspective camera, extended light classes, raytraced
shadows, sampled HDR environment maps or exact Bevy parity. No arbitrary concave/holed
bevel or exact arbitrary triangle-mesh booleans. Unsupported inputs return
errors rather than pretend support. No GPU/OS runtime claim from cross-checks.

Conventions: [Three.js](https://threejs.org/docs/), [glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html),
[PNG](https://www.w3.org/TR/png/), RFC 1950/1951, and
[Manifold design notes](https://github.com/elalish/manifold/wiki/Manifold-Library)
for the stricter topology invariants required by exact mesh boolean algorithms.
Original Rust, no copied third-party implementation. See [r188 source comparison](THREE_R188.md).
