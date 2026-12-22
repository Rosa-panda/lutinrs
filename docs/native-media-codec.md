# Direct NDK byte-buffer audio codec

LutinRS directly owns Android `libmediandk` AAC-LC encoder and decoder handles.
The current scope is application-provided PCM/encoded bytes, mono or stereo,
standard sample rates through 48 kHz, and a bounded synchronous worker data
path. No microphone, camera, network, protected-media APIs or playback are
included. The PCM data plane can be composed with the separate native audio
module without using Java callbacks for each audio packet.

- Configuration and output formats have independent RAII ownership.
- Input queue performs one checked memcpy into an exclusive native slot.
  A too-large input retains the slot for a retry, rather than dropping it.
- Output packets borrow the actual NDK memory while exclusively borrowing the
  codec, explicitly release or release at drop, and fail closed after a
  native error. The legacy Java-style `offset` must not be applied: NDK
  getOutputBuffer already returns the position of valid data. Length is
  constrained by the returned buffer descriptor and native capacity.
- EOS is distinct from would-block, format change and buffer change.
  The app owns deadlines/worker scheduling; there is no automatic network,
  capture or repeated retry loop. `close` reports stop failure.
- The ABI script uses `off_t`/C long for queueInputBuffer on each ABI rather
  than assuming all offsets are 64-bit. Output fields follow NDK natural C
  layout, including the 64-bit timestamp.

Sources: [NDK Media reference](https://developer.android.com/ndk/reference/group/media),
[MediaCodec state transitions](https://developer.android.com/reference/android/media/MediaCodec),
and [pinned AOSP NdkMediaCodec.cpp](https://android.googlesource.com/platform/frameworks/av/+/e28ca0c3d70c67cda2a09dc2d663a3395b13c779/media/ndk/NdkMediaCodec.cpp).
The implementation does not copy AOSP code or link another codec wrapper.
Four NDK ABI header checks are in CI. The disposable Android fixture
encodes four synthetic silent PCM buffers and decodes the resulting AAC
packets to EOS, verifying nonempty and bounded decoded PCM. No real audio,
hardware codec performance or timing result is inferred.
