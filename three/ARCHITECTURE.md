# Modeling architecture and integration boundary

`lutinrs-three` is an independent Cargo workspace package under `three/` in LutinRS. It depends only on the Rust standard library. Consumers can import it directly; they do not need to depend on the repository's Android bridge or any native window/GPU backend. Nothing in this package performs implicit network or filesystem resource resolution.

## Layers

1. Math: f32 vectors, matrices, checked affine/projection operations, colors, bounding shapes, deterministic random, typed math attribute adapters.
2. Geometry: procedural primitives, curve/path/extrusion, typed numeric attributes/groups/draw ranges, normal/tangent operations, static morph data, spatial queries; SDF field approximate mesh generation and separate bounded convex B-rep operations.
3. Scene: owned nodes and optional generation-safe arena handles, local/world transforms, cameras, lights, fog, lines/points/sprites/instances, descriptors.
4. Surface data: material and texture contracts, CPU sampling/mip chains and target storage. Backend-only variants remain data descriptions, not a working native GPU implementation.
5. Static assets: local bytes glTF/GLB, PNG, OBJ/STL/PLY and subset of Three JSON. User supplies external resources. Formats and extensions outside implemented subset report unsupported.
6. CPU preview: fitted and explicit-camera projection, clipping, mapped PBR and conventional models, BVH shadow/AO, PNG output. Approximate light/material algorithms do not establish Three.js/Bevy exact visual parity.

## Consumer and platform expectations

Use Cargo dependency `lutinrs-three` and Rust path `lutinrs_three`. Code is intended to be portable where the Rust 1.99 standard library and Cargo target are available: Windows/Linux/macOS, and native Rust Android/iOS targets. This architecture does not imply a launcher, display, Android activity, iOS integration, or device validation. The historical exact head c9b847c passed native desktop and mobile target compilation checks earlier, but the enlarged code-only draft remains uncompiled/untested in the cloud per maintainer instruction.

Local team should run formatting/build/test/doc and platform acceptance for the exact integrated head. Do not conflate old successful CI with current source state.

## API and phase responsibility

`src/lib.rs` is the crate-root Rust export surface; [API.json](API.json) is an explicit crate-local machine-readable inventory generated from those declarations; [API.md](API.md) is human-readable navigation. All methods/extensions still require reference and local behavioral review, including names that match r188. Source comparison is pinned to official Three.js r188 `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`.

- #182: ordinary modeling foundation, static resources and CPU preview.
- #184: animation/skinning/animated resources after prerequisite merge.
- #185: native GPU/render pipelines, shader/TSL and full real-time materials after prerequisite merges.
- Global LutinRS `cargo api` multi-package index connection and root repository positioning: local integration to avoid modifying unrelated packages in #182.

See [HANDOFF.md](HANDOFF.md) for limitations and local verification.
