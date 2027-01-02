# Native static KTX2 export

Compared to [r188 KTX2Exporter.js at ef8cc643](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/exporters/KTX2Exporter.js)
(blob f3e72e00), and the [Khronos KTX 2.0 file format](https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html).
The ordinary missing exporter now writes actual uncompressed static
texture data, not a placeholder or foreign file codec.

- Export an existing CPU 2D/3D data texture with KTX2Exporter::parse,
  a decoded image with parse_image, or explicit mip levels with
  parse_levels.
- Native U8 formats supported: R/RG without an sRGB transfer, RGB/RGBA
  linear or sRGB. NoColorSpace records unspecified primaries, while
  LinearSrgb/Srgb record BT.709. The retained DFD records the distinction;
  the older native KtxData texture conversion uses its format's transfer.
- Header, single-plane DFD samples, KTXwriter metadata, level index and
  tightly packed bytes are generated with checked offsets and correct
  alignment. Authored levels are indexed base-first, physically written
  smallest-first. No mip generation is implicit.
- 2D and volume inputs only. The writer does not transform rows or
  premultiply texels, and rejects those ambiguous texture flags. Direct
  decoded-image bytes are the caller's authoritative order.
- Float16/Float32, unknown color spaces, arrays/cubes, compressed Basis,
  outer compression, GPU readback and render-target input remain
  explicitly unsupported here. Browser exporter branches are not
  claimed as native implementations.

Example:

~~~rust
use lutinrs_three::{KTX2Exporter, KTX2Loader, DataTexture, ColorSpace};
# fn convert(texture: &DataTexture) -> Result<(), lutinrs_three::KtxError> {
let bytes = KTX2Exporter::new().parse(texture)?;
let decoded = KTX2Loader::new().parse(&bytes)?;
let base = decoded.to_base_texture()?;
# let _ = (base, ColorSpace::LinearSrgb);
# Ok(())
# }
~~~

Source-only implementation. Local verification should compare raw input
and decoded level bytes, dimensions, sRGB/linear DFD fields, odd RGB row
and level alignment, 3D depth-one explicit levels, and the result with
an independently configured standard KTX2 reader. No cloud compilation
or functional test was run for this milestone.
