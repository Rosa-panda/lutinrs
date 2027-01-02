# GeometryCompressionUtils (ordinary static addon)

Pinned source: [r188 examples/jsm/utils/GeometryCompressionUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/GeometryCompressionUtils.js).

| r188 symbol | Rust path / symbol | Status | Difference |
|---|---|---|---|
| compressPositions | src/geometry_compression.rs / GeometryCompressionUtils::compress_positions | 部分 | bounded per-axis u16 quantized payload plus f64 decode origin/scale; retains no renderer-specific packed attribute flag |
| compressUvs | src/geometry_compression.rs / GeometryCompressionUtils::compress_uvs | 部分 | fixed [-1,1] branch or ranges per axis, inverse reconstruction |
| compressNormals | src/geometry_compression.rs / GeometryCompressionUtils::compress_normals | 部分 | DEFAULT, OCT1Byte, OCT2Byte and ANGLES payloads with native unit-normal validation, symmetric octahedral signed ranges and four-candidate selection; not byte-for-byte JS coercion |
| quantizedEncode / quantizedEncodeUV | src/geometry_compression.rs / quantize | 部分 | pure private range encoding, checked degenerate axes and finite input |
| defaultEncode / anglesEncode / octEncodeBest | src/geometry_compression.rs / NormalEncoding branches and oct_best | 部分 | explicit storage variants and decoders; native numeric adaptation, not exact JS encoding |
| Renderer packed attribute upload | — | 后续门控 | no GPU upload or implicit substitution for uncompressed geometry |

No local geometry or mathematically difficult parity repair was overwritten. No cloud tests.
