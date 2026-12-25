# App Direct Boot state

`Env::app_direct_boot_state` pairs the storage scope of one app-owned
`Context` and the Android user-unlock snapshot for the same context.
A device-protected Context stays device-protected after unlock. A locked
screen after first unlock does not imply that credential-protected
storage is unavailable. No file opens, migration, listener, credentials,
or device/profile setting are involved. A missing service is reported
as unknown rather than locked; JNI exceptions are preserved.

The APIs were added at API 24, below this library's API 26 minimum.
The API 35 acceptance uses real default and device-protected Contexts
in the same disposable app and checks the SDK results. Wrapped Contexts
verify null service and a thrown exception. It does not reboot the
device or prove a pre-first-unlock test.

References: [Direct Boot SDK guide](https://developer.android.com/privacy-and-security/direct-boot),
[AOSP UserManager](https://android.googlesource.com/platform/frameworks/base/+/HEAD/core/java/android/os/UserManager.java),
and [AOSP ContextImpl](https://android.googlesource.com/platform/frameworks/base/+/HEAD/core/java/android/app/ContextImpl.java).

## Explicit app-owned device-protected Context

On API 24+, `Env::app_device_protected_context` calls the public Android
factory and verifies the resulting Context advertises the correct storage
scope. Its app and user remain the caller's. Prior to API 24 it reports
unavailable before resolving the new method. Use the returned local
Context only when the app deliberately stores data meant to be available
before first unlock. This is not access to credential-protected storage,
does not move any files or preferences, and never unlocks the user.

[Android Context storage factory](https://developer.android.com/reference/android/content/Context#createDeviceProtectedStorageContext())
and [Direct Boot guidance](https://developer.android.com/privacy-and-security/direct-boot)
describe the boundary. The API 35 fixture checks the app package and data
directory against Java's own Context, verifies the original scope stays
unchanged and checks exception identity. No locked-boot or physical claim.

Use `DeviceProtectedAppContext::preferences` to open a named MODE_PRIVATE
file without converting the Context to a raw JNI reference. A file with
the same name under the ordinary Context is a separate namespace; nothing
moves or looks there as a fallback. The synthetic API 35 fixture writes
different temporary values to the two same-name files, reads both
independently and removes the respective marker keys. The guest was
already unlocked, so this verifies storage isolation, not boot-time
availability or access to credential-protected values while locked.
