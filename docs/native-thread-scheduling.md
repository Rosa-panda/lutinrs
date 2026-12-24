# Read-only native thread scheduling

`NativeThreadScheduling::snapshot` reports the calling thread's native
scheduler policy, reset-on-fork flag, static scheduler priority and nice
value. It does not accept an external PID or change thread scheduling.
The policy is sampled before and after; disagreement produces WouldBlock.
The other reads are not an atomic kernel snapshot. A valid nice value
of -1 is not an error unless libc set thread-local errno.

Linux verifies a current worker snapshot and host synthetic error
decoding. ARM64 and the other NDK ABIs check the scheduler parameter
layout and libc signatures. API 35 compares the native nice with the
SDK for the identical calling app thread. This does not prove
performance, a scheduling guarantee, or device-wide policy.

See [sched_getscheduler](https://man7.org/linux/man-pages/man2/sched_getscheduler.2.html)
and [getpriority](https://man7.org/linux/man-pages/man2/getpriority.2.html).
