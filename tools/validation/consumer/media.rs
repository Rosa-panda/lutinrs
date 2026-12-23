//! Linked into the disposable external consumer, using only public bridge APIs.
use lutin_android_bridge::native::{
    AppYuvReader, AvcDecodeInput, AvcMediaExtractor, InputResult, NativeAvcSurfaceDecoder,
    SealedAppMemory, SurfaceVideoOutput, YuvRgbaMatrix,
};
use std::time::{Duration, Instant};

const CLIP: &[u8] = &include!("avc_bt709_container.inc");
const SIDE: usize = 16;
const ROW: usize = SIDE * 4;
const STRIDE: usize = ROW + 4;

pub(super) fn verify() -> Result<(), String> {
    let sealed = SealedAppMemory::try_generate(c"consumer-avc", CLIP.len(), |out| {
        out[..CLIP.len()].copy_from_slice(CLIP);
        Ok::<usize, core::convert::Infallible>(CLIP.len())
    })
    .map_err(|e| format!("sealed clip: {e:?}"))?;
    let mut source = AvcMediaExtractor::from_sealed_memory(&sealed, 0, CLIP.len() as u64)
        .map_err(|e| format!("extractor: {e:?}"))?;
    let track = source.select_avc_track(0).map_err(|e| format!("AVC track: {e:?}"))?;
    let mut reader = AppYuvReader::new(SIDE as i32, SIDE as i32, 2)
        .map_err(|e| format!("YUV reader: {e:?}"))?;
    let (window, mut consumer) = reader.split();
    let mut decoder = NativeAvcSurfaceDecoder::from_track_format(window, &track)
        .map_err(|e| format!("AVC decoder: {e:?}"))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut input_done = false;
    let color = loop {
        if Instant::now() >= deadline {
            return Err("timed out waiting for a decoded frame".into());
        }
        if !input_done {
            let input = source.queue_sample(&mut decoder, Duration::ZERO)
                .map_err(|e| format!("queue AVC: {e:?}"))?;
            if matches!(input, AvcDecodeInput::EndOfStream) {
                input_done = decoder.finish_input(Duration::ZERO)
                    .map_err(|e| format!("finish AVC: {e:?}"))? == InputResult::Queued;
            }
        }
        match decoder.poll_output(Duration::from_millis(20))
            .map_err(|e| format!("poll AVC: {e:?}"))?
        {
            SurfaceVideoOutput::Frame(frame) => {
                if frame.info().presentation_time_us != 0 {
                    return Err("first AVC frame has an unexpected timestamp".into());
                }
                let color = frame.buffer_format().map_err(|e| format!("output format: {e:?}"))?
                    .ok_or("missing decoded format")?.video_color();
                if color.limited_sdr_matrix() != Some(YuvRgbaMatrix::Bt709Limited) {
                    return Err(format!("decoded color is not limited BT.709 SDR: {color:?}"));
                }
                frame.submit().map_err(|e| format!("submit frame: {e:?}"))?;
                break color;
            }
            SurfaceVideoOutput::EndOfStream => return Err("AVC ended before a frame".into()),
            _ => {}
        }
    };
    let mut rgba = [0xa5; STRIDE * SIDE];
    loop {
        if Instant::now() >= deadline {
            return Err("timed out waiting for the submitted image".into());
        }
        if let Some(mut frame) = consumer.try_next().map_err(|e| format!("acquire YUV: {e:?}"))? {
            let view = frame.view().map_err(|e| format!("map YUV: {e:?}"))?;
            let crop = view.crop();
            if (crop.left, crop.top, crop.right, crop.bottom) != (0, 0, SIDE, SIDE) {
                return Err(format!("unexpected YUV crop: {crop:?}"));
            }
            let written = view.convert_codec_sdr_rgba_into(color, &mut rgba, STRIDE)
                .map_err(|e| format!("convert RGBA: {e:?}"))?;
            if written != STRIDE * (SIDE - 1) + ROW {
                return Err(format!("unexpected RGBA span: {written}"));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // The clip's independently decoded first frame is blue RGBA [0,14,255,255].
    // Allow ±2 for codec/rounding differences, while requiring opaque alpha.
    for row in rgba.chunks_exact(STRIDE) {
        for pixel in row[..ROW].chunks_exact(4) {
            if pixel[0] > 2 || pixel[1].abs_diff(14) > 2 || pixel[2] < 253 || pixel[3] != 255 {
                return Err(format!("unexpected RGBA pixel: {pixel:?}"));
            }
        }
        if row[ROW..] != [0xa5; STRIDE - ROW] {
            return Err("RGBA conversion touched row padding".into());
        }
    }
    Ok(())
}
