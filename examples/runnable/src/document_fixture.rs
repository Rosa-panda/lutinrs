//! The isolated ART fixture writes only fixed synthetic bytes to an app-owned pipe.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{
    android::{CreatedDocumentWriteError, DocumentCreation},
    Env,
};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

static PROVIDER_OPEN_ENTERED: AtomicBool = AtomicBool::new(false);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_readMimeFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::{android::DocumentSelection, Error};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(result) = (unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) })
    else { return 3 };
    let Ok(DocumentSelection::SelectedContentUri(document)) = result.document_selection(31)
    else { return 4 };
    match (scenario, unsafe { env.selected_document_mime_type(context, &document) }) {
        (0, Ok(Some(value))) if value == "application/vnd.lutinrs+json" => 0,
        (1, Ok(None)) | (2 | 3, Err(Error::InvalidDocumentDescriptor)) | (4, Err(Error::StringTooLong)) => 0,
        _ => {
            let _ = env.discard_pending_exception();
            5
        }
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_readMetadataFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::{android::DocumentSelection, Error};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(result) = (unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) })
    else { return 3 };
    let Ok(DocumentSelection::SelectedContentUri(document)) = result.document_selection(31)
    else { return 4 };
    if scenario >= 11 {
        use lutin_android_bridge::raw::android::SelectedDocumentName;
        let budget = match scenario {
            11 => usize::MAX,
            14 | 15 | 17 => 1,
            18..=20 => 129,
            _ => 2,
        };
        let result = unsafe { env.selected_document_metadata_fields(context, &document, budget) };
        return match (scenario, result) {
            (11, Ok(Some(row))) if matches!(row.display_name, SelectedDocumentName::OverBudget { utf16_units: 4200 })
                && row.size_bytes == Some(4_500_000_000) => 0,
            (12, Ok(Some(row))) if row.display_name == SelectedDocumentName::NotReported
                && row.size_bytes == Some(9) => 0,
            (13, Ok(Some(row))) if matches!(row.display_name, SelectedDocumentName::DisplayText(ref content) if content == "🚀")
                && row.size_bytes == Some(11) => 0,
            (14, Ok(Some(row))) if matches!(row.display_name, SelectedDocumentName::OverBudget { utf16_units: 2 })
                && row.size_bytes == Some(0) => 0,
            (18 | 19, Ok(Some(row))) if row.size_bytes == Some(17) && matches!(
                row.display_name, SelectedDocumentName::DisplayText(ref value)
                    if value.encode_utf16().count() == (if scenario == 18 { 128 } else { 129 })
                        && value.ends_with('🚀')
            ) => 0,
            (15 | 17, Err(Error::InvalidDocumentDescriptor)) | (16 | 20, Err(Error::InvalidUtf16)) => 0,
            _ => {
                let _ = env.discard_pending_exception();
                6
            }
        };
    }
    let result = unsafe {
        env.selected_document_metadata(context, &document, if scenario == 3 { 2 } else { 8 })
    };
    match (scenario, result) {
        (0, Ok(Some(row))) if row.display_name.as_deref() == Some("报告🚀.txt") && row.size_bytes == Some(0) => 0,
        (1, Ok(Some(row))) if row.display_name.is_none() && row.size_bytes.is_none() => 0,
        (2, Ok(Some(row))) if row.display_name.is_none() && row.size_bytes == Some(6) => 0,
        (3, Err(Error::StringTooLong))
        | (4 | 5 | 10, Err(Error::InvalidDocumentDescriptor))
        | (7 | 9, Ok(None))
        | (8, Err(Error::InvalidUtf16)) => 0,
        (6, Err(Error::PendingException)) if env.exception_pending().unwrap_or(false) => 0,
        _ => {
            let _ = env.discard_pending_exception();
            5
        }
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_readSliceFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{DocumentSelection, DocumentSliceError};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(result) = (unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) })
    else { return 3 };
    let Ok(DocumentSelection::SelectedContentUri(document)) = result.document_selection(31)
    else { return 4 };
    if (3..=7).contains(&scenario) {
        let Ok(cache) = (unsafe { env.app_cache_dir(context) }) else { return 6 };
        let root = cache.join(format!("lutinrs-stage-window-{}-{scenario}", std::process::id()));
        if std::fs::create_dir(&root).is_err() {
            return 7;
        }
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("output"));
                let _ = std::fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let target = std::ffi::OsStr::new("output");
        let path = root.join(target);
        let Ok(directory) = std::fs::File::open(&root) else { return 8 };
        if std::fs::write(&path, b"previous").is_err() {
            return 9;
        }
        use lutin_android_bridge::raw::{
            android::{DocumentOpenCancelRequest, DocumentOpenCancellation}, Error,
        };
        let Ok(vm) = env.java_vm() else { return 14 };
        let cancellation = if scenario >= 5 {
            let Ok(value) = DocumentOpenCancellation::new(&env, &vm) else { return 15 };
            Some(value)
        } else {
            None
        };
        let output = if let Some(signal) = cancellation.as_ref() {
            if scenario == 6 && signal.request_cancel() != Ok(DocumentOpenCancelRequest::Requested) {
                return 16;
            }
            let stage = || unsafe {
                env.stage_selected_document_slice_with_open_cancel(
                    context, &document, 6, &directory, target, signal,
                )
            };
            if scenario == 7 {
                PROVIDER_OPEN_ENTERED.store(false, Ordering::Release);
                let (opened, signalled) = std::thread::scope(|threads| {
                    let control = threads.spawn(|| {
                        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                        while !PROVIDER_OPEN_ENTERED.load(Ordering::Acquire) {
                            if std::time::Instant::now() >= deadline { return false; }
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        signal.request_cancel() == Ok(DocumentOpenCancelRequest::Requested)
                    });
                    (stage(), control.join())
                });
                if !matches!(signalled, Ok(true)) {
                    let _ = env.discard_pending_exception();
                    return 17;
                }
                opened
            } else {
                stage()
            }
        } else {
            unsafe {
                env.stage_selected_document_slice(
                    context, &document, if scenario == 4 { 5 } else { 6 }, &directory, target,
                )
            }
        };
        if let Some(signal) = cancellation.as_ref() {
            if signal.request_cancel() != Ok(DocumentOpenCancelRequest::OpenFinished) {
                let _ = env.discard_pending_exception();
                return 18;
            }
            if scenario >= 6 {
                if matches!(output, Err(DocumentSliceError::Bridge(Error::PendingException)))
                    && env.exception_pending().unwrap_or(false)
                    && std::fs::read(&path).ok().as_deref() == Some(b"previous")
                    && std::fs::read_dir(&root).is_ok_and(|entries| entries.count() == 1)
                {
                    return 0; // Preserve the real Java exception for the fixture.
                }
                let _ = env.discard_pending_exception();
                return 19;
            }
            if !matches!(unsafe { env.read_selected_document_slice_with_open_cancel(
                context, &document, 6, signal, |_| Err::<(), _>(std::io::Error::other("reused signal entered read"))
            ) }, Err(DocumentSliceError::OpenSignalAlreadyUsed)) {
                let _ = env.discard_pending_exception();
                return 20;
            }
        }
        if std::fs::read(&path).ok().as_deref() != Some(b"previous") {
            return 10;
        }
        if scenario == 4 {
            return if matches!(output, Err(DocumentSliceError::ByteLimit)) { 0 } else { 11 };
        }
        let Ok(Some(mut stage)) = output else { return 12 };
        if stage.write_all(b"!").is_err()
            || std::fs::read(&path).ok().as_deref() != Some(b"previous")
            || stage.commit().is_err()
            || std::fs::read(path).ok().as_deref() != Some(b"abcdef!")
        {
            return 13;
        }
        return 0;
    }
    if scenario == 8 {
        let whole = unsafe { env.read_selected_document_slice(context, &document, 15, |view| {
            let mut bytes = [0xba; 16];
            if view.len() != 15 || view.read_at(0, &mut bytes)? != 15
                || &bytes[..15] != b"pre!abcdef!post" || bytes[15] != 0xba
            {
                return Err(std::io::Error::other("unknown whole regular file lost its exact bound"));
            }
            Ok(())
        }) };
        return if matches!(whole, Ok(Some(()))) { 0 } else { 21 };
    }
    let mut called = false;
    // The non-exported provider exposes a known window in an isolated
    // synthetic file; sentinel bytes before and after must not be returned.
    let receipt = unsafe {
        env.read_selected_document_slice(context, &document, if scenario == 1 { 5 } else { 6 }, |view| {
            called = true;
            view.hint_read_ahead(1, 5)?;
            view.hint_read_ahead(6, 0)?;
            if view.hint_read_ahead(5, 2).is_ok() || view.hint_read_ahead(1, u64::MAX).is_ok() {
                return Err(std::io::Error::other("document read-ahead escaped selected subsection"));
            }
            let nested = view.subslice(1, 4)?.subslice(1, 2)?;
            let mut range = [0xa7_u8; 4];
            if nested.len() != 2 || nested.read_at(0, &mut range)? != 2
                || range != [b'c', b'd', 0xa7, 0xa7]
                || nested.read_at(2, &mut range)? != 0
                || !view.subslice(6, 0)?.is_empty()
                || view.subslice(1, u64::MAX).is_ok()
                || nested.subslice(1, 2).is_ok()
            {
                return Err(std::io::Error::other("nested document slice did not preserve its bounds"));
            }
            let mut bytes = [0xa7; 12];
            if view.len() != 6 || view.is_empty() || view.read_at(0, &mut bytes)? != 6
                || &bytes[..6] != b"abcdef" || bytes[6..] != [0xa7; 6]
            {
                return Err(std::io::Error::other("document window range or tail changed"));
            }
            if view.read_at(5, &mut bytes)? != 1 || bytes[0] != b'f'
                || view.read_at(6, &mut bytes)? != 0
                || view.read_at(7, &mut bytes).err().map(|error| error.kind()) != Some(std::io::ErrorKind::InvalidInput)
            {
                return Err(std::io::Error::other("document window end was not enforced"));
            }
            use std::io::IoSliceMut;
            let mut header = [0xa7_u8; 2];
            let mut tail = [0x5a_u8; 5];
            let mut slices = [IoSliceMut::new(&mut header), IoSliceMut::new(&mut []), IoSliceMut::new(&mut tail)];
            if view.read_vectored_at(1, &mut slices)? != 5
                || &slices[0][..] != b"bc" || &slices[2][..3] != b"def"
                || slices[2][3..] != [0x5a; 2] || view.read_vectored_at(6, &mut slices)? != 0
                || view.read_vectored_at(7, &mut slices).err().map(|e| e.kind())
                    != Some(std::io::ErrorKind::InvalidInput)
            {
                return Err(std::io::Error::other("document scatter range or untouched suffix changed"));
            }
            Ok(())
        })
    };
    match (scenario, called, receipt) {
        (0, true, Ok(Some(())))
        | (1, false, Err(DocumentSliceError::ByteLimit))
        | (2, false, Err(DocumentSliceError::ByteLimit)) => 0,
        _ => 5,
    }
}


#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_announcePendingOpen(
    _: *mut c_void,
    _: *mut c_void,
) {
    // Only this process's private test provider calls the fixture symbol.
    PROVIDER_OPEN_ENTERED.store(true, Ordering::Release);
}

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
    use lutin_android_bridge::{native::AtomicFileCommitError, raw::{
        android::{DocumentImportError, DocumentOpenCancellation, DocumentOpenCancelRequest, DocumentPipeImportLimits,
            DocumentPipeImportSession, DocumentPipeReadControl, DocumentSelection},
        Error,
    }};
    use std::{ffi::OsStr, fs, path::PathBuf, sync::atomic::AtomicUsize};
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
    let limit = if matches!(scenario, 2 | 8) { 5 } else { PAYLOAD.len() as u64 };
    let Ok(vm) = env.java_vm() else { return 23 };
    let cancellation = if (4..=5).contains(&scenario) {
        let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return 24 };
        Some(signal)
    } else {
        None
    };
    let session = if matches!(scenario, 6 | 12) {
        let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 33 };
        Some(session)
    } else { None };
    if scenario == 4 {
        // Real separate attached Rust thread targets this one signal.
        let signal = cancellation.as_ref().unwrap();
        let status = std::thread::scope(|threads| threads.spawn(|| signal.request_cancel()).join());
        if !matches!(status, Ok(Ok(DocumentOpenCancelRequest::Requested))) {
            return 25;
        }
    }
    // SAFETY: ephemeral private directory and app's synthetic picker result.
    let open = || unsafe {
        match cancellation.as_ref() {
            Some(signal) => env.stage_selected_document_import_with_open_cancel(
                context, &document, &directory, OsStr::new(target), limit, signal,
            ),
            None => env.stage_selected_document_import(context, &document, &directory, OsStr::new(target), limit),
        }
    };
    let open_session = |owner: &DocumentPipeImportSession<'_, '_>| {
        // SAFETY: this fixture uses the private provider and disjoint stage.
        unsafe { env.stage_selected_document_pipe_import_with_session(
            context, &document, &directory, OsStr::new(target),
            DocumentPipeImportLimits { byte_limit: limit, readiness_budget: std::time::Duration::from_secs(4) }, owner,
        ) }
    };
    fn wait_until_staged(root: &std::path::Path, limit: u64) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let full = fs::read_dir(root).is_ok_and(|entries| entries.filter_map(Result::ok).any(|entry| {
                entry.file_name().to_str().is_some_and(|name| name.starts_with(".lutinrs-stage-"))
                    && entry.metadata().is_ok_and(|info| info.len() == limit)
            }));
            if full {
                std::thread::sleep(std::time::Duration::from_millis(25));
                return true;
            }
            if std::time::Instant::now() >= deadline { return false; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    let staged = if scenario == 6 {
        use std::time::{Duration, Instant};
        PROVIDER_OPEN_ENTERED.store(false, Ordering::Release);
        let session = session.as_ref().unwrap();
        let (result, request) = std::thread::scope(|threads| {
            let control = threads.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(4);
                while !PROVIDER_OPEN_ENTERED.load(Ordering::Acquire) {
                    if Instant::now() >= deadline { return None; }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Some(session.request_cancel())
            });
            (open_session(session), control.join())
        });
        if !matches!(request, Ok(Some(receipt))
                if receipt.pipe.is_ok() && receipt.open == Ok(DocumentOpenCancelRequest::Requested)) {
            let _ = env.discard_pending_exception();
            return 29;
        }
        result
    } else if scenario == 12 {
        let session = session.as_ref().unwrap();
        let (result, request) = std::thread::scope(|threads| {
            let control = threads.spawn(|| wait_until_staged(&root, limit).then(|| session.request_cancel()));
            (open_session(session), control.join())
        });
        if !matches!(request, Ok(Some(receipt))
                if receipt.pipe.is_ok() && receipt.open == Ok(DocumentOpenCancelRequest::OpenFinished)) {
            let _ = env.discard_pending_exception();
            return 34;
        }
        result
    } else if (7..=11).contains(&scenario) {
        use std::time::Duration;
        let Ok(counter) = lutin_android_bridge::native::NativeEventCounter::new() else { return 30 };
        let read_pipe = || {
            // SAFETY: same private synthetic document and directory; only
            // this fixture drains the read end of the reliable pipe.
            unsafe { env.stage_selected_document_pipe_import(context, &document, &directory,
                OsStr::new(target), DocumentPipeReadControl {
                    byte_limit: limit,
                    readiness_budget: Duration::from_millis(if scenario == 10 { 300 } else { 4_000 }),
                    cancellation: &counter,
                })
            }
        };
        if scenario == 11 {
            let Ok(sender) = counter.sender() else { return 31 };
            let (result, notified) = std::thread::scope(|threads| {
                let control = threads.spawn(|| {
                    wait_until_staged(&root, limit)
                    && sender.notify(core::num::NonZeroU64::MIN).is_ok()
            });
                (read_pipe(), control.join())
            });
            if !matches!(notified, Ok(true)) {
                let _ = env.discard_pending_exception();
                return 32;
            }
            result
        } else {
            read_pipe()
        }
    } else {
        open()
    };
    match (scenario, staged) {
        (0 | 5 | 7, Ok(Some(import))) => {
            if root.join("new").exists() || import.bytes() != PAYLOAD.len() as u64
                    || !import.reliable_provider_status() || import.commit_if_absent().is_err()
                    || !fs::read(root.join("new")).is_ok_and(|bytes| bytes == PAYLOAD) {
                return 18;
            }
        }
        (1 | 9, Err(DocumentImportError::ProviderReportedReadError))
        | (2 | 8, Err(DocumentImportError::ByteLimitExceeded))
        | (10, Err(DocumentImportError::PipeReadTimedOut))
        | (11 | 12, Err(DocumentImportError::PipeReadCancelled)) => {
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
        (4 | 6, Err(DocumentImportError::Bridge(Error::PendingException))) => {
            // Preserve Android's OperationCanceledException for the
            // Java test to check. No JNI work for the completed signal.
            let after = cancellation.as_ref().map_or_else(
                || session.as_ref().unwrap().request_cancel().open,
                DocumentOpenCancellation::request_cancel,
            );
            if after != Ok(DocumentOpenCancelRequest::OpenFinished)
                    || root.join("new").exists() || !env.exception_pending().unwrap_or(false) {
                let _ = env.discard_pending_exception();
                return 26;
            }
        }
        _ => {
            let _ = env.discard_pending_exception();
            return 21;
        }
    }
    if scenario == 5 {
        let signal = cancellation.as_ref().unwrap();
        if !matches!(signal.request_cancel(), Ok(DocumentOpenCancelRequest::OpenFinished)) {
            return 27;
        }
        // SAFETY: same disposable test input; production code must use a new signal.
        if !matches!(unsafe { env.stage_selected_document_import_with_open_cancel(
                context, &document, &directory, OsStr::new("unused"), limit, signal) },
                Err(DocumentImportError::OpenSignalAlreadyUsed)) {
            let _ = env.discard_pending_exception();
            return 28;
        }
    }
    // New publication leaves two files; failure must clean up staging.
    if !fs::read(root.join("old")).is_ok_and(|bytes| bytes == SENTINEL)
            || !fs::read_dir(&root).is_ok_and(|entries| entries.count() == if matches!(scenario, 0 | 5 | 7) { 2 } else { 1 }) {
        // Do not hide an actual assertion failure behind an expected Java exception.
        let _ = env.discard_pending_exception();
        return 22;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyMissingDocumentGrant(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::{android::PersistableDocumentSelection as S, Error};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    const URI: &str = "content://dev.lutinrs.runnable.fixture.save/never-granted";
    if !matches!(unsafe { env.find_persisted_document_read(context, URI) }, Ok(None)) {
        return 3;
    }
    // Synthetic ABI fixture only: this Intent was never delivered by the
    // picker. Its flags must not create an actual system permission.
    let Ok(result) = (unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) }) else { return 4 };
    let Ok(S::Offered(offer)) = (unsafe { result.persistable_document_read(31) }) else { return 5 };
    match unsafe { env.take_persistable_document_read(context, offer) } {
        // Deliberately let Java observe the actual platform exception class.
        Err(Error::PendingException) => 6,
        _ => 7,
    }
}

const PERSISTENCE_FIXTURE_URI: &str = "content://dev.lutinrs.document.fixture.provider/synthetic";

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_stageDeliveredImage(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    intent: *mut c_void,
    main_probe: u8,
    pipe_mode: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        DocumentImportError, DocumentOpenCancellation, DocumentPipeImportLimits, DocumentPipeImportSession,
        IncomingImageShareResult, SharedImageStageError,
    };
    use std::{ffi::OsStr, fs, path::PathBuf, sync::atomic::AtomicUsize};
    // SAFETY: actual isolated result and its held own receiving Activity Context.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let (Some(context), Some(intent)) = (NonNull::new(context), NonNull::new(intent)) else { return 2 };
    let Ok(intent) = (unsafe { env.borrow_intent(intent) }) else { return 3 };
    let Ok(IncomingImageShareResult::Image(image)) = intent.incoming_image_share() else { return 4 };
    let expected_uri = if pipe_mode == 6 {
        "content://dev.lutinrs.document.fixture.provider/synthetic-header-image"
    } else if pipe_mode == 5 {
        "content://dev.lutinrs.document.fixture.provider/synthetic-image-file"
    } else if pipe_mode == 4 {
        "content://dev.lutinrs.document.fixture.provider/synthetic-error-image-pipe"
    } else if pipe_mode >= 2 {
        "content://dev.lutinrs.document.fixture.provider/synthetic-idle-image-pipe"
    } else if pipe_mode == 1 {
        "content://dev.lutinrs.document.fixture.provider/synthetic-image-pipe"
    } else {
        "content://dev.lutinrs.document.fixture.provider/synthetic-image-file"
    };
    if image.content_uri != expected_uri { return 5; }
    let Ok(cache) = (unsafe { env.app_cache_dir(context) }) else { return 6 };
    let Ok(vm) = env.java_vm() else { return 7 };
    let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return 8 };
    let target = OsStr::new("received-fixture");
    if main_probe != 0 {
        let Ok(dir) = fs::File::open(cache) else { return 9 };
        let result = if (1..=4).contains(&pipe_mode) {
            let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 20 };
            let limits = DocumentPipeImportLimits { byte_limit: 6, readiness_budget: std::time::Duration::from_secs(1) };
            unsafe { env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits, &session) }
        } else {
            unsafe { env.stage_received_image_import_with_open_cancel(context, &image, &dir, target, 6, &signal) }
        };
        return if matches!(result, Err(SharedImageStageError::WorkerRequired)) { 0 } else { 10 };
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let dir = cache.join(format!("fixture-shared-{}-{}",
        std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    if fs::create_dir(&dir).is_err() { return 11; }
    let scratch = Scratch(dir);
    let Ok(dir) = fs::File::open(&scratch.0) else { return 12 };
    let published = scratch.0.join(target);
    if pipe_mode == 6 {
        use lutin_android_bridge::native::ImageDecodeError;
        // SAFETY: the live disposable receiver owns this one temporary
        // read grant. From here probing only accesses the completed stage.
        let Ok(Some(mut staged)) = (unsafe {
            env.stage_received_image_import_with_open_cancel(context, &image, &dir, target, 128, &signal)
        }) else { return 49; };
        if staged.bytes() != 77
            || !matches!(staged.probe_image_header(1), Err(ImageDecodeError::ExceedsSourcePixelBudget))
            || published.exists()
        { return 50; }
        let Ok(header) = staged.probe_image_header(2) else { return 51; };
        if (header.width, header.height, header.mime.as_ref()) != (2, 1, "image/png") || published.exists() {
            return 52;
        }
        drop(staged);
        return if fs::read_dir(&scratch.0).is_ok_and(|mut entries| entries.next().is_none()) { 0 } else { 53 };
    }
    if pipe_mode == 5 {
        // SAFETY: the disposable receiver supplies the exact metadata URI
        // without a grant. Android remains authoritative for the open.
        let denied = matches!(
            unsafe { env.stage_received_image_import_with_open_cancel(context, &image, &dir, target, 6, &signal) },
            Err(SharedImageStageError::Import(DocumentImportError::Bridge(
                lutin_android_bridge::raw::Error::PendingException
            )))
        );
        if denied
            && env.exception_pending() == Ok(true)
            && !published.exists()
            && fs::read_dir(&scratch.0).is_ok_and(|mut entries| entries.next().is_none())
        {
            return 0; // The fixture requires Android's actual SecurityException.
        }
        let _ = env.discard_pending_exception();
        return 47;
    }
    if pipe_mode == 4 {
        let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 35 };
        let limits = DocumentPipeImportLimits { byte_limit: 6, readiness_budget: std::time::Duration::from_secs(2) };
        // SAFETY: the separate synthetic provider grants this URI only to
        // the held receiver. The worker owns the read and destination.
        if !matches!(unsafe {
            env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits, &session)
        }, Err(SharedImageStageError::Import(DocumentImportError::ProviderReportedReadError)))
                || published.exists() || env.exception_pending() != Ok(false) {
            return 36;
        }
        return if fs::read_dir(&scratch.0).is_ok_and(|mut entries| entries.next().is_none()) { 0 } else { 37 };
    }
    if pipe_mode == 3 {
        use lutin_android_bridge::raw::android::DocumentOpenCancelRequest;
        let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 32 };
        let limits = DocumentPipeImportLimits { byte_limit: 6, readiness_budget: std::time::Duration::from_secs(4) };
        let (result, requested) = std::thread::scope(|scope| {
            let ctrl = scope.spawn(|| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
                while !session.resolver_open_finished() {
                    if std::time::Instant::now() >= deadline { return false; }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                // This signal can now only interrupt the FIFO stage.
                let receipt = session.request_cancel();
                receipt.pipe.is_ok() && matches!(receipt.open, Ok(DocumentOpenCancelRequest::OpenFinished))
            });
            // SAFETY: live held disposable receiver; worker exclusively
            // owns this provider FIFO and test destination.
            let value = unsafe {
                env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits, &session)
            };
            (value, ctrl.join().unwrap_or(false))
        });
        if !requested || !matches!(result, Err(SharedImageStageError::Import(DocumentImportError::PipeReadCancelled)))
                || published.exists() {
            return 33;
        }
        return if fs::read_dir(&scratch.0).is_ok_and(|mut entries| entries.next().is_none()) { 0 } else { 34 };
    }
    if pipe_mode == 2 {
        let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 29 };
        let limits = DocumentPipeImportLimits { byte_limit: 6, readiness_budget: std::time::Duration::ZERO };
        // SAFETY: synthetic reliable provider holds the writer open and
        // emits no bytes, while the worker checks immediate readiness.
        if !matches!(unsafe {
            env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits, &session)
        }, Err(SharedImageStageError::Import(DocumentImportError::PipeReadTimedOut))) || published.exists() {
            return 30;
        }
        return if fs::read_dir(&scratch.0).is_ok_and(|mut entries| entries.next().is_none()) { 0 } else { 31 };
    }
    if pipe_mode != 0 {
        let limits = |byte_limit| DocumentPipeImportLimits {
            byte_limit, readiness_budget: std::time::Duration::from_secs(1),
        };
        let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 21 };
        // SAFETY: held own receiving Activity, worker thread, and a newly
        // opened exclusive provider FIFO whose bytes stay in the fixture.
        if !matches!(unsafe {
            env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits(2), &session)
        }, Err(SharedImageStageError::Import(DocumentImportError::ByteLimitExceeded))) || published.exists() {
            return 22;
        }
        if !matches!(unsafe {
            env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits(6), &session)
        }, Err(SharedImageStageError::Import(DocumentImportError::OpenSignalAlreadyUsed))) {
            return 23;
        }
        let Ok(session) = DocumentPipeImportSession::new(&env, &vm) else { return 24 };
        let Ok(Some(staged)) = (unsafe {
            env.stage_received_image_pipe_with_session(context, &image, &dir, target, limits(6), &session)
        }) else { return 25 };
        if staged.bytes() != 6 || !staged.reliable_provider_status() || published.exists() { return 26; }
        let mut header = [0_u8; 7];
        if staged.read_header_exact(&mut header[..4]).is_err()
            || &header != b"RUST\0\0\0"
            || !matches!(staged.read_header_exact(&mut header), Err(e) if e.kind() == std::io::ErrorKind::InvalidInput)
            || &header != b"RUST\0\0\0"
            || published.exists()
        {
            return 38;
        }
        if staged.commit_if_absent().is_err() { return 27; }
        return if fs::read(published).is_ok_and(|bytes| bytes.as_slice() == b"RUST32") { 0 } else { 28 };
    }
    // SAFETY: the fixture Activity remains alive, this JNI thread is a worker,
    // and the synthetic provider's grant only covers the selected read.
    if !matches!(unsafe {
        env.stage_received_image_import_with_open_cancel(context, &image, &dir, target, 2, &signal)
    }, Err(SharedImageStageError::Import(DocumentImportError::ByteLimitExceeded))) || published.exists() {
        return 13;
    }
    if !matches!(unsafe {
        env.stage_received_image_import_with_open_cancel(context, &image, &dir, target, 6, &signal)
    }, Err(SharedImageStageError::Import(DocumentImportError::OpenSignalAlreadyUsed))) {
        return 14;
    }
    let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return 15 };
    let Ok(Some(staged)) = (unsafe {
        env.stage_received_image_import_with_open_cancel(context, &image, &dir, target, 6, &signal)
    }) else { return 16 };
    if staged.bytes() != 6 || published.exists() { return 17; }
    let mut header = [0_u8; 7];
    if staged.read_header_exact(&mut header[..4]).is_err()
        || &header != b"RUST\0\0\0"
        || !matches!(staged.read_header_exact(&mut header), Err(e) if e.kind() == std::io::ErrorKind::InvalidInput)
        || &header != b"RUST\0\0\0"
        || published.exists()
    {
        return 39;
    }
    let mut trailer = [0; 4];
    if staged.read_probe_exact_at(4, &mut trailer[..2]).is_err()
        || trailer != [b'3', b'2', 0, 0]
        || !matches!(staged.read_probe_exact_at(5, &mut trailer[..2]),
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput)
        || !matches!(staged.read_probe_exact_at(u64::MAX, &mut trailer[..1]),
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput)
        || staged.read_probe_exact_at(6, &mut []).is_err()
        || !matches!(staged.read_probe_exact_at(7, &mut []),
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput)
        || trailer != [b'3', b'2', 0, 0]
        || published.exists()
    {
        return 48;
    }
    if staged.commit_if_absent().is_err() { return 18; }
    if !fs::read(&published).is_ok_and(|bytes| bytes.as_slice() == b"RUST32") { return 19; }

    // Simulate another app worker winning this private destination after staging.
    let competing_target = OsStr::new("competing-fixture");
    let competing = scratch.0.join(competing_target);
    let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return 40 };
    // SAFETY: the disposable Activity still owns the explicit read grant.
    let Ok(Some(staged)) = (unsafe {
        env.stage_received_image_import_with_open_cancel(context, &image, &dir, competing_target, 6, &signal)
    }) else { return 41 };
    if competing.exists() || fs::write(&competing, b"PRIVATE-EXISTING").is_err() {
        return 42;
    }
    use std::os::unix::fs::MetadataExt;
    let Ok(metadata) = fs::metadata(&competing) else { return 43 };
    if !matches!(
        staged.commit_if_absent(),
        Err(lutin_android_bridge::native::AtomicFileCommitError::BeforePublish(error))
            if error.kind() == std::io::ErrorKind::AlreadyExists
    ) {
        return 44;
    }
    if !fs::read(&competing).is_ok_and(|bytes| bytes.as_slice() == b"PRIVATE-EXISTING")
        || !fs::metadata(&competing).is_ok_and(|after| {
            after.dev() == metadata.dev() && after.ino() == metadata.ino()
        })
    {
        return 45;
    }
    if !fs::read(&published).is_ok_and(|bytes| bytes.as_slice() == b"RUST32")
        || !fs::read_dir(&scratch.0).is_ok_and(|entries| entries.count() == 2) {
        return 46;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_inspectDeliveredImageMetadata(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::IncomingImageShareResult;
    // SAFETY: live cross-app result delivered to the known disposable receiver frame.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(intent) = NonNull::new(intent) else { return -2 };
    let Ok(intent) = (unsafe { env.borrow_intent(intent) }) else { return -3 };
    // Only READ, with no WRITE/PERSISTABLE/PREFIX bit. This does not take a grant.
    if !matches!(intent.flags(), Ok(flags) if flags & 0xc3 == 1) { return -4; }
    match intent.incoming_image_share() {
        Ok(IncomingImageShareResult::Image(image))
            if image.mime_type == "image/png"
                && image.content_uri == "content://dev.lutinrs.document.fixture.provider/synthetic" => 0,
        _ => -5,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_takeDocumentRead(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, result_code: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::PersistableDocumentSelection as S;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    // This is the actual framework-delivered activity result from the
    // separate fixed-fixture package, not a reconstructed Intent.
    let Ok(result) = (unsafe { env.borrow_activity_result(31, result_code, NonNull::new(intent)) }) else { return 3 };
    let Ok(S::Offered(offer)) = (unsafe { result.persistable_document_read(31) }) else { return 4 };
    let Ok(taken) = (unsafe { env.take_persistable_document_read(context, offer) }) else { return 5 };
    if taken.as_uri() != PERSISTENCE_FIXTURE_URI { return 6; }
    if !matches!(unsafe { env.find_persisted_document_read(context, PERSISTENCE_FIXTURE_URI) }, Ok(Some(_))) {
        return 7;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_readAndReleaseDocument(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use std::io::Read;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(Some(token)) = (unsafe { env.find_persisted_document_read(context, PERSISTENCE_FIXTURE_URI) }) else { return 3 };
    if !matches!(
        unsafe { env.selected_document_size(context, token.selection()) },
        Ok(lutin_android_bridge::raw::android::SelectedDocumentSize::Known(5))
    ) {
        return 8;
    }
    let Ok(Some(fd)) = (unsafe { env.open_selected_document_read(context, token.selection()) }) else { return 4 };
    {
        let mut data = [0; 5];
        let mut file = std::fs::File::from(fd);
        if !matches!(file.read_exact(&mut data), Ok(()))
            || data != *b"LUTIN" || !matches!(file.read(&mut [0]), Ok(0)) {
            return 5;
        }
    }
    if unsafe { env.release_persisted_document_read(context, &token) }.is_err() { return 6; }
    if !matches!(unsafe { env.find_persisted_document_read(context, PERSISTENCE_FIXTURE_URI) }, Ok(None)) {
        return 7;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_writeFileRangeFixture(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void,
    source_fd: i32, scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{CreatedDocumentRangeError, DocumentFileExportRange};
    use std::{fs::File, io::{self, Seek}, os::fd::BorrowedFd};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return 1; };
    if source_fd < 0 { return 2; }
    // SAFETY: the fixture owns and retains its private regular source fd.
    let Ok(owned) = (unsafe { BorrowedFd::borrow_raw(source_fd) }).try_clone_to_owned() else { return 3; };
    let source = File::from(owned);
    let mut cursor = &source;
    if !matches!(cursor.stream_position(), Ok(1)) { return 4; }
    let Ok(result) = (unsafe { env.borrow_activity_result(32, -1, NonNull::new(intent)) })
        else { return 5; };
    let Ok(DocumentCreation::Created(document)) = (unsafe { result.document_creation(32) })
        else { return 6; };
    let (offset, length, limit) = match scenario {
        0 | 1 => (4, 10, 10),
        2 => (4, 10, 9),
        3 => (4, 0, 0),
        4 => (u64::MAX, 10, 10),
        _ => return 7,
    };
    let mut scratch = [0; 3];
    let buffer = if scenario == 3 { &mut scratch[..0] } else { &mut scratch[..] };
    let result = unsafe { env.write_created_document_file_range(context, document,
        DocumentFileExportRange { file: &source, offset, length }, limit, buffer) };
    if !matches!(cursor.stream_position(), Ok(1)) { return 8; }
    match (scenario, result) {
        (0, Ok(Some(10))) | (3, Ok(Some(0)))
        | (2, Err(CreatedDocumentRangeError::ByteLimitExceeded))
        | (4, Err(CreatedDocumentRangeError::InvalidSourceRange)) => 0,
        (1, Err(CreatedDocumentRangeError::Provider(CreatedDocumentWriteError::Write(error))))
            if error.kind() == io::ErrorKind::UnexpectedEof => 0,
        _ => 9,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_openDocumentTreeFixture(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void,
) -> i32 {
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    let Ok(Some(main)) = env.android_main_thread() else { return 2; };
    if matches!(unsafe { main.request_open_document_tree(activity, 0xfffe) }, Ok(true)) { 0 } else { 3 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_classifyDocumentTreeFixture(
    raw: *mut c_void, _: *mut c_void, intent: *mut c_void, code: i32, result_code: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::DocumentTreeSelection;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1; };
    // SAFETY: this is the fixture's live synthetic picker result.
    let Ok(result) = (unsafe { env.borrow_activity_result(code, result_code, NonNull::new(intent)) })
        else { return -3; };
    match unsafe { result.document_tree_selection(0xfffe) } {
        Ok(DocumentTreeSelection::Unrelated) => 1,
        Ok(DocumentTreeSelection::Canceled) => 2,
        Ok(DocumentTreeSelection::MissingOrUnsupportedUri) => 3,
        Ok(DocumentTreeSelection::NoReadGrant) => 4,
        Ok(DocumentTreeSelection::Selected(tree))
            if tree.as_uri() == "content://fixture.storage/tree/primary%3APictures%2FApp" => {
                8 + i32::from(tree.write_grant_offered())
                    + 2 * i32::from(tree.persistable_grant_offered())
                    + 4 * i32::from(tree.prefix_grant_offered())
            }
        _ => -4,
    }
}

static TREE_QUERY_ENTERED: AtomicBool = AtomicBool::new(false);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_announceTreeQuery(
    _: *mut c_void, _: *mut c_void,
) {
    TREE_QUERY_ENTERED.store(true, Ordering::Release);
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentSaveFixtureProvider_listTreeChildrenFixture(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{DocumentTreeChildrenError, DocumentTreeChildrenLimits, DocumentTreeSelection};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return 1; };
    let Ok(result) = (unsafe { env.borrow_activity_result(44, -1, NonNull::new(intent)) }) else { return 2; };
    let Ok(DocumentTreeSelection::Selected(tree)) = (unsafe { result.document_tree_selection(44) })
        else { return 3; };
    let limits = DocumentTreeChildrenLimits {
        max_entries: if scenario == 3 { 65 } else { 2 },
        max_total_utf16_units: if scenario == 1 { 8 } else { 512 },
    };
    let listing = if scenario >= 5 {
        use lutin_android_bridge::raw::{android::{DocumentTreeQueryCancellation, DocumentTreeQueryCancelRequest}, Error};
        let Ok(vm) = env.java_vm() else { return 7; };
        let Ok(signal) = DocumentTreeQueryCancellation::new(&env, &vm) else { return 8; };
        if scenario == 6 && signal.request_cancel() != Ok(DocumentTreeQueryCancelRequest::Requested) {
            return 9;
        }
        let list = || unsafe { env.list_selected_document_tree_children_cancellable(context, &tree, limits, &signal) };
        let result = if scenario == 7 {
            TREE_QUERY_ENTERED.store(false, Ordering::Release);
            let (result, requested) = std::thread::scope(|threads| {
                let control = threads.spawn(|| {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                    while !TREE_QUERY_ENTERED.load(Ordering::Acquire) {
                        if std::time::Instant::now() >= deadline { return false; }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    signal.request_cancel() == Ok(DocumentTreeQueryCancelRequest::Requested)
                });
                (list(), control.join())
            });
            if !matches!(requested, Ok(true)) {
                let _ = env.discard_pending_exception();
                return 10;
            }
            result
        } else { list() };
        if signal.request_cancel() != Ok(DocumentTreeQueryCancelRequest::QueryFinished) {
            let _ = env.discard_pending_exception();
            return 11;
        }
        if scenario >= 6 {
            if matches!(result, Err(DocumentTreeChildrenError::Bridge(Error::PendingException)))
                && env.exception_pending().unwrap_or(false) {
                return 0; // Preserve Android's exact throwable for the Java fixture.
            }
            let _ = env.discard_pending_exception();
            return 12;
        }
        if result.is_err() || !matches!(list(), Err(DocumentTreeChildrenError::QuerySignalAlreadyUsed)) {
            let _ = env.discard_pending_exception();
            return 13;
        }
        result
    } else {
        unsafe { env.list_selected_document_tree_children(context, &tree, limits) }
    };
    match (scenario, listing) {
        (0 | 5, Ok(listing)) => {
            let [dir, image] = listing.entries() else { return 4; };
            if !listing.has_more || !dir.is_directory() || dir.document_id != "dir-id" || dir.display_name != "相册"
                || image.is_directory() || image.document_id != "image-id" || image.display_name != "界.png"
                || image.mime_type != "image/png"
            {
                return 5;
            }
            0
        }
        // The non-String document ID row is skipped, not fatal; it still
        // uses the second entry slot, so the third row stays unread.
        (2, Ok(listing)) => {
            let [dir] = listing.entries() else { return 14; };
            if dir.document_id != "dir-id" || listing.skipped_rows != 1 || !listing.has_more || listing.close_failed {
                return 15;
            }
            0
        }
        (1, Err(DocumentTreeChildrenError::MetadataBudgetExceeded))
        | (3, Err(DocumentTreeChildrenError::InvalidLimits))
        | (4, Err(DocumentTreeChildrenError::NoCursor)) => 0,
        _ => 6,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_listGrantedTree(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, result_code: i32,
) -> i32 {
    verify_granted_tree_file(raw, context, intent, result_code, false)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_preCancelGrantedTreeFile(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, result_code: i32,
) -> i32 {
    verify_granted_tree_file(raw, context, intent, result_code, true)
}

fn verify_granted_tree_file(
    raw: *mut c_void, context: *mut c_void, intent: *mut c_void, result_code: i32, pre_cancel: bool,
) -> i32 {
    use lutin_android_bridge::raw::{
        android::{DocumentOpenCancellation, DocumentOpenCancelRequest, DocumentSliceError,
            DocumentTreeChildrenLimits, DocumentTreeSelection},
        Error,
    };
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return 1; };
    // The worker has its own JNI frame and an actual Android-delivered result.
    let Ok(result) = (unsafe { env.borrow_activity_result(44, result_code, NonNull::new(intent)) })
        else { return 2; };
    let Ok(DocumentTreeSelection::Selected(tree)) = (unsafe { result.document_tree_selection(44) })
        else { return 3; };
    if tree.as_uri() != "content://dev.lutinrs.document.fixture.tree/tree/root"
        || !tree.prefix_grant_offered() || tree.write_grant_offered() || tree.persistable_grant_offered() {
        return 4;
    }
    let limits = DocumentTreeChildrenLimits { max_entries: 2, max_total_utf16_units: 128 };
    let Ok(rows) = (unsafe { env.list_selected_document_tree_children(context, &tree, limits) })
        else { return 5; };
    let [directory, image] = rows.entries() else { return 6; };
    if rows.has_more || !directory.is_directory() || directory.document_id != "folder"
        || directory.display_name != "示例" || image.is_directory() || image.document_id != "image"
        || image.display_name != "示例.png" || image.mime_type != "image/png" {
        return 7;
    }
    if rows.file(0).is_some() || rows.file(2).is_some() {
        return 8;
    }
    let Some(file) = rows.file(1) else { return 9; };
    if file.metadata().document_id != "image" || !core::ptr::eq(file.tree(), &tree) {
        return 10;
    }
    let Ok(vm) = env.java_vm() else { return 13; };
    let Ok(signal) = DocumentOpenCancellation::new(&env, &vm) else { return 14; };
    let mut called = false;
    if pre_cancel {
        if signal.request_cancel() != Ok(DocumentOpenCancelRequest::Requested) { return 15; }
        let result = unsafe {
            env.read_listed_document_tree_file_slice_cancellable(context, &file, 5, &signal, |_| {
                called = true;
                Ok(())
            })
        };
        if !called && matches!(result, Err(DocumentSliceError::Bridge(Error::PendingException)))
            && signal.request_cancel() == Ok(DocumentOpenCancelRequest::OpenFinished)
            && env.exception_pending().unwrap_or(false) {
            return 0;
        }
        let _ = env.discard_pending_exception();
        return 16;
    }
    let too_small = unsafe {
        env.read_listed_document_tree_file_slice(context, &file, 4, |_| {
            called = true;
            Ok(())
        })
    };
    if called || !matches!(too_small, Err(DocumentSliceError::ByteLimit)) {
        return 11;
    }
    let read = unsafe {
        env.read_listed_document_tree_file_slice_cancellable(context, &file, 5, &signal, |window| {
            let mut data = [0xa5; 5];
            let count = window.subslice(1, 3)?.read_at(0, &mut data)?;
            Ok(window.len() == 5 && count == 3 && data == [85, 83, 84, 0xa5, 0xa5]
                && window.read_at(5, &mut data)? == 0 && window.read_at(6, &mut data).is_err())
        })
    };
    if !matches!(read, Ok(Some(true))) { return 12; }
    if signal.request_cancel() != Ok(DocumentOpenCancelRequest::OpenFinished) {
        return 17;
    }
    if !matches!(unsafe {
        env.read_listed_document_tree_file_slice_cancellable(context, &file, 5, &signal, |_| Ok(()))
    }, Err(DocumentSliceError::OpenSignalAlreadyUsed)) {
        return 18;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_launchPickerTree(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, request_code: i32,
) -> i32 {
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity))
        else { return 1; };
    let Ok(Some(main)) = env.android_main_thread() else { return 2; };
    let code = match request_code { 104 => 104, 105 => 105, _ => return 3 };
    if matches!(unsafe { main.request_open_document_tree(activity, code) }, Ok(true)) { 0 } else { 4 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_DocumentGrantClientFixture_checkPickerTree(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void,
    request_code: i32, result_code: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{DocumentTreeChildrenLimits, DocumentTreeSelection};
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return 1; };
    let Ok(result) = (unsafe { env.borrow_activity_result(request_code, result_code, NonNull::new(intent)) })
        else { return 2; };
    if request_code == 104 {
        return if matches!(unsafe { result.document_tree_selection(104) }, Ok(DocumentTreeSelection::Canceled)) {
            0
        } else { 3 };
    }
    let Ok(DocumentTreeSelection::Selected(tree)) = (unsafe { result.document_tree_selection(105) })
        else { return 4; };
    if tree.as_uri() != "content://dev.lutinrs.document.picker.tree/tree/fixture-target"
        || !tree.prefix_grant_offered() {
        return 5;
    }
    let limits = DocumentTreeChildrenLimits { max_entries: 1, max_total_utf16_units: 128 };
    let Ok(rows) = (unsafe { env.list_selected_document_tree_children(context, &tree, limits) })
        else { return 6; };
    let [row] = rows.entries() else { return 7; };
    if rows.has_more || row.document_id != "fixture-bytes"
        || row.display_name != "lutinrs-fixture.txt" || row.mime_type != "text/plain" {
        return 8;
    }
    let Some(file) = rows.file(0) else { return 9; };
    let data = unsafe {
        env.read_listed_document_tree_file_slice(context, &file, 5, |window| {
            let mut bytes = [0xa5; 5];
            let length = window.subslice(1, 3)?.read_at(0, &mut bytes)?;
            Ok(length == 3 && bytes == [85, 83, 84, 0xa5, 0xa5])
        })
    };
    if matches!(data, Ok(Some(true))) { 0 } else { 10 }
}
