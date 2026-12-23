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
