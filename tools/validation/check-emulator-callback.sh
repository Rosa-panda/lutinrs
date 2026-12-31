#!/usr/bin/env bash
# This test acts only on the disposable emulator launched by its workflow.
set -euo pipefail
# check_callback runs inside $(...); without this, bash clears errexit there
# and a failed command in it would not stop the run.
shopt -s inherit_errexit
apk=${1:?Pass the Runnable demo APK}
serial=emulator-5554
package=dev.lutinrs.runnable
mode=${2:-native}
case "$mode" in
    native) launch="$package/android.app.NativeActivity"; receiver_expected=0 ;;
    cloud) launch="$package/$package.CloudActivity"; receiver_expected=1 ;;
    *) echo "Unknown smoke mode: $mode" >&2; exit 2 ;;
esac
receiver_marker='Android delivered app-local manifest receiver to Rust'
expected_api=${3:-35}
refresh_expected=0
if (( expected_api >= 30 )); then refresh_expected=1; fi
audio_expected=0
if (( expected_api >= 28 )); then audio_expected=1; fi
image_color_expected=0
if (( expected_api >= 34 )); then image_color_expected=1; fi
voip_expected=0
if (( expected_api >= 34 )); then voip_expected=1; fi
binder_expected=0
if (( expected_api >= 29 )); then binder_expected=1; fi
timeline_expected=0
if (( expected_api >= 33 )); then timeline_expected=1; fi
thermal_expected=0
if (( expected_api >= 30 )); then thermal_expected=1; fi
marker='Android delivered Runnable.run() to Rust'
test -f "$apk"
adb_cmd() { timeout 25 adb -s "$serial" "$@"; }
# Keep the same-process requirement strict. A transient empty pidof result
# can occur while the shell is scheduling; a different PID is never accepted.
# If lifecycle replacement really restarts/crashes, retain the native/app
# diagnostics rather than returning silently.
require_same_process() {
    local expected=$1 observed=''
    for (( check=0; check<5; check++ )); do
        observed=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        [[ "$observed" == "$expected" ]] && return 0
        [[ "$observed" =~ ^[0-9]+$ ]] && break
        sleep 0.2
    done
    printf 'Same-process lifecycle check failed: expected PID %s, observed %s.\n' "$expected" "${observed:-missing}" >&2
    adb_cmd logcat -d -t 100 -s 'AndroidRuntime:E' 'lutinrs-demo:E' 'libc:F' 'DEBUG:F' '*:S' >&2 || true
    adb_cmd logcat -d --pid="$expected" -v threadtime -s 'lutinrs-demo:I' '*:S' >&2 || true
    # Only the disposable fixture package; API30+ records process exit reasons.
    # Preserve a failing result even if diagnostics are unavailable.
    if (( expected_api >= 30 )); then
        adb_cmd shell dumpsys activity exit-info "$package" >&2 || true
        # This serial is the disposable CI emulator. Native abort reports
        # are emitted by debuggerd in the crash buffer, not the app PID.
        adb_cmd logcat -b crash -d -t 160 >&2 || true
    fi
    return 1
}

booted=0
for (( attempt=0; attempt<90; attempt++ )); do
    completed=$(timeout 3 adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null || true)
    if [[ ${completed//$'\r'/} == 1 ]]; then booted=1; break; fi
    sleep 2
done
if [[ $booted == 0 ]]; then echo 'Emulator did not finish booting.' >&2; exit 1; fi
# A physical Android phone is never selected, even if connected.
[[ $(adb_cmd shell getprop ro.kernel.qemu | tr -d '\r') == 1 ]]
actual_api=$(adb_cmd shell getprop ro.build.version.sdk | tr -d '\r')
[[ "$actual_api" == "$expected_api" ]] || {
    printf 'Expected Android API %s, got %s.\n' "$expected_api" "$actual_api" >&2
    exit 1
}
printf 'Verified emulator Android API %s.\n' "$actual_api"
adb_cmd shell input keyevent 82
adb_cmd install -r "$apk"
# Let boot-time resource/configuration changes settle before measuring a cold launch.
sleep 5

check_callback() {
    local previous_pid=$1 simulate_missing_seals=${2:-false} pid='' output='' start=''
    local sealed_expected=$((actual_api >= 30)) skip_expected=0
    if [[ "$simulate_missing_seals" == true ]]; then
        (( sealed_expected == 1 )) || return 2
        sealed_expected=0
        skip_expected=1
    fi
    adb_cmd shell am force-stop "$package"
    start=$(adb_cmd shell am start -W -n "$launch" \
        -a dev.lutinrs.SMOKE -d lutinrs-smoke://fixture -t text/plain \
        --ez lutinrs-test-virtual-sensor true --ez lutinrs-smoke-bool true --ez lutinrs-smoke-false false \
        --ez lutinrs-test-no-strict-seals "$simulate_missing_seals" \
        --el lutinrs-smoke-long -9876543210123 \
        --ei lutinrs-smoke-count -17 --es lutinrs-smoke-text callback-fixture | tr -d '\r') || {
        printf 'am start -W failed or timed out for %s.\n' "$launch" >&2
        return 1
    }
    printf '%s\n' "$start" >&2
    grep -q '^Status: ok$' <<< "$start" || {
        printf 'am start did not report Status: ok for %s.\n' "$launch" >&2
        return 1
    }
    for (( attempt=0; attempt<20; attempt++ )); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ $pid =~ ^[0-9]+$ && $pid != "$previous_pid" ]]; then
            output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
            if awk -v pid="$pid" -v marker="$marker" -v receiver_marker="$receiver_marker" -v expected_receiver="$receiver_expected" -v audio_expected="$audio_expected" -v refresh_expected="$refresh_expected" -v voip_expected="$voip_expected" -v image_color_expected="$image_color_expected" -v actual_api="$actual_api" -v binder_expected="$binder_expected" -v timeline_expected="$timeline_expected" -v thermal_expected="$thermal_expected" -v sealed_expected="$sealed_expected" -v skip_expected="$skip_expected" '
                index($0, marker) && $3 == pid { count++; if ($4 == pid) main++ }
                $3 == pid && index($0, "LutinRS verified typed app-local Intent payload") { payload++ }
                $3 == pid && index($0, receiver_marker) { received++; if ($4 == pid) receiver_main++ }
                $3 == pid && index($0, "LutinRS verified Intent extras") { extras++ }
                $3 == pid && index($0, "LutinRS verified Intent metadata") { metadata++ }
                $3 == pid && index($0, "LutinRS verified Intent primitives") { primitives++ }
            $3 == pid && index($0, "LutinRS verified Android main Looper") { main_looper++ }
            $3 == pid && index($0, "LutinRS verified app main Handler callback") { handler++; if ($4 == pid) handler_main++ }
            $3 == pid && index($0, "LutinRS verified main Looper frame callback") { frame++; if ($4 == pid) frame_main++ }
                $3 == pid && index($0, "LutinRS verified non-main worker") { worker++ }
                $3 == pid && index($0, "LutinRS verified app storage directories") { storage++ }
            $3 == pid && index($0, "LutinRS verified retained class across attachments") { retained++ }
            $3 == pid && index($0, "LutinRS verified parent-checked retained binding") { bound++ }
                $3 == pid && index($0, "LutinRS verified app context metadata") { context++ }
            $3 == pid && index($0, "LutinRS verified APK asset read, seek and directory") { assets++ }
            $3 == pid && index($0, "LutinRS verified native borrowed APK asset names and rewind") { asset_names++ }
            $3 == pid && index($0, "LutinRS verified bounded APK asset descriptor") { asset_region++ }
            $3 == pid && index($0, "LutinRS verified read-only mapping of a bounded immutable APK asset window") { asset_window_map++ }
            $3 == pid && index($0, "LutinRS verified native read-ahead hint on a bounded APK asset without moving its cursor") { asset_readahead++ }
            $3 == pid && index($0, "LutinRS verified native prefault on a bounded APK asset window") { asset_prefault++ }
            $3 == pid && index($0, "LutinRS native APK asset prefault unsupported by this kernel") { asset_prefault_unavailable++ }
            $3 == pid && index($0, "LutinRS verified bounded native APK buffer") { asset_buffer++ }
            $3 == pid && index($0, "LutinRS verified bounded positional compressed APK read with preserved cursor") { asset_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK vectored positional read into caller slices") { asset_vec_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK stream staged and published only after commit") { asset_stream_stage++ }
            $3 == pid && index($0, "LutinRS verified cancellation preserves APK asset cursor and staged publication") { asset_cancel_stage++ }
            $3 == pid && index($0, "LutinRS verified stored APK native transfer cancellation and explicit publication") { asset_stored_cancel++ }
            $3 == pid && index($0, "LutinRS verified direct AAC decode from stored APK asset extent") { asset_decode++ }
            $3 == pid && index($0, "LutinRS verified native media reads from an app-sealed anonymous extent") { asset_bytes_decode++ }
            $3 == pid && index($0, "LutinRS verified direct compressed APK stream into sealed memory") { asset_sealed_direct++ }
            $3 == pid && index($0, "LutinRS verified same APK sealed descriptor through private Binder into native AAC extraction") { asset_binder_relay++ }
            $3 == pid && index($0, "LutinRS verified private Binder handler completes on the calling thread") { binder_same_thread++ }
            $3 == pid && index($0, "LutinRS verified native PNG decode from stored and deflated APK assets") { asset_png++ }
            $3 == pid && index($0, "LutinRS verified virtual NDK sensor event batches with timing request") { sensor++ }
            $3 == pid && index($0, "LutinRS verified native inactive direct motion channel ownership") { sensor_direct++ }
            $3 == pid && index($0, "LutinRS virtual motion sensor has no shared-memory direct transport") { sensor_direct_unavailable++ }
            $3 == pid && index($0, "LutinRS Android refused an inactive direct motion channel") { sensor_direct_refused++ }
            $3 == pid && index($0, "LutinRS verified native virtual sensor restart with boot-time sample boundary") { sensor_restart++ }
            $3 == pid && index($0, "LutinRS verified exact non-wake motion registration with fresh samples") { sensor_selection++ }
            $3 == pid && index($0, "LutinRS verified live motion metadata follows the registered sensor") { sensor_live_metadata++ }
            $3 == pid && index($0, "LutinRS verified native sensor period update without reregistering") { sensor_rate++ }
            $3 == pid && index($0, "LutinRS verified native motion status alongside virtual samples") { sensor_accuracy++ }
            $3 == pid && index($0, "LutinRS verified bounded last motion readings from enabled virtual sensor only") { latest_motion++ }
            $3 == pid && index($0, "LutinRS verified direct NDK native window producer") { native_window++ }
            $3 == pid && index($0, "LutinRS verified direct NDK SharedMemory mapping") { shared_memory++ }
            $3 == pid && index($0, "LutinRS verified sealed memfd private Binder handoff and native range mapping") { kernel_sealed_memory++ }
            $3 == pid && index($0, "LutinRS strict sealed memfd unavailable: ") { sealed_unavailable++ }
            $3 == pid && index($0, "LutinRS synthetic strict sealed memfd unavailability") { synthetic_seal_skip++ }
            $3 == pid && index($0, "LutinRS verified sealed native shared snapshot on two reader threads") { shared_snapshot++ }
            $3 == pid && index($0, "LutinRS verified direct shared snapshot read excludes failed and excess bytes") { snapshot_direct_read++ }
            $3 == pid && index($0, "LutinRS verified bounded generic snapshot initialization and direct descriptor bytes") { snapshot_fd_read++ }
            $3 == pid && index($0, "LutinRS verified native EGL own pbuffer rendering") { egl++ }
            $3 == pid && index($0, "LutinRS verified bounds and an EGL interval request on its own draw window") { egl_interval++ }
            $3 == pid && index($0, "LutinRS verified own hardware buffer EGLImage import") { gpu_import++ }
            $3 == pid && index($0, "LutinRS verified EGL context reclaims forgotten app texture") { egl_retired_texture++ }
            $3 == pid && index($0, "LutinRS native EGLImage extensions unavailable") { gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU completion fence fd and sync status") { gpu_sync++ }
            $3 == pid && index($0, "LutinRS verified merged native GPU sync files and original ownership") { gpu_sync_merge++ }
            $3 == pid && index($0, "LutinRS verified native sync-fence polling and terminal status") { gpu_sync_poll++ }
            $3 == pid && index($0, "LutinRS verified waiting for one original EGL fence with cancellation priority") { gpu_sync_any++ }
            $3 == pid && index($0, "LutinRS verified sync-file adoption preserves the same app descriptor on success and rejection") { gpu_fence_adopt++ }
            $3 == pid && index($0, "LutinRS verified original GPU fence status borrowed from its Looper registration") { gpu_fence_borrowed++ }
            $3 == pid && index($0, "LutinRS native GPU fence extension unavailable") { gpu_sync_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU server fence wait") { gpu_wait++ }
            $3 == pid && index($0, "LutinRS GPU server fence wait extensions unavailable") { gpu_wait_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct NDK app RGBA image queue with native readiness and generated pixels") { image_queue++ }
            $3 == pid && index($0, "LutinRS verified newest native RGBA preview and bounded backlog") { image_latest++ }
            $3 == pid && index($0, "LutinRS verified native RGBA producer tags and separate consumer reporting") { image_color++ }
            $3 == pid && index($0, "LutinRS verified native RGBA damage redraw") { image_damage++ }
            $3 == pid && index($0, "LutinRS verified native RGBA metadata, discard and on-demand mapping") { image_metadata++ }
            $3 == pid && index($0, "LutinRS verified native packed 10-bit RGBA into caller words") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS Android packed 10-bit conversion refused for this PNG without output") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS verified native RGBA decoding including F16 and direct hardware-buffer output") { native_image_decode++ }
            $3 == pid && index($0, "LutinRS verified native PNG PNG16 JPEG WebP") { native_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sealed PNG codec handoff") { native_sealed_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sampled and cropped RGBA decode with separate budgets") { native_image_sample++ }
            $3 == pid && index($0, "LutinRS verified native GIF encoded metadata, disjoint source damage, restoration and rewind") { native_image_animation++ }
            $3 == pid && index($0, "LutinRS verified native sRGB Display P3 and extended-linear F16 data spaces") { native_image_srgb++ }
            $3 == pid && index($0, "LutinRS verified direct PNG file decode after atomic publication") { native_image_file++ }
            $3 == pid && index($0, "LutinRS verified native thermal listener lifecycle") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified Android borrowed native thermal threshold snapshot") { thermal_threshold++ }
            $3 == pid && index($0, "LutinRS native thermal thresholds unavailable on the Android device") { thermal_threshold_unavailable++ }
            $3 == pid && index($0, "LutinRS native thermal listener unavailable") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified scoped multi-worker Android ADPF session") { adpf_group++; adpf_group_created++ }
            $3 == pid && index($0, "LutinRS verified native ADPF worker replacement on one retained session") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS native ADPF worker replacement unavailable") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS Android multi-worker ADPF unavailable after scoped worker validation") { adpf_group++; adpf_group_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own thread native performance hint session") { performance_hint++; adpf_session_observed++ }
            $3 == pid && index($0, "LutinRS verified structured native ADPF report of measured app work") { adpf_structured++ }
            $3 == pid && index($0, "LutinRS verified native ADPF efficiency preference and default restore") { adpf_efficiency++ }
            $3 == pid && index($0, "LutinRS native ADPF efficiency preference unavailable") { adpf_efficiency_unavailable++ }
            $3 == pid && index($0, "LutinRS structured native ADPF report unavailable") { adpf_structured_unavailable++ }
            $3 == pid && index($0, "LutinRS native performance hint session unavailable") { performance_hint++; adpf_session_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct Vulkan own queue submission and fence") { vulkan++; vulkan_submitted++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan selected queue family properties with actual submission") { vulkan_properties++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with explicit invalidation") { vk_readback_manual++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with coherent memory") { vk_readback_coherent++ }
            $3 == pid && index($0, "LutinRS portable Vulkan host-visible readback unavailable") { vk_readback_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan timestamp query after its exact fence") { vulkan_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan timestamp not supported on selected queue") { vulkan_no_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan graphics queue unavailable") { vulkan++; vulkan_unavailable++ }
            $3 == pid && index($0, "LutinRS verified Vulkan own hardware image binding") { vk_image++ }
            $3 == pid && index($0, "LutinRS Vulkan hardware image extension unavailable") { vk_image++ }
            $3 == pid && index($0, "LutinRS verified direct NDK private local Binder descriptors and bounded byte replies") { binder++ }
            $3 == pid && index($0, "LutinRS verified direct private Binder reply into caller-owned storage") { binder_reply_into++ }
            $3 == pid && index($0, "LutinRS verified independent sealed anonymous memory through two-way private Binder") { binder_sealed_reply++ }
            $3 == pid && index($0, "LutinRS verified bounded native system font catalog, matching and UTF-16 run ownership") { font_match++ }
            $3 == pid && index($0, "LutinRS verified direct NDK synthetic AAC roundtrip") { codec++ }
            $3 == pid && index($0, "LutinRS verified direct native AAC PCM ring feed and backpressure") { pcm_feed++ }
            $3 == pid && index($0, "LutinRS verified user-mediated dialer Intent without launching") { dialer++ }
            $3 == pid && index($0, "LutinRS verified direct NDK own-file AAC MP4 container") { container++ }
            $3 == pid && index($0, "LutinRS verified direct AAC extractor-to-codec transfer") { direct_container++ }
            $3 == pid && index($0, "LutinRS verified native AAC sync seek modes and exact suffix replay") { aac_midstream_seek++ }
            $3 == pid && index($0, "LutinRS verified atomic native AAC container publication and abort") { atomic_container++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer frame ticket") { native_frame++ }
            $3 == pid && index($0, "LutinRS verified delayed native frame and independent immediate lane") { delayed_native_frame++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer refresh cadence and resubscription") { native_refresh++ }
            $3 == pid && index($0, "LutinRS verified native preferred frame deadline timeline") { native_timeline++ }
            $3 == pid && index($0, "LutinRS verified local transactional VoIP account descriptor") { voip++ }
            $3 == pid && index($0, "LutinRS verified local app VoIP attributes") { voip_attr++ }
            $3 == pid && index($0, "LutinRS verified synthetic VoIP Boolean handshake") { voip_ack++ }
            $3 == pid && index($0, "LutinRS verified unprivileged VoIP binding preflight denial") { voip_binding++ }
            $3 == pid && index($0, "LutinRS verified direct NDK hardware buffer") { hardware_buffer++ }
            $3 == pid && index($0, "LutinRS verified native read lock returns only initialized hardware-buffer rows") { hardware_read++ }
            $3 == pid && index($0, "LutinRS verified native exact hardware-buffer allocation support") { hardware_probe++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer allocation support API unavailable") { hardware_probe_unavailable++ }
            $3 == pid && index($0, "LutinRS verified independent native hardware-buffer byte layout") { hardware_layout++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer byte layout unavailable") { hardware_layout_unavailable++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer read after successful native fence status") { hardware_read_fence++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer write after successful native fence status") { hardware_write_fence++ }
            $3 == pid && index($0, "LutinRS verified direct NDK Looper fd, relative/absolute timer and wake") { native_loop++ }
            $3 == pid && $0 ~ /LutinRS verified timerfd schedule swap preserved Looper registration and cleared old ticks$/ { timer_swap++ }
            $3 == pid && index($0, "LutinRS verified raw timer cancellation preserves exactly one expired tick") { raw_timer_cancel++ }
            $3 == pid && $0 ~ /LutinRS verified AAudio exclusive preference with (exclusive|shared fallback) and subsequent shared default$/ { audio_sharing++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest rearm with fresh owned token") { loop_rearm++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest replacement preserves the original descriptor and pending byte") { loop_replace++ }
            $3 == pid && index($0, "LutinRS verified idle native Looper submillisecond blocking and overflow") { loop_short_wait++ }
            $3 == pid && index($0, "LutinRS verified native thread CPU and bracketed process resource accounting") { native_work_clock++ }
            $3 == pid && index($0, "LutinRS verified bounded own-process descriptor count and cleanup") { native_fd_snapshot++ }
            $3 == pid && index($0, "LutinRS verified own descriptor limits and bounded census against procfs") { native_fd_limits++ }
            $3 == pid && index($0, "LutinRS verified bounded correlation of native boot and monotonic clocks") { native_clock_correlation++ }
            $3 == pid && index($0, "LutinRS verified app-local descriptor transfer and native Looper readiness") { native_fd_channel++ }
            $3 == pid && index($0, "LutinRS verified single descriptor cancellation preserves queued data before close") { fd_wait_cancel++ }
            $3 == pid && index($0, "LutinRS verified cancellable descriptor send preserves signal and exact record") { fd_send_cancel++ }
            $3 == pid && index($0, "LutinRS verified native AVC surface timestamps and app-owned YUV output") { native_avc_surface++ }
            $3 == pid && index($0, "LutinRS verified native codec render-time report and observer retirement") { native_avc_render++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV planes and direct RGBA hardware conversion") { native_yuv_planes++ }
            $3 == pid && index($0, "LutinRS verified owned YUV reader and slot lifecycle") { native_yuv_owner++ }
            $3 == pid && index($0, "LutinRS verified YUV release with a real completed sync-file") { native_yuv_release++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV hardware handle") { native_yuv_buffer++ }
            $3 == pid && index($0, "LutinRS verified guarded asynchronous acquisition of own YUV frame") { native_yuv_async++ }
            $3 == pid && index($0, "LutinRS verified async YUV cancellation recycled three leases on a two-slot reader") { native_yuv_cancel++ }
            $3 == pid && index($0, "LutinRS verified YUV buffer eviction after app decoder disconnect") { native_yuv_retired++ }
            $3 == pid && index($0, "LutinRS verified native YUV dataspace before and after mapping") { native_yuv_dataspace++ }
            $3 == pid && index($0, "LutinRS verified native EGL Surface AVC encoding and YUV roundtrip") { native_avc_encode++ }
            $3 == pid && index($0, "LutinRS verified native AVC timestamp from a synthetic audio anchor") { av_clock++ }
            $3 == pid && index($0, "LutinRS verified direct MP4 AVC extractor-to-surface transfer") { native_avc_mp4++ }
            $3 == pid && index($0, "LutinRS verified sealed AVC extent with matching sample bytes, preview, skip and seek") { sealed_avc++ }
            $3 == pid && index($0, "LutinRS verified exact Android-decoded F16 pixels through Vulkan foreign ownership and copy") { f16_gpu_pixels++ }
            $3 == pid && index($0, "LutinRS Vulkan decoder-backed F16 round trip unavailable") { f16_gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native AVC sync seek and clean output after flush") { native_avc_seek++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC MP4 mux and exact extracted samples with 90-degree metadata") { native_avc_mux++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC AAC MP4 with independent track timestamps and 270-degree video metadata") { native_paired_mux++ }
            $3 == pid && index($0, "LutinRS verified explicit MP4 track end after API gating") { mp4_explicit_end++ }
            $3 == pid && index($0, "LutinRS verified native Looper eventfd worker counts and cancellable batch drain and multi-counter readiness") { native_counter++ }
            $3 == pid && index($0, "LutinRS verified scoped native worker CPU allowance readback and restoration") { native_affinity++ }
            $3 == pid && index($0, "LutinRS verified resource delta for the same native worker") { native_thread_usage++ }
            $3 == pid && index($0, "LutinRS verified native worker CPU observations inside restored single-CPU scope") { native_cpu_scope++ }
            $3 == pid && index($0, "LutinRS verified native app directory watch and rename cookie") { native_directory++ }
            $3 == pid && index($0, "LutinRS verified single-watch multi-target rename after cancellation") { native_multi_target_watch++ }
            $3 == pid && index($0, "LutinRS verified filtered directory watch waits for writer close") { native_filtered_target_watch++ }
            $3 == pid && index($0, "LutinRS verified kernel directory filter keeps close and directory move") { directory_kernel_mask++ }
            $3 == pid && index($0, "LutinRS verified unnamed directory attribute preserves subsequent file close") { directory_self_attr++ }
            $3 == pid && index($0, "LutinRS verified atomic app-file replacement and abort") { native_atomic_file++ }
            $3 == pid && index($0, "LutinRS verified app-stage reservation preserves cursor and published bytes") { native_atomic_reserve++ }
            $3 == pid && index($0, "LutinRS verified native app file and directory descriptor volume accounting") { native_file_volume++ }
            $3 == pid && index($0, "LutinRS verified private file lease contention and stable anchor") { native_app_lease++ }
            $3 == pid && index($0, "LutinRS verified native app pipe staging distinguishes partial progress and EOF") { native_atomic_pipe++ }
            $3 == pid && index($0, "LutinRS verified Looper app pipe hangup still drains staged bytes") { native_pipe_looper++ }
            $3 == pid && index($0, "LutinRS verified direct native app-file range publication and bounded generation staging: Copied") { native_file_range++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Reflinked") { file_actual_reflink++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Copied") { file_clone_copy++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink policy refusal without publication") { file_clone_refusal++ }
            $3 == pid && index($0, "LutinRS verified reserved native source range before exact publication") { native_reserved_copy++ }
            $3 == pid && index($0, "LutinRS verified app-file reload after atomic publish notification") { native_atomic_reload++ }
            $3 == pid && index($0, "LutinRS verified native AAudio silence output") { audio++ }
            $3 == pid && index($0, "LutinRS verified native AAudio output-buffer tuning baseline") { audio_tuning++ }
            $3 == pid && index($0, "LutinRS verified AAudio hardware format query separate from app PCM") { audio_hardware++ }
            $3 == pid && index($0, "LutinRS verified bounded AAudio startup reached Started") { audio_started++ }
            $3 == pid && index($0, "LutinRS verified software PCM discard preserves frames after its cutoff and counts applied frames") { pcm_discard_cutoff++ }
            $3 == pid && index($0, "LutinRS verified PCM discard receipt distinguishes applied and acknowledged zero") { pcm_discard_receipt++ }
            $3 == pid && index($0, "LutinRS verified native AAudio control notification on clean retirement") { audio_retired_notice++ }
            $3 == pid && index($0, "LutinRS verified exact native AAudio stereo position mask") { audio_channel_mask++ }
            $3 == pid && index($0, "LutinRS verified native AAudio playback capture opt-out") { audio_capture_optout++ }
            $3 == pid && index($0, "LutinRS verified combined native AAudio output options") { audio_options++ }
            $3 == pid && index($0, "LutinRS verified native AAudio two-phase release and final close") { audio_release++ }
            $3 == pid && index($0, "LutinRS verified app storage capacity") { capacity++ }
            $3 == pid && index($0, "LutinRS verified own display mode") { display++ }
            $3 == pid && index($0, "LutinRS verified Android clock domains") { clocks++ }
            $3 == pid && index($0, "LutinRS verified all three Android clock values against native clock brackets") { clock_native++ }
            $3 == pid && index($0, "LutinRS verified app color contrast") { contrast++ }
            $3 == pid && index($0, "LutinRS verified own app locale query") { app_locale++ }
            $3 == pid && index($0, "LutinRS verified unavailable network-state permission") { network_state++ }
            $3 == pid && index($0, "LutinRS verified Android power sizing") { power++ }
            $3 == pid && index($0, "LutinRS verified Android memory sizing") { memory++ }
            $3 == pid && index($0, "LutinRS verified app-specific external directories") { external++ }
            $3 == pid && index($0, "LutinRS verified passive self-permission query") { permission++ }
            $3 == pid && index($0, "LutinRS verified Context resources") { resources++ }
            $3 == pid && index($0, "LutinRS verified resource metrics and SP conversion") { metrics++ }
            $3 == pid && index($0, "LutinRS verified resource configuration") { configuration++ }
            $3 == pid && index($0, "LutinRS verified app version and target SDK") { version++ }
            $3 == pid && index($0, "LutinRS verified app-private preferences") { prefs++ }
                END { exit !(count == 1 && main == 1 && extras == 1 && metadata == 1 && primitives == 1 && handler == 1 && handler_main == 1 && frame == 1 && frame_main == 1 && main_looper == 1 && worker == 1 && storage == 1 && context == 1 && assets == 1 && asset_names == assets && asset_region == expected_receiver && asset_window_map == asset_region && asset_prefault + asset_prefault_unavailable == asset_window_map && asset_readahead == asset_window_map && asset_buffer == expected_receiver && asset_positional == asset_buffer && asset_stream_stage == asset_positional && asset_vec_positional == asset_positional && asset_cancel_stage == asset_stream_stage && asset_stored_cancel == asset_region && asset_decode == expected_receiver * audio_expected && asset_bytes_decode == asset_decode * sealed_expected && asset_sealed_direct == asset_bytes_decode && asset_binder_relay == asset_sealed_direct && binder_same_thread == asset_binder_relay && asset_png == expected_receiver * refresh_expected && sensor == 1 && sensor_direct + sensor_direct_unavailable + sensor_direct_refused == sensor && sensor_restart == 1 && sensor_selection == 1 * (actual_api >= 29) && sensor_live_metadata == sensor_selection && sensor_rate == 1 && sensor_accuracy == 1 && latest_motion == sensor_accuracy && native_window == 1 && shared_memory == 1 && shared_snapshot == 1 && snapshot_direct_read == shared_snapshot && snapshot_fd_read == shared_snapshot && kernel_sealed_memory == sealed_expected && native_sealed_image_encode == sealed_expected && sealed_unavailable == skip_expected && synthetic_seal_skip == skip_expected && egl == 1 && egl_interval == egl && gpu_import + gpu_unavailable == 1 && egl_retired_texture == gpu_import && gpu_sync + gpu_sync_unavailable == gpu_import && gpu_wait + gpu_wait_unavailable == gpu_sync && image_queue == 1 && image_latest == 1 && image_color == image_color_expected && image_damage == 1 && image_metadata == 1 && native_image_decode == refresh_expected && native_image_packed == (actual_api >= 33) && native_image_encode == refresh_expected && native_image_sample == refresh_expected && native_image_animation == (actual_api >= 31) && native_image_srgb == refresh_expected && native_image_file == refresh_expected && thermal_native == thermal_expected && thermal_threshold + thermal_threshold_unavailable == thermal_native * (actual_api == 35) && performance_hint == timeline_expected && adpf_group == timeline_expected && adpf_group_created + adpf_group_unavailable == adpf_group && adpf_session_observed + adpf_session_unavailable == performance_hint && adpf_retarget == adpf_group_created * (actual_api >= 34) && adpf_structured + adpf_structured_unavailable == adpf_session_observed * (actual_api >= 35) && adpf_efficiency + adpf_efficiency_unavailable == adpf_session_observed * (actual_api >= 35) && vulkan == 1 && vulkan_submitted + vulkan_unavailable == vulkan && vulkan_properties == vulkan_submitted && vulkan_ticks + vulkan_no_ticks == vulkan_submitted && vk_readback_manual + vk_readback_coherent + vk_readback_unavailable == vulkan_submitted && vk_image == 1 && binder == binder_expected && binder_reply_into == binder && binder_sealed_reply == binder * sealed_expected && font_match == binder_expected && codec == 1 && pcm_feed == 1 && dialer == 1 && container == audio_expected && direct_container == audio_expected && aac_midstream_seek == direct_container && atomic_container == audio_expected && native_frame == 1 && delayed_native_frame == native_frame * (actual_api >= 29) && native_refresh == refresh_expected && native_timeline == timeline_expected && voip == voip_expected && voip_attr == voip_expected && voip_ack == voip_expected && voip_binding == voip_expected && hardware_buffer == 1 && hardware_read == 1 && hardware_probe + hardware_probe_unavailable == hardware_read && hardware_layout + hardware_layout_unavailable == hardware_read && hardware_read_fence == gpu_sync && hardware_write_fence == gpu_sync && native_loop == 1 && loop_rearm == native_loop && loop_replace == native_loop && loop_short_wait == native_loop && timer_swap == native_loop && raw_timer_cancel == native_loop && native_work_clock == 1 && native_fd_snapshot == native_work_clock && native_fd_limits == native_fd_snapshot && native_clock_correlation == native_work_clock && fd_wait_cancel == native_fd_channel && fd_send_cancel == native_fd_channel && native_fd_channel == 1 && native_avc_surface == 1 && native_avc_render == timeline_expected && native_yuv_planes == 1 && native_yuv_owner == 1 && native_yuv_release == gpu_sync && gpu_sync_merge == gpu_sync && gpu_sync_poll == gpu_sync_merge && gpu_sync_any == gpu_sync_poll && gpu_fence_adopt == gpu_sync_any && gpu_fence_borrowed == gpu_fence_adopt && native_yuv_buffer == 1 && native_yuv_retired == 1 && native_yuv_async == native_yuv_retired && native_yuv_cancel == native_yuv_async && native_yuv_dataspace == image_color_expected && native_avc_encode == 1 && av_clock == 1 && native_avc_mp4 == audio_expected && sealed_avc == native_avc_mp4 * sealed_expected && f16_gpu_pixels + f16_gpu_unavailable == native_image_encode && native_avc_seek == audio_expected && native_avc_mux == audio_expected && native_paired_mux == audio_expected && mp4_explicit_end == (native_avc_mux + native_paired_mux) * (actual_api >= 30) && native_counter == 1 && native_affinity == native_counter && native_thread_usage == native_affinity && native_cpu_scope == native_thread_usage && native_directory == 1 && native_multi_target_watch == native_directory && native_filtered_target_watch == native_multi_target_watch && directory_kernel_mask == native_directory && directory_self_attr == native_directory && native_atomic_file == 1 && native_atomic_reserve == native_atomic_file && native_file_volume == native_atomic_file && native_app_lease == native_atomic_file && native_atomic_pipe == native_atomic_file && native_pipe_looper == native_atomic_pipe && native_file_range == 1 && file_actual_reflink + file_clone_copy + file_clone_refusal == native_file_range && native_reserved_copy == native_file_range && native_atomic_reload == 1 && audio == audio_expected && audio_started == audio && pcm_discard_cutoff == audio && pcm_discard_receipt == audio && audio_sharing == audio && audio_retired_notice == audio && audio_channel_mask == audio * (actual_api >= 32) && audio_capture_optout == audio * (actual_api >= 29) && audio_options == audio * (actual_api >= 32) && audio_tuning == audio_expected && audio_hardware == audio_expected * (actual_api >= 34) && audio_release == audio_expected * (actual_api >= 30) && capacity == 1 && display == 1 && clocks == 1 && clock_native == clocks && contrast == 1 && app_locale == 1 && network_state == 1 && power == 1 && memory == 1 && external == 1 && permission == 1 && resources == 1 && metrics == 1 && configuration == 1 && version == 1 && prefs == 1 && retained == 1 && bound == 1 && payload == expected_receiver && received == expected_receiver && receiver_main == expected_receiver) }
            ' <<< "$output"; then
                # Wait briefly for a duplicate callback from the same launch.
                sleep 1
                output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
                if awk -v pid="$pid" -v marker="$marker" -v receiver_marker="$receiver_marker" -v expected_receiver="$receiver_expected" -v audio_expected="$audio_expected" -v refresh_expected="$refresh_expected" -v voip_expected="$voip_expected" -v image_color_expected="$image_color_expected" -v actual_api="$actual_api" -v binder_expected="$binder_expected" -v timeline_expected="$timeline_expected" -v thermal_expected="$thermal_expected" -v sealed_expected="$sealed_expected" -v skip_expected="$skip_expected" '
                    index($0, marker) && $3 == pid { count++; if ($4 == pid) main++ }
                    $3 == pid && index($0, "LutinRS verified typed app-local Intent payload") { payload++ }
                $3 == pid && index($0, receiver_marker) { received++; if ($4 == pid) receiver_main++ }
                    $3 == pid && index($0, "LutinRS verified Intent extras") { extras++ }
                    $3 == pid && index($0, "LutinRS verified Intent metadata") { metadata++ }
                    $3 == pid && index($0, "LutinRS verified Intent primitives") { primitives++ }
                    $3 == pid && index($0, "LutinRS verified Android main Looper") { main_looper++ }
            $3 == pid && index($0, "LutinRS verified app main Handler callback") { handler++; if ($4 == pid) handler_main++ }
            $3 == pid && index($0, "LutinRS verified main Looper frame callback") { frame++; if ($4 == pid) frame_main++ }
                $3 == pid && index($0, "LutinRS verified non-main worker") { worker++ }
                    $3 == pid && index($0, "LutinRS verified app storage directories") { storage++ }
                    $3 == pid && index($0, "LutinRS verified retained class across attachments") { retained++ }
                    $3 == pid && index($0, "LutinRS verified parent-checked retained binding") { bound++ }
                    $3 == pid && index($0, "LutinRS verified app context metadata") { context++ }
                    $3 == pid && index($0, "LutinRS verified APK asset read, seek and directory") { assets++ }
            $3 == pid && index($0, "LutinRS verified native borrowed APK asset names and rewind") { asset_names++ }
            $3 == pid && index($0, "LutinRS verified bounded APK asset descriptor") { asset_region++ }
            $3 == pid && index($0, "LutinRS verified read-only mapping of a bounded immutable APK asset window") { asset_window_map++ }
            $3 == pid && index($0, "LutinRS verified native read-ahead hint on a bounded APK asset without moving its cursor") { asset_readahead++ }
            $3 == pid && index($0, "LutinRS verified native prefault on a bounded APK asset window") { asset_prefault++ }
            $3 == pid && index($0, "LutinRS native APK asset prefault unsupported by this kernel") { asset_prefault_unavailable++ }
            $3 == pid && index($0, "LutinRS verified bounded native APK buffer") { asset_buffer++ }
            $3 == pid && index($0, "LutinRS verified bounded positional compressed APK read with preserved cursor") { asset_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK vectored positional read into caller slices") { asset_vec_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK stream staged and published only after commit") { asset_stream_stage++ }
            $3 == pid && index($0, "LutinRS verified cancellation preserves APK asset cursor and staged publication") { asset_cancel_stage++ }
            $3 == pid && index($0, "LutinRS verified stored APK native transfer cancellation and explicit publication") { asset_stored_cancel++ }
            $3 == pid && index($0, "LutinRS verified direct AAC decode from stored APK asset extent") { asset_decode++ }
            $3 == pid && index($0, "LutinRS verified native media reads from an app-sealed anonymous extent") { asset_bytes_decode++ }
            $3 == pid && index($0, "LutinRS verified direct compressed APK stream into sealed memory") { asset_sealed_direct++ }
            $3 == pid && index($0, "LutinRS verified same APK sealed descriptor through private Binder into native AAC extraction") { asset_binder_relay++ }
            $3 == pid && index($0, "LutinRS verified private Binder handler completes on the calling thread") { binder_same_thread++ }
            $3 == pid && index($0, "LutinRS verified native PNG decode from stored and deflated APK assets") { asset_png++ }
                    $3 == pid && index($0, "LutinRS verified virtual NDK sensor event batches with timing request") { sensor++ }
                    $3 == pid && index($0, "LutinRS verified native inactive direct motion channel ownership") { sensor_direct++ }
                    $3 == pid && index($0, "LutinRS virtual motion sensor has no shared-memory direct transport") { sensor_direct_unavailable++ }
                    $3 == pid && index($0, "LutinRS Android refused an inactive direct motion channel") { sensor_direct_refused++ }
                    $3 == pid && index($0, "LutinRS verified native virtual sensor restart with boot-time sample boundary") { sensor_restart++ }
                    $3 == pid && index($0, "LutinRS verified exact non-wake motion registration with fresh samples") { sensor_selection++ }
                    $3 == pid && index($0, "LutinRS verified live motion metadata follows the registered sensor") { sensor_live_metadata++ }
                    $3 == pid && index($0, "LutinRS verified native sensor period update without reregistering") { sensor_rate++ }
                    $3 == pid && index($0, "LutinRS verified native motion status alongside virtual samples") { sensor_accuracy++ }
            $3 == pid && index($0, "LutinRS verified bounded last motion readings from enabled virtual sensor only") { latest_motion++ }
            $3 == pid && index($0, "LutinRS verified direct NDK native window producer") { native_window++ }
            $3 == pid && index($0, "LutinRS verified direct NDK SharedMemory mapping") { shared_memory++ }
            $3 == pid && index($0, "LutinRS verified sealed memfd private Binder handoff and native range mapping") { kernel_sealed_memory++ }
            $3 == pid && index($0, "LutinRS strict sealed memfd unavailable: ") { sealed_unavailable++ }
            $3 == pid && index($0, "LutinRS synthetic strict sealed memfd unavailability") { synthetic_seal_skip++ }
            $3 == pid && index($0, "LutinRS verified sealed native shared snapshot on two reader threads") { shared_snapshot++ }
            $3 == pid && index($0, "LutinRS verified direct shared snapshot read excludes failed and excess bytes") { snapshot_direct_read++ }
            $3 == pid && index($0, "LutinRS verified bounded generic snapshot initialization and direct descriptor bytes") { snapshot_fd_read++ }
            $3 == pid && index($0, "LutinRS verified native EGL own pbuffer rendering") { egl++ }
            $3 == pid && index($0, "LutinRS verified bounds and an EGL interval request on its own draw window") { egl_interval++ }
            $3 == pid && index($0, "LutinRS verified own hardware buffer EGLImage import") { gpu_import++ }
            $3 == pid && index($0, "LutinRS verified EGL context reclaims forgotten app texture") { egl_retired_texture++ }
            $3 == pid && index($0, "LutinRS native EGLImage extensions unavailable") { gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU completion fence fd and sync status") { gpu_sync++ }
            $3 == pid && index($0, "LutinRS verified merged native GPU sync files and original ownership") { gpu_sync_merge++ }
            $3 == pid && index($0, "LutinRS verified native sync-fence polling and terminal status") { gpu_sync_poll++ }
            $3 == pid && index($0, "LutinRS verified waiting for one original EGL fence with cancellation priority") { gpu_sync_any++ }
            $3 == pid && index($0, "LutinRS verified sync-file adoption preserves the same app descriptor on success and rejection") { gpu_fence_adopt++ }
            $3 == pid && index($0, "LutinRS verified original GPU fence status borrowed from its Looper registration") { gpu_fence_borrowed++ }
            $3 == pid && index($0, "LutinRS native GPU fence extension unavailable") { gpu_sync_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU server fence wait") { gpu_wait++ }
            $3 == pid && index($0, "LutinRS GPU server fence wait extensions unavailable") { gpu_wait_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct NDK app RGBA image queue with native readiness and generated pixels") { image_queue++ }
            $3 == pid && index($0, "LutinRS verified newest native RGBA preview and bounded backlog") { image_latest++ }
            $3 == pid && index($0, "LutinRS verified native RGBA producer tags and separate consumer reporting") { image_color++ }
            $3 == pid && index($0, "LutinRS verified native RGBA damage redraw") { image_damage++ }
            $3 == pid && index($0, "LutinRS verified native RGBA metadata, discard and on-demand mapping") { image_metadata++ }
            $3 == pid && index($0, "LutinRS verified native packed 10-bit RGBA into caller words") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS Android packed 10-bit conversion refused for this PNG without output") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS verified native RGBA decoding including F16 and direct hardware-buffer output") { native_image_decode++ }
            $3 == pid && index($0, "LutinRS verified native PNG PNG16 JPEG WebP") { native_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sealed PNG codec handoff") { native_sealed_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sampled and cropped RGBA decode with separate budgets") { native_image_sample++ }
            $3 == pid && index($0, "LutinRS verified native GIF encoded metadata, disjoint source damage, restoration and rewind") { native_image_animation++ }
            $3 == pid && index($0, "LutinRS verified native sRGB Display P3 and extended-linear F16 data spaces") { native_image_srgb++ }
            $3 == pid && index($0, "LutinRS verified direct PNG file decode after atomic publication") { native_image_file++ }
            $3 == pid && index($0, "LutinRS verified native thermal listener lifecycle") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified Android borrowed native thermal threshold snapshot") { thermal_threshold++ }
            $3 == pid && index($0, "LutinRS native thermal thresholds unavailable on the Android device") { thermal_threshold_unavailable++ }
            $3 == pid && index($0, "LutinRS native thermal listener unavailable") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified scoped multi-worker Android ADPF session") { adpf_group++; adpf_group_created++ }
            $3 == pid && index($0, "LutinRS verified native ADPF worker replacement on one retained session") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS native ADPF worker replacement unavailable") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS Android multi-worker ADPF unavailable after scoped worker validation") { adpf_group++; adpf_group_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own thread native performance hint session") { performance_hint++; adpf_session_observed++ }
            $3 == pid && index($0, "LutinRS verified structured native ADPF report of measured app work") { adpf_structured++ }
            $3 == pid && index($0, "LutinRS verified native ADPF efficiency preference and default restore") { adpf_efficiency++ }
            $3 == pid && index($0, "LutinRS native ADPF efficiency preference unavailable") { adpf_efficiency_unavailable++ }
            $3 == pid && index($0, "LutinRS structured native ADPF report unavailable") { adpf_structured_unavailable++ }
            $3 == pid && index($0, "LutinRS native performance hint session unavailable") { performance_hint++; adpf_session_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct Vulkan own queue submission and fence") { vulkan++; vulkan_submitted++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan selected queue family properties with actual submission") { vulkan_properties++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with explicit invalidation") { vk_readback_manual++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with coherent memory") { vk_readback_coherent++ }
            $3 == pid && index($0, "LutinRS portable Vulkan host-visible readback unavailable") { vk_readback_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan timestamp query after its exact fence") { vulkan_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan timestamp not supported on selected queue") { vulkan_no_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan graphics queue unavailable") { vulkan++; vulkan_unavailable++ }
            $3 == pid && index($0, "LutinRS verified Vulkan own hardware image binding") { vk_image++ }
            $3 == pid && index($0, "LutinRS Vulkan hardware image extension unavailable") { vk_image++ }
            $3 == pid && index($0, "LutinRS verified direct NDK private local Binder descriptors and bounded byte replies") { binder++ }
            $3 == pid && index($0, "LutinRS verified direct private Binder reply into caller-owned storage") { binder_reply_into++ }
            $3 == pid && index($0, "LutinRS verified independent sealed anonymous memory through two-way private Binder") { binder_sealed_reply++ }
            $3 == pid && index($0, "LutinRS verified bounded native system font catalog, matching and UTF-16 run ownership") { font_match++ }
            $3 == pid && index($0, "LutinRS verified direct NDK synthetic AAC roundtrip") { codec++ }
            $3 == pid && index($0, "LutinRS verified direct native AAC PCM ring feed and backpressure") { pcm_feed++ }
            $3 == pid && index($0, "LutinRS verified user-mediated dialer Intent without launching") { dialer++ }
            $3 == pid && index($0, "LutinRS verified direct NDK own-file AAC MP4 container") { container++ }
            $3 == pid && index($0, "LutinRS verified direct AAC extractor-to-codec transfer") { direct_container++ }
            $3 == pid && index($0, "LutinRS verified native AAC sync seek modes and exact suffix replay") { aac_midstream_seek++ }
            $3 == pid && index($0, "LutinRS verified atomic native AAC container publication and abort") { atomic_container++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer frame ticket") { native_frame++ }
            $3 == pid && index($0, "LutinRS verified delayed native frame and independent immediate lane") { delayed_native_frame++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer refresh cadence and resubscription") { native_refresh++ }
            $3 == pid && index($0, "LutinRS verified native preferred frame deadline timeline") { native_timeline++ }
            $3 == pid && index($0, "LutinRS verified local transactional VoIP account descriptor") { voip++ }
            $3 == pid && index($0, "LutinRS verified local app VoIP attributes") { voip_attr++ }
            $3 == pid && index($0, "LutinRS verified synthetic VoIP Boolean handshake") { voip_ack++ }
            $3 == pid && index($0, "LutinRS verified unprivileged VoIP binding preflight denial") { voip_binding++ }
            $3 == pid && index($0, "LutinRS verified direct NDK hardware buffer") { hardware_buffer++ }
            $3 == pid && index($0, "LutinRS verified native read lock returns only initialized hardware-buffer rows") { hardware_read++ }
            $3 == pid && index($0, "LutinRS verified native exact hardware-buffer allocation support") { hardware_probe++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer allocation support API unavailable") { hardware_probe_unavailable++ }
            $3 == pid && index($0, "LutinRS verified independent native hardware-buffer byte layout") { hardware_layout++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer byte layout unavailable") { hardware_layout_unavailable++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer read after successful native fence status") { hardware_read_fence++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer write after successful native fence status") { hardware_write_fence++ }
            $3 == pid && index($0, "LutinRS verified direct NDK Looper fd, relative/absolute timer and wake") { native_loop++ }
            $3 == pid && $0 ~ /LutinRS verified timerfd schedule swap preserved Looper registration and cleared old ticks$/ { timer_swap++ }
            $3 == pid && index($0, "LutinRS verified raw timer cancellation preserves exactly one expired tick") { raw_timer_cancel++ }
            $3 == pid && $0 ~ /LutinRS verified AAudio exclusive preference with (exclusive|shared fallback) and subsequent shared default$/ { audio_sharing++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest rearm with fresh owned token") { loop_rearm++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest replacement preserves the original descriptor and pending byte") { loop_replace++ }
            $3 == pid && index($0, "LutinRS verified idle native Looper submillisecond blocking and overflow") { loop_short_wait++ }
            $3 == pid && index($0, "LutinRS verified native thread CPU and bracketed process resource accounting") { native_work_clock++ }
            $3 == pid && index($0, "LutinRS verified bounded own-process descriptor count and cleanup") { native_fd_snapshot++ }
            $3 == pid && index($0, "LutinRS verified own descriptor limits and bounded census against procfs") { native_fd_limits++ }
            $3 == pid && index($0, "LutinRS verified bounded correlation of native boot and monotonic clocks") { native_clock_correlation++ }
            $3 == pid && index($0, "LutinRS verified app-local descriptor transfer and native Looper readiness") { native_fd_channel++ }
            $3 == pid && index($0, "LutinRS verified single descriptor cancellation preserves queued data before close") { fd_wait_cancel++ }
            $3 == pid && index($0, "LutinRS verified cancellable descriptor send preserves signal and exact record") { fd_send_cancel++ }
            $3 == pid && index($0, "LutinRS verified native AVC surface timestamps and app-owned YUV output") { native_avc_surface++ }
            $3 == pid && index($0, "LutinRS verified native codec render-time report and observer retirement") { native_avc_render++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV planes and direct RGBA hardware conversion") { native_yuv_planes++ }
            $3 == pid && index($0, "LutinRS verified owned YUV reader and slot lifecycle") { native_yuv_owner++ }
            $3 == pid && index($0, "LutinRS verified YUV release with a real completed sync-file") { native_yuv_release++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV hardware handle") { native_yuv_buffer++ }
            $3 == pid && index($0, "LutinRS verified guarded asynchronous acquisition of own YUV frame") { native_yuv_async++ }
            $3 == pid && index($0, "LutinRS verified async YUV cancellation recycled three leases on a two-slot reader") { native_yuv_cancel++ }
            $3 == pid && index($0, "LutinRS verified YUV buffer eviction after app decoder disconnect") { native_yuv_retired++ }
            $3 == pid && index($0, "LutinRS verified native YUV dataspace before and after mapping") { native_yuv_dataspace++ }
            $3 == pid && index($0, "LutinRS verified native EGL Surface AVC encoding and YUV roundtrip") { native_avc_encode++ }
            $3 == pid && index($0, "LutinRS verified native AVC timestamp from a synthetic audio anchor") { av_clock++ }
            $3 == pid && index($0, "LutinRS verified direct MP4 AVC extractor-to-surface transfer") { native_avc_mp4++ }
            $3 == pid && index($0, "LutinRS verified sealed AVC extent with matching sample bytes, preview, skip and seek") { sealed_avc++ }
            $3 == pid && index($0, "LutinRS verified exact Android-decoded F16 pixels through Vulkan foreign ownership and copy") { f16_gpu_pixels++ }
            $3 == pid && index($0, "LutinRS Vulkan decoder-backed F16 round trip unavailable") { f16_gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native AVC sync seek and clean output after flush") { native_avc_seek++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC MP4 mux and exact extracted samples with 90-degree metadata") { native_avc_mux++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC AAC MP4 with independent track timestamps and 270-degree video metadata") { native_paired_mux++ }
            $3 == pid && index($0, "LutinRS verified explicit MP4 track end after API gating") { mp4_explicit_end++ }
            $3 == pid && index($0, "LutinRS verified native Looper eventfd worker counts and cancellable batch drain and multi-counter readiness") { native_counter++ }
            $3 == pid && index($0, "LutinRS verified scoped native worker CPU allowance readback and restoration") { native_affinity++ }
            $3 == pid && index($0, "LutinRS verified resource delta for the same native worker") { native_thread_usage++ }
            $3 == pid && index($0, "LutinRS verified native worker CPU observations inside restored single-CPU scope") { native_cpu_scope++ }
            $3 == pid && index($0, "LutinRS verified native app directory watch and rename cookie") { native_directory++ }
            $3 == pid && index($0, "LutinRS verified single-watch multi-target rename after cancellation") { native_multi_target_watch++ }
            $3 == pid && index($0, "LutinRS verified filtered directory watch waits for writer close") { native_filtered_target_watch++ }
            $3 == pid && index($0, "LutinRS verified kernel directory filter keeps close and directory move") { directory_kernel_mask++ }
            $3 == pid && index($0, "LutinRS verified unnamed directory attribute preserves subsequent file close") { directory_self_attr++ }
            $3 == pid && index($0, "LutinRS verified atomic app-file replacement and abort") { native_atomic_file++ }
            $3 == pid && index($0, "LutinRS verified app-stage reservation preserves cursor and published bytes") { native_atomic_reserve++ }
            $3 == pid && index($0, "LutinRS verified native app file and directory descriptor volume accounting") { native_file_volume++ }
            $3 == pid && index($0, "LutinRS verified private file lease contention and stable anchor") { native_app_lease++ }
            $3 == pid && index($0, "LutinRS verified native app pipe staging distinguishes partial progress and EOF") { native_atomic_pipe++ }
            $3 == pid && index($0, "LutinRS verified Looper app pipe hangup still drains staged bytes") { native_pipe_looper++ }
            $3 == pid && index($0, "LutinRS verified direct native app-file range publication and bounded generation staging: Copied") { native_file_range++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Reflinked") { file_actual_reflink++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Copied") { file_clone_copy++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink policy refusal without publication") { file_clone_refusal++ }
            $3 == pid && index($0, "LutinRS verified reserved native source range before exact publication") { native_reserved_copy++ }
            $3 == pid && index($0, "LutinRS verified app-file reload after atomic publish notification") { native_atomic_reload++ }
            $3 == pid && index($0, "LutinRS verified native AAudio silence output") { audio++ }
            $3 == pid && index($0, "LutinRS verified native AAudio output-buffer tuning baseline") { audio_tuning++ }
            $3 == pid && index($0, "LutinRS verified AAudio hardware format query separate from app PCM") { audio_hardware++ }
            $3 == pid && index($0, "LutinRS verified bounded AAudio startup reached Started") { audio_started++ }
            $3 == pid && index($0, "LutinRS verified software PCM discard preserves frames after its cutoff and counts applied frames") { pcm_discard_cutoff++ }
            $3 == pid && index($0, "LutinRS verified PCM discard receipt distinguishes applied and acknowledged zero") { pcm_discard_receipt++ }
            $3 == pid && index($0, "LutinRS verified native AAudio control notification on clean retirement") { audio_retired_notice++ }
            $3 == pid && index($0, "LutinRS verified exact native AAudio stereo position mask") { audio_channel_mask++ }
            $3 == pid && index($0, "LutinRS verified native AAudio playback capture opt-out") { audio_capture_optout++ }
            $3 == pid && index($0, "LutinRS verified combined native AAudio output options") { audio_options++ }
            $3 == pid && index($0, "LutinRS verified native AAudio two-phase release and final close") { audio_release++ }
            $3 == pid && index($0, "LutinRS verified app storage capacity") { capacity++ }
            $3 == pid && index($0, "LutinRS verified own display mode") { display++ }
            $3 == pid && index($0, "LutinRS verified Android clock domains") { clocks++ }
            $3 == pid && index($0, "LutinRS verified all three Android clock values against native clock brackets") { clock_native++ }
            $3 == pid && index($0, "LutinRS verified app color contrast") { contrast++ }
            $3 == pid && index($0, "LutinRS verified own app locale query") { app_locale++ }
            $3 == pid && index($0, "LutinRS verified unavailable network-state permission") { network_state++ }
            $3 == pid && index($0, "LutinRS verified Android power sizing") { power++ }
            $3 == pid && index($0, "LutinRS verified Android memory sizing") { memory++ }
            $3 == pid && index($0, "LutinRS verified app-specific external directories") { external++ }
                    $3 == pid && index($0, "LutinRS verified passive self-permission query") { permission++ }
                    $3 == pid && index($0, "LutinRS verified Context resources") { resources++ }
                    $3 == pid && index($0, "LutinRS verified resource metrics and SP conversion") { metrics++ }
                    $3 == pid && index($0, "LutinRS verified resource configuration") { configuration++ }
                    $3 == pid && index($0, "LutinRS verified app version and target SDK") { version++ }
                    $3 == pid && index($0, "LutinRS verified app-private preferences") { prefs++ }
                    END { exit !(count == 1 && main == 1 && extras == 1 && metadata == 1 && primitives == 1 && handler == 1 && handler_main == 1 && frame == 1 && frame_main == 1 && main_looper == 1 && worker == 1 && storage == 1 && context == 1 && assets == 1 && asset_names == assets && asset_region == expected_receiver && asset_window_map == asset_region && asset_prefault + asset_prefault_unavailable == asset_window_map && asset_readahead == asset_window_map && asset_buffer == expected_receiver && asset_positional == asset_buffer && asset_stream_stage == asset_positional && asset_vec_positional == asset_positional && asset_cancel_stage == asset_stream_stage && asset_stored_cancel == asset_region && asset_decode == expected_receiver * audio_expected && asset_bytes_decode == asset_decode * sealed_expected && asset_sealed_direct == asset_bytes_decode && asset_binder_relay == asset_sealed_direct && binder_same_thread == asset_binder_relay && asset_png == expected_receiver * refresh_expected && sensor == 1 && sensor_direct + sensor_direct_unavailable + sensor_direct_refused == sensor && sensor_restart == 1 && sensor_selection == 1 * (actual_api >= 29) && sensor_live_metadata == sensor_selection && sensor_rate == 1 && sensor_accuracy == 1 && latest_motion == sensor_accuracy && native_window == 1 && shared_memory == 1 && shared_snapshot == 1 && snapshot_direct_read == shared_snapshot && snapshot_fd_read == shared_snapshot && kernel_sealed_memory == sealed_expected && native_sealed_image_encode == sealed_expected && sealed_unavailable == skip_expected && synthetic_seal_skip == skip_expected && egl == 1 && egl_interval == egl && gpu_import + gpu_unavailable == 1 && egl_retired_texture == gpu_import && gpu_sync + gpu_sync_unavailable == gpu_import && gpu_wait + gpu_wait_unavailable == gpu_sync && image_queue == 1 && image_latest == 1 && image_color == image_color_expected && image_damage == 1 && image_metadata == 1 && native_image_decode == refresh_expected && native_image_packed == (actual_api >= 33) && native_image_encode == refresh_expected && native_image_sample == refresh_expected && native_image_animation == (actual_api >= 31) && native_image_srgb == refresh_expected && native_image_file == refresh_expected && thermal_native == thermal_expected && thermal_threshold + thermal_threshold_unavailable == thermal_native * (actual_api == 35) && performance_hint == timeline_expected && adpf_group == timeline_expected && adpf_group_created + adpf_group_unavailable == adpf_group && adpf_session_observed + adpf_session_unavailable == performance_hint && adpf_retarget == adpf_group_created * (actual_api >= 34) && adpf_structured + adpf_structured_unavailable == adpf_session_observed * (actual_api >= 35) && adpf_efficiency + adpf_efficiency_unavailable == adpf_session_observed * (actual_api >= 35) && vulkan == 1 && vulkan_submitted + vulkan_unavailable == vulkan && vulkan_properties == vulkan_submitted && vulkan_ticks + vulkan_no_ticks == vulkan_submitted && vk_readback_manual + vk_readback_coherent + vk_readback_unavailable == vulkan_submitted && vk_image == 1 && binder == binder_expected && binder_reply_into == binder && binder_sealed_reply == binder * sealed_expected && font_match == binder_expected && codec == 1 && pcm_feed == 1 && dialer == 1 && container == audio_expected && direct_container == audio_expected && aac_midstream_seek == direct_container && atomic_container == audio_expected && native_frame == 1 && delayed_native_frame == native_frame * (actual_api >= 29) && native_refresh == refresh_expected && native_timeline == timeline_expected && voip == voip_expected && voip_attr == voip_expected && voip_ack == voip_expected && voip_binding == voip_expected && hardware_buffer == 1 && hardware_read == 1 && hardware_probe + hardware_probe_unavailable == hardware_read && hardware_layout + hardware_layout_unavailable == hardware_read && hardware_read_fence == gpu_sync && hardware_write_fence == gpu_sync && native_loop == 1 && loop_rearm == native_loop && loop_replace == native_loop && loop_short_wait == native_loop && timer_swap == native_loop && raw_timer_cancel == native_loop && native_work_clock == 1 && native_fd_snapshot == native_work_clock && native_fd_limits == native_fd_snapshot && native_clock_correlation == native_work_clock && fd_wait_cancel == native_fd_channel && fd_send_cancel == native_fd_channel && native_fd_channel == 1 && native_avc_surface == 1 && native_avc_render == timeline_expected && native_yuv_planes == 1 && native_yuv_owner == 1 && native_yuv_release == gpu_sync && gpu_sync_merge == gpu_sync && gpu_sync_poll == gpu_sync_merge && gpu_sync_any == gpu_sync_poll && gpu_fence_adopt == gpu_sync_any && gpu_fence_borrowed == gpu_fence_adopt && native_yuv_buffer == 1 && native_yuv_retired == 1 && native_yuv_async == native_yuv_retired && native_yuv_cancel == native_yuv_async && native_yuv_dataspace == image_color_expected && native_avc_encode == 1 && av_clock == 1 && native_avc_mp4 == audio_expected && sealed_avc == native_avc_mp4 * sealed_expected && f16_gpu_pixels + f16_gpu_unavailable == native_image_encode && native_avc_seek == audio_expected && native_avc_mux == audio_expected && native_paired_mux == audio_expected && mp4_explicit_end == (native_avc_mux + native_paired_mux) * (actual_api >= 30) && native_counter == 1 && native_affinity == native_counter && native_thread_usage == native_affinity && native_cpu_scope == native_thread_usage && native_directory == 1 && native_multi_target_watch == native_directory && native_filtered_target_watch == native_multi_target_watch && directory_kernel_mask == native_directory && directory_self_attr == native_directory && native_atomic_file == 1 && native_atomic_reserve == native_atomic_file && native_file_volume == native_atomic_file && native_app_lease == native_atomic_file && native_atomic_pipe == native_atomic_file && native_pipe_looper == native_atomic_pipe && native_file_range == 1 && file_actual_reflink + file_clone_copy + file_clone_refusal == native_file_range && native_reserved_copy == native_file_range && native_atomic_reload == 1 && audio == audio_expected && audio_started == audio && pcm_discard_cutoff == audio && pcm_discard_receipt == audio && audio_sharing == audio && audio_retired_notice == audio && audio_channel_mask == audio * (actual_api >= 32) && audio_capture_optout == audio * (actual_api >= 29) && audio_options == audio * (actual_api >= 32) && audio_tuning == audio_expected && audio_hardware == audio_expected * (actual_api >= 34) && audio_release == audio_expected * (actual_api >= 30) && capacity == 1 && display == 1 && clocks == 1 && clock_native == clocks && contrast == 1 && app_locale == 1 && network_state == 1 && power == 1 && memory == 1 && external == 1 && permission == 1 && resources == 1 && metrics == 1 && configuration == 1 && version == 1 && prefs == 1 && retained == 1 && bound == 1 && payload == expected_receiver && received == expected_receiver && receiver_main == expected_receiver) }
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

# Prove a warm resume separately from a cold launch. No force-stop, clear-task,
# or process restart is allowed here. Require an observed pause and resume.
check_warm_resume() {
    local pid=$1 output='' pauses_before
    output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
    pauses_before=$(awk 'index($0, "LutinRS activity instance 1 paused") { n++ } END { print n+0 }' <<< "$output")
    adb_cmd shell input keyevent KEYCODE_HOME
    for (( attempt=0; attempt<20; attempt++ )); do
        output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
        if awk -v before="$pauses_before" 'index($0, "LutinRS activity instance 1 paused") { n++ } END { exit !(n > before) }' <<< "$output"; then break; fi
        sleep 1
    done
    awk -v before="$pauses_before" 'index($0, "LutinRS activity instance 1 paused") { n++ } END { exit !(n > before) }' <<< "$output"
    # Count existing warm resumes so a stale log line cannot pass this gate.
    local before
    before=$(awk 'index($0, "LutinRS activity instance 1 resumed without resubmission") { n++ } END { print n+0 }' <<< "$output")
    adb_cmd shell am start -W --activity-single-top -n "$launch" >&2
    for (( attempt=0; attempt<20; attempt++ )); do
        require_same_process "$pid" || return 1
        output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
        if awk -v pid="$pid" -v marker="$marker" -v receiver_marker="$receiver_marker" -v expected_receiver="$receiver_expected" -v audio_expected="$audio_expected" -v refresh_expected="$refresh_expected" -v voip_expected="$voip_expected" -v image_color_expected="$image_color_expected" -v actual_api="$actual_api" -v binder_expected="$binder_expected" -v timeline_expected="$timeline_expected" -v thermal_expected="$thermal_expected" -v before="$before" '
            $3 == pid && index($0, "LutinRS activity instance 1 resumed without resubmission") { resumes++ }
            $3 == pid && index($0, "LutinRS activity instance") && index($0, "created") { created++ }
            $3 == pid && index($0, marker) { callbacks++; if ($4 == pid) main++ }
            $3 == pid && index($0, "LutinRS verified app main Handler callback") { handler++; if ($4 == pid) handler_main++ }
            $3 == pid && index($0, "LutinRS verified main Looper frame callback") { frame++; if ($4 == pid) frame_main++ }
            $3 == pid && index($0, "LutinRS verified typed app-local Intent payload") { payload++ }
                $3 == pid && index($0, receiver_marker) { received++; if ($4 == pid) receiver_main++ }
            END { exit !(resumes > before && created == 1 && callbacks == 1 && main == 1 && handler == 1 && handler_main == 1 && frame == 1 && frame_main == 1 && payload == expected_receiver && received == expected_receiver && receiver_main == expected_receiver) }
        ' <<< "$output"; then
            printf '%s\n' "$output" >&2
            printf 'Warm resume verified in process %s; no second callback.\n' "$pid"
            return 0
        fi
        sleep 1
    done
    printf 'Warm resume did not preserve the Activity/callback count (pid=%s).\n%s\n' "$pid" "$output" >&2
    return 1
}

# Parse logs from the same process without assuming the old Activity is
# destroyed before the replacement begins. Some receipts come from worker threads.
check_activity_replacement_log() {
    local pid=$1
    awk -v pid="$pid" -v marker="$marker" -v receiver_marker="$receiver_marker" -v expected_receiver="$receiver_expected" -v audio_expected="$audio_expected" -v refresh_expected="$refresh_expected" -v voip_expected="$voip_expected" -v image_color_expected="$image_color_expected" -v actual_api="$actual_api" -v binder_expected="$binder_expected" -v timeline_expected="$timeline_expected" -v thermal_expected="$thermal_expected" '
            $3 == pid && index($0, "LutinRS activity instance 1 destroyed") { destroyed++ }
            $3 == pid && index($0, "LutinRS activity instance 2 created") { new_instance++ }
            $3 == pid && index($0, "LutinRS activity instance") && index($0, "created") { created++ }
            $3 == pid && index($0, "LutinRS verified Intent primitives") { primitives++ }
            $3 == pid && index($0, "LutinRS verified Android main Looper") { main_looper++ }
            $3 == pid && index($0, "LutinRS verified app main Handler callback") { handler++; if ($4 == pid) handler_main++ }
            $3 == pid && index($0, "LutinRS verified main Looper frame callback") { frame++; if ($4 == pid) frame_main++ }
                $3 == pid && index($0, "LutinRS verified non-main worker") { worker++ }
            $3 == pid && index($0, "LutinRS verified Intent metadata") { metadata++ }
            $3 == pid && index($0, "LutinRS verified Intent extras") { extras++ }
            $3 == pid && index($0, "LutinRS verified app context metadata") { context++ }
            $3 == pid && index($0, "LutinRS verified APK asset read, seek and directory") { assets++ }
            $3 == pid && index($0, "LutinRS verified native borrowed APK asset names and rewind") { asset_names++ }
            $3 == pid && index($0, "LutinRS verified bounded APK asset descriptor") { asset_region++ }
            $3 == pid && index($0, "LutinRS verified read-only mapping of a bounded immutable APK asset window") { asset_window_map++ }
            $3 == pid && index($0, "LutinRS verified native read-ahead hint on a bounded APK asset without moving its cursor") { asset_readahead++ }
            $3 == pid && index($0, "LutinRS verified native prefault on a bounded APK asset window") { asset_prefault++ }
            $3 == pid && index($0, "LutinRS native APK asset prefault unsupported by this kernel") { asset_prefault_unavailable++ }
            $3 == pid && index($0, "LutinRS verified bounded native APK buffer") { asset_buffer++ }
            $3 == pid && index($0, "LutinRS verified bounded positional compressed APK read with preserved cursor") { asset_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK vectored positional read into caller slices") { asset_vec_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK stream staged and published only after commit") { asset_stream_stage++ }
            $3 == pid && index($0, "LutinRS verified cancellation preserves APK asset cursor and staged publication") { asset_cancel_stage++ }
            $3 == pid && index($0, "LutinRS verified stored APK native transfer cancellation and explicit publication") { asset_stored_cancel++ }
            $3 == pid && index($0, "LutinRS verified direct AAC decode from stored APK asset extent") { asset_decode++ }
            $3 == pid && index($0, "LutinRS verified native media reads from an app-sealed anonymous extent") { asset_bytes_decode++ }
            $3 == pid && index($0, "LutinRS verified direct compressed APK stream into sealed memory") { asset_sealed_direct++ }
            $3 == pid && index($0, "LutinRS verified same APK sealed descriptor through private Binder into native AAC extraction") { asset_binder_relay++ }
            $3 == pid && index($0, "LutinRS verified private Binder handler completes on the calling thread") { binder_same_thread++ }
            $3 == pid && index($0, "LutinRS verified native PNG decode from stored and deflated APK assets") { asset_png++ }
            $3 == pid && index($0, "LutinRS verified virtual NDK sensor event batches with timing request") { sensor++ }
            $3 == pid && index($0, "LutinRS verified native inactive direct motion channel ownership") { sensor_direct++ }
            $3 == pid && index($0, "LutinRS virtual motion sensor has no shared-memory direct transport") { sensor_direct_unavailable++ }
            $3 == pid && index($0, "LutinRS Android refused an inactive direct motion channel") { sensor_direct_refused++ }
            $3 == pid && index($0, "LutinRS verified native virtual sensor restart with boot-time sample boundary") { sensor_restart++ }
            $3 == pid && index($0, "LutinRS verified exact non-wake motion registration with fresh samples") { sensor_selection++ }
            $3 == pid && index($0, "LutinRS verified live motion metadata follows the registered sensor") { sensor_live_metadata++ }
            $3 == pid && index($0, "LutinRS verified native sensor period update without reregistering") { sensor_rate++ }
            $3 == pid && index($0, "LutinRS verified native motion status alongside virtual samples") { sensor_accuracy++ }
            $3 == pid && index($0, "LutinRS verified bounded last motion readings from enabled virtual sensor only") { latest_motion++ }
            $3 == pid && index($0, "LutinRS verified direct NDK native window producer") { native_window++ }
            $3 == pid && index($0, "LutinRS verified direct NDK SharedMemory mapping") { shared_memory++ }
            $3 == pid && index($0, "LutinRS verified sealed memfd private Binder handoff and native range mapping") { kernel_sealed_memory++ }
            $3 == pid && index($0, "LutinRS verified sealed native shared snapshot on two reader threads") { shared_snapshot++ }
            $3 == pid && index($0, "LutinRS verified direct shared snapshot read excludes failed and excess bytes") { snapshot_direct_read++ }
            $3 == pid && index($0, "LutinRS verified bounded generic snapshot initialization and direct descriptor bytes") { snapshot_fd_read++ }
            $3 == pid && index($0, "LutinRS verified native EGL own pbuffer rendering") { egl++ }
            $3 == pid && index($0, "LutinRS verified bounds and an EGL interval request on its own draw window") { egl_interval++ }
            $3 == pid && index($0, "LutinRS verified own hardware buffer EGLImage import") { gpu_import++ }
            $3 == pid && index($0, "LutinRS verified EGL context reclaims forgotten app texture") { egl_retired_texture++ }
            $3 == pid && index($0, "LutinRS native EGLImage extensions unavailable") { gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU completion fence fd and sync status") { gpu_sync++ }
            $3 == pid && index($0, "LutinRS verified merged native GPU sync files and original ownership") { gpu_sync_merge++ }
            $3 == pid && index($0, "LutinRS verified native sync-fence polling and terminal status") { gpu_sync_poll++ }
            $3 == pid && index($0, "LutinRS verified waiting for one original EGL fence with cancellation priority") { gpu_sync_any++ }
            $3 == pid && index($0, "LutinRS verified sync-file adoption preserves the same app descriptor on success and rejection") { gpu_fence_adopt++ }
            $3 == pid && index($0, "LutinRS verified original GPU fence status borrowed from its Looper registration") { gpu_fence_borrowed++ }
            $3 == pid && index($0, "LutinRS native GPU fence extension unavailable") { gpu_sync_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU server fence wait") { gpu_wait++ }
            $3 == pid && index($0, "LutinRS GPU server fence wait extensions unavailable") { gpu_wait_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct NDK app RGBA image queue with native readiness and generated pixels") { image_queue++ }
            $3 == pid && index($0, "LutinRS verified newest native RGBA preview and bounded backlog") { image_latest++ }
            $3 == pid && index($0, "LutinRS verified native RGBA producer tags and separate consumer reporting") { image_color++ }
            $3 == pid && index($0, "LutinRS verified native RGBA damage redraw") { image_damage++ }
            $3 == pid && index($0, "LutinRS verified native RGBA metadata, discard and on-demand mapping") { image_metadata++ }
            $3 == pid && index($0, "LutinRS verified native packed 10-bit RGBA into caller words") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS Android packed 10-bit conversion refused for this PNG without output") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS verified native RGBA decoding including F16 and direct hardware-buffer output") { native_image_decode++ }
            $3 == pid && index($0, "LutinRS verified native PNG PNG16 JPEG WebP") { native_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sealed PNG codec handoff") { native_sealed_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sampled and cropped RGBA decode with separate budgets") { native_image_sample++ }
            $3 == pid && index($0, "LutinRS verified native GIF encoded metadata, disjoint source damage, restoration and rewind") { native_image_animation++ }
            $3 == pid && index($0, "LutinRS verified native sRGB Display P3 and extended-linear F16 data spaces") { native_image_srgb++ }
            $3 == pid && index($0, "LutinRS verified direct PNG file decode after atomic publication") { native_image_file++ }
            $3 == pid && index($0, "LutinRS verified native thermal listener lifecycle") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified Android borrowed native thermal threshold snapshot") { thermal_threshold++ }
            $3 == pid && index($0, "LutinRS native thermal thresholds unavailable on the Android device") { thermal_threshold_unavailable++ }
            $3 == pid && index($0, "LutinRS native thermal listener unavailable") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified scoped multi-worker Android ADPF session") { adpf_group++; adpf_group_created++ }
            $3 == pid && index($0, "LutinRS verified native ADPF worker replacement on one retained session") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS native ADPF worker replacement unavailable") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS Android multi-worker ADPF unavailable after scoped worker validation") { adpf_group++; adpf_group_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own thread native performance hint session") { performance_hint++; adpf_session_observed++ }
            $3 == pid && index($0, "LutinRS verified structured native ADPF report of measured app work") { adpf_structured++ }
            $3 == pid && index($0, "LutinRS verified native ADPF efficiency preference and default restore") { adpf_efficiency++ }
            $3 == pid && index($0, "LutinRS native ADPF efficiency preference unavailable") { adpf_efficiency_unavailable++ }
            $3 == pid && index($0, "LutinRS structured native ADPF report unavailable") { adpf_structured_unavailable++ }
            $3 == pid && index($0, "LutinRS native performance hint session unavailable") { performance_hint++; adpf_session_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct Vulkan own queue submission and fence") { vulkan++; vulkan_submitted++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan selected queue family properties with actual submission") { vulkan_properties++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with explicit invalidation") { vk_readback_manual++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with coherent memory") { vk_readback_coherent++ }
            $3 == pid && index($0, "LutinRS portable Vulkan host-visible readback unavailable") { vk_readback_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan timestamp query after its exact fence") { vulkan_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan timestamp not supported on selected queue") { vulkan_no_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan graphics queue unavailable") { vulkan++; vulkan_unavailable++ }
            $3 == pid && index($0, "LutinRS verified Vulkan own hardware image binding") { vk_image++ }
            $3 == pid && index($0, "LutinRS Vulkan hardware image extension unavailable") { vk_image++ }
            $3 == pid && index($0, "LutinRS verified direct NDK private local Binder descriptors and bounded byte replies") { binder++ }
            $3 == pid && index($0, "LutinRS verified direct private Binder reply into caller-owned storage") { binder_reply_into++ }
            $3 == pid && index($0, "LutinRS verified independent sealed anonymous memory through two-way private Binder") { binder_sealed_reply++ }
            $3 == pid && index($0, "LutinRS verified bounded native system font catalog, matching and UTF-16 run ownership") { font_match++ }
            $3 == pid && index($0, "LutinRS verified direct NDK synthetic AAC roundtrip") { codec++ }
            $3 == pid && index($0, "LutinRS verified direct native AAC PCM ring feed and backpressure") { pcm_feed++ }
            $3 == pid && index($0, "LutinRS verified user-mediated dialer Intent without launching") { dialer++ }
            $3 == pid && index($0, "LutinRS verified direct NDK own-file AAC MP4 container") { container++ }
            $3 == pid && index($0, "LutinRS verified direct AAC extractor-to-codec transfer") { direct_container++ }
            $3 == pid && index($0, "LutinRS verified native AAC sync seek modes and exact suffix replay") { aac_midstream_seek++ }
            $3 == pid && index($0, "LutinRS verified atomic native AAC container publication and abort") { atomic_container++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer frame ticket") { native_frame++ }
            $3 == pid && index($0, "LutinRS verified delayed native frame and independent immediate lane") { delayed_native_frame++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer refresh cadence and resubscription") { native_refresh++ }
            $3 == pid && index($0, "LutinRS verified native preferred frame deadline timeline") { native_timeline++ }
            $3 == pid && index($0, "LutinRS verified local transactional VoIP account descriptor") { voip++ }
            $3 == pid && index($0, "LutinRS verified local app VoIP attributes") { voip_attr++ }
            $3 == pid && index($0, "LutinRS verified synthetic VoIP Boolean handshake") { voip_ack++ }
            $3 == pid && index($0, "LutinRS verified unprivileged VoIP binding preflight denial") { voip_binding++ }
            $3 == pid && index($0, "LutinRS verified direct NDK hardware buffer") { hardware_buffer++ }
            $3 == pid && index($0, "LutinRS verified native read lock returns only initialized hardware-buffer rows") { hardware_read++ }
            $3 == pid && index($0, "LutinRS verified native exact hardware-buffer allocation support") { hardware_probe++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer allocation support API unavailable") { hardware_probe_unavailable++ }
            $3 == pid && index($0, "LutinRS verified independent native hardware-buffer byte layout") { hardware_layout++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer byte layout unavailable") { hardware_layout_unavailable++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer read after successful native fence status") { hardware_read_fence++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer write after successful native fence status") { hardware_write_fence++ }
            $3 == pid && index($0, "LutinRS verified direct NDK Looper fd, relative/absolute timer and wake") { native_loop++ }
            $3 == pid && $0 ~ /LutinRS verified timerfd schedule swap preserved Looper registration and cleared old ticks$/ { timer_swap++ }
            $3 == pid && index($0, "LutinRS verified raw timer cancellation preserves exactly one expired tick") { raw_timer_cancel++ }
            $3 == pid && $0 ~ /LutinRS verified AAudio exclusive preference with (exclusive|shared fallback) and subsequent shared default$/ { audio_sharing++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest rearm with fresh owned token") { loop_rearm++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest replacement preserves the original descriptor and pending byte") { loop_replace++ }
            $3 == pid && index($0, "LutinRS verified idle native Looper submillisecond blocking and overflow") { loop_short_wait++ }
            $3 == pid && index($0, "LutinRS verified native thread CPU and bracketed process resource accounting") { native_work_clock++ }
            $3 == pid && index($0, "LutinRS verified bounded own-process descriptor count and cleanup") { native_fd_snapshot++ }
            $3 == pid && index($0, "LutinRS verified own descriptor limits and bounded census against procfs") { native_fd_limits++ }
            $3 == pid && index($0, "LutinRS verified bounded correlation of native boot and monotonic clocks") { native_clock_correlation++ }
            $3 == pid && index($0, "LutinRS verified app-local descriptor transfer and native Looper readiness") { native_fd_channel++ }
            $3 == pid && index($0, "LutinRS verified single descriptor cancellation preserves queued data before close") { fd_wait_cancel++ }
            $3 == pid && index($0, "LutinRS verified cancellable descriptor send preserves signal and exact record") { fd_send_cancel++ }
            $3 == pid && index($0, "LutinRS verified native AVC surface timestamps and app-owned YUV output") { native_avc_surface++ }
            $3 == pid && index($0, "LutinRS verified native codec render-time report and observer retirement") { native_avc_render++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV planes and direct RGBA hardware conversion") { native_yuv_planes++ }
            $3 == pid && index($0, "LutinRS verified owned YUV reader and slot lifecycle") { native_yuv_owner++ }
            $3 == pid && index($0, "LutinRS verified YUV release with a real completed sync-file") { native_yuv_release++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV hardware handle") { native_yuv_buffer++ }
            $3 == pid && index($0, "LutinRS verified guarded asynchronous acquisition of own YUV frame") { native_yuv_async++ }
            $3 == pid && index($0, "LutinRS verified async YUV cancellation recycled three leases on a two-slot reader") { native_yuv_cancel++ }
            $3 == pid && index($0, "LutinRS verified YUV buffer eviction after app decoder disconnect") { native_yuv_retired++ }
            $3 == pid && index($0, "LutinRS verified native YUV dataspace before and after mapping") { native_yuv_dataspace++ }
            $3 == pid && index($0, "LutinRS verified native EGL Surface AVC encoding and YUV roundtrip") { native_avc_encode++ }
            $3 == pid && index($0, "LutinRS verified native AVC timestamp from a synthetic audio anchor") { av_clock++ }
            $3 == pid && index($0, "LutinRS verified direct MP4 AVC extractor-to-surface transfer") { native_avc_mp4++ }
            $3 == pid && index($0, "LutinRS verified sealed AVC extent with matching sample bytes, preview, skip and seek") { sealed_avc++ }
            $3 == pid && index($0, "LutinRS verified exact Android-decoded F16 pixels through Vulkan foreign ownership and copy") { f16_gpu_pixels++ }
            $3 == pid && index($0, "LutinRS Vulkan decoder-backed F16 round trip unavailable") { f16_gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native AVC sync seek and clean output after flush") { native_avc_seek++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC MP4 mux and exact extracted samples with 90-degree metadata") { native_avc_mux++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC AAC MP4 with independent track timestamps and 270-degree video metadata") { native_paired_mux++ }
            $3 == pid && index($0, "LutinRS verified explicit MP4 track end after API gating") { mp4_explicit_end++ }
            $3 == pid && index($0, "LutinRS verified native Looper eventfd worker counts and cancellable batch drain and multi-counter readiness") { native_counter++ }
            $3 == pid && index($0, "LutinRS verified scoped native worker CPU allowance readback and restoration") { native_affinity++ }
            $3 == pid && index($0, "LutinRS verified resource delta for the same native worker") { native_thread_usage++ }
            $3 == pid && index($0, "LutinRS verified native worker CPU observations inside restored single-CPU scope") { native_cpu_scope++ }
            $3 == pid && index($0, "LutinRS verified native app directory watch and rename cookie") { native_directory++ }
            $3 == pid && index($0, "LutinRS verified single-watch multi-target rename after cancellation") { native_multi_target_watch++ }
            $3 == pid && index($0, "LutinRS verified filtered directory watch waits for writer close") { native_filtered_target_watch++ }
            $3 == pid && index($0, "LutinRS verified kernel directory filter keeps close and directory move") { directory_kernel_mask++ }
            $3 == pid && index($0, "LutinRS verified unnamed directory attribute preserves subsequent file close") { directory_self_attr++ }
            $3 == pid && index($0, "LutinRS verified atomic app-file replacement and abort") { native_atomic_file++ }
            $3 == pid && index($0, "LutinRS verified app-stage reservation preserves cursor and published bytes") { native_atomic_reserve++ }
            $3 == pid && index($0, "LutinRS verified native app file and directory descriptor volume accounting") { native_file_volume++ }
            $3 == pid && index($0, "LutinRS verified private file lease contention and stable anchor") { native_app_lease++ }
            $3 == pid && index($0, "LutinRS verified native app pipe staging distinguishes partial progress and EOF") { native_atomic_pipe++ }
            $3 == pid && index($0, "LutinRS verified Looper app pipe hangup still drains staged bytes") { native_pipe_looper++ }
            $3 == pid && index($0, "LutinRS verified direct native app-file range publication and bounded generation staging: Copied") { native_file_range++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Reflinked") { file_actual_reflink++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Copied") { file_clone_copy++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink policy refusal without publication") { file_clone_refusal++ }
            $3 == pid && index($0, "LutinRS verified reserved native source range before exact publication") { native_reserved_copy++ }
            $3 == pid && index($0, "LutinRS verified app-file reload after atomic publish notification") { native_atomic_reload++ }
            $3 == pid && index($0, "LutinRS verified native AAudio silence output") { audio++ }
            $3 == pid && index($0, "LutinRS verified native AAudio output-buffer tuning baseline") { audio_tuning++ }
            $3 == pid && index($0, "LutinRS verified AAudio hardware format query separate from app PCM") { audio_hardware++ }
            $3 == pid && index($0, "LutinRS verified bounded AAudio startup reached Started") { audio_started++ }
            $3 == pid && index($0, "LutinRS verified software PCM discard preserves frames after its cutoff and counts applied frames") { pcm_discard_cutoff++ }
            $3 == pid && index($0, "LutinRS verified PCM discard receipt distinguishes applied and acknowledged zero") { pcm_discard_receipt++ }
            $3 == pid && index($0, "LutinRS verified native AAudio control notification on clean retirement") { audio_retired_notice++ }
            $3 == pid && index($0, "LutinRS verified exact native AAudio stereo position mask") { audio_channel_mask++ }
            $3 == pid && index($0, "LutinRS verified native AAudio playback capture opt-out") { audio_capture_optout++ }
            $3 == pid && index($0, "LutinRS verified combined native AAudio output options") { audio_options++ }
            $3 == pid && index($0, "LutinRS verified native AAudio two-phase release and final close") { audio_release++ }
            $3 == pid && index($0, "LutinRS verified app storage capacity") { capacity++ }
            $3 == pid && index($0, "LutinRS verified own display mode") { display++ }
            $3 == pid && index($0, "LutinRS verified Android clock domains") { clocks++ }
            $3 == pid && index($0, "LutinRS verified all three Android clock values against native clock brackets") { clock_native++ }
            $3 == pid && index($0, "LutinRS verified app color contrast") { contrast++ }
            $3 == pid && index($0, "LutinRS verified own app locale query") { app_locale++ }
            $3 == pid && index($0, "LutinRS verified unavailable network-state permission") { network_state++ }
            $3 == pid && index($0, "LutinRS verified Android power sizing") { power++ }
            $3 == pid && index($0, "LutinRS verified Android memory sizing") { memory++ }
            $3 == pid && index($0, "LutinRS verified app-specific external directories") { external++ }
            $3 == pid && index($0, "LutinRS verified passive self-permission query") { permission++ }
            $3 == pid && index($0, "LutinRS verified Context resources") { resources++ }
            $3 == pid && index($0, "LutinRS verified resource metrics and SP conversion") { metrics++ }
            $3 == pid && index($0, "LutinRS verified resource configuration") { configuration++ }
            $3 == pid && index($0, "LutinRS verified app version and target SDK") { version++ }
            $3 == pid && index($0, "LutinRS verified app-private preferences") { prefs++ }
            $3 == pid && index($0, "LutinRS verified app storage directories") { storage++ }
            $3 == pid && index($0, "LutinRS verified retained class across attachments") { retained++ }
            $3 == pid && index($0, "LutinRS verified parent-checked retained binding") { bound++ }
            $3 == pid && index($0, marker) { callbacks++; if ($4 == pid) main++ }
            $3 == pid && index($0, "LutinRS verified typed app-local Intent payload") { payload++ }
                $3 == pid && index($0, receiver_marker) { received++; if ($4 == pid) receiver_main++ }
            END {
                # The first cold verifier already requires one of these receipts.
                # The same process must report them again for its replacement.
                if (!(egl == 2 && egl_interval == egl && image_queue == 2 && image_latest == 2 &&
                    image_color == 2 * image_color_expected && image_damage == 2 &&
                    image_metadata == 2 && native_image_packed == 2 * (actual_api >= 33) &&
                    native_image_decode == 2 * refresh_expected &&
                    native_image_sample == 2 * refresh_expected &&
                    native_image_animation == 2 * (actual_api >= 31) &&
                    native_image_srgb == 2 * refresh_expected &&
                    native_image_file == 2 * refresh_expected)) exit 1
                if (!(thermal_native == 2 * thermal_expected &&
                    thermal_threshold + thermal_threshold_unavailable == thermal_native * (actual_api == 35) &&
                    performance_hint == 2 * timeline_expected && adpf_group == 2 * timeline_expected &&
                    adpf_group_created + adpf_group_unavailable == adpf_group && adpf_session_observed + adpf_session_unavailable == performance_hint &&
                    adpf_retarget == adpf_group_created * (actual_api >= 34) &&
                    adpf_structured + adpf_structured_unavailable == adpf_session_observed * (actual_api >= 35) &&
                    adpf_efficiency + adpf_efficiency_unavailable == adpf_session_observed * (actual_api >= 35))) exit 1
                if (!(vulkan == 2 && vulkan_submitted + vulkan_unavailable == vulkan && vulkan_properties == vulkan_submitted && vulkan_ticks + vulkan_no_ticks == vulkan_submitted && vk_readback_manual + vk_readback_coherent + vk_readback_unavailable == vulkan_submitted && vk_image == 2 && codec == 2 &&
                    container == 2 * audio_expected && direct_container == 2 * audio_expected && aac_midstream_seek == direct_container &&
                    atomic_container == 2 * audio_expected && native_frame == 2 && delayed_native_frame == native_frame * (actual_api >= 29) &&
                    native_refresh == 2 * refresh_expected && native_timeline == 2 * timeline_expected &&
                    voip == 2 * voip_expected && voip_attr == voip && voip_ack == voip)) exit 1
                exit !(destroyed == 1 && new_instance == 1 && created == 2 && callbacks == 2 && main == 2 && primitives == 2 && handler == 2 && handler_main == 2 && frame == 2 && frame_main == 2 && main_looper == 2 && worker == 2 && pcm_feed == 2 && dialer == 2 && metadata == 2 && extras == 2 && context == 2 && assets == 2 && asset_names == assets && asset_region == 2 * expected_receiver && asset_window_map == asset_region && asset_prefault + asset_prefault_unavailable == asset_window_map && asset_readahead == asset_window_map && asset_buffer == 2 * expected_receiver && asset_positional == asset_buffer && asset_stream_stage == asset_positional && asset_vec_positional == asset_positional && asset_cancel_stage == asset_stream_stage && asset_stored_cancel == asset_region && asset_decode == 2 * expected_receiver * audio_expected && asset_bytes_decode == asset_decode * (actual_api >= 30) && asset_sealed_direct == asset_bytes_decode && asset_binder_relay == asset_sealed_direct && binder_same_thread == asset_binder_relay && asset_png == 2 * expected_receiver * refresh_expected && sensor == 2 && sensor_direct + sensor_direct_unavailable + sensor_direct_refused == sensor && sensor_restart == 2 && sensor_selection == 2 * (actual_api >= 29) && sensor_live_metadata == sensor_selection && sensor_rate == 2 && sensor_accuracy == 2 && latest_motion == sensor_accuracy && native_window == 2 && shared_memory == 2 && shared_snapshot == 2 && snapshot_direct_read == shared_snapshot && snapshot_fd_read == shared_snapshot && kernel_sealed_memory == 2 * (actual_api >= 30) && native_sealed_image_encode == kernel_sealed_memory && native_image_encode == 2 * refresh_expected && gpu_import + gpu_unavailable == 2 && egl_retired_texture == gpu_import && gpu_sync + gpu_sync_unavailable == gpu_import && gpu_wait + gpu_wait_unavailable == gpu_sync && hardware_buffer == 2 && hardware_read == 2 && hardware_probe + hardware_probe_unavailable == hardware_read && hardware_layout + hardware_layout_unavailable == hardware_read && hardware_read_fence == gpu_sync && hardware_write_fence == gpu_sync && native_loop == 2 && loop_rearm == native_loop && loop_replace == native_loop && loop_short_wait == native_loop && timer_swap == native_loop && raw_timer_cancel == native_loop && native_work_clock == 2 && native_fd_snapshot == native_work_clock && native_fd_limits == native_fd_snapshot && native_clock_correlation == native_work_clock && fd_wait_cancel == native_fd_channel && fd_send_cancel == native_fd_channel && native_fd_channel == 2 && native_avc_surface == 2 && native_avc_render == 2 * timeline_expected && native_yuv_planes == 2 && native_yuv_owner == 2 && native_yuv_release == gpu_sync && gpu_sync_merge == gpu_sync && gpu_sync_poll == gpu_sync_merge && gpu_sync_any == gpu_sync_poll && gpu_fence_adopt == gpu_sync_any && gpu_fence_borrowed == gpu_fence_adopt && native_yuv_buffer == 2 && native_yuv_retired == 2 && native_yuv_async == native_yuv_retired && native_yuv_cancel == native_yuv_async && native_yuv_dataspace == 2 * image_color_expected && native_avc_encode == 2 && av_clock == 2 && native_avc_mp4 == 2 * audio_expected && sealed_avc == native_avc_mp4 * (actual_api >= 30) && f16_gpu_pixels + f16_gpu_unavailable == native_image_encode && native_avc_seek == 2 * audio_expected && native_avc_mux == 2 * audio_expected && native_paired_mux == 2 * audio_expected && mp4_explicit_end == (native_avc_mux + native_paired_mux) * (actual_api >= 30) && native_counter == 2 && native_affinity == native_counter && native_thread_usage == native_affinity && native_cpu_scope == native_thread_usage && native_directory == 2 && native_multi_target_watch == native_directory && native_filtered_target_watch == native_multi_target_watch && directory_kernel_mask == native_directory && directory_self_attr == native_directory && native_atomic_file == 2 && native_atomic_reserve == native_atomic_file && native_file_volume == native_atomic_file && native_app_lease == native_atomic_file && native_atomic_pipe == native_atomic_file && native_pipe_looper == native_atomic_pipe && native_file_range == 2 && file_actual_reflink + file_clone_copy + file_clone_refusal == native_file_range && native_reserved_copy == native_file_range && binder == 2 * binder_expected && binder_reply_into == binder && binder_sealed_reply == binder * (actual_api >= 30) && font_match == 2 * binder_expected && voip_binding == 2 * voip_expected && native_atomic_reload == 2 && audio == 2 * audio_expected && audio_started == audio && pcm_discard_cutoff == audio && pcm_discard_receipt == audio && audio_sharing == audio && audio_retired_notice == audio && audio_channel_mask == audio * (actual_api >= 32) && audio_capture_optout == audio * (actual_api >= 29) && audio_options == audio * (actual_api >= 32) && audio_tuning == 2 * audio_expected && audio_hardware == 2 * audio_expected * (actual_api >= 34) && audio_release == 2 * audio_expected * (actual_api >= 30) && capacity == 2 && display == 2 && clocks == 2 && clock_native == clocks && contrast == 2 && app_locale == 2 && network_state == 2 && power == 2 && memory == 2 && external == 2 && permission == 2 && resources == 2 && metrics == 2 && configuration == 2 && version == 2 && prefs == 2 && storage == 2 && retained == 2 && bound == 2 && payload == 2 * expected_receiver && received == 2 * expected_receiver && receiver_main == 2 * expected_receiver)
            }
        '
}

# Run the exact same parser on the observed log with one graphics receipt
# removed and then duplicated. A missing or repeated receipt must not pass.
check_replacement_receipt_verifier() {
    local pid=$1 output=$2 modified mode
    for mode in remove duplicate; do
        modified=$(awk -v pid="$pid" -v mode="$mode" '
            $3 == pid && index($0, "LutinRS verified native EGL own pbuffer rendering") {
                hits++
                if (hits == 2) {
                    if (mode == "duplicate") print
                    if (mode == "remove") next
                }
            }
            { print }
            END { if (hits != 2) exit 1 }
        ' <<< "$output") || return 1
        if check_activity_replacement_log "$pid" <<< "$modified"; then
            printf 'Activity replacement verifier accepted EGL receipt mutation: %s.\n' "$mode" >&2
            return 1
        fi
    done
    printf 'Activity replacement verifier rejected missing and duplicate EGL receipts.\n'
}

# Replace only this disposable demo task, not the process. The Android flags
# finish the old Activity and create a new root; never treat a restarted PID
# as recreation. This is a replacement test, not configuration-change coverage.
# am does not accept the long-form new-task option on API 35. Use the documented
# FLAG_ACTIVITY_NEW_TASK (0x10000000) | FLAG_ACTIVITY_CLEAR_TASK (0x00008000).
check_activity_replacement() {
    local pid=$1 output='' start=''
    start=$(adb_cmd shell am start -W -f 0x10008000 -n "$launch" \
        -a dev.lutinrs.SMOKE -d lutinrs-smoke://fixture -t text/plain \
        --ez lutinrs-test-virtual-sensor true --ez lutinrs-smoke-bool true --ez lutinrs-smoke-false false \
        --el lutinrs-smoke-long -9876543210123 \
        --ei lutinrs-smoke-count -17 --es lutinrs-smoke-text callback-fixture | tr -d '\r')
    printf '%s\n' "$start" >&2
    grep -q '^Status: ok$' <<< "$start"
    local matched=0
    for (( attempt=0; attempt<20; attempt++ )); do
        require_same_process "$pid" || return 1
        output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
        if check_activity_replacement_log "$pid" <<< "$output"; then
            # Observe a second sample, to reject late double registration.
            if [[ $matched == 1 ]]; then
                check_replacement_receipt_verifier "$pid" "$output" || return 1
                printf '%s\n' "$output" >&2
                printf 'Activity replacement verified in process %s; one callback per instance.\n' "$pid"
                return 0
            fi
            matched=1
        else
            matched=0
        fi
        sleep 1
    done
    printf 'Same-process Activity replacement not verified (pid=%s).\n%s\n' "$pid" "$output" >&2
    return 1
}

# Verify the default launcher shape that a plain Robo test will exercise,
# without the controlled Intent extras. Still a disposable emulator only.
check_plain_cloud_launch() {
    local previous_pid=$1 pid='' output='' start=''
    adb_cmd shell am force-stop "$package"
    start=$(adb_cmd shell am start -W -a android.intent.action.MAIN \
        -c android.intent.category.LAUNCHER -n "$launch" | tr -d '\r')
    printf '%s\n' "$start" >&2
    grep -q '^Status: ok$' <<< "$start"
    for (( attempt=0; attempt<20; attempt++ )); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ $pid =~ ^[0-9]+$ && $pid != "$previous_pid" ]]; then
            output=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S')
            if awk -v pid="$pid" -v marker="$marker" -v receiver_marker="$receiver_marker" -v audio_expected="$audio_expected" -v refresh_expected="$refresh_expected" -v voip_expected="$voip_expected" -v image_color_expected="$image_color_expected" -v actual_api="$actual_api" -v binder_expected="$binder_expected" -v timeline_expected="$timeline_expected" -v thermal_expected="$thermal_expected" '
                $3 == pid && index($0, marker) { callbacks++; if ($4 == pid) main++ }
                $3 == pid && index($0, "LutinRS verified typed app-local Intent payload") { payload++ }
                $3 == pid && index($0, receiver_marker) { received++; if ($4 == pid) receiver_main++ }
                $3 == pid && index($0, "LutinRS verified Android main Looper") { main_looper++ }
            $3 == pid && index($0, "LutinRS verified app main Handler callback") { handler++; if ($4 == pid) handler_main++ }
            $3 == pid && index($0, "LutinRS verified main Looper frame callback") { frame++; if ($4 == pid) frame_main++ }
                $3 == pid && index($0, "LutinRS verified non-main worker") { worker++ }
                $3 == pid && index($0, "LutinRS verified app storage directories") { storage++ }
                $3 == pid && index($0, "LutinRS verified app context metadata") { context++ }
            $3 == pid && index($0, "LutinRS verified APK asset read, seek and directory") { assets++ }
            $3 == pid && index($0, "LutinRS verified native borrowed APK asset names and rewind") { asset_names++ }
            $3 == pid && index($0, "LutinRS verified bounded APK asset descriptor") { asset_region++ }
            $3 == pid && index($0, "LutinRS verified read-only mapping of a bounded immutable APK asset window") { asset_window_map++ }
            $3 == pid && index($0, "LutinRS verified native read-ahead hint on a bounded APK asset without moving its cursor") { asset_readahead++ }
            $3 == pid && index($0, "LutinRS verified native prefault on a bounded APK asset window") { asset_prefault++ }
            $3 == pid && index($0, "LutinRS native APK asset prefault unsupported by this kernel") { asset_prefault_unavailable++ }
            $3 == pid && index($0, "LutinRS verified bounded native APK buffer") { asset_buffer++ }
            $3 == pid && index($0, "LutinRS verified bounded positional compressed APK read with preserved cursor") { asset_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK vectored positional read into caller slices") { asset_vec_positional++ }
            $3 == pid && index($0, "LutinRS verified compressed APK stream staged and published only after commit") { asset_stream_stage++ }
            $3 == pid && index($0, "LutinRS verified cancellation preserves APK asset cursor and staged publication") { asset_cancel_stage++ }
            $3 == pid && index($0, "LutinRS verified stored APK native transfer cancellation and explicit publication") { asset_stored_cancel++ }
            $3 == pid && index($0, "LutinRS verified direct AAC decode from stored APK asset extent") { asset_decode++ }
            $3 == pid && index($0, "LutinRS verified native media reads from an app-sealed anonymous extent") { asset_bytes_decode++ }
            $3 == pid && index($0, "LutinRS verified direct compressed APK stream into sealed memory") { asset_sealed_direct++ }
            $3 == pid && index($0, "LutinRS verified same APK sealed descriptor through private Binder into native AAC extraction") { asset_binder_relay++ }
            $3 == pid && index($0, "LutinRS verified private Binder handler completes on the calling thread") { binder_same_thread++ }
            $3 == pid && index($0, "LutinRS verified native PNG decode from stored and deflated APK assets") { asset_png++ }
            $3 == pid && index($0, "LutinRS verified virtual NDK sensor event batches with timing request") { sensor++ }
            $3 == pid && index($0, "LutinRS verified native inactive direct motion channel ownership") { sensor_direct++ }
            $3 == pid && index($0, "LutinRS virtual motion sensor has no shared-memory direct transport") { sensor_direct_unavailable++ }
            $3 == pid && index($0, "LutinRS Android refused an inactive direct motion channel") { sensor_direct_refused++ }
            $3 == pid && index($0, "LutinRS verified native virtual sensor restart with boot-time sample boundary") { sensor_restart++ }
            $3 == pid && index($0, "LutinRS verified exact non-wake motion registration with fresh samples") { sensor_selection++ }
            $3 == pid && index($0, "LutinRS verified live motion metadata follows the registered sensor") { sensor_live_metadata++ }
            $3 == pid && index($0, "LutinRS verified native sensor period update without reregistering") { sensor_rate++ }
            $3 == pid && index($0, "LutinRS verified native motion status alongside virtual samples") { sensor_accuracy++ }
            $3 == pid && index($0, "LutinRS verified bounded last motion readings from enabled virtual sensor only") { latest_motion++ }
            $3 == pid && index($0, "LutinRS verified direct NDK native window producer") { native_window++ }
            $3 == pid && index($0, "LutinRS verified direct NDK SharedMemory mapping") { shared_memory++ }
            $3 == pid && index($0, "LutinRS verified sealed memfd private Binder handoff and native range mapping") { kernel_sealed_memory++ }
            $3 == pid && index($0, "LutinRS verified sealed native shared snapshot on two reader threads") { shared_snapshot++ }
            $3 == pid && index($0, "LutinRS verified direct shared snapshot read excludes failed and excess bytes") { snapshot_direct_read++ }
            $3 == pid && index($0, "LutinRS verified bounded generic snapshot initialization and direct descriptor bytes") { snapshot_fd_read++ }
            $3 == pid && index($0, "LutinRS verified native EGL own pbuffer rendering") { egl++ }
            $3 == pid && index($0, "LutinRS verified bounds and an EGL interval request on its own draw window") { egl_interval++ }
            $3 == pid && index($0, "LutinRS verified own hardware buffer EGLImage import") { gpu_import++ }
            $3 == pid && index($0, "LutinRS verified EGL context reclaims forgotten app texture") { egl_retired_texture++ }
            $3 == pid && index($0, "LutinRS native EGLImage extensions unavailable") { gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU completion fence fd and sync status") { gpu_sync++ }
            $3 == pid && index($0, "LutinRS verified merged native GPU sync files and original ownership") { gpu_sync_merge++ }
            $3 == pid && index($0, "LutinRS verified native sync-fence polling and terminal status") { gpu_sync_poll++ }
            $3 == pid && index($0, "LutinRS verified waiting for one original EGL fence with cancellation priority") { gpu_sync_any++ }
            $3 == pid && index($0, "LutinRS verified sync-file adoption preserves the same app descriptor on success and rejection") { gpu_fence_adopt++ }
            $3 == pid && index($0, "LutinRS verified original GPU fence status borrowed from its Looper registration") { gpu_fence_borrowed++ }
            $3 == pid && index($0, "LutinRS native GPU fence extension unavailable") { gpu_sync_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own GPU server fence wait") { gpu_wait++ }
            $3 == pid && index($0, "LutinRS GPU server fence wait extensions unavailable") { gpu_wait_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct NDK app RGBA image queue with native readiness and generated pixels") { image_queue++ }
            $3 == pid && index($0, "LutinRS verified newest native RGBA preview and bounded backlog") { image_latest++ }
            $3 == pid && index($0, "LutinRS verified native RGBA producer tags and separate consumer reporting") { image_color++ }
            $3 == pid && index($0, "LutinRS verified native RGBA damage redraw") { image_damage++ }
            $3 == pid && index($0, "LutinRS verified native RGBA metadata, discard and on-demand mapping") { image_metadata++ }
            $3 == pid && index($0, "LutinRS verified native packed 10-bit RGBA into caller words") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS Android packed 10-bit conversion refused for this PNG without output") { native_image_packed++ }
            $3 == pid && index($0, "LutinRS verified native RGBA decoding including F16 and direct hardware-buffer output") { native_image_decode++ }
            $3 == pid && index($0, "LutinRS verified native PNG PNG16 JPEG WebP") { native_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sealed PNG codec handoff") { native_sealed_image_encode++ }
            $3 == pid && index($0, "LutinRS verified native sampled and cropped RGBA decode with separate budgets") { native_image_sample++ }
            $3 == pid && index($0, "LutinRS verified native GIF encoded metadata, disjoint source damage, restoration and rewind") { native_image_animation++ }
            $3 == pid && index($0, "LutinRS verified native sRGB Display P3 and extended-linear F16 data spaces") { native_image_srgb++ }
            $3 == pid && index($0, "LutinRS verified direct PNG file decode after atomic publication") { native_image_file++ }
            $3 == pid && index($0, "LutinRS verified native thermal listener lifecycle") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified Android borrowed native thermal threshold snapshot") { thermal_threshold++ }
            $3 == pid && index($0, "LutinRS native thermal thresholds unavailable on the Android device") { thermal_threshold_unavailable++ }
            $3 == pid && index($0, "LutinRS native thermal listener unavailable") { thermal_native++ }
            $3 == pid && index($0, "LutinRS verified scoped multi-worker Android ADPF session") { adpf_group++; adpf_group_created++ }
            $3 == pid && index($0, "LutinRS verified native ADPF worker replacement on one retained session") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS native ADPF worker replacement unavailable") { adpf_retarget++ }
            $3 == pid && index($0, "LutinRS Android multi-worker ADPF unavailable after scoped worker validation") { adpf_group++; adpf_group_unavailable++ }
            $3 == pid && index($0, "LutinRS verified own thread native performance hint session") { performance_hint++; adpf_session_observed++ }
            $3 == pid && index($0, "LutinRS verified structured native ADPF report of measured app work") { adpf_structured++ }
            $3 == pid && index($0, "LutinRS verified native ADPF efficiency preference and default restore") { adpf_efficiency++ }
            $3 == pid && index($0, "LutinRS native ADPF efficiency preference unavailable") { adpf_efficiency_unavailable++ }
            $3 == pid && index($0, "LutinRS structured native ADPF report unavailable") { adpf_structured_unavailable++ }
            $3 == pid && index($0, "LutinRS native performance hint session unavailable") { performance_hint++; adpf_session_unavailable++ }
            $3 == pid && index($0, "LutinRS verified direct Vulkan own queue submission and fence") { vulkan++; vulkan_submitted++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan selected queue family properties with actual submission") { vulkan_properties++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with explicit invalidation") { vk_readback_manual++ }
            $3 == pid && index($0, "LutinRS verified portable Vulkan readback with coherent memory") { vk_readback_coherent++ }
            $3 == pid && index($0, "LutinRS portable Vulkan host-visible readback unavailable") { vk_readback_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native Vulkan timestamp query after its exact fence") { vulkan_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan timestamp not supported on selected queue") { vulkan_no_ticks++ }
            $3 == pid && index($0, "LutinRS native Vulkan graphics queue unavailable") { vulkan++; vulkan_unavailable++ }
            $3 == pid && index($0, "LutinRS verified Vulkan own hardware image binding") { vk_image++ }
            $3 == pid && index($0, "LutinRS Vulkan hardware image extension unavailable") { vk_image++ }
            $3 == pid && index($0, "LutinRS verified direct NDK private local Binder descriptors and bounded byte replies") { binder++ }
            $3 == pid && index($0, "LutinRS verified direct private Binder reply into caller-owned storage") { binder_reply_into++ }
            $3 == pid && index($0, "LutinRS verified independent sealed anonymous memory through two-way private Binder") { binder_sealed_reply++ }
            $3 == pid && index($0, "LutinRS verified bounded native system font catalog, matching and UTF-16 run ownership") { font_match++ }
            $3 == pid && index($0, "LutinRS verified direct NDK synthetic AAC roundtrip") { codec++ }
            $3 == pid && index($0, "LutinRS verified direct native AAC PCM ring feed and backpressure") { pcm_feed++ }
            $3 == pid && index($0, "LutinRS verified user-mediated dialer Intent without launching") { dialer++ }
            $3 == pid && index($0, "LutinRS verified direct NDK own-file AAC MP4 container") { container++ }
            $3 == pid && index($0, "LutinRS verified direct AAC extractor-to-codec transfer") { direct_container++ }
            $3 == pid && index($0, "LutinRS verified native AAC sync seek modes and exact suffix replay") { aac_midstream_seek++ }
            $3 == pid && index($0, "LutinRS verified atomic native AAC container publication and abort") { atomic_container++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer frame ticket") { native_frame++ }
            $3 == pid && index($0, "LutinRS verified delayed native frame and independent immediate lane") { delayed_native_frame++ }
            $3 == pid && index($0, "LutinRS verified native Choreographer refresh cadence and resubscription") { native_refresh++ }
            $3 == pid && index($0, "LutinRS verified native preferred frame deadline timeline") { native_timeline++ }
            $3 == pid && index($0, "LutinRS verified local transactional VoIP account descriptor") { voip++ }
            $3 == pid && index($0, "LutinRS verified local app VoIP attributes") { voip_attr++ }
            $3 == pid && index($0, "LutinRS verified synthetic VoIP Boolean handshake") { voip_ack++ }
            $3 == pid && index($0, "LutinRS verified unprivileged VoIP binding preflight denial") { voip_binding++ }
            $3 == pid && index($0, "LutinRS verified direct NDK hardware buffer") { hardware_buffer++ }
            $3 == pid && index($0, "LutinRS verified native read lock returns only initialized hardware-buffer rows") { hardware_read++ }
            $3 == pid && index($0, "LutinRS verified native exact hardware-buffer allocation support") { hardware_probe++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer allocation support API unavailable") { hardware_probe_unavailable++ }
            $3 == pid && index($0, "LutinRS verified independent native hardware-buffer byte layout") { hardware_layout++ }
            $3 == pid && index($0, "LutinRS native hardware-buffer byte layout unavailable") { hardware_layout_unavailable++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer read after successful native fence status") { hardware_read_fence++ }
            $3 == pid && index($0, "LutinRS verified hardware-buffer write after successful native fence status") { hardware_write_fence++ }
            $3 == pid && index($0, "LutinRS verified direct NDK Looper fd, relative/absolute timer and wake") { native_loop++ }
            $3 == pid && $0 ~ /LutinRS verified timerfd schedule swap preserved Looper registration and cleared old ticks$/ { timer_swap++ }
            $3 == pid && index($0, "LutinRS verified raw timer cancellation preserves exactly one expired tick") { raw_timer_cancel++ }
            $3 == pid && $0 ~ /LutinRS verified AAudio exclusive preference with (exclusive|shared fallback) and subsequent shared default$/ { audio_sharing++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest rearm with fresh owned token") { loop_rearm++ }
            $3 == pid && index($0, "LutinRS verified native Looper interest replacement preserves the original descriptor and pending byte") { loop_replace++ }
            $3 == pid && index($0, "LutinRS verified idle native Looper submillisecond blocking and overflow") { loop_short_wait++ }
            $3 == pid && index($0, "LutinRS verified native thread CPU and bracketed process resource accounting") { native_work_clock++ }
            $3 == pid && index($0, "LutinRS verified bounded own-process descriptor count and cleanup") { native_fd_snapshot++ }
            $3 == pid && index($0, "LutinRS verified own descriptor limits and bounded census against procfs") { native_fd_limits++ }
            $3 == pid && index($0, "LutinRS verified bounded correlation of native boot and monotonic clocks") { native_clock_correlation++ }
            $3 == pid && index($0, "LutinRS verified app-local descriptor transfer and native Looper readiness") { native_fd_channel++ }
            $3 == pid && index($0, "LutinRS verified single descriptor cancellation preserves queued data before close") { fd_wait_cancel++ }
            $3 == pid && index($0, "LutinRS verified cancellable descriptor send preserves signal and exact record") { fd_send_cancel++ }
            $3 == pid && index($0, "LutinRS verified native AVC surface timestamps and app-owned YUV output") { native_avc_surface++ }
            $3 == pid && index($0, "LutinRS verified native codec render-time report and observer retirement") { native_avc_render++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV planes and direct RGBA hardware conversion") { native_yuv_planes++ }
            $3 == pid && index($0, "LutinRS verified owned YUV reader and slot lifecycle") { native_yuv_owner++ }
            $3 == pid && index($0, "LutinRS verified YUV release with a real completed sync-file") { native_yuv_release++ }
            $3 == pid && index($0, "LutinRS verified borrowed native YUV hardware handle") { native_yuv_buffer++ }
            $3 == pid && index($0, "LutinRS verified guarded asynchronous acquisition of own YUV frame") { native_yuv_async++ }
            $3 == pid && index($0, "LutinRS verified async YUV cancellation recycled three leases on a two-slot reader") { native_yuv_cancel++ }
            $3 == pid && index($0, "LutinRS verified YUV buffer eviction after app decoder disconnect") { native_yuv_retired++ }
            $3 == pid && index($0, "LutinRS verified native YUV dataspace before and after mapping") { native_yuv_dataspace++ }
            $3 == pid && index($0, "LutinRS verified native EGL Surface AVC encoding and YUV roundtrip") { native_avc_encode++ }
            $3 == pid && index($0, "LutinRS verified native AVC timestamp from a synthetic audio anchor") { av_clock++ }
            $3 == pid && index($0, "LutinRS verified direct MP4 AVC extractor-to-surface transfer") { native_avc_mp4++ }
            $3 == pid && index($0, "LutinRS verified sealed AVC extent with matching sample bytes, preview, skip and seek") { sealed_avc++ }
            $3 == pid && index($0, "LutinRS verified exact Android-decoded F16 pixels through Vulkan foreign ownership and copy") { f16_gpu_pixels++ }
            $3 == pid && index($0, "LutinRS Vulkan decoder-backed F16 round trip unavailable") { f16_gpu_unavailable++ }
            $3 == pid && index($0, "LutinRS verified native AVC sync seek and clean output after flush") { native_avc_seek++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC MP4 mux and exact extracted samples with 90-degree metadata") { native_avc_mux++ }
            $3 == pid && index($0, "LutinRS verified native atomic AVC AAC MP4 with independent track timestamps and 270-degree video metadata") { native_paired_mux++ }
            $3 == pid && index($0, "LutinRS verified explicit MP4 track end after API gating") { mp4_explicit_end++ }
            $3 == pid && index($0, "LutinRS verified native Looper eventfd worker counts and cancellable batch drain and multi-counter readiness") { native_counter++ }
            $3 == pid && index($0, "LutinRS verified scoped native worker CPU allowance readback and restoration") { native_affinity++ }
            $3 == pid && index($0, "LutinRS verified resource delta for the same native worker") { native_thread_usage++ }
            $3 == pid && index($0, "LutinRS verified native worker CPU observations inside restored single-CPU scope") { native_cpu_scope++ }
            $3 == pid && index($0, "LutinRS verified native app directory watch and rename cookie") { native_directory++ }
            $3 == pid && index($0, "LutinRS verified single-watch multi-target rename after cancellation") { native_multi_target_watch++ }
            $3 == pid && index($0, "LutinRS verified filtered directory watch waits for writer close") { native_filtered_target_watch++ }
            $3 == pid && index($0, "LutinRS verified kernel directory filter keeps close and directory move") { directory_kernel_mask++ }
            $3 == pid && index($0, "LutinRS verified unnamed directory attribute preserves subsequent file close") { directory_self_attr++ }
            $3 == pid && index($0, "LutinRS verified atomic app-file replacement and abort") { native_atomic_file++ }
            $3 == pid && index($0, "LutinRS verified app-stage reservation preserves cursor and published bytes") { native_atomic_reserve++ }
            $3 == pid && index($0, "LutinRS verified native app file and directory descriptor volume accounting") { native_file_volume++ }
            $3 == pid && index($0, "LutinRS verified private file lease contention and stable anchor") { native_app_lease++ }
            $3 == pid && index($0, "LutinRS verified native app pipe staging distinguishes partial progress and EOF") { native_atomic_pipe++ }
            $3 == pid && index($0, "LutinRS verified Looper app pipe hangup still drains staged bytes") { native_pipe_looper++ }
            $3 == pid && index($0, "LutinRS verified direct native app-file range publication and bounded generation staging: Copied") { native_file_range++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Reflinked") { file_actual_reflink++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink staging and isolated append: Copied") { file_clone_copy++ }
            $3 == pid && index($0, "LutinRS verified Android app-file reflink policy refusal without publication") { file_clone_refusal++ }
            $3 == pid && index($0, "LutinRS verified reserved native source range before exact publication") { native_reserved_copy++ }
            $3 == pid && index($0, "LutinRS verified app-file reload after atomic publish notification") { native_atomic_reload++ }
            $3 == pid && index($0, "LutinRS verified native AAudio silence output") { audio++ }
            $3 == pid && index($0, "LutinRS verified native AAudio output-buffer tuning baseline") { audio_tuning++ }
            $3 == pid && index($0, "LutinRS verified AAudio hardware format query separate from app PCM") { audio_hardware++ }
            $3 == pid && index($0, "LutinRS verified bounded AAudio startup reached Started") { audio_started++ }
            $3 == pid && index($0, "LutinRS verified software PCM discard preserves frames after its cutoff and counts applied frames") { pcm_discard_cutoff++ }
            $3 == pid && index($0, "LutinRS verified PCM discard receipt distinguishes applied and acknowledged zero") { pcm_discard_receipt++ }
            $3 == pid && index($0, "LutinRS verified native AAudio control notification on clean retirement") { audio_retired_notice++ }
            $3 == pid && index($0, "LutinRS verified exact native AAudio stereo position mask") { audio_channel_mask++ }
            $3 == pid && index($0, "LutinRS verified native AAudio playback capture opt-out") { audio_capture_optout++ }
            $3 == pid && index($0, "LutinRS verified combined native AAudio output options") { audio_options++ }
            $3 == pid && index($0, "LutinRS verified native AAudio two-phase release and final close") { audio_release++ }
            $3 == pid && index($0, "LutinRS verified app storage capacity") { capacity++ }
            $3 == pid && index($0, "LutinRS verified own display mode") { display++ }
            $3 == pid && index($0, "LutinRS verified Android clock domains") { clocks++ }
            $3 == pid && index($0, "LutinRS verified all three Android clock values against native clock brackets") { clock_native++ }
            $3 == pid && index($0, "LutinRS verified app color contrast") { contrast++ }
            $3 == pid && index($0, "LutinRS verified own app locale query") { app_locale++ }
            $3 == pid && index($0, "LutinRS verified unavailable network-state permission") { network_state++ }
            $3 == pid && index($0, "LutinRS verified Android power sizing") { power++ }
            $3 == pid && index($0, "LutinRS verified Android memory sizing") { memory++ }
            $3 == pid && index($0, "LutinRS verified app-specific external directories") { external++ }
            $3 == pid && index($0, "LutinRS verified passive self-permission query") { permission++ }
                $3 == pid && index($0, "LutinRS verified Context resources") { resources++ }
            $3 == pid && index($0, "LutinRS verified resource metrics and SP conversion") { metrics++ }
            $3 == pid && index($0, "LutinRS verified resource configuration") { configuration++ }
            $3 == pid && index($0, "LutinRS verified app version and target SDK") { version++ }
                $3 == pid && index($0, "LutinRS verified app-private preferences") { prefs++ }
                $3 == pid && index($0, "LutinRS verified parent-checked retained binding") { bound++ }
                $3 == pid && index($0, "LutinRS verified retained class across attachments") { retained++ }
                $3 == pid && index($0, "LutinRS verified Intent extras") { extras++ }
                END { exit !(callbacks == 1 && main == 1 && payload == 1 && received == 1 && receiver_main == 1 && handler == 1 && handler_main == 1 && frame == 1 && frame_main == 1 && main_looper == 1 && worker == 1 && storage == 1 && context == 1 && assets == 1 && asset_names == assets && asset_region == 1 && asset_window_map == asset_region && asset_prefault + asset_prefault_unavailable == asset_window_map && asset_readahead == asset_window_map && asset_buffer == 1 && asset_positional == asset_buffer && asset_stream_stage == asset_positional && asset_vec_positional == asset_positional && asset_cancel_stage == asset_stream_stage && asset_stored_cancel == asset_region && asset_decode == audio_expected && asset_bytes_decode == asset_decode * (actual_api >= 30) && asset_sealed_direct == asset_bytes_decode && asset_binder_relay == asset_sealed_direct && binder_same_thread == asset_binder_relay && asset_png == refresh_expected && native_window == 1 && shared_memory == 1 && shared_snapshot == 1 && snapshot_direct_read == shared_snapshot && snapshot_fd_read == shared_snapshot && kernel_sealed_memory == (actual_api >= 30) && native_sealed_image_encode == kernel_sealed_memory && egl == 1 && egl_interval == egl && gpu_import + gpu_unavailable == 1 && egl_retired_texture == gpu_import && gpu_sync + gpu_sync_unavailable == gpu_import && gpu_wait + gpu_wait_unavailable == gpu_sync && image_queue == 1 && image_latest == 1 && image_color == image_color_expected && image_damage == 1 && image_metadata == 1 && native_image_decode == refresh_expected && native_image_packed == (actual_api >= 33) && native_image_encode == refresh_expected && native_image_sample == refresh_expected && native_image_animation == (actual_api >= 31) && native_image_srgb == refresh_expected && native_image_file == refresh_expected && thermal_native == thermal_expected && thermal_threshold + thermal_threshold_unavailable == thermal_native * (actual_api == 35) && performance_hint == timeline_expected && adpf_group == timeline_expected && adpf_group_created + adpf_group_unavailable == adpf_group && adpf_session_observed + adpf_session_unavailable == performance_hint && adpf_retarget == adpf_group_created * (actual_api >= 34) && adpf_structured + adpf_structured_unavailable == adpf_session_observed * (actual_api >= 35) && adpf_efficiency + adpf_efficiency_unavailable == adpf_session_observed * (actual_api >= 35) && vulkan == 1 && vulkan_submitted + vulkan_unavailable == vulkan && vulkan_properties == vulkan_submitted && vulkan_ticks + vulkan_no_ticks == vulkan_submitted && vk_readback_manual + vk_readback_coherent + vk_readback_unavailable == vulkan_submitted && vk_image == 1 && binder == binder_expected && binder_reply_into == binder && binder_sealed_reply == binder * (actual_api >= 30) && font_match == binder_expected && codec == 1 && pcm_feed == 1 && dialer == 1 && container == audio_expected && direct_container == audio_expected && aac_midstream_seek == direct_container && atomic_container == audio_expected && native_frame == 1 && delayed_native_frame == native_frame * (actual_api >= 29) && native_refresh == refresh_expected && native_timeline == timeline_expected && voip == voip_expected && voip_attr == voip_expected && voip_ack == voip_expected && voip_binding == voip_expected && hardware_buffer == 1 && hardware_read == 1 && hardware_probe + hardware_probe_unavailable == hardware_read && hardware_layout + hardware_layout_unavailable == hardware_read && hardware_read_fence == gpu_sync && hardware_write_fence == gpu_sync && native_loop == 1 && loop_rearm == native_loop && loop_replace == native_loop && loop_short_wait == native_loop && timer_swap == native_loop && raw_timer_cancel == native_loop && native_work_clock == 1 && native_fd_snapshot == native_work_clock && native_fd_limits == native_fd_snapshot && native_clock_correlation == native_work_clock && fd_wait_cancel == native_fd_channel && fd_send_cancel == native_fd_channel && native_fd_channel == 1 && native_avc_surface == 1 && native_avc_render == timeline_expected && native_yuv_planes == 1 && native_yuv_owner == 1 && native_yuv_release == gpu_sync && gpu_sync_merge == gpu_sync && gpu_sync_poll == gpu_sync_merge && gpu_sync_any == gpu_sync_poll && gpu_fence_adopt == gpu_sync_any && gpu_fence_borrowed == gpu_fence_adopt && native_yuv_buffer == 1 && native_yuv_retired == 1 && native_yuv_async == native_yuv_retired && native_yuv_cancel == native_yuv_async && native_yuv_dataspace == image_color_expected && native_avc_encode == 1 && av_clock == 1 && native_avc_mp4 == audio_expected && sealed_avc == native_avc_mp4 * (actual_api >= 30) && f16_gpu_pixels + f16_gpu_unavailable == native_image_encode && native_avc_seek == audio_expected && native_avc_mux == audio_expected && native_paired_mux == audio_expected && mp4_explicit_end == (native_avc_mux + native_paired_mux) * (actual_api >= 30) && native_counter == 1 && native_affinity == native_counter && native_thread_usage == native_affinity && native_cpu_scope == native_thread_usage && native_directory == 1 && native_multi_target_watch == native_directory && native_filtered_target_watch == native_multi_target_watch && directory_kernel_mask == native_directory && directory_self_attr == native_directory && native_atomic_file == 1 && native_atomic_reserve == native_atomic_file && native_file_volume == native_atomic_file && native_app_lease == native_atomic_file && native_atomic_pipe == native_atomic_file && native_pipe_looper == native_atomic_pipe && native_file_range == 1 && file_actual_reflink + file_clone_copy + file_clone_refusal == native_file_range && native_reserved_copy == native_file_range && native_atomic_reload == 1 && audio == audio_expected && audio_started == audio && pcm_discard_cutoff == audio && pcm_discard_receipt == audio && audio_sharing == audio && audio_retired_notice == audio && audio_channel_mask == audio * (actual_api >= 32) && audio_capture_optout == audio * (actual_api >= 29) && audio_options == audio * (actual_api >= 32) && audio_tuning == audio_expected && audio_hardware == audio_expected * (actual_api >= 34) && audio_release == audio_expected * (actual_api >= 30) && capacity == 1 && display == 1 && clocks == 1 && clock_native == clocks && contrast == 1 && app_locale == 1 && network_state == 1 && power == 1 && memory == 1 && external == 1 && permission == 1 && resources == 1 && metrics == 1 && configuration == 1 && version == 1 && prefs == 1 && bound == 1 && retained == 1 && extras == 0 && sensor == 0 && sensor_direct + sensor_direct_unavailable + sensor_direct_refused == sensor && sensor_restart == 0 && sensor_selection == 0 * (actual_api >= 29) && sensor_live_metadata == sensor_selection && sensor_rate == 0 && sensor_accuracy == 0 && latest_motion == sensor_accuracy) }
            ' <<< "$output"; then
                printf '%s\n' "$output" >&2
                printf 'Plain cloud launcher verified in fresh process %s.\n' "$pid"
                return 0
            fi
        fi
        sleep 1
    done
    printf 'Plain cloud launcher diagnostics missing (pid=%s).\n%s\n' "$pid" "$output" >&2
    return 1
}

# Only the disposable fixture is profiled; no system categories are enabled.
# On-device filtering never transfers unrelated trace records to the runner.
check_native_trace() (
    local pid='' tid='' end_tid='' records='' attempt ids=''
    adb_cmd shell am force-stop "$package"
    adb_cmd shell atrace --async_start -a "$package" -b 256 >/dev/null
    trap 'adb_cmd shell atrace --async_stop >/dev/null 2>&1 || true' EXIT
    adb_cmd shell am start -W -n "$launch" >/dev/null
    for (( attempt=0; attempt<20; attempt++ )); do
        pid=$(adb_cmd shell pidof -s "$package" | tr -d '\r' || true)
        if [[ $pid =~ ^[0-9]+$ ]]; then
            ids=$(adb_cmd logcat -d --pid="$pid" -v threadtime -s 'lutinrs-demo:I' '*:S' |
                awk -v pid="$pid" '
                    $3 == pid && index($0, "LutinRS emitted native trace fixture") { begin=$4 }
                    $3 == pid && index($0, "LutinRS finished async native traces") { end=$4 }
                    END { print begin, end }')
            read -r tid end_tid <<< "$ids"
            [[ $tid =~ ^[0-9]+$ && $end_tid =~ ^[0-9]+$ &&
                $tid != "$pid" && $end_tid != "$pid" && $tid != "$end_tid" ]] && break
        fi
        sleep 1
    done
    if (( attempt == 20 )); then
        echo 'Android app trace was not enabled or emission did not finish.' >&2
        return 1
    fi
    records=$(adb_cmd shell "atrace --async_stop | grep -E '^[[:space:]]*[^[:space:]]*-($tid|$end_tid)[[:space:]]+.*tracing_mark_write: (B\|$pid\|lutinrs-fixture-(outer|inner)|E\|$pid|[SF]\|$pid\|lutinrs-fixture-async\|[0-9]+|C\|$pid\|lutinrs-fixture-count\|-?[0-9]+)[[:space:]]*\$'") ||
        { echo 'No trace records found for the disposable fixture workers.' >&2; return 1; }
    trap - EXIT
    awk -v pid="$pid" -v begin="$tid" -v end="$end_tid" '
        NF {
            task = $1
            sub(/^.*-/, "", task)
            split($NF, parts, "[|]")
            if (task == begin) {
                n++
                if (n == 1 && $NF != "B|" pid "|lutinrs-fixture-outer") exit 1
                if (n == 2 && $NF != "B|" pid "|lutinrs-fixture-inner") exit 1
                if ((n == 3 || n == 4) && $NF != "E|" pid) exit 1
                if (n == 5 || n == 6) {
                    if (parts[1] != "S" || parts[4] !~ /^[1-9][0-9]*$/) exit 1
                    started[n-4] = parts[4]
                }
                if (n == 7 && $NF != "C|" pid "|lutinrs-fixture-count|-4294967297") exit 1
                if (n > 7) exit 1
            } else if (task == end) {
                m++
                if (m > 2 || parts[1] != "F") exit 1
                finished[m] = parts[4]
            } else exit 1
        }
        END {
            if (n != 7 || m != 2 || started[1] == started[2] ||
                started[1] != finished[1] || started[2] != finished[2]) exit 1
        }
    ' <<< "$records" || { printf '%s\n' "$records" >&2; return 1; }
    echo 'LutinRS verified app-scoped NDK trace nesting, cross-thread cookies and 64-bit counter'
)

first=$(check_callback '')
check_warm_resume "$first"
second=$(check_callback "$first")
check_activity_replacement "$second"
if [[ $mode == cloud ]]; then
    check_plain_cloud_launch "$second"
    if (( expected_api >= 30 )); then
        # A separate cold launch must keep ordinary shared memory, Binder and
        # unsealed codec paths working with no strict-only success receipts.
        skipped=$(check_callback "$second" true)
        printf 'Baseline and ordinary shared memory verified with simulated strict memfd unavailability (PID %s).\n' "$skipped"
    fi
    if (( expected_api >= 29 )); then check_native_trace; fi
fi
printf 'App context, storage, Intent read and Rust main-thread callback verified after both cold launches (%s, %s).\n' "$first" "$second"
