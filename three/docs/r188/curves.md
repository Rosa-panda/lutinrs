# Ordinary curves and paths: r188 direct source symbols

Pinned ef8cc6431ec0caea30aa9326dcf5d55d83f77391. Only the direct methods/properties of the listed source classes are indexed; inherited methods in Curve and CurvePath are separate. Numeric, Frenet, geometry and shape precision remain locally delegated; no cloud tests. The two curve-record modules support finite authored records, not arbitrary dynamic Curve serialization. CurveRecord2 keeps LineCurve, QuadraticBezierCurve, CubicBezierCurve, EllipseCurve, ArcCurve and SplineCurve types; CurvePathRecord2 keeps a flat list and autoClose. Limits: 4 MiB input/output, 256 curves, 65,536 controls, 2–4096 spline points, fixed native 200 arc-length subdivisions. Arc records preserve inherited ellipse fields.

## [Curve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Curve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs Curve trait | 部分 | Abstract native trait, not concrete dynamic object |
| getPoint | curves.rs Curve::get_point | 部分 | Concrete implementor |
| getPointAt | curves.rs Curve::get_point_at | 部分 | Approximate arc length, default 200 |
| getPoints | curves.rs Curve::get_points | 部分 | Bounded sample points |
| getSpacedPoints | curves.rs Curve::get_spaced_points | 部分 | Bounded arc-length samples |
| getLength | curves.rs Curve::get_length | 部分 | Native approximate or overridden |
| getLengths | curves.rs Curve::arc_lengths / ArcLengthTable | 部分 | Explicit caller-owned table |
| updateArcLengths | curves.rs ArcLengthTable::new | 部分 | Explicit rebuild, not mutable JS cache |
| getUtoTmapping | curves.rs Curve::get_u_to_t_mapping / ArcLengthTable::parameter_at_distance | 部分 | Explicit bounded distance/parameter |
| getTangent | curves.rs Curve::get_tangent | 部分 | Checked native tangent |
| getTangentAt | curves.rs Curve::get_tangent_at | 部分 | Checked native tangent at arc length |
| computeFrenetFrames | curves.rs Curve3Ext::compute_frenet_frames | 本地专项 | User delegated exact frame basis/arc-length parity |
| clone | Rust concrete Clone | 部分 | No trait-object clone contract |
| copy | Rust concrete value/Clone | 部分 | No dynamic superclass copy |
| toJSON | curve_records2.rs / curve_records.rs / explicit enums | 部分 | Known authored types only |
| fromJSON | curve_records2.rs / curve_records.rs / explicit enums | 部分 | Known authored types only |
| type | CurveRecord2 / CurveRecord3 variant | 部分 | Typed enum, no JS reflection |
| arcLengthDivisions | curves.rs arc_length_table(divisions); fixed default 200 | 部分 | No mutable division field; JSON nondefault rejected |
| needsUpdate | curves.rs ArcLengthTable::new | 部分 | Explicit rebuild instead of flag |
| cacheArcLengths | curves.rs ArcLengthTable | 部分 | Explicit borrowed cache |

## [CurvePath](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/CurvePath.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs CurvePath::new | 部分 | Native value/checked contract; geometry precision local |
| add | curves.rs CurvePath::add | 部分 | Native value/checked contract; geometry precision local |
| closePath | curves.rs CurvePath::close_path | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs CurvePath::get_point | 部分 | Native value/checked contract; geometry precision local |
| getLength | curves.rs CurvePath::get_length | 部分 | Native value/checked contract; geometry precision local |
| updateArcLengths | curves.rs CurvePath::curve_lengths | 部分 | Recomputed lengths, no persistent JS cache |
| getCurveLengths | curves.rs CurvePath::curve_lengths | 部分 | Native value/checked contract; geometry precision local |
| getSpacedPoints | curves.rs CurvePath::get_spaced_points | 部分 | Native value/checked contract; geometry precision local |
| getPoints | curves.rs CurvePath::get_points | 部分 | Native value/checked contract; geometry precision local |
| copy | CurvePathRecord2/3 native Clone | 部分 | Record clone only, arbitrary trait object copy unsupported |
| toJSON | curve_records2.rs CurvePathRecord2 / curve_records.rs CurvePathRecord3 | 部分 | Flat known records only; native dynamic CurvePath lacks general serialization |
| fromJSON | curve_records2.rs CurvePathRecord2 / curve_records.rs CurvePathRecord3 | 部分 | Flat known records only; native dynamic CurvePath lacks general serialization |
| type | CurvePathRecord2/3 JSON type | 部分 | Static known record |
| curves | curves.rs CurvePath::curves | 部分 | Owned heterogeneous trait objects |
| autoClose | curves.rs CurvePath::auto_close | 已实现 | Native value/checked contract; geometry precision local |
| cacheLengths | curves.rs CurvePath::curve_lengths | 部分 | Recomputed lengths, no persistent JS cache |
| needsUpdate | curves.rs CurvePath::curve_lengths | 部分 | Recomputed lengths, no persistent JS cache |

## [Path](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Path.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | shape.rs Path::new | 部分 | Native value/checked contract; geometry precision local |
| setFromPoints | shape.rs Path::set_from_points | 部分 | Native value/checked contract; geometry precision local |
| moveTo | shape.rs Path::move_to | 部分 | Native value/checked contract; geometry precision local |
| lineTo | shape.rs Path::line_to | 部分 | Native value/checked contract; geometry precision local |
| quadraticCurveTo | shape.rs Path::quadratic_curve_to | 部分 | Native value/checked contract; geometry precision local |
| bezierCurveTo | shape.rs Path::bezier_curve_to | 部分 | Native value/checked contract; geometry precision local |
| splineThru | shape.rs Path::spline_thru | 部分 | Native value/checked contract; geometry precision local |
| arc | shape.rs Path::arc | 部分 | Native value/checked contract; geometry precision local |
| absarc | shape.rs Path::absarc | 部分 | Native value/checked contract; geometry precision local |
| ellipse | shape.rs Path::ellipse | 部分 | Native value/checked contract; geometry precision local |
| absellipse | shape.rs Path::absellipse | 部分 | Native value/checked contract; geometry precision local |
| copy | shape.rs Path Clone | 部分 | Native value/checked contract; geometry precision local |
| toJSON | shape.rs Path::to_three_json | 部分 | Native value/checked contract; geometry precision local |
| fromJSON | shape.rs Path::from_three_json | 部分 | Native value/checked contract; geometry precision local |
| type | shape.rs Path / static JSON | 部分 | Native value/checked contract; geometry precision local |
| currentPoint | shape.rs Path::current_point | 部分 | Computed endpoint, no mutable field |

## [Shape](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Shape.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | shape.rs Shape::new / from_points | 部分 | Native value/checked contract; geometry precision local |
| getPointsHoles | shape.rs Shape::get_points_holes | 部分 | Native value/checked contract; geometry precision local |
| extractPoints | shape.rs Shape::extract_points | 部分 | Native value/checked contract; geometry precision local |
| copy | shape.rs Shape Clone | 部分 | Native value/checked contract; geometry precision local |
| toJSON | shape.rs Shape::to_three_json | 部分 | Native value/checked contract; geometry precision local |
| fromJSON | shape.rs Shape::from_three_json | 部分 | Native value/checked contract; geometry precision local |
| uuid | shape.rs Shape::to_three_json(uuid) / from_three_json | 部分 | Record ID, no stored UUID |
| type | shape.rs Shape / known JSON | 部分 | Native value/checked contract; geometry precision local |
| holes | shape.rs Shape::holes | 已实现 | Native value/checked contract; geometry precision local |

## [ShapePath](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/ShapePath.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs ShapePath::new | 部分 | Native value/checked contract; geometry precision local |
| moveTo | curves.rs ShapePath::move_to | 部分 | Native value/checked contract; geometry precision local |
| lineTo | curves.rs ShapePath::line_to | 部分 | Native value/checked contract; geometry precision local |
| quadraticCurveTo | curves.rs ShapePath::quadratic_curve_to | 部分 | Native value/checked contract; geometry precision local |
| bezierCurveTo | curves.rs ShapePath::bezier_curve_to | 部分 | Native value/checked contract; geometry precision local |
| splineThru | curves.rs ShapePath::spline_thru | 部分 | Native value/checked contract; geometry precision local |
| toShapes | curves.rs ShapePath::to_shapes / to_shapes_with_options; shape.rs to_shapes_with_fill_rule | 部分 | Local fill-rule/topology validation |
| type | curves.rs ShapePath | 部分 | Native static type |
| color | svg.rs SvgPath::{fill,opacity,fill_rule} | 部分 | Static SVG style adapter only; arbitrary ShapePath metadata field not present |
| subPaths | curves.rs ShapePath::sub_paths | 已实现 | Native value/checked contract; geometry precision local |
| currentPath | curves.rs ShapePath::sub_paths.last_mut() | 部分 | Current path computed from sequence |
| userData | svg.rs SvgPath::{fill,opacity,fill_rule} | 部分 | Static SVG style adapter only; arbitrary ShapePath metadata field not present |

## [ArcCurve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/ArcCurve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs ArcCurve::new | 部分 | Native value/checked contract; geometry precision local |
| isArcCurve | curves.rs ArcCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs ArcCurve / typed record | 部分 | Native static type/enum rather than JS tag |

## [CatmullRomCurve3](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/CatmullRomCurve3.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | primitives.rs CatmullRomCurve3::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | primitives.rs CatmullRomCurve3 native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | primitives.rs CatmullRomCurve3 Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records.rs CurveRecord3::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records.rs CurveRecord3::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isCatmullRomCurve3 | primitives.rs CatmullRomCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| type | primitives.rs CatmullRomCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| points | primitives.rs CatmullRomCurve3::points() | 部分 | Readonly bounded control points |
| closed | primitives.rs CatmullRomCurve3::closed | 已实现 | Native field |
| curveType | primitives.rs CatmullRomCurve3::curve_type | 已实现 | Native field |
| tension | primitives.rs CatmullRomCurve3::tension | 已实现 | Native field |

## [CubicBezierCurve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/CubicBezierCurve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs CubicBezierCurve::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs CubicBezierCurve native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs CubicBezierCurve Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records2.rs CurveRecord2::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records2.rs CurveRecord2::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isCubicBezierCurve | curves.rs CubicBezierCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs CubicBezierCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| v0 | curves.rs CubicBezierCurve::v0 | 已实现 | Native field |
| v1 | curves.rs CubicBezierCurve::v1 | 已实现 | Native field |
| v2 | curves.rs CubicBezierCurve::v2 | 已实现 | Native field |
| v3 | curves.rs CubicBezierCurve::v3 | 已实现 | Native field |

## [CubicBezierCurve3](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/CubicBezierCurve3.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs CubicBezierCurve3::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs CubicBezierCurve3 native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs CubicBezierCurve3 Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records.rs CurveRecord3::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records.rs CurveRecord3::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isCubicBezierCurve3 | curves.rs CubicBezierCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs CubicBezierCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| v0 | curves.rs CubicBezierCurve3::v0 | 已实现 | Native field |
| v1 | curves.rs CubicBezierCurve3::v1 | 已实现 | Native field |
| v2 | curves.rs CubicBezierCurve3::v2 | 已实现 | Native field |
| v3 | curves.rs CubicBezierCurve3::v3 | 已实现 | Native field |

## [EllipseCurve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/EllipseCurve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs EllipseCurve::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs EllipseCurve native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs EllipseCurve Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records2.rs CurveRecord2::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records2.rs CurveRecord2::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isEllipseCurve | curves.rs EllipseCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs EllipseCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| aX | curves.rs EllipseCurve::center.x | 已实现 | Native field |
| aY | curves.rs EllipseCurve::center.y | 已实现 | Native field |
| xRadius | curves.rs EllipseCurve::x_radius | 已实现 | Native field |
| yRadius | curves.rs EllipseCurve::y_radius | 已实现 | Native field |
| aStartAngle | curves.rs EllipseCurve::start_angle | 已实现 | Native field |
| aEndAngle | curves.rs EllipseCurve::end_angle | 已实现 | Native field |
| aClockwise | curves.rs EllipseCurve::clockwise | 已实现 | Native field |
| aRotation | curves.rs EllipseCurve::rotation | 已实现 | Native field |

## [LineCurve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/LineCurve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs LineCurve::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs LineCurve native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| getPointAt | curves.rs LineCurve native Curve::get_point_at | 部分 | Native value/checked contract; geometry precision local |
| getTangent | curves.rs LineCurve native Curve::get_tangent | 部分 | Native value/checked contract; geometry precision local |
| getTangentAt | curves.rs LineCurve native Curve::get_tangent_at | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs LineCurve Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records2.rs CurveRecord2::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records2.rs CurveRecord2::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isLineCurve | curves.rs LineCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs LineCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| v1 | curves.rs LineCurve::v0 | 已实现 | Native endpoint field numbering starts at zero |
| v2 | curves.rs LineCurve::v1 | 已实现 | Native endpoint field numbering starts at zero |

## [LineCurve3](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/LineCurve3.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs LineCurve3::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs LineCurve3 native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| getPointAt | curves.rs LineCurve3 native Curve::get_point_at | 部分 | Native value/checked contract; geometry precision local |
| getTangent | curves.rs LineCurve3 native Curve::get_tangent | 部分 | Native value/checked contract; geometry precision local |
| getTangentAt | curves.rs LineCurve3 native Curve::get_tangent_at | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs LineCurve3 Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records.rs CurveRecord3::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records.rs CurveRecord3::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isLineCurve3 | curves.rs LineCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs LineCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| v1 | curves.rs LineCurve3::v0 | 已实现 | Native endpoint field numbering starts at zero |
| v2 | curves.rs LineCurve3::v1 | 已实现 | Native endpoint field numbering starts at zero |

## [QuadraticBezierCurve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/QuadraticBezierCurve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs QuadraticBezierCurve::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs QuadraticBezierCurve native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs QuadraticBezierCurve Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records2.rs CurveRecord2::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records2.rs CurveRecord2::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isQuadraticBezierCurve | curves.rs QuadraticBezierCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs QuadraticBezierCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| v0 | curves.rs QuadraticBezierCurve::v0 | 已实现 | Native field |
| v1 | curves.rs QuadraticBezierCurve::v1 | 已实现 | Native field |
| v2 | curves.rs QuadraticBezierCurve::v2 | 已实现 | Native field |

## [QuadraticBezierCurve3](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/QuadraticBezierCurve3.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs QuadraticBezierCurve3::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs QuadraticBezierCurve3 native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs QuadraticBezierCurve3 Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records.rs CurveRecord3::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records.rs CurveRecord3::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isQuadraticBezierCurve3 | curves.rs QuadraticBezierCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs QuadraticBezierCurve3 / typed record | 部分 | Native static type/enum rather than JS tag |
| v0 | curves.rs QuadraticBezierCurve3::v0 | 已实现 | Native field |
| v1 | curves.rs QuadraticBezierCurve3::v1 | 已实现 | Native field |
| v2 | curves.rs QuadraticBezierCurve3::v2 | 已实现 | Native field |

## [SplineCurve](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/curves/SplineCurve.js)

| Symbol | Native source / adapter | Status | Detail |
|---|---|---|---|
| constructor | curves.rs SplineCurve::new | 部分 | Native value/checked contract; geometry precision local |
| getPoint | curves.rs SplineCurve native Curve::get_point | 部分 | Native value/checked contract; geometry precision local |
| copy | curves.rs SplineCurve Clone | 部分 | Native value clone/assignment |
| toJSON | curve_records2.rs CurveRecord2::to_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| fromJSON | curve_records2.rs CurveRecord2::from_three_json | 部分 | Static typed enum, default 200 arc subdivisions |
| isSplineCurve | curves.rs SplineCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| type | curves.rs SplineCurve / typed record | 部分 | Native static type/enum rather than JS tag |
| points | curves.rs SplineCurve::points | 已实现 | Native field |

## Interpolations and export barrel

| Direct symbol | Native | Status | Detail |
|---|---|---|---|
| Curves.js exports concrete 2D/3D classes | curves.rs + primitives.rs, static lib exports | 部分 | native types, no JS runtime class lookup |
| ArcCurve inherited JSON | curve_records2.rs CurveRecord2::Arc | 部分 | retains all inherited ellipse record fields |
| Interpolations.js CatmullRom | curves.rs SplineCurve::get_point; primitives.rs CatmullRomCurve3 | 部分 | concrete curve evaluator, not standalone scalar function |
| Interpolations.js QuadraticBezier | curves.rs QuadraticCurve::get_point | 部分 | generic point evaluator, not standalone scalar export |
| Interpolations.js CubicBezier | curves.rs CubicCurve::get_point | 部分 | generic point evaluator, not standalone scalar export |

Geometry generation, exact sampling order, angle/degenerate and Frenet numeric compatibility remain local; records do not certify parity.
