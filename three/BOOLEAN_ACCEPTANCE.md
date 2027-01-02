# Finite mesh Boolean host acceptance

This change replaces the former infinite-supporting-plane arrangement at
`c30066a884ecee575ed4db96e9805ee2f359bdee`. That exact prior source was built
and reproduced the rotated-box failure for Union, Intersection and Difference
(all returned `Precision`). The following measurements are from the new
ordinary native Rust implementation committed with this document, not the old
algorithm or a JavaScript implementation.

## Design and correctness boundaries

- Actual finite triangle intersection segments and coplanar overlap contours
  constrain per-source-face triangulation. A shared registry identifies
  original geometric vertices, canonical edges and opposing faces; source
  edge nodes propagate to all incident faces, independently of UV seams.
- Represented-coordinate determinant predicates preserve small nonzero
  signs. Finite cavity strips are retriangulated without extending cutting
  planes past their contact. Internal unprotected diagonals may flip to
  improve the represented f32 triangle quality, but contact edges remain.
- Nonparallel near-surface thin pieces are classified using agreeing
  interior signed winding/solid angles; exact coplanarity determines
  coincident face ownership. Raw f64 contact positions provide corner
  interpolation/provenance, including cut color/material.
- Distinct raw nodes with the same public f32 bit position remain separate
  until a real output edge passes the manifold link condition. Only then
  can that edge contract. All accepted outputs still pass exact-position
  edge pairing, connected vertex links, directed orientation, positive
  volume, bounded self-intersection and source-plane agreement checks.
  Ambiguous or unrepresentable cases return explicit errors.
- Bounded input up to 300,000 triangles, 3,000,000 raw corner records and
  1,000,000 unique registered nodes; output limit 333,333 triangles,
  total 1,000,000 face partitions, 4,096 per original face, default 50M
  work units (maximum 500M). Work units are logical guards, not CPU time.
  These limits are caps, not a promise every mesh at the caps succeeds.

## Actual Linux host validation

Official Rust/Cargo 1.101.0 (2026-12-22 build; compiler distribution SHA256
verified); exact no-dependency `three/` crate in an isolated host checkout.
The first complete acceptance below used the release profile with
`CARGO_PROFILE_RELEASE_OPT_LEVEL=1` and incremental compilation enabled for
iteration. The elapsed times are observed wall time, not a controlled
benchmark. Ordinary unrelated tests, Android/iOS targets, real devices, GPU
and visual verification were **not** run as part of this task.

- Focused `mesh_boolean_regression`: **4/4 passed**, including rotated boxes,
  sphere cut material/color/source barycentric and typed geometry, five
  coincidence/containment fixtures, and a genuinely nonmanifold isolated
  tangent contact rejected. Focused runtime ~0.09 s.
- Rotated boxes (user reproducer): `BoxGeometry(1,1,1)`, first rotateX(0.4)
  then rotateY(0.4), second translated (0.5,0.45,0.4). Union volume
  1.8301593018, Intersection 0.1698407774, Difference 0.8301593316.
  All closed; volume identity error 4.465e-9.
- Ordinary sphere cut: 526 closed output triangles; isolated point tangent
  to the top surface (sphere radius .75 and center y=.25 in the 2-unit
  box) rejected because its boundary would contain a disconnected vertex
  link. The non-tangent test uses center y=.18.
- Coincident, disjoint, shared face, partial coplanar overlap and nested
  cubes: all three operations correct on each fixture; maximum volume
  identity error 6.662e-16.

### Seeded rotated pairs

Seed `0x7c5f94c835dab2a1`, the committed `boolean_suite` example.
Each pair attempts Union, Intersection and Difference independently on
closed embedded synthetic primitives with arbitrary fixed-seed rotations
and translations. Required relative volume identities are
`V(U)+V(I)=V(A)+V(B)` and `V(D)+V(I)=V(A)`, tolerance
1e-5 × max(1, V(A)+V(B)). Empty intersection is permitted.

| Family | Complete triples | Union | Intersection | Difference | Largest successful absolute identity error |
| --- | ---: | ---: | ---: | ---: | ---: |
| Box | 100/100 | 100 | 100 | 100 | 3.386e-8 |
| Sphere | 100/100 | 100 | 100 | 100 | 4.861e-9 |
| Cylinder | 100/100 | 100 | 100 | 100 | 6.197e-9 |
| Torus | 99/100 | 100 | 99 | 99 | 1.458e-9 |
| Total | **399/400 (99.75%)** | 400 | 399 | 399 | 3.386e-8 |

**1198/1200 individual operations succeeded.** Every successful nonempty
output passed the public closed-topology check and library self-intersection
validation. No rounded-edge collapse was needed in these random cases.
All 400 cases took ~27.856 s in this profile. The remaining exact reproducible
torus case #1 (zero-based) returned `Precision` for Intersection and Difference
rather than returning an f32-reversed ultra-thin source fragment:
first angles [-0.72327554, 1.0479105, -0.7559043], second
[0.05825472, -0.95708, 0.4637022], offset
[0.29786983, -0.068867296, -0.09427956]. The union succeeds.
The goal of at least 99% accepted complete triples per family is met on
this specific fixed suite, **not a mathematical guarantee of all meshes**.

### Forty sequential actual f32 mesh cuts

Every operation feeds the prior returned public BufferGeometry back as
the next left operand (not a hidden retained high-precision mesh).
Every result was nonempty, closed, positive and strictly decreasing in
volume; all 40 cuts succeeded in each sequence.

| Sequence | Successful cuts | Final triangles | Start → final volume | Final work | Exact-bit edge contractions | Elapsed |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| Disjoint surface pits | 40/40 | 18,924 | 512 → 500.54010804 | 21,922,076 | 0 | 42.589 s |
| Partly overlapping rotated/jittered pits, seed `0x58afd31b92c0aa17` | 40/40 | 15,666 | 512 → 494.48472102 | 14,535,394 | 2 | 52.476 s |

The two exact-bit contractions in the overlapping sequence occurred on
the 28th cut; the actual returned volume decreased from 500.02218967 to
499.58440332. The links and final manifold/geometry passed; these data
do not isolate a separate numerical volume loss attributable to the
two contractions.

### More than 50,000 input triangles

Synthetic 51,600-triangle sphere cut by a 288-triangle sphere: **success**,
51,636 output triangles / 25,820 unique retained geometric vertices, closed
and reduced positive volume. Work 24,651,115 under the default 50M cap;
observed wall time 1.974 s in the opt-level1 release profile. This exercises
the prior input-cap restriction, not the user's specific fox asset.

## Reproduce

From the repository root on a supported host:

```sh
cargo test --release -p lutinrs-three --test mesh_boolean_regression
cargo run --release -p lutinrs-three --example boolean_suite -- all
# Individual modes: minimal, fixtures, random 100, cascade 40,
# cascade-disjoint 40, dense.
```

For iteration-only profile parity, set `CARGO_PROFILE_RELEASE_OPT_LEVEL=1`;
normal release timing is separately recorded when available. The random
mode returns a nonzero code if any family fails its 99% complete-triple
threshold; the other modes reject any unexpected failure.

Remaining limits: a mathematically exact construction with arbitrary
precision output, fully general degeneracies and huge/ill-conditioned
arrangements is not provided by f32 BufferGeometry. True nonmanifold
tangent results or tiny unrepresentable facets can still reject explicitly.
The output checks are not weakened to meet a success-rate target. Continue
the user-side asset regressions, especially the exact production cutter
scenes and high-poly fox.

## Normal optimized release recheck

The exact algorithm/example/test source blobs in commit `16cd4a8253852afef4631cd5e9ad2a36071f6f37` were recompiled and run with **normal release optimization** (no opt-level override). The source blob IDs were checked against `git hash-object` of the actually built local files when publishing. Rust 1.101.0, isolated native Linux host; compile 55.42 s, executable whole suite exit status 0. Focused normal-release test: **4/4 passed**, 0.05 s. Normal release repeated the same 399/400 complete groups and 1198/1200 individual operations, same one torus case and two explicit Precision errors, and identical output counts/work/volume identities to the first profile. Observed elapsed times:

| Workload | Normal release wall time |
| --- | ---: |
| 400 fixed-seed pairs, three operations per pair | 23.9367 s |
| 40 sequential separate sphere pits | 35.2791 s |
| 40 sequential partly overlapping rotated sphere pits | 28.1661 s |
| 51,600-triangle input / 288-triangle cutter | 1.8719 s |

Complete normal-release suite stdout SHA256: `a65acd94b9eea4f85261c6682e8a37260444adfbd53a5bcb333d19da3f52ad24`. Iteration profile stdout SHA256: `06e4eaf357c5d1d631558a68a3d56dffba2f855064a2d42120fd2a88f4a19d91`. Timings are host wall time, not controlled benchmarking. No other features or platform tests were run.

## Game ground-plane regressions (iteration profile, after 7877311)

Native Linux, official Rust 1.101.0, actual public BufferGeometry API.
Only the Boolean regression target/examples were run. No other features,
Android/iOS runtime, or user-hardware results are claimed.

Two independent failure mechanisms were demonstrated with the unmodified
7877311 crate: constraint cavity replacement discarded interior vertices
(e.g. a later 32-sided coplanar cylindrical hole constraint had no target
endpoint in the triangulation); and public f32 rounding of adjacent
constructed vertices produced one/two-ULP sliver edges on ground-plane
cuts and tiny boxes. Interior points are now reinserted with original
identity. Adjacent small rounding edges can be contracted only within
bounded ULP distance, with a two-face manifold link, no merging two
authored vertices, bounded cumulative cluster extent, and unchanged
source-face validity/ultimate output geometry verification. Separate
statistics report same-bit and near-ULP contractions; corner provenance
remains the precontraction source face and barycentrics. No global weld.
The analytic full-sphere equator and cardinal longitudes now use exact
integer subdivision identities instead of f32 trigonometric residuals;
other angles and public partial-arc behavior are unchanged. This is a
primitive sampling correction, not a claim of a general near-coplanar
Boolean solution.

Actual iteration build (release profile opt-level 1, not normal release):
focused tests **6/6** including all six fixed ground-plane/elevated fixtures
and tiny boxes; coplanar cylinder holes **62/62**, sides 3–64 (closed and
difference volume within 1e-5). Tiny 0.005³ boxes gave union
2.0199999036639916e-7, intersection 4.799999286979472e-8, difference
7.699999874830232e-8; maximum volume identity error 7.940933880509066e-23,
with a scale-relative check.

The new ground-cascade suite uses eight fixed seeds, 40 attempts each,
uniform radius [0.25,0.5), x/z [-1.5,1.5), exactly y=0.5, 16×8 full sphere
and a 4×1×4 box. Random overlapping and non-overlapping cuts both occur;
every accepted public f32 output is the next input. Each rejected cut
counts as failed and the last validated output is retained. **318/320
(99.375%)**; per seed 40,39,40,39,40,40,40,40, with 14 no-op cuts,
maximum output 6258 triangles, two near-ULP contractions and zero same-bit
contractions. All accepted meshes returned positive nonincreasing volume
and closed topology; final pair-intersection checks remained enabled.
The failures are explicitly retained:
- seed 1 step 15, radius .31959730, x -.79498583, z .06562018, Precision.
- seed 3 step 30, radius .48229989, x -1.19749713, z -.07566833, Precision.

Both remaining failures are constrained triangulation's protected-edge
recovery (under investigation), not reported as successful cuts. These are
this suite's seeds, not the user's original random dataset. Before the
analytic cardinal correction, the original procedural sphere on the
candidate Boolean kernel showed only 114/320 in a separate diagnostic
harness; it generated the mathematically equatorial ring slightly below
the top plane as a consequence of f32 cos(PI/2). The exact same seed
distribution was retained for all reported runs. More arbitrary
near-coplanar mesh arrangements remain unresolved.

Run the new modes with the same example entry point:
`ground-cascade`, `ground-elevated`, `coplanar-holes`, `small-boxes`.
Normal release and other workloads are separate subsequent checks.

Ground-cascade stdout SHA256: `cc53c7508a2456c0de2b008d361b5c8885544bdaac7a337f7601f09bb0f581c1`.
Focused test stdout SHA256: `b6cb34ab9e6f21b84f79433818e449f5bc2492943bfb35f031c044ddee78e02f`.
Holes stdout SHA256: `0944dbd2286354c8480f0e24163a04903854116aacdb1858395bbf8e2c407921`.
Tiny stdout SHA256: `4fd4e4a2a32514996ad9fd16f2bf4024303dc8e2f636a422722b3690f7a13307`.

## Protected-edge recovery and exact shared-node follow-up

The intermediate 318/320 milestone had an important regression on the
older rotated-overlap cascade: cut 28 rejected. This section supersedes
that intermediate result only after the final regression checks below.

- A cavity can include a protected diagonal without the requested segment
  truly crossing that diagonal. When bounded cavity recovery fails, the
  original local triangulation is restored and the fallback flips only
  properly crossed, unprotected diagonals of convex positive quadrilaterals.
  A new diagonal must not cross the target. Every flip reduces crossed
  diagonals; work is bounded, and every protected edge is checked against
  the final local triangulation.
- Two distinct edges in the same validated embedded source can meet only
  at a common source vertex. If a constructed node was assigned to both
  edges, and its stored f32 coordinates are **exactly** those of that
  unique shared vertex, resolve the identity once for both operands and all
  propagated source-face constraints. Verify the source-face plane and
  barycentric bounds. Never alias two different authored vertices.
- Occupancy inference for a poorly conditioned fragment may traverse only
  source-triangulation edges that are not protected contact segments, have
  exactly two incident subfaces, and belong to the same operand. All
  reliable anchors and any weak observations must agree. A fragment with
  contradictory interior observations is ordinarily rejected; the sole
  exception is a sliver with two identical public-f32 corner coordinates
  (thus no representable area). Its temporary classification must be
  consistent with the protected region; if selected for the result, it
  must actually disappear by existing strict-link quantization. The final
  topology, orientation, and pair checks are unchanged.

In the old cascade's failing case, a constructed node had stored
coordinates identical to the common source vertex
(-.0908041, .4296415, 3.7468793) but a separate internal f64 intersection
identity. Two contradictory subfragments shared this same represented
coordinate at two corners. The diagnostic confirmed both had no
representable area. The eventual output still needs validated exact-bit
edge contractions; no arbitrary epsilon merge is used. A true
representable fragment with conflicting occupancy cannot take this path.

The new model suite uses the original repository example's **fur**, **leaf**,
**wood** and **vase** mesh geometry (no external assets). It independently
cuts each original mesh 40 times with fixed seeds 0x78ad2212 through
0x78ad2215. It uniformly chooses a source triangle, selects a
uniform-barycentric surface location, offsets the sphere center along its
normal by radius×[-0.2,0.5), and rotates the 16×8 cutter around X/Y in
[-0.7,0.7). Radius intervals respectively [0.08,0.18), [0.12,0.25),
[0.05,0.15), [0.07,0.15). Each accepted cut has complete topology/pair
validation, positive volume smaller than the original, and a closed
returned f32 mesh. These are independent cuts from each original, not
cascades, which are separately covered by the terrain suites.

A separate diagnostic timing build of the 8,000-triangle synthetic terrain
block (4×1×4, subdivisions 40×5×40; 224-triangle radius .4 sphere at
.17,.5,-.23) recorded five host samples under concurrent cloud load.
The dominant phases were input preparation/validation (157–263 ms,
1,529,836 work) and final output validation (141–173 ms, 1,524,738 work).
Constraints 1–2 ms / 15,490 work, fragments 3–4 ms / 54,398 work,
quantization 14–24 ms / 244,053 work, output 3–6 ms / 24,384 work.
Total 323–461 ms, same 8,128 output triangles and 3,392,899 work.
These are diagnostic wall-clock observations, not a comparison against
the user's Windows hardware or a speedup claim.

For a reproducible ordinary public API benchmark (including output
geometry/corner provenance bit digest, but excluding checking/digest from
the timed interval):

```sh
cargo run --release -p lutinrs-three --example boolean_terrain_bench -- 5
cargo run --release -p lutinrs-three --example boolean_model_suite -- all 40
```

The first actual normal-release terrain check returned 8,128 triangles,
three near-ULP contractions, zero exact-bit contractions, closed topology,
3,392,899 work and digest `b1f8dae18ef81467`.

### Final strict normal-release results

Actual native Linux normal release (Rust 1.101.0, no opt-level override);
all core Boolean source files used by these runs are the exact blobs
published with this follow-up. The separate r188 comparison fixtures
added upstream do not participate in these Boolean tests.

| Workload | Observed result |
| --- | --- |
| Focused regression tests | 6/6, 0.72 s |
| Exact-top ground cascades, 8 seeds ×40 | **320/320**, max 6,276 triangles, 3 near-ULP contractions |
| Elevated (y=.53) companion cascades, same seeds | **319/320** (99.6875%) |
| Coplanar cylinder holes, sides 3–64 | **62/62** |
| 0.005 box triples | **3/3**, maximum scale-relative identity absolute error 7.94e-23 |
| Prior separate cascade | **40/40**, 50.85 s under shared load |
| Prior overlapping rotated cascade | **40/40**, final 15,664 triangles, volume 494.48472103, elapsed 38.36 s |
| Prior rotated pairs | box/sphere/cylinder 100/100 each, torus 99/100; **399/400 complete triples**, 1198/1200 operations |
| Dense 51,600 input + 288 cutter | **success**, 51,636 output triangles, 25,820 geometric vertices, work 24,816,427 |
| Original fox body 50,204 triangles | **40/40** |
| Original tree leaves 39,296 triangles | **40/40** |
| Original tree trunk 28,772 triangles | **40/40** |
| Original vase 4,032 triangles | **40/40** |

All accepted results were checked by the full production output topology
and pair predicates, in addition to the benchmark's independent closed
topology/volume checks. Maximum model output 50,438 triangles and model
work 24,350,225. The overlap's cut 28 again succeeds, with two exact-bit
link contractions and volume 499.58440333. Its contradictory diagnostic
slivers were not selected for output (`discarded_conflicting_slivers=0`);
no contradictory representable face passed. Actual production old random
maximum identity absolute error 3.385081992490768e-8. Ordinary roundoff
volume differences are within the scale-specific suite tolerances.

Only two ordinary fixture categories had remaining explicit rejections:
elevated seed3 step30 (radius .48229989, x -1.19749713, z -.07566833,
Precision); and the already-known torus case1 Intersection/Difference
Precision. No bad topology/physical volume result was accepted in this
suite. Do not infer a proof of arbitrary exact mesh CSG for all possible
input, nor equality to the user's independent random seeds. Point tangent,
unrepresentable narrow features, ill-conditioned or nonmanifold input can
still reject; no general distance-based weld or validation bypass is used.

All timings are actual host wall time under varying concurrent load,
not a controlled performance comparison or user Windows measurements.
Only Boolean-related example/test executions were performed.
- `42105576f4f8c734a5b1a8fcf9e2591b09c7cc9c88b185bed64b9840eb6c6bc1`  strict-focused.log
- `faf373c8eca878adc9a9150cdaf85a89a5e4e4c4ee71e17381e5739ba7b8199d`  strict-overlap.log
- `e29e0a1dc6528b5d56d7a52da324c8594c76a34de19c2dcbd3bac2b3a1233202`  strict-disjoint.log
- `ab9bbe02d88b1b15df9c53786a6fa0aac4aeb7214419f816f66d48582f8dc484`  strict-random.log
- `5121515ea4f16ce522b788c0bbdc2a400233c512bad672b1a03b8a6361e40a06`  strict-dense.log
- `5b8c4dd63c5ce94910be675d75b1e28a9ebad18c2d86c6af53ae43337f5e1875`  strict-ground.log
- `e58b223130baebe3cb78346c00e38f473063991db169cce8962ad25d1f88d396`  strict-elevated.log
- `c323053430ce5cfcdbf55687a2a667cef4fbd9c1dbd34b9b8348a1b0ed480cd5`  strict-holes.log
- `4fd4e4a2a32514996ad9fd16f2bf4024303dc8e2f636a422722b3690f7a13307`  strict-tiny.log
- `18ec2f6d368639fafc6688de1689ead364bba1729a2f05b82a81b8a0cda7bc55`  strict-models.log
