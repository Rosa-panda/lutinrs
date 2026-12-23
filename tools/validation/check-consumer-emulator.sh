#!/usr/bin/env bash
# Only the disposable workflow emulator and freshly generated consumer.
set -euo pipefail
apk=${1:?Pass the independent consumer APK}
api=${2:?Pass the emulator API}
package=dev.example.consumer
adb_cmd() { timeout 25 adb -s emulator-5554 "$@"; }
test -f "$apk"
[[ $api =~ ^[0-9]+$ ]]
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_cmd shell getprop ro.build.version.sdk | tr -d '\r') == "$api" ]]
adb_cmd install -r "$apk"

verify_cold_start() {
    local start output="" pid attempt
    adb_cmd shell am force-stop "$package"
    start=$(adb_cmd shell am start -W -n "$package/android.app.NativeActivity" | tr -d '\r')
    printf '%s\n' "$start"
    grep -q '^Status: ok$' <<< "$start" || return 1
    for ((attempt=0; attempt<20; attempt++)); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$pid" =~ ^[0-9]+$ ]]; then
            output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s lutinrs-demo:I)
            if grep -Eq 'Could not submit bridge callback|Runnable callback did not run|Independent consumer media failed' <<< "$output"; then
                printf '%s\n' "$output" >&2
                return 1
            fi
            if awk -v pid="$pid" -v media="$expected_media" '
                $3 == pid && index($0, "Android delivered Runnable.run() to Rust") {
                    count++; if ($4 == pid) main++
                }
                $3 == pid && index($0, "Independent consumer verified limited BT.709 RGBA") {
                    decoded++; if ($4 != pid) worker++
                }
                $3 == pid && index($0, "Independent consumer verified hardware RGBA equivalence") {
                    hardware++; if ($4 != pid) hw_worker++
                }
                $3 == pid && index($0, "Independent consumer hardware RGBA is unsupported") {
                    unsupported++; if ($4 != pid) hw_worker++
                }
                END {
                    exit !(count == 1 && main == 1 && decoded == media && worker == media &&
                           hardware + unsupported == media && hw_worker == media)
                }
            ' <<< "$output"; then
                if (( expected_media )); then
                    grep -E 'Independent consumer (verified hardware RGBA equivalence|hardware RGBA is unsupported)' <<< "$output"
                fi
                printf 'Independent pinned consumer callback verified in process %s (media=%s).\n' "$pid" "$expected_media"
                return 0
            fi
        fi
        sleep 1
    done
    printf '%s\n' "${output:-No consumer process}" >&2
    return 1
}
expected_media=0
if (( api >= 35 )); then
    expected_media=1
fi
verify_cold_start
if (( expected_media )); then
    verify_cold_start
fi
