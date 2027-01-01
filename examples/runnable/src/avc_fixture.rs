//! Only the disposable app's own synthesized video and offscreen reader.
use core::{ffi::c_void, marker::PhantomData, ptr::NonNull};
use lutin_android_bridge::audio::{AudioMediaClock, PlaybackTimestamp};
use lutin_android_bridge::native::{
    AppYuvReader, HardwareBuffer, HardwareBufferUsage, PixelFormat, AvcDecodeInput, AvcMediaExtractor, AvcSurfaceConfig, AvcSyncSeek, InputResult, MediaCodecError,
    NativeAvcSurfaceDecoder, NativeSyncFence, NativeWindow, SurfaceVideoOutput, SyncFenceStatus, TimerClock, TimerDeadline, Yuv420View, YuvCrop, YuvRgbaMatrix,
};
use std::time::{Duration, Instant};

// Keep the synthetic clips above hardware encoder and decoder minimum sizes.
pub(super) const AVC_SIDE: i32 = 160;
const SIDE: usize = AVC_SIDE as usize;
const ROW: usize = SIDE * 4;
const STRIDE: usize = ROW + 4;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AImageReader_newWithUsage(
        w: i32,
        h: i32,
        format: i32,
        usage: u64,
        count: i32,
        out: *mut *mut c_void,
    ) -> i32;
    fn AImageReader_delete(reader: *mut c_void);
    fn AImageReader_getWindow(reader: *mut c_void, window: *mut *mut c_void) -> i32;
    fn AImageReader_acquireNextImage(reader: *mut c_void, image: *mut *mut c_void) -> i32;
    fn AImage_delete(image: *mut c_void);
    fn AImage_getFormat(image: *const c_void, format: *mut i32) -> i32;
    fn AImage_getNumberOfPlanes(image: *const c_void, planes: *mut i32) -> i32;
    fn AImage_getTimestamp(image: *const c_void, nanos: *mut i64) -> i32;
    fn AImage_getPlanePixelStride(image: *const c_void, plane: i32, stride: *mut i32) -> i32;
    fn AImage_getPlaneRowStride(image: *const c_void, plane: i32, stride: *mut i32) -> i32;
    fn AImage_getPlaneData(
        image: *const c_void,
        plane: i32,
        data: *mut *mut u8,
        length: *mut i32,
    ) -> i32;
}

pub(super) struct FixtureReader(NonNull<c_void>);
impl Drop for FixtureReader {
    fn drop(&mut self) {
        unsafe { AImageReader_delete(self.0.as_ptr()) };
    }
}
pub(super) struct FixtureImage<'a>(NonNull<c_void>, PhantomData<&'a FixtureReader>);
impl Drop for FixtureImage<'_> {
    fn drop(&mut self) {
        unsafe { AImage_delete(self.0.as_ptr()) };
    }
}
impl FixtureImage<'_> {
    pub(super) fn first_yuv_samples(&self) -> Result<[u8; 3], String> {
        // SAFETY: synchronously acquired from our CPU-readable reader;
        // the slot stays live and immutable through this one sample.
        let view = unsafe { Yuv420View::from_ndk_image(self.0) }
            .map_err(|e| format!("encoded YUV view: {e:?}"))?;
        view.sample(0, 0).ok_or_else(|| "missing visible YUV sample".into())
    }
}
fn compare_yuv_projection(image: NonNull<c_void>, view: Yuv420View<'_>) -> Result<(), String> {
    if view.crop()
        != (YuvCrop {
            left: 0,
            top: 0,
            right: SIDE,
            bottom: SIDE,
        })
    {
        return Err("synthetic YUV crop does not cover expected image".into());
    }
    let (y, cb, cr) = view.planes();
    if (
        y.width(),
        y.height(),
        cb.width(),
        cb.height(),
        cr.width(),
        cr.height(),
    ) != (SIDE, SIDE, SIDE / 2, SIDE / 2, SIDE / 2, SIDE / 2)
    {
        return Err("synthetic YUV plane dimensions".into());
    }
    let mut rgba = [0xa5_u8; STRIDE * SIDE];
    let span = view
        .convert_rgba_into(YuvRgbaMatrix::Bt601Limited, &mut rgba, STRIDE)
        .map_err(|error| error.to_string())?;
    if span != STRIDE * (SIDE - 1) + ROW
        || rgba.as_chunks::<STRIDE>().0.iter().any(|row| row[ROW..] != [0xa5; 4])
    {
        return Err("native YUV conversion touched caller stride padding".into());
    }
    for (x, y) in [(0usize, 0usize), (17, 19), (SIDE - 1, SIDE - 1)] {
        let mut expected = [0; 3];
        for (i, expected) in expected.iter_mut().enumerate() {
            let mut data = core::ptr::null_mut();
            let (mut len, mut row, mut step) = (0_i32, 0_i32, 0_i32);
            let i = i as i32;
            // SAFETY: independently query this live acquired image, no writes
            // to the buffer and no changes to ownership or synchronization.
            unsafe {
                status(
                    "raw YUV plane",
                    AImage_getPlaneData(image.as_ptr(), i, &mut data, &mut len),
                )?;
                status(
                    "raw YUV row stride",
                    AImage_getPlaneRowStride(image.as_ptr(), i, &mut row),
                )?;
                status(
                    "raw YUV pixel stride",
                    AImage_getPlanePixelStride(image.as_ptr(), i, &mut step),
                )?;
            }
            let divisor = if i == 0 { 1 } else { 2 };
            let offset = (y / divisor)
                .checked_mul(usize::try_from(row).map_err(|e| e.to_string())?)
                .and_then(|vertical| {
                    (x / divisor)
                        .checked_mul(usize::try_from(step).ok()?)
                        .and_then(|horizontal| vertical.checked_add(horizontal))
                })
                .ok_or("synthetic plane offset overflow")?;
            if data.is_null() || offset >= usize::try_from(len).map_err(|e| e.to_string())? {
                return Err("synthetic plane offset outside data".into());
            }
            // SAFETY: this is an active sample inside the acquired plane.
            *expected = unsafe { data.add(offset).read() };
        }
        if view.sample(x, y) != Some(expected) {
            return Err("Rust projection does not match acquired YUV sample".into());
        }
        // Compare the fixed-point conversion against the independently
        // scaled BT.601 equations using the actual NDK acquired sample.
        let luma = (f64::from(expected[0]) - 16.0) * (255.0 / 219.0);
        let u = (f64::from(expected[1]) - 128.0) * (255.0 / 224.0);
        let v = (f64::from(expected[2]) - 128.0) * (255.0 / 224.0);
        let r = luma + 1.402 * v;
        let g = luma - (0.114 * 1.772 * u + 0.299 * 1.402 * v) / 0.587;
        let b = luma + 1.772 * u;
        let actual = &rgba[y * STRIDE + x * 4..y * STRIDE + x * 4 + 4];
        if actual[3] != 255
            || actual[..3].iter().zip([r, g, b]).any(|(&value, expected)| {
                value.abs_diff(expected.round().clamp(0.0, 255.0) as u8) > 2
            })
        {
            return Err("native YUV conversion does not match scaled BT.601 sample".into());
        }
    }
    let mut target = HardwareBuffer::allocate(AVC_SIDE, AVC_SIDE, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite)
        .map_err(|error| error.to_string())?;
    // SAFETY: fresh app-owned destination, no GPU or external aliases.
    let mut lock = unsafe { target.lock_write() }.map_err(|error| error.to_string())?;
    view.convert_rgba_into_hardware(YuvRgbaMatrix::Bt601Limited, &mut lock)
        .map_err(|error| error.to_string())?;
    lock.unlock_sync().map_err(|error| error.to_string())?;
    // SAFETY: all visible bytes initialized by a successful conversion;
    // synchronous CPU unlock completed, and no producer can mutate it.
    let ready = unsafe { target.lock_read() }.map_err(|error| error.to_string())?;
    for row in [0, 19, SIDE - 1] {
        if ready.row(row) != Some(&rgba[row * STRIDE..row * STRIDE + ROW]) {
            return Err("direct native YUV hardware output differs from reference rows".into());
        }
    }
    ready.unlock_sync().map_err(|error| error.to_string())?;
    if view.sample(SIDE, SIDE - 1).is_some() || cr.row(SIDE / 2).is_some() {
        return Err("YUV crop exposed samples outside the visible image".into());
    }
    Ok(())
}

fn status(api: &str, code: i32) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("{api}: {code}"))
    }
}
impl FixtureReader {
    pub(super) fn try_acquire(&self) -> Result<Option<FixtureImage<'_>>, String> {
        let mut image = core::ptr::null_mut();
        let code = unsafe { AImageReader_acquireNextImage(self.0.as_ptr(), &mut image) };
        if code == -30001 {
            return Ok(None);
        }
        status("AVC AImageReader_acquireNextImage", code)?;
        NonNull::new(image)
            .map(|ptr| FixtureImage(ptr, PhantomData))
            .map(Some)
            .ok_or("AVC null image".into())
    }
}
#[derive(Default)]
pub(super) struct FixtureDecoders {
    surface: Option<std::ffi::CString>,
    pub(super) pixels: Option<&'static core::ffi::CStr>,
}

pub fn verify(completed_release_fence: Option<NativeSyncFence>, decoders: FixtureDecoders) -> Result<(), String> {
    std::thread::spawn(move || fixture(completed_release_fence, decoders))
        .join()
        .map_err(|_| "AVC fixture worker panicked".to_owned())?
}

pub(super) fn offscreen() -> Result<(FixtureReader, NativeWindow), String> {
    offscreen_with_format(AVC_SIDE, AVC_SIDE, 35)
}

pub(super) fn offscreen_rgba() -> Result<(FixtureReader, NativeWindow), String> {
    offscreen_with_format(16, 8, 1)
}

fn offscreen_with_format(width: i32, height: i32, format: i32) -> Result<(FixtureReader, NativeWindow), String> {
    // CPU-readable, exactly two slots, with an app-owned producer.
    let mut pointer = core::ptr::null_mut();
    status("fixture AImageReader_newWithUsage", unsafe {
        AImageReader_newWithUsage(width, height, format, 3, 2, &mut pointer)
    })?;
    let reader = FixtureReader(NonNull::new(pointer).ok_or("AVC null reader")?);
    let mut surface = core::ptr::null_mut();
    status("AVC AImageReader_getWindow", unsafe {
        AImageReader_getWindow(reader.0.as_ptr(), &mut surface)
    })?;
    // SAFETY: bound to the live private reader, with ref retained until after
    // codec shutdown. No other producer writes to the test window.
    let window =
        unsafe { NativeWindow::retain_raw(NonNull::new(surface).ok_or("AVC null window")?) };
    Ok((reader, window))
}

fn fixture(completed_release_fence: Option<NativeSyncFence>, decoders: FixtureDecoders) -> Result<(), String> {
    let mut reader = AppYuvReader::new(AVC_SIDE, AVC_SIDE, 2).map_err(|e| format!("owned YUV reader: {e:?}"))?;
    let (window, mut consumer) = reader.split();
    let mut removals = consumer.attach_buffer_removals().map_err(|e| format!("YUV removals: {e:?}"))?;
    if !matches!(
        consumer.attach_buffer_removals(),
        Err(lutin_android_bridge::native::YuvReaderError::RemovalListenerAlreadyAttached)
    ) {
        return Err("YUV reader accepted a second removal listener".into());
    }
    let initial = removals.drain().map_err(|e| e.to_string())?;
    if initial.closed || initial.invalidate_all || initial.ids().next().is_some() {
        return Err("YUV removal listener started with a stale event".into());
    }

    if consumer.try_next_async().map_err(|e| format!("empty async YUV acquire: {e:?}"))?.is_some() {
        return Err("empty native YUV reader delivered an asynchronous frame".into());
    }
    let config = AvcSurfaceConfig {
        width: AVC_SIDE as u32,
        height: AVC_SIDE as u32,
        sps: SPS,
        pps: PPS,
    };
    let mut decoder = match decoders.pixels {
        Some(name) => NativeAvcSurfaceDecoder::new_by_name(window, config, name),
        None => NativeAvcSurfaceDecoder::new(window, config),
    }.map_err(|e| e.to_string())?;
    let mut render_reports = match decoder.observe_rendered_frames() {
        Ok(reports) => Some(reports),
        Err(lutin_android_bridge::native::MediaCodecError::RenderObservationUnsupported) => None,
        Err(error) => return Err(error.to_string()),
    };
    let input = [(FRAME_A, 100_000), (FRAME_B, 300_000)];
    let mut sent = 0;
    let mut input_ended = false;
    let mut submitted = None;
    let mut discarded = false;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if Instant::now() >= deadline {
            return Err("AVC codec output did not complete within fixture deadline".into());
        }
        if let Some(&(bytes, micros)) = input.get(sent) {
            if decoder
                .queue_access_unit(bytes, micros, Duration::ZERO)
                .map_err(|e| e.to_string())?
                == InputResult::Queued
            {
                sent += 1;
            }
        } else if !input_ended {
            input_ended = decoder
                .finish_input(Duration::ZERO)
                .map_err(|e| e.to_string())?
                == InputResult::Queued;
        }
        match decoder
            .poll_output(Duration::from_millis(20))
            .map_err(|e| e.to_string())?
        {
            SurfaceVideoOutput::EndOfStream => break,
            SurfaceVideoOutput::Frame(frame) => match frame.info().presentation_time_us {
                100_000 if submitted.is_none() => {
                    // Synthetic audio anchor: 3,840 frames at 48 kHz
                    // is 80ms, so the video PTS at 100ms is 20ms later.
                    let sampled = TimerClock::Monotonic.now().map_err(|e| e.to_string())?;
                    let anchor = AudioMediaClock::new(
                        PlaybackTimestamp {
                            frame_position: 3840,
                            monotonic_nanos: u64::try_from(sampled.as_nanos())
                                .map_err(|e| e.to_string())?,
                        },
                        0,
                        Duration::ZERO,
                        core::num::NonZeroU32::new(48_000).unwrap(),
                    )
                    .map_err(|e| e.to_string())?;
                    let elapsed = anchor
                        .target_monotonic(Duration::from_millis(100), Duration::from_millis(25))
                        .map_err(|e| e.to_string())?;
                    if elapsed.checked_sub(sampled) != Some(Duration::from_millis(20)) {
                        return Err("synthetic audio-to-video clock projection mismatch".into());
                    }
                    let target = TimerDeadline::at(TimerClock::Monotonic, elapsed)
                        .map_err(|e| e.to_string())?;
                    submitted = Some(target.elapsed_timestamp().as_nanos());
                    frame.submit_at(target).map_err(|e| e.to_string())?;
                }
                300_000 if !discarded => {
                    discarded = true;
                    frame.discard().map_err(|e| e.to_string())?;
                }
                n => return Err(format!("unexpected AVC output PTS {n}")),
            },
            _ => {}
        }
    }
    if !discarded || !input_ended {
        return Err("AVC decoder did not discard the selected frame or complete EOS".into());
    }
    let expected_time = submitted.ok_or("AVC processed no surface submission")?;
    let mut pending = loop {
        if Instant::now() >= deadline {
            return Err("AVC submitted frame did not reach its own native reader".into());
        }
        if let Some(frame) = consumer.try_next_async().map_err(|e| format!("async YUV acquire: {e:?}"))? {
            break frame;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let real_acquire_fence = pending.acquire_fence_fd().is_some();
    let mut image = loop {
        match pending.try_into_ready() {
            Ok(image) => break image,
            Err((frame, lutin_android_bridge::native::YuvFrameWaitError::Pending)) => {
                if Instant::now() >= deadline {
                    return Err("native YUV producer acquire fence did not finish".into());
                }
                pending = frame;
                std::thread::sleep(Duration::from_millis(5));
            }
            Err((_, error)) => return Err(format!("native YUV producer fence failed: {error:?}")),
        }
    };
    if real_acquire_fence {
        log::info!("LutinRS observed a real producer fence on asynchronous YUV acquisition");
    }
    log::info!("LutinRS verified guarded asynchronous acquisition of own YUV frame");
    // The app's own image exposes a borrowed native handle, but this
    // fixture does not import it or exercise GPU release-fence submission.
    let buffer = image.hardware_buffer().map_err(|e| format!("borrowed YUV hardware handle: {e:?}"))?;
    let _borrowed = unsafe { buffer.as_raw() };
    log::info!("LutinRS verified borrowed native YUV hardware handle");
    let buffer_id = buffer.allocation_id().map_err(|e| e.to_string())?;

    let raw = image.as_raw();
    let timestamp = image.timestamp_nanos().map_err(|e| format!("owned YUV timestamp: {e:?}"))?;
    let mut planes = 0;
    status("AVC AImage_getNumberOfPlanes", unsafe {
        AImage_getNumberOfPlanes(raw.as_ptr(), &mut planes)
    })?;
    if timestamp as u128 != expected_time || planes != 3 {
        return Err(format!("AVC surface timestamp/layout mismatch: {timestamp}/{planes}, expected {expected_time}/3"));
    }
    let before = image.data_space().map_err(|e| format!("YUV native dataspace: {e:?}"))?;
    if !matches!(image.view_p010(), Err(lutin_android_bridge::native::YuvReaderError::P010Planes(
        lutin_android_bridge::native::P010ImageError::WrongFormat
    ))) {
        return Err("an 8-bit Android YUV slot was accepted as P010".into());
    }
    let view = image.view().map_err(|e| format!("owned YUV view: {e:?}"))?;
    let actual = view.sample(0, 0).ok_or("missing decoded YUV sample")?;
    if actual.into_iter().zip([61, 113, 157]).any(|(a, b)| a.abs_diff(b) > 2) {
        return Err(format!("AVC decoded YUV {actual:?}, expected [61, 113, 157]"));
    }
    compare_yuv_projection(raw, view)?;
    let after = image.data_space().map_err(|e| format!("YUV native dataspace: {e:?}"))?;
    if before != after {
        return Err("mapping unexpectedly changed reported YUV dataspace".into());
    }
    if after.is_some() {
        log::info!("LutinRS verified native YUV dataspace before and after mapping");
    }
    verify_p010_reader_preflight()?;
    verify_synthetic_p010()?;
    verify_p010_hardware_mapping()?;
    log::info!("LutinRS verified borrowed native YUV planes and direct RGBA hardware conversion");
    let transferred = if let Some(fence) = completed_release_fence {
        if fence.status().map_err(|error| error.to_string())? != SyncFenceStatus::Signaled {
            return Err("release fixture expected an already signaled native sync-file".into());
        }
        // SAFETY: CPU sample reads above are complete and the borrowed
        // hardware handle was never imported. No device work uses this slot.
        // A real already-signaled fence represents this empty dependency set.
        unsafe { image.release_after(fence) }.map_err(|_| "fixture release fence was fd zero")?;
        true
    } else {
        drop(image);
        false
    };
    if consumer.try_latest().map_err(|e| format!("owned YUV latest: {e:?}"))?.is_some() {
        return Err("AVC frame that was discarded reached the surface".into());
    }
    if let Some(reports) = &mut render_reports {
        let report_deadline = Instant::now() + Duration::from_millis(600);
        let observed = loop {
            let snapshot = reports.take_snapshot().map_err(|e| e.to_string())?;
            if let Some(sample) = snapshot.latest {
                break (sample, snapshot.samples);
            }
            if Instant::now() >= report_deadline {
                return Err("codec did not report the synthetic surface render event".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if observed.0.presentation_time_us != 100_000 || observed.0.system_time_ns == 0 {
            return Err("codec render time report did not refer to the submitted frame".into());
        }
        use lutin_android_bridge::native::MediaCodecError;
        if !matches!(decoder.flush_for_seek(), Err(MediaCodecError::RenderObservationActive)) {
            return Err("codec seek was not blocked while its observer was active".into());
        }
        decoder.stop_render_observation().map_err(|e| e.to_string())?;
        if !matches!(decoder.observe_rendered_frames(), Err(MediaCodecError::RenderObservationAlreadyStarted)) {
            return Err("retired render observation was reattached to the same codec".into());
        }
        let closed = reports.take_snapshot().map_err(|e| e.to_string())?;
        if !closed.closed || closed.latest != Some(observed.0) || closed.samples != observed.1 {
            return Err("decoder render observation did not close and preserve its report".into());
        }
        log::info!("LutinRS verified native codec render-time report and observer retirement");
    }
    decoder.close().map_err(|e| e.to_string())?;
    use lutin_android_bridge::native::{FdInterest, NativeLooper, PollEvent};
    let mut looper = NativeLooper::prepare().map_err(|e| e.to_string())?;
    let token = looper
        .register(removals.try_clone_poll_fd().map_err(|e| e.to_string())?, FdInterest::Read)
        .map_err(|e| format!("YUV removal descriptor: {e:?}"))?;
    let removal_timeout = Instant::now() + Duration::from_millis(900);
    loop {
        let remaining = removal_timeout.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("native YUV decoder disconnect did not retire the observed allocation".into());
        }
        let wake = looper.poll_once(remaining).map_err(|e| e.to_string())?;
        if !matches!(wake.event, PollEvent::Ready { token: found, events }
            if found == token && events.readable())
        {
            continue;
        }
        let update = removals.drain().map_err(|e| e.to_string())?;
        if update.closed {
            return Err("native YUV removal stream closed before reader teardown".into());
        }
        let matched = match buffer_id {
            Some(id) => update.ids().any(|candidate| candidate == id),
            None => update.invalidate_all,
        };
        if matched {
            break;
        }
    }
    consumer.stop_buffer_removals().map_err(|e| format!("stop YUV removals: {e:?}"))?;
    let closed = removals.drain().map_err(|e| e.to_string())?;
    if !closed.closed || !closed.invalidate_all {
        return Err("native YUV removal stream failed to invalidate on close".into());
    }
    let mut restarted = consumer.attach_buffer_removals().map_err(|e| format!("reattach YUV removals: {e:?}"))?;
    let clean = restarted.drain().map_err(|e| e.to_string())?;
    if clean.closed || clean.invalidate_all || clean.ids().next().is_some() {
        return Err("retired reader removal events reached a new listener".into());
    }
    drop(reader);
    let destroyed = restarted.drain().map_err(|e| e.to_string())?;
    if !destroyed.closed || !destroyed.invalidate_all {
        return Err("reader destruction did not close its buffer-removal stream".into());
    }
    log::info!("LutinRS verified YUV buffer eviction after app decoder disconnect");
    if transferred {
        log::info!("LutinRS verified YUV release with a real completed sync-file");
    }
    log::info!("LutinRS verified owned YUV reader and slot lifecycle");
    log::info!("LutinRS verified native AVC surface timestamps and app-owned YUV output");
    log::info!("LutinRS verified native AVC timestamp from a synthetic audio anchor");
    verify_async_cancellation(decoders.surface.as_deref())?;
    Ok(())
}

fn verify_async_cancellation(component: Option<&core::ffi::CStr>) -> Result<(), String> {
    // A separate reader keeps this lease test independent of eviction caused
    // by the earlier decoder's actual disconnect. Limit acquired leases to two.
    let mut reader = AppYuvReader::new(AVC_SIDE, AVC_SIDE, 2).map_err(|e| format!("cancel YUV reader: {e:?}"))?;
    let (window, mut consumer) = reader.split();
    let config = AvcSurfaceConfig {
        width: AVC_SIDE as u32, height: AVC_SIDE as u32, sps: SPS, pps: PPS,
    };
    let mut decoder = match component {
        Some(name) => NativeAvcSurfaceDecoder::new_by_name(window, config, name),
        None => NativeAvcSurfaceDecoder::new(window, config),
    }.map_err(|e| e.to_string())?;
    if let Some(expected) = component {
        let actual = decoder.component_name().map_err(|e| e.to_string())?
            .ok_or("named AVC decoder lost its component name")?;
        if actual.as_c_str() != expected {
            return Err("unexpected AVC component after explicit selection".into());
        }
        log::info!("LutinRS verified explicit AVC decoder selection");
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let samples = [500_000, 600_000, 700_000];
    let mut queued = 0;
    let mut discarded = 0;
    let mut input_ended = false;
    let mut fenced = 0;
    loop {
        if Instant::now() >= deadline {
            return Err("native async YUV cancellation ran out of time".into());
        }
        if let Some(&pts) = samples.get(queued) {
            // Adjacent IDR pictures must have distinct idr_pic_id values.
            let unit = [FRAME_A, FRAME_B, FRAME_A][queued];
            if decoder.queue_access_unit(unit, pts, Duration::ZERO)
                .map_err(|e| e.to_string())? == InputResult::Queued
            {
                queued += 1;
            }
        } else if !input_ended {
            input_ended = decoder.finish_input(Duration::ZERO)
                .map_err(|e| e.to_string())? == InputResult::Queued;
        }
        match decoder.poll_output(Duration::from_millis(20)).map_err(|e| e.to_string())? {
            SurfaceVideoOutput::EndOfStream => break,
            SurfaceVideoOutput::Frame(frame) => {
                if samples.get(discarded).copied() != u64::try_from(frame.info().presentation_time_us).ok() {
                    return Err(format!("async YUV frame {discarded}: expected {:?}, got {}", samples.get(discarded), frame.info().presentation_time_us));
                }
                frame.submit().map_err(|e| e.to_string())?;
                loop {
                    if Instant::now() >= deadline {
                        return Err("decoder did not publish an app YUV slot to discard".into());
                    }
                    if let Some(pending) = consumer.try_next_async().map_err(|e| format!("cancel native YUV: {e:?}"))? {
                        fenced += usize::from(pending.acquire_fence_fd().is_some());
                        pending.discard();
                        discarded += 1;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            _ => {}
        }
    }
    if !input_ended || queued != samples.len() || discarded != samples.len()
        || consumer.try_latest().map_err(|e| format!("check cancellation: {e:?}"))?.is_some()
    {
        return Err("native async YUV cancellation did not recycle all in-flight slots".into());
    }
    decoder.close().map_err(|e| e.to_string())?;
    log::info!("LutinRS verified async YUV cancellation recycled three leases on a two-slot reader (producer fences: {fenced})");
    Ok(())
}

pub fn verify_mp4(cache: &std::path::Path, sealed_supported: bool) -> Result<FixtureDecoders, String> {
    let cache = cache.to_path_buf();
    std::thread::spawn(move || fixture_mp4(&cache, sealed_supported))
        .join()
        .map_err(|_| "AVC file fixture worker panicked".to_owned())?
}

fn fixture_mp4(cache: &std::path::Path, sealed_supported: bool) -> Result<FixtureDecoders, String> {
    use std::{
        fs,
        io::Write,
        sync::atomic::{AtomicUsize, Ordering},
    };
    // Synthetic only: same fixed YUV source, normal indexed fast-start MP4.
    const MP4: &[u8] = &include!("avc_container.inc");
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = cache.join(format!(
        "lutinrs-test-avc-{}-{index}.mp4",
        std::process::id()
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(path);
    file.write_all(MP4).map_err(|e| e.to_string())?;
    if sealed_supported {
        verify_sealed_avc(file.try_clone().map_err(|e| e.to_string())?, MP4)
            .map_err(|e| e.to_string())?;
    }
    let mut extractor =
        AvcMediaExtractor::new(file, 0, MP4.len() as u64).map_err(|e| e.to_string())?;
    if extractor.track_count() != 1 || extractor.select_avc_track(1).is_ok() {
        return Err("AVC MP4 track inventory mismatch".into());
    }
    let (reader, mut window) = offscreen()?;
    let mut decoder = extractor.open_decoder(0, &mut window, None).map_err(|e| e.to_string())?;
    if !matches!(
        decoder.flush_for_seek(),
        Err(MediaCodecError::FlushNotReady)
    ) {
        return Err("AVC decoder allowed an early flush that can lose codec configuration".into());
    }
    let mut queued = Vec::new();
    let mut ready = Vec::new();
    let mut input_ended = false;
    let mut surface_pts = None;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if Instant::now() >= deadline {
            return Err("direct AVC MP4 feed deadline".into());
        }
        if !input_ended {
            match extractor
                .queue_sample(&mut decoder, Duration::ZERO)
                .map_err(|e| e.to_string())?
            {
                AvcDecodeInput::Queued(sample) => {
                    if !sample.is_sync || sample.len == 0 || queued.len() >= 2 {
                        return Err("unexpected sample from synthetic AVC MP4".into());
                    }
                    queued.push(sample.presentation_time_us);
                }
                AvcDecodeInput::WouldBlock => {}
                AvcDecodeInput::EndOfStream => {
                    input_ended = decoder
                        .finish_input(Duration::ZERO)
                        .map_err(|e| e.to_string())?
                        == InputResult::Queued;
                }
            }
        }
        match decoder
            .poll_output(Duration::from_millis(20))
            .map_err(|e| e.to_string())?
        {
            SurfaceVideoOutput::EndOfStream => break,
            SurfaceVideoOutput::Frame(frame) => {
                let pts = frame.info().presentation_time_us;
                if ready.len() >= 2 {
                    return Err("extra AVC frame from bounded MP4 fixture".into());
                }
                ready.push(pts);
                if pts == 200_000 {
                    frame.submit().map_err(|e| e.to_string())?;
                    surface_pts = Some(200_000_000);
                } else {
                    frame.discard().map_err(|e| e.to_string())?;
                }
            }
            _ => {}
        }
    }
    if queued != [0, 200_000] || ready != queued || !input_ended {
        return Err(format!(
            "AVC MP4 direct transfer changed order: {queued:?} → {ready:?}"
        ));
    }
    let image = loop {
        if Instant::now() >= deadline {
            return Err("direct AVC MP4 frame not delivered to the app reader".into());
        }
        if let Some(image) = reader.try_acquire()? {
            break image;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let mut fmt = -1;
    status("AVC MP4 output format", unsafe { AImage_getFormat(image.0.as_ptr(), &mut fmt) })?;
    // A Surface may deliver vendor-private buffers even when the reader
    // requested YUV_420_888. Only the pixel tests need linear CPU access.
    let pixels = if fmt == 0x23 || fmt == i32::from_le_bytes(*b"YV12") {
        None
    } else {
        log::info!("AVC surface format {fmt:#x}: using software for CPU readback");
        Some(c"c2.android.avc.decoder")
    };
    let mut actual = -1;
    status("AVC MP4 output timestamp", unsafe {
        AImage_getTimestamp(image.0.as_ptr(), &mut actual)
    })?;
    if Some(actual) != surface_pts {
        return Err(format!("AVC MP4 surface timestamp mismatch: {actual}"));
    }
    drop(image);
    if reader.try_acquire()?.is_some() {
        return Err("discarded AVC MP4 frame appeared at the consumer".into());
    }
    verify_seek_resume(&mut extractor, &mut decoder, &reader)?;
    let surface = decoder.component_name().map_err(|e| e.to_string())?
        .map(|name| name.as_c_str().to_owned());
    decoder.close().map_err(|e| e.to_string())?;
    log::info!("LutinRS verified direct MP4 AVC extractor-to-surface transfer");
    Ok(FixtureDecoders { surface, pixels })
}

fn verify_sealed_avc(
    file: std::fs::File,
    payload: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::SealedAppMemory;
    const PREFIX: usize = 17;
    const SUFFIX: usize = 31;
    let file_end = PREFIX + payload.len();
    let capacity = file_end + SUFFIX;
    let source = SealedAppMemory::try_generate(c"lutinrs-avc-range", capacity, |staging| {
        staging[..PREFIX].fill(0x5c);
        staging[PREFIX..file_end].copy_from_slice(payload);
        staging[file_end..capacity].fill(0xe3);
        Ok::<usize, std::convert::Infallible>(capacity)
    })?;
    for (offset, length) in [
        (PREFIX as u64, 0),
        (u64::MAX, 2),
        (file_end as u64, SUFFIX as u64 + 1),
    ] {
        if !matches!(
            AvcMediaExtractor::from_sealed_memory(&source, offset, length),
            Err(lutin_android_bridge::native::MediaContainerError::InvalidFile)
        ) {
            return Err("out-of-range sealed AVC descriptor was admitted".into());
        }
    }
    let mut actual = AvcMediaExtractor::from_sealed_memory(
        &source, PREFIX as u64, payload.len() as u64,
    )?;
    drop(source);
    let mut expected = AvcMediaExtractor::new(file, 0, payload.len() as u64)?;
    if actual.track_count() != 1 || expected.track_count() != 1 {
        return Err("sealed AVC range track count differs".into());
    }
    let track = actual.select_avc_track(0)?;
    let control = expected.select_avc_track(0)?;
    for key in [c"width", c"height"] {
        if track.int(key).is_none() || track.int(key) != control.int(key) {
            return Err("sealed AVC range track geometry differs".into());
        }
    }
    fn compare(
        expected: &mut AvcMediaExtractor, actual: &mut AvcMediaExtractor,
        stamp: i64,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut from_file = [0u8; 8192];
        let mut from_seal = [0u8; 8192];
        let control = expected.read_sample(&mut from_file)?.ok_or("missing AVC control")?;
        let sample = actual.read_sample(&mut from_seal)?.ok_or("missing sealed AVC sample")?;
        if sample != control || !sample.is_sync || sample.presentation_time_us != stamp
            || from_seal[..sample.len] != from_file[..control.len] {
            return Err("sealed AVC sample or timestamp differs".into());
        }
        Ok(())
    }
    let first = actual.peek_sample()?.ok_or("missing AVC preview")?;
    if first.presentation_time_us != 0 || actual.peek_sample()? != Some(first)
        || !matches!(actual.read_sample(&mut []),
            Err(lutin_android_bridge::native::MediaContainerError::BufferTooSmall { required })
                if required == first.len)
        || actual.peek_sample()? != Some(first)
    {
        return Err("AVC preview changed position after repeated read or small capacity".into());
    }
    compare(&mut expected, &mut actual, 0)?;
    if actual.seek_sync(Duration::ZERO, AvcSyncSeek::Previous)? != Some(first)
        || actual.skip_sample()? != Some(first)
        || actual.peek_sample()?.map(|sample| sample.presentation_time_us) != Some(200_000)
    {
        return Err("AVC skip did not advance exactly one sample".into());
    }
    let midpoint = Duration::from_millis(100);
    let reference = expected.seek_sync(midpoint, AvcSyncSeek::Next)?
        .ok_or("missing next control sync sample")?;
    if actual.seek_sync(midpoint, AvcSyncSeek::Next)? != Some(reference)
        || reference.presentation_time_us != 200_000 {
        return Err("sealed AVC range seek went to the wrong sample".into());
    }
    compare(&mut expected, &mut actual, 200_000)?;
    let mut sentinel = [0xa1u8; 8];
    if actual.read_sample(&mut sentinel)?.is_some() || expected.read_sample(&mut sentinel)?.is_some()
        || sentinel != [0xa1; 8] {
        return Err("sealed AVC extent did not end after the two synthetic samples".into());
    }
    if actual.peek_sample()?.is_some() || actual.skip_sample()?.is_some()
        || actual.seek_sync(midpoint, AvcSyncSeek::Next)? != Some(reference)
        || actual.skip_sample()? != Some(reference) || actual.peek_sample()?.is_some()
    {
        return Err("AVC EOF or seek preserved stale sample metadata".into());
    }
    log::info!("LutinRS verified sealed AVC extent with matching sample bytes, preview, skip and seek");
    Ok(())
}

fn verify_seek_resume(
    extractor: &mut AvcMediaExtractor,
    decoder: &mut NativeAvcSurfaceDecoder<'_>,
    reader: &FixtureReader,
) -> Result<(), String> {
    decoder.flush_for_seek().map_err(|e| e.to_string())?;
    let target = Duration::from_millis(150);
    let next = extractor
        .seek_sync(target, AvcSyncSeek::Next)
        .map_err(|e| e.to_string())?
        .ok_or("missing next AVC sync sample")?;
    let earlier = extractor
        .seek_sync(target, AvcSyncSeek::Previous)
        .map_err(|e| e.to_string())?
        .ok_or("missing previous AVC sync sample")?;
    if (next.presentation_time_us, earlier.presentation_time_us) != (200_000, 0) {
        return Err("native AVC seek did not select the expected adjacent sync frames".into());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut queued = false;
    let mut ended = false;
    let mut submitted = None;
    loop {
        if Instant::now() >= deadline {
            return Err("AVC native seek fixture deadline".into());
        }
        if !queued {
            match extractor
                .queue_sample(decoder, Duration::ZERO)
                .map_err(|e| e.to_string())?
            {
                AvcDecodeInput::WouldBlock => {}
                AvcDecodeInput::Queued(sample) if sample == earlier => queued = true,
                _ => {
                    return Err(
                        "first sample after seek did not match the actual sync point".into(),
                    )
                }
            }
        } else if !ended {
            ended = decoder
                .finish_input(Duration::ZERO)
                .map_err(|e| e.to_string())?
                == InputResult::Queued;
        }
        match decoder
            .poll_output(Duration::from_millis(20))
            .map_err(|e| e.to_string())?
        {
            SurfaceVideoOutput::EndOfStream => break,
            SurfaceVideoOutput::Frame(frame) => {
                if frame.info().presentation_time_us != 0 || submitted.is_some() {
                    return Err(
                        "stream after flush emitted a stale frame or wrong timestamp".into(),
                    );
                }
                let target = TimerDeadline::after(TimerClock::Monotonic, Duration::from_millis(10))
                    .map_err(|e| e.to_string())?;
                submitted = Some(target.elapsed_timestamp().as_nanos());
                frame.submit_at(target).map_err(|e| e.to_string())?;
            }
            _ => {}
        }
    }
    if !ended {
        return Err("AVC seek replay did not finish input".into());
    }
    let stamp = submitted.ok_or("AVC seek replay did not submit a frame")?;
    let image = loop {
        if Instant::now() >= deadline {
            return Err("app reader did not receive the post-seek AVC frame".into());
        }
        if let Some(image) = reader.try_acquire()? {
            break image;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let mut observed = -1;
    status("AVC seek output timestamp", unsafe {
        AImage_getTimestamp(image.0.as_ptr(), &mut observed)
    })?;
    if observed as u128 != stamp {
        return Err("app reader saw stale pixels/timing from before the AVC seek".into());
    }
    log::info!("LutinRS verified native AVC sync seek and clean output after flush");
    Ok(())
}

pub fn verify_atomic_mux(cache: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AtomicAvcMp4Muxer, MediaContainerError, Mp4VideoOrientation};
    use std::{
        ffi::OsStr,
        fs,
        io::{Read, Write},
        sync::atomic::{AtomicUsize, Ordering},
    };
    const SOURCE: &[u8] = &include!("avc_container.inc");
    const TARGET: &str = "final.mp4";
    const PREVIOUS: &[u8] = b"previous complete app export";
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = cache.join(format!("lutinrs-mux-avc-{}-{index}", std::process::id()));
    fs::create_dir(&dir)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("source.mp4"));
            let _ = fs::remove_file(self.0.join(TARGET));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let source_path = dir.join("source.mp4");
    let target_path = dir.join(TARGET);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&source_path)?
        .write_all(SOURCE)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target_path)?
        .write_all(PREVIOUS)?;
    let mut before = fs::File::open(&target_path)?;
    let mut source = AvcMediaExtractor::new(fs::File::open(&source_path)?, 0, SOURCE.len() as u64)?;
    let format = source.select_avc_track(0)?;
    let mut scratch = [0; 4096];
    let mut samples = Vec::new();
    while let Some(info) = source.read_sample(&mut scratch)? {
        if samples.len() >= 2 {
            return Err("too many AVC samples in the mux fixture".into());
        }
        samples.push((scratch[..info.len].to_vec(), info));
    }
    if samples.len() != 2 {
        return Err("missing synthetic input for AVC remux".into());
    }
    let directory = fs::File::open(&dir)?;
    let mut aborted = AtomicAvcMp4Muxer::new(&directory, OsStr::new(TARGET), &format)?;
    let (first, before_info) = &samples[0];
    if !matches!(
        aborted.write_sample(first, before_info.presentation_time_us, false),
        Err(MediaContainerError::InvalidPacket)
    ) {
        return Err("AVC mux accepted a first frame without a sync point".into());
    }
    aborted.write_sample(first, before_info.presentation_time_us, before_info.is_sync)?;
    if !matches!(
        aborted.write_sample(first, before_info.presentation_time_us, before_info.is_sync),
        Err(MediaContainerError::InvalidPacket)
    ) {
        return Err("AVC mux accepted duplicate presentation timestamps".into());
    }
    drop(aborted);
    if fs::read(&target_path)? != PREVIOUS {
        return Err("unfinalized AVC mux replaced the previous app file".into());
    }

    let mut muxer = AtomicAvcMp4Muxer::new_with_orientation(
        &directory, OsStr::new(TARGET), &format, Mp4VideoOrientation::Deg90,
    )?;
    for (bytes, info) in &samples {
        muxer.write_sample(bytes, info.presentation_time_us, info.is_sync)?;
    }
    let first_time = samples.first().ok_or("missing AVC head sample")?.1.presentation_time_us;
    let last_time = samples.last().ok_or("missing AVC tail sample")?.1.presentation_time_us;
    let video_end = last_time.checked_add(250_000).ok_or("invalid synthetic AVC end")?;
    if !matches!(muxer.end_at(last_time), Err(MediaContainerError::InvalidPacket)) {
        return Err("AVC mux accepted a zero-duration last sample".into());
    }
    let explicit = lutin_android_bridge::native::mp4_explicit_track_end_supported();
    if explicit {
        muxer.end_at(video_end)?;
        if !matches!(muxer.end_at(video_end + 1), Err(MediaContainerError::InvalidPacket)) {
            return Err("AVC mux accepted a duplicate end marker".into());
        }
    } else if !matches!(muxer.end_at(video_end), Err(MediaContainerError::Unsupported)) {
        return Err("AVC mux did not refuse explicit timing on the old implementation".into());
    }
    if fs::read(&target_path)? != PREVIOUS {
        return Err("AVC output published before finalization".into());
    }
    muxer.finish()?;
    let mut previous = Vec::new();
    before.read_to_end(&mut previous)?;
    if previous != PREVIOUS {
        return Err("AVC commit altered an existing reader's inode".into());
    }

    let file = fs::File::open(&target_path)?;
    let length = file.metadata()?.len();
    let mut check = AvcMediaExtractor::new(file, 0, length)?;
    let exported = check.select_avc_track(0)?;
    if exported.int(c"rotation-degrees") != Some(90) {
        return Err("AVC MP4 did not retain its 90-degree playback matrix".into());
    }
    if explicit {
        let duration = exported.reported_duration()?.ok_or("AVC MP4 is missing track duration")?;
        if duration.as_micros().abs_diff(u128::try_from(video_end - first_time)?) > 34 {
            return Err("AVC MP4 did not retain the requested final sample duration".into());
        }
        log::info!("LutinRS verified explicit MP4 track end after API gating");
    }
    let mut first_input = None;
    let mut first_output = None;
    for (input, expected) in &samples {
        let actual = check
            .read_sample(&mut scratch)?
            .ok_or("missing finalized AVC sample")?;
        let input_base = *first_input.get_or_insert(expected.presentation_time_us);
        let output_base = *first_output.get_or_insert(actual.presentation_time_us);
        if actual.presentation_time_us - output_base != expected.presentation_time_us - input_base
            || actual.is_sync != expected.is_sync
            || scratch[..actual.len] != input[..]
        {
            return Err("AVC remux changed encoded samples, sync flags, or relative times".into());
        }
    }
    if check.read_sample(&mut scratch)?.is_some() {
        return Err("unexpected AVC sample in finalized MP4".into());
    }
    log::info!("LutinRS verified native atomic AVC MP4 mux and exact extracted samples with 90-degree metadata");
    Ok(())
}

pub fn verify_atomic_paired_mux(
    cache: &std::path::Path,
    audio_format: &lutin_android_bridge::native::CodecFormat,
    audio_packets: &[(Vec<u8>, u64)],
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AacMediaExtractor, AtomicAvcAacMp4Muxer, AtomicAvcError, Mp4VideoOrientation};
    use std::{
        ffi::OsStr,
        fs,
        io::Write,
        sync::atomic::{AtomicUsize, Ordering},
    };
    const SOURCE: &[u8] = &include!("avc_container.inc");
    const TARGET: &str = "paired.mp4";
    const PRIOR: &[u8] = b"previous synthetic paired export";
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = cache.join(format!("lutinrs-avc-aac-{}-{index}", std::process::id()));
    fs::create_dir(&path)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("source.mp4"));
            let _ = fs::remove_file(self.0.join(TARGET));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    let own_video = path.join("source.mp4");
    let target = path.join(TARGET);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&own_video)?
        .write_all(SOURCE)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?
        .write_all(PRIOR)?;

    let mut native_video =
        AvcMediaExtractor::new(fs::File::open(&own_video)?, 0, SOURCE.len() as u64)?;
    let video_format = native_video.select_avc_track(0)?;
    let mut video = Vec::new();
    let mut scratch = [0_u8; 4096];
    while let Some(info) = native_video.read_sample(&mut scratch)? {
        if video.len() >= 2 {
            return Err("extra synthetic AVC sample".into());
        }
        video.push((scratch[..info.len].to_vec(), info));
    }
    if video.len() != 2 || audio_packets.len() < 2 {
        return Err("fixture requires two synthetic samples on each track".into());
    }
    let audio = &audio_packets[..2];
    let audio_base = audio[0].1;
    let video_base = video[0].1.presentation_time_us;
    let parent = fs::File::open(&path)?;
    let mut incomplete =
        AtomicAvcAacMp4Muxer::new(&parent, OsStr::new(TARGET), &video_format, audio_format)?;
    incomplete.write_video_sample(&video[0].0, 0, video[0].1.is_sync)?;
    if !matches!(incomplete.finish(), Err(AtomicAvcError::Finalize(_)))
        || fs::read(&target)? != PRIOR
    {
        return Err("paired export published without an audio sample".into());
    }

    let mut samples = Vec::new();
    for (bytes, info) in &video {
        samples.push((
            info.presentation_time_us - video_base,
            true,
            info.is_sync,
            bytes.as_slice(),
        ));
    }
    for (bytes, time) in audio {
        let relative = time
            .checked_sub(audio_base)
            .ok_or("regressing synthetic audio timestamp")?;
        samples.push((i64::try_from(relative)?, false, true, bytes.as_slice()));
    }
    samples.sort_by_key(|sample| sample.0);
    let mut muxer = AtomicAvcAacMp4Muxer::new_with_orientation(
        &parent, OsStr::new(TARGET), &video_format, audio_format, Mp4VideoOrientation::Deg270,
    )?;
    for (time, is_video, sync, bytes) in samples {
        if is_video {
            muxer.write_video_sample(bytes, time, sync)?;
        } else {
            muxer.write_audio_sample(bytes, time, sync)?;
        }
    }
    let last_video = video.last().ok_or("missing video sample")?.1.presentation_time_us - video_base;
    let last_audio = i64::try_from(audio.last().ok_or("missing audio sample")?.1 - audio_base)?;
    let video_end = last_video.checked_add(190_000).ok_or("invalid video tail")?;
    let audio_end = last_audio.checked_add(64_000).ok_or("invalid audio tail")?;
    let explicit = lutin_android_bridge::native::mp4_explicit_track_end_supported();
    if explicit {
        muxer.end_video_at(video_end)?;
        if muxer.write_video_sample(&video[0].0, video_end + 1, true).is_ok() {
            return Err("paired video accepted a sample after its end marker".into());
        }
        muxer.end_audio_at(audio_end)?;
    } else {
        use lutin_android_bridge::native::MediaContainerError;
        if !matches!(muxer.end_video_at(video_end), Err(MediaContainerError::Unsupported))
            || !matches!(muxer.end_audio_at(audio_end), Err(MediaContainerError::Unsupported))
        {
            return Err("paired mux did not refuse explicit timing on the old implementation".into());
        }
    }
    if fs::read(&target)? != PRIOR {
        return Err("paired output visible before finalization".into());
    }
    muxer.finish()?;

    let video_file = fs::File::open(&target)?;
    let len = video_file.metadata()?.len();
    let mut video_out = AvcMediaExtractor::new(video_file, 0, len)?;
    let mut audio_out = AacMediaExtractor::new(fs::File::open(&target)?, 0, len)?;
    if video_out.track_count() != 2 || audio_out.track_count() != 2 {
        return Err("paired MP4 did not expose exactly two tracks".into());
    }
    let vi = (0..2)
        .find(|&index| video_out.select_avc_track(index).is_ok())
        .ok_or("missing AVC lane")?;
    let video_format = video_out.track_format(vi)?;
    if video_format.int(c"rotation-degrees") != Some(270) {
        return Err("paired MP4 did not retain its 270-degree video playback matrix".into());
    }
    let audio_format = audio_out.select_aac_track(1 - vi)?;
    if audio_format.int(c"rotation-degrees").is_some_and(|degrees| degrees != 0) {
        return Err("paired MP4 attached video rotation to the AAC track".into());
    }
    if explicit {
        for (format, end) in [(video_format, video_end), (audio_format, audio_end)] {
            let duration = format.reported_duration()?.ok_or("paired MP4 is missing track duration")?;
            if duration.as_micros().abs_diff(u128::try_from(end)?) > 34 {
                return Err("paired MP4 changed an explicit independent track duration".into());
            }
        }
        log::info!("LutinRS verified explicit MP4 track end after API gating");
    }
    for (bytes, expected) in &video {
        let actual = video_out
            .read_sample(&mut scratch)?
            .ok_or("missing paired AVC packet")?;
        if actual.presentation_time_us != expected.presentation_time_us - video_base
            || actual.is_sync != expected.is_sync
            || scratch[..actual.len] != bytes[..]
        {
            return Err("paired AVC payload, sync flag or timestamp mismatch".into());
        }
    }
    for (bytes, expected) in audio {
        let actual = audio_out
            .read_sample(&mut scratch)?
            .ok_or("missing paired AAC packet")?;
        if actual.presentation_time_us != i64::try_from(expected - audio_base)?
            || scratch[..actual.len] != bytes[..]
        {
            return Err("paired AAC payload or timestamp mismatch".into());
        }
    }
    if video_out.read_sample(&mut scratch)?.is_some()
        || audio_out.read_sample(&mut scratch)?.is_some()
    {
        return Err("paired MP4 contained unexpected sample counts".into());
    }
    log::info!("LutinRS verified native atomic AVC AAC MP4 with independent track timestamps and 270-degree video metadata");
    Ok(())
}

// Generated from two constant 160×160 YUV420P frames (61, 113, 157) using
// FFmpeg libx264 Baseline, QP 10, all intra. Only SPS/PPS and two IDRs retained.
const SPS: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0b, 0xdc, 0x28, 0x56, 0x84, 0x00, 0x00,
    0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0x28, 0x3c, 0x50, 0xae,
];
const PPS: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x68, 0xce, 0x01, 0x0c, 0xb2,
];
const FRAME_A: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x3a, 0x11, 0x8a, 0x00, 0x02, 0xbe, 0xf1,
    0xc0, 0x00, 0x42, 0xbe, 0x38, 0x00, 0x08, 0xba, 0x49, 0xc9, 0xc9, 0xc9, 0xc9, 0xc9,
    0xc9, 0xc9, 0xc9, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d,
    0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7,
    0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75,
    0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d,
    0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7,
    0x5e,
];
const FRAME_B: &[u8] = &[
    0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x82, 0x0e, 0x84, 0x62, 0x80, 0x00, 0xaf, 0xbc,
    0x70, 0x00, 0x10, 0xaf, 0x8e, 0x00, 0x02, 0x2e, 0x92, 0x72, 0x72, 0x72, 0x72, 0x72,
    0x72, 0x72, 0x72, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7,
    0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75,
    0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d,
    0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7,
    0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75,
    0xd7, 0x80,
];

fn verify_synthetic_p010() -> Result<(), String> {
    use lutin_android_bridge::native::{P010RgbaMatrix, P010Rows, P010View, PackedRgba10, YuvCrop};

    let y = [64_u16, 940, 400, 800, 64, 940, 400, 800]
        .into_iter()
        .flat_map(|word| ((word << 6) | 0x3f).to_le_bytes())
        .collect::<Vec<_>>();
    let uv = [512_u16, 512, 624, 448]
        .into_iter()
        .flat_map(|word| (word << 6).to_le_bytes())
        .collect::<Vec<_>>();
    let crop = YuvCrop { left: 1, top: 1, right: 4, bottom: 2 };
    let view = P010View::new(
        4, 2, crop,
        P010Rows { bytes: &y, stride_bytes: 8 },
        P010Rows { bytes: &uv, stride_bytes: 8 },
    ).map_err(|e| e.to_string())?;
    let mut output = [0x123; 4];
    let written = view.to_rgba10(P010RgbaMatrix::Bt709Limited, &mut output, 4)
        .map_err(|e| e.to_string())?;
    let colored = PackedRgba10::from_word(output[1]);
    if written != 3 || output[0] != u32::MAX || output[3] != 0x123
        || view.sample(1, 0) != Some([400, 624, 448])
        || !(colored.red < colored.green && colored.green < colored.blue)
    {
        return Err("synthetic 10-bit P010 conversion mismatch".into());
    }
    verify_p010_packed_destination(3, 1, &output, 4, |write| {
        view.to_hardware_rgba10(P010RgbaMatrix::Bt709Limited, write)
    })?;
    log::info!("LutinRS verified synthetic P010 to packed RGBA10 without eight-bit intermediate");
    Ok(())
}

fn verify_p010_hardware_mapping() -> Result<(), String> {
    use lutin_android_bridge::native::{P010HardwareBuffer, P010HardwareError, P010RgbaMatrix, P010Rows, P010View, YuvCrop};

    const SIDE: usize = 32;
    if !P010HardwareBuffer::is_supported(SIDE as u32, SIDE as u32)
        .map_err(|e| e.to_string())?
    {
        log::info!("LutinRS native P010 CPU allocation is not exposed by this runtime");
        return Ok(());
    }
    let mut buffer = P010HardwareBuffer::allocate(SIDE as u32, SIDE as u32)
        .map_err(|e| e.to_string())?;
    if !matches!(buffer.read(), Err(P010HardwareError::NotInitialized)) {
        return Err("newly allocated P010 exposed unwritten contents".into());
    }
    let y = core::array::from_fn::<_, { SIDE * SIDE }, _>(|i| (i % 1024) as u16);
    let uv = core::array::from_fn::<_, { SIDE * SIDE / 4 }, _>(|i| {
        [((i * 3 + 201) % 1024) as u16, ((i * 2 + 671) % 1024) as u16]
    });
    buffer.upload(&y, &uv).map_err(|e| e.to_string())?;
    if !matches!(buffer.upload(&y[..1023], &uv), Err(P010HardwareError::InvalidSamples)) {
        return Err("short P010 input was accepted".into());
    }
    let lock = buffer.read().map_err(|e| e.to_string())?;
    for (x, row) in [(0, 0), (1, 1), (2, 1), (15, 18), (31, 31)] {
        let [cb, cr] = uv[(row / 2) * (SIDE / 2) + x / 2];
        if lock.sample(x, row) != Some([y[row * SIDE + x], cb, cr]) {
            return Err(format!("native P010 sample mismatch at {x},{row}"));
        }
    }
    if lock.sample(SIDE, 0).is_some() {
        return Err("native P010 sample read outside image".into());
    }
    let crop = YuvCrop { left: 1, top: 3, right: 18, bottom: 9 };
    let mut actual = [0x777; 108];
    let mut expected = actual;
    let y_bytes: Vec<_> = y.into_iter().flat_map(|v| (v << 6).to_le_bytes()).collect();
    let uv_bytes: Vec<_> = uv.into_iter().flatten().flat_map(|v| (v << 6).to_le_bytes()).collect();
    let expected_view = P010View::new(SIDE, SIDE, crop,
        P010Rows { bytes: &y_bytes, stride_bytes: SIDE * 2 },
        P010Rows { bytes: &uv_bytes, stride_bytes: SIDE * 2 }).map_err(|e| e.to_string())?;
    let a = lock.to_rgba10(crop, P010RgbaMatrix::Bt2020NonConstantLimited, &mut actual, 18)
        .map_err(|e| e.to_string())?;
    let b = expected_view.to_rgba10(P010RgbaMatrix::Bt2020NonConstantLimited, &mut expected, 18)
        .map_err(|e| e.to_string())?;
    if a != 107 || a != b || actual != expected || actual[17] != 0x777 || actual[107] != 0x777 {
        return Err("native P010 direct output differed from synthetic source".into());
    }
    verify_p010_packed_destination(17, 6, &expected, 18, |write| {
        lock.to_hardware_rgba10(crop, P010RgbaMatrix::Bt2020NonConstantLimited, write)
    })?;
    lock.unlock().map_err(|e| e.to_string())?;
    let forgotten = buffer.read().map_err(|e| e.to_string())?;
    core::mem::forget(forgotten);
    if !matches!(buffer.read(), Err(P010HardwareError::LockOutstanding)) {
        return Err("forgotten P010 lock permitted a nested native lock".into());
    }
    drop(buffer); // Owner explicitly recovers the forgotten native lock.
    log::info!("LutinRS verified native P010 CPU planes, exclusive locking, and direct RGBA10 output");
    Ok(())
}

fn verify_p010_packed_destination(
    width: i32, height: i32, expected: &[u32], stride: usize,
    write_samples: impl FnOnce(
        &mut lutin_android_bridge::native::HardwareWrite<'_>
    ) -> Result<(), lutin_android_bridge::native::P010Error>,
) -> Result<(), String> {
    use lutin_android_bridge::native::{
        HardwareAllocationSupport, HardwareBuffer, HardwareBufferUsage, PixelFormat,
    };
    let format = PixelFormat::Rgba1010102;
    let usage = HardwareBufferUsage::CpuReadWrite;
    match HardwareBuffer::allocation_support(width, height, format, usage)
        .map_err(|e| e.to_string())? {
        HardwareAllocationSupport::Supported => {}
        _ => {
            log::info!("LutinRS packed RGBA10 native destination is not exposed by this runtime");
            return Ok(());
        }
    }
    let mut packed = HardwareBuffer::allocate(width, height, format, usage).map_err(|e| e.to_string())?;
    // SAFETY: this new owner has no aliases or unfinished producer work.
    let mut write = unsafe { packed.lock_write() }.map_err(|e| e.to_string())?;
    write_samples(&mut write).map_err(|e| e.to_string())?;
    write.unlock_sync().map_err(|e| e.to_string())?;
    // SAFETY: conversion initialized all visible bytes and unlocked
    // synchronously; no other producer or GPU sees this allocation.
    let read = unsafe { packed.lock_read() }.map_err(|e| e.to_string())?;
    for y in 0..height as usize {
        let bytes = read.row(y).ok_or("native RGBA10 output row missing")?;
        let (pixels, tail) = bytes.as_chunks::<4>();
        let words = &expected[y * stride..y * stride + width as usize];
        if !tail.is_empty() || pixels.len() != words.len()
            || pixels.iter().zip(words).any(|(pixel, word)| u32::from_le_bytes(*pixel) != *word)
        {
            return Err("native RGBA10 destination byte order or stride mismatch".into());
        }
    }
    read.unlock_sync().map_err(|e| e.to_string())?;
    log::info!("LutinRS verified direct packed RGBA10 hardware destination");
    Ok(())
}

fn verify_p010_reader_preflight() -> Result<(), String> {
    use lutin_android_bridge::native::{AndroidDataSpace, AppYuvReader, YuvReaderError};
    let color = AndroidDataSpace::from_raw(0);
    if !matches!(AppYuvReader::new_p010(31, 32, 2, color), Err(YuvReaderError::InvalidConfiguration)) {
        return Err("P010 reader accepted odd dimensions".into());
    }
    let mut reader = match AppYuvReader::new_p010(32, 32, 2, color) {
        Ok(reader) => reader,
        Err(YuvReaderError::DeviceUnsupported { .. }) => {
            log::info!("LutinRS P010 image-reader format API is not exposed by this runtime");
            return Ok(());
        }
        Err(error) => return Err(format!("native P010 reader creation: {error:?}")),
    };
    let (_, mut consumer) = reader.split();
    if consumer.try_next_async().map_err(|e| format!("native P010 empty queue: {e:?}"))?.is_some() {
        return Err("P010 reader delivered a frame without a producer".into());
    }
    log::info!("LutinRS verified native P010 image-reader construction and empty acquisition");
    Ok(())
}

fn probe_cache(raw: *mut c_void, context: *mut c_void) -> Result<std::path::PathBuf, i32> {
    use lutin_android_bridge::raw::Env;
    let env = unsafe { Env::from_raw(raw) }.map_err(|_| 1)?;
    let context = NonNull::new(context).ok_or(1)?;
    // SAFETY: Android instrumentation supplies its own live target Context.
    unsafe { env.app_cache_dir(context) }.map_err(|_| 1)
}

fn regular_probe_extractor(
    cache: &std::path::Path,
    bytes: &[u8],
) -> Result<AvcMediaExtractor, i32> {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = cache.join(format!("lutinrs-codec-probe-{}-{id}.mp4", std::process::id()));
    let mut file = std::fs::OpenOptions::new().read(true).write(true).create_new(true)
        .open(&path).map_err(|_| 1)?;
    std::fs::remove_file(&path).map_err(|_| 1)?;
    file.write_all(bytes).map_err(|_| 1)?;
    // The extractor receives only the app-private descriptor and exact
    // fixture extent. These codec probes do not test strict sealing.
    AvcMediaExtractor::new(file, 0, bytes.len() as u64).map_err(|_| 2)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkCodecConfigLength(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let Ok(cache) = probe_cache(raw, context) else { return 1 };
    check_codec_config_length(&cache).err().unwrap_or_default()
}

fn check_codec_config_length(cache: &std::path::Path) -> Result<(), i32> {
    const MP4: &[u8] = &include!("avc_container.inc");
    let mut extractor = regular_probe_extractor(cache, MP4)?;
    let format = extractor.select_avc_track(0).map_err(|_| 3)?;
    // Width exists as an integer; neither it nor an absent key is a buffer.
    if format.buffer_len(c"width", 0).map_err(|_| 4)?.is_some()
        || format
            .buffer_len(c"lutinrs-missing-key", 0)
            .map_err(|_| 4)?
            .is_some()
    {
        return Err(4);
    }
    for key in [c"csd-0", c"csd-1"] {
        let length = format
            .buffer_len(key, 65_536)
            .map_err(|_| 5)?
            .filter(|&length| length > 0)
            .ok_or(5)?;
        if format.buffer_len(key, length).map_err(|_| 6)? != Some(length)
            || format.buffer_len(key, length - 1) != Err(MediaCodecError::InvalidBuffer)
            || format.buffer(key, length - 1) != Err(MediaCodecError::InvalidBuffer)
            || format.buffer(key, length).map_err(|_| 6)?.map(|value| value.len()) != Some(length)
        {
            return Err(6);
        }
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkAvcTrackDuration(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let Ok(cache) = probe_cache(raw, context) else { return 1 };
    check_avc_track_duration(&cache).err().unwrap_or_default()
}

fn check_avc_track_duration(cache: &std::path::Path) -> Result<(), i32> {
    use lutin_android_bridge::native::MediaContainerError;
    const MP4: &[u8] = &include!("avc_container.inc");
    const EXPECTED: Duration = Duration::from_millis(400);
    let mut extractor = regular_probe_extractor(cache, MP4)?;
    if !matches!(extractor.track_format(1), Err(MediaContainerError::InvalidTrack)) {
        return Err(3);
    }
    let format = extractor.track_format(0).map_err(|_| 3)?;
    if !matches!(
        extractor.seek_sync(Duration::ZERO, AvcSyncSeek::Previous),
        Err(MediaContainerError::NoTrackSelected)
    ) {
        return Err(4);
    }
    let selected = extractor.select_avc_track(0).map_err(|_| 5)?;
    drop(extractor);
    if format.reported_duration().map_err(|_| 6)? != Some(EXPECTED)
        || selected.reported_duration().map_err(|_| 6)? != Some(EXPECTED)
        || format.int64(c"durationUs") != Some(400_000)
        || format.int(c"durationUs").is_some()
        || format.int64(c"width").is_some()
        || format.int64(c"lutinrs-absent").is_some()
    {
        return Err(6);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkAvcTrackColor(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let Ok(cache) = probe_cache(raw, context) else { return 1 };
    check_avc_track_color(&cache).err().unwrap_or_default()
}

fn check_avc_track_color(cache: &std::path::Path) -> Result<(), i32> {
    use lutin_android_bridge::native::{
        CodecColorRange, CodecColorStandard, CodecColorTransfer,
    };
    const MP4: &[u8] = &include!("avc_bt709_container.inc");
    let extractor = regular_probe_extractor(cache, MP4)?;
    let format = extractor.track_format(0).map_err(|_| 3)?;
    let color = format.video_color();
    if color.standard != Some(CodecColorStandard::Bt709)
        || color.transfer != Some(CodecColorTransfer::SdrVideo)
        || color.range != Some(CodecColorRange::Limited)
        || color.limited_sdr_matrix() != Some(YuvRgbaMatrix::Bt709Limited)
    {
        return Err(4);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkDecodedCodecSdr(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let Ok(cache) = probe_cache(raw, context) else { return 1 };
    std::thread::Builder::new()
        .spawn(move || check_decoded_codec_sdr(&cache))
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default())
}

fn check_decoded_codec_sdr(cache: &std::path::Path) -> Result<(), i32> {
    const MP4: &[u8] = &include!("avc_bt709_container.inc");
    let mut extractor = regular_probe_extractor(cache, MP4)?;
    let format = extractor.select_avc_track(0).map_err(|_| 2)?;
    let (reader, mut window) = offscreen().map_err(|_| 3)?;
    let mut decoder = NativeAvcSurfaceDecoder::from_track_format(&mut window, &format)
        .map_err(|_| 3)?;
    let limit = Instant::now() + Duration::from_secs(3);
    let mut input_ended = false;
    let decoded_color = loop {
        if Instant::now() >= limit {
            return Err(4);
        }
        if !input_ended {
            match extractor.queue_sample(&mut decoder, Duration::ZERO).map_err(|_| 4)? {
                AvcDecodeInput::EndOfStream => {
                    input_ended = decoder.finish_input(Duration::ZERO).map_err(|_| 4)? == InputResult::Queued;
                }
                AvcDecodeInput::Queued(_) | AvcDecodeInput::WouldBlock => {}
            }
        }
        match decoder.poll_output(Duration::from_millis(20)).map_err(|_| 5)? {
            SurfaceVideoOutput::Frame(frame) => {
                if frame.info().presentation_time_us != 0 {
                    return Err(5);
                }
                let output = frame.buffer_format().map_err(|_| 5)?.ok_or(5)?;
                let color = output.video_color();
                frame.submit().map_err(|_| 5)?;
                break color;
            }
            SurfaceVideoOutput::EndOfStream => return Err(5),
            _ => {}
        }
    };
    let image = loop {
        if Instant::now() >= limit {
            return Err(6);
        }
        if let Some(image) = reader.try_acquire().map_err(|_| 6)? {
            break image;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    // SAFETY: this private acquired ImageReader slot stays live, with no
    // external writer, until we finish all affected reads.
    let view = unsafe { Yuv420View::from_ndk_image(image.0) }.map_err(|_| 7)?;
    let mut rgba = [0xa5; STRIDE * SIDE];
    if view.convert_codec_sdr_rgba_into(decoded_color, &mut rgba, STRIDE).map_err(|_| 7)?
        != STRIDE * (SIDE - 1) + ROW
    {
        return Err(7);
    }
    if rgba.as_chunks::<STRIDE>().0.iter().any(|row| row[ROW..] != [0xa5; 4]) {
        return Err(8);
    }
    // Compare against independently scaled BT.709 equations for samples
    // from the actual decoded blue frame. The compressed fixture's
    // (41,240,110) YUV codes are not exact pure-blue R'G'B' after BT.709.
    for (x, y) in [(0, 0), (7, 8), (SIDE - 1, SIDE - 1)] {
        let [luma, cb, cr] = view.sample(x, y).ok_or(8)?;
        let y_scaled = (f64::from(luma) - 16.0) * 255.0 / 219.0;
        let cb_scaled = (f64::from(cb) - 128.0) * 255.0 / 224.0;
        let cr_scaled = (f64::from(cr) - 128.0) * 255.0 / 224.0;
        let reference = [
            y_scaled + 1.5748 * cr_scaled,
            y_scaled - (0.0722 * 1.8556 * cb_scaled + 0.2126 * 1.5748 * cr_scaled) / 0.7152,
            y_scaled + 1.8556 * cb_scaled,
        ];
        let offset = y * STRIDE + x * 4;
        let [r, g, b, alpha]: [u8; 4] = rgba[offset..offset + 4].try_into().map_err(|_| 8)?;
        if alpha != 255 || b < 230 || b.saturating_sub(r.max(g)) < 180
            || [r, g, b].into_iter().zip(reference).any(|(value, expected)| {
                value.abs_diff(expected.round().clamp(0.0, 255.0) as u8) > 2
            })
        {
            // These are fixture-generated pixels, not app or screen content.
            log::warn!("SDR blue fixture at {x},{y}: YUV={luma},{cb},{cr}; RGBA={r},{g},{b},{alpha}");
            return Err(8);
        }
    }
    let mut destination = HardwareBuffer::allocate(
        AVC_SIDE, AVC_SIDE, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite,
    ).map_err(|_| 10)?;
    // SAFETY: fresh app-owned buffer, no GPU operations, aliases or other
    // producers; this fixture owns all access to it.
    let mut lock = unsafe { destination.lock_write() }.map_err(|_| 10)?;
    let invalid_color = lutin_android_bridge::native::CodecVideoColor {
        transfer: Some(lutin_android_bridge::native::CodecColorTransfer::Pq),
        ..decoded_color
    };
    if view.convert_codec_sdr_rgba_into_hardware(invalid_color, &mut lock)
        != Err(lutin_android_bridge::native::YuvRgbaError::UnsupportedCodecColor)
    {
        return Err(11);
    }
    view.convert_codec_sdr_rgba_into_hardware(decoded_color, &mut lock)
        .map_err(|_| 11)?;
    lock.unlock_sync().map_err(|_| 12)?;
    // SAFETY: the visible RGBA bytes were initialized, and the exclusive
    // write lock has finished synchronously. Do not read native padding.
    let output = unsafe { destination.lock_read() }.map_err(|_| 12)?;
    for row in 0..SIDE {
        if output.row(row) != Some(&rgba[row * STRIDE..row * STRIDE + ROW]) {
            return Err(13);
        }
    }
    output.unlock_sync().map_err(|_| 14)?;

    let tile = view.subcrop(lutin_android_bridge::native::YuvCrop {
        left: 3, top: 5, right: 8, bottom: 9,
    }).map_err(|_| 15)?;
    let mut tile_buffer = HardwareBuffer::allocate(
        5, 4, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite,
    ).map_err(|_| 16)?;
    // SAFETY: fresh app-owned tile, no GPU work, aliases or other writers.
    let mut tile_lock = unsafe { tile_buffer.lock_write() }.map_err(|_| 16)?;
    tile.convert_codec_sdr_rgba_into_hardware(decoded_color, &mut tile_lock).map_err(|_| 17)?;
    tile_lock.unlock_sync().map_err(|_| 18)?;
    // SAFETY: conversion just initialized every visible pixel; do not read padding.
    let tile_result = unsafe { tile_buffer.lock_read() }.map_err(|_| 18)?;
    for row in 0..4 {
        let from = (row + 5) * STRIDE + 3 * 4;
        if tile_result.row(row) != Some(&rgba[from..from + 5 * 4]) {
            return Err(19);
        }
    }
    tile_result.unlock_sync().map_err(|_| 20)?;
    log::info!("LutinRS verified odd-origin YUV subcrop directly into a tile hardware buffer");
    drop(image);
    decoder.close().map_err(|_| 9)?;
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkFullRangeYuvSdr(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{CodecColorRange, CodecColorStandard, CodecColorTransfer, CodecVideoColor, YuvPlaneBytes};
    let plane = |bytes, row_stride| YuvPlaneBytes { bytes, row_stride, pixel_stride: 1 };
    let Ok(view) = Yuv420View::new(
        4, 2, YuvCrop { left: 1, top: 1, right: 4, bottom: 2 },
        plane(&[0, 1, 2, 3, 91, 120, 0, 255], 4),
        plane(&[96, 128], 2),
        plane(&[176, 128], 2),
    ) else { return 861 };
    for (standard, color) in [
        (CodecColorStandard::Bt601Ntsc, [187, 97, 63, 255]),
        (CodecColorStandard::Bt709, [196, 104, 61, 255]),
    ] {
        let metadata = CodecVideoColor {
            standard: Some(standard), transfer: Some(CodecColorTransfer::SdrVideo), range: Some(CodecColorRange::Full),
        };
        if metadata.limited_sdr_matrix().is_some() { return 862; }
        let Some(matrix) = metadata.explicit_sdr_matrix() else { return 863 };
        let mut rgba = [0x55_u8; 21];
        if view.convert_rgba_into(matrix, &mut rgba, 21) != Ok(12)
            || rgba[..4] != color || rgba[4..8] != [0, 0, 0, 255]
            || rgba[8..12] != [255; 4] || rgba[12..] != [0x55; 9]
        {
            return 864;
        }
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkFullRangeP010(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{P010RgbaMatrix, P010Rows, P010View, PackedRgba10};
    let mut y = [0_u8; 16];
    let mut uv = [0_u8; 8];
    // P010 stores the 10-bit sample in the high half of each LE word;
    // the deliberately nonzero low six bits must not affect conversion.
    for (slot, sample) in y.as_chunks_mut::<2>().0.iter_mut().zip([1_u16, 2, 3, 4, 512, 480, 0, 1023]) {
        *slot = ((sample << 6) | 0x35).to_le_bytes();
    }
    for (slot, sample) in uv.as_chunks_mut::<2>().0.iter_mut().zip([384_u16, 704, 512, 512]) {
        *slot = ((sample << 6) | 0x35).to_le_bytes();
    }
    let Ok(view) = P010View::new(
        4, 2, YuvCrop { left: 1, top: 1, right: 4, bottom: 2 },
        P010Rows { bytes: &y, stride_bytes: 8 }, P010Rows { bytes: &uv, stride_bytes: 8 },
    ) else { return 871 };
    for (matrix, expected) in [
        (P010RgbaMatrix::Bt601Full, [749, 387, 253]),
        (P010RgbaMatrix::Bt709Full, [782, 414, 242]),
        (P010RgbaMatrix::Bt2020NonConstantFull, [763, 391, 239]),
    ] {
        let mut rgba = [0x55_5555_u32; 6];
        if view.to_rgba10(matrix, &mut rgba, 6) != Ok(3) || rgba[3..] != [0x55_5555; 3] {
            return 872;
        }
        let [color, black, white] = [rgba[0], rgba[1], rgba[2]].map(PackedRgba10::from_word);
        if [color.red, color.green, color.blue] != expected || color.alpha != 3
            || [black.red, black.green, black.blue] != [0; 3] || black.alpha != 3
            || [white.red, white.green, white.blue] != [1023; 3] || white.alpha != 3
        {
            return 873;
        }
    }
    0
}
