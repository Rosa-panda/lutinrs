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

## Primitive duration estimates

`Env::app_haptic_primitive_durations` uses the same bounded, typed
int-array bridge from API 31. The entries are positive millisecond
estimates; Android reports zero for unsupported primitives. The Rust
API keeps those as None per entry, distinct from API unavailability.
Malformed negative replies are rejected before any output is updated.
These numbers do not estimate app scheduling costs or prove completion.

The ART fixture compares selected ordered primitives and a duplicate
with the SDK and verifies short-buffer refusal. Host tests distinguish
zero from a positive duration and confirm no partial update on negative
data. Neither path builds nor submits a vibration pattern.

See [Vibrator.getPrimitiveDurations](https://developer.android.com/reference/android/os/Vibrator#getPrimitiveDurations(int...))
and [public primitive IDs](https://developer.android.com/reference/android/os/VibrationEffect.Composition).

## Semantic haptics on your app's View

`MainThread::perform_view_haptic_feedback` maps a small typed set to the
one-argument [View.performHapticFeedback](https://developer.android.com/reference/android/view/View#performHapticFeedback(int))
API for explicit app UI interactions. It never sets ignore flags, requests
a vibration permission, falls back automatically or claims a physical
effect. The [SDK constant versions and IDs](https://developer.android.com/reference/android/view/HapticFeedbackConstants)
gate newer actions (confirm/reject on API 30; segment feedback on API 34).
Use the result as Android's report, not an actuator reading.

The API 35 fixture records the two native-originating values in a test
View override that does not vibrate. A separate ordinary, disabled and
detached Android View returns false. Neither is physical-device evidence.
