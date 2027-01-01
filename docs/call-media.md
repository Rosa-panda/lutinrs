# Android calling building blocks

These APIs operate on **app-owned** transports, capture devices and codecs.
They do not take over WebRTC's sockets, restart ICE, provide signalling or
implement an encrypted media protocol. No device is opened by importing the
library. Opt into `net-tools` for socket helpers and `media-codec` for codecs.
Voice input requires `audio`. Camera2 recording needs both `media-codec` and `camera`.

## Wi-Fi and cellular paths

Declare `ACCESS_NETWORK_STATE`, `CHANGE_NETWORK_STATE` and `INTERNET` in the
app. Request a metered radio only with the user's authorization. Create two
distinct `ConnectivityManager.NetworkCallback` instances (see
`default_network_callback_class` and `examples/runnable/src/network_fixture.rs`
for Rust-generated DEX and callback binding). Give each registration a fresh
generation. Use `Vm::request_internet_network(env, context, callback, kind)`
with `raw::android::InternetTransport::{Wifi, Cellular}`. The JNI inputs must
be live strong references from this VM. Retain each `DefaultNetworkRegistration`
token, including `Uncertain`; call `unregister` on **both** subscriptions at
teardown or app timeout. Registration success is not availability. Android,
VPN, policy or radio conditions can prevent simultaneous networks.

In `onAvailable`, convert the valid callback reference immediately with
`unsafe { env.app_socket_network(network) }`. Never queue a local JNI handle.
Correlate `onLost` with the current Network identity and registration generation
before removing a path. Serialize events on the controller worker. Use
`network.udp_path(media_addr, echo_addr)?` to create **new** data and probe
sockets on that Network before any connect or send. Both addresses are numeric;
use network-specific DNS outside the helper. No process route is changed.

```rust
use lutin_android_bridge::native::{DualPathUdp, UdpRoute};
use std::time::Duration;

let mut paths = DualPathUdp::default();
let sender = paths.sender(); // give a clone to the media worker
paths.replace(UdpRoute::Wifi, Some(wifi.udp_path(media, echo)?));
paths.replace(UdpRoute::Cellular, Some(cell.udp_path(media, echo)?));
// Run periodically on the controller, with a different random nonce each time.
let selected = paths.probe_round(fresh_nonce, Duration::from_millis(350))?;
if selected.is_some() { sender.send(&authenticated_packet)?; }
// On loss of this exact Wi-Fi network, immediately use a recently verified standby.
paths.replace(UdpRoute::Wifi, None);
```

Use a controlled echo service that returns the exact 16-byte challenge. Do
not expose an unrestricted public echo service. The reply is a link sample,
not peer authentication. Only allow authorized endpoints; the media protocol
must independently authenticate each path, handle NAT/peer address updates,
packet reordering and duplicates. Receive from both data sockets during
handover (`path(route).socket().try_clone()` before moving to a worker).
A racing send may use the prior socket; a disconnected sender returns
`NotConnected`. Do not hold an external media lock during `probe_round`.

The score is smoothed echo RTT + jitter + a 400 ms penalty scaled by missed
probes over up to 16 rounds. Both probes are sent before waiting. Three wins
by >12 ms and a three-second hold limit flapping; two consecutive misses
invalidate a route. An explicit loss can promote a successful standby last
seen within 3 seconds. Poll regularly (e.g. once a second); there is no hidden
background timer. Probe loss is not a substitute for measured RTP loss, nor
is echo RTT necessarily the RTT of the nominated ICE candidate pair.

## Camera directly into AVC

Obtain CAMERA consent and permission in a visible app first. On a worker,
choose a visible ID from `CameraCharacteristicsSource::visible_ids`, using
`characteristics(id)?.view().placement()` for front/back selection. Filter
candidate modes with `mode.camera_rate(&mut metadata.view())?`. It requires a
PRIVATE output, known minimum duration and an AE range ending at the desired
rate. `None` means this conservative check cannot approve the mode. A positive
answer is not a session guarantee. Handle native errors and try a lower mode.

```rust
use lutin_android_bridge::native::{CameraRecording, CodecOutput, AvcSurfaceEncoder, VideoMode};
use std::time::Duration;
let mode = VideoMode::P720x30;
let rate = mode.camera_rate(&mut metadata.view())?.ok_or("no suitable camera rate")?;
let mut encoder = AvcSurfaceEncoder::new(mode.encoder(mode.settings().3))?;
{
    let (surface, mut drain) = encoder.split()?;
    let camera = CameraRecording::start(camera_id, surface, rate)?;
    // Bound the wait, monitor camera.state(), lifecycle, and encoder errors.
    while should_run() {
        match drain.poll(Duration::from_millis(10))? {
            CodecOutput::FormatChanged(format) => save_codec_config(format)?,
            CodecOutput::Packet(packet) => {
                consume_now(packet.info(), packet.bytes())?;
                packet.release()?;
            }
            _ => {}
        }
    }
    camera.stop()?;
}
encoder.finish_input()?;
// Continue polling and releasing packets through EOS, with a deadline.
drain_to_eos(&mut encoder)?;
encoder.close()?;
```

The snippets use application-defined sinks and lifecycle hooks. Do not block
the controller on packet transmission. Drop/stop capture before releasing the
encoder window. Changing cameras closes the first session and starts another;
recheck the new camera's modes. Renegotiate parameter sets when rebuilding.
`AvcSurfaceEncoder::new_by_name` selects a component explicitly.

## Adaptation

Build `VideoAdaptation::new(&[...])` with a **strictly increasing** bitrate
ladder of modes that are usable by this camera, codec and remote endpoint.
For motion, end with `P1080x60`; for detail, consider `P1440x30`. Once a second
pass the actual current `(VideoMode, bitrate)` or `None` and `VideoFeedback`
to `update`. Reserve audio and protocol bandwidth before setting `available_bps`.
Use recent media loss per thousand and per-frame encode work, **not** time
spent in a pipelined output queue. The controller holds 20% headroom, reduces
on budget or thermal pressure, reacts to two overload samples and requires
five good samples before raising a level. It returns policy, not a claim that
Android applied the change:

* `Keep`: continue. `Pause`: stop video only, not audio or signalling.
* `SetBitrate(rate)`: call `drain.set_controls(AvcEncoderControls {
  target_bitrate: Some(rate), request_sync_frame: false })` and check results.
* `Configure { mode, bitrate }`: start/recreate the camera and encoder for
  `mode.encoder(bitrate)`, update receiver configuration and verify a sync frame.

## Voice audio

After explicit RECORD_AUDIO authorization, use `audio::AudioInputStream::open(48000,
false)` or, on an attached JNI worker, `raw::android::ProcessedVoiceInput::open(env,
48000)`. Both require an explicit `start()`. On a worker, allocate `let mut pcm = [0i16; 480];` and call
`input.read(&mut pcm, timeout)?`. Consume only the returned mono PCM16
prefix; partial/empty reads are normal. `xruns()` is optional. Stop and drop the
stream when paused; reopen after disconnection. For playback use the separate
AAudio output with `AudioUsage::VoiceCommunication`. Do not open a second
microphone or duplicate DSP alongside a WebRTC audio device module.

Before starting, the processed variant accepts `enable(VoiceEffect::EchoCancellation)`,
`NoiseSuppression` and `AutomaticGain` on the allocated input session. Handle
`Unavailable`, `Rejected`, `NotEnabled` and JNI exceptions explicitly. `Enabled`
means the system control reads enabled, not a measured improvement in voice quality.
Keep the owner in its JNI frame. Release it before detaching. Effects and voice
preset support are device-dependent; there is no bundled software DSP.

## Reproduce the offscreen encoder check

Build and install `examples/runnable` in debug mode. The measurement requires
no camera, microphone or network permissions. It encodes moving synthetic
stripes for 10 seconds per mode on a separate worker, with matching PTS checks.

```sh
adb -s "$serial" shell am start -S -W -n dev.lutinrs.runnable/android.app.NativeActivity --ez lutinrs-avc-bench true
adb -s "$serial" logcat --pid="$(adb -s "$serial" shell pidof -s dev.lutinrs.runnable | tr -d '\r')" -s lutinrs-demo:I
```

REDMI Turbo 5 Max, API 37 ARM64 debug, `c2.mtk.avc.encoder`, 2026-12-26:

| Mode | Packets | Throughput | Observed payload | Submit-to-packet P50 / P95 |
|---|---:|---:|---:|---:|
| 1920×1080 @ 60 | 600/600 | 59.92 fps | 1091 kbps | 21.908 / 25.419 ms |
| 2560×1440 @ 30 | 300/300 | 30.00 fps | 529 kbps | 28.170 / 30.976 ms |

Payload is for these simple patterns, not a bandwidth recommendation. Delay
includes submission, queueing and polling. It is not GPU time or call latency.
An isolated API 37 emulator with virtual cameras accepted 720p30 and delivered
15 encoded packets. A virtual input read 4,800 frames with 0 xruns; all three
effects were unavailable. Both transport requests registered and unregistered,
but only one availability callback was observed. Dual-route failure was exercised
with two local UDP echo paths, not physical cellular service. Long thermal runs,
real microphone quality and continuous ICE handover remain separate validations.
