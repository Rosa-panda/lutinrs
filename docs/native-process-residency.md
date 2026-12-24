# Own-process resident and virtual memory estimates

`ProcessResidentEstimate::snapshot` reads the app's own small statm
record, validates its shape, and scales pages by the current libc page
size rather than assuming 4 KiB. It returns two independent unsigned
counts with checked conversion. There is no arbitrary PID input,
memory-map traversal or change in device configuration. RSS is the
kernel's approximate fast count; use the existing
`ProcessMemorySnapshot` smaps-based reader when accuracy or PSS matters.

The same bounded stack record reader is used for the current worker's
schedstat. Host tests evaluate malformed/overflowing fields and an
actual process. API 35 reads the disposable process and checks
positive, page-aligned resident/virtual values. There is no claim of
smaps equality, leak detection, or measured speedup.

Source: [Linux statm format and accuracy caveats](https://man7.org/linux/man-pages/man5/proc_pid_statm.5.html).
