#!/usr/bin/env bash
# Fixed disposable API 35 AVD only; never target a connected physical device.
set -euo pipefail
readonly component=dev.lutinrs.runnable/dev.lutinrs.runnable.VoipEndpointsInstrumentation
readonly gestural=com.android.internal.systemui.navbar.gestural
adb_ci() { timeout 25 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
nav_mode() { adb_ci shell settings get secure navigation_mode | tr -d '\r'; }
wait_mode() {
    local expected=$1
    for _ in {1..30}; do
        if [[ $(nav_mode) == "$expected" ]]; then return 0; fi
        sleep .2
    done
    printf 'Android navbar did not reach expected mode %s\n' "$expected" >&2
    return 1
}
initial=$(nav_mode)
restore=
out=$(mktemp)
cleanup() {
    local status=$?
    rm -f "$out"
    if [[ -n "$restore" ]]; then
        if ! adb_ci shell cmd overlay enable-exclusive --category --user 0 "$restore" ||
           ! wait_mode "$initial"; then status=1; fi
    fi
    return "$status"
}
trap cleanup EXIT
if [[ "$initial" != 2 ]]; then
    [[ "$initial" == 0 || "$initial" == 1 ]]
    list=$(adb_ci shell cmd overlay list --user 0 | tr -d '\r')
    restore=$(grep -Ex '\[x\] com\.android\.internal\.systemui\.navbar\.(threebutton|twobutton)' <<< "$list" | cut -d' ' -f2)
    [[ "$restore" =~ ^com\.android\.internal\.systemui\.navbar\.(threebutton|twobutton)$ ]]
    adb_ci shell cmd overlay enable-exclusive --category --user 0 "$gestural"
    wait_mode 2
fi
adb_ci shell am force-stop dev.lutinrs.runnable
if ! timeout 45 adb -s emulator-5554 shell am instrument -w -r -e predictiveGestureFixture true "$component" >"$out"; then
    cat "$out"
    exit 1
fi
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_predictive_system_gesture=verified system-dispatched edge gesture progress cancellation and commit in the disposable app' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
