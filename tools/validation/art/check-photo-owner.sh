#!/usr/bin/env bash
# Disposable API 35 emulator only. Installs no user data and grants no media permission.
set -euo pipefail
apk=${1:?Pass the fixed synthetic photo-owner APK}
readonly owner=dev.lutinrs.photo.fixture
readonly receiver=dev.lutinrs.runnable
adb_ci() { timeout 45 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
adb_ci install "$apk"
trap 'adb_ci uninstall "$owner" >/dev/null || true' EXIT
uid_of() {
    adb_ci shell pm list packages -U "$1" | tr -d '\r' |
        awk -v p="package:$1" '$1 == p && $2 ~ /^uid:[0-9]+$/ {sub(/^uid:/, "", $2); print $2}'
}
owner_uid=$(uid_of "$owner")
receiver_uid=$(uid_of "$receiver")
[[ $owner_uid =~ ^[1-9][0-9]*$ && $receiver_uid =~ ^[1-9][0-9]*$ && $owner_uid != "$receiver_uid" ]]
adb_ci shell am force-stop "$receiver"
if ! result=$(adb_ci shell am instrument -w -r -e documentGrantPhase photoOwnerBaseline \
    "$receiver/$receiver.VoipEndpointsInstrumentation" | tr -d '\r'); then
    printf '%s\n' "$result"
    exit 1
fi
printf '%s\n' "$result"
if [[ $(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result") != 1 ]]; then
    adb_ci logcat -d -t 100 -s LutinRSPhotoOwner:E AndroidRuntime:E || true
    exit 1
fi
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_photo_owner_baseline=verified two published synthetic rows are hidden from the ungranted receiver and cleaned by the owner' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_primary_media_store_revision=verified Rust epoch and generation match the SDK and publication advances the catalogue without granting access' <<< "$result") == 1 ]]
