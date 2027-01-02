# Static glTF scene selection and local resources

Source-level reference: Three.js r188, pinned commit
`ef8cc6431ec0caea30aa9326dcf5d55d83f77391`,
[`examples/jsm/loaders/GLTFLoader.js`](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/loaders/GLTFLoader.js)
(blob bff9db13e5ced104dab15f7799cccb8dc17848a3), the parser's
scene-dependency result, loadScene and loadBuffer. Format contract:
[Khronos glTF 2.0, GLB-stored Buffer and Binary glTF](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html).

Before this stage, native import always selected the authored default
scene (or zero); GLB was restricted to a single embedded buffer and
rejected even valid trailing unknown chunk types. The static loader now
exposes a bounded ordered catalog and explicit scene selection without
instantiating every other scene.

```rust
use lutinrs_three::{glb_scene_catalog, import_glb_with_options, GltfImportOptions};
# fn open(bytes: &[u8], sidecar: &[u8]) -> Result<(), lutinrs_three::ImportError> {
let catalog = glb_scene_catalog(bytes)?;
let selected = catalog.effective_default().unwrap_or(0);

// Example for a document declaring its embedded BIN as buffer 0
// and a caller-provided sidecar as buffer 1. Indices, not names, are
// authoritative; the caller supplies the actual sidecar bytes.
let scene = import_glb_with_options(
    bytes,
    &[None, Some(sidecar)],
    &[],
    GltfImportOptions {
        scene_index: Some(selected),
        ..Default::default()
    },
)?;
# let _ = scene;
# Ok(())
# }
```

Use an empty supplied buffer list for an entirely embedded document.
`gltf_json_scene_catalog` and `import_gltf_json_with_options` offer the
same scene-index selection for JSON glTF. The catalog contains original
asset version/minVersion/generator/copyright, explicit default (if
present), original scene names and root node indices in document order.
Duplicate scene names are allowed; choose by index. Scene declarations
can share roots across distinct scenes. This is metadata, not a
guarantee every declared scene or extension is otherwise importable.
Existing legacy `import_glb`, `import_gltf_json`, image-supply,
material-variant and draft-extension opt-in entry points keep the
default scene behavior.

For GLB, the first buffer without URI references the embedded BIN, with
up to three padding bytes. Additional URI buffers, or a JSON-only GLB
whose first buffer has a URI, may use indexed caller-provided bytes or
supported base64 data URI payloads. The first embedded BIN cannot be
overridden by supplied bytes. Resource count, declared lengths and
alignment remain bounded. A supplied byte array must match its
declared length. Unknown chunks are skipped after bounds/alignment
validation; duplicate JSON/BIN, or a misplaced BIN, are rejected.
Unknown required extensions remain explicitly unsupported. This crate
never resolves or opens a URI, filename, network resource or remote
asset. Resource bytes are owned/selected by the calling application.
Meshopt fallback remains supported within the existing local decoder
contract. The compact typed-instancing entry point retains its one-BIN
restriction and default scene.

This does not yet preserve arbitrary scene-level extras as native
metadata, return all scenes simultaneously with shared live object
identity, import animations/skins, or implement browser resource
fetching. Existing image and extension subset restrictions remain.

Local validation fixture source: `three/tests/gltf_static_options.rs`.
Run on the local machine after pulling:

```sh
cargo test -p lutinrs-three --test gltf_static_options
```

Source-level implementation and static inspection only; this stage did
not run a cloud compiler, tests, or renderer per the maintainer's
instruction.

Follow-up: the existing `GLTFLoader` class now also exposes
`parse_glb_with_options`, `parse_json_with_options`, `glb_scene_catalog`
and `json_scene_catalog` with the ordinary LoaderError convention.
The core zero-filled accessor rule is now applied even when both
bufferView and sparse are omitted, rather than rejecting the legal
all-zero accessor. Existing bounded zero rows supply the data; no
separate zero buffer is allocated. Source-only local validation pending.
