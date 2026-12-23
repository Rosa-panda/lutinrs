# Application memory trim callbacks

Generate the complete `ComponentCallbacks2` interface with
`app_trim_callback_class` (native configuration-change, low-memory and
trim methods), then attach the exact native function table and register a
fresh instance with `Vm::register_app_trim_callbacks`. Registration is
explicit on the Android main thread. It uses this context's actual
Application rather than retaining an Activity, and keeps the exact
Application and callback until explicit unregister. If Java throws after
dispatch, the result is uncertain rather than implicitly retried. Fence
already queued events by callback generation before freeing state.

`AppTrimSignal` preserves the framework's original integer. Its thresholds
apply to the background series only; old running levels should not be
treated as lower-severity versions of a background signal. Newer Android
versions may not deliver the obsolete events. The callback does not
measure available bytes and cannot trigger or request system reclamation.

The ART fixture uses the disposable app's own Application to dispatch one
synthetic integer, checks native receipt on the main thread, removes the
subscription, then sends a second synthetic integer and checks it was not
delivered. This verifies registration, dispatch and removal, not system
memory pressure or changes in available RAM.

References: [Android ComponentCallbacks2](https://developer.android.com/reference/android/content/ComponentCallbacks2)
and [Android 15 Application dispatch](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/Application.java).

For an app's private immutable sealed-data view, `advise_pages_not_needed`
is an opt-in native response to a trim event. It calls
[`madvise(MADV_DONTNEED)`](https://man7.org/linux/man-pages/man2/madvise.2.html)
on the mapping origin and full mapped length, not the potentially
unaligned byte slice. The exclusive Rust view prevents a live slice from
being borrowed across the call. Empty views are no-ops; native errors
are preserved. This is not file truncation or a global cache flush. The
same immutable bytes can be read again, potentially with page faults;
no reduction in memory usage or latency is asserted.

Configuration callbacks can snapshot the actual event payload with
`Env::configuration_from_resource_callback`. Rust checks assignability
before reading fields and copies the ordered locales, layout, orientation,
font scale and theme flags to an owned value. The same decoder serves
`app_configuration` after its Resources lookup; the event path does not
perform that lookup or retain a Java object. The fixture dispatches a
distinct synthetic configuration through the disposable Application and
checks width, height, orientation, night and locale order, then checks
wrong-type refusal. No system preferences or Activity configuration are
changed. See [ComponentCallbacks](https://developer.android.com/reference/android/content/ComponentCallbacks)
and [Configuration](https://developer.android.com/reference/android/content/res/Configuration).
