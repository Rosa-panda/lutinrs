//! Opt-in, offscreen debug measurement. No camera, files or network.
use lutin_android_bridge::native::{CodecOutput, EglDisplay, NativeAvcSurfaceEncoder, VideoMode};
use std::{
    collections::BTreeMap,
    error::Error,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Clears `RUNNING` when dropped, also when `measure` panics, so a later
/// launch in the same process can start the bench again.
struct RunningGuard;
impl Drop for RunningGuard {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

pub(super) fn start() {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let guard = RunningGuard;
    // A failed spawn drops the closure, and the guard with it.
    if let Err(e) = std::thread::Builder::new()
        .name("avc-bench".into())
        .spawn(move || {
            let _guard = guard;
            for mode in [VideoMode::P1080x60, VideoMode::P1440x30] {
                if let Err(error) = measure(mode) {
                    log::error!("AVC bench {mode:?}: {error}");
                }
            }
            log::info!("AVC bench finished");
        })
    {
        log::error!("AVC bench worker: {e}");
    }
}

#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClear(mask: u32);
    fn glGetError() -> u32;
    fn glEnable(cap: u32);
    fn glScissor(x: i32, y: i32, width: i32, height: i32);
}

#[derive(Default)]
struct Measurements {
    submitted: BTreeMap<i64, Instant>,
    delays_us: Vec<u128>,
    bytes: usize,
    ended: bool,
}
impl Measurements {
    fn accept(&mut self, output: CodecOutput<'_>) -> Result<(), Box<dyn Error>> {
        if let CodecOutput::Packet(packet) = output {
            let info = packet.info();
            if !info.is_config() && !packet.bytes().is_empty() {
                let start = self
                    .submitted
                    .remove(&info.presentation_time_us)
                    .ok_or("unknown/duplicate PTS")?;
                self.delays_us.push(start.elapsed().as_micros());
                self.bytes += packet.bytes().len();
            }
            self.ended |= info.is_eos();
            packet.release()?;
        }
        Ok(())
    }
}

fn measure(mode: VideoMode) -> Result<(), Box<dyn Error>> {
    let (w, h, fps, bitrate) = mode.settings();
    let mut encoder = NativeAvcSurfaceEncoder::new(mode.encoder(bitrate))?;
    let count = fps * 10;
    let mut stats = Measurements::default();
    let start;
    {
        let (window, mut drain) = encoder.split()?;
        let display = EglDisplay::initialize_default()?;
        let config = display.recordable_window_config()?;
        let mut surface = config.window(window)?;
        if surface.size()? != (w as i32, h as i32) {
            return Err("wrong EGL dimensions".into());
        }
        let mut context = config.context()?;
        let mut current = context.bind(&mut surface)?;
        // SAFETY: this worker exclusively owns the bound GL context throughout.
        unsafe { glEnable(0x0C11) } // GL_SCISSOR_TEST
        start = Instant::now();
        for frame in 0..count {
            let due = start + Duration::from_secs_f64(frame as f64 / fps as f64);
            while let Some(left) = due.checked_duration_since(Instant::now()) {
                stats.accept(drain.poll(left.min(Duration::from_millis(4)))?)?;
            }
            if start.elapsed() > Duration::from_secs(20) {
                return Err("render deadline".into());
            }
            // Moving synthetic stripes, not a camera workload or an image-quality test.
            for band in 0..32 {
                let phase = ((band * 7 + frame) % 64) as f32 / 63.0;
                unsafe {
                    glScissor((band * w / 32) as i32, 0, (w / 32) as i32, h as i32);
                    glClearColor(phase, 1.0 - phase, phase * 0.5, 1.0);
                    glClear(0x4000);
                }
            }
            if unsafe { glGetError() } != 0 {
                return Err("GL rendering failed".into());
            }
            let pts = 1_000_000 + u64::from(frame) * 1_000_000 / u64::from(fps);
            stats.submitted.insert(pts as i64, Instant::now());
            current.swap_at_presentation_time(Duration::from_micros(pts))?;
            stats.accept(drain.poll(Duration::ZERO)?)?;
        }
        current.unbind()?;
    }
    encoder.finish_input()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while !stats.ended {
        if Instant::now() >= deadline {
            return Err("EOS deadline".into());
        }
        stats.accept(encoder.poll_output(Duration::from_millis(10))?)?;
    }
    let elapsed = start.elapsed().as_secs_f64();
    encoder.close()?;
    stats.delays_us.sort_unstable();
    let n = stats.delays_us.len();
    if n == 0 {
        return Err("no encoded frames".into());
    }
    let percentile = |pct: usize| stats.delays_us[(n * pct).div_ceil(100) - 1];
    log::info!("AVC bench {w}x{h}@{fps}: {n}/{count} packets, {:.2} fps, {:.0} kbps, submit-to-packet p50={}us p95={}us, missing={}",
        n as f64 / elapsed, stats.bytes as f64 * 0.008 / elapsed, percentile(50_usize), percentile(95), stats.submitted.len());
    Ok(())
}
