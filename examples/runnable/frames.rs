use lutin_android_bridge::{InterfaceSpec, Method};
pub const DO_FRAME: Method<'static> = Method {
    name: "doFrame",
    params: &["J"],
    ret: "V",
};
pub const FRAME_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/RenderFrame;",
    "Landroid/view/Choreographer$FrameCallback;",
    &[DO_FRAME],
);

pub const RUN_HANDLER: Method<'static> = Method {
    name: "run",
    params: &[],
    ret: "V",
};
pub const HANDLER_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/PostedHandler;",
    "Ljava/lang/Runnable;",
    &[RUN_HANDLER],
);

pub const ACCEPT_BOOLEAN: Method<'static> = Method {
    name: "accept",
    params: &["Ljava/lang/Object;"],
    ret: "V",
};
pub const BOOLEAN_CONSUMER_SPEC: InterfaceSpec<'static> = InterfaceSpec::new(
    "Ldev/lutinrs/runnable/SmokeVoipConsumer;",
    "Ljava/util/function/Consumer;",
    &[ACCEPT_BOOLEAN],
);

#[cfg(target_os = "android")]
#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyHardwareWriteRegion(
    _: *mut core::ffi::c_void, _: *mut core::ffi::c_void,
) -> i32 {
    use lutin_android_bridge::native::{
        HardwareBuffer, HardwareBufferError, HardwareBufferUsage, PixelFormat, PixelRect,
    };
    let Ok(mut buffer) = HardwareBuffer::allocate(7, 5, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite)
        else { return 1; };
    let Ok(mut whole) = (unsafe { buffer.lock_write() }) else { return 2; };
    if whole.write_packed(&[17; 7 * 5 * 4]).is_err() || whole.unlock_sync().is_err() { return 3; }
    let Some(invalid) = PixelRect::new(2, 1, 8, 3) else { return 4; };
    if !matches!(unsafe { buffer.lock_write_region(invalid) }, Err(HardwareBufferError::InvalidRegion)) {
        return 5;
    }
    let Some(rect) = PixelRect::new(2, 1, 5, 3) else { return 6; };
    let Ok(mut region) = (unsafe { buffer.lock_write_region(rect) }) else { return 7; };
    if region.region() != rect || region.row_mut(2).is_some() { return 8; }
    for row in 0..2 {
        let Some(bytes) = region.row_mut(row) else { return 9; };
        if bytes.len() != 12 { return 10; }
        for byte in bytes { byte.write(93); }
    }
    if region.unlock_sync().is_err() { return 11; }
    // SAFETY: whole visible data was initialized, and both writes completed synchronously.
    let Ok(read) = (unsafe { buffer.lock_read() }) else { return 12; };
    for y in 0usize..5 {
        let Some(row) = read.row(y) else { return 13; };
        let (pixels, extra) = row.as_chunks::<4>();
        if pixels.len() != 7 || !extra.is_empty() { return 16; }
        for (x, pixel) in pixels.iter().enumerate() {
            let expected = if (1..3).contains(&y) && (2..5).contains(&x) { 93 } else { 17 };
            if *pixel != [expected; 4] { return 14; }
        }
    }
    if read.unlock_sync().is_err() { return 15; }
    0
}
