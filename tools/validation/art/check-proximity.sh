#!/usr/bin/env bash
# The two distance values below are injected into a disposable CI emulator.
set -euo pipefail
readonly package=dev.lutinrs.runnable
readonly component="$package/$package.VoipEndpointsInstrumentation"
adb_ci() { timeout 25 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
set_distance() {
    local reply
    reply=$(adb_ci emu sensor set proximity "$1" | tr -d '\r')
    if grep -q '^KO' <<< "$reply"; then
        printf '%s\n' "$reply" >&2
        return 1
    fi
}
set_distance 1
adb_ci shell am force-stop "$package"
out=$(mktemp)
instrument=
cleanup() {
    local rc=$?
    if (( rc != 0 )); then cat "$out" >&2 || true; fi
    if [[ -n "$instrument" ]]; then kill "$instrument" 2>/dev/null || true; fi
    rm -f "$out"
    set_distance 1 || true
}
trap cleanup EXIT
adb_ci shell am instrument -w -r -e proximityFixture true "$component" >"$out" &
instrument=$!
wait_for_marker() {
    local marker=$1 pid output
    for _ in {1..40}; do
        if ! kill -0 "$instrument" 2>/dev/null; then return 1; fi
        pid=$(adb_ci shell pidof -s "$package" | tr -d '\r' || true)
        if [[ $pid =~ ^[0-9]+$ ]]; then
            output=$(adb_ci logcat -d -v brief --pid="$pid" -s lutinrs-demo:I)
            if grep -Fq "$marker" <<< "$output"; then return 0; fi
        fi
        sleep 0.15
    done
    return 1
}
wait_for_marker 'LutinRS proximity CI queue ready'
set_distance 0
wait_for_marker 'LutinRS proximity CI received injected zero'
set_distance 1
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_proximity=verified ordered injected proximity centimeters on a native app Looper and explicit disable' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
