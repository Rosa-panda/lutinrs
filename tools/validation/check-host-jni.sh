#!/usr/bin/env sh
# Verification only: require a Linux host with rustc and a JDK.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
# The fixture compiles the library files directly, so it names the features they need.
rustc --edition=2021 --crate-type=cdylib -C panic=abort --cfg 'feature="audio"' --cfg 'feature="telecom"' \
    "$root/tools/validation/jvm/native.rs" -o "$out/libjni_smoke.so"
# Compile only verification ABI stubs into the temporary host classpath.
set -- "$root/tools/validation/jvm/android/content/SharedPreferences.java" \
    "$root/tools/validation/jvm/android/content/Context.java" \
    "$root/tools/validation/jvm/android/hardware/camera2/CameraManager.java" \
    "$root/tools/validation/jvm/android/hardware/camera2/CameraCharacteristics.java" \
    "$root/tools/validation/jvm/android/hardware/camera2/params/MandatoryStreamCombination.java" \
    "$root/tools/validation/jvm/android/util/Size.java" \
    "$root/tools/validation/jvm/android/content/ServiceConnection.java" \
    "$root/tools/validation/jvm/android/content/ContentResolver.java" \
    "$root/tools/validation/jvm/android/database/Cursor.java" \
    "$root/tools/validation/jvm/android/content/UriPermission.java" \
    "$root/tools/validation/jvm/android/content/pm/ApplicationInfo.java" \
    "$root/tools/validation/jvm/android/content/pm/PackageInfo.java" \
    "$root/tools/validation/jvm/android/content/pm/ComponentInfo.java" \
    "$root/tools/validation/jvm/android/content/pm/ServiceInfo.java" \
    "$root/tools/validation/jvm/android/content/pm/ProviderInfo.java" \
    "$root/tools/validation/jvm/android/os/PatternMatcher.java" \
    "$root/tools/validation/jvm/android/os/Parcelable.java" \
    "$root/tools/validation/jvm/android/os/PersistableBundle.java" \
    "$root/tools/validation/jvm/android/content/pm/ResolveInfo.java" \
    "$root/tools/validation/jvm/android/content/pm/PackageManager.java" \
    "$root/tools/validation/jvm/android/os/Build.java" \
    "$root/tools/validation/jvm/android/os/ParcelUuid.java" \
    "$root/tools/validation/jvm/android/os/SystemClock.java" \
    "$root/tools/validation/jvm/android/os/StatFs.java" \
    "$root/tools/validation/jvm/android/os/PowerManager.java" \
    "$root/tools/validation/jvm/android/net/ConnectivityManager.java" \
    "$root/tools/validation/jvm/android/net/Network.java" \
    "$root/tools/validation/jvm/android/net/Uri.java" \
    "$root/tools/validation/jvm/android/os/ParcelFileDescriptor.java" \
    "$root/tools/validation/jvm/android/net/NetworkCapabilities.java" \
    "$root/tools/validation/jvm/android/util/DisplayMetrics.java" \
    "$root/tools/validation/jvm/android/util/TypedValue.java" \
    "$root/tools/validation/jvm/android/content/res/Resources.java" \
    "$root/tools/validation/jvm/android/content/res/Configuration.java" \
    "$root/tools/validation/jvm/android/os/LocaleList.java" \
    "$root/tools/validation/jvm/android/os/Looper.java" \
    "$root/tools/validation/jvm/android/os/Handler.java" \
    "$root/tools/validation/jvm/android/media/AudioManager.java" \
    "$root/tools/validation/jvm/android/media/AudioAttributes.java" \
    "$root/tools/validation/jvm/android/media/AudioFocusRequest.java" \
    "$root/tools/validation/jvm/android/media/AudioDeviceInfo.java" \
    "$root/tools/validation/jvm/android/media/AudioProfile.java" \
    "$root/tools/validation/jvm/android/os/OutcomeReceiver.java" \
    "$root/tools/validation/jvm/android/telecom/CallException.java" \
    "$root/tools/validation/jvm/android/telecom/ConnectionService.java" \
    "$root/tools/validation/jvm/dev/lutinrs/fixture/OwnConnection.java" \
    "$root/tools/validation/jvm/dev/lutinrs/fixture/NotConnection.java" \
    "$root/tools/validation/jvm/android/telecom/DisconnectCause.java" \
    "$root/tools/validation/jvm/android/content/ComponentName.java" \
    "$root/tools/validation/jvm/android/telecom/PhoneAccountHandle.java" \
    "$root/tools/validation/jvm/android/telecom/PhoneAccount.java" \
    "$root/tools/validation/jvm/android/telecom/CallEventCallback.java" \
    "$root/tools/validation/jvm/android/telecom/CallControlCallback.java" \
    "$root/tools/validation/jvm/android/telecom/TelecomManager.java" \
    "$root/tools/validation/jvm/android/telecom/CallAttributes.java" \
    "$root/tools/validation/jvm/android/telecom/CallControl.java" \
    "$root/tools/validation/jvm/android/telecom/CallEndpoint.java" \
    "$root/tools/validation/jvm/android/app/Activity.java" \
    "$root/tools/validation/jvm/android/app/ActivityManager.java" \
    "$root/tools/validation/jvm/android/app/LocaleManager.java" \
    "$root/tools/validation/jvm/android/app/UiModeManager.java" \
    "$root/tools/validation/jvm/android/app/NotificationManager.java" \
    "$root/tools/validation/jvm/android/app/NotificationChannel.java" \
    "$root/tools/validation/jvm/android/app/Notification.java" \
    "$root/tools/validation/jvm/android/app/PendingIntent.java" \
    "$root/tools/validation/jvm/android/view/Window.java" \
    "$root/tools/validation/jvm/android/view/WindowInsets.java" \
    "$root/tools/validation/jvm/android/view/WindowInsetsController.java" \
    "$root/tools/validation/jvm/android/graphics/Insets.java" \
    "$root/tools/validation/jvm/android/view/View.java" \
    "$root/tools/validation/jvm/android/view/Display.java" \
    "$root/tools/validation/jvm/android/view/Choreographer.java" \
    "$root/tools/validation/jvm/android/widget/Toast.java" \
    "$root/tools/validation/jvm/android/content/ClipData.java" \
    "$root/tools/validation/jvm/android/content/ClipDescription.java" \
    "$root/tools/validation/jvm/android/content/ClipboardManager.java" \
    "$root/tools/validation/jvm/android/content/Intent.java"
if command -v javac >/dev/null 2>&1; then
    javac -d "$out" "$@"
else
    java "$root/tools/validation/jvm/CompileFixture.java" -d "$out" "$@"
fi
if ! java -Xcheck:jni -cp "$out" "$root/tools/validation/jvm/JniSmoke.java" \
    "$out/libjni_smoke.so" > "$out/jvm.log" 2>&1; then
    cat "$out/jvm.log"
    exit 1
fi
cat "$out/jvm.log"
grep -Fxq 'Direct JNI smoke passed' "$out/jvm.log"
! grep -Eq 'WARNING|FATAL ERROR' "$out/jvm.log" || exit 1
