#!/usr/bin/env bash
# Only the known disposable API 35 AVD and its fixed test APK.
set -euo pipefail
readonly package=dev.lutinrs.runnable
readonly permission=android.permission.POST_NOTIFICATIONS
readonly component=$package/dev.lutinrs.runnable.VoipEndpointsInstrumentation
adb_ci() { timeout 45 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
adb_ci shell pm revoke "$package" "$permission"
trap 'adb_ci shell pm revoke "$package" "$permission" >/dev/null' EXIT
denied=$(adb_ci shell am instrument -w -r -e notificationLedgerFixture denied "$component" | tr -d '\r')
printf '%s\n' "$denied"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_notification_denied=verified rejected synthetic post without an own ledger entry' <<< "$denied")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$denied")" = 1
adb_ci shell pm grant "$package" "$permission"
granted=$(adb_ci shell am instrument -w -r -e notificationLedgerFixture granted "$component" | tr -d '\r')
printf '%s\n' "$granted"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_notification_ledger=verified one own synthetic notification posted replaced and cancelled' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_notification_expanded_text=verified exact expanded and collapsed text on own updates with unchanged plain defaults' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_notification_update_alert=verified opted notification replacement flag and unchanged default on the own ledger' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_notification_activity_tap=verified own immutable Activity tap tokens distinguish request codes and retain replacement identity without dispatch' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_permission_full_code=verified Android delivered the full permission request code for an already granted app permission' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_permission_generated_activity=verified framework permission callback dispatched directly to Rust through a generated Activity' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_permission_reentrant_empty=verified a synchronous empty overlapping permission result and later completion of the original request' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_notification_warm_rust=verified a synthetic own token reached the same warm Activity and updated its Intent from Rust' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_intent_retain_caller=verified retained own callback caller and unchanged Activity state on out-of-callback refusal' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_permission_correlate=verified the Rust correlator distinguished the two actual permission request codes and their different outcomes' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_permission_submit_pending=verified validated permission specs submitted exact live Android request codes' <<< "$granted")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$granted")" = 1
