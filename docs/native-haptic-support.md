# Read native haptic capabilities

On API 30+, `Env::app_haptic_effect_support` queries the exact borrowed
Android Vibrator, with batches of at most eight predefined effects.
It preserves order, duplicates, unknown support and unrecognized
platform values. A "no" result describes native support only; Android
may still play a fallback if an app chooses to request an effect.
The Rust output is untouched on an invalid request, short output, or
any JNI/length error. No effect is created or played, and the bridge
does not request VIBRATE or select/change the app's device.

The API 35 fixture uses the actual default Vibrator and compares the
same ordered requests with the SDK, including a duplicate. It also
checks a wrong object, both length guards, an empty request and a
caller-owned sentinel tail. A result on an emulator is not evidence
about a physical device's actuator.

References: [Android Vibrator](https://developer.android.com/reference/android/os/Vibrator#areEffectsSupported(int...)),
[predefined IDs](https://developer.android.com/reference/android/os/VibrationEffect),
and [AOSP Android 14 Vibrator](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-gsi/core/java/android/os/Vibrator.java).
