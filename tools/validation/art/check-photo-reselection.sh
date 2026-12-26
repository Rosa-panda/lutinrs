#!/usr/bin/env bash
# Run last in a disposable CI API 35 emulator. No broad grants, no data migration.
set -euo pipefail
owner_apk=${1:?Pass the separate photo owner APK}
receiver_apk=${2:?Pass the isolated media-permission smoke APK}
readonly owner=dev.lutinrs.photo.fixture
readonly receiver=dev.lutinrs.runnable
adb_ci() { timeout 95 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
trap 'adb_ci uninstall "$receiver" >/dev/null || true; adb_ci uninstall "$owner" >/dev/null || true' EXIT
# Drop the original signed test profile and any grants before installing the separate receiver.
adb_ci uninstall "$receiver"
adb_ci install "$receiver_apk"
adb_ci install "$owner_apk"
uid_of() {
    adb_ci shell pm list packages -U "$1" | tr -d '\r' |
        awk -v p="package:$1" '$1 == p && $2 ~ /^uid:[0-9]+$/ {sub(/^uid:/, "", $2); print $2}'
}
owner_uid=$(uid_of "$owner")
receiver_uid=$(uid_of "$receiver")
[[ $owner_uid =~ ^[1-9][0-9]*$ && $receiver_uid =~ ^[1-9][0-9]*$ && $owner_uid != "$receiver_uid" ]]
if ! result=$(adb_ci shell am instrument -w -r -e documentGrantPhase photoReselection \
    "$receiver/$receiver.VoipEndpointsInstrumentation" | tr -d '\r'); then
    printf '%s\n' "$result"
    exit 1
fi
printf '%s\n' "$result"
[[ $(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_photo_reselection=verified two Rust callbacks and the ordinary partial readable set expands from A to A plus B' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_permissions=verified image and video stay denied while selected access changes from denied to granted' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visible_visual_media_pages=verified fresh Rust one-row ID pages match the ordinary visible set before and after selection' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_listed_visual_media_read=verified exact SDK bytes from listed partial-access rows with budget and destination bounds' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_listed_visual_media_thumbnail=verified SDK dimensions and opaque RGBA pixels from partial-access thumbnails without a Rust pixel copy' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_thumbnail_cancellation=verified original Android pre-cancel exception, no pixel callback, and a successful signal cannot be reused' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_changes=verified Rust generation pages respect partial selection, equal-generation windows are empty, and mismatched continuations are rejected' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_indexed_size=verified Rust indexed size and dimensions match SDK item metadata without opening the media' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_visibility_not_modification=verified later delta reports modified A only while fresh visibility includes unchanged newly selected B' <<< "$result") == 1 ]]
[[ $(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_open_cancellation=verified media pre-open cancellation preserves Android exception and does not enter the byte callback' <<< "$result") == 1 ]]
