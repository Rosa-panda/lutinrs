# Core r188 geometries: 22 actual source files

Upstream ef8cc6431ec0caea30aa9326dcf5d55d83f77391, Rust reviewed at c1a474eb1ca985099552dcdb762f6c27fdc7dc5f; exact native blobs primitives.rs 1617883d, geometry_extended.rs 96edf9c6, shape.rs ad646c87, geometry.rs 7760508d, loaders.rs e040f77e. All 21 concrete geometry names have a native construction family; this is not a compatibility rate. The 22nd file is the export barrel. Exact vertex data/UV/order/normals/Frenet/degenerate cases delegated to local #186. No tests run.

| r188 file / constructor (actual source signature/defaults) | Native construction source | Status / precise limitation |
|---|---|---|
| [BoxGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/BoxGeometry.js) `(width = 1, height = 1, depth = 1, widthSegments = 1, heightSegments = 1, depthSegments = 1)` | primitives.rs / BoxGeometry::with_segments; primitive_groups.rs with_segments_grouped | 部分 — Full six constructor parameters; typed groups; exact triangle order/diagonal local |
| [CapsuleGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/CapsuleGeometry.js) `(radius = 1, height = 1, capSegments = 4, radialSegments = 8, heightSegments = 1)` | primitives.rs / CapsuleGeometry::with_height_segments | 部分 — All five constructor parameters; height straight segment; cap/UV exact local |
| [CircleGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/CircleGeometry.js) `(radius = 1, segments = 32, thetaStart = 0, thetaLength = Math.PI * 2)` | primitives.rs / CircleGeometry::with_angles | 部分 — All four constructor params; native domain checks |
| [ConeGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/ConeGeometry.js) `(radius = 1, height = 1, radialSegments = 32, heightSegments = 1, openEnded = false, thetaStart = 0, thetaLength = Math.PI * 2)` | primitives.rs / ConeGeometry::with_angles; CylinderGeometry::with_angles_grouped(0,...) | 部分 — All seven params; typed cap/material grouping; exact cone UV local |
| [CylinderGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/CylinderGeometry.js) `(radiusTop = 1, radiusBottom = 1, height = 1, radialSegments = 32, heightSegments = 1, openEnded = false, thetaStart = 0, thetaLength = Math.PI * 2)` | primitives.rs / CylinderGeometry::with_angles; primitive_groups.rs with_angles_grouped | 部分 — All eight params; typed group slots; exact UV local |
| [DodecahedronGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/DodecahedronGeometry.js) `(radius = 1, detail = 0)` | primitives.rs / DodecahedronGeometry::with_three_detail | 部分 — Two params; new/try_new legacy recursive detail not r188 linear; base order/UV local |
| [EdgesGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/EdgesGeometry.js) `(geometry = null, thresholdAngle = 1)` | geometry_extended.rs / EdgesGeometry::try_new | 部分 — Source geometry + threshold degrees; native topology validation and ordinary line result |
| [ExtrudeGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/ExtrudeGeometry.js) `(shapes = new Shape( [ new Vector2( 0.5, 0.5 ), new Vector2( - 0.5, 0.5 ), new Vector2( - 0.5, - 0.5 ), new Vector2( 0.5, - 0.5 ) ] ), options = {})` | shape.rs / ExtrudeGeometry::try_from_shapes / try_from_shapes_curve / grouped variants | 部分 — Shape array, depth/steps/curveSegments/bevelEnabled/size/thickness/offset/segments and authored path. Custom UVGenerator unsupported; exact operator/cardinal local |
| [IcosahedronGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/IcosahedronGeometry.js) `(radius = 1, detail = 0)` | primitives.rs / IcosahedronGeometry::with_three_detail | 部分 — Two params; new/try_new legacy recursive detail not r188 linear; base order/UV local |
| [LatheGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/LatheGeometry.js) `(points = [ new Vector2( 0, - 0.5 ), new Vector2( 0.5, 0 ), new Vector2( 0, 0.5 ) ], segments = 12, phiStart = 0, phiLength = Math.PI * 2)` | primitives.rs / LatheGeometry::try_new | 部分 — Points, segments, phiStart/phiLength; normal weighting local |
| [OctahedronGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/OctahedronGeometry.js) `(radius = 1, detail = 0)` | primitives.rs / OctahedronGeometry::with_three_detail | 部分 — Two params; new/try_new legacy recursive detail not r188 linear; base order/UV local |
| [PlaneGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/PlaneGeometry.js) `(width = 1, height = 1, widthSegments = 1, heightSegments = 1)` | primitives.rs / PlaneGeometry::with_segments | 部分 — All four params; exact triangle / diagonal local |
| [PolyhedronGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/PolyhedronGeometry.js) `(vertices = [], indices = [], radius = 1, detail = 0)` | geometry_extended.rs / PolyhedronGeometry::try_new | 部分 — Typed vertices/indices/radius/detail linear edge subdivisions; topology/geometry checks; exact UV local |
| [RingGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/RingGeometry.js) `(innerRadius = 0.5, outerRadius = 1, thetaSegments = 32, phiSegments = 1, thetaStart = 0, thetaLength = Math.PI * 2)` | primitives.rs / RingGeometry::with_angles | 部分 — All six params; finite checked native domain |
| [ShapeGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/ShapeGeometry.js) `(shapes = new Shape( [ new Vector2( 0, 0.5 ), new Vector2( - 0.5, - 0.5 ), new Vector2( 0.5, - 0.5 ) ] ), curveSegments = 12)` | geometry_extended.rs / ShapeGeometry::try_from_shapes_grouped | 部分 — Shape list and curveSegments; typed group ranges; triangulation local |
| [SphereGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/SphereGeometry.js) `(radius = 1, widthSegments = 32, heightSegments = 16, phiStart = 0, phiLength = Math.PI * 2, thetaStart = 0, thetaLength = Math.PI)` | primitives.rs / SphereGeometry::with_angles | 部分 — All seven params; exact poles UV, triangle order/diagonal local |
| [TetrahedronGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/TetrahedronGeometry.js) `(radius = 1, detail = 0)` | primitives.rs / TetrahedronGeometry::with_three_detail | 部分 — Two params; new/try_new legacy recursive detail not r188 linear; base order/UV local |
| [TorusGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/TorusGeometry.js) `(radius = 1, tube = 0.4, radialSegments = 12, tubularSegments = 48, arc = Math.PI * 2, thetaStart = 0, thetaLength = Math.PI * 2)` | primitives.rs / TorusGeometry::with_angles | 部分 — All seven params; partial arc and theta range |
| [TorusKnotGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/TorusKnotGeometry.js) `(radius = 1, tube = 0.4, tubularSegments = 64, radialSegments = 8, p = 2, q = 3)` | primitives.rs / TorusKnotGeometry::try_new | 部分 — All six params; p/q positive/coprime native; exact frame basis local |
| [TubeGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/TubeGeometry.js) `(path = new Curves[ 'QuadraticBezierCurve3' ]( new Vector3( - 1, - 1, 0 ), new Vector3( - 1, 1, 0 ), new Vector3( 1, 1, 0 ) ), tubularSegments = 64, radius = 1, radialSegments = 8, closed = false)` | primitives.rs / TubeGeometry::try_from_curve | 部分 — Generic Curve3 + tubular/radius/radial/closed; sampled frame basis local |
| [WireframeGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/WireframeGeometry.js) `(geometry = null)` | geometry_extended.rs / WireframeGeometry::try_new | 部分 — Explicit geometry; unique undirected triangle edges; ordinary line record not triangle |
| [Geometries.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/geometries/Geometries.js) | crate-root primitive/shape/geometry_extended exports | 部分 — native static types, no runtime JS class reflection |

## Direct members and native data contract

| r188 class | Direct symbol | Native route / status | Detail |
|---|---|---|---|
| BoxGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| BoxGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| BoxGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| BoxGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| CapsuleGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| CapsuleGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| CapsuleGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| CapsuleGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| CircleGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| CircleGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| CircleGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| CircleGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| ConeGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| ConeGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| ConeGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| CylinderGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| CylinderGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| CylinderGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| CylinderGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| DodecahedronGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected; uses with_three_detail, unlike legacy new |
| DodecahedronGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| DodecahedronGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| EdgesGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| EdgesGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| EdgesGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Original geometry input not retained in ordinary native line record |
| ExtrudeGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| ExtrudeGeometry | toJSON | — / 未审 | No direct source mapping checked |
| ExtrudeGeometry | fromJSON | loaders.rs parse_shape_geometry_record / 部分 | Shape UUID lookup, bounded typed construction; raw export only |
| ExtrudeGeometry | if | — / 未审 | No direct source mapping checked |
| ExtrudeGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| ExtrudeGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| IcosahedronGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected; uses with_three_detail, unlike legacy new |
| IcosahedronGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| IcosahedronGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| LatheGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| LatheGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| LatheGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| LatheGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| OctahedronGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected; uses with_three_detail, unlike legacy new |
| OctahedronGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| OctahedronGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| PlaneGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| PlaneGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| PlaneGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| PlaneGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| PolyhedronGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| PolyhedronGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| PolyhedronGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| PolyhedronGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| RingGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| RingGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| RingGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| RingGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| ShapeGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| ShapeGeometry | toJSON | — / 未审 | No direct source mapping checked |
| ShapeGeometry | fromJSON | loaders.rs parse_shape_geometry_record / 部分 | Shape UUID lookup, bounded typed construction; raw export only |
| ShapeGeometry | if | — / 未审 | No direct source mapping checked |
| ShapeGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| ShapeGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| SphereGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| SphereGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| SphereGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| SphereGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| TetrahedronGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected; uses with_three_detail, unlike legacy new |
| TetrahedronGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| TetrahedronGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| TorusGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| TorusGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| TorusGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| TorusGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| TorusKnotGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| TorusKnotGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| TorusKnotGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| TorusKnotGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| TubeGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| TubeGeometry | toJSON | — / 未审 | No direct source mapping checked |
| TubeGeometry | fromJSON | loaders.rs parse_geometry_record / 部分 | Known constructor fields, checked native bounds; unknown parameters rejected |
| TubeGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| TubeGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Loader accepts known constructor fields but resulting geometry does not retain mutable JS parameters; static raw GeometryAssetRecord not procedural round-trip |
| TubeGeometry | tangents | curves.rs FrenetFrames / 本地专项 | Separate computed frame values; TubeGeometry itself does not retain public JS vector arrays; exact basis/sampling local |
| TubeGeometry | normals | curves.rs FrenetFrames / 本地专项 | Separate computed frame values; TubeGeometry itself does not retain public JS vector arrays; exact basis/sampling local |
| TubeGeometry | binormals | curves.rs FrenetFrames / 本地专项 | Separate computed frame values; TubeGeometry itself does not retain public JS vector arrays; exact basis/sampling local |
| WireframeGeometry | copy | Rust concrete Clone / 部分 | Native owned value clone (no chained JS assignment or original constructor parameter map) |
| WireframeGeometry | if | — / 未审 | No direct source mapping checked |
| WireframeGeometry | type | Concrete Rust type / 部分 | Typed class and known JSON dispatch rather than JS type property |
| WireframeGeometry | parameters | Native geometry payload + explicit authored input / 部分 | Original geometry input not retained in ordinary native line record |

The r188 Geometries.js export barrel contains every listed concrete class. Native loader/record paths do not fabricate dimensions, groups, or JSON metadata that were not retained. Raw typed geometry export is available but is **not** the same as serializing the original procedural arguments. All legacy constructors and local precision behavior left unchanged.
