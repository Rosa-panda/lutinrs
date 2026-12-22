## Use case and boundary

What real Android integration does this change enable or fix?
Which public API, runtime or platform contracts change?

## Upstream evidence

Link the applicable Android/JNI spec and upstream source at a version or
commit. Explain the relevant behavior, what was adopted, and what differs.

## Acceptance

- Host tests:
- Android target compilation and lint:
- APK build and package/signature inspection:
- Android API/device and run result (or **not run**):
- Compatibility and lifecycle assumptions:
- If the change claims speed or allocation improvements: same-device
  baseline, workload, sample size, median and tail. Otherwise say **not measured**.

List any new unsafe contracts and explain who owns each object, reference or
function pointer. Do not include private data, credentials or signing keys.
