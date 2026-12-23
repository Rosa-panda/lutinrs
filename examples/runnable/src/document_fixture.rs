//! The isolated ART fixture writes only fixed synthetic bytes to an app-owned pipe.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{
    android::{CreatedDocumentWriteError, DocumentCreation},
    Env,
};
use std::io::Write;

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_writeFixture(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    intent: *mut c_void,
    fail: u8,
) -> i32 {
    // SAFETY: this JNI frame belongs to the non-exported test-only provider.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else {
        return 1;
    };
    let Some(context) = NonNull::new(context) else {
        return 2;
    };
    // SAFETY: this fixture supplies the fixed app-owned synthetic save result.
    let Ok(result) = (unsafe { env.borrow_activity_result(32, -1, NonNull::new(intent)) }) else {
        return 3;
    };
    let Ok(DocumentCreation::Created(document)) = (unsafe { result.document_creation(32) }) else {
        return 4;
    };
    // SAFETY: all URI/Context/descriptor data belong to this local fixture.
    let written = unsafe {
        env.write_created_document(context, document, |fd| {
            let mut writer = std::fs::File::from(fd.try_clone_to_owned()?);
            if fail != 0 {
                writer.write_all(b"LutinRS pipe")?;
                Err(std::io::Error::other("synthetic abort"))
            } else {
                writer.write_all(b"LutinRS pipe fixture")
            }
        })
    };
    match (fail != 0, written) {
        (false, Ok(Some(()))) | (true, Err(CreatedDocumentWriteError::Write(_))) => 0,
        _ => {
            // A JNI exception is represented by a nonzero fixture status.
            let _ = env.discard_pending_exception();
            5
        }
    }
}
