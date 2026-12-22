#!/usr/bin/env bash
# Only the disposable workflow emulator and freshly generated consumer.
set -euo pipefail
apk=${1:?Pass the independent consumer APK}
package=dev.example.consumer
adb_cmd() { timeout 25 adb -s emulator-5554 "$@"; }
test -f "$apk"
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
adb_cmd install -r "$apk"
adb_cmd shell am force-stop "$package"
start=$(adb_cmd shell am start -W -n "$package/android.app.NativeActivity" | tr -d '\r')
printf '%s\n' "$start"
grep -q '^Status: ok$' <<< "$start"
for ((attempt=0; attempt<20; attempt++)); do
    pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
    if [[ "$pid" =~ ^[0-9]+$ ]]; then
        output=$(adb_cmd logcat -d -v threadtime --pid="$pid" -s lutinrs-demo:I)
        if awk -v pid="$pid" '
            $3 == pid && index($0, "Android delivered Runnable.run() to Rust") {
                count++; if ($4 == pid) main++
            }
            $3 == pid && index($0, "Could not submit bridge callback") { failure++ }
            END { exit !(count == 1 && main == 1 && failure == 0) }
        ' <<< "$output"; then
            printf 'Independent pinned consumer callback verified in process %s.\n' "$pid"
            exit 0
        fi
    fi
    sleep 1
done
printf '%s\n' "${output:-No consumer process}" >&2
exit 1
