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
