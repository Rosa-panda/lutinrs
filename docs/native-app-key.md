# Rust value for an app-supplied keyboard event

`Env::copy_app_key_event` uses public `AKeyEvent_fromJava` and
`AInputEvent_release` on API 31 or later. It validates the JNI object
against Android's KeyEvent class before invoking native code. A temporary
NDK-owned copy is released on every path; the returned value carries no
Java reference and carries source, device ID, scan code, raw event flags,
key code, action, modifiers, repeat count and nanosecond event times.
The ordinary `BorrowedInputEvent::key_snapshot` projection offers the
same value on a live native queue event without any Java bridge. Flags
are descriptive, not proof that the input originated in hardware; an
Android device ID is not a persistent identity. It does not subscribe to, route, log or
inject input. The input must already have been delivered or supplied by
the app. Prefer the separate borrowed native queue access for a
NativeActivity event that does not need Java conversion.

Sources: [NDK input contract](https://developer.android.com/ndk/reference/group/input)
and [AOSP Android 15 input wrapper](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/native/android/input.cpp).
An emulator constructs a synthetic non-text key and verifies exact
metadata and wrong-class refusal without sending it to any window.
