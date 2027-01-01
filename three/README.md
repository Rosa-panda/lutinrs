# lutinrs-three

A std-only, platform-independent procedural modeling crate. Phase 1a provides an
owned scene tree, geometry and static GLB export. It has no browser, GPU, or Android bridge dependency. A deterministic CPU
orthographic preview is also available.

```rust
use lutinrs_three::*;
let mut scene = Scene::new();
let mut head = Mesh::new(SphereGeometry::new(0.5,32,16),
    MeshStandardMaterial { color: Color::hex(0xbc6133),
        roughness: 0.8, ..Default::default() });
head.position.set(0.0,1.2,0.3);
scene.add(head);
let glb = export_glb(&scene)?;
# Ok::<(), ExportError>(())
```

## Supported now

- `Vector2`, `Vector3`, intrinsic XYZ Euler rotation (radians), quaternion and
  encoded hex to linear sRGB color.
- `Group` and `Scene` own their children; `add` accepts a mesh or group and
  returns an editable node. Edit before insertion or via the owned node afterward.
  There are no parent pointers or shared mutable handles, so cyclic scene trees
  cannot be constructed. `find_named_mut` locates the first named node; use
  `InstancedMesh` for one geometry/material with independently editable TRS
  instances. GLB writes one mesh with multiple node references, no extension.
  Import currently expands shared references into ordinary owned mesh data.
- Full Box, Sphere, Cylinder, Cone, Torus, Plane, Circle, Capsule, Ring,
  Tetrahedron, Octahedron, Icosahedron, Dodecahedron, TorusKnot and
  RoundedBox geometries with indexed
  triangles, normals, UVs. Default values follow the documented Three.js defaults
  within this subset. Box/Plane currently one quad per face; no angular slices.
  Polyhedra use recursive four-way subdivisions (detail 0–5), not Three.js's
  subdivision count. Rust requires explicit positional arguments or `Default`. Constructors
  `new` panic on invalid arguments; prefer `try_new` for data-driven input.
- `BufferGeometry` typed attributes, validation, bounds, area-weighted normal
  recomputation, local transformation, merge with equal attribute presence.
  This initial version is indexed-only and does not automatically weld vertices.
- `MeshStandardMaterial` linear colors, roughness, metalness, emissive,
  transparency, vertex-color and double-sided flags. GLB exporter retains names,
  hierarchy, TRS, normal, UV and enabled linear vertex colors, deduplicates
  equal materials and writes aligned little-endian typed accessors. Clearcoat
  uses KHR_materials_clearcoat; flat shading exports duplicated face normals. No external
  URLs or file access. For unusual non-unit custom normals, export rejects the
  invalid attribute; normalize first. Only `export_glb` returns bytes; write to a
  path using std yourself.
- `import_glb` reads static embedded triangle scenes and f32 attributes, unsigned
  index streams, names, TRS, and metallic-roughness materials. Unsupported textures,
  animation, transforms with arbitrary matrices, sparse attributes, and external
  data return errors. The sample exports, imports, and then renders both models.
- `LatheGeometry` revolves radial-height profiles; `TubeGeometry` extrudes a
  centripetal `CatmullRomCurve3` using parallel-transport frames. Open sweep ends
  are intentionally uncapped; self-intersections are not checked.
- `Path` and `Shape` sample line, quadratic/cubic Bézier and circular arc
  contours; `ExtrudeGeometry` supports non-touching holes and an inset rounded
  bevel for convex, hole-free shapes. Self-intersecting or unsupported contours
  fail explicitly. Bevel defaults off, unlike Three.js.
- `Sdf` implicit spheres, capsules, ellipsoids and cuboids support union,
  intersection, difference (cut color) and smooth union (blend color). Meshes
  are sampled with consistent marching tetrahedra and checked for closure; they
  approximate fields at user-selected grid resolution, not exact arbitrary mesh
  booleans. Ellipsoid field gives its exact zero set, approximate distance.
- `SeededRandom` deterministic integer generator. Primitive topology is derived
  from integer segment counts, not floating-point branching.
- Studio: `render_studio(&scene, StudioView::Isometric, 256, 256)` returns
  an sRGB RGB image with depth testing, hierarchical TRS, metallic-roughness
  direct lighting (GGX/Smith/Schlick) with key/fill plus hemispheric ambience,
  and PNG/PPM encoding (PNG uses stored DEFLATE blocks). Clearcoat, flat shading and sorted alpha layers are supported; alpha is display-linear compositing, not physical refraction. No IBL, physical shadow casting or full Bevy parity. A soft screen-space contact footprint is on by default, and can be disabled with StudioSettings; optional 2×2 supersampling resolves into
  linear-display color and is enabled for the examples' contact sheets.
- Consumer example: `cargo run -p lutinrs-three --example model -- model-output`.
  Writes original procedural fox and seeded tree GLBs using smooth implicit
  geometry for body/roots/canopy and four actual PNG views each;
  includes a desk modeling exercise (lathed hollow vase, curved holed pendant,
  beveled stand and transported tube) and named 3×3 roughness/metalness reference grid for local renderer comparisons and prints reduced silhouettes to stdout. `render_four_views`
  also produces a deterministic 2×2 contact sheet using scoped CPU threads.
  The Linux release benchmark uses 96,768 triangles and four 512² views
  (run `cargo run --release -p lutinrs-three --example studio_benchmark`).
  `inspect_studio` supplies transformed bounds and per-mesh closure, winding,
  degeneracy, and normal diagnostics (not a self-intersection test).

## Reference conventions

Right-handed +Y up; all angles in radians; mesh-local units are caller-defined
(meters when used as glTF). Three.js documents the corresponding geometry and
material constructors at https://threejs.org/docs/ . GLB container, attribute
accessor, and PBR conventions follow
https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html . The implementation is
original Rust, not a translation of third-party source.

## Not implemented yet

Additional primitive options (partial arcs, box/plane subdivisions),
arbitrary holed/concave bevel, perspective cameras/lights,
physical transmission, exact arbitrary mesh booleans remain subsequent milestones; they are not exposed as
placeholder APIs. No platform runtime support is claimed by this source alone.

PNG container conventions follow https://www.w3.org/TR/png/ and zlib stored
blocks follow RFC 1950 and RFC 1951. No external image codec is required.

The preview follows glTF metallic-roughness BRDF conventions and Bevy's
perceptual roughness/metalness meaning, not exact game-renderer parity. The
[Manifold design notes](https://github.com/elalish/manifold/wiki/Manifold-Library)
explain why exact triangle-mesh CSG needs stronger topology invariants than
sampling an implicit field. The current SDF API intentionally does not claim
that capability.
