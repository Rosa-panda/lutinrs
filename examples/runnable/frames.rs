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
        HardwareBuffer, HardwareBufferError, HardwareBufferUsage, LayoutError, PixelFormat, PixelRect,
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
    if region.row_mut(0).is_none_or(|bytes| bytes.len() != 12) { return 9; }
    if !matches!(region.write_strided(&[71; 27], 16),
        Err(HardwareBufferError::Layout(LayoutError::InvalidDataLength)))
    {
        return 10;
    }
    if region.unlock_sync().is_err() { return 11; }
    // The rejected source has one full row but is truncated in the second.
    // Observe the first row before any successful region write can hide it.
    let Ok(before) = (unsafe { buffer.lock_read() }) else { return 17; };
    if before.row(1).is_none_or(|row| row.iter().any(|&byte| byte != 17))
        || before.unlock_sync().is_err()
    {
        return 18;
    }
    let mut source = [240; 28];
    source[..12].fill(93);
    source[16..].fill(101);
    let Ok(mut region) = (unsafe { buffer.lock_write_region(rect) }) else { return 19; };
    if region.write_strided(&source, 16).is_err() || region.unlock_sync().is_err() { return 20; }
    // SAFETY: whole visible data was initialized, and both writes completed synchronously.
    let Ok(read) = (unsafe { buffer.lock_read() }) else { return 12; };
    for y in 0usize..5 {
        let Some(row) = read.row(y) else { return 13; };
        let (pixels, extra) = row.as_chunks::<4>();
        if pixels.len() != 7 || !extra.is_empty() { return 16; }
        for (x, pixel) in pixels.iter().enumerate() {
            let expected = if (2..5).contains(&x) {
                match y { 1 => 93, 2 => 101, _ => 17 }
            } else { 17 };
            if *pixel != [expected; 4] { return 14; }
        }
    }
    if read.unlock_sync().is_err() { return 15; }
    let Ok(mut partial) = HardwareBuffer::allocate(
        7, 5, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite,
    ) else { return 21; };
    let Ok(mut write) = (unsafe { partial.lock_write_region(rect) }) else { return 22; };
    if write.write_strided(&source, 16).is_err() || write.unlock_sync().is_err() { return 23; }
    // SAFETY: only this rectangle was written; no other CPU/GPU users exist.
    if !matches!(unsafe { partial.lock_read_region(invalid) }, Err(HardwareBufferError::InvalidRegion)) {
        return 24;
    }
    let Ok(crop) = (unsafe { partial.lock_read_region(rect) }) else { return 25; };
    if crop.region() != rect || crop.row(2).is_some()
        || crop.row(0) != Some(&[93; 12][..]) || crop.row(1) != Some(&[101; 12][..])
    {
        return 26;
    }
    let mut output = [55; 32];
    if !matches!(crop.copy_to_strided(&mut output[..27], 16),
        Err(HardwareBufferError::Layout(LayoutError::InvalidDataLength)))
        || output != [55; 32]
    {
        return 27;
    }
    if crop.copy_to_strided(&mut output, 16).is_err()
        || output[..12] != [93; 12] || output[12..16] != [55; 4]
        || output[16..28] != [101; 12] || output[28..] != [55; 4]
        || crop.unlock_sync().is_err()
    {
        return 28;
    }
    0
}
