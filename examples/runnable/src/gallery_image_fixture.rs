//! Disposable instrumentation-only MediaStore image, never existing media.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, android::{GalleryImageError, GalleryImageFormat, PublishedGalleryImage}};

static GALLERY_RECEIPT: std::sync::Mutex<Option<PublishedGalleryImage>> = std::sync::Mutex::new(None);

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
    let length = uri.len() as i32;
    let Ok(mut slot) = GALLERY_RECEIPT.lock() else { return -7; };
    *slot = Some(image);
    length
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_offerGalleryReceiptProbe(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, last: u8,
) -> i32 {
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    let Ok(Some(main)) = env.android_main_thread() else { return 2; };
    let Ok(mut slot) = GALLERY_RECEIPT.lock() else { return 3; };
    let Some(image) = slot.take() else { return 4; };
    drop(slot);
    // Never hold the fixture lock across the JNI call, which can reenter Java.
    let result = unsafe { main.show_published_gallery_image_sharesheet(activity, &image) };
    if last == 0 {
        let Ok(mut slot) = GALLERY_RECEIPT.lock() else { return 5; };
        *slot = Some(image);
    }
    if result == Ok(true) { 0 } else { 6 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_publishGalleryFailureProbe(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, mode: i32,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return -1; };
    let result = unsafe {
        env.publish_gallery_image(context, "lutinrs-rollback.png", GalleryImageFormat::Png, b"fixture", 7)
    };
    match (mode, result) {
        (0, Err(GalleryImageError::Bridge(Error::PendingException))) => 0,
        (1, Err(GalleryImageError::Write(error))) if error.raw_os_error() == Some(9) => 0,
        (2, Err(GalleryImageError::UnexpectedUpdateCount(0))) => 0,
        _ => -2,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_publishGalleryRangeProbe(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void,
    fd: i32, length: i32, output: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{GalleryImageFileRange, GalleryImageTarget};
    use std::os::fd::BorrowedFd;
    let (Ok(env), Some(context), Some(output), Ok(length)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(context), NonNull::new(output), u64::try_from(length),
    ) else { return -1; };
    if fd < 0 { return -2; }
    // SAFETY: the test caller keeps its private source descriptor open.
    let Ok(owned) = (unsafe { BorrowedFd::borrow_raw(fd) }).try_clone_to_owned() else { return -3; };
    let file = std::fs::File::from(owned);
    let source = GalleryImageFileRange { file: &file, offset: 3, length };
    let mut scratch = [0; 7];
    if !matches!(unsafe {
        env.publish_gallery_image_file_range(context, "lutinrs-range.png", GalleryImageFormat::Png,
            GalleryImageFileRange { offset: u64::MAX, ..source }, length, &mut scratch)
    }, Err(GalleryImageError::InvalidSourceRange)) { return -4; }
    let Ok(target) = GalleryImageTarget::pictures_album("lutinrs-range.png", "LutinRS Test 写真")
        else { return -7; };
    let image = match unsafe {
        env.publish_gallery_image_file_range_to(context, target, GalleryImageFormat::Png,
            source, length, &mut scratch)
    } {
        Ok(image) => image,
        Err(error) => {
            log::error!("MediaStore range publication fixture: {error}");
            return -5;
        }
    };
    let uri = image.as_uri().as_bytes();
    if unsafe { env.byte_array_region_from(output, 0, uri) }.is_err() { return -6; }
    uri.len() as i32
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_GallerySharesheetFixture_publishGif(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, input: *mut c_void,
    length: i32, output: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::GalleryImageTarget;
    if !super::is_virtual_smoke_device() { return -1; }
    let (Ok(env), Some(context), Some(input), Some(output), Ok(length)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(context), NonNull::new(input),
        NonNull::new(output), usize::try_from(length),
    ) else { return -2; };
    let mut storage = [0; 512];
    let Some(bytes) = storage.get_mut(..length) else { return -3; };
    if unsafe { env.byte_array_region_into(input, 0, bytes) }.is_err() { return -4; }
    if !bytes.starts_with(b"GIF89a") { return -5; }
    let Ok(target) = GalleryImageTarget::pictures_album("lutinrs-chooser-fixture.gif", "LutinRS Chooser CI")
        else { return -6; };
    let image = match unsafe { env.publish_gallery_image_to(context, target, GalleryImageFormat::Gif, bytes, length) } {
        Ok(image) => image,
        Err(error) => {
            log::error!("GIF sharesheet fixture publication: {error}");
            return -7;
        }
    };
    let uri = image.as_uri().as_bytes();
    if unsafe { env.byte_array_region_from(output, 0, uri) }.is_err() { return -8; }
    let length = uri.len() as i32;
    let Ok(mut slot) = GALLERY_RECEIPT.lock() else { return -9; };
    *slot = Some(image);
    length
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_GallerySharesheetFixture_offerGif(
    raw: *mut c_void, class: *mut c_void, activity: *mut c_void, last: u8,
) -> i32 {
    Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_offerGalleryReceiptProbe(raw, class, activity, last)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_GallerySharesheetFixture_clearGifReceipt(
    _: *mut c_void, _: *mut c_void,
) {
    if let Ok(mut slot) = GALLERY_RECEIPT.lock() { let _ = slot.take(); }
}
