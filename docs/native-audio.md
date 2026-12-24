# Rust-owned native audio foundation

The audio data plane is independent of the app UI and the JVM. It uses
the NDK AAudio C ABI directly, with no Oboe or platform bridge dependency.
The first real stream is app-owned PCM output; no microphone, carrier
call audio or another application's stream is captured.

## Data plane and ownership

* A producer and consumer share fixed-capacity, interleaved PCM storage
  allocated before opening the native stream. Capacity is expressed in
  frames, validated as a power of two, and the exact sample format and
  channel count are verified after negotiation.
* The sole producer writes entire frames. A head Release publishes them;
  the sole consumer acquires head before reading. Consumer tail Release
  makes consumed slots available for producer reuse after an Acquire.
  The independent cursors occupy separate aligned cache lines. Wrapping
  counters stay bounded by occupancy. The two contiguous portions at a
  wrap are copied directly, without a per-sample lock or temporary buffer.
* The native data callback renders into Android's buffer and zero-fills
  underruns. It performs no JNI call, allocation, logging, file or network
  I/O, sleep, mutex, or stream control. The error callback only publishes
  the numeric error; the app's control thread decides whether to stop,
  close and reopen. Ring writes report the accepted prefix rather than
  overwriting data the consumer has not read.
* Stream ownership belongs to one Rust control thread. Start/pause/stop
  are asynchronous requests; wait-for-state-change has an explicit
  bounded timeout. Actual mode, format, burst and buffer capacity are
  available from the negotiated platform stream. Buffer sizing is
  configurable, with raw Android feedback and xrun counters. No automatic
  restart or background loop. Drop closes; if native close fails, the
  callback context is intentionally retained rather than freed under
  a potentially live callback. Explicit close reports failure.
* A voice-communication stream is shared, low-latency-requested,
  tagged VOICE_COMMUNICATION/SPEECH with the public API28 setters.
  An unavailable voice usage is an error, never a misleading media
  fallback. The fixed system symbols are resolved without a third-party
  dependency; API26 media output remains linkable.

## Layer boundaries for calls

1. **Native audio**: already implemented output and preallocated queue.
   Next: audio focus and own-call route ownership, then controlled
   microphone input only under an actual OS permission and explicit
   foreground app-call lifecycle; never carrier call capture.
2. **Session contract**: resource lifecycle, focus loss, route/disconnect
   events, stale generation rejection and teardown. No automatic outgoing
   telephone call or private call observation.
3. **Telecom integration**: user-visible dialer handoff, application-owned
   VoIP lifecycle and OS-mediated call presentation; app supplies signaling
   and the recording/capture policy. UI is outside this crate.
4. **Validation**: host model and NDK ABI, real native silence stream on
   disposable emulator, then batched tests of the supported app-owned
   behavior. No performance or real microphone claims based on compilation.

## Upstream review

- [AAudio NDK guide](https://developer.android.com/ndk/guides/audio/aaudio/aaudio)
  and [C API reference](https://developer.android.com/ndk/reference/group/audio):
  use nonblocking data callbacks and an atomic FIFO, never close a
  stream from its own error callback.
- [Oboe 1.9.3 AAudio implementation](https://github.com/google/oboe/blob/1.9.3/src/aaudio/AudioStreamAAudio.cpp):
  comparison for managed asynchronous stream state and native cleanup.
  Here Rust owns the ABI, the bounded PCM ring, and the control thread.
- [Rust NDK audio module](https://github.com/rust-mobile/ndk/tree/ndk-0.9.0/ndk/src):
  comparison for native stream ownership. We do not import that wrapper.
- The actual NDK r27c header is verified by compile-only
  `tools/validation/check-ndk-aaudio.sh` across ARM64, ARMv7, x86 and
  x86_64. This checks constants, C function prototypes and callback types.

Tests cover the exact order of 100,000 stereo frames on two Rust threads,
full and empty queues, wrap at usize::MAX, short writes, silence, sample
alignment, and f32 data. The ARM64 APK links the system libaaudio.so.
The Android demo opens a short **silent output-only** voice stream and
requires actual native callback delivery before stopping and closing;
device acceptance is separate from these host/packaging checks.

## App-owned communication policy lease

The Rust CommunicationAudioSession owns the exact Java AudioManager and
AudioFocusRequest identities across JNI frames. Preparation acquires a
single process-scoped lease but has no OS audio side effects. Start requests
transient voice focus with speech attributes and a generated app listener
on an explicit main Looper Handler. Denial does not set communication mode.
The state distinguishes a registered focus request, actual focus grant,
a submitted communication mode request, and uncertain effects requiring
cleanup. Focus losses prevent additional route requests; the app controls
pausing its own PCM. No background retries or automatic call actions.

On API31+ an active focused session can enumerate ephemeral communication
route choices by category and select only a fresh token from the same
session. A private generation and local device ID prevent stale selections;
no device name, hardware address, other app usage or call monitoring.
The optional app listener is registered on Android's main executor and
retained by exact object identity. Disconnect/routing events are forwarded
to the app; no automatic selection. Cleanup removes that listener, clears
only the session's own route request, releases its own mode request, and
abandons the same focus request. Cleanup failures remain retryable and
hold the sole lease rather than overwrite unresolved resources.

[Android audio focus guidance](https://developer.android.com/media/optimize/audio-focus),
[AudioManager](https://developer.android.com/reference/android/media/AudioManager)
and [Android 15 AudioManager implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java)
describe focus request identity, communication routing and policy. This
layer uses exact scoped JNI bindings, not a Java wrapper implementation.
Host CheckJNI covers no permission, denied focus, duplicate owner, focus
loss/gain, route token selection, listener identity, ordered cleanup and
retry after failed focus abandon. No real call, microphone capture or
user audio route modification occurs in verification.


### Native playback timeline

On the stream's control thread, `AudioOutputStream::playback_timestamp` queries
the frame index and its paired `CLOCK_MONOTONIC` time directly from AAudio.
It has no callback-arrival or write-counter fallback. Android's transient
invalid-state response during startup is exposed as `None`, while disconnection
and other errors stay distinguishable. This can anchor app-owned audio/video
sync in the same time domain as native monotonic deadlines. It is not a
latency estimate and has no guarantees about an external audio device.
The [NDK AAudio contract](https://developer.android.com/ndk/reference/group/audio#aaudiostream_gettimestamp)
and [Oboe AAudio adapter](https://android.googlesource.com/platform/external/oboe/+/refs/tags/android-cts-14.0_r2/src/aaudio/AudioStreamAAudio.cpp)
describe/query this same platform stream clock.


### Anchor video deadlines to the audio timeline

`AudioMediaClock` links an AAudio `PlaybackTimestamp` to a caller-known
stream frame and its media PTS. Project a nearby video PTS at nominal 1×
into `CLOCK_MONOTONIC` (then construct a monotonic `TimerDeadline` for the
native Surface decoder). Initial silence, seeking, and rate changes must
be represented by the caller; frame zero is not automatically media zero.
The projection has an explicit time window and checked arithmetic. It is
neither drift estimation nor proof of display timing. The offscreen sample
uses a synthetic audio anchor to validate the timestamp plumbing separately
from actual AAudio timestamp availability.

### Opt-in hardware buffer growth

`AudioOutputStream::buffer_tuner` borrows the stream on its control thread.
The first valid native xrun count is a baseline. An increase triggers at most
one request to grow by a burst under both the caller's request ceiling and the
current native capacity. The actual native result is reported separately:
Android can quantize or clamp a request. Stopped or reset observations
rebaseline instead of growing, and a failed resize is not repeatedly submitted
for one increment. Missing Rust PCM is tracked separately and never triggers
growth. No polling or resizing is done in the audio callback.

This follows Android's [AAudio runtime buffer-sizing guidance](https://developer.android.com/ndk/guides/audio/aaudio/aaudio)
and uses the burst-increment model found in [Oboe 1.9.3](https://github.com/google/oboe/blob/1.9.3/src/common/LatencyTuner.cpp),
without depending on its runtime. Local tests replay baseline, counter resets,
burst growth and both ceilings. The emulator fixture observes the initial
native count while rendering only silence. It does not provoke audio dropouts or
measure output latency, and does not assume a resize will occur.

### Hardware format versus callback PCM (API 34+)

`AudioOutputStream::hardware_format` calls three public AAudio queries on
the Rust-owned output stream, from the control thread. It is separate from
`format()`: AAudio can resample, remix or convert before the hardware
path, so the hardware values **must not** size or type the callback ring.
If any symbol is missing, the query returns `None`; a nonpositive native
rate or channel count is an error. An unrepresentable or unknown native
format does not erase valid geometry. In particular the platform may
report padded 24-bit hardware as packed; this is not a raw HAL format
identifier. No route, microphone, input device, latency, or physical
sample-clock property is inferred.

The pinned NDK r27c signatures are checked on four ABIs at API 34, in
addition to the baseline API 28 checks. References:
[Android NDK AAudio](https://developer.android.com/ndk/reference/group/audio),
[AOSP AAudio queries](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/src/core/AAudioAudio.cpp).
The API 35 test queries the app's silent output while running and checks
that its negotiated i16 mono PCM remains unchanged. It is not a measurement
of a physical audio device or its conversion cost.

### Split native resource release from final close (API 30+)

`AudioOutputStream::release_resources` consumes the live output
controller and calls `AAudioStream_release` on its control thread.
Successful release yields a query/close-only Rust owner. AAudio's legacy
path can still have callbacks active after release; their backing state
is retained until final native close (including Drop). The callback
observes the existing closing flag and returns STOP. No Rust control call
can restart a released stream. If the symbol is unavailable, the original
owner is returned without changes. A native error triggers final close
without retrying release or resuming playback.

References: [AAudio release contract](https://developer.android.com/ndk/reference/group/audio#aaudiostream_release)
and [AOSP stream release and close ordering](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/src/core/AudioStream.cpp).
The emulator checks release, the closing state, readable negotiated
format, and final close on the app's silent stream. This does not prove
immediate release of physical audio resources on a legacy route.

### Explicit output effects session (API 28+)

`open_output_with_effect_session` requests AAudio's own allocation
sentinel, opens an ordinary app-owned output, and checks that Android
assigned a positive session ID. The default constructor remains unchanged.
The typed session borrows the stream and disappears once the stream is
consumed. It does not accept raw session IDs or attach effects. Use the
integer for Android interoperability only while the original stream lives.
Allocating a session can change AAudio's backend and latency, so the app
must opt in instead of assuming the default low-latency path.

See [NDK session allocation and lookup](https://developer.android.com/ndk/reference/group/audio#aaudiostreambuilder_setsessionid)
and the [AOSP AAudio API](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/src/core/AAudioAudio.cpp).
The API35 test opens a second stream without starting it, checks that only
this opted-in stream has a positive ID, and closes it without applying an
effect, acquiring microphone input or measuring latency.
A separate x86-64 Android-target compiler check proves that the borrowed
session is usable before close but cannot be used after consuming the
stream for native release.

### Observe completion of an asynchronous start request

For an app-owned output stream, issue `request_start` and then optionally
call `wait_for_start` on the serialized control thread. It waits only while
AAudio actually reports `Starting`, for at most the supplied native timeout,
and explicitly distinguishes `Started`, still starting, and any other
observed state. A callback error takes precedence and a zero duration never
waits. The helper does not request or repeat a start, control routing, or
prove that a rendered sample reached physical audio hardware.

The silent simulator fixture first verifies that a fresh open stream is
still not started, then requires the bounded request to reach `Started`
before the existing real callback/timestamp checks. It does not exercise
the microphone or any real call.

References: [AAudio state transitions](https://developer.android.com/ndk/guides/audio/aaudio/aaudio#state_transitions).

### Deliver stream faults to an existing app control Looper

`open_output_with_notices` optionally supplies a close-on-exec eventfd
notification source. The usual PCM callback does not write to it for
successful buffers or underruns. On a malformed buffer or a native
error, the callback latches the cause and does one nonblocking wake.
Control retirement also wakes the app; retirement does not assert a
successful native close. Reads are coalesced and the fault remains
visible after draining. Reopen or choose a new route on the app's own
control thread, never inside the callback. This feature neither monitors
other apps nor starts or stops a live call.

Linux host tests use an actual eventfd to verify publication and sticky
state. The Android fixture opens a silent app-owned stream, validates
normal operation and acknowledges exactly one clean retirement wake.
It does not manufacture an Android routing failure or claim to simulate
unplugging hardware.

### Configure positional PCM instead of only a channel count

`open_output_with_channel_layout` uses the public API 32 mask setter and
getter to request a known Android speaker-position layout. It verifies
the agreed mask as well as the PCM ring channel count; equally sized
5.1 rear and 5.1 side layouts are not treated as interchangeable. The
existing count-only opener stays unchanged and does not claim particular
positions. Placement describes the app PCM buffer, not the hardware
speaker map, spatialization, or a promise against device downmixing.

The silent API 35 fixture opens a separate inactive stereo stream and
verifies the exact returned positional mask plus ring geometry. It
does not claim surround audio playback on physical speakers.

References: [AAudio positional stream channel masks](https://developer.android.com/ndk/reference/group/audio#AAudioStreamBuilder_setChannelMask).

### Opt an app-owned output stream out of playback capture

On API 29+, `open_output_with_capture_restriction` requests a stream-local
`SystemOnly` or `Disallow` policy before opening the native output.
Both public native symbols must be available; the library rejects a
weaker or unrecognized returned policy instead of opening unprotected
playback. An app-global policy can be stricter and is not changed here.
The default opener is unchanged. These checks do not enumerate other
apps or open any input or recorder.

The API 35 fixture asks for `Disallow` and requires the report to match
on an inactive media-usage stream. It verifies native policy negotiation,
not an attempted capture or a platform-wide privacy audit.

References: [AAudio per-stream capture policy](https://developer.android.com/ndk/reference/group/audio#AAudioStreamBuilder_setAllowedCapturePolicy).

### Combine independent options on one output stream

`AudioOutputOptions` lets an app request a positional layout, a stricter
capture policy, a new effects session, control notices and a desired
native buffer capacity together with
`open_output_with_options`. The defaults make no additional requests.
Explicit options are not silently weakened if an API is missing or the
device refuses the combined setup. The conventional single-purpose
openers remain valid and playback still requires an explicit start.
The native capacity request is independent of the Rust PCM ring. The
opened stream preserves the requested hint separately from the actual
AAudio capacity; Android may allocate a different positive value.

The simulator checks one inactive stereo media stream with all five
requests, including separate requested and actual capacity; no effect is attached and no audio is captured or played in
that composition check.

### Distinguish an app route request from Android's current route

For a live VoIP audio session with granted focus and an accepted
communication-mode request, `current_route_status` uses the public
Android API 31 getter. It projects only current/requested categories
and whether Android selected the exact device chosen by the application.
An accepted setter call, or another device of the same category, is not
confirmation. An inactive or cleanup-pending session does not query the
framework route. No hardware addresses, device names, stable identities,
or other apps' routing history are exposed.

The synthetic JVM fixture checks refused inactive observation, an
accepted request followed by a same-category nonmatching device, an
exact match, and loss-of-focus refusal. It does not make a real call
or change a user's route.

Reference: [Android communication routing](https://developer.android.com/reference/android/media/AudioManager#getCommunicationDevice()).


### Fixed callback blocks for app-owned output DSP

Use `with_fixed_callback_frames` only when the app requires an exact DSP
block size. The native builder requests that quantum, and opening rejects
a mismatched negotiated value before starting playback. The stream also
checks delivery when fixed mode is enabled; an unexpected block stops the
callback rather than passing the wrong shape into app DSP. The ordinary
callback is separately compiled without the fixed-size check and continues
to let AAudio choose its optimal request size. Native buffer capacity,
device burst size and fixed callback size remain separate.

Source: [Android AAudio fixed callback frames](https://developer.android.com/ndk/reference/group/audio#AAudioStreamBuilder_setFramesPerDataCallback).
This feature does not show lower latency or provide microphone access.


### Read native pending-frame bounds

`sample_native_queue` reads writer, reader, then writer counters on the
control thread. Per the NDK both counters are monotonic, so the writers
bracket the reader sample without treating two racing reads as one exact
snapshot. Unknown or reader-ahead positions do not become a fabricated
zero backlog. This is the native output-counter interval, independent of
the Rust PCM ring or acoustic playback latency. No queries run on the
audio callback thread.

Source: [AAudio frame counters](https://developer.android.com/ndk/reference/group/audio#AAudioStream_getFramesWritten).


### Require an app-selected AAudio output device

The app supplies its current Android audio device ID through
`with_required_output_device`. The Rust stream asks AAudio directly and
verifies the exact reported positive ID after open and immediately before
requesting start. If the hardware or policy does not honor it, playback
does not start through this wrapper. A current readback remains available
after open because Android can disconnect or reroute later: confirmation
is not a lasting route lock. The default leaves device selection to
Android. This neither enumerates devices nor changes system routing.
Only the caller's app-owned output stream is affected.

Source: [AAudio device selection and readback](https://developer.android.com/ndk/reference/group/audio#AAudioStreamBuilder_setDeviceId).


### Keep audio timestamp reference clocks explicit

The existing `playback_timestamp` remains monotonic. The direct
`playback_timestamp_in` can also query Android's BOOTTIME using its public
AAudio clock selector. The result carries that domain; it cannot be used
as the monotonic media clock without a separately measured correlation.
This is the app stream's native endpoint timeline, not a wall clock or
a substitute for an end-to-end latency measurement.

Source: [AAudio timestamp clock contract](https://developer.android.com/ndk/reference/group/audio#AAudioStream_getTimestamp).

### App-controlled gate at the native render boundary

`open_gated_output_with_options` starts with the app PCM gate closed; it
does not start the actual Android audio stream or request audio focus.
A unique control handle can suspend, resume or retire that one output.
The native callback uses fixed atomics and the existing lock-free ring:
a closed callback emits zeroes and discards only already published frames.
The first callback after a new resume also discards queued old frames
and acknowledges the exact command before the app should feed fresh PCM.
A permanent retire or dropped control cannot be resumed. Suppressed
frames are distinct from underruns.

The gate is evaluated at callback boundaries, so it cannot retract frames
already copied or delivered to Android's playback queue. It discards only
frames already published when it checks the ring. The application must
stop or serialize old in-flight PCM producers before restarting and wait
for the resume boundary before feeding the new generation. The app owns
the focus/session decision and still closes the native stream explicitly.
See the [Android NDK AAudio real-time callback contract](https://developer.android.com/ndk/reference/group/audio)
and [Oboe's allocation-free callback guidance](https://github.com/google/oboe/blob/main/docs/FullGuide.md#data-callback---dos-and-donts).
Tests use generated frames; the Android fixture only submits silence and
never opens a microphone.

A `CommunicationAudioSession` can take ownership of the optional native
AAudio render control. Attaching it remains silent, and an explicit arm
requires this session's own focus and accepted communication mode. Wait
for the callback's generation acknowledgement before feeding PCM. A
transient loss (including a duck request for speech) suspends this gate,
permanent loss and close retire it, and a later gain does not reopen it
without the app's explicit choice. The gate affects newly observed callback
buffers, not audio already in the platform's output queue. This controls
only the app's own audio
callback; no playback, microphone, or system call is initiated.
See [Android's audio focus lifecycle](https://developer.android.com/media/optimize/audio-focus).

An AAudio error callback or invalid data buffer revokes the optional
render gate before publishing the fault. It does not stop, close, or
reopen the stream from the callback thread. The app handles the fault on
its control thread; it can explicitly detach the old render control,
dispose of the old stream, and attach a new one, initially suspended.
The old callback cannot regain eligibility. See the [AAudio disconnect
and close contract](https://developer.android.com/ndk/guides/audio/aaudio/aaudio#disconnected).

### Keep connected output format profiles correlated

`app_audio_output_profiles` reads public Android `AudioProfile` rows from
connected **output** devices (API 31+). Only output category and numeric
format, encapsulation, rate and positional/index channel-mask arrays are
returned. Identity, address, product name, inputs and samples are not
collected. Devices, profiles and arrays have independent bounds. A missing
API is distinguished from an empty inventory.

Use `AudioOutputProfiles::assess` to avoid mixing the sample rate of one
profile with the channel mask of another. An empty dimension is unknown,
not unconditional support; a position mask is never substituted for an
index mask. An advertised tuple is not a guarantee of stream creation,
actual routing, properties at a later callback, or AAudio support for
encapsulated playback. No audio, focus, route or call is opened.
Host CheckJNI uses disjoint synthetic profiles and rejects oversized
arrays. API 35 reads and compares the disposable Android output snapshot
against public Java without playing or recording.

References: [AudioDeviceInfo.getAudioProfiles](https://developer.android.com/reference/android/media/AudioDeviceInfo#getAudioProfiles()),
[AudioProfile](https://developer.android.com/reference/android/media/AudioProfile)
and [pinned Android 15 AudioProfile](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioProfile.java).

### Let Android choose the output sample rate

By default `OutputConfig::sample_rate_hz` remains exact, including for
fixed-rate decoder output. Only `AudioOutputOptions::with_platform_sample_rate`
omits the NDK builder's sample-rate setter; in this mode the numeric
configuration field is ignored. Read `stream.format().sample_rate_hz` on
the opened stream before producing samples. The library refuses a nonpositive
rate and never relabels or resamples PCM. Generators can use the negotiated
rate; applications with fixed-rate content must use the exact rate request
or explicitly convert before writing samples. The readback describes the
callback stream, not necessarily the physical audio hardware.

The isolated API 35 fixture opens an unstarted platform-rate stream, closes
it, then verifies that Android can open an exact request for that returned
rate. The test does not assume a particular rate, play audio, or measure
sample-rate-conversion cost or latency. See the [AAudio stream creation
contract](https://developer.android.com/ndk/guides/audio/aaudio/aaudio#creating-an-audio-stream).

### Control spatialization on one app-owned output

On API 32 and newer, `AudioOutputOptions::with_spatialization` can
require either normal platform policy (`Auto`) or no additional
spatialization (`Never`), for example when the app already produces
binaural PCM. The unset default does not resolve these optional symbols
or change the builder. Explicit requests confirm the exact native
getter value on the owned, unstarted stream; missing support or a
different value fails before the app can start playback. This is not a
setting for other apps, an effect configuration, or a report that a
device currently has spatial audio active.

The API 35 fixture checks policy readback and the untouched option
default on unstarted streams; it does not play audio or measure a
physical spatializer. See the [public AAudio contract](https://developer.android.com/ndk/reference/group/audio#AAudioStreamBuilder_setSpatializationBehavior)
and [AOSP builder/getter forwarding](https://android.googlesource.com/platform/frameworks/av/%2B/refs/heads/main/media/libaaudio/src/core/AAudioAudio.cpp).

### Describe media speech and other output content

On API 28 and newer an app can set `AudioOutputOptions::with_content_type`
to Speech, Music, Movie or Sonification. This describes one stream to
AAudio; it does not set a communication mode, choose an output device or
start playback. Speech can be media (for example, a podcast); the separate
voice communication preset keeps its Speech attribute and rejects a
contradictory explicit content type. The default options do not add a
content request. An explicit option reports the exact native getter
value via `stream.content_type()`; unavailable symbols or a different
reported value fail before returning the stream. The smoke test reads
back media Speech without playback and refuses a voice-plus-Music pair.
See [AAudio content types and stream builder](https://developer.android.com/ndk/reference/group/audio#AAudioStreamBuilder_setContentType).

### Read app AAudio stream usage without requesting focus

`AudioOutputStream::reported_usage` reads the
[API 28 native stream attribute](https://developer.android.com/ndk/reference/group/audio#AAudioStream_getUsage).
It distinguishes an unavailable getter, explicit unspecified usage, media,
voice communication, and other values. Query from the stream-owning control
thread. The result is the attribute AAudio reports, not a promise about
physical routing, a carrier call, or audio focus. Nothing starts the stream
or changes communication mode.

### Distinguish opened content type from a builder request

`AudioOutputStream::content_type` is the verified explicit setting
retained at open. `reported_content_type` calls the
[AAudio stream getter](https://developer.android.com/ndk/reference/group/audio#AAudioStream_getContentType)
on the live app stream and can observe attributes established implicitly.
For example, the voice preset may report Speech even without an explicit
content-type option. An unavailable symbol, explicit unspecified value,
and future values remain distinct. This reads an attribute, not PCM,
audio routing, focus, or evidence of playback.

### Retire old PCM admission before reopening a stream

A consumer drop, native terminal callback fault, or AAudio close retires
producer input on that queue. New batches return `PcmRingError::InputClosed`
rather than silently filling an old stream's buffer. `free_frames` returns zero
and `is_input_closed` distinguishes retirement from backpressure. A batch
already past the check may finish only in the old queue; stream reopen uses
a new producer, so old PCM and old notices cannot become eligible there.
The callback does not stop, close or reopen native streams. Handle those
operations on the app control thread and read the new stream's format before reuse.

The host test explicitly retires the input via the same internal signal
used by the native error path; it does not inject an Android disconnection.
API 35 opens, retires and reopens real unstarted outputs and checks clean
notice separation and a new empty queue, with no playback or unplug event.
See [AAudio disconnection](https://developer.android.com/ndk/guides/audio/aaudio/aaudio#disconnected).

### Request exclusive sharing without assuming it was granted

`AudioOutputOptions::with_sharing_preference(PreferExclusive)` asks for
exclusive access on this app's stream. The AAudio builder may negotiate
shared mode instead; `OutputFormat::negotiated_sharing()` reports the
native readback, not the request. Default and older entry points still
require shared mode. There is no extra library retry, route selection or
latency promise. If the reported mode is unsuitable, close the unstarted
stream; close exclusive streams promptly when idle. The separate
performance-mode option still controls its own builder field.

The disposable emulator opens but does not start an explicit request,
verifies the actual mode and closes it, then opens the shared default
again. That probe is not an audio output, exclusive hardware or latency
measurement.

References: [AOSP AAudio sharing contract](https://android.googlesource.com/platform/frameworks/av/+/7bca01a47344db605adc927f7b12b4e60310177f/media/libaaudio/include/aaudio/AAudio.h)
and [AOSP Oboe builder sharing contract](https://android.googlesource.com/platform/external/oboe/+/97157061e8c3535f4d4633bd59b04af12f35d416/include/oboe/AudioStreamBuilder.h).

AAudio callback userdata is an owned raw allocation obtained via
[`Box::into_raw`](https://doc.rust-lang.org/std/boxed/struct.Box.html#method.into_raw),
not a pointer borrowed from a `Box` that the controller then moves.
The controller does not reconstruct that Box until native close
succeeds. An uncertain close intentionally keeps the allocation instead
of guessing that the callback can no longer arrive.

### Observe applied software discards

`PcmProducer::software_discarded_frames()` is an opt-in, wrapping count
of frames actually removed from that Rust ring by explicit discard
requests. A paused consumer leaves it unchanged until it renders; a
coalesced request that has already been passed may remove zero frames.
Use wrapping subtraction for samples less than one counter cycle apart.
This is not a per-request acknowledgement, and it excludes playback
gate cleanup, underrun padding, and native playback buffers. Do not use
it as an [AAudio hardware read position or xrun counter](https://developer.android.com/ndk/reference/group/audio).
