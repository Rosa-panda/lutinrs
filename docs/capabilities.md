# Target capability checklist

The Android capabilities an ordinary new app commonly uses: whether LutinRS has them, whether they are tested, and which to add first. This is not a spec,
only current state and priority; after adding a capability, change one row.

Statuses:

- **Done, tested**: has runtime evidence, with where it was tested. "Emulator" means receipts from `.github/workflows/android-emulator.yml`
  on an x86_64 API 35 emulator (the `lutinrs_*=verified` / `LutinRS verified ...` markers in `tools/validation/check-*.sh` and `tools/validation/art/check-*.sh`),
  which runs only on PRs; "host" means `cargo test`.
- **Done, not on a device**: the code exists, but has only been compiled or has only a few host tests; no runtime receipt.
- **Missing**: no ready-made entry point (being able to call JNI yourself through `raw::Env` does not count).

**Nothing has been tested on a physical device.** The device range is in the README's Devices section (decided: ships with Android 15 + kernel 6.6+). Layering, naming, errors and the feature plan are in [architecture.md](architecture.md).

Versions and kernel: every row works from the library minimum, Android 15 (API 35) with kernel 6.6; no row needs a newer
Android release (a few details are reported only on API 36+, and the row's docs say which). The "Needs beyond the minimum"
column lists the manifest or runtime permissions, hardware, kernel features or outside services a row needs on top of that;
"—" means nothing. Permissions go in `uses_permission` under `[package.metadata.android]` unless the column says
`cargo lutinrs apk` adds them. A missing device call returns that capability's `DeviceUnsupported { requires }` error.

Priority means "how often an AI building an ordinary new app needs it": P0 almost every app needs it, P1 common, P2 specific kinds of app.

**Local emulator** below means an x86_64 API 35 run of an external Rust app, not a CI receipt.
See [Check a generated UI app](rust-ui.md#check-a-generated-ui-app-on-an-emulator) to repeat the starter and file picker checks.
CI also builds a UI-only starter with `cargo lutinrs apk`, opens its result Activity, taps the named Start button and verifies the worker result in Android's view tree.

## UI and interaction

| Capability | Status | Entry points | Needs beyond the minimum | Evidence | Priority |
|---|---|---|---|---|---|
| Declarative UI, buttons, lists, canvas | Done, tested in part | `ui::App` `ui::Node` `ui_app!` | — | Local emulator: unmodified starter buttons, progress, cancellation, restart and result text in Android's view tree. This run did not exercise lists or canvas | P0 |
| Named clicks and editor submission | Done, tested | `ui::App::clicked` `ui::Id` `ui::App::click` `ui::Node::search_action` | — | Generated app: no permission or extra feature. Host: original integers and callback results. Local emulator: 14 actions via touch, Enter, debug tap and submit, including a switch, indexed names and integer IDs up to 2147483647; one callback per action | P0 |
| Text input, keyboard types | Done, tested in part | `ui::Node::edit` `ui::Node::input_type` | — | Local emulator: plain editor, submit action, Chinese and emoji retained across redraws and both pickers; not the IME layout | P0 |
| Lifecycle, configuration changes (rotation, locale) | Done, tested (native entry point) | `ui::App::pause` `ui::App::configuration_changed` `native::NativeActivityHandler` | — | Emulator: `check-native-core-emulator.sh` (launch, exit code, saved state), `check-emulator-callback.sh` (Activity replacement) | P0 |
| Back key, predictive back | Done, tested (lower layer) | `ui::App::back` `raw::android::AppBackRegistration` | — (`cargo lutinrs apk` sets `enableOnBackInvokedCallback`) | Emulator: `art/check-predictive-gesture.sh` | P0 |
| Edge-to-edge, system bar insets (target 35 enforces edge-to-edge) | Done, tested (reading) | `ui` root node avoids them automatically; `raw` reads WindowInsets | — | Emulator: `lutinrs_borrowed_window_insets` | P0 |
| Dark mode | Done, not on a device | `ui::Ui::is_night_mode_active` | — | None | P1 |
| Font scaling, dp/sp | Done, not on a device | `ui::Ui::font_scale` `ui::Ui::sp_to_dp` | — | None | P1 |
| Localization (app language, string resources) | Done, tested (reading) | `raw::Env::app_selected_locales` `raw::Env::app_string_resource` | — | Emulator: runnable receipt | P1 |
| Accessibility (content descriptions) | Done, not on a device | `ui::Node::description` | — | None; TalkBack not tested | P1 |
| Haptic feedback | Done, tested | `ui::Ui::perform_haptic_feedback` | — | Local emulator: LongPress returned true, false, true as the Activity's view was disabled for haptics and restored. No change to system settings | P2 |
| Home screen widgets, shortcuts, Quick Settings tiles | Missing | — | — | — | P2 |
| WebView | Missing | — | — | — | P1 |
| Maps | Missing (needs a third-party SDK) | — | A third-party SDK | — | P2 |

## Permissions, notifications, background

| Capability | Status | Entry points | Needs beyond the minimum | Evidence | Priority |
|---|---|---|---|---|---|
| Runtime permissions | Done, tested | `ui::Ui::request_permissions` `ui::App::request_permissions_result` `raw::Env::self_permission` | The permission itself, listed in `uses_permission` | Local emulator: one request for notifications and camera presented two system pages, then one callback in request order with distinct decisions; lower layer: `lutinrs_permission_full_code`, photo permission receipt | P0 |
| Notifications (post, replace, cancel, tap) | Done, tested in part | `ui::Ui::notify` `ui::Ui::notification_manager` `ui::NotificationManager::cancel` | `POST_NOTIFICATIONS`, runtime grant | Local emulator: `NotificationsOff` and `ChannelOff` distinguished; after grant one active system record, same-ID replacement then removal. Tap tested only at the lower layer: `art/check-notification-ledger.sh` | P0 |
| Background thread tasks, progress, cancellation | Done, tested | `task::Task` `ui::App::wake` | — | Host: `src/task.rs`. Local emulator: canceled, started again, completed with 664579 primes; another run survived Home and return | P0 |
| Foreground service | Done, tested | `ui::Ui::start_foreground_service` `ui::foreground::Session` | `foreground_services = [...]` in `[package.metadata.android]`; `cargo lutinrs apk` adds `FOREGROUND_SERVICE`, the per-type permission and `POST_NOTIFICATIONS` (runtime grant to show the notification) | Local emulator: UI-only dataSync worker entered foreground once and stopped. Separate duplicate-start check returned `ServiceRunning` without a second worker | P1 |
| Scheduled jobs (WorkManager / JobScheduler equivalent) | Missing (can only query the pending reason of an existing job) | `raw::Env::app_job_pending_reason` | — | — | P1 |
| Alarms, exact timing (AlarmManager) | Missing | — | When built: `SCHEDULE_EXACT_ALARM` (special access) or `USE_EXACT_ALARM` for exact alarms | — | P1 |
| Start on boot (BOOT_COMPLETED) | Missing (a receiver can be declared yourself with `manifest_class`) | — | `RECEIVE_BOOT_COMPLETED` and your own receiver | — | P2 |
| Push (FCM) | Missing (depends on Google Play services) | — | Google Play services on the device | — | P2 |

## Files, storage, sharing

| Capability | Status | Entry points | Needs beyond the minimum | Evidence | Priority |
|---|---|---|---|---|---|
| Pick a file, open a document, document tree | Done, tested | `ui::Ui::open_document` `ui::App::document` `raw::Env::stage_selected_document` `raw::android::DocumentStage` | — | Local emulator: file picker and Photo Picker, cancel and reopen each, four requests and four callbacks; both workers read a 67,246-byte PNG without storage permissions. Tree: `art/check-system-document-tree.sh`, `art/check-persisted-document.sh` | P0 |
| Save as (ACTION_CREATE_DOCUMENT) | Done, tested | `ui::Ui::create_document_from_file` `ui::UiError` `ui::App::document` | — | Generated app: no destination storage permission, no extra feature. Local emulator: missing and non-regular sources, invalid MIME and name, pending request, cancel and reopen; same-file overwrite in DocumentsUI preserved all 175,000 bytes; separate retry exported 723,922 bytes identical to the staged file. Lower layer: `lutinrs_document_file_range_save` | P0 |
| System photo picker (Photo Picker) | Done, tested (single selection) | `ui::Ui::pick_images` `ui::VisualMediaType` `ui::App::document` | — | Emulator (local API 35 x86_64, external app, not a CI receipt): image, video and image-and-video filters; cancel and reopen; a second request while one is pending; restart recovery | P0 |
| Ordered multiple selection (Photo Picker) | Done, tested | `ui::Ui::pick_multiple_images` `ui::App::media_picked` `ui::MediaPickerEvent` `ui::PickedMedia::open` | — | Emulator (local API 35 x86_64, new app without default features, not a CI receipt): device limit 100; 1 and 101 rejected at once with `InvalidMediaLimit` without taking the request; cancel and reopen; one item still arrives in `media_picked`; three mixed items read in selection order; `open` on the main thread refused with `WouldBlock` | P1 |
| Gallery reading, partial access, thumbnails, save to gallery | Done, tested | `raw::Env::visible_visual_media_page` `raw::Env::publish_gallery_image` | `READ_MEDIA_IMAGES` / `READ_MEDIA_VIDEO`, or `READ_MEDIA_VISUAL_USER_SELECTED` for partial access, runtime grant; saving to the gallery needs none | Emulator: `art/check-photo-reselection.sh`, `art/check-photo-owner.sh`, `art/check-gallery-sharesheet.sh` | P1 |
| Private files, atomic save | Done, tested | `ui::Ui::files_dir` `native::AtomicFile` | — | Emulator: runnable atomic publish receipt | P0 |
| Key-value preferences | Done, tested | `ui::Ui::shared_preferences` `raw::android::SharedPreferences` | — | Local emulator: edit, apply, force-stop and read back in a fresh process | P0 |
| Database | Missing (crates such as rusqlite can be used directly) | — | — | — | P1 |
| Clipboard | Done, tested | `ui::Ui::set_primary_clip` `ui::Ui::primary_clip_text` | —; reading works only while the app has focus | Local emulator: round-trip, oversized transaction rejected with no pending JNI exception, then successful reuse | P0 |
| Share out | Done, tested (images); text not tested | `ui::Ui::send_text` `raw::Env::publish_gallery_image` | — | Emulator: `art/check-gallery-sharesheet.sh` | P0 |
| Receive shares, text selection menu | Done, tested (images) | `ui::Ui::process_text_intent` `raw::android::IncomingImageShare` | An intent filter for `ACTION_SEND` / `ACTION_PROCESS_TEXT` in the manifest | Emulator: `lutinrs_incoming_image_result` | P1 |
| Open other apps, deep links, reading the Intent | Partial: can read the Intent and open files with another app; no https app link declaration | `raw::Env::activity_intent` `ui::Ui::view_file` | —; `external_storage_directory` needs `MANAGE_EXTERNAL_STORAGE` (special access page) | Emulator: runnable Intent receipt | P1 |

## Network

| Capability | Status | Entry points | Needs beyond the minimum | Evidence | Priority |
|---|---|---|---|---|---|
| Network state, changes | Done, tested (lower layer) | `network::active_network` `network::register_default_network_callback` | `ACCESS_NETWORK_STATE`; Wi-Fi details also `ACCESS_WIFI_STATE` | Emulator: `art/check-network-delivery.sh` | P0 |
| General HTTP client (any method, request headers, auth, uploads and downloads) | HTTPS, and `http://` where the app's network security config allows cleartext. HTTP/2 over TLS (ALPN) or HTTP/1.1 keep-alive, one process-wide pool (4 idle per origin, 16 in all, 60 s). Automatic gzip/deflate decoding, optional `CookieJar` (RFC 6265, savable as text), a broken GET download resumed with `Range` + `If-Range` (up to 8 times, each after new progress). Total timeout (15 s default for in-memory `send`, none for streams) plus a 30 s idle timeout. Bearer/basic auth, JSON/form, fixed or chunked reader uploads without replay, bounded replies, separate trailers, redirects (Authorization, Cookie, Proxy-Authorization and Host stripped across origins). Atomic app file replacement for complete non-HEAD 200 only; arbitrary writers cannot roll back. Not done: system proxy, one HTTP/2 connection shared by concurrent requests, brotli/zstd | `network::HttpRequest` `network::HttpResponse` `network::HttpRequest::send_from` `network::HttpRequest::send_to` `network::HttpRequest::download_to_file` | `INTERNET` | Host tests: request and response framing, trailers, upload lengths, redirect decisions, writer failures and paused clock. Local emulator: GET, JSON POST, 404, cross-origin Authorization removal, slow response deadline, fixed and chunked uploads, cancellation, small atomic replacement and non-200 preservation. API 35 emulator with the current client: 219 MB HTTPS download (matching SHA-256), resume after server resets, a 10 s network loss and one corrupted TLS record, a clean error after a 50 s loss, HTTP/2, reuse, gzip, the cleartext rule, 3 MiB fixed and chunked uploads. API 37 arm64 phone: HTTP/2, reuse, gzip, uploads, a 16 MB HTTPS download and a 100 MB one resumed after three server resets. Host tests now also cover HTTP/2 framing, HPACK, flow control, pooling decisions, stale-connection retry, gzip, cookies, resume and restart | P0 |
| TLS | Done, not on a device | `tls::connect` `tls::accept` | `INTERNET` | Host: 3 tests in `src/tls` (including UnexpectedEof when close_notify is missing) | P1 |
| Network diagnostics, VPN, packet capture, root | Done, tested | `native::net_probe` `native::tun_relay` `ui::Ui::start_vpn` `native::root` | `INTERNET`. VPN: `vpn = true` in `[package.metadata.android]` (`cargo lutinrs apk` declares the service with `BIND_VPN_SERVICE` and `FOREGROUND_SERVICE_SYSTEM_EXEMPTED`) and the user's consent dialog. Root: a rooted device (`su`) and a kernel with NFQUEUE (`CONFIG_NETFILTER_NETLINK_QUEUE`) and `iptables` | API 35 emulator: UDP receipt; through the `lutinrs-nettools` app, another app's 100 MB download crossed the VPN intact and the tunnel and service were gone after stop; NFQUEUE held, released and timed out ICMP packets, and its rules went away when the app was killed | P2 |
| VPN DNS through the tunnel | Done, tested | `ui::VpnOptions::TUNNEL_DNS` `ui::vpn::tunnel_dns_target` `ui::TunnelNetwork::upstream_dns` | Same as VPN | API 35 emulator: A and AAAA lookups by another app answered through the tunnel | P2 |

## Media and hardware

| Capability | Status | Entry points | Needs beyond the minimum | Evidence | Priority |
|---|---|---|---|---|---|
| Image decoding, encoding, display | Done, tested | `native::ImageDecoder` `ui::Bitmap` | — | Emulator: runnable PNG/JPEG/WebP/GIF receipt | P0 |
| Audio playback (PCM) | Done, tested | `audio::open_output` `audio::play_pcm16` | — | Emulator: runnable AAudio receipt; host: `src/audio` | P1 |
| Play ordinary media files (MP3, MP4, etc.) | Missing: no all-in-one player; AAC, AVC and HEVC Main SDR decoding exist (rows below) | — | — | — | P1 |
| Audio recording | Done, not on a device | `audio::AudioInputStream` | `RECORD_AUDIO`, runtime grant | None | P1 |
| Audio focus, call routing | Done, tested | `raw::android::AudioFocusRequest` | Call routing: `MODIFY_AUDIO_SETTINGS` | Emulator: `art/check-live-audio-focus.sh` | P1 |
| Video input: inspect, preview, scrub, join AVC and HEVC clips | Done, tested (local, not CI) | `native::video_clip_window` `native::VideoPreview` `native::VideoSequence` | — | Emulator (local API 35, by the local AI): HEVC Main 8-bit with B-frames, seeks, HEVC+AVC+HEVC timeline exported to AVC; Main10/PQ refused. SDR, CPU-readable 8-bit YUV, at most 4096 per side; no HDR mapping | P1 |
| Audio decoding, MP4 assembly and remuxing | Done, tested (AAC; output and remuxing AVC only) | `native::decode_aac_pcm16` `native::AvcMp4Muxer` `native::remux_avc_with_aac` | — | Emulator: runnable receipt | P2 |
| Subtitles: SRT read/write, cue timing, RGBA overlay | Done, tested | `native::parse_srt` `native::write_srt` `native::SubtitleCue` `native::overlay_rgba` | — | Host: `src/native/subtitles.rs` tests; emulator (local API 35, external app): burned-in cues across segments | P2 |
| Subtitle preview over video | Done, tested | `ui::SubtitleOverlay` | — | Emulator (local API 35, external app): overlapping cues, seek back, preview through the UI | P2 |
| Camera recording | Done, not on a device | `native::CameraRecording` | `CAMERA`, runtime grant, and a camera | None (the emulator tests only metadata) | P1 |
| Taking photos, preview | Missing | — | When built: `CAMERA`, runtime grant | — | P1 |
| Camera metadata | Done, tested | `native::CameraMetadataRef` | A camera; no permission | Emulator: `lutinrs_camera_*` | P2 |
| Sensors | Done, tested | `native::SensorManager` | The sensor hardware; sampling faster than 5 ms is refused, so no `HIGH_SAMPLING_RATE_SENSORS` | Emulator: `art/check-proximity.sh`, runnable motion receipt | P2 |
| Location | Missing | — | When built: `ACCESS_COARSE_LOCATION` / `ACCESS_FINE_LOCATION`, runtime grant | — | P1 |
| Biometrics | Missing | — | When built: `USE_BIOMETRIC` and enrolled biometrics | — | P1 |
| Bluetooth, NFC, USB | Missing | — | When built: `BLUETOOTH_SCAN` / `BLUETOOTH_CONNECT` (runtime grant), `NFC`, and the hardware | — | P2 |
| Telephony, VoIP | Done, tested | `telecom` `raw::android::VoipEndpointList` | `MANAGE_OWN_CALLS`; `cargo lutinrs` declares the connection service with `BIND_TELECOM_CONNECTION_SERVICE` | Emulator: `art/check-voip-endpoints.sh`, `art/check-binding-probe.sh` | P2 |
| EGL, Vulkan, full-window custom drawing | Done, tested | `native::NativeActivityHandler` `native::NativeVulkanInstance` | A GPU; Vulkan paths need Vulkan 1.1, and some formats depend on the GPU (`native::VulkanError` says what is missing) | Emulator: runnable receipt | P2 |
| Thermal, performance hints | Done, tested | `native::NativeThermalMonitor` `native::PerformanceHintSession` | Thermal: —. Performance hints: a power HAL that offers hint sessions, otherwise `native::PerformanceHintError` returns `Unavailable` | Emulator: `art/check-thermal-callback.sh`, ADPF receipt | P2 |

## Build and release

| Capability | Status | Entry points | Needs beyond the minimum | Evidence | Priority |
|---|---|---|---|---|---|
| Debug package with the result-aware Activity | Done, tested | `cargo lutinrs apk` | — | CI: install and run the UI starter with its result Activity; local emulator: update, permission and document results, API 26 packaging refusal | P0 |
| Release package, developer's own key, not debuggable | Done, not on a device | `cargo lutinrs apk --release` | The developer's own signing key | Host: two arm64-v8a APKs with isolated test keys; `aapt` checked manifest and `apksigner` verified final signer | P0 |
| Backup on or off | Done, not on a device | `allow_backup` under `[package.metadata.android]` | — | Host: `allow_backup_is_written_only_when_set`; inspected default and explicit false in packaged manifests, no restore test | P1 |

## Out of scope

- In-app updates, in-app purchases: Google Play proprietary libraries; not done.
- App store publishing, creating and keeping the signing key: handled by the developer (`--release` only uses the key).

## Gaps to fill first (P0)

1. Extend the generated UI starter CI check to cover runtime permissions, notification records, file picker and Photo Picker. These have local receipts only.
2. Physical-device evidence: only the HTTP client and the reflink fallback so far (one API 37 arm64 phone).

## Community crate comparison

| crate | Coverage | Relation to LutinRS |
|---|---|---|
| [ndk](https://docs.rs/ndk) / ndk-sys 0.9 | NDK C API bindings: asset, audio, media, hardware_buffer, looper, native_window, bitmap, font, sync, etc. | Same layer; LutinRS does not depend on it, it declares its own and checks them against the NDK headers |
| [android-activity](https://docs.rs/android-activity) 0.6 | NativeActivity / GameActivity glue, lifecycle, input, main loop (used by winit) | LutinRS has its own `ui_app!` / `rust_native_activity!` entry points; `examples/runnable` shows coexisting with it |
| [jni](https://docs.rs/jni) 0.22 | General JNI bindings; calling Java means writing class names and signatures yourself | LutinRS's `raw` implements JNI itself; the `runtime` feature keeps a jni-rs adapter for comparison |
| Robius: robius-open, robius-authentication, robius-directories, robius-android-env | Small cross-platform features: open a URI, biometrics (BiometricPrompt on Android), app directories, get the JavaVM | Covers biometrics, which LutinRS lacks; granularity is single-feature and cross-platform, with no UI and no background services |

Conclusion: community crates each handle one layer or one feature; none covers the whole set of "UI + permissions + notifications + files + background + network".
LutinRS's gaps (location, biometrics) can be filled by following Robius's approach.
