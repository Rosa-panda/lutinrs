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

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_readFixture(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    intent: *mut c_void,
    scenario: i32,
) -> i32 {
    use lutin_android_bridge::{native::AtomicFileCommitError, raw::android::{DocumentImportError, DocumentSelection}};
    use std::{ffi::OsStr, fs, path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};
    const PAYLOAD: &[u8] = b"LutinRS import fixture";
    const SENTINEL: &[u8] = b"keep existing";
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    // SAFETY: live JNI frame in the private ART fixture.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 10 };
    let Some(context) = NonNull::new(context) else { return 11 };
    // SAFETY: locally synthesized one-request selection; provider is in the test APK.
    let Ok(result) = (unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) }) else { return 12 };
    let Ok(DocumentSelection::SelectedContentUri(document)) = result.document_selection(31) else { return 13 };
    let Ok(cache) = (unsafe { env.app_cache_dir(context) }) else { return 14 };
    let root = cache.join(format!("lutinrs-import-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    if fs::create_dir(&root).is_err() {
        return 15;
    }
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            // Only the two known synthetic files owned by this test.
            let _ = fs::remove_file(self.0.join("old"));
            let _ = fs::remove_file(self.0.join("new"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let Ok(directory) = fs::File::open(&root) else { return 16 };
    if fs::write(root.join("old"), SENTINEL).is_err() {
        return 17;
    }
    let target = if scenario == 3 { "old" } else { "new" };
    let limit = if scenario == 2 { 5 } else { PAYLOAD.len() as u64 };
    // SAFETY: ephemeral valid private directory and synthetic app-owned picker result.
    let staged = unsafe { env.stage_selected_document_import(context, &document, &directory,
        OsStr::new(target), limit) };
    match (scenario, staged) {
        (0, Ok(Some(import))) => {
            if root.join("new").exists() || import.bytes() != PAYLOAD.len() as u64
                    || !import.reliable_provider_status() || import.commit_if_absent().is_err()
                    || !fs::read(root.join("new")).is_ok_and(|bytes| bytes == PAYLOAD) {
                return 18;
            }
        }
        (1, Err(DocumentImportError::ProviderReportedReadError))
        | (2, Err(DocumentImportError::ByteLimitExceeded)) => {
            if root.join("new").exists() {
                return 19;
            }
        }
        (3, Ok(Some(import))) => {
            if !matches!(import.commit_if_absent(), Err(AtomicFileCommitError::BeforePublish(error))
                if error.kind() == std::io::ErrorKind::AlreadyExists) {
                return 20;
            }
        }
        _ => {
            let _ = env.discard_pending_exception();
            return 21;
        }
    }
    // Success with a new name leaves two files; failure must also clean up staging.
    if !fs::read(root.join("old")).is_ok_and(|bytes| bytes == SENTINEL)
            || !fs::read_dir(&root).is_ok_and(|entries| entries.count() == if scenario == 0 { 2 } else { 1 }) {
        return 22;
    }
    0
}
