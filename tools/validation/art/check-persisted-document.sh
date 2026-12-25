#!/usr/bin/env bash
# Fixed packages and an isolated CI emulator only; no user devices or data.
set -euo pipefail
apk=${1:?Pass the disposable provider APK}
readonly client=dev.lutinrs.runnable
readonly provider=dev.lutinrs.document.fixture
readonly component="$client/$client.VoipEndpointsInstrumentation"
adb_ci() { timeout 35 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
adb_ci install "$apk"
trap 'adb_ci uninstall "$provider" >/dev/null || true' EXIT

get_uid() {
    adb_ci shell pm list packages -U "$1" | tr -d '\r' |
        awk -v package="package:$1" '$1 == package && $2 ~ /^uid:[0-9]+$/ { sub(/^uid:/, "", $2); print $2 }'
}
provider_uid=$(get_uid "$provider")
client_uid=$(get_uid "$client")
[[ $client_uid =~ ^[0-9]+$ && $provider_uid =~ ^[0-9]+$ && $client_uid != "$provider_uid" ]]
printf 'Disposable provider and client use distinct Android UIDs.\n'

run_phase() { adb_ci shell am instrument -w -r -e documentGrantPhase "$1" "$component" | tr -d '\r'; }
instrumentation_pid() { sed -n 's/^INSTRUMENTATION_RESULT: lutinrs_document_pid=\([0-9][0-9]*\)$/\1/p'; }
tree=$(run_phase treeList)
printf '%s\n' "$tree"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$tree")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_tree_real_grant=verified delivered read-only cross-UID tree grant permits exact children but not a sibling root' <<< "$tree")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_tree_file_slice=verified a listed file keeps tree identity and returns only the bounded positioned byte window' <<< "$tree")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_tree_file_open_cancel=verified a real granted file opens once or preserves Android pre-open cancellation without reading' <<< "$tree")" = 1
tree_pid=$(instrumentation_pid <<< "$tree")
[[ $tree_pid =~ ^[1-9][0-9]*$ ]]
adb_ci shell am force-stop "$client"
tree_released=$(run_phase treeReleased)
printf '%s\n' "$tree_released"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$tree_released")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_tree_released=verified no tree grant remains after stopping the disposable receiver' <<< "$tree_released")" = 1
tree_released_pid=$(instrumentation_pid <<< "$tree_released")
[[ $tree_released_pid =~ ^[1-9][0-9]*$ && $tree_pid != "$tree_released_pid" ]]

image=$(run_phase imageMetadata)
printf '%s\n' "$image"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_result=verified a real cross-UID image SEND result with read-only grant and no payload access' <<< "$image")" = 1
adb_ci shell am force-stop "$client"
test -z "$(adb_ci shell pidof -s "$client" | tr -d '\r' || true)"
image_released=$(run_phase imageReleased)
printf '%s\n' "$image_released"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_released")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_result_released=verified temporary image URI access is absent after stopping the disposable receiver' <<< "$image_released")" = 1

image_without_grant=$(run_phase imageWithoutGrant)
printf '%s\n' "$image_without_grant"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_without_grant")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_grant_denied=verified delivered image metadata grants no read access and denied open leaves no staged file' <<< "$image_without_grant")" = 1

image_import=$(run_phase imageImport)
printf '%s\n' "$image_import"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_import")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_stage=verified worker-only temporary shared image staging with byte limit and explicit publication' <<< "$image_import")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_conflict=verified destination created after image staging keeps its original inode and bytes' <<< "$image_import")" = 1

image_header=$(run_phase imageHeader)
printf '%s\n' "$image_header"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_header")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_header=verified native PNG dimensions and pixel bound on an unpublished cross-UID image stage' <<< "$image_header")" = 1

image_pipe=$(run_phase imagePipe)
printf '%s\n' "$image_pipe"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_pipe")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_pipe=verified reliable temporary shared image pipe under worker readiness and byte budgets' <<< "$image_pipe")" = 1

image_idle_pipe=$(run_phase imageIdlePipe)
printf '%s\n' "$image_idle_pipe"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_idle_pipe")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_pipe_timeout=verified zero-budget idle image pipe returns without publishing or retaining a private stage' <<< "$image_idle_pipe")" = 1

image_cancel_pipe=$(run_phase imageCancelPipe)
printf '%s\n' "$image_cancel_pipe"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_cancel_pipe")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_pipe_cancelled=verified image FIFO cancellation after resolver open leaves no stage or published file' <<< "$image_cancel_pipe")" = 1

image_error_pipe=$(run_phase imageErrorPipe)
printf '%s\n' "$image_error_pipe"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$image_error_pipe")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_worker_provider_error=verified provider pipe error after partial bytes leaves no stage or publication' <<< "$image_error_pipe")" = 1

take=$(run_phase take)
printf '%s\n' "$take"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$take")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_actual_take=one delivered cross-app READ grant persisted' <<< "$take")" = 1
first_pid=$(sed -n 's/^INSTRUMENTATION_RESULT: lutinrs_document_pid=\([0-9][0-9]*\)$/\1/p' <<< "$take")
[[ $first_pid =~ ^[0-9]+$ ]]

adb_ci shell am force-stop "$client"
test -z "$(adb_ci shell pidof -s "$client" | tr -d '\r' || true)"
recover=$(run_phase recover)
printf '%s\n' "$recover"
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$recover")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_actual_recover=persisted READ reopened synthetic bytes in new process, released, and denied' <<< "$recover")" = 1
second_pid=$(sed -n 's/^INSTRUMENTATION_RESULT: lutinrs_document_pid=\([0-9][0-9]*\)$/\1/p' <<< "$recover")
[[ $second_pid =~ ^[0-9]+$ && $first_pid != "$second_pid" ]]
echo 'Android persisted the disposable cross-UID grant across a cold process restart.'
