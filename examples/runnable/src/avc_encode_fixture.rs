//! App-generated EGL colors encoded and decoded without physical capture.
use super::avc_fixture::AVC_SIDE;
use lutin_android_bridge::native::{
    AvcEncoderControls, AvcSurfaceEncodeConfig, CodecFormat, CodecOutput, EglDisplay, InputResult,
    MediaCodecError, NativeAvcSurfaceDecoder, NativeAvcSurfaceEncoder, ProducerDataSpace,
    SurfaceVideoOutput,
};
use std::time::{Duration, Instant};

#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClear(mask: u32);
    fn glGetError() -> u32;
}

#[derive(Default)]
struct FixturePackets {
    format: Option<CodecFormat>,
    frames: Vec<(i64, Vec<u8>)>,
    output_ended: bool,
    first_packet_format: Option<CodecFormat>,
    sync_timestamps: Vec<i64>,
}
impl FixturePackets {
    fn accept(&mut self, output: CodecOutput<'_>) -> Result<bool, Box<dyn std::error::Error>> {
        match output {
            CodecOutput::WouldBlock => return Ok(false),
            CodecOutput::BuffersChanged => {}
            CodecOutput::FormatChanged(format) => {
                self.format = Some(format);
            }
            CodecOutput::Packet(packet) => {
                let info = packet.info();
                if !info.is_config() && !packet.bytes().is_empty() {
                    if self.frames.len() >= 4 || packet.bytes().len() > 65_536 {
                        return Err("unexpected synthetic AVC encoder payload".into());
                    }
                    if self.first_packet_format.is_none() {
                        self.first_packet_format = packet.buffer_format()?;
                    }
                    if info.is_sync() {
                        self.sync_timestamps.push(info.presentation_time_us);
                    }
                    // Fixture owns tiny compressed samples for independent
                    // readback; no raw RGBA/YUV is copied into the encoder.
                    self.frames
                        .push((info.presentation_time_us, packet.bytes().to_vec()));
                }
                self.output_ended |= info.is_eos();
                packet.release()?;
            }
        }
        Ok(true)
    }
}

pub fn verify(pixels: Option<&'static core::ffi::CStr>) -> Result<(), String> {
    std::thread::spawn(move || encode_and_decode(pixels).map_err(|e| e.to_string()))
        .join()
        .map_err(|_| "AVC Surface encoder worker panicked".to_owned())?
}

fn encode_and_decode(pixels: Option<&core::ffi::CStr>) -> Result<(), Box<dyn std::error::Error>> {
    let mut encoder = NativeAvcSurfaceEncoder::new(AvcSurfaceEncodeConfig {
        width: AVC_SIDE as u32,
        height: AVC_SIDE as u32,
        bitrate: 150_000,
        frames_per_second: 20,
        keyframe_seconds: 10,
    })?;
    {
        let first = encoder
            .component_name()?
            .ok_or("native AVC encoder name unavailable")?;
        let second = encoder
            .component_name()?
            .ok_or("second native AVC encoder name unavailable")?;
        if first.as_c_str() != second.as_c_str() {
            return Err("native AVC encoder name changed between diagnostics".into());
        }
        drop(first);
        if second.as_c_str().is_empty() {
            return Err("second native AVC name expired early".into());
        }
    }
    let accepted = encoder
        .accepted_input_format()?
        .ok_or("AVC accepted input format unavailable")?;
    if !has_fixture_geometry(&accepted) {
        return Err("AVC accepted input format has unexpected geometry".into());
    }
    let mut output = FixturePackets::default();
    {
        let (window, mut drain) = encoder.split()?;
        window.set_producer_data_space(ProducerDataSpace::Srgb)?;
        if window.producer_data_space()? != ProducerDataSpace::Srgb.as_android() {
            return Err("AVC producer did not report the explicit native color tag".into());
        }
        window.set_producer_data_space(ProducerDataSpace::Unspecified)?;
        log::info!("LutinRS verified native codec producer color tag applied and reset");
        let display = EglDisplay::initialize_default()?;
        let config = display.recordable_window_config()?;
        let mut surface = config.window(window)?;
        if surface.size()? != (AVC_SIDE, AVC_SIDE) {
            return Err("recordable EGL Surface dimensions differ from encoder".into());
        }
        let mut ctx = config.context()?;
        let mut current = ctx.bind(&mut surface)?;
        for ((r, g, b), at) in [
            ((1.0, 0.0, 0.0), 30),
            ((0.0, 0.0, 1.0), 80),
            ((0.0, 1.0, 0.0), 130),
            ((0.0, 1.0, 0.0), 180),
        ] {
            if at == 130 {
                let request_deadline = Instant::now() + Duration::from_secs(2);
                while output.frames.len() < 2 {
                    if Instant::now() >= request_deadline || output.output_ended {
                        return Err("native AVC output did not reach the request boundary".into());
                    }
                    output.accept(drain.poll(Duration::from_millis(20))?)?;
                }
                if output.sync_timestamps != [30_000] {
                    return Err(
                        "native AVC baseline did not include an ordinary non-sync frame".into(),
                    );
                }
                let invalid = drain.set_controls(AvcEncoderControls {
                    target_bitrate: Some(0),
                    request_sync_frame: true,
                });
                if invalid != Err(MediaCodecError::InvalidConfig)
                    || drain.set_controls(AvcEncoderControls::default())
                        != Err(MediaCodecError::InvalidConfig)
                {
                    return Err("native AVC encoder accepted invalid live controls".into());
                }
                drain.set_controls(AvcEncoderControls {
                    target_bitrate: Some(220_000),
                    request_sync_frame: true,
                })?;
                log::info!("LutinRS native AVC accepted a new target and sync request");
            }
            // SAFETY: current context owns the fixture Surface exclusively.
            unsafe {
                glClearColor(r, g, b, 1.0);
                glClear(0x4000);
                if glGetError() != 0 {
                    return Err("recordable EGL synthetic clear failed".into());
                }
            }
            current.swap_at_presentation_time(Duration::from_millis(at))?;
            for _ in 0..6 {
                if !output.accept(drain.poll(Duration::ZERO)?)? {
                    break;
                }
            }
        }
        current.unbind()?;
    }
    encoder.finish_input()?;
    if encoder.request_sync_frame() != Err(MediaCodecError::InputEnded) {
        return Err("native AVC encoder allowed a sync request after EOS".into());
    }
    if encoder.split().is_ok() {
        return Err("encoder still offers a producer borrow after EOS".into());
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while !output.output_ended {
        if Instant::now() >= deadline {
            return Err("native AVC Surface encoder did not drain".into());
        }
        output.accept(encoder.poll_output(Duration::from_millis(20))?)?;
    }
    encoder.close()?;
    let actual: Vec<_> = output.frames.iter().map(|(t, _)| *t).collect();
    if actual != [30_000, 80_000, 130_000, 180_000] {
        return Err(format!("AVC encoder timestamp mismatch: {actual:?}").into());
    }
    if !output.sync_timestamps.iter().any(|&pts| pts >= 130_000) {
        return Err("native AVC encoder did not deliver a sync packet after the request".into());
    }
    log::info!("LutinRS observed an encoded sync frame after a direct NDK request");
    if !output
        .first_packet_format
        .as_ref()
        .is_some_and(has_fixture_geometry)
        || !has_fixture_geometry(&accepted)
    {
        return Err("AVC codec-owned format snapshots did not survive packet/codec closure".into());
    }
    let format = output
        .format
        .ok_or("missing native AVC encoder output format")?;
    // Some decoders buffer both initial pictures until EOS. Only flush
    // at a known sync picture so the next pair is independently decodable.
    let drain_pair = output.sync_timestamps.contains(&130_000);
    verify_encoded_colors(&format, &output.frames, pixels, drain_pair)?;
    log::info!("LutinRS verified native EGL Surface AVC encoding and YUV roundtrip");
    Ok(())
}

fn has_fixture_geometry(format: &CodecFormat) -> bool {
    format.int(c"width") == Some(AVC_SIDE) && format.int(c"height") == Some(AVC_SIDE)
}

fn verify_encoded_colors(
    format: &CodecFormat,
    frames: &[(i64, Vec<u8>)],
    pixels: Option<&core::ffi::CStr>,
    drain_pair: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (reader, mut window) = super::avc_fixture::offscreen()?;
    let (next_reader, mut next_window) = super::avc_fixture::offscreen()?;
    let mut next_target = Some(&mut next_window);
    let mut decoder = match pixels {
        Some(name) => NativeAvcSurfaceDecoder::from_track_format_by_name(&mut window, format, name)?,
        None => NativeAvcSurfaceDecoder::from_track_format(&mut window, format)?,
    };
    {
        let name = decoder
            .component_name()?
            .ok_or("native AVC decoder name unavailable")?;
        if name.as_c_str().is_empty() {
            return Err("native AVC decoder returned an empty name".into());
        }
    }
    log::info!("LutinRS verified app AVC component diagnostics without logging names");
    let (mut sent, mut received, mut eos, mut retargeted) = (0, 0, false, false);
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        if Instant::now() >= deadline {
            return Err("fixture AVC roundtrip decoder timed out".into());
        }
        // Do not queue any access unit intended for the new consumer until
        // both old images have been observed and the live switch completed.
        if let Some((pts, bytes)) = frames.get(sent).filter(|_| sent < 2 || retargeted) {
            if decoder.queue_access_unit(bytes, *pts as u64, Duration::ZERO)? == InputResult::Queued
            {
                sent += 1;
            }
        } else if !eos && (retargeted || drain_pair) {
            eos = decoder.finish_input(Duration::ZERO)? == InputResult::Queued;
        }
        match decoder.poll_output(Duration::from_millis(20))? {
            SurfaceVideoOutput::EndOfStream if retargeted => break,
            SurfaceVideoOutput::EndOfStream => {}
            SurfaceVideoOutput::Frame(frame) => {
                let pts = frame.info().presentation_time_us;
                let output_format = if received == 0 {
                    frame.buffer_format()?
                } else {
                    None
                };
                frame.submit()?;
                if received == 0 {
                    let Some(format) = output_format else {
                        return Err("AVC decoded slot format unavailable".into());
                    };
                    let geometry = format.video_frame_geometry()?;
                    let visible = geometry.visible_bounds();
                    if (geometry.width, geometry.height) != (AVC_SIDE as u32, AVC_SIDE as u32)
                        || (visible.left, visible.top, visible.right_exclusive, visible.bottom_exclusive)
                            != (0, 0, AVC_SIDE as u32, AVC_SIDE as u32)
                    {
                        return Err("AVC decoded slot format has unexpected geometry".into());
                    }
                    log::info!(
                        "LutinRS verified typed native AVC slot geometry (reported crop: {})",
                        geometry.reported_crop.is_some()
                    );
                    log::info!(
                        "LutinRS verified native accepted input and exact output slot formats"
                    );
                }
                let consumer = if retargeted { &next_reader } else { &reader };
                let image = loop {
                    if let Some(image) = consumer.try_acquire()? {
                        break image;
                    }
                    if Instant::now() >= deadline {
                        return Err(format!("no AVC roundtrip image for PTS={pts}, retargeted={retargeted}, sent={sent}, received={received}").into());
                    }
                    std::thread::sleep(Duration::from_millis(4));
                };
                let [_, u, v] = image.first_yuv_samples()?;
                if !match (received, pts) {
                    (0, 30_000) => v.saturating_sub(u) > 30,
                    (1, 80_000) => u.saturating_sub(v) > 30,
                    (2, 130_000) | (3, 180_000) => u < 105 && v < 105,
                    _ => false,
                } {
                    return Err(format!("AVC encoder frame mismatch PTS={pts} U={u} V={v}").into());
                }
                received += 1;
                if received != 2 || drain_pair {
                    continue;
                }
            }
            _ => continue,
        }
        if received != 2 {
            return Err(format!("first consumer got {received} frames").into());
        }
        if drain_pair {
            decoder.flush_for_seek()?;
            eos = false;
        }
        decoder = decoder.retarget_output(next_target.take().ok_or("missing second app consumer")?)?;
        retargeted = true;
        log::info!("LutinRS native AVC accepted a second app-owned Surface after output drained");
    }
    if !eos || !retargeted || received != 4 {
        return Err("incorrect AVC roundtrip output count".into());
    }
    decoder.close()?;
    if reader.try_acquire()?.is_some() || next_reader.try_acquire()?.is_some() {
        return Err("AVC Surface handover left unexpected queued output".into());
    }
    log::info!("LutinRS observed one native AVC decoder hand over to a second app-owned Surface");
    Ok(())
}
