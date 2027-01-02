# ImpostorAtlas static view layout

Pinned [r188 ImpostorAtlas.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/ImpostorAtlas.js).

| Source symbol / contract | Native src/impostor_atlas_layout.rs | Status |
|---|---|---|
| constructor / azimuths / elevations / maxElevation / tileWidth | ImpostorAtlasOptions / from_points | 部分: default 8/3/0.8/128, checked bounded authored point layout |
| _getElevations | elevations | 已实现: horizon-to-max row angles, single row zero |
| bake pre-render local bounds | from_points | 部分: caller provides already transformed object-local points; center, vertical half extent, max horizontal radial extent |
| halfWidth / halfHeights / _getRowAnchors | half_width / half_heights / row_anchors | 部分: same padding/angle formulas, explicit f64 |
| tileSize / grid dimensions | tile_size / atlas_size | 部分: aspect based on tallest view, checked atlas dimensions |
| bake view loop | ImpostorView / view | 部分: row-major azimuth/elevation directions, camera positions/targets and orthographic extents, near/far, atlas pixel viewport |
| boundingSphere | center / bounding_sphere_radius | 部分: authored object-local layout, no scene attachment |
| object / samples / outputs / textures / needsUpdate | renderer-specific state not implemented | 后续门控 |
| material / setup / sample / sampleRow / blending nodes / shader | not implemented | 后续门控 |
| bake / dispose | no rendering or GPU resource allocation | 后续门控 |

At most 2,000,000 local points, 4096 views, 16384 atlas pixels along either
axis; finite elevation 0..pi/2. No scene mutation, lookAt/view matrix work,
baking, textures, PMREM, AA or actual impostor rendering. No cloud tests.
