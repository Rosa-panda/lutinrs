#!/usr/bin/env bash
# Runs only against the already-installed, disposable local CI APK.
set -euo pipefail
readonly component=dev.lutinrs.runnable/dev.lutinrs.runnable.VoipEndpointsInstrumentation
readonly camera_ae_marker='INSTRUMENTATION_RESULT: lutinrs_camera_ae_rates=verified advertised native auto-exposure FPS ranges survived copy without capture'
readonly camera_output_capacity_marker='INSTRUMENTATION_RESULT: lutinrs_camera_output_capacity=verified native output stream count limits survived copy without capture'
readonly camera_pipeline_marker='INSTRUMENTATION_RESULT: lutinrs_camera_pipeline=verified native request pipeline limits survived copy without capture'
readonly camera_timing_marker='INSTRUMENTATION_RESULT: lutinrs_camera_timing=verified native camera output timing by format and size on copied metadata'
readonly camera_placement_marker='INSTRUMENTATION_RESULT: lutinrs_camera_placement=verified lens facing sensor orientation and hardware level on copied native metadata'
readonly camera_timestamp_domain_marker='INSTRUMENTATION_RESULT: lutinrs_camera_timestamp_domain=verified native sensor timestamp source survived metadata copy'
readonly camera_marker='INSTRUMENTATION_RESULT: lutinrs_camera_metadata=verified native virtual camera static metadata copy and stream tuples without capture'
readonly network_dex_marker='INSTRUMENTATION_RESULT: lutinrs_network_dex=verified Rust-generated NetworkCallback construction and dispatch on ART'
readonly network_marker='INSTRUMENTATION_RESULT: lutinrs_network_callback=verified default-network ABI and permission refusal on ART'
readonly service_marker='INSTRUMENTATION_RESULT: lutinrs_voip_inert_service=verified inert Telecom binding class on ART'
readonly admission_marker='INSTRUMENTATION_RESULT: lutinrs_voip_admission_abi=verified app-call admission descriptor on ART'
readonly answer_marker='INSTRUMENTATION_RESULT: lutinrs_voip_answer_abi=verified audio-only VoIP answer descriptor on ART'
readonly failure_marker='INSTRUMENTATION_RESULT: lutinrs_voip_failure=verified native CallException codes on ART'
readonly disconnect_marker='INSTRUMENTATION_RESULT: lutinrs_voip_disconnect_abi=verified local VoIP disconnect descriptor on ART'
readonly route_marker='INSTRUMENTATION_RESULT: lutinrs_voip_route_abi=verified CallEndpoint request descriptor on ART'
readonly current_endpoint_marker='INSTRUMENTATION_RESULT: lutinrs_voip_current_endpoint=matched opaque endpoint identity across wrappers and rejected ambiguous choices'
readonly catalog_marker='INSTRUMENTATION_RESULT: lutinrs_voip_catalog=verified fresh app VoIP route choices on ART'
readonly control_marker='INSTRUMENTATION_RESULT: lutinrs_voip_control_abi=verified CallControl descriptors on ART'
readonly marker='INSTRUMENTATION_RESULT: lutinrs_voip=verified exact native VoIP endpoint choices on ART'
result=$(timeout 30 adb -s emulator-5554 shell am instrument -w -r "$component" | tr -d '\r')
printf '%s\n' "$result"
test "$(grep -Fxc "$marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_visual_media_permission_abi=verified synthetic permission field order, raw values and exception identity at the second JNI call' <<< "$result")" = 1
test "$(grep -Fxc "$control_marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_communication_route_abi=verified public AudioManager route observation signatures without audio' <<< "$result")" = 1
test "$(grep -Fxc "$catalog_marker" <<< "$result")" = 1
test "$(grep -Fxc "$current_endpoint_marker" <<< "$result")" = 1
test "$(grep -Fxc "$route_marker" <<< "$result")" = 1
test "$(grep -Fxc "$disconnect_marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_voip_disconnect_reason=verified actual Android DisconnectCause and once-only synthetic acknowledgement' <<< "$result")" = 1
test "$(grep -Fxc "$failure_marker" <<< "$result")" = 1
test "$(grep -Fxc "$answer_marker" <<< "$result")" = 1
test "$(grep -Fxc "$admission_marker" <<< "$result")" = 1
test "$(grep -Fxc "$camera_timing_marker" <<< "$result")" = 1
test "$(grep -Fxc "$camera_pipeline_marker" <<< "$result")" = 1
test "$(grep -Fxc "$camera_output_capacity_marker" <<< "$result")" = 1
test "$(grep -Fxc "$camera_ae_marker" <<< "$result")" = 1
test "$(grep -Fxc "$camera_placement_marker" <<< "$result")" = 1
test "$(grep -Fxc "$camera_timestamp_domain_marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_manual_preflight=verified native manual capability and exact stream preflight without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_zoom=verified native camera zoom and crop preflight on copied metadata without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_ae_compensation=verified native AE compensation range and rational step against Camera2 without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_auto_locks=verified native AE and AWB lock availability and exact request bytes without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_focus_limits=verified native lens focus limits and calibration against Camera2 without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_raw_static_levels=verified native static RAW sensor metadata against Camera2 without opening a camera' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_lens_pose=verified lens extrinsics and independent tag absence against Camera2 without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_pose_math=verified normalized camera rotation and exact-origin round trip with synthetic lens pose' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_test_patterns=verified native sensor test pattern catalog agrees with Camera2 without enabling a pattern' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_solid_words=verified unsigned RAW10 solid-color words in Android channel order without a camera request' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_worker_sleep=verified absolute worker sleep expires on both elapsed clocks without timerfds' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_cadence=verified constant-time absolute cadence preserves phase after a synthetic long delay' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_static_bayer_range=verified Bayer static black code lookup with odd RAW subcrop parity and invalid white refusal' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_stabilization=verified separate native video and optical stabilization modes against Camera2 without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_slice=verified declared subsection and bounded unknown whole regular file, with provider close on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_subslice=verified nested bounded reads of an app-selected provider window without exposing neighboring bytes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_read_ahead=verified native read-ahead hint remains within the selected provider document window' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_scatter=verified native document scatter read preserves subsection and unused caller bytes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_mime=verified exact provider MIME, null and invalid replies without query or content open on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_metadata=verified one metadata query, provider Unicode and size, bounded names and cursor cleanup on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_metadata_budget=verified over-budget document name omitted without discarding size or opening content' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_metadata_scratch=verified JNI string scratch boundary and strict UTF-16 decoding' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_slice_cancel=verified one-shot selected window open, pre-cancel and pending cancellation without publication on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_metering=verified native camera metering limits against Camera2 and packed caller-owned request words without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_manual_limits=verified native manual sensor limits survived metadata copy without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_sensor_arrays=verified native sensor array bounds survived metadata copy without capture' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_sensor_origin=verified synthetic pinhole pixel centers with virtual sensor bounds without capture' <<< "$result")" = 1
test "$(grep -Fxc "$camera_marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_availability=verified selected virtual camera readiness after native unsubscribe and resubscribe' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_mandatory_stream_catalog=verified virtual camera concurrent template availability against the SDK without opening it' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_concurrent_pair=verified public concurrent camera pair advertisement against the API 35 virtual device without opening cameras' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_logical_topology=verified native and SDK virtual camera logical membership count without opening it' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_extended_wake=verified extended NDK readiness wake and re-registration without opening a camera' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_camera_wake=verified selected virtual camera readiness woke the owned native Looper' <<< "$result")" = 1
test "$(grep -Ecx 'INSTRUMENTATION_RESULT: lutinrs_camera_intrinsics=(verified copied virtual camera intrinsics and pinhole projection without capture|verified pinhole projection; calibration not visible to the permission-free test app)' <<< "$result")" = 1
test "$(grep -Ecx 'INSTRUMENTATION_RESULT: lutinrs_camera_legacy_fit=(verified copied virtual legacy lens fit and corrected-to-source mapping|verified legacy mapping; fit not visible to the permission-free test app)' <<< "$result")" = 1
test "$(grep -Fxc "$network_dex_marker" <<< "$result")" = 1
test "$(grep -Fxc "$network_marker" <<< "$result")" = 1
test "$(grep -Fxc "$service_marker" <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_shared_memory=verified independent native duplicate of app-owned Java SharedMemory on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_hardware_buffer=verified independent app HardwareBuffer owners across JNI on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_hardware_buffer_identity=same allocation across JNI handoffs with different identity for a separate allocation' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_motion=verified native app MotionEvent copy and batched axes after recycle on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_motion_peer=verified native app motion remains independent after copying back into Java' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_motion_classification=verified NDK classifies an ordinary app motion event the same as the SDK' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_motion_button_edge=verified native button getter is skipped for move and rejects a synthetic edge with no action button' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_key_character=verified app key character mapping with recorded and explicit meta state on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_dead_key=verified native calls to Android dead-key composition distinguish composed and uncombined characters' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_byte_region=verified JNI byte array subsection copies into caller storage and preserves sentinel bytes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_byte_write=verified JNI byte array subsection writes only the requested Java bytes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_bitmap_rows=verified visible software Bitmap RGBA rows in place with checked type format and extent' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_bitmap_hardware=verified the same app hardware Bitmap allocation remains describable after Java owners close' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_bitmap_unwind=verified NDK Bitmap unlock during Rust unwind without changing pixel bytes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_bitmap_edit=verified exclusive software Bitmap row write with immutable and short-budget rejection' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_direct_bytes_mut=verified scoped writable direct ByteBuffer modifies only remaining bytes and refuses readonly views' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_direct_bytes=verified scoped direct ByteBuffer borrowing uses exact position and limit and rejects heap and wrong types' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_key=verified app key metadata including device scan and flags with wrong Java type refusal on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_multi_motion=verified stable pointer IDs across both event orders, coordinate history and native gesture metadata on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_contact_changes=verified app contact edges distinguish pointer cancellation from a normal release and gesture cancellation on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_java_surface=verified independent app Surface references across JNI on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_native_buffer_rotation=applied and cleared native rotation on a private producer' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_surface_texture=verified retained app SurfaceTexture producer and Java lifetime on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_window_redraw=verified first-frame expansion and a bounded partial redraw tile on an app-owned RGBA surface' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_window_uniform_redraw=verified uniform RGBA8888 fills the actual redraw rectangle without touching neighboring pixels' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_window_preallocation=verified bounded own-window preallocation hint without changed geometry or an extra frame' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_window_region=verified RGBA8888 subregion fill respects the active redraw and preserves other pixels' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_yuv_producer_fence=received a real producer sync-file before accessing the app YUV frame' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_yuv_cancel_wait=verified cancelled YUV wait retains the same producer fence and exact frame bytes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_tree_children=verified bounded tree metadata, exact cursor cleanup and real resolver query cancellation' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_file_range_save=verified positioned file-range save and reliable provider error on a shortened source' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_reliable_document_save=verified exact synthetic write and provider error on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_reliable_document_import=verified exact bounded staged import, failed pipe and no replacement on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_open_cancel=verified pre-cancel, cancel during provider open and one-shot reuse rejection on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_pipe_cancel=verified exact-limit EOF, overflow, peer error, deadline and cancel before writer release on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_import_session=verified one Rust cancel session across provider open and FIFO read on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_incoming_dial_prefill=verified platform URI plain dial prefill classification without launching a dialer' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_generated_audio_focus_listener=verified Rust-generated signed focus callback and SDK request construction without requesting focus' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_generated_communication_listener=verified Rust-generated route callback ABI and exact SDK add/remove without route changes' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_audio_output_profiles=verified connected output profile snapshot without capture or routing on ART' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_document_persist_refusal=verified ART refuses unoffered document READ even when an Intent advertises flags' <<< "$result")" = 1
test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$result")" = 1

if [[ $(timeout 10 adb -s emulator-5554 shell getprop ro.build.version.sdk | tr -d '\r') == 35 ]]; then
    [[ $(timeout 10 adb -s emulator-5554 shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
    allocation=$(timeout 25 adb -s emulator-5554 shell am instrument -w -r -e fileAllocationFixture true "$component" | tr -d '\r')
    printf '%s\n' "$allocation"
    test "$(grep -Fxc 'INSTRUMENTATION_CODE: -1' <<< "$allocation")" = 1
    test "$(grep -Fxc 'INSTRUMENTATION_RESULT: lutinrs_app_file_allocation=verified sparse private file logical and allocated bytes match Android descriptor accounting' <<< "$allocation")" = 1
fi
