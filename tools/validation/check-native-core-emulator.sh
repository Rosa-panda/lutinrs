#!/usr/bin/env bash
# Dedicated disposable emulator only; no user device.
set -euo pipefail
apk=${1:?native-only APK}
input_mode=${2:-managed}
[[ "$input_mode" == managed || "$input_mode" == unmanaged || "$input_mode" == invalid-bootstrap ]]
package=dev.lutinrs.nativecore
launch="$package/android.app.NativeActivity"
validator="$(cd "$(dirname "$0")" && pwd)/native_lifecycle.py"
adb_cmd(){ timeout 25 adb -s emulator-5554 "$@"; }
test -f "$apk"
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
adb_cmd install -r "$apk"

# No input is delivered to the fixture in either test. A save exception
# leaves outSize zero and takes the same normal finish route as resume.
verify_native_lifecycle_panic_exit() {
    local phase="$1" fault_pid="" fault_id="" logs="" foreground=""
    adb_cmd shell am force-stop "$package"
    adb_cmd shell am start -W -n "$launch" --ez "lutinrs-native-panic-on-$phase" true
    for ((attempt=0;attempt<24;attempt++)); do
        fault_pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$fault_pid" =~ ^[0-9]+$ ]]; then
            logs=$(adb_cmd logcat -d -v threadtime --pid="$fault_pid" -s 'lutinrs-native:I' '*:S')
            if [[ "$phase" == resume ]] || python3 "$validator" settled "$fault_pid" <<< "$logs" >/dev/null; then
                break
            fi
        fi
        sleep 0.25
    done
    [[ "$fault_pid" =~ ^[0-9]+$ ]] || return 1
    if [[ "$phase" == save ]]; then
        # HOME is delivered to the system, not the synthetic Activity.
        adb_cmd shell input keyevent KEYCODE_HOME
    fi
    for ((attempt=0;attempt<24;attempt++)); do
        logs=$(adb_cmd logcat -d -v threadtime --pid="$fault_pid" -s 'lutinrs-native:I' '*:S')
        fault_id=$(sed -nE "s/.* LutinRS synthetic lifecycle fault $phase entered instance=([0-9]+)$/\1/p" <<< "$logs" | tail -n 1)
        if [[ "$fault_id" =~ ^[0-9]+$ ]] \
            && grep -Eq "LutinRS native lifecycle fixture input=$input_mode instance=$fault_id$" <<< "$logs" \
            && grep -Eq "LutinRS synthetic lifecycle fault $phase retired instance=$fault_id$" <<< "$logs"; then
            foreground=$(adb_cmd shell dumpsys activity activities)
            if ! grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"; then
                printf 'NativeActivity retired after %s panic with %s input mode and no fixture input (PID %s).\n' \
                    "$phase" "$input_mode" "$fault_pid"
                return 0
            fi
        fi
        sleep 0.25
    done
    printf '%s\n' "$logs" >&2
    return 1
}
if [[ "$input_mode" == invalid-bootstrap ]]; then
    adb_cmd shell am force-stop "$package"
    adb_cmd shell am start -W -n "$launch"
    pid=""
    logs=""
    for ((attempt=0;attempt<24;attempt++)); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$pid" =~ ^[0-9]+$ ]]; then
            logs=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
            if grep -Eq "^\S+\s+\S+\s+$pid\s+$pid\s+I\s+lutinrs-native:\s+LutinRS rejected a synthetic invalid restore envelope before installing callbacks$" <<< "$logs" \
                && ! grep -Fq 'LutinRS direct NativeActivity create instance=' <<< "$logs"; then
                foreground=$(adb_cmd shell dumpsys activity activities)
                if ! grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"; then
                    printf 'NativeActivity retired after rejecting a synthetic invalid restore envelope (PID %s).\n' "$pid"
                    exit 0
                fi
            fi
        fi
        sleep 0.25
    done
    printf '%s\n' "$logs" >&2
    exit 1
fi
if [[ "$input_mode" == unmanaged ]]; then
    verify_native_lifecycle_panic_exit resume
    exit 0
fi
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
grep -Eq "^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS native language and region resource candidates verified instance=$instance$" <<< "$output" ||
    { printf '%s\n' "$output" >&2; exit 1; }
grep -Eq "^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS native density and direction qualifiers verified instance=$instance$" <<< "$output" ||
    { printf '%s\n' "$output" >&2; exit 1; }
grep -Eq "^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS native DP resource qualifiers verified instance=$instance$" <<< "$output" ||
    { printf '%s\n' "$output" >&2; exit 1; }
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
            && grep -Eq "LutinRS verified own SurfaceControl visibility submitted without replacing its buffer instance=$instance$" <<< "$output" \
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
    grep -E "LutinRS verified own SurfaceControl visibility submitted without replacing its buffer instance=$instance$" <<< "$output"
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
# Send one harmless synthetic touch to the foreground disposable fixture.
# Require both projections in the exact same app PID and settled instance.
foreground=$(adb_cmd shell dumpsys activity activities)
if ! grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"; then
    printf 'Refusing synthetic input: disposable native fixture is not foreground.\n' >&2
    exit 1
fi
focused=0
last_focus=''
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
    printf 'Refusing synthetic input: disposable native window was not focused (PID %s, instance %s, latest focus %s).\n' \
        "$pid" "$instance" "${last_focus:-unobserved}" >&2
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
        && ! grep -q "LutinRS native input queue read error" <<<"$output"; then
        input_verified=1
        break
    fi
    sleep 0.5
done
if (( ! input_verified )); then printf '%s\n' "$output" >&2; exit 1; fi
printf 'Own native input projection and managed queue teardown verified PID %s instance %s.\n' "$pid" "$instance"

# Use a fresh, non-finish-on-touch Activity for resource changes. The
# previous test deliberately finishes its own window after the last touch.
density_transition() {
    local from=$1 to=$2 pattern before current count r p attempt state
    pattern="^[^ ]+[[:space:]]+[^ ]+[[:space:]]+$pid[[:space:]]+$pid[[:space:]]+I[[:space:]]+lutinrs-native:[[:space:]]+LutinRS verified native resource density $from->$to instance=$instance$"
    output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
    before=$(grep -Ec "$pattern" <<< "$output" || true)
    adb_cmd shell wm density "$to"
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
    adb_cmd shell wm density >&2 || true
    printf 'Native density change %s->%s was not observed on the retained main-thread Activity.\n%s\n' "$from" "$to" "$output" >&2
    return 1
}
verify_native_density_fresh() (
    local prior_pid=$1 pid='' instance='' creates='' resumes='' pauses='' snapshot='' output=''
    local attempt density_state physical_density override_density original_density changed_density
    adb_cmd shell am force-stop "$package"
    adb_cmd shell am start -W -n "$launch"
    for ((attempt=0;attempt<25;attempt++)); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$pid" =~ ^[0-9]+$ && "$pid" != "$prior_pid" ]]; then
            output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s 'lutinrs-native:I' '*:S')
            if snapshot=$(python3 "$validator" settled "$pid" <<< "$output"); then
                break
            fi
        fi
        sleep 0.25
    done
    if [[ ! "$pid" =~ ^[0-9]+$ || "$pid" == "$prior_pid" || -z "$snapshot" ]]; then
        printf 'No fresh NativeActivity window for density validation (prior %s, current %s).\n%s\n' \
            "$prior_pid" "${pid:-missing}" "$output" >&2
        return 1
    fi
    read -r instance creates resumes pauses <<< "$snapshot"
    density_state=$(adb_cmd shell wm density | tr -d '\r')
    physical_density=$(awk '/^Physical density: [0-9]+$/ {print $3}' <<< "$density_state")
    override_density=$(awk '/^Override density: [0-9]+$/ {print $3}' <<< "$density_state")
    original_density=${override_density:-$physical_density}
    [[ "$original_density" =~ ^[1-9][0-9]{1,3}$ ]]
    changed_density=$((original_density + 24))
    restore_density() { adb_cmd shell wm density "${override_density:-reset}" >/dev/null; }
    trap restore_density EXIT
    density_transition "$original_density" "$changed_density"
    density_transition "$changed_density" "$original_density"
    restore_density
    trap - EXIT
    printf 'Native resource tracker verified both density changes without recreating PID %s instance %s.\n' "$pid" "$instance"
)
verify_native_density_fresh "$pid"

# Induce an unwind only in the disposable app's opted-in input handler.
# Android must remove that window normally without wedging its input queue.
verify_native_input_panic_exit() {
    local fault_pid="" fault_id="" logs="" foreground="" current=""
    adb_cmd shell am force-stop "$package"
    adb_cmd shell am start -W -n "$launch" --ez lutinrs-native-panic-on-input true
    for ((attempt=0;attempt<20;attempt++)); do
        fault_pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$fault_pid" =~ ^[0-9]+$ ]]; then
            logs=$(adb_cmd logcat -d -v threadtime --pid="$fault_pid" -s 'lutinrs-native:I' '*:S')
            if current=$(python3 "$validator" settled "$fault_pid" <<< "$logs"); then
                read -r fault_id _ <<< "$current"
                foreground=$(adb_cmd shell dumpsys activity activities)
                if grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground" \
                    && grep -Eq "LutinRS own native window focus gained instance=$fault_id$" <<< "$logs"; then
                    break
                fi
                fault_id=""
            fi
        fi
        sleep 0.25
    done
    [[ "$fault_pid" =~ ^[0-9]+$ && "$fault_id" =~ ^[0-9]+$ ]] || return 1
    adb_cmd shell input touchscreen tap "$x" "$y"
    for ((attempt=0;attempt<16;attempt++)); do
        logs=$(adb_cmd logcat -d -v threadtime --pid="$fault_pid" -s 'lutinrs-native:I' '*:S')
        foreground=$(adb_cmd shell dumpsys activity activities)
        if grep -Eq "^\S+\s+\S+\s+$fault_pid\s+$fault_pid\s+I\s+lutinrs-native:\s+LutinRS synthetic input fault entered instance=$fault_id$" <<< "$logs" \
            && grep -Eq "^\S+\s+\S+\s+$fault_pid\s+$fault_pid\s+I\s+lutinrs-native:\s+LutinRS synthetic input fault retired instance=$fault_id$" <<< "$logs" \
            && ! grep -Eq '(mResumedActivity|topResumedActivity).*dev[.]lutinrs[.]nativecore/android[.]app[.]NativeActivity' <<< "$foreground"; then
            printf 'NativeActivity retired normally after an app input panic in PID %s.\n' "$fault_pid"
            return 0
        fi
        sleep 0.25
    done
    printf '%s\n' "$logs" >&2
    return 1
}
verify_native_input_panic_exit

verify_native_lifecycle_panic_exit resume
verify_native_lifecycle_panic_exit save

# Preserve the task while killing only its stopped app process. Force-stop
# is used only before this independent scenario, never between save/restore.
verify_native_state_after_process_death() {
    local old="" instance="" state="" logs="" observed="" restored="" restored_id="" saved=0 killed=0
    local -a launch_state=(shell am start -W -a android.intent.action.MAIN
        -c android.intent.category.LAUNCHER -f 0x10200000 -n "$launch"
        --ez lutinrs-native-check-save true)
    adb_cmd shell am force-stop "$package"
    adb_cmd "${launch_state[@]}"
    for ((attempt=0;attempt<20;attempt++)); do
        old=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$old" =~ ^[0-9]+$ ]]; then
            logs=$(adb_cmd logcat -d -v threadtime --pid="$old" -s 'lutinrs-native:I' '*:S')
            if state=$(python3 "$validator" settled "$old" <<< "$logs"); then
                read -r instance _ <<< "$state"
                # A no-op wait for a second settled sample rejects transient
                # first windows during launch-time Activity recreation.
                sleep 0.5
                logs=$(adb_cmd logcat -d -v threadtime --pid="$old" -s 'lutinrs-native:I' '*:S')
                if [[ "$(python3 "$validator" settled "$old" <<< "$logs")" == "$state" ]]; then
                    break
                fi
                instance=""
            fi
        fi
        sleep 0.5
    done
    [[ "$old" =~ ^[0-9]+$ && "$instance" =~ ^[0-9]+$ ]] || return 1
    adb_cmd shell input keyevent KEYCODE_HOME
    for ((attempt=0;attempt<24;attempt++)); do
        logs=$(adb_cmd logcat -d -v threadtime --pid="$old" -s 'lutinrs-native:I' '*:S')
        if grep -Eq "LutinRS direct NativeActivity save instance=$instance$" <<< "$logs" \
            && grep -Eq "^\S+\s+\S+\s+$old\s+$old\s+I\s+lutinrs-native:\s+LutinRS wrote native saved state directly into platform buffer instance=$instance$" <<< "$logs" \
            && grep -Eq "^\S+\s+\S+\s+$old\s+$old\s+I\s+lutinrs-native:\s+LutinRS refused oversized native saved state before encoder instance=$instance$" <<< "$logs" \
            && grep -Eq "LutinRS direct NativeActivity stop instance=$instance$" <<< "$logs" \
            && ! grep -Eq "LutinRS direct NativeActivity destroy instance=$instance$" <<< "$logs"; then
            saved=1
            break
        fi
        sleep 0.5
    done
    if (( ! saved )); then printf '%s\n' "$logs" >&2; return 1; fi
    grep -E "^\S+\s+\S+\s+$old\s+$old\s+I\s+lutinrs-native:\s+LutinRS refused oversized native saved state before encoder instance=$instance$" <<< "$logs"
    for ((attempt=0;attempt<12;attempt++)); do
        adb_cmd shell am kill "$package"
        observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ -z "$observed" ]]; then killed=1; break; fi
        sleep 0.5
    done
    if (( ! killed )); then printf 'Saved task process did not exit: %s\n' "$old" >&2; return 1; fi
    adb_cmd "${launch_state[@]}"
    for ((attempt=0;attempt<24;attempt++)); do
        observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$observed" =~ ^[0-9]+$ && "$observed" != "$old" ]]; then
            logs=$(adb_cmd logcat -d -v threadtime --pid="$observed" -s 'lutinrs-native:I' '*:S')
            if restored=$(python3 "$validator" settled "$observed" <<< "$logs"); then
                read -r restored_id _ <<< "$restored"
                if grep -Eq "^\S+\s+\S+\s+$observed\s+$observed\s+I\s+lutinrs-native:\s+LutinRS restored exact native saved state source_pid=$old source_instance=$instance instance=$restored_id$" <<< "$logs" \
                    && { (( api < 30 )) || awk -v process="$observed" -v old="$old" -v id="$restored_id" '
                        $3 == process && $4 != process && $5 == "I" && $6 == "lutinrs-native:" &&
                        $0 ~ ("LutinRS verified own prior process exit record off UI source_pid=" old " instance=" id "$") {
                            print; found = 1
                        }
                        END { exit !found }
                    ' <<< "$logs"; }; then
                    grep -E "LutinRS restored exact native saved state source_pid=$old source_instance=$instance instance=$restored_id$" <<< "$logs"
                    printf 'NativeActivity verified saved state after process death: %s -> %s.\n' "$old" "$observed"
                    return 0
                fi
            fi
        fi
        sleep 0.5
    done
    printf '%s\n' "$logs" >&2
    return 1
}

before_finish=$(adb_cmd logcat -d -v threadtime -s 'lutinrs-native:I' '*:S' | python3 "$validator" pids "$pid")
adb_cmd shell am force-stop "$package"
adb_cmd shell am start -W -n "$launch" --ez lutinrs-native-finish true
for ((attempt=0;attempt<20;attempt++)); do
    output=$(adb_cmd logcat -d -v threadtime -s 'lutinrs-native:I' '*:S')
    if finished=$(python3 "$validator" finished "$pid" --exclude "$before_finish" <<<"$output"); then
        printf 'Direct Rust NativeActivity owns destroy lifecycle in process %s.\n' "$finished"
        verify_native_state_after_process_death
        exit 0
    fi
    sleep 1
done
printf '%s\n' "$output" >&2
exit 1
