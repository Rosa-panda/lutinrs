use lutin_android_bridge::native::{
    CancellableSyncFenceWait, EglDisplay, EglSurfaceKind, HardwareBuffer, HardwareBufferUsage,
    NativeEventCounter, PixelFormat, SyncFenceStatus,
};
use std::{ffi::c_void, num::NonZeroU64, time::Duration};

#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glClearColor(red: f32, green: f32, blue: f32, alpha: f32);
    fn glClear(mask: u32);
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkNativeFenceCancellation(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    std::thread::Builder::new()
        .name("gpu-wait-cancel-fixture".into())
        .spawn(check_fence)
        .ok()
        .and_then(|worker| worker.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default())
}

fn check_fence() -> Result<(), i32> {
    let display = EglDisplay::initialize_default().map_err(|_| 2)?;
    let config = display
        .rgba8_config(EglSurfaceKind::Pbuffer)
        .map_err(|_| 2)?;
    let mut surface = config.pbuffer(8, 8).map_err(|_| 3)?;
    let mut context = config.context().map_err(|_| 3)?;
    let mut current = context.bind(&mut surface).map_err(|_| 3)?;
    let mut buffer = HardwareBuffer::allocate(
        8,
        8,
        PixelFormat::Rgba8888,
        HardwareBufferUsage::GpuRenderTarget,
    )
    .map_err(|_| 4)?;
    // No read of uninitialized texture contents: glClear only touches
    // the privately owned pbuffer, and this context owns the sync point.
    let mut texture = unsafe { current.import_hardware_texture(&mut buffer) }.map_err(|_| 5)?;
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(0x4000); // GL_COLOR_BUFFER_BIT
    }
    let fence = texture.completion_sync_fence().map_err(|_| 6)?;
    if fence
        .wait_for_signal(Duration::from_secs(1))
        .map_err(|_| 7)?
        != SyncFenceStatus::Signaled
    {
        return Err(7);
    }
    let mut cancelled = NativeEventCounter::new().map_err(|_| 8)?;
    cancelled
        .sender()
        .and_then(|writer| writer.notify(NonZeroU64::MIN))
        .map_err(|_| 8)?;
    if fence
        .wait_cancellable(Duration::ZERO, &cancelled)
        .map_err(|_| 9)?
        != CancellableSyncFenceWait::Cancelled
        || cancelled.try_take().map_err(|_| 9)? != Some(NonZeroU64::MIN)
    {
        return Err(9);
    }
    if fence
        .wait_cancellable(Duration::ZERO, &cancelled)
        .map_err(|_| 10)?
        != CancellableSyncFenceWait::Observed(SyncFenceStatus::Signaled)
    {
        return Err(10);
    }
    Ok(())
}
