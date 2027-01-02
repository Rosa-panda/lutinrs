# GeometryUtils addon

[Official r188 source](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/GeometryUtils.js), MIT, original source credits retain linked upstream references.

| Direct export | Native source | Status |
|---|---|---|
| hilbert2D | src/procedural_paths.rs GeometryUtils::hilbert_2d / hilbert_2d_with_order | 部分: same XZ base corners and recursive permutation, f64 construction/f32 native output; validated permutation, nonnegative finite size, max 1,048,576 output points |
| hilbert3D | GeometryUtils::hilbert_3d / hilbert_3d_with_order | 部分: same cube corners and recursive orientation, checked native output |
| gosper | GeometryUtils::gosper | 部分: fixed four expansion steps, same A/B rewriting & F/turtle traversal, native Vec<Vector3> rather than flat xyz |

These are static point lists suitable for ordinary model paths; no renderer,
simulation, scene mutation, or topology generation is implied. No compilation
or point-by-point runtime comparison was run in cloud.
