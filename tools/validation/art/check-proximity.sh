#!/usr/bin/env bash
# Only inject virtual sensor values into the fixed disposable CI emulator.
set -euo pipefail
readonly package=dev.lutinrs.runnable
readonly component="$package/$package.VoipEndpointsInstrumentation"
adb_ci() { timeout 25 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
set_sensor() {
    local reply
    reply=$(adb_ci emu sensor set "$1" "$2" | tr -d '\r')
    if grep -q '^KO' <<< "$reply"; then
        printf '%s\n' "$reply" >&2
        return 1
    fi
}
set_sensor proximity 1
adb_ci shell am force-stop "$package"
out=$(mktemp)
instrument=
cleanup() {
    local rc=$?
    if (( rc != 0 )); then cat "$out" >&2 || true; fi
    if [[ -n "$instrument" ]]; then kill "$instrument" 2>/dev/null || true; fi
    rm -f "$out"
    set_sensor proximity 1 || true
    set_sensor light 30 || true
    set_sensor pressure 1013.25 || true
    set_sensor magnetic-field 0:5.9:-48.4 || true
    set_sensor humidity 31 || true
    set_sensor temperature 21 || true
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
set_sensor proximity 0
wait_for_marker 'LutinRS proximity CI received injected zero'
set_sensor proximity 1
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_proximity=verified ordered injected proximity centimeters on a native app Looper and explicit disable' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

# Keep the light fixture in a new app process; do not reuse the proximity queue.
set_sensor light 30
adb_ci shell am force-stop "$package"
adb_ci shell am instrument -w -r -e ambientLightFixture true "$component" >"$out" &
instrument=$!
wait_for_marker 'LutinRS ambient light CI queue ready'
set_sensor light 137.25
wait_for_marker 'LutinRS ambient light CI received first lux sample'
set_sensor light 318.5
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_ambient_light=verified ordered virtual lux samples on an app NDK Looper with explicit disable' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

set_sensor pressure 1013.25
adb_ci shell am force-stop "$package"
adb_ci shell am instrument -w -r -e pressureFixture true "$component" >"$out" &
instrument=$!
wait_for_marker 'LutinRS pressure CI queue ready'
set_sensor pressure 1005.5
wait_for_marker 'LutinRS pressure CI received first pressure_hpa sample'
set_sensor pressure 998.25
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_pressure=verified ordered virtual barometer hPa on an app NDK Looper with explicit disable' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_pressure_timing=verified native barometer rejects too-fast requests and reports rounded submitted timing' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_pressure_retime=verified active native barometer retiming keeps the same queue and ordered virtual samples' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

set_sensor humidity 31
adb_ci shell am force-stop "$package"
adb_ci shell am instrument -w -r -e humidityFixture true "$component" >"$out" &
instrument=$!
wait_for_marker 'LutinRS humidity CI queue ready'
set_sensor humidity 42.25
wait_for_marker 'LutinRS humidity CI received first relative_percent sample'
set_sensor humidity 68.5
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_humidity=verified ordered virtual relative humidity percent through an app NDK Looper' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

set_sensor temperature 21
adb_ci shell am force-stop "$package"
adb_ci shell am instrument -w -r -e ambientTemperatureFixture true "$component" >"$out" &
instrument=$!
wait_for_marker 'LutinRS ambient temperature CI queue ready'
set_sensor temperature -5.5
wait_for_marker 'LutinRS ambient temperature CI received first celsius sample'
set_sensor temperature 17.25
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_ambient_temperature=verified ordered virtual ambient Celsius including a negative value through an app NDK Looper' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

set_sensor magnetic-field 0:5.9:-48.4
adb_ci shell am force-stop "$package"
adb_ci shell am instrument -w -r -e magneticFieldFixture true "$component" >"$out" &
instrument=$!
wait_for_marker 'LutinRS magnetic CI queue ready'
set_sensor magnetic-field -11.5:22.25:38.0
wait_for_marker 'LutinRS magnetic CI received first vector'
set_sensor magnetic-field 18.0:-27.5:43.25
wait "$instrument"
instrument=
result=$(tr -d '\r' < "$out")
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_magnetic_field=verified ordered injected magnetic microtesla vectors on an app NDK queue with explicit disable' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
