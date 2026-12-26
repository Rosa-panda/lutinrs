#!/usr/bin/env bash
# Only the fixed app installed in the CI emulator. No physical phone or audio.
set -euo pipefail
readonly component=dev.lutinrs.runnable/dev.lutinrs.runnable.VoipEndpointsInstrumentation
adb_ci() { timeout 35 adb -s emulator-5554 "$@"; }
[[ $(adb_ci shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
[[ $(adb_ci shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]
result=$(adb_ci shell am instrument -w -r -e liveAudioFocusFixture true -e disposableClipboardFixture true "$component" | tr -d '\r')
printf '%s\n' "$result"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_permission_abi=verified synthetic permission field order, raw values and exception identity at the second JNI call' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_live_audio_focus=verified Android loss and regain on the intended native listener Handler without playback' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_focus_only_request=verified Rust app focus-only prepare request and abandon on the foreground emulator Activity' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_display_modes=verified app display mode order, geometry and refresh against Android SDK' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_gallery_album=verified default Pictures and a single Unicode child album through MediaStore' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_gallery_receipt_share=verified the same published URI and read-only MIME payload on two intercepted chooser offers' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_gallery_file_range=verified bounded app file range publication without changing source cursor' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_gallery_rollback=verified one-row rollback and original errors for open write and commit failures' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_gallery_publication=verified new owned MediaStore image byte identity and cleared pending status' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_preference_utf16_buffer=verified exact bounded UTF-16 preference reads and original wrong-type exception' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_worker_preference_listener=verified worker commit main delivery and rejection of a callback queued before close' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_tree_selection=verified fixed system tree-picker request and bounded synthetic root/grant classification' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_preference_listener=verified exact private file UTF-16 keys clear signal and explicit unregister' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_view_haptic_feedback=verified semantic haptic arguments and Android detached-View refusal without vibrating' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_window_bounds=verified current and maximum app window bounds independently against the Android SDK' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_own_stable_window_layout=verified stable system-bar and cutout insets from the current bounds snapshot against Android SDK' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_keep_screen_window=verified only the own window screen-retention bit changed and was restored' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_float_array=verified exact nonempty float values, signed zero, short refusal and empty array on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_long_region=verified direct signed 64-bit array region reads and writes with untouched neighbors on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_int_region=verified direct signed 32-bit array region reads and writes with untouched neighbors on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_short_region=verified direct signed 16-bit array region reads and writes with untouched neighbors on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_float_double_regions=verified bounded float and double array regions preserve signed zero and exact payload bits on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_char_region=verified bounded Java char array regions preserve surrogate and zero code units on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_boolean_region=verified bounded Java boolean array regions reject noncanonical JNI bytes before writing on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_jni_local_int_array=verified one validated local int array supports repeated bounded reads and writes on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_share=verified bounded typed single image SEND metadata without dispatch or provider access' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_shares=verified bounded typed image SEND_MULTIPLE preserves sender order and rejects invalid lists' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_clip=verified opt-in incoming ClipData URI order and strict explicit stream precedence' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_image_parcel=verified typed single and ordered multi image metadata from Android-parceled Intents' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_intent_bounded_caption=verified explicit String extras respect exact UTF-16 budget without coercing other types' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_clipboard_image_offer=verified foreground synthetic clip MIME and copy time through metadata only on API 35' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_clipboard_image_paste=verified explicit image paste returns the same-clip synthetic URI without provider opens' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_clipboard_plain_budget=verified exact UTF-16 paste budget and empty or URI-only behavior without a provider open' <<< "$result")" = 1
test "$(grep -Fxc "INSTRUMENTATION_RESULT: lutinrs_clipboard_styled_budget=verified plain clipboard budget on Android's styled CharSequence as well as String" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_share_provider=verified own path-only and no-grant manifest metadata without opening a provider' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_share_path=verified one exact decoded Android grant path and rejected its neighbor without provider opens' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_private_attachment_chooser=verified same URI and only read flags on Android chooser and payload without dispatch' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_focus_pcm_gate=verified focus-owned AAudio gate stays pending before start and is retired on abandon' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_live_audio_focus_permanent=verified native permanent loss and no regain in a bounded check after replacement release' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_output_performance=verified native none preference and negotiated none for an unstarted output' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_output_sample_rate=verified platform-chosen positive rate and exact reopen before playback' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_output_spatialization=verified unstarted stream-specific never policy and untouched default' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_output_content_type=verified unstarted media speech readback and refusal to change voice preset to music' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_output_usage=verified unstarted AAudio reports media voice communication then media on separate app streams' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_reported_content=verified native explicit movie implicit voice speech and explicit music without starting playback' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_output_generation=verified old unstarted PCM input and notices retire without affecting a fresh AAudio stream' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

# Start the independent Back instrumentation after the audio Activity/task
# has been retired. The package and emulator are the disposable CI fixture.
adb_ci shell am force-stop dev.lutinrs.runnable
back=$(adb_ci shell am instrument -w -r -e backFixture true "$component" | tr -d '\r')
printf '%s\n' "$back"
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_predictive_app_back=verified cached predictive Back reads across callback frames and actual registered Back commit' <<< "$back")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_committed_app_back=verified default Back after explicit unregister and Drop preserving the original Java throwable' <<< "$back")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_back_cached_class=verified one Back DEX binding across two Activities and a dormant registration' <<< "$back")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_back_weak_window=verified dormant Back registration refuses activation after Activity destruction' <<< "$back")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_activity_window_reader=verified frame-local Activity window reader reuses bindings before and after destruction' <<< "$back")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_activity_window_snapshot=verified exact Activity window state before and after destruction without mode changes' <<< "$back")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$back")" = 1

test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_clipboard_sensitive_hint=verified opt-in sensitive clipboard metadata without changing the text or ordinary copy defaults' <<< "$result")" = 1
