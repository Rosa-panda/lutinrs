//! CI fixture for static metadata from an explicitly configured virtual camera.
use core::ffi::c_void;
use lutin_android_bridge::native::{
    CameraCharacteristicsSource, CameraMetadataError, CameraStreamDirection, CameraStreamMode,
};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyStaticCameraMetadata(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    let checked = || -> Result<i32, CameraMetadataError> {
        let mut source = CameraCharacteristicsSource::new()?;
        // CI provides exactly one software-emulated, non-removable camera.
        // No enumeration or capture operation is performed.
        let mut catalog = source.characteristics(c"0")?;
        drop(source);
        let mut view = catalog.view();
        let tags = view.tags()?;
        if tags.is_empty() {
            return Ok(2);
        }
        let Some(modes) = view.stream_catalog()? else {
            return Ok(3);
        };
        let expected: Vec<CameraStreamMode> = modes.collect();
        if !expected
            .iter()
            .any(|mode| mode.direction == CameraStreamDirection::Output)
        {
            return Ok(4);
        }
        let mut copied = view.try_snapshot()?;
        drop(catalog);
        let mut second = copied.view();
        let Some(modes) = second.stream_catalog()? else {
            return Ok(5);
        };
        Ok(if modes.eq(expected) { 0 } else { 6 })
    };
    checked().unwrap_or(1)
}
