# r188 UniformsLib static typed defaults

Pinned [UniformsLib.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/renderers/shaders/UniformsLib.js).
Native src/uniforms_lib.rs provides fresh owned groups with explicit literal,
unbound-texture, empty-array and struct property defaults. It does not
attempt shader or renderer dynamic population.

| Exact upstream group | Native status / entry |
|---|---|
| common | 部分: diffuse/opacity/map/alpha maps and transforms/test |
| specularmap | 部分: map and transform |
| envmap | 部分: map/rotation/reflectivity/ior/refractionRatio/dfgLUT |
| aomap | 部分: map/intensity/transform |
| lightmap | 部分: map/intensity/transform |
| bumpmap | 部分: map/transform/scale |
| normalmap | 部分: map/transform/Vector2 scale |
| displacementmap | 部分: map/transform/scale/bias |
| emissivemap | 部分: map/transform |
| metalnessmap | 部分: map/transform |
| roughnessmap | 部分: map/transform |
| gradientmap | 部分: unbound texture |
| fog | 部分: density/near/far/color |
| lights | 部分: all 24 source fields; empty arrays/unbound LTC, explicit sun/directional/spot/point/hemi/area struct descriptors and shadowIntensity defaults. No live light objects or atlas binding |
| points | 部分: all nine static fields |
| sprite | 部分: all nine static fields |

UniformsLib::GROUPS / group / merge_groups are native APIs. All 16 source
groups have data mappings; numeric shader behavior and runtime default binding
are not asserted. Null samplers and empty arrays are not fake texture/zero
values; empty struct properties are None (shadowIntensity=1 where defined).
Unknown groups return None; named merge is ordered last-wins, limited to
256 inputs. No modification to UniformValue/UniformsUtils/ShaderParameters,
GPU layout, renderer or shader execution. No cloud tests.
