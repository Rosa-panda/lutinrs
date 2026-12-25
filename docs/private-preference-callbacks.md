# Observe changes to one app-private Android preference file

Generate a stateless Rust listener with `preferences_listener_spec`, bind
it under the app class loader, then use
`MainThread::prepare_preference_listener` with the app's Context and one
named MODE_PRIVATE file. Retain and activate the prepared registration
when the app has set up callback routing. It strongly holds the exact
source and listener because Android normally keeps only weak listeners.
No preference value is fetched or transmitted by the registration.

In the bound callback, use the main-thread proof and `read_change` to
check both object identities and copy the raw key into caller UTF-16
scratch. Missing key means Android's clear notification; empty is a
distinct key. An oversized key is reported with its required length
without modifying output. Android documents a null clear event for
Android 11 or later with a compatible app target; absence of that
notification on older targets does not imply a clear failed.

Explicitly close before retiring app callback state. A failed JNI
unregister leaves local delivery off and is retryable. Drop only releases
globals. Already queued platform calls may still reach native code; they
must pass the live registration gate before touching app state.

[Android SharedPreferences listener contract](https://developer.android.com/reference/android/content/SharedPreferences.OnSharedPreferenceChangeListener)
and [Android 15 SharedPreferencesImpl](https://android.googlesource.com/platform/prebuilts/fullsdk/sources/+/refs/heads/androidx-core-telecom-release/android-35/android/app/SharedPreferencesImpl.java)
describe weak registration, main-thread dispatch and clear behavior.
The API 35 disposable fixture uses two synthetic private file names and
checks a Unicode key, an empty key, an oversized key, clear, and close.

A second API 35 fixture commits a disposable preference on a non-main
thread. It verifies that Android delivers the notification on the main
Looper, then queues another worker commit while main cannot dispatch,
closes the listener, and observes the already queued callback being
rejected by the local fence. A later fresh commit produces no callback.
This tests Android 35's listener snapshot behavior, not a guarantee about
queued callbacks on every version.

### Read a preference String without an output allocation

Use `AppPreferences::string_utf16_into` with reusable caller storage when
the application needs raw Java code units or a hard copy bound. Missing and
oversized values leave all storage unchanged, empty remains a present value,
and an exact fit performs one JNI region copy. A key still has to be passed
to Android's public `getString` getter, which retains its original
`ClassCastException` behavior. This bounds the native copy, not Android's
internal storage or read work. The preference listener reuses the same
bounded JNI primitive for changed keys.
