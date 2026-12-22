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
