# LutinRS

A general-purpose Android library for AI assistants to call: write the whole app
in Rust (UI, background tasks, file picking, permissions, foreground services,
VPN, audio, video, sensors, networking) and reuse it instead of rewriting the
platform layer. No Java, Kotlin or XML layouts. The crate is
`lutin-android-bridge`, imported as `lutin_android_bridge`.

Target devices (decided, see README): shipped with Android 15 (API 35) and kernel
6.6+. No fallback paths for older devices. [llms.txt](llms.txt) is the short
index; [docs/capabilities.md](docs/capabilities.md) says what is tested.

This library is not in your training data. **Look items up before writing code;
do not guess names, and do not read the source or `docs/` end to end.**

## Three steps to a running app

```sh
cargo lutinrs new my-app -o ../my-app   # run here; a UI with a background task
cd ../my-app && cargo check             # edit src/lib.rs; the host check is fastest
cargo lutinrs apk                       # build and sign; the last line is the APK path
```

`cargo lutinrs apk --release` signs with the developer's own keystore and is not
debuggable; docs/rust-ui.md says where the keystore is given. Only the last step
reads that keystore; cargo-apk and build scripts get the debug key instead.

Missing tools are named together with the command that installs them. For an
emulator add `--target x86_64-linux-android`. Install with `adb install -r <APK>`.

## Operate the running app

Every debug build can be read and used from the computer, with no code in the app.
Prefer this over screenshots and coordinates:

```sh
cargo lutinrs ui start com.example.app      # then, with one app running:
cargo lutinrs ui screen                     # the whole page as text, with control names
cargo lutinrs ui tap save                   # by name, or by the text it shows
cargo lutinrs ui type host example.com
cargo lutinrs ui wait 10 "Done"
```

`cargo lutinrs mcp` serves the same operations as MCP tools. `cargo lutinrs ui --help`
lists all of them, also those for system dialogs. Give controls named IDs
(`Id::new("save")`): the names are what you use here.

## Look things up

```sh
cargo api cancelable task          # by purpose
cargo api ui::Ui::open_document    # one item: signature, requirements, example
cargo api pick photos, ui::Ui::toast, UiError   # several at once, one run
cargo api                          # modules; --all prints everything, for grep
```

Look up everything a change needs in one call: separate lookups with commas, or
list item names (`cargo api ui::Ui::toast UiError "pick a file"`). The source is
read once, shared parts print once, and the whole stays under about 24,000
characters; a shortened item is named at the end, to look up alone.

Works here and in generated applications, always from the current source. "No
item is named for ..." usually means the library does not have it: use std or
another crate.

## What to use

| Task | Items | Note |
|---|---|---|
| Build a UI, handle lifecycle | `ui::App` `ui::Node` `ui::Ui` `ui_app!` | state lives in your struct, `view()` describes it |
| Handle a button click, tap or editor submission | `ui::App::clicked` `ui::Id` `ui::Node::button` `ui::Node::search_action` | use a named ID; the default forwards to `click(i32)`, plain integers still go to `click` directly |
| Background work: start a task with progress | `task::Task` `task::Task::spawn` `ui::App::wake` | in `wake`, use `Task::take(&mut slot)` for the result or `task.progress()` while running |
| Cancel a running task | `task::Task::cancel` `task::TaskContext::canceled` `task::Task::cancel_requested` | check `ctx.canceled()` in the worker; keep the handle until the result arrives |
| Long scrolling list | `ui::Node::list` `ui::App::row` | never inside another scroll |
| Partial list refresh, update visible rows | `ui::Ui::list_changed` `ui::App::row` | pass the current row count even if unchanged |
| Draw a chart, align axis labels | `ui::Node::canvas` `ui::Canvas::polyline` `ui::Canvas::text_aligned` | give the canvas a height and an ID; text uses a baseline |
| Update a live chart or dynamic canvas | `ui::Ui::set_canvas` `ui::Node::canvas` | for a canvas in `view()`, not an icon or a recycled list row |
| Text input, search box | `ui::Node::edit` `ui::Ui::read` `ui::Node::search_action` | use `ui::Node::on_edit` for live filtering |
| URL, numeric or plain text keyboard | `ui::Node::input_type` `ui::InputType` | keyboard hint only; validate submitted text |
| Highlight part of a text label | `ui::Node::rich` `ui::Span::background` `ui::Span::color` | style each run separately |
| Click a button inside a recycled row | `ui::Node::row_action` `ui::App::row_click` | use a fixed action ID; the index is resolved on tap |
| Back key, pages inside the app | `ui::App::back` `ui::Node::key` `ui::Ui::forget_page` | a different root `key` per page; scroll positions and drafts come back with it |
| Choose a photo or video from the gallery, Android Photo Picker | `ui::Ui::pick_images` `ui::VisualMediaType` `ui::App::document` | single selection, no storage permission; handle `ui::UiError` before waiting for a result |
| Pick multiple photos or videos in order, batch import | `ui::Ui::pick_multiple_images` `ui::App::media_picked` `ui::PickedMedia::open` | no storage permission; open each item on a worker, even if only one was selected |
| Pick a file, choose and read a document with the system file picker | `ui::Ui::open_document` `ui::App::document` `native::DocumentImport` | no storage permission; may be a pipe, read it on a worker |
| Export, save a file where the user wants | `ui::Ui::create_document_from_file` `ui::App::document` | concrete MIME and file name, not a path; `Ok(())` starts the picker, notifies via `document`; outside `files_dir()` needs space for a private copy |
| Save app data, private directory | `ui::Ui::files_dir` `native::AtomicFile` | `begin_with` + `StageSource` copies a file, range or asset |
| Request runtime permissions, e.g. for notifications | `ui::Ui::request_permissions` `ui::App::request_permissions_result` | declare them in Cargo.toml too |
| Show an image | `ui::Bitmap` `ui::Node::image` | |
| Decode an image, thumbnail | `native::ImageDecoder::new` `native::ImageDecodeOptions` | bytes, `&mut Asset` or `&mut File` |
| Copy, paste, share text with another app | `ui::Ui::set_primary_clip` `ui::Ui::primary_clip_text` `ui::Ui::send_text` | for user actions; check the `Result` of `set_primary_clip` |
| Today's date, local time of a file, time zone offset | `native::LocalTime` | std only has UTC seconds |
| Remember a small setting | `ui::Ui::shared_preferences` `raw::android::SharedPreferences` | `edit()`, `put_*`, then `apply()` |
| Post a notification, from a worker or while off screen | `ui::Ui::notify` `ui::Ui::notification_manager` | `POST_NOTIFICATIONS`, declared and requested |
| Stop Android 15 from cutting off the previous app's connections, keep the app behind visible | `ui::Ui::set_translucent` | in `App::resume`, while the other app waits for an answer here |
| Vibrate on touch, keep the screen on, own version | `ui::Ui::perform_haptic_feedback` `ui::Ui::set_keep_screen_on` `ui::Ui::app_info` | |
| Keep working off screen, foreground service, notification | `ui::Ui::start_foreground_service` `ui::foreground::Session` | `foreground_services = [..]` |
| Record audio, microphone | `audio::AudioInputStream` | `RECORD_AUDIO` |
| Play sound | `audio::open_output` | you produce the PCM |
| Preview an audio selection | `audio::play_pcm16` | worker thread; pass only the selected interleaved frames; stop on pause |
| Read or write PCM16 WAV | `audio::WavPcm16::read` `audio::write_wav_pcm16` | worker thread; set a byte budget including metadata; no seek required |
| Update a live image or a video preview | `ui::Ui::set_image` `ui::Bitmap::from_rgba` | keep the current picture in app state; use a mounted image with its own ID |
| Draw a waveform | `audio::WaveformIndex` `ui::Canvas::line` | index once on a worker; query visible peaks with the original full sample buffer |
| Mix tracks, balance, fade or resample audio | `audio::mix_stereo_pcm16` `audio::PcmLayer` | pass full source slices; start, offset, length and fades are output frames |
| Stream a long mix to playback, WAV or AAC | `audio::play_pcm16_stream` `audio::write_wav_pcm16_stream` `native::encode_aac_m4a_stream` | render consecutive zeroed blocks on the caller thread; pass the frame index plus selection start to `audio::mix_stereo_pcm16` |
| Import AAC from MP4 or M4A | `native::decode_aac_pcm16` | feature `media-codec`; regular file, independent output byte budget, worker thread |
| Export PCM16 to M4A | `native::encode_aac_m4a` | feature `media-codec`; empty read/write file on a worker |
| Inspect MP4 video or put H.264 / H.265 on a timeline | `native::video_clip_window` `native::VideoCodec` | feature `media-codec`, first video track, coded duration, rotation and absolute visible interval; does not test decoder availability |
| Find an H.264 sync sample for an AVC-only copy | `native::avc_clip_window` `native::avc_sync_before` | feature `media-codec`, first AVC track; use absolute timestamps |
| Preview, scrub or get a thumbnail from AVC or HEVC video | `native::VideoPreview` `native::VideoPreviewFrame` | feature `media-codec`, reuse one worker and decoder; SDR, CPU-readable 8-bit YUV required |
| Fit or crossfade video frames | `native::fit_rgba` `native::blend_rgba` | tightly packed premultiplied RGBA8; use a worker |
| Import, trim or export SRT subtitles | `native::parse_srt` `native::SubtitleCue::clipped` `native::write_srt` | UTF-8, half-open microsecond ranges; clip before exporting a selection |
| Burn subtitles into video or preview frames | `ui::SubtitleOverlay` `ui::SubtitleOverlay::draw` | one per `ui_app!` worker, draw after the image at the same timeline timestamp |
| Render Unicode text to a transparent bitmap | `raw::Env::caption_rgba` `raw::android::CaptionStyle` | Android font shaping and line wrapping, premultiplied RGBA8 |
| Overlay a caption or watermark | `native::overlay_rgba` | premultiplied packed RGBA8; signed top-left in destination pixels |
| Call platform APIs on a UI app worker | `raw::android::with_ui_env` | after `ui_app!` startup; no Activity or main-thread dispatch |
| Join H.264 and H.265 clips at arbitrary cuts | `native::VideoSequence` `native::VideoSegment` | feature `media-codec`, draw a common timeline to a fixed-size RGBA canvas |
| Join H.264 clips from the first AVC track, skipping other video codecs | `native::AvcSequence` `native::AvcPreview` | feature `media-codec`, AVC-only selection; `VideoSequence` uses the first video track and errors if unsupported |
| Render RGBA frames to silent MP4 | `native::encode_rgba_avc` `native::RgbaAvcConfig` | feature `media-codec`, worker without a current EGL context |
| Cut MP4 and replace the audio track | `native::remux_avc_with_aac` | feature `media-codec`, strictly ordered AVC starting at a sync frame and AAC covering the cut from zero, including decoder preroll |
| Pan or zoom a time axis | `ui::TimelineViewport` `ui::Node::pointer` | use frame boundaries and the same units for pointer coordinates and width |
| Undo and redo | `history::EditHistory` | commit small immutable snapshots; share large assets separately |
| Record video, camera | `native::CameraRecording` | features `media-codec` and `camera`, `CAMERA` |
| Encode audio or video, write MP4 | `native::AvcMp4Muxer` `native::AacMp4Muxer` | feature `media-codec` |
| Scan directories, find duplicate files | `native::inventory_files` `native::analyze_files` | |
| Manage all shared storage | `ui::Ui::external_storage_directory` `ui::Ui::request_manage_external_storage` | `MANAGE_EXTERNAL_STORAGE`; the user allows it in system settings |
| Open a file in another app | `ui::Ui::view_file` | |
| Installed apps and icons | `ui::Ui::installed_applications` `ui::Node::app_icon` | `query_all_packages = true` |
| Current network and Wi-Fi changes | `network::active_network` `network::register_default_network_callback` | `ACCESS_NETWORK_STATE`, optionally `ACCESS_WIFI_STATE` |
| Which interface is the hotspot, USB or Bluetooth tethering | `network::shared_interfaces` | no permission; empty when off |
| List local interfaces, IP prefixes and MTU | `native::network_interfaces` `native::NetworkInterface` | feature `net-tools`, worker thread |
| Device, mobile and own-app traffic counters and rates | `network::traffic` `network::TrafficSnapshot::delta_since` | `None` is not zero; compare consecutive readings |
| Call an HTTP(S) API: any method, headers, bearer or basic auth, JSON or form body, redirects, cookies | `network::HttpRequest` `network::HttpResponse` `network::CookieJar` | on a worker, `INTERNET`; every status is a response; HTTP/2, connection reuse and gzip are on by default; `max_response_bytes`, `timeout`, `idle_timeout`, `redirects`, `cookie_jar` |
| Upload a file or reader over HTTPS | `network::HttpRequest::send_from` | worker, `INTERNET`; `Some(bytes)` for a fixed length or `None` for chunked; no stream replay on redirects |
| Download a file over HTTP(S), any size | `network::HttpRequest::download_to_file` `network::HttpRequest::send_to` | worker, `INTERNET`; resumes after a network drop when the server sends `ETag` or `Last-Modified`; no total limit, 30 s idle limit; atomic replacement only for a complete non-HEAD 200; `send_to` writes any status to a writer without rollback |
| Quick HTTPS POST with a 1 MiB reply | `network::post_https` `network::PostResponse` | any media type, no custom headers; use `HttpRequest` when you need them |
| Review and edit request and response bodies between two local apps | `native::body_review::ReviewDesk` `native::body_review::review` | Android/Linux, pairing code, client calls on a worker |
| Ask before allowing a local VPN connection | `native::tun_relay::Route::ask` `native::tun_relay::PendingRoute` | inside `RelayHost::route`, return promptly and answer once |
| Let the user decide first, then block, relay or handle the connection yourself | `native::tun_relay::Route::ask_with` | as `ask`, with the route used when allowed |
| Handle an app's TCP connection in process, man-in-the-middle proxy, rewrite bytes | `native::tun_relay::Route::serve` `native::tun_relay::ServedConnection` | the connection arrives as a Unix stream on your worker |
| Handle an app's UDP flow in process, local DNS or QUIC server, UDP proxy | `native::tun_relay::Route::serve_datagrams` | one `read` or `write` per datagram; close it to make the port unreachable |
| Run your own TLS 1.3 handshake, QUIC or DTLS: sign as the server, verify the server's certificate and signature | `tls::Identity::sign` `tls::ServerProof::verify` | worker thread; trust and host name as in `tls::connect` |
| TLS client or server over any socket, SNI, ALPN | `tls::connect` `tls::accept` `tls::TlsStream` | worker thread; platform TLS; `read` gives 0 only after `close_notify`, a bare EOF is `UnexpectedEof` |
| Create a debugging CA and sign host certificates, decrypt HTTPS | `tls::Authority` `tls::Identity` | the user installs the CA; apps must trust user certificates |
| Plain blocking TCP connection that bypasses the VPN | `native::net_probe::Probe::connect_tcp` | feature `net-tools`, `INTERNET` |
| Send text to another app for editing and get it back | `ui::Ui::edit_text_in` `ui::App::text_edited` | result arrives in `text_edited` |
| Appear in the text selection menu, edit another app's text | `ui::Ui::process_text_intent` `ui::Ui::set_process_text_result` | `process_text = "menu label"` |
| Open a system settings page | `ui::Ui::start_activity` | |
| Server certificate chain, peer IP, resolution, TCP connect and TLS handshake timings | `network::inspect_tls` `network::TlsReport` | one connection on a worker thread, `INTERNET` |
| HTTPS response status and download rate | `network::check_https` `network::WebMode` `network::WebReport` | one GET on a worker; pass `ctx.cancel_flag()`, `INTERNET` |
| International domain names, IDN, parse HTTPS authority | `network::ascii_host` `network::ascii_https_url` `network::https_endpoint` | local conversion before DNS or TLS |
| UTF-8, hex, URL component, Base64 and Base64URL conversion | `native::encoding::Encoding` | decode the source to bytes, then encode for the destination |
| Ping, traceroute, ports, DNS, LAN discovery, speed test | `native::net_probe` | feature `net-tools`, `INTERNET` |
| Round trip statistics and jitter, reverse DNS names | `native::net_probe::PingStats::from_samples` `native::net_probe::ptr_name` | feature `net-tools`; local calculations |
| Capture this phone's traffic, VPN | `ui::Ui::prepare_vpn` `ui::Ui::start_vpn` `native::tun_relay::TunRelay` | `vpn = true`, feature `vpn` |
| Intercept, rewrite, answer or slow down that traffic | `native::tun_relay` `native::tun_relay::RelayHost` | same; decided per connection |
| DNS of the VPN | `ui::VpnOptions::TUNNEL_DNS` `ui::vpn::tunnel_dns_target` `ui::TunnelNetwork::upstream_dns` | with `dns` empty, queries go to `TUNNEL_DNS`; `tun_relay` forwards them by default; an overridden `RelayHost::connect_to` returns `tunnel_dns_target(flow.remote)` for flows it leaves alone |
| Root: capture every interface, send raw packets, firewall per app, rewrite packets | `native::root` `native::root::Root::shared` | package `root_helper`; steps in the module docs |
| Motion sensors, gyroscope, accelerometer | `raw::Env::sensor_manager` `native::SensorManager` | events arrive on your Looper thread |
| Render the whole window yourself | `native::NativeActivityHandler` `rust_native_activity!` | instead of `ui_app!`, not alongside |
| Anything else Android offers | `ui::Ui::android` `raw::Env` `raw::android` | `unsafe`; read the item first |

## Rules that trip people up

1. Every `App` callback runs on the main thread. Files, sockets and computation go
   in `Task::spawn(ui.waker(), ..)`. `Ui` cannot leave the callback.
2. `ui.open_..`, `request_..`, `start_..`, `pick_..`, `prepare_vpn`, `view_file` and
   `send_text` return `Result<(), UiError>`: `Ok` means the request was sent, `Err`
   says why not and no callback follows. Only some have an `App` callback
   (`request_permissions` -> `request_permissions_result`, `open_document`,
   `create_document_from_file` and `pick_images` -> `document`, `pick_multiple_images` ->
   `media_picked`, `prepare_vpn` -> `vpn_permission`, `edit_text_in` -> `text_edited`).
   `start_activity` and `request_manage_external_storage` have none: recheck in
   `App::resume`. `view_file`, `send_text` and `start_foreground_service` have none
   either. The `Err`'s text is English and says what to change; in an app that
   is not in English, match the variant and show the user your own words.
3. Update your state first. Return `Update::Rebuild` to reconcile `view()`, or
   call `ui.set_text`, `ui.list_changed` or `ui.set_canvas` for a local update
   and return `Update::None`. The next rebuild uses your state again. Exception:
   an editor keeps the typed text while its described text is unchanged; clear it
   with `ui.set_text(ID, "")`.
4. Give each control a distinct `Id::new("name")` or `Id::at` index on a screen.
   Handle it in `App::clicked`; a bare integer such as `1` needs `App::click`.
   Colors are `0xAARRGGBB`: without the leading `ff` they are transparent. Sizes are dp.
5. To fill the rest of a column use `.height(0).weight(1.)`. Lists and images
   need their height given this way or as a number.
6. Permissions, foreground services and VPN are declared under
   `[package.metadata.android]` in the application's Cargo.toml, then requested
   at run time.
7. Only `cargo lutinrs apk` produces a package that receives picker and permission
   results; `cargo apk build` does not.
8. Local starters enable only `ui`. A `--rev` UI starter uses the pinned defaults
   (now `ui`, `network`, `audio`) to support revisions before the feature split.
   When an item needs another, `cargo api <name>` shows which, and it goes in
   `features` of the dependency. README.md lists every feature.
9. The library writes no text for the end user: errors are English for you, and
   everything the user can see comes from the app. Set it in the app's language:
   `ForegroundNotification` (`title`, `text`, `stop_label`, `channel`),
   `VpnOptions::session` and `VpnOptions::notification`, and your own messages
   for `StopReason` (in `ServiceState::Stopped`), `DocumentFailure` (in
   `DocumentEvent::Failed`), `App::request_lost`, and an `Opened` or `open()`
   name that is `None`.

## Changing the library itself

- Branches: `main` plus one short-lived branch per open pull request, named by
  purpose (`api/multi-query`). Keep using that branch until the work is merged;
  GitHub deletes it then, so delete the local copy and its worktree too. Close
  abandoned work and delete its branch. Do not push branches only to run a one-time
  CI job, or keep dated copies, integration and review branches on the remote.
- With multiple checkouts and a shared Cargo `build-dir`, include
  `{workspace-path-hash}` under the shared build root (Cargo 1.99 tested).
  Otherwise a tool or test from another checkout can look fresh. This affects
  `cargo api`, `cargo lutinrs` and `cargo test`, even with separate `target/` folders.
- The library is Rust only. It has no dependencies by default; the optional
  `runtime` feature adds `jni` 0.22. Tools under `tools/` have their own.
- New devices only: do not add fallback paths for older Android or kernels.
  Where a device lacks something, return an error that says so, distinct from
  a bad argument.
- The user and the lead decide the scope. Do not add restrictions of your own
  ("not supported", "loopback only"); state real technical limits with the reason.
- A signature should explain itself: named structs or enums for options, errors
  that say what is missing and how to fix it.
- The first doc sentence states the purpose. Mention the API level only when
  it is above the API 35 minimum (`API 36+`), plus permissions and Cargo.toml keys; `cargo api` picks them up. Add everyday words
  with `#[doc(alias = "...")]`.
- Add a row to the table above for a new capability; the search uses it, and a
  test checks that the paths exist exactly. Add it to `llms.txt` and
  `docs/capabilities.md` too. Verify with `cargo test --workspace --all-features`.
