# Generate PCM directly in the app ring

Use `PcmProducer::push_generated` on the producer thread when a source
can compute interleaved samples on demand. The ring visits only the
accepted whole-frame prefix, in ascending frame/channel order across its
two possible writable regions. It publishes the head once, after both
regions are complete. Existing direct-slice and codec-byte transfer
paths remain available. No temporary PCM allocation is made by the ring;
the caller still owns the generator's work, timing and side effects.

If a generator unwinds, that batch never becomes visible to the
consumer; external generator side effects do not roll back. A closed or
full ring does not invoke the generator. The design follows explicit
write-then-publish SPSC chunk ownership, as also used by
[rtrb WriteChunk](https://docs.rs/rtrb/latest/rtrb/chunks/struct.WriteChunk.html).
For a pause, preroll or other intentional silence, use
`producer.push_silence(frames)`. This fills the same accepted ring prefix
with the sample type's canonical zero without a temporary array or a callback
per sample. Its result is the number of committed frames, just like
`push_generated`; a full ring accepts zero and a retired ring returns an error.
The API 35 example uses this path for AAudio silence and separately checks
patterned stereo generation in software only. No audible media or device
timing improvement is claimed.

For sources that can fail mid-frame, `try_push_generated` returns the
source error separately from ring closure. The entire attempted prefix
is discarded on failure even when one contiguous span had already been
written. Existing published data remains available; the caller owns any
external generator cursor or side effects.

## Drop queued software PCM at a source boundary

The sole producer can call `request_discard_queued` to mark its current
write cursor. The consumer applies the newest observed cutoff before
taking its next frames; incoming frames after that cutoff are not discarded
by the request. The consumer alone advances its read cursor, using the
same release step that safely returns storage to the producer. A request
does not free space until the consumer processes it, and cannot recall
frames from an in-flight render or from AAudio's native output buffer.
Pause, native flush, and any app timeline reset stay explicit. This path
does not allocate, block, or call JNI from the render callback. See
[Rust atomic ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html)
and [Linux SPSC circular-buffer ownership](https://www.kernel.org/doc/html/latest/core-api/circular-buffers.html).
The patterned regression is software only; it is not a playback timing
or acoustic result.
