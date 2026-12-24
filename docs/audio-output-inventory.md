# Application audio output inventory

`audio_output_callback_class` emits a Rust-owned subclass for Android's
public AudioDeviceCallback. Register the two exact native methods,
construct a fresh callback and call `Vm::register_app_audio_outputs`.
Rust retains the exact AudioManager and callback on the same JavaVM;
the null Handler uses the documented main Looper. The library owns no
focus, microphone, player, carrier call or device route. The app must
retire the subscription explicitly on the main thread.

From its own callback the app can ask the active subscription for
bounded output categories. The observer checks the exact receiver,
rejects retired generations, checks array type and length, and filters
isSink before reading getType. It does not read input-device metadata,
product names, Bluetooth addresses or stable device IDs. The API does
not say what routes are eligible or currently active. Route selection
and the app's communication route listener remain separate interfaces.

Use `Env::app_audio_output_snapshot` for a one-time list without a listener.
It queries Android's public `getDevices(GET_DEVICES_OUTPUTS)` and reuses
the same sink-only decoder. It may return an empty list when Android's
port enumeration is unavailable; no current or eligible route is implied.
The result is a point-in-time observation, not an atomic baseline for
subsequent listener events. The API 35 fixture queries on the
instrumentation thread after unregistering and verifies a nonempty
virtual output list and rejection of a wrong-type context.

The disposable API 35 fixture relies on Android 15's implementation
queueing its current devices when registration succeeds, not on a
cross-version guarantee. One registration is retired immediately;
a fresh listener must receive a real Android Handler event through a
nonempty virtual output list. The exact retired object must not publish
from the same payload, whether or not Android also delivers the older
queued message. This is not evidence of physical hot-plug, Bluetooth,
call audio, recording, playback or route switching.

References: [Android AudioManager registration](https://developer.android.com/reference/android/media/AudioManager#registerAudioDeviceCallback(android.media.AudioDeviceCallback,android.os.Handler)),
[AudioDeviceInfo](https://developer.android.com/reference/android/media/AudioDeviceInfo),
[Android 15 registration](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java#L7575-L7605)
and [Android 15 initial dispatch](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java#L7775-L7788).

Snapshot references: [public getDevices(int)](https://developer.android.com/reference/android/media/AudioManager#getDevices(int)),
[Android 15 role filter](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java#L7862-L7874)
and [Android 15 port enumeration](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java#L8013-L8021).

## Advisory output configuration

`Env::app_audio_output_hints` reads Android's two public low-latency
output hints: sample rate in Hz and suggested buffer size in PCM frames.
These are independently optional, positive signed-32-bit decimal values
from `AudioManager.getProperty`. Rust copies at most ten UTF-16 units
into stack storage, preserving missing properties and rejecting malformed
values rather than inventing defaults. The JNI call is setup work, not
suitable for the AAudio real-time callback. Use the negotiated AAudio
sample rate and burst size once a stream is open; the hints are not a
measurement or the active route. The emulator fixture compares to the
independent Java public API without opening a stream.

Sources: [Android audio latency guide](https://developer.android.com/ndk/guides/audio/audio-latency)
and [Android 15 AudioManager.getProperty](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/media/java/android/media/AudioManager.java#L6820-L6837).
