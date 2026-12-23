//! Linked into the disposable external consumer, using only public bridge APIs.
use lutin_android_bridge::native::{
    AppYuvReader, AvcDecodeInput, AvcMediaExtractor, CodecVideoColor, HardwareAllocationSupport,
    HardwareBuffer, HardwareBufferUsage, InputResult, NativeAvcSurfaceDecoder, PixelFormat,
    SealedAppMemory, SurfaceVideoOutput, Yuv420View, YuvRgbaMatrix,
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
    let hardware = loop {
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
            break verify_hardware(&view, color, &rgba)?;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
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
    if hardware {
        log::info!("Independent consumer verified hardware RGBA equivalence");
    } else {
        log::info!("Independent consumer hardware RGBA is unsupported");
    }
    Ok(())
}

// Report unsupported separately; an available descriptor with a failed lock,
// conversion or readback is a real failure, never a capability skip.
fn verify_hardware(
    view: &Yuv420View<'_>,
    color: CodecVideoColor,
    rgba: &[u8; STRIDE * SIDE],
) -> Result<bool, String> {
    let size = SIDE as i32;
    let format = PixelFormat::Rgba8888;
    let usage = HardwareBufferUsage::CpuReadWrite;
    match HardwareBuffer::allocation_support(size, size, format, usage)
        .map_err(|e| format!("probe hardware RGBA: {e:?}"))?
    {
        HardwareAllocationSupport::ApiUnavailable => {
            return Err("the required API 35 hardware support query is missing".into());
        }
        HardwareAllocationSupport::Unsupported => return Ok(false),
        HardwareAllocationSupport::Supported => {}
    }
    let mut buffer = HardwareBuffer::allocate(size, size, format, usage)
        .map_err(|e| format!("allocate hardware RGBA: {e:?}"))?;
    // SAFETY: this fresh buffer has no external aliases or producers.
    let mut write = unsafe { buffer.lock_write() }
        .map_err(|e| format!("lock hardware RGBA for writing: {e:?}"))?;
    view.convert_codec_sdr_rgba_into_hardware(color, &mut write)
        .map_err(|e| format!("convert to hardware RGBA: {e:?}"))?;
    write.unlock_sync().map_err(|e| format!("finish hardware write: {e:?}"))?;
    // SAFETY: the exclusive write initialized all visible bytes and completed
    // synchronously. Only inspect visible rows; native padding is not initialized.
    let read = unsafe { buffer.lock_read() }
        .map_err(|e| format!("lock hardware RGBA for reading: {e:?}"))?;
    let equal = rgba.chunks_exact(STRIDE).enumerate()
        .all(|(y, row)| read.row(y) == Some(&row[..ROW]));
    read.unlock_sync().map_err(|e| format!("finish hardware read: {e:?}"))?;
    if !equal {
        return Err("hardware RGBA differs from caller RGBA".into());
    }
    Ok(true)
}
