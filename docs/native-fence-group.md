# Bounded wait for multiple app-owned sync files

When a worker already owns the original dependencies, use
`NativeSyncFence::wait_all_cancellable` for one to eight sync files.
This waits without creating a replacement descriptor, checks actual
libsync status when each descriptor becomes ready, and returns the input
index for a native failure. Success does not validate buffer/fence
pairings. For handing off one fence to a producer that requires it,
use the separate native merge operation instead.

Cancellation wins for the same poll observation and leaves GPU work
and the event counter untouched. Completed dependencies are excluded
from further polls in the same monotonic budget; this is intended for
a worker and not a UI or real-time callback.

References: [Linux sync_file guide](https://docs.kernel.org/driver-api/sync_file.html),
[Android libsync](https://android.googlesource.com/platform/system/core/+/refs/heads/main/libsync/sync.c)
and [poll(2)](https://man7.org/linux/man-pages/man2/poll.2.html). The API 35
fixture uses two original app EGL fences, cancels with both available,
then observes both independently. Host tests check readiness bits and
ignored slots using non-GPU eventfds.
