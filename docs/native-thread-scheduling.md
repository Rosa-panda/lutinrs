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

## Worker CPU placement

`current_worker_cpu` uses libc sched_getcpu, which reports a logical
CPU at a single instant, not the allowed CPU mask or a CPU class.
`observe_worker_cpu_endpoints` samples before and after a synchronous
worker operation without pinning it. Matching endpoints do not prove
that it never moved. The operation still runs once even if either
sample fails, and its result stays separate.

Host and API 35 fixtures check that both observations agree with an
existing single-CPU worker scope and that its original mask is restored.
Only the disposable scope is pinned. No physical latency, CPU
frequency, or no-migration guarantee is implied.
See [sched_getcpu](https://man7.org/linux/man-pages/man3/sched_getcpu.3.html).
