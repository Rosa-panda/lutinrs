# App descriptor limits and census

`ProcessFdLimits::snapshot` reads only this Android process's soft and
hard `RLIMIT_NOFILE` values without opening a descriptor. The optional
`ProcessFdPressure::snapshot` brackets one bounded descriptor count with
those limit reads and distinguishes the total from descriptors whose
numbers are below a finite soft threshold. Descriptors above a lowered
limit may still be open. The samples are non-atomic and are not a promise
of successful allocation. The API does not set any limit or read any
other process. See [Bionic resource ABI](https://android.googlesource.com/platform/bionic/+/34c599a/libc/include/sys/resource.h)
and [Linux resource limit semantics](https://man7.org/linux/man-pages/man2/getrlimit.2.html).
