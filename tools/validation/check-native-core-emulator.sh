#!/usr/bin/env bash
# Dedicated disposable emulator only; no user device.
set -euo pipefail
apk=${1:?native-only APK}
package=dev.lutinrs.nativecore
launch="$package/android.app.NativeActivity"
adb_cmd(){ timeout 25 adb -s emulator-5554 "$@"; }
test -f "$apk"
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
adb_cmd install -r "$apk"
adb_cmd shell am force-stop "$package"
adb_cmd shell am start -W -n "$launch"
pid=""
for ((attempt=0;attempt<30;attempt++)); do
    pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
    if [[ "$pid" =~ ^[0-9]+$ ]]; then
        output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
        if awk -v pid="$pid" '
            $3==pid && $4==pid && index($0,"NativeActivity create") {created++}
            $3==pid && $4==pid && index($0,"NativeActivity start") {started++}
            $3==pid && $4==pid && index($0,"NativeActivity resume") {resumed++}
            $3==pid && $4==pid && index($0,"NativeActivity window") {window++}
            $3==pid && $4==pid && index($0,"NativeActivity input queue") && !index($0,"destroyed") {queue++}
            END {exit !(created==1 && started>=1 && resumed>=1 && window>=1 && queue>=1)}
        ' <<<"$output"; then break; fi
    fi
    sleep 1
done
if [[ ! "$pid" =~ ^[0-9]+$ ]] || ! awk -v pid="$pid" '
    $3==pid&&$4==pid&&index($0,"NativeActivity create"){created++}
    $3==pid&&$4==pid&&index($0,"NativeActivity start"){started++}
    $3==pid&&$4==pid&&index($0,"NativeActivity resume"){resumed++}
    $3==pid&&$4==pid&&index($0,"NativeActivity window"){window++}
    $3==pid&&$4==pid&&index($0,"NativeActivity input queue")&&!index($0,"destroyed"){queue++}
    END{exit !(created==1&&started>=1&&resumed>=1&&window>=1&&queue>=1)}
' <<<"${output:-}"; then
    printf '%s\n' "${output:-native core process missing}" >&2
    exit 1
fi
printf '%s\n' "$output"
printf 'Direct Rust NativeActivity cold launch verified PID %s.\n' "$pid"
adb_cmd shell input keyevent KEYCODE_HOME
for ((attempt=0;attempt<20;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    if grep -q 'NativeActivity pause' <<<"$output"; then break; fi
    sleep 1
done
grep -q 'NativeActivity pause' <<<"$output"
adb_cmd shell am start -W --activity-single-top -n "$launch"
for ((attempt=0;attempt<20;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    if awk 'index($0,"NativeActivity create"){c++} index($0,"NativeActivity resume"){r++} END{exit !(c==1&&r>=2)}' <<<"$output"; then break;fi
    sleep 1
done
awk 'index($0,"NativeActivity create"){c++} index($0,"NativeActivity resume"){r++} END{exit !(c==1&&r>=2)}' <<<"$output"
printf 'Direct Rust NativeActivity warm resume verified PID %s.\n' "$pid"
adb_cmd shell am force-stop "$package"
adb_cmd shell am start -W -n "$launch" --ez lutinrs-native-finish true
for ((attempt=0;attempt<20;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime -s 'lutinrs-native:I' '*:S')
    if awk -v old="$pid" '
        $3!=old&&$4==$3&&index($0,"NativeActivity create"){created[$3]++}
        $3!=old&&$4==$3&&index($0,"NativeActivity destroy"){destroyed[$3]++}
        END{for (p in created) if (created[p]==1&&destroyed[p]==1) ok=1;exit !ok}
    ' <<<"$output"; then
        printf 'Direct Rust NativeActivity owns destroy lifecycle.\n'
        exit 0
    fi
    sleep 1
done
printf '%s\n' "$output" >&2
exit 1
