#!/usr/bin/env bash
# The fixed disposable CI AVD is the only target for synthetic service overrides.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true ]]
readonly package=dev.lutinrs.runnable
readonly component="$package/$package.VoipEndpointsInstrumentation"
adb_ci() { timeout 25 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
[[ $(adb_ci emu avd name | tr -d '\r' | head -n 1) == lutinrs-smoke ]]
out=$(mktemp)
instrument=
cleanup() {
    local rc=$?
    trap - EXIT
    if [[ -n "$instrument" ]]; then
        kill "$instrument" 2>/dev/null || true
        adb_ci shell am force-stop "$package" || true
    fi
    if ! adb_ci shell cmd thermalservice reset; then rc=1; fi
    if (( rc != 0 )); then cat "$out" >&2 || true; fi
    rm -f "$out"
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
adb_ci shell cmd thermalservice override-status 0
adb_ci shell am force-stop "$package"
session=$((1 + (RANDOM * 32768 + RANDOM) % 999999999))
adb_ci shell am instrument -w -r -e thermalCallbackFixture "$session" "$component" >"$out" &
instrument=$!
wait_for_marker() {
    local marker=$1 pid output
    for _ in {1..52}; do
        kill -0 "$instrument" 2>/dev/null || return 1
        pid=$(adb_ci shell pidof -s "$package" | tr -d '\r' || true)
        if [[ $pid =~ ^[0-9]+$ ]]; then
            output=$(adb_ci logcat -d -v brief --pid="$pid" -s lutinrs-demo:I)
            if grep -Fq "LutinRS thermal CI session $session $marker" <<< "$output"; then return 0; fi
        fi
        sleep 0.15
    done
    return 1
}
wait_for_marker seeded
adb_ci shell cmd thermalservice override-status 1
wait_for_marker 'delivered light'
adb_ci shell cmd thermalservice override-status 2
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_thermal_callback=verified ordered synthetic Android thermal status callbacks wake the app native Looper' <<< "$result")" = 1
