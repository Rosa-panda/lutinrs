# Native workload adaptation (public ADPF)
No private power management, thermal override, frequency control, forced
device warming or observation of other processes. This module provides
normal application-facing Android Dynamic Performance Framework primitives.

## Thermal events
`NativeThermalMonitor` directly loads the public API30 thermal manager
functions, queries initial coarse status, registers the exact callback/token
and explicitly unregisters it. The callback publishes one atomic packed
snapshot (status, saturating change generation, closed bit) instead of
allocating messages or invoking app logic. Observers can read it independent
of the owning thread; they do not keep the manager alive. Failed cleanup
is reported and retryable. Drop removes the unique opaque token and closes
the atomic publication gate before best-effort platform cleanup, so a late
callback cannot use freed Rust storage or update a closed observer.

API31 headroom queries are opt-in and conservatively limited to once per
10 seconds across the app process. Estimates can exceed 1.0; NaN or
unavailable symbols are explicit errors. No automatic query loop.

## Performance hints
`AppPerformanceHintSession` uses public API33 direct NDK entry points,
creates a session for the current app thread only, accepts positive checked
work durations, skips duplicate target changes, and closes the session.
The app reports actual measured work cycles; the OS decides what to do
with this advisory information. No requested boost or measured speedup
is claimed. Missing services on virtual/older devices are distinguishable
from successful registration and actual hint report.

Sources: [NDK thermal](https://developer.android.com/ndk/reference/group/thermal),
[Android 11 AOSP thermal](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-platform-11.0.0_r7/native/android/thermal.cpp),
[NDK performance hint](https://developer.android.com/ndk/reference/group/a-performance-hint),
and [pinned AOSP performance hint](https://android.googlesource.com/platform/frameworks/base/+/33fc71bd973081e21ef9dbf0932e6767c06b3d84/native/android/performance_hint.cpp).
Four-ABI checks validate the API30/33 signatures. Host tests exercise
duplicate status, close and concurrent late-event handling. Disposable
emulator fixtures register/close ordinary observation and hints if
available; no forced thermal event, background work or benchmarking.
