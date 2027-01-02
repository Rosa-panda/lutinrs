# Volume / VolumeSlice ordinary scalar data

Pinned [Volume.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/Volume.js)
and [VolumeSlice.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/VolumeSlice.js).

| Source symbol / contract | Native src/volume_data.rs | Status |
|---|---|---|
| Volume constructor / data | Volume<T>::new / data / data_mut | 部分: bounded 16,777,216 scalars, exact positive dimensions and typed caller storage; no bytes/loader |
| xLength / yLength / zLength | dimensions() | 已实现: readonly validated IJK dimensions |
| spacing | spacing / set_spacing | 部分: finite positive physical native-axis spacing |
| getData / access / reverseAccess | get_data / access / reverse_access | 部分: exact X-fastest storage indexing with bounds check |
| map | map | 部分: sequential typed replacement with earlier updates visible to callback |
| computeMinMax | compute_min_max | 部分: ignores NaN; retains infinities; all-NaN None; no cached mutable extrema |
| extractPerpendicularPlane / extractSlice | extract_slice -> VolumeSlice | 部分: identity IJK orientation only; X(-Z,-Y), Y(+X,+Z), Z(+X,-Y), checked scalar slice and physical extent |
| axisOrder / offset / matrix / inverseMatrix / RASDimensions | no arbitrary RAS transform | 缺失: complex orientation/resampling local |
| segmentation / threshold / window / sliceList | no mutable renderer state | 后续门控 |
| repaintAllSlices | no repaint API | 后续门控 |
| VolumeSlice constructor / axis / index | borrow returned from Volume::extract_slice, axis/index accessors | 部分: borrowed data rather than DOM mesh |
| iLength / jLength / sliceAccess | dimensions / data_index / get_data | 部分: checked identity-axis slice |
| repaint / updateGeometry / mesh / canvas / geometryNeedsUpdate | not implemented | 后续门控 |

Supported scalar primitives follow ordinary r188 numeric arrays (i/u8/16/32,
f32/f64). No medical format loader, file or network input, patient data,
medical analysis, arbitrary RAS orientation, actual image or renderer
operations. Caller may use identity-axis data for procedural/scientific
graphics. No cloud compilation or tests.
