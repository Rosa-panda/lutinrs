# Ordinary solid SVG strokes

Reference: [r188 SVGLoader.js (a392995f) at ef8cc643](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/loaders/SVGLoader.js),
notably getStrokeStyle/createFillMaterial/createStrokeMaterial and
pointsToStroke/pointsToStrokeWithBuffers.

The static parser previously rejected every non-none stroke. It now
retains a solid stroke's color, width, opacity, join, cap and miter
limit alongside the existing solid fill. Presentation attributes and
inline styles follow the existing inherited style rules. Stroke
geometry is first formed in the authored coordinate system and then
affinely transformed, so normal SVG stroke width follows scaling;
reflections preserve positive Z winding.

New native APIs:

- SvgStrokeStyle / SvgLineJoin / SvgLineCap; SVGLoader::get_stroke_style.
- SVGLoader::create_fill_material and create_stroke_material return
  ordinary transparent double-sided Basic materials with disabled
  depth write, no gradient/DOM resource access.
- SVGLoader::points_to_stroke returns a BufferGeometry for ordinary
  non-self-crossing centerlines, or None for no representable stroke.
  Consecutive points within minDistance merge; a coincident first/last
  point selects a closed centerline. Butt, square, round caps;
  miter with limit fallback to bevel, bevel, round joins. UV0 progresses
  along the centerline and from left to right across the width.
- points_to_stroke_with_buffers writes at an explicit vertex offset to
  caller-owned position, normal and UV vectors; no GPU work.
- SvgPath::stroked_geometries and SvgDocument::stroked_geometries sample
  the existing Path curves and build native stroke records with paint.

This is a bounded **ordinary ribbon baseline**, not a proof of all SVG
stroke union behavior. A reversing or tight segment and a nonadjacent
self-crossing centerline are rejected. Wide overlapping stroke sheets,
complex compound contours, dash patterns, non-scaling stroke, gradient
paint and browser styling remain explicitly outside the admitted
geometry/painting subset. No general polygon-union repair is attempted.
Direct caller-created SvgPath struct literals now need the optional
stroke field (None if absent). Existing parsed fill-only documents
retain their prior fill geometry behavior.

Local validation directions: straight butt/square/round strokes,
90-degree bevel/miter/round turn, acute miter-limit fallback, an ordinary
closed loop, mirrored/anisotropic affine transform, zero width, and the
explicit rejection boundaries; visually check UV joins and transparent
self-overlap cases. Source-only; no cloud functional tests or compiler
run were performed for this stage.
