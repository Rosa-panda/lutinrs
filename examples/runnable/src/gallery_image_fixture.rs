//! Disposable instrumentation-only MediaStore image, never existing media.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, android::{GalleryImageError, GalleryImageFormat}};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_publishGalleryProbe(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, input: *mut c_void,
    length: i32, output: *mut c_void,
) -> i32 {
    let (Ok(env), Some(context), Some(input), Some(output)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(context),
        NonNull::new(input), NonNull::new(output),
    ) else { return -1; };
    let mut bytes = [0; 4096];
    let Ok(length) = usize::try_from(length) else { return -2; };
    let Some(bytes) = bytes.get_mut(..length) else { return -2; };
    if bytes.is_empty() || unsafe { env.byte_array_region_into(input, 0, bytes) }.is_err() { return -3; }
    if !matches!(unsafe {
        env.publish_gallery_image(context, "lutinrs-probe.png", GalleryImageFormat::Png, bytes, length - 1)
    }, Err(GalleryImageError::ByteLimitExceeded)) { return -4; }
    let image = match unsafe {
        env.publish_gallery_image(context, "lutinrs-probe.png", GalleryImageFormat::Png, bytes, length)
    } {
        Ok(image) => image,
        Err(error) => {
            log::error!("MediaStore publication fixture: {error}");
            return -5;
        }
    };
    let uri = image.as_uri().as_bytes();
    if unsafe { env.byte_array_region_from(output, 0, uri) }.is_err() { return -6; }
    uri.len() as i32
}
