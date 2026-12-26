#!/usr/bin/env bash
# Only a disposable CI API 35 emulator; this suite interacts with DocumentsUI.
set -euo pipefail
apk=${1:?Supply the disposable system picker fixture APK}
readonly client=dev.lutinrs.runnable
readonly provider=dev.lutinrs.document.picker
readonly component="$client/$client.VoipEndpointsInstrumentation"
adb_ci() { timeout 95 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
adb_ci install "$apk"
trap 'adb_ci shell am force-stop "$client" >/dev/null || true; adb_ci uninstall "$provider" >/dev/null || true' EXIT

get_uid() {
    adb_ci shell pm list packages -U "$1" | tr -d '\r' |
        awk -v package="package:$1" '$1 == package && $2 ~ /^uid:[0-9]+$/ { sub(/^uid:/, "", $2); print $2 }'
}
puid=$(get_uid "$provider")
cuid=$(get_uid "$client")
[[ $puid =~ ^[0-9]+$ && $cuid =~ ^[0-9]+$ && $puid != "$cuid" ]]

phase() { adb_ci shell am instrument -w -r -e documentGrantPhase "$1" "$component" | tr -d '\r'; }
pid_from() { sed -n 's/^INSTRUMENTATION_RESULT: lutinrs_document_pid=\([0-9][0-9]*\)$/\1/p'; }
checked() {
    local result marker=$2
    result=$(phase "$1") || { printf '%s\n' "$result" >&2; return 1; }
    printf '%s\n' "$result" >&2
    [[ $(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result") == 1 ]] || return 1
    [[ $(grep -Fxc "INSTRUMENTATION_RESULT: $marker" <<< "$result") == 1 ]] || return 1
    pid_from <<< "$result"
}
adb_ci shell am force-stop "$client"
before=$(checked systemPicker 'lutinrs_system_tree_picker=verified actual DocumentsUI cancel and exact selected subtree read without persistence')
[[ $before =~ ^[1-9][0-9]*$ ]]
adb_ci shell am force-stop "$client"
after=$(checked systemPickerReleased 'lutinrs_system_tree_picker_released=verified no picker fixture access in the fresh process')
[[ $after =~ ^[1-9][0-9]*$ && $after != "$before" ]]
