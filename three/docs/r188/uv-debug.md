# UVsDebug addon static presentation

Pinned [r188 UVsDebug.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/UVsDebug.js).

| Symbol | Native | State |
|---|---|---|
| UVsDebug(geometry,size) | src/uv_debug.rs UVsDebug::layout, UvDebugLayout, UvDebugFace, UvDebugLabel | 部分: preserves indexed/implicit UV triangle order, contour coordinates, face index and a/b/c vertex labels, original horizontal seam duplicate anchors. Returns bounded typed presentation data, not HTMLCanvasElement or pixels. |

Native input is caller-owned BufferGeometryData. Size 2–16384; max 250,000
faces; typed attribute decoding; indices and finite output checked. Full
UV stream inspected, not draw ranges. The original r188 uses 18px face labels,
12px corner labels, dark contour/face text on white, gray corner labels;
the native records leave fonts, styles, clipping and rasterization up to
the caller. No cloud test or rendered comparison.
