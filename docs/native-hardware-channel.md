# Same-app native hardware-buffer channel

A pair of Rust endpoints owns a private, nonblocking, close-on-exec Unix
packet socket. Only this library can access the sockets. The sender
passes an already-owned, unlocked packed AHardwareBuffer through
Android's public NDK handle transport. The receiver validates one-layer
CPU geometry before returning a separate native owner. This transfers
the allocation handle, not pixels, and does not expose a system service,
named socket or foreign import path. Synchronize CPU/GPU use separately.

The sending endpoint keeps the actual peer fd open through the NDK call
because the platform sends the packet without per-call signal suppression.
If the receiving endpoint is already retired, Rust rejects the send.
Success means queued, not taken. Capacity and native errors are explicit;
there is no automatic unbounded wait. Android's C ownership contract
still applies: the successful receiver owns one native reference, even
if the original owner has gone away.

The emulator fixture is designed to observe an empty queue, transfer one
app-owned RGBA allocation, drop its source, move the receiving endpoint to a Rust worker, verify
the independent native allocation identity and contents there, and
reject a send once the worker has retired its paired receiver. No capture, third-party handles or performance
claims.

References: [public NDK HardwareBuffer APIs](https://developer.android.com/ndk/reference/group/a-hardware-buffer)
and [AOSP's nativewindow HardwareBuffer transfer implementation](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-15.0.0_r1/libs/nativewindow/AHardwareBuffer.cpp).

`wait_for_packet` uses Bionic poll and a monotonic timeout on the private
receiver. This avoids a busy loop and does not expose the socket. A wake
may indicate an error or peer closure; call `try_receive` for the result.
A zero timeout probes readiness and the worker fixture checks empty and
queued states. No readiness call claims that the GPU has finished.
See [Android 15 poll ABI](https://raw.githubusercontent.com/aosp-mirror/platform_bionic/android-15.0.0_r1/libc/include/poll.h)
and [Linux poll semantics](https://man7.org/linux/man-pages/man2/poll.2.html).

The separately typed `AppFdReceiver::receive_with_timeout` uses the same
native poll ABI for ordinary app-owned descriptors. It keeps the timeout
monotonic when interrupted and performs the checked nonblocking receive
after a terminal wake rather than dropping a queued descriptor. The
fixture first waits to a positive deadline with the idle peer kept open,
then verifies one queued descriptor can still carry its data after that
peer closes, before reporting end of stream on the private control channel.

### Fence-gated CPU write

`HardwareBuffer::try_lock_write_after` checks the exact native sync-file
status before entering the ordinary Android lock. Pending means retry
later; a failed or unknown status never reaches the CPU lock. Once a fence
is signaled the platform lock may still have its own cost. The caller
must know that the fence covers all earlier readers and writers of the
same allocation and must maintain exclusive CPU/GPU access. The fixture
reads an app-owned buffer through EGL, completes and retires that
texture, then uses its actual completion fence before writing the
same buffer on CPU. Reimporting the same allocation makes the new pixels
visible to EGL again. This is a same-allocation correctness check, not a
GPU latency or device-wide synchronization measurement. See [NDK HardwareBuffer](https://developer.android.com/ndk/reference/group/a-hardware-buffer).
