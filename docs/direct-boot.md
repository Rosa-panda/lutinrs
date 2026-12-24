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
