#!/usr/bin/env bash
# Dedicated disposable emulator only; no user device.
set -euo pipefail
apk=${1:?native-only APK}
package=dev.lutinrs.nativecore
launch="$package/android.app.NativeActivity"
validator="$(cd "$(dirname "$0")" && pwd)/native_lifecycle.py"
adb_cmd(){ timeout 25 adb -s emulator-5554 "$@"; }
test -f "$apk"
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
adb_cmd install -r "$apk"
adb_cmd shell am force-stop "$package"
adb_cmd shell am start -W -n "$launch"
pid=""
snapshot=""
for ((attempt=0;attempt<30;attempt++)); do
    pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
    if [[ "$pid" =~ ^[0-9]+$ ]]; then
        output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
        if candidate=$(python3 "$validator" settled "$pid" <<<"$output"); then
            # Give a possible initial Android configuration recreation time
            # to settle. Do not treat a transient first window as the
            # instance that the warm-resume test is meant to preserve.
            sleep 0.5
            observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
            if [[ "$observed" == "$pid" ]]; then
                output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
                if confirmed=$(python3 "$validator" settled "$pid" <<<"$output") && [[ "$confirmed" == "$candidate" ]]; then
                    snapshot=$confirmed
                    break
                fi
            fi
        fi
    fi
    sleep 1
done
if [[ ! "$pid" =~ ^[0-9]+$ || -z "$snapshot" ]]; then
    printf '%s\n' "${output:-native core process missing}" >&2
    exit 1
fi
read -r instance creates resumes pauses <<< "$snapshot"
printf '%s\n' "$output"
printf 'Direct Rust NativeActivity cold settled launch verified PID %s instance %s (%s balanced/settled creations).\n' "$pid" "$instance" "$creates"

# Preserve the exact settled instance across pause and warm resume. Previous
# start-up configuration recreations do not count as this resume.
adb_cmd shell input keyevent KEYCODE_HOME
paused=0
for ((attempt=0;attempt<20;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    if state=$(python3 "$validator" settled "$pid" <<<"$output"); then
        read -r current count r p <<< "$state"
        if [[ "$current" == "$instance" && "$count" == "$creates" && "$p" -gt "$pauses" ]]; then paused=1;break;fi
    fi
    sleep 1
done
if (( ! paused )); then printf '%s\n' "$output" >&2;exit 1;fi
adb_cmd shell am start -W --activity-single-top -n "$launch"
warm=0
for ((attempt=0;attempt<20;attempt++)); do
    observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
    if [[ "$observed" =~ ^[0-9]+$ && "$observed" != "$pid" ]]; then
        printf 'NativeActivity warm resume changed PID %s -> %s\n' "$pid" "$observed" >&2; exit 1
    fi
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    if [[ "$observed" == "$pid" ]] && state=$(python3 "$validator" settled "$pid" <<<"$output"); then
        read -r current count r p <<< "$state"
        if [[ "$current" == "$instance" && "$count" == "$creates" && "$r" -gt "$resumes" ]]; then warm=1; break;fi
    fi
    sleep 1
done
if (( ! warm ));then printf '%s\n' "$output" >&2;exit 1;fi
printf 'Direct Rust NativeActivity warm resume verified PID %s instance %s.\n' "$pid" "$instance"
api=$(adb_cmd shell getprop ro.build.version.sdk | tr -d '\r')
[[ "$api" =~ ^[0-9]+$ ]]
if (( api >= 29 )); then
    composed=0
    for ((attempt=0;attempt<5;attempt++)); do
        observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        [[ "$observed" == "$pid" ]] || break
        output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
        if grep -Eq "LutinRS verified own SurfaceControl completion instance=$instance$" <<< "$output" \
            && grep -Eq "LutinRS verified own SurfaceControl replacement instance=$instance$" <<< "$output"; then
            if grep -Eq "LutinRS received own previous SurfaceControl release fence instance=$instance$" <<< "$output"; then
                if grep -Eq "LutinRS verified own previous SurfaceControl fence signaled instance=$instance$" <<< "$output" \
                    && grep -Eq "LutinRS verified own SurfaceControl buffer reused instance=$instance$" <<< "$output"; then
                    composed=1
                    break
                fi
            elif grep -Eq "LutinRS received no reusable previous SurfaceControl buffer instance=$instance$" <<< "$output"; then
                composed=1
                break
            fi
        fi
        sleep 1
    done
    if (( ! composed )); then printf '%s\n' "$output" >&2; exit 1; fi
    grep -E "LutinRS (received own previous SurfaceControl release fence|received no reusable previous SurfaceControl buffer|verified own previous SurfaceControl fence signaled|verified own SurfaceControl buffer reused) instance=$instance$" <<< "$output"
    printf 'Own SurfaceControl first and replacement transactions completed PID %s instance %s.\n' "$pid" "$instance"
fi
# Send one harmless synthetic touch to the foreground disposable fixture.
# Require both projections in the exact same app PID and settled instance.
foreground=$(adb_cmd shell dumpsys activity activities)
if ! grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"; then
    printf 'Refusing synthetic input: disposable native fixture is not foreground.\n' >&2
    exit 1
fi
focused=0
for ((attempt=0;attempt<8;attempt++)); do
    focus=$(adb_cmd shell dumpsys window windows)
    if grep -Eq 'mCurrentFocus=.*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$focus"; then
        focused=1
        break
    fi
    sleep 0.25
done
if (( ! focused )); then
    printf 'Refusing synthetic input: disposable native window is not focused.\n' >&2
    exit 1
fi
adb_cmd shell input touchscreen tap 120 300
input_verified=0
for ((attempt=0;attempt<8;attempt++)); do
    observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
    [[ "$observed" == "$pid" ]] || break
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    if grep -Eq "LutinRS verified own native motion projection down instance=$instance$" <<< "$output" \
        && grep -Eq "LutinRS verified own native motion projection up instance=$instance$" <<< "$output"; then
        input_verified=1
        break
    fi
    sleep 0.5
done
if (( ! input_verified )); then printf '%s\n' "$output" >&2; exit 1; fi
printf 'Own native input projection verified PID %s instance %s.\n' "$pid" "$instance"
before_finish=$(adb_cmd logcat -d -v threadtime -s 'lutinrs-native:I' '*:S' | python3 "$validator" pids "$pid")
adb_cmd shell am force-stop "$package"
adb_cmd shell am start -W -n "$launch" --ez lutinrs-native-finish true
for ((attempt=0;attempt<20;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime -s 'lutinrs-native:I' '*:S')
    if finished=$(python3 "$validator" finished "$pid" --exclude "$before_finish" <<<"$output"); then
        printf 'Direct Rust NativeActivity owns destroy lifecycle in process %s.\n' "$finished"
        exit 0
    fi
    sleep 1
done
printf '%s\n' "$output" >&2
exit 1
