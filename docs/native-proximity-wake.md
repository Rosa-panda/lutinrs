# App-local proximity wake policy

The default query and queue entry points still select Android's default
proximity sensor. Use `ProximityWakePolicy::WakeUpOnly` or
`NonWakeUpOnly` with `proximity_properties_for` and
`enable_with_wake_policy` when a foreground feature needs an exact class.
Android's public `ASensorManager_getDefaultSensorEx` (API 21+) can return
no match; the library does not silently substitute the other class.
The app does not acquire a wake lock or change the display or audio route.
Keep the queue tied to an explicitly started foreground feature.

Sources: [NDK sensor API](https://developer.android.com/ndk/reference/group/sensor)
and [AOSP Android 15 implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/native/android/sensor.cpp).
The emulator fixture checks policy/metadata agreement and injects near/far
into the explicitly selected virtual sensor. It does not verify a physical
sensor, suspend behavior, or battery effects.
