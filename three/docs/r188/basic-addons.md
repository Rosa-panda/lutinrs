# Ordinary static math/geometry utility addons

Pinned r188 source:

- [utils/SortUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SortUtils.js)
- [math/Halton.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Halton.js)
- [geometries/BoxLineGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/BoxLineGeometry.js)

| Symbol | Rust path / symbol | Status | Detail |
|---|---|---|---|
| radixSort / options.get / options.reversed | src/addon_utils.rs / SortUtils::radix_sort_by_key / radix_sort | 已实现 | stable unsigned 32-bit keyed ascending/descending, generic in-place permutation; safe native LSD rather than upstream hybrid recursive algorithm, scratch internal |
| halton | src/addon_utils.rs / halton | 已实现 | radical inverse integer base >=2; native u64 index and bounded [0,1) result |
| haltonSequence | src/addon_utils.rs / halton_sequence | 已实现 | two-dimensional first N points starting at index one, bounded allocation |
| BoxLineGeometry constructor | src/addon_utils.rs / BoxLineGeometry::new | 部分 | independent edge pairs in source order; native positive sizes/nonzero segmentation, explicit sequential LineGeometry indices rather than JS nonindexed BufferGeometry |

No renderer/AA changes, no local core geometry/math edits, no cloud tests.
