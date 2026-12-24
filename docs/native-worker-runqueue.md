# Calling-worker kernel runqueue counters

`WorkerRunQueueUsage::snapshot` reads one fixed-size record from
`/proc/thread-self/schedstat`, without accepting another PID or TID,
altering accounting settings, or allocating a text buffer. The three
Linux counters are running time, runnable wait and scheduling slices.
A valid all-zero record returns None: a kernel can emit the same record
when accounting is disabled. Not-found and permission failures are
reported, not replaced with invented zeros. Deltas compare only the
same Rust worker identity and reject regressions.

The host checks malformed records, all-zero ambiguity and exact
same-worker subtraction. API 35 records actual counters and a
monotonic delta when exposed, or explicitly labels an all-zero or
unavailable path. No scheduling pressure, physical performance or
presence of a procfs node on every Android version is inferred.

See [kernel scheduler statistics](https://docs.kernel.org/scheduler/sched-stats.html)
and [Linux v6.6 proc implementation](https://github.com/torvalds/linux/blob/v6.6/fs/proc/base.c#L449-L459).
