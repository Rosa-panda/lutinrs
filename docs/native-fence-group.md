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

`NativeSyncFence::kernel_summary` uses the public
[Linux 6.6 sync-file UAPI](https://github.com/torvalds/linux/blob/v6.6/include/uapi/linux/sync_file.h)
with input count zero and a null array pointer. The
[kernel implementation](https://github.com/torvalds/linux/blob/v6.6/drivers/dma-buf/sync_file.c)
returns only aggregate status and fence count. Ordinary `status` uses
this one stack-backed ioctl on modern kernels, retaining the existing
libsync fallback only for ENOTTY. No per-driver list is allocated or
read on the modern path. API 35 checks the aggregate state and nonzero
count on actual original and merged EGL fences. No measured speedup
or tested legacy-kernel behavior is claimed.
