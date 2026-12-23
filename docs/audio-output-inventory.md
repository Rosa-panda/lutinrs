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
