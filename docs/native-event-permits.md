# App-owned kernel permits on a native Looper

`NativeEventCounter` is for coalescing: one read drains the accumulated
count. When one readiness event should claim one bounded unit of work,
use `NativeEventSemaphore` instead. A Rust producer moves a
`NativeEventSender` to its worker and calls `notify` to add permits.
The owning loop registers `try_clone_poll_fd` for read readiness, then
calls `try_acquire` to claim one permit. Pending permits remain pollable;
once exhausted, acquisition returns false. Use a separate shutdown
signal and Rust synchronization for the payload queue. The kernel
provides neither consumer fairness nor an application queue by itself.

This uses the Linux eventfd semaphore flag directly, using the public
[Bionic system header](https://android.googlesource.com/platform/bionic/+/e0848bbf/libc/include/sys/eventfd.h),
[Linux 6.6 implementation](https://github.com/torvalds/linux/blob/v6.6/fs/eventfd.c)
and [eventfd contract](https://man7.org/linux/man-pages/man2/eventfd.2.html).
The API 35 fixture checks readiness before every claim and no readiness
after the last claim, including permits supplied by another Rust thread.
