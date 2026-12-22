#!/usr/bin/env bash
# This test acts only on the disposable emulator launched by its workflow.
set -euo pipefail
apk=${1:?Pass the Runnable demo APK}
serial=emulator-5554
package=dev.lutinrs.runnable
launch="$package/android.app.NativeActivity"
marker='Android delivered Runnable.run() to Rust'
test -f "$apk"
adb_cmd() { timeout 25 adb -s "$serial" "$@"; }

booted=0
for (( attempt=0; attempt<90; attempt++ )); do
    completed=$(timeout 3 adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null || true)
    if [[ ${completed//$'\r'/} == 1 ]]; then booted=1; break; fi
    sleep 2
done
if [[ $booted == 0 ]]; then echo 'Emulator did not finish booting.' >&2; exit 1; fi
# A physical Android phone is never selected, even if connected.
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
adb_cmd shell input keyevent 82
adb_cmd install -r "$apk"

check_callback() {
    local previous_pid=$1 pid='' output='' start=''
    adb_cmd shell am force-stop "$package"
    start=$(adb_cmd shell am start -W -n "$launch" \
        --ei lutinrs-smoke-count -17 --es lutinrs-smoke-text callback-fixture | tr -d '\r')
    printf '%s\n' "$start" >&2
    grep -q '^Status: ok$' <<< "$start"
    for (( attempt=0; attempt<20; attempt++ )); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ $pid =~ ^[0-9]+$ && $pid != "$previous_pid" ]]; then
            output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
            if awk -v pid="$pid" -v marker="$marker" '
                index($0, marker) && $3 == pid { count++; if ($4 == pid) main++ }
                $3 == pid && index($0, "LutinRS verified Intent extras") { extras++ }
                $3 == pid && index($0, "LutinRS verified app storage directories") { storage++ }
                $3 == pid && index($0, "LutinRS verified app context metadata") { context++ }
                END { exit !(count == 1 && main == 1 && extras == 1 && storage == 1 && context == 1) }
            ' <<< "$output"; then
                # Wait briefly for a duplicate callback from the same launch.
                sleep 1
                output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
                if awk -v pid="$pid" -v marker="$marker" '
                    index($0, marker) && $3 == pid { count++; if ($4 == pid) main++ }
                    $3 == pid && index($0, "LutinRS verified Intent extras") { extras++ }
                $3 == pid && index($0, "LutinRS verified app storage directories") { storage++ }
                    $3 == pid && index($0, "LutinRS verified app context metadata") { context++ }
                    END { exit !(count == 1 && main == 1 && extras == 1 && storage == 1 && context == 1) }
                ' <<< "$output"; then
                    printf '%s\n' "$output" >&2
                    printf '%s\n' "$pid"
                    return 0
                fi
                break
            fi
        fi
        sleep 1
    done
    printf 'Context, storage, Intent read or unique Rust main-thread callback missing (pid=%s).\n%s\n' "$pid" "$output" >&2
    adb_cmd logcat -d -t 40 -s 'AndroidRuntime:E' 'lutinrs-demo:E' '*:S' >&2 || true
    return 1
}

first=$(check_callback '')
second=$(check_callback "$first")
printf 'App context, storage, Intent read and Rust main-thread callback verified after both cold launches (%s, %s).\n' "$first" "$second"
