# Cancellable app descriptor sends

The unnamed nonblocking descriptor channel can wait for an output slot
on a native worker without taking ownership of the original descriptor.
A batch uses the same bounded SCM_RIGHTS record and is never split.
An app eventfd observed ready in the same poll as the socket wins and
is not drained. A cancellation raised after that observation can race
with a successful send; this is not a revocation mechanism. Timeout is
monotonic and a zero timeout only observes the current writable state.
Terminal socket errors are reported by the nonblocking send syscall.

The Linux test fills only a disposable local channel (with a bounded,
test-only send buffer) and checks timeout, cancellation without adding a
record, resumption, originals remaining open, and peer closure. API 35
checks cancellation on an empty writable channel, then sends the same
app-owned handle and reads the exact bytes on the private peer. No
external socket, measurement of throughput, or unbounded wait.

References: [Linux poll](https://man7.org/linux/man-pages/man2/poll.2.html),
[sendmsg](https://man7.org/linux/man-pages/man2/sendmsg.2.html) and
[Unix socket rights semantics](https://man7.org/linux/man-pages/man7/unix.7.html).
