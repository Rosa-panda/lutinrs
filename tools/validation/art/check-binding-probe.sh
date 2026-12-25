#!/usr/bin/env bash
# Installs only the isolated, disposable CI fixture on its own emulator.
set -euo pipefail
apk=${1:?Pass the sandbox binding probe APK}
readonly component=dev.lutinrs.bindingprobe/dev.lutinrs.runnable.TelecomBindingProbe
readonly marker='INSTRUMENTATION_RESULT: lutinrs_binding=verified own protected Telecom service resolution on ART'
on_probe_failure() {
    local status=$?
    if [[ "$status" != 0 ]]; then
        # Restrict diagnostics to this disposable app and its tests.
        timeout 8 adb -s emulator-5554 logcat -d -t 100 -s 'lutinrs-bp:I' '*:S' || true
        timeout 8 adb -s emulator-5554 logcat -b crash -d -t 220 |
            awk '/(Cmdline:|Process:) dev[.]lutinrs[.]bindingprobe([, ]|$)/ { show=1 }
                 show { print; if (++lines >= 100) exit }' || true
    fi
    return "$status"
}
trap on_probe_failure EXIT
timeout 30 adb -s emulator-5554 install -r "$apk"
result=$(timeout 30 adb -s emulator-5554 shell am instrument -w -r "$component" | tr -d '\r')
printf '%s\n' "$result"
test "$(grep -Fxc "$marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_service=verified exact own non-exported service preflight without binding' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_account=verified absent prepared own Telecom account on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_voip_call_id_contract=verified public CallControl ParcelUuid and UUID getter signatures without creating a call' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_bind=verified same-app bind delivery and one-shot unbind on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_generated_private_bind=verified Rust-generated ServiceConnection binder delivery and release on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_null_private_bind=verified accepted private bind with terminal onNullBinding and release on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_binder_lease=verified exact connected Binder and absence after unbind on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_ndk_binder=verified same-process Java Binder NDK round trip and scoped release on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_rust_service_bind=verified Rust-generated Service returned its app-local NDK Binder on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_rust_service_scalar=verified NDK Parcel scalar reply, typed rejection, and wrong-class refusal on ART' <<< "$result")" = 1
readonly sealed_verified='INSTRUMENTATION_RESULT: lutinrs_rust_service_sealed=verified bounded sealed FD request and reply surviving unbind on ART'
readonly sealed_unavailable='INSTRUMENTATION_RESULT: lutinrs_rust_service_sealed_unavailable=strict memfd unavailable; ordinary Rust Binder and unbind verified independently'
verified_count=$(grep -Fxc "$sealed_verified" <<< "$result" || true)
unavailable_count=$(grep -Fxc "$sealed_unavailable" <<< "$result" || true)
if [[ "${LUTINRS_ALLOW_UNAVAILABLE_BINDER_SEAL:-0}" == 1 ]]; then
    test "$((verified_count + unavailable_count))" = 1
else
    test "$verified_count" = 1
    test "$unavailable_count" = 0
fi
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_rust_service_unbind=verified Android main-thread Rust Service onUnbind exactly once on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_trim=verified own Application synthetic trim callback and exact removal on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_config_payload=verified exact synthetic Application configuration payload on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_battery_snapshot=verified read-only sticky battery snapshot against the Android SDK without a receiver' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_background_policy=verified own background restrictions and standby bucket via public SDK without policy changes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_boot_preference_namespaces=verified separate same-name app preference values before fixture cleanup on an unlocked emulator' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_device_protected_context=verified exact app device-protected Context and unchanged source without data migration' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_direct_boot_state=verified app Direct Boot storage scope, absent service and exception identity' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_thread_label=verified only a disposable worker receives a scoped native label and its original label is restored' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_thread_scheduling=verified native calling-thread priority matches Android without changing scheduler policy' <<< "$result")" = 1
test "$(grep -Ec '^INSTRUMENTATION_RESULT: lutinrs_native_runqueue=(verified bounded own-thread runqueue counters and monotonic delta|kernel returned an ambiguous all-zero own-thread schedstat row|own-thread schedstat is not exposed by this emulator)$' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_heap=verified native allocator size allocated and free counters against Android Debug' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_process_resident_estimate=verified bounded own-process statm estimate scaled by the current native page size' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_process_application_identity=verified exact Application identity, no Activity fallback, and original throwable on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_weak_application_reference=verified real weak JNI promotion and independent local ownership after weak release' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_job_reason=verified one pending app job against the Android SDK in its exact namespace' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_haptic_effect_support=verified bounded native haptic effect support against Android without starting vibration' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_haptic_primitive_durations=verified ordered primitive duration estimates and unsupported sentinels without vibration' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_motion_sensor_preflight=verified native motion sensor preflight against SDK without creating a sensor queue' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_borrowed_window_insets=verified exact app-view WindowInsets and gesture geometries without changing listener return' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_borrowed_window_animation=verified SDK animation progress, custom overshoot, unspecified duration and exception identity on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_audio_output_inventory=verified Android-delivered output categories and retired listener suppression on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_audio_output_snapshot=verified connected output snapshot without listener on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_audio_output_hints=verified typed output hints match Android framework on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_fd_batch=verified ordered native FD batch and Looper readiness on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_fd_cancel=verified eventfd cancellation preserves a queued descriptor batch on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_fence_cancel=verified eventfd cancellation leaves a real GPU sync file usable on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_stage_cancel=verified cancelled pipe wait preserves private staged bytes and publication on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_wall_clock_timer=verified an app-owned wall-clock deadline delivers one native readiness event without changing the clock' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_phase_timer=verified coalesced absolute timer ticks stay on their native phase on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_phase_timer_cancel=verified cancelling a timer wait preserves pending ticks and native phase on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_pipe_occupancy=verified private pipe capacity and queued bytes without consuming data on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_pipe_capacity_request=verified bounded private pipe capacity request preserves queued bytes on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_published_sparse_file=verified app-private sparse extent and stable old inode and reader cursor on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_staged_clear=verified native range clearing preserves stage size cursor and old publication on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_image_source_header=verified native PNG and JPEG source headers without decoding pixels on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_image_source_reuse=verified native header-to-cropped pixel decode through one owned Android decoder' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_codec_config_length=verified bounded codec configuration sizes without copying native payload on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_sparse_stage_copy=verified sparse staged copy preserves disjoint extents, holes and explicit publication on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_avc_track_duration=verified exact 64-bit AVC track duration without selecting or advancing on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_dialer_role=verified read-only dialer role state for the calling app without requesting a role on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_device_telecom_features=verified static Telecom and calling feature declarations without SIM or call access on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_avc_track_color=verified native AVC color metadata selects only its explicit limited BT709 SDR matrix on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_decoded_codec_sdr=verified decoded AVC SDR color drives byte-identical caller RGBA and hardware buffer on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_yuv_full_range=verified explicit full-range BT601 and BT709 synthetic odd-crop conversion and untouched padding' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_p010_full_range=verified explicit full-range P010 odd-crop conversion into exact packed RGBA10 words' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_codec_regular_fixture=verified codec probes on regular files independently of strict memfd' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_notification_channel=verified absent and existing own notification channel policy without posting on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_notification_group=verified own notification channel group state without posting or requesting permission on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_elapsed_clock_offset=verified chronological native clock-offset bounds without forcing suspend on Android' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1
