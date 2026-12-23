#!/usr/bin/env bash
# Only the disposable workflow emulator and freshly generated consumer.
set -euo pipefail
apk=${1:?Pass the independent consumer APK}
api=${2:?Pass the emulator API}
package=${3:-dev.example.consumer}
case "$package" in
    dev.example.consumer|dev.example.consumer.direct) ;;
    *) printf 'Unexpected isolated consumer package: %s\n' "$package" >&2; exit 2 ;;
esac
validator=$(dirname -- "${BASH_SOURCE[0]}")/consumer/check_device_log.py
serial=${LUTINRS_TEST_EMULATOR:-emulator-5554}
case "$serial" in emulator-5554|emulator-5556) ;; *) exit 2 ;; esac
expected_page=${4:-}
adb_cmd() { timeout 25 adb -s "$serial" "$@"; }
test -f "$apk"
[[ $api =~ ^[0-9]+$ ]]
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_cmd shell getprop ro.build.version.sdk | tr -d '\r') == "$api" ]]
adb_cmd install -r "$apk"

verify_cold_start() {
    local start output="" pid attempt rc evidence resolved component
    adb_cmd shell am force-stop "$package"
    if [[ "$package" == dev.example.consumer.direct ]]; then
        # Explicit launch alone does not prove the launcher can find the test app.
        resolved=$(adb_cmd shell cmd package resolve-activity --brief \
            -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -p "$package" | tr -d '\r')
        component=$(tail -n 1 <<< "$resolved")
        if [[ "$component" != "$package/android.app.NativeActivity" ]]; then
            printf 'Unexpected launcher resolution: %s\n' "$resolved" >&2
            return 1
        fi
        printf 'Resolved MAIN/LAUNCHER: %s\n' "$component"
        # Launch the resolved component with the launcher action/category,
        # instead of relying on the shell's implicit Intent routing.
        start=$(adb_cmd shell am start -W -a android.intent.action.MAIN \
            -c android.intent.category.LAUNCHER -n "$component" | tr -d '\r')
    else
        start=$(adb_cmd shell am start -W -n "$package/android.app.NativeActivity" | tr -d '\r')
    fi
    printf '%s\n' "$start"
    grep -q '^Status: ok$' <<< "$start" || return 1
    for ((attempt=0; attempt<20; attempt++)); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ "$pid" =~ ^[0-9]+$ ]]; then
            output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s lutinrs-demo:I AndroidRuntime:E libc:F)
            if (( expected_media )); then
                if evidence=$(python3 "$validator" --pid "$pid" --api "$api" --arch x86_64 --page "$page" <<< "$output"); then
                    printf '%s\n' "$evidence"
                    return 0
                else
                    rc=$?
                    if (( rc != 1 )); then
                        printf '%s\n' "$output" >&2
                        return "$rc"
                    fi
                fi
                sleep 1
                continue
            fi
            if grep -Eq 'Could not submit bridge callback|Runnable callback did not run|Independent consumer media failed' <<< "$output"; then
                printf '%s\n' "$output" >&2
                return 1
            fi
            if awk -v pid="$pid" '
                $3 == pid && index($0, "Android delivered Runnable.run() to Rust") {
                    count++; if ($4 == pid) main++
                }
                END { exit !(count == 1 && main == 1) }
            ' <<< "$output"; then
                printf 'Independent pinned consumer callback verified in process %s.\n' "$pid"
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
    page=$(adb_cmd shell getconf PAGE_SIZE | tr -d '\r')
    [[ $page =~ ^[1-9][0-9]+$ ]]
    if [[ -n "$expected_page" && "$page" != "$expected_page" ]]; then
        printf 'Expected guest page size %s bytes, observed %s.\n' "$expected_page" "$page" >&2
        exit 1
    fi
elif [[ -n "$expected_page" ]]; then
    printf 'An explicit page-size check requires the API 35+ consumer.\n' >&2
    exit 2
fi
verify_cold_start
if (( expected_media )); then
    verify_cold_start
fi
