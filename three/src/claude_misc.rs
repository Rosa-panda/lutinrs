//! Claude cloud share of r188 `examples/jsm/{misc,objects,utils}` pure-data addons that had no Rust entry.
//!
//! Source-level ports of Three.js r188 (`ef8cc6431ec0caea30aa9326dcf5d55d83f77391`). Rendering, DOM, GPU and
//! animation parts are left out; objects and materials are plain records. Not tested here: acceptance is local.
//! Ledger: `docs/r188/claude-misc.md`.

pub mod marching_cubes;
pub mod roller_coaster;
pub mod tube_painter;
pub mod grounded_skybox;
pub mod convex_object_breaker;
pub mod tile_creased_normals;
pub mod ldraw_utils;
pub mod unwrap_uvs;
pub mod sculptor;
