# Direct NDK byte-buffer audio codec

Use `native::MediaCodec::aac_encoder` or `native::MediaCodec::aac_decoder`
(feature `media-codec`) for Android `libmediandk` AAC-LC handles.
The current scope is application-provided PCM/encoded bytes, mono or stereo,
standard sample rates through 48 kHz, and a bounded synchronous worker data
path. No microphone, camera, network, protected-media APIs or playback are
included. The PCM data plane can be composed with the separate native audio
module without using Java callbacks for each audio packet.

- Configuration and output formats have independent RAII ownership.
- Input can use one checked memcpy or generate initialized bytes directly
  inside the exclusive native codec slot with no app staging buffer. A
  too-large input or an unwinding generator retains the slot for retry and
  never submits a partial packet.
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

## App-owned AAC container I/O

The direct MP4 muxer consumes a caller-authorized **empty** regular file,
validates the AAC output format, writes encoded access units in timestamp
order, and returns the original file only after explicit stop/delete.
It never opens paths, appends, truncates existing files or supplies geodata.
The extractor owns a bounded file descriptor region, validates track count,
selects a single AAC track, and reads complete unencrypted samples directly
into caller storage. A too-small destination leaves the sample pending,
without a partial read or advance. A missing `AMediaExtractor_getSampleSize`
symbol returns `MediaContainerError::DeviceUnsupported { requires }` rather
than guessing a size. A null extractor or muxer handle returns `Unavailable`;
check resources and file access before retrying.

Sources: [NDK MediaExtractor and Muxer reference](https://developer.android.com/ndk/reference/group/media),
[AOSP muxer implementation](https://android.googlesource.com/platform/frameworks/av/+/e1368e4257fa747e78eee204f136e67e176fbef9/media/ndk/NdkMediaMuxer.cpp)
and [AOSP MediaSampleReaderNDK](https://android.googlesource.com/platform/frameworks/av/+/92da43cc21656232d89cd886e504e69bafd39128/media/libmediatranscoding/transcoder/MediaSampleReaderNDK.cpp).
The disposable fixture exclusively creates an app-cache file from
the synthetic AAC output, finalizes and extracts every access unit, checks
byte identity and order plus too-small-buffer behavior, then deletes only
the newly created file. No personal media or network input is accessed.

### Direct extractor-to-decoder input

After selecting an AAC track, pass its AudioSpecificConfig to an AAC decoder
and use `AacMediaExtractor::queue_sample`. The extractor validates metadata
and reads one complete unencrypted sample into the codec's dequeued native
buffer. Rust adds no staging buffer or extra payload copy; Android's
extractor still writes into the codec memory. WouldBlock, insufficient
capacity and submission failure leave the extractor at the same sample.
A short native read fails closed and is never submitted. EOF is reported
separately; the caller drains the decoder and decides when to send EOS.
An encoder is rejected before either native queue is touched.

The disposable API35 fixture verifies this path on its own synthesized AAC
file, checks that submitted sample lengths, timestamps and order match the
ordinary extraction path, and drains decoded PCM. See the public
[NDK media contract](https://developer.android.com/ndk/reference/group/media)
and [AOSP extractor API implementation](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/NdkMediaExtractor.cpp).

### Decode a stored APK asset

For an uncompressed media asset, call `Asset::try_region` then pass the
owned extent to `AacMediaExtractor::from_asset_region`. This opens the
asset's start and length in the installed APK without exposing the APK
descriptor or copying the asset to a temporary file. A prior Rust reader
seek does not alter the native extent. Deflated APK entries cannot supply
a region; use a stored entry for this path.

The cloud fixture packages a small synthetic silent clip
as both a stored and a deflated APK entry. The fixture reads the stored
nonzero archive offset, decodes all five AAC access units to PCM, and
requires that the deflated entry cannot supply a native descriptor. To
regenerate the fixture, use system FFmpeg, then base64-encode the output:

```sh
ffmpeg -f lavfi -i anullsrc=r=48000:cl=mono -t 0.085333 \
  -map_metadata -1 -fflags +bitexact -flags:a +bitexact -c:a aac -b:a 48k \
  -movflags +faststart -use_editlist 0 fixture.mp4
base64 fixture.mp4 > tools/validation/bundled-aac.mp4.b64
```

### Finalize and publish AAC atomically

`AtomicAacMp4Muxer` writes encoded AAC access units to a private staging
inode in a caller-opened app directory. It publishes the replacement only
after Android has finalized and closed the MP4 muxer, the staged file is
synced, and the same-directory rename succeeds. A failed directory sync
after that point is reported as published but unsynced; it is not rolled
back. Dropping the muxer leaves any prior published output unchanged.

The disposable fixture verifies an aborted mux and a pending replacement
cannot change the previous bytes, then rereads every access unit from the
published replacement. An already-open reader still sees the old inode.
See the [NDK media muxer contract](https://developer.android.com/ndk/reference/group/media#AMediaMuxer_stop).


### Unencrypted AVC directly to an app surface

`AvcSurfaceDecoder` accepts complete Annex B AVC access units and separate
SPS/PPS for an app-owned `NativeWindow`. The codec producer exclusively borrows
the window, and the decoded output guard either discards or submits its native
slot exactly once. Timed submission uses a tagged CLOCK_MONOTONIC deadline.
Frames are not read back into Rust by the decoder. Codec availability, consumer
capacity, actual visible presentation time, and native decoder working memory
are not guaranteed by this wrapper. The disposable fixture separately consumes
its own offscreen YUV frames to verify their submitted timestamp and synthetic
pixels; it does not access the display, camera, or protected media.

References: [MediaCodec codec-specific data and output surfaces](https://developer.android.com/reference/android/media/MediaCodec),
[NDK timed output](https://developer.android.com/ndk/reference/group/media#amediacodec_releaseoutputbufferattime).


Use `AvcMediaExtractor` with a bounded app-owned file descriptor extent for
direct container playback. The track supplies the AVC codec-specific data;
the native extractor writes each complete unencrypted access unit into the
dequeued codec slot without a Rust payload buffer. Backpressure leaves the
current extractor sample unconsumed. The caller still queues EOS and drains
output. The API 35 fixture checks the order and timestamps of two synthetic
MP4 frames and observes the selected frame in the app's own consumer.


### Select a decoder and handle unsupported sizes

With `media-codec` enabled, `extractor.open_decoder(index, window, None)?`
selects the track and opens the system decoder. Both operations report
`MediaContainerError`; `Codec` and `Io` retain their underlying errors.
If opening fails, no sample has been consumed. Retry on the same track
with `Some(component_name)` to select an available component explicitly.
For separate setup use `AvcSurfaceDecoder::from_track_format_by_name`
or `new_by_name` with an ASCII `&CStr`. There is no silent fallback and
no component name is guaranteed to exist on every device.

On API 36+, when the NDK codec store can identify the allocated AVC
component, the library checks its advertised video size before configuration.
A negative answer returns `MediaCodecError::UnsupportedVideoSize { width, height }`
for either encoder or decoder. An older system or missing capabilities leave
validation to the codec. Positive results do not guarantee stream support;
continue checking output, EOS and deadlines. The examples use synthetic
160×160 clips, not a hard-coded minimum for applications.

The Runnable fixture checks the actual image format of the default MP4
decoder. When it is neither YUV_420_888 nor YV12, the fixture explicitly
requests `c2.android.avc.decoder` for CPU pixel comparisons only. The
surface transfer and cancellation checks still use the default component.
This is a test policy, not an automatic fallback in the library.

### Seeking without re-creating the decoder

For the same coded format, first account for frames already submitted to the
app's Surface, then use `flush_for_seek` and `seek_sync`. The extractor returns
the actual previous, next, or closest sync sample without consuming it. Decoder
flush drops pending native input/output and clears EOS. Flush before the first
observed output or format change is rejected to avoid Android's early-flush
codec-specific-data loss. Queue the returned sync sample to resume. Decoder
flush does not drain previously submitted Surface images or support switching
the media format. See [Android MediaCodec seeking guidance](https://developer.android.com/reference/android/media/MediaCodec#seeking-adaptive-playback-support).


### EGL into the native AVC encoder

A native surface encoder owns its generated input window and a separate
bounded codec output side. Borrow them together via `split`, choose
`EglDisplay::recordable_window_config`, and submit a rendered frame using
`swap_at_presentation_time`. Drain codec output while feeding the producer;
the Surface can block when output isn't serviced. Release the producer
borrow before EOS, then continue draining. The encoded packet guard owns its
slot until release. This path never stages raw app pixels in Rust; the smoke
fixture holds only two compressed test packets for an independent decode.

The [Khronos recordable config](https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_recordable.txt)
and [presentation-time extension](https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_presentation_time.txt)
are checked at runtime. Encoder availability and actual timestamps vary by
platform; the sample uses media-relative input timestamps, no display timing.


### Publish a finalized AVC MP4

Use `new_with_orientation` on the AVC writer, atomic AVC writer, or paired
AVC/AAC writer when a video needs a playback rotation hint.
[AMediaMuxer_setOrientationHint](https://developer.android.com/ndk/reference/group/media#amediamuxer_setorientationhint)
is called before start with one of 0, 90, 180 or 270 degrees, as declared in
the [NDK header](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/include/media/NdkMediaMuxer.h).
This changes a container matrix only; it neither rotates the encoded
frames nor promises a particular player's behavior. The existing
constructors do not set a hint. The Android fixtures extract 90 degrees
from standalone AVC and 270 from the AVC track of a paired file while
comparing payloads, sync status and timestamps.

For an exact final sample duration, mark the last presentation boundary
with `end_at` or the paired writer's `end_video_at` / `end_audio_at`. An
explicit end must be strictly later than the last accepted sample and is
final for that track; its sibling remains independent. The bridge sends a
zero-length EOS timing marker, not an extra sample. All supported Android
releases honor the marker; the compatibility query
`mp4_explicit_track_end_supported()` always returns `true`.
The behavior is documented in the upstream
[MPEG4 writer change](https://github.com/LineageOS/android_frameworks_av/commit/e95bf12f916f39112cc4a7b6d31b92e68001b870).
Native failure leaves an atomic
export unpublished; successful finalization still depends on the usual
file commit. Android can represent durations only in container timescale
ticks. See [MediaMuxer last-sample timing](https://developer.android.com/reference/android/media/MediaMuxer#writeSampleData(int,java.nio.ByteBuffer,android.media.MediaCodec.BufferInfo))
and the pinned [AOSP MPEG4 writer EOS handling](https://android.googlesource.com/platform/frameworks/av/+/51b882c2a996be51f4fd2108348949e7435dcbbb/media/libstagefright/MPEG4Writer.cpp).

Use an encoder's AVC track format and output frames with strictly increasing
presentation times. `AvcMp4Muxer` begins at a sync frame and borrows an existing
encoded packet without a Rust staging buffer. Put codec-specific data in
the track format, not in the sample stream; this first path excludes reordered
B-frame output and does not synthesize an audio track. `AtomicAvcMp4Muxer`
writes on a private inode, closes native muxing, then commits the app-local
destination. Abort leaves the previous named file intact. Existing readers
remain on their original inode. The fixture remuxes two known AVC samples
and reopens with native extraction to check bytes, sync flags and relative PTS.

See [Android NDK muxer sample ordering](https://developer.android.com/ndk/reference/group/media#amediamuxer_writesampledata).


### Publish paired AVC and AAC atomically

`AtomicAvcAacMp4Muxer` registers video and audio formats up front and writes
borrowed encoded access units to distinct native tracks in one staging inode.
Keep timestamps in a common media time base and interleave the tracks before
calling the muxer; this component does not retime or resample. Each lane has
its own ordering checks, and video starts on a sync frame. A completed export
requires both lanes to contain samples. Native finalization precedes
publication, so an incomplete lane cannot replace an existing complete file.
The fixture uses only generated audio/video, then opens both tracks and
compares exact payloads and times.

### Decoder PCM directly into the app audio ring

An AAC decoder remembers only PCM16 rate and channel count from its own current
output format. Per the [MediaFormat PCM contract](https://developer.android.com/reference/android/media/MediaFormat#KEY_PCM_ENCODING),
an omitted encoding means signed PCM16; an explicit different encoding or
non-raw audio does not qualify. The [MediaCodec raw audio contract](https://developer.android.com/reference/android/media/MediaCodec#rawAudioBuffers)
uses native byte order. Each new format event invalidates old metadata.
`CodecPacket::feed_pcm16` requires the destination's real sample rate and the
same interleaved channel count; it does not resample or reinterpret compressed
packets.

The borrowed output bytes go straight into the preallocated PCM ring. Byte
copies tolerate a source buffer without i16 alignment, preserve native byte
order, and publish only whole frames. On backpressure retain the codec packet,
advance by the number of frames accepted, and retry after draining the ring.
Host tests check unaligned stereo, wrap and full-ring behavior. The disposable
Android AAC fixture compares exact bytes against the drained PCM, with no
microphone, playback, or external media. The path avoids an intermediate
conversion allocation; it is not end-to-end zero-copy.

### Informational surface-decoder render observations

The app-owned AVC surface decoder can register the public
[NDK render notification](https://developer.android.com/ndk/reference/group/media#a-mediacodec_set-on-frame-rendered-callback)
before output polling. If the callback symbol is absent, registration returns
`MediaCodecError::DeviceUnsupported { requires }`. This is not asynchronous
input/output buffer mode.
The native callback copies only timestamps into a coalescing Rust snapshot
and uses a nonblocking FD to wake the app. No user code runs on the codec
thread, and the callback carries an opaque token rather than a Rust pointer.
An unpublished or missing callback does not change which output buffers were
submitted, visible at the app consumer, or actually presented on a display.

Stopping removes the token and closes the observer before the explicit
native unregister. Late notifications cannot access freed memory or update
the final snapshot. Do not flush while observing; stop observation first,
and use a new decoder if another independent observation is needed.
The bounded snapshot may coalesce or discard samples during contention.
The fixture verifies the event's media time for a submitted synthetic frame
and verifies retirement; it does not read physical display timing.

Reference: [AOSP NDK render callback registration and dispatch](https://android.googlesource.com/platform/frameworks/av/+/e8898de104/media/ndk/NdkMediaCodec.cpp).


### Request an AVC synchronization frame

The app-owned AVC Surface encoder can ask for a sync frame with the public
`AMediaCodec_setParameters` contract. The Rust output guard can issue
the request while EGL borrows the input Surface. The parameter format is
allocated only on this explicit control path, transfers no ownership, and
is not consulted in the packet loop. Requests after end of input are rejected.
A native OK is not proof of a keyframe: inspect the real later packet's
`CodecPacketInfo::is_sync` and timestamp.

Sources: [NDK media parameter lifetime and behavior](https://developer.android.com/ndk/reference/group/media#AMediaCodec_setParameters)
[AOSP native parameter forwarding](https://android.googlesource.com/platform/frameworks/av/+/05b5120253a087a84f158a7e55737698269e8ae8/media/ndk/NdkMediaCodec.cpp),
and [Android request-sync parameter](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android13-release/media/java/android/media/MediaCodec.java).
The disposable fixture uses an interval longer than the synthetic sequence,
checks one non-sync packet before issuing the request, requires a subsequent
real sync flag, and decodes the app-generated EGL colors. The assertion accepts either of the
two later packets to honor the codec's asynchronous hint contract. It does not
measure hardware encode throughput.


### Adaptive AVC controls

`AvcEncoderControls` can send a bounded target bitrate and a sync-frame
request together using one native parameter object. Validation uses the
same bitrate range as initial setup. An empty change or invalid rate is
rejected before Android is called; the Surface and codec remain owned by
the app. The running synthetic fixture checks native acceptance of a new
target alongside a sync request and verifies a subsequent sync packet.
It does not claim that the configured rate was actually reached or that
all fields take effect atomically.

Source: [MediaCodec dynamic video bitrate parameter](https://developer.android.com/reference/android/media/MediaCodec#PARAMETER_KEY_VIDEO_BITRATE).


### Diagnose the actual native codec component

`component_name` borrows a started app-owned AAC or AVC codec and returns
the owned NDK result paired with `AMediaCodec_releaseName`; it does not copy
or enumerate names. If either symbol is missing it returns
`None`. An empty or null result on a successful getter is an error, not a
fictional component. The guard cannot outlive or close the same codec.
A component name is useful for diagnostics but does not establish hardware
acceleration, performance, or effective bitrate.

Sources: [public NDK name lifecycle](https://developer.android.com/ndk/reference/group/media#AMediaCodec_getName),
[AOSP getName/releaseName allocation pair](https://android.googlesource.com/platform/frameworks/av/+/05b5120253a087a84f158a7e55737698269e8ae8/media/ndk/NdkMediaCodec.cpp).
The fixture reads the app encoder and decoder without publishing vendor names.


### Read negotiated and per-packet native formats

`accepted_input_format` exposes the configured codec's native input format
rather than echoing the original request. `buffer_format` on a live packet
or Surface frame addresses its exact dequeued index, not the most recent
format-change event. These opt-in diagnostic queries return `None` if the
corresponding symbol is missing. Each `CodecFormat` owns its native allocation and
survives releasing the packet or closing the codec. There is no allocation
or query in the normal output loop unless called. Format information alone
does not expose pixels or establish effective bitrate.

Sources: [public NDK codec format getters](https://developer.android.com/ndk/reference/group/media#AMediaCodec_getBufferFormat),
[AOSP returned native format ownership](https://android.googlesource.com/platform/frameworks/av/+/2c97e3371f0d33cf7805c48c4b89534841afc781/media/ndk/NdkMediaCodec.cpp).


### Handover between app-owned decoder Surfaces

`retarget_output` uses the public API 21 NDK switch without reopening the
AVC decoder. The Rust owner takes a new compatible window borrow on success
and no longer retains the old one. It refuses a held slot, active render
observation, or end-of-input; on native failure it closes the decoder rather
than claiming which surface retained the stream. Previously submitted images
may remain with the old consumer and still need normal release.

The disposable fixture decodes two app-synthetic frames onto one offscreen
consumer, withholds later access units until that consumer has delivered
both old images and the switch completes, then decodes two onto a second
consumer using one decoder. If the third picture is a sync frame, the
fixture sends EOS and drains the first pair, then flushes before switching:
some components buffer both pictures until EOS. Otherwise it keeps the
continuous stream so the third picture retains its references. It requires
correct timestamps and colors and no unexpected queued output. No camera, display
capture, or protected buffer is used.

Sources: [NDK Surface switch](https://developer.android.com/ndk/reference/group/media#AMediaCodec_setOutputSurface),
[Android compatibility and decoder state contract](https://developer.android.com/reference/android/media/MediaCodec#setOutputSurface(android.view.Surface)).

### Native extraction from app-owned sealed memory

The AAC and AVC extractors accept a bounded region of `SealedAppMemory`.
Rust duplicates its descriptor and uses the public
[AMediaExtractor_setDataSourceFd](https://developer.android.com/ndk/reference/group/media#amediaextractor_setdatasourcefd)
contract. The caller may drop its original sealed-memory object after open.
Extraction creates no named file, does not take write access, and does not
copy media bytes into an intermediate Rust buffer. Starting from a compressed
APK asset does require decompression and initially filling the sealed region;
an uncompressed asset should use the existing APK descriptor extent instead.

Android API 35 rejected the publicly defined custom callback attachment
during development. This implementation does not use an unverified custom
source, retry a private service, or represent anonymous descriptor extraction
as callback validation. The disposable fixture compares the exact synthetic
AAC access units and end of stream against the stored APK descriptor path.

The AVC fixture writes the generated media into an anonymous memory extent
between distinct sentinels, then opens the exact non-page-aligned offset and
length. It drops the original descriptor, checks AVC track geometry and
compares both packets and their timestamps byte-for-byte against a regular
descriptor. It also checks sync seek from between the packets and a bounded
end of stream. The immutable stored length is used to reject empty,
overflowing, or out-of-range extents before duplicating the descriptor. This does not validate recording, playback to a display or
arbitrary externally provided media.

For compressed APK assets, `Asset::seal_range` streams the bounded
extent directly into the temporary writable mapping before sealing it.
It avoids asking Android for a whole-asset view and restores the original
asset cursor before publishing the descriptor. The fixture checks the cursor
after both a rejected range and a successful stream. An uncompressed asset
still benefits from the cheaper existing APK descriptor extent. See the
[NDK asset seek and read contract](https://developer.android.com/ndk/reference/group/asset).

The end-to-end fixture also relays that sealed APK descriptor through a
private same-process Binder endpoint before creating the AAC extractor.
The test checks that the relayed descriptor names the same anonymous
inode, drops the earlier owners, then compares access units to the stored
APK control. The parcel carries a descriptor, not the media payload.


### Check native codec metadata sizes without copying

`CodecFormat::buffer_len(key, limit)` reads only the length reported by
[Android's AMediaFormat_getBuffer](https://developer.android.com/ndk/reference/group/media)
and issues no Rust-side allocation or payload copy. Absent or wrong type
is `None`, an existing empty entry is `Some(0)`, and a reported size
above the caller's limit is an error. No native pointer is exposed.
Use `buffer` if you need an independently owned byte copy.

The AVC MP4 writer's preflight checks both configuration entry lengths
instead of copying both just to discard their contents. Existing decoder
configuration still obtains bytes when it actually needs them. See
[AOSP's format getter](https://android.googlesource.com/platform/frameworks/av/+/master/media/ndk/NdkMediaFormat.cpp)
for the typed entry and length behavior. The Android fixture compares
limits, absent/wrong types, and actual lengths against owned copies from
the synthetic AVC track. This avoids two Rust allocations at that check;
it is not a codec-throughput benchmark.


### Inspect or skip a positioned AVC/AAC sample

After selecting one track, `peek_sample` returns its current validated
length, actual timestamp and sync flag without consuming the sample, copying
its payload into app storage, or acquiring a codec slot. A successful
`skip_sample` returns the metadata of the one sample skipped, not the next
one. Repeated peeks, capacity rejection and decoder backpressure preserve
the same metadata until native advance or seek. Neither shortcut accepts
encrypted samples. Native demuxing may still buffer source data internally,
and the public NDK advance result does not distinguish EOF from native
advance errors. Skipping a frame does not make later dependent frames
decodable; use sync seek when restarting an AVC decoder. Keep the source
generation immutable while an extractor is open.

The disposable fixture checks a repeated preview, a short-buffer rejection,
an exact two-sample AVC skip/seek sequence ending in EOF, and AAC preview
and skip after replay on the same source. See [NDK extractor reference](https://developer.android.com/ndk/reference/group/media#amediaextractor_getsamplesize)
and [AOSP extractor implementation](https://android.googlesource.com/platform/frameworks/av/+/android-cts-9.0_r2/media/ndk/NdkMediaExtractor.cpp).

### Seek a bounded AAC track without reopening it

`AacMediaExtractor::seek_sync` uses the public NDK sync modes through
`MediaSyncSeek` and reports the actual validated access unit, leaving it
positioned for preview, copy, or direct codec input. The AVC-specific
`AvcSyncSeek` name remains valid. Out-of-range native timestamps are
rejected without moving a successfully positioned sample. A native seek
failure retires the extractor's ambiguous position. This does not seek or
clear a decoder, PCM queue, or device stream; an app reusing its drained
AAC decoder must call `restart_drained_aac` separately. Seek positions
are not sample-accurate PCM trims or gapless playback guarantees.

See [NDK media extractor seek](https://developer.android.com/ndk/reference/group/media#amediaextractor_seekto).
The API 35 fixture uses a disposable app-owned synthetic MP4, checks
previous/next/closest around a sample gap, and verifies the exact reported
sample suffix reaches the same restarted decoder without reopening it.

### Inspect AVC timing before track selection

`AvcMediaExtractor::track_format` returns an owned metadata snapshot
without selecting a track or advancing sample state. Use
`CodecFormat::reported_duration` to read Android's optional signed 64-bit
`durationUs`; it distinguishes missing metadata from zero and rejects
negative durations. It does not infer the end of the decodable stream or
its seekable range from a track header. The raw `int64` getter does not
coerce a 32-bit entry to 64 bits.

See the [NDK media format contract](https://developer.android.com/ndk/reference/group/media),
[MediaFormat.KEY_DURATION](https://developer.android.com/reference/android/media/MediaFormat#KEY_DURATION),
and [AOSP media format lookup](https://android.googlesource.com/platform/frameworks/av/+/master/media/ndk/NdkMediaFormat.cpp).
The Android fixture inspects a 400 ms synthetic AVC track, verifies that
no selection was made as a side effect, then checks that both metadata
snapshots outlive the extractor and sealed source.


### Interpret the declared visible output crop

`CodecFormat::video_frame_geometry` reads the declared output frame size
and, when present, its crop. It checks the native `crop` rectangle
and accepts complete individual crop keys on systems exposing those.
An incomplete individual-only crop, conflicting forms, or out-of-frame
bounds are rejected. The result converts inclusive Android right/bottom
coordinates to a half-open rectangle; a one-pixel crop is valid. With
no reported crop, `visible_bounds` returns the declared frame.

The result is before rotation and is not a stride, plane, or buffer
allocation contract. See [MediaCodec crop semantics](https://developer.android.com/reference/android/media/MediaCodec)
and [NDK media format](https://developer.android.com/ndk/reference/group/media).
Host unit tests cover inclusive corners, partial/conflicting crops, and
range rejection. The Android synthetic AVC decoder checks the actual
dequeued slot's effective 160×160 output geometry and logs whether the
crop was explicitly reported.


### Choose a YUV matrix only from explicit codec color metadata

`CodecFormat::video_color` reads the separately reported
[MediaFormat](https://developer.android.com/reference/android/media/MediaFormat#KEY_COLOR_STANDARD)
color standard, transfer and range. Each may be absent; unrecognized
reported numbers remain distinct from absence. These integer codes are
not packed Android dataspace flags. `limited_sdr_matrix` only selects
the existing converter for explicit BT.601 or BT.709 limited SDR; it
does not guess from image dimensions, apply a transfer conversion,
or interpret unknown/HDR/full-range output as a supported matrix.

The bundled synthetic 160×160 blue AVC sample is one encoded frame,
BT.709 color primaries, transfer and matrix, TV/limited range. FFmpeg
encoded constant YUV420P (41, 240, 110) with libx264 at QP 10 and
matching BT.709 tags on input and output. The Android fixture reads
its actual extractable metadata rather than embedding an assumed matrix
in the assertion path.


`Yuv420View::convert_codec_sdr_rgba_into` checks the color policy
before touching the caller's output buffer. Pass metadata from the
corresponding *decoded output slot*; container metadata alone does
not prove the decoder's output color, and an earlier slot's format
can be stale. This conversion writes app-owned RGBA and leaves
stride padding unchanged. It is not HDR tone mapping or profile
conversion. The local test checks HDR rejection without mutating the
output. The Android fixture decodes the synthetic blue AVC clip into
the app's private offscreen image reader, observes the same frame's
codec output format, converts, and compares three pixels to independently
scaled BT.709 equations using the acquired YUV samples. It also checks
blue dominance and exact padding preservation, not exact pure blue as
an incidental property of the synthetic input.


For an app-owned CPU-write-locked RGBA8888 hardware buffer,
`convert_codec_sdr_rgba_into_hardware` applies the same explicit
output-color policy and writes visible rows straight into its native
stride, with no intermediate RGBA buffer on that path. It does not
unlock, publish, change rendering dataspace or hand over a fence.
See [Android's hardware-buffer ownership and lock contracts](https://developer.android.com/ndk/reference/group/a-hardware-buffer).
The Android synthetic fixture checks HDR refusal and compares every
visible hardware row with the ordinary caller-buffer conversion after
a synchronous unlock; it does not read native row padding or claim
GPU or physical-device performance.

The isolated binding probe uses app-private unlinked regular files for
codec configuration length, AVC duration/color metadata, and decoded
SDR checks. These checks do not require strict memfd; sealed-input and
sealed handoff are verified separately. The ordinary fixture uses only
its compiled-in synthetic samples.

## AAC decoder reuse after drain

`MediaCodec::restart_drained_aac` keeps one app-owned synchronous decoder for
another same-configuration segment after both ends have reached EOS. It does not
flush an uninitialized codec, flush an encoder, reset an external PCM queue, or
take the place of reconfiguration. Failure poisons the old instance; use a new
decoder when changing configurations or when a device does not support this reuse.

References: [Android MediaCodec flush/CSD contract](https://developer.android.com/reference/android/media/MediaCodec#flush()),
[AOSP NDK wrapper at eff2f387a3](https://android.googlesource.com/platform/frameworks/av/+/eff2f387a3/media/ndk/NdkMediaCodec.cpp),
and [Media3 1.5.1 renderer](https://github.com/androidx/media/blob/1.5.1/libraries/exoplayer/src/main/java/androidx/media3/exoplayer/mediacodec/MediaCodecRenderer.java),
which accounts for component-specific EOS flush workarounds. The emulator fixture
uses disjoint timestamps, drains both segments, and checks PCM delivery after reuse;
it does not measure startup savings or validate physical codec components.

For app-owned AAC containers the selected extractor can also call
`AacMediaExtractor::rewind` after EOS: it seeks to the native start, returns the
actual unconsumed sample, and leaves the decoder and downstream PCM state to
the caller. The fixture drains the same native extractor/codec pair twice
without reopening either resource or staging AAC bytes in Rust. The
[NDK media API](https://developer.android.com/ndk/reference/group/media) and
[AOSP extractor wrapper](https://android.googlesource.com/platform/frameworks/av/+/eff2f387a3/media/ndk/NdkMediaExtractor.cpp)
describe the native seek; as in
[Media3 1.5.1 progressive playback](https://github.com/androidx/media/blob/1.5.1/libraries/exoplayer/src/main/java/androidx/media3/exoplayer/source/ProgressiveMediaPeriod.java),
the actual seek position can differ from the requested time.
