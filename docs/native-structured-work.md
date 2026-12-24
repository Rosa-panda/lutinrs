# Structured Android ADPF work reports

A native performance-hint session can submit a completed, measured work
cycle using API 35's `APerformanceHint_reportActualWorkDuration2`. The
Rust timing type rejects boot-time deadlines, zero total duration, timestamp
overflow and missing measurements. The platform receives an absolute
`CLOCK_MONOTONIC` start, elapsed duration and separately measured resource
components. An unavailable component remains unmeasured; it is not filled
with the elapsed duration.

Each session lazily owns one reusable public NDK `AWorkDuration` record,
rewrites all fields for each report, and releases it on drop. The existing
API 33 total-duration report remains separate, so applications should not
submit the same cycle through both paths. Hints do not set CPU frequencies
or guarantee a throughput or battery result.

References: [Android NDK performance hints](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/include/android/performance_hint.h)
and [AOSP hint implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/native/android/performance_hint.cpp).
The disposable app uses two distinct deterministic work cycles and
measures the calling thread. It reports an actual structured result only
if the device supports the service; no GPU duration is fabricated.


The same app session can explicitly request power-efficient scheduling
or restore the default using API 35's advisory native preference. The
Rust session remembers only successfully acknowledged requests and
does not repeat an unchanged request. It never changes system policy
or CPU frequency. The disposable fixture restores its own default and
does not infer measured battery savings from Android acceptance.
