# Native workload adaptation (public ADPF)
No private power management, thermal override, frequency control, forced
device warming or observation of other processes. This module provides
normal application-facing Android Dynamic Performance Framework primitives.

## Thermal events
The first `NativeThermalMonitor::open` opts this app process into one public
API30 native thermal listener. Its platform handle and registration are
retained for the process lifetime, with an extra reference to the module
containing the callback, rather than torn down when an Activity
closes; this avoids unsafe platform callback teardown on affected Android
builds. No listener is created before the first explicit open, and there is
no background polling. A failed initial native registration is reported
and not retried within that process.

Each Rust monitor owns its subscription and a packed atomic snapshot.
Stopping or dropping that monitor removes the local subscription and freezes
the snapshot. Other monitors remain active. After all subscriptions close,
the single native callback may still update its last coarse status, but
no closed observer is notified and no app code runs on that callback.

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
