//! Claude cloud slice of the remaining Three.js r188 static asset loaders
//! and exporters (reference commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! `examples/jsm/loaders` and `examples/jsm/exporters`). Source-level
//! replication only; testing and value comparison belong to local review.
//! Ledger: `three/docs/r188/claude-assets.md`.
pub mod amf;
pub mod archive;
pub mod collada;
pub mod gcode;
pub mod kmz;
pub mod ldraw;
pub mod lwo;
pub mod nrrd;
pub mod pdb;
pub mod pvr;
pub mod tds;
pub mod three_mf;
pub mod ultrahdr;
pub mod usd;
pub mod usdz_exporter;
pub mod vrml;
pub mod vtk;
pub mod xml;
