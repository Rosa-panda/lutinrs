# Logical frame graph (source-only foundation)

`gpu/src/frame_graph.rs` provides an independent, bounded, CPU-only planner for
**caller-owned logical graphics data**. It consumes existing checked
`BufferDescriptor`, `TextureDescriptor` and `image::ImageDescriptor`, never a
native resource handle, allocation, shader or command. This module does not
execute GPU work, transition layouts, create barriers, allocate/alias physical
memory or provide asynchronous scheduling. Native capability/format checks
remain the responsibility of the backend.

References for the dependency and subresource vocabulary:

- [Vulkan synchronization and cache control](https://docs.vulkan.org/spec/latest/chapters/synchronization.html)
- [Khronos synchronization examples (including RAW/WAR/WAW)](https://docs.vulkan.org/guide/latest/synchronization_examples.html)
- [VkImageSubresourceRange](https://docs.vulkan.org/refpages/latest/refpages/source/VkImageSubresourceRange.html)

## Public data contract

1. `FrameGraph::import(descriptor, InitialContents)` records a caller-declared
   external resource, possibly partially initialized. `add_transient` always
   begins undefined. No external data are inspected. The IDs are graph-local.
2. `add_pass(name, Vec<Access>)` checks descriptor kind, required usage,
   nonempty byte interval or whole-mip/layer range, write effect, and within-pass
   overlap. Any overlapping pair involving a write within one pass is rejected;
   a single `ReadWrite` declaration can describe an atomic logical pass
   contract, but the planner does not determine internal synchronization.
   Overlapping read-only declarations are accepted.
3. `depends_on(pass, predecessor)` adds an explicit directed edge between
   admitted pass IDs. It does not implicitly override declared data flow.
4. `compile()` examines every pair of earlier/later pass accesses on the same
   resource. RAW, WAR and WAW flags are recorded for actual interval
   intersections. Read/read incurs no data-hazard edge. Dependencies aggregate
   kinds across accesses; `hazards()` retains the exact resource, local access
   indices and overlap. This is deliberately conservative (not a transitive
   reduction or a minimized native synchronization plan).
5. The deterministic topological order picks the smallest ready PassId.
   Declaration order defines implicit hazard direction; explicit dependencies
   can reorder independent passes but cannot reverse hazards without a cycle.
   A cycle returns blocked IDs (which can include nodes downstream of the cycle,
   not just the cycle participants).
6. Initialization is evaluated in that chosen order, with all reads checked
   before the pass's write effects. Buffer state is a sorted union of byte
   intervals, and texture state is one bool per (mip, layer). Transient reads
   require previous defined contents. Full imported data are caller promises;
   regions are validated unions of caller promises. Reading an actual
   uninitialized region returns an error, with no partial plan returned.
7. `WriteEffect::Define` explicitly promises the declared region is fully
   written and retained after this pass; `Preserve` does not initialize any
   previously undefined portions; `Discard` marks the entire selected region
   undefined even if it was previously initialized. A read-only access must
   have the preserve effect. A read/write access must have defined old data.
   If operation coverage is uncertain, declare Preserve; the planner does not
   inspect shaders, draw coverage, stores or copy commands.
8. TextureDescriptor is one-layer; ImageDescriptor preserves shape and multiple
   layers (cube layers are faces). A selected subresource covers all texels,
   depth slices and samples in that mip/layer, conservatively treating combined
   depth/stencil as one region. No partial texel rectangle, separate aspect,
   packed physical offsets or raw memory interpretation. Define on combined
   depth/stencil promises *both* aspects were fully defined; single-aspect
   writes cannot make a combined previously undefined region defined.
9. `compile()` computes inclusive first/last use indices in its chosen serial
   order. It assigns a candidate transient reuse slot only for the same exact
   descriptor (including usage, format, size, shape, mips, layers, samples and
   view enablement) with previous last < next first. Imported resources never
   share these slots; unused resources have no lifetime/slot. Logical contents
   remain independent and new transient occupants never inherit old contents.
   First-fit is deterministic, not a claim of globally optimal allocation.
   `reuse_boundaries()` records predecessor completion and successor entry
   alongside each slot. **These are only suggestions valid for this exact
   serial order**; a caller using a parallel/reordered executor must establish
   the reuse ordering and revalidate or omit the optimization. Actual native
   aliasing, allocation compatibility, synchronization and layout/lifetime
   transitions are explicitly not provided here.

The implementation is capped at 512 resources, 256 passes, 4096 accesses,
64 accesses per pass, 4096 imported initial regions, 32768 subresources per
texture/image, 262144 subresources across the graph, and 65536 retained hazard
pairs. Pass diagnostic names are capped at 256 bytes. Edge matrix is at most
256×256; detailed comparisons and tracked coverage are bounded. The planner
never allocates buffer-sized state from an arbitrary buffer byte count.
Limits reject excess work; admission checks precede mutation, compile is
read-only, and failures do not affect any caller native resource.

## Illustrative use (not run or compiled in this source stage)

```rust,ignore
use lutinrs_gpu::{BufferDescriptor, BufferUsage};
use lutinrs_gpu::frame_graph::*;

let desc = BufferDescriptor::new(
    128, BufferUsage::COPY_DESTINATION | BufferUsage::VERTEX
)?;
let mut graph = FrameGraph::new();
let geometry = graph.add_transient(ResourceDescriptor::Buffer(desc))?;
let upload = graph.add_pass("upload", vec![Access::Buffer {
    resource: geometry,
    range: BufferRange { offset: 0, length: 128 },
    kind: BufferAccess::CopyDestination,
    effect: WriteEffect::Define,
}])?;
let draw = graph.add_pass("draw", vec![Access::Buffer {
    resource: geometry,
    range: BufferRange { offset: 0, length: 128 },
    kind: BufferAccess::Vertex,
    effect: WriteEffect::Preserve,
}])?;
let plan = graph.compile()?;
// The logical dependency is upload -> draw (RAW), with overlap 0..128.
// The actual upload, synchronization, draw and resource creation are external.
// plan.order(), plan.dependencies(), plan.hazards() are immutable views.
# Ok::<(), Box<dyn std::error::Error>>(())
```

Local validation targets: adjacent/disjoint byte ranges, touching intervals and
overflow, mixed read/write hazards, disjoint mips/layers, imported partial
regions, discard and partial-write undefined reads, within-pass overlap,
explicit backward edges/cycles, deterministic order, and exact descriptor
reuse with intervening unused/imported resources. No tests or compilation
were run as requested for this source-only stage.
