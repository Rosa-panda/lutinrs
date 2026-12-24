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
The API 35 example uses the producer with AAudio silence, and separately
checks patterned stereo in software only. No audible media or timing
improvement is claimed.

For sources that can fail mid-frame, `try_push_generated` returns the
source error separately from ring closure. The entire attempted prefix
is discarded on failure even when one contiguous span had already been
written. Existing published data remains available; the caller owns any
external generator cursor or side effects.
