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
# The shell setting is only changed on this disposable AVD. Preserve its
# original mode even when an assertion fails.
original_mode=$(adb_cmd shell cmd uimode night | tr -d '\r')
case "$original_mode" in
    'Night mode: yes'|'Night mode: no'|'Night mode: auto'|'Night mode: custom_schedule'|'Night mode: custom_bedtime') ;;
    *) printf 'Unexpected emulator UI mode: %s\n' "$original_mode" >&2; exit 1 ;;
esac
restore_mode() { adb_cmd shell cmd uimode night "${original_mode#Night mode: }" >/dev/null; }
trap restore_mode EXIT
adb_cmd shell cmd uimode night no
adb_cmd install -r "$apk"
adb_cmd shell am force-stop "$package"
adb_cmd shell am start -W -n "$launch" --ez lutinrs-native-finish-on-touch true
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
    adb_cmd logcat -d -v threadtime -s 'lutinrs-native:I' '*:S' >&2 || true
    printf '%s\n' "${output:-native core process missing}" >&2
    exit 1
fi
read -r instance creates resumes pauses <<< "$snapshot"
grep -Eq "^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS native resource qualifier matching verified instance=$instance$" <<< "$output" ||
    { printf '%s\n' "$output" >&2; exit 1; }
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
if (( api >= 30 )); then
    grep -Eq "^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS direct NativeActivity frame rate hint applied and cleared instance=$instance$" <<< "$output" ||
        { printf '%s\n' "$output" >&2; exit 1; }
    printf 'Own native window frame rate hint and clear accepted PID %s instance %s.\n' "$pid" "$instance"
fi
if (( api >= 29 )); then
    composed=0
    for ((attempt=0;attempt<5;attempt++)); do
        observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        [[ "$observed" == "$pid" ]] || break
        output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
        if grep -Eq "LutinRS verified own SurfaceControl completion instance=$instance$" <<< "$output" \
            && grep -Eq "LutinRS verified own SurfaceControl replacement instance=$instance$" <<< "$output" \
            && grep -Eq "LutinRS verified own SurfaceControl full after partial completed instance=$instance$" <<< "$output" \
            && { (( api < 31 )) || grep -Eq "LutinRS verified own SurfaceControl opaque default restored instance=$instance$" <<< "$output"; }; then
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
    grep -E "LutinRS verified own SurfaceControl first partial damage rejected instance=$instance$" <<< "$output" ||
        { printf '%s\n' "$output" >&2; exit 1; }
    grep -E "LutinRS verified own SurfaceControl partial damage completed instance=$instance$" <<< "$output" ||
        { printf '%s\n' "$output" >&2; exit 1; }
    grep -E "LutinRS verified own SurfaceControl full after partial completed instance=$instance$" <<< "$output"
    if (( api >= 31 )); then
        for entry in 'rotated buffer completed' 'partial damage after rotation rejected' 'color-space buffer completed' 'partial damage after color change rejected' 'default buffer style restored' 'placed buffer completed' 'partial damage after placement rejected' 'default placement restored' 'opacity transaction completed' 'partial damage after opacity rejected' 'opaque default restored'; do
            grep -E "LutinRS verified own SurfaceControl $entry instance=$instance$" <<< "$output" ||
                { printf '%s\n' "$output" >&2; exit 1; }
        done
    fi
    printf 'Own SurfaceControl first and replacement transactions completed PID %s instance %s.\n' "$pid" "$instance"
    grep -E "LutinRS verified own SurfaceControl latch report instance=$instance$" <<< "$output" ||
        { printf '%s\n' "$output" >&2; exit 1; }
    grep -E "LutinRS (verified own SurfaceControl present fence signaled|own SurfaceControl present fence not available) instance=$instance$" <<< "$output" ||
        { printf '%s\n' "$output" >&2; exit 1; }
    if (( api >= 33 )); then
        grep -E "LutinRS verified impossible native frame budget returned no target instance=$instance$" <<< "$output" ||
            { printf '%s\n' "$output" >&2; exit 1; }
        grep -E "LutinRS verified native frame target satisfies budget instance=$instance$" <<< "$output" ||
            { printf '%s\n' "$output" >&2; exit 1; }
        grep -E "LutinRS verified own SurfaceControl timeline-tagged completion instance=$instance$" <<< "$output" ||
            { printf '%s\n' "$output" >&2; exit 1; }
    fi
fi
# Require fresh main-thread notifications on the same Activity (not startup
# markers or a replacement with newly read resources).
night_transition() {
    local value=$1 direction=$2 pattern before current count r p attempt
    pattern="^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS direct NativeActivity resource $direction instance=$instance$"
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    before=$(grep -Ec "$pattern" <<< "$output" || true)
    adb_cmd shell cmd uimode night "$value"
    for ((attempt=0;attempt<30;attempt++)); do
        [[ $(adb_cmd shell pidof -s "$package" | tr -d '\r' || true) == "$pid" ]] || break
        output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
        if state=$(python3 "$validator" settled "$pid" <<< "$output"); then
            read -r current count r p <<< "$state"
            [[ "$current" == "$instance" && "$count" == "$creates" ]] || break
            if [[ $(grep -Ec "$pattern" <<< "$output" || true) -eq $((before + 1)) ]]; then
                return 0
            fi
        fi
        sleep 0.5
    done
    printf 'Native resource change %s was not observed on the retained main-thread Activity.\n%s\n' "$direction" "$output" >&2
    return 1
}
night_transition yes day-to-night
night_transition no night-to-day
printf 'Native resource tracker verified both UI-mode changes without recreating PID %s instance %s.\n' "$pid" "$instance"

# Send one harmless synthetic touch to the foreground disposable fixture.
# Require both projections in the exact same app PID and settled instance.
foreground=$(adb_cmd shell dumpsys activity activities)
if ! grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"; then
    printf 'Refusing synthetic input: disposable native fixture is not foreground.\n' >&2
    exit 1
fi
focused=0
for ((attempt=0;attempt<12;attempt++)); do
    observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
    [[ "$observed" == "$pid" ]] || break
    focus_log=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    # Latest focus transition of the exact native lifecycle instance.
    last_focus=$(awk -v id="$instance" '
        $0 ~ ("LutinRS own native window focus gained instance=" id "$") { state="gained" }
        $0 ~ ("LutinRS own native window focus lost instance=" id "$") { state="lost" }
        END { print state }
    ' <<< "$focus_log")
    if [[ "$last_focus" == gained ]]; then
        focused=1
        break
    fi
    sleep 0.25
done
if (( ! focused )); then
    printf 'Refusing synthetic input: no current focus callback from the disposable native window.\n' >&2
    exit 1
fi
# This private test Activity fills the display; use its center rather than
# hard-coding a coordinate that could fall in a system bar on a small AVD.
size=$(adb_cmd shell wm size | tr -d '\r' | awk '/^(Physical|Override) size: [0-9]+x[0-9]+$/ {last=$3} END {print last}')
if [[ ! "$size" =~ ^([1-9][0-9]{1,3})x([1-9][0-9]{1,3})$ ]]; then
    printf 'Refusing synthetic input: cannot verify disposable emulator display size.\n' >&2
    exit 1
fi
x=$((BASH_REMATCH[1] / 2))
y=$((BASH_REMATCH[2] / 2))
# Recheck own foreground after the focus/display queries.
foreground=$(adb_cmd shell dumpsys activity activities)
grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"
adb_cmd shell input touchscreen tap "$x" "$y"
input_verified=0
for ((attempt=0;attempt<16;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    if grep -Eq "LutinRS verified own native motion projection down instance=$instance$" <<< "$output" \
        && grep -Eq "LutinRS verified own native motion projection up instance=$instance$" <<< "$output" \
        && python3 "$validator" input-finished "$pid" --instance "$instance" <<<"$output" \
        && ! grep -q "LutinRS native input dispatch stopped after queue error" <<<"$output"; then
        input_verified=1
        break
    fi
    sleep 0.5
done
if (( ! input_verified )); then printf '%s\n' "$output" >&2; exit 1; fi
printf 'Own native input projection and managed queue teardown verified PID %s instance %s.\n' "$pid" "$instance"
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
