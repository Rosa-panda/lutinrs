// This fixture exercises the exact in-repo Rust source via a real JVM.
#[path = "../../../src/service_binding.rs"]
#[allow(dead_code)]
mod service_binding;
#[path = "../../../src/raw.rs"]
#[allow(dead_code, unused_imports)]
mod raw;
#[path = "../../../src/telecom_state.rs"]
#[allow(dead_code)]
mod telecom_state;

use core::{ffi::c_void, ptr::NonNull};
use raw::{Env, Error, NativeMethod};

#[no_mangle]
extern "system" fn Java_JniSmoke_bind(
    ptr: *mut c_void,
    _: *mut c_void,
    loader: *mut c_void,
) -> i32 {
    let Some(loader) = NonNull::new(loader) else {
        return 1;
    };
    // SAFETY: invoked by the JVM on the attached thread with its current env.
    let run = || -> Result<(), Error> {
        let env = unsafe { Env::from_raw(ptr) }?;
        // CheckJNI will warn if local references accumulate instead of dropping.
        for _ in 0..1024 {
            let class = env.find_class(c"java/lang/String")?;
            let global = class.to_global()?;
            drop(class);
            assert!(!global.as_raw().is_null());
        }
        // SAFETY: the JVM supplied a ClassLoader reference for this call.
        let class = unsafe { env.load_owned_class(loader, c"JniSmoke") }?;
        let method = NativeMethod::new(
            c"callback",
            c"(I)I",
            NonNull::new(callback as *mut c_void).unwrap(),
        )
        .unwrap();
        // SAFETY: app-owned test class, exact static (I)I declaration, and the
        // JVM keeps the loaded native library through callback lifetime.
        unsafe { class.register_natives(&[method]) }
    };
    i32::from(run().is_err())
}

extern "system" fn callback(_: *mut c_void, _: *mut c_void, value: i32) -> i32 {
    value.wrapping_add(1)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_missingClass(ptr: *mut c_void, _: *mut c_void) -> i32 {
    // SAFETY: invoked by the JVM on the attached thread with its current env.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else {
        return 1;
    };
    let Ok(holder) = env.find_class(c"JniSmoke") else {
        return 2;
    };
    if !matches!(
        env.find_class(c"lutinrs/IntentionallyAbsent"),
        Err(Error::PendingException)
    ) || env.version() != Err(Error::PendingException)
    {
        // Abort ensures the fixture cannot appear to pass if an exception
        // happened to be pending despite an incorrect Rust-side result.
        std::process::abort();
    }
    drop(holder); // DeleteLocalRef must remain valid with the exception pending.
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_loadClass(
    ptr: *mut c_void,
    _: *mut c_void,
    loader: *mut c_void,
    mode: i32,
) -> i32 {
    // SAFETY: JVM passed an environment for this native call.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else {
        return 1;
    };
    let Some(loader) = NonNull::new(loader) else {
        return 2;
    };
    let name = match mode {
        0 | 1 => c"JniSmoke",
        2 => c"java.lang.String",
        3 => c"java/lang/String",
        4 => c"lutinrs.IntentionallyAbsent",
        _ => return 3,
    };
    // SAFETY: JVM passed a live non-null reference with declared ClassLoader type.
    let outcome = unsafe { env.load_owned_class(loader, name) };
    match (mode, outcome.map(drop)) {
        (0, Ok(_))
        | (1 | 2, Err(Error::WrongDefiningLoader))
        | (3, Err(Error::InvalidClassName))
        | (4, Err(Error::PendingException)) => 0,
        // Abort so that a pending exception cannot hide a wrong Rust result.
        (4, _) => std::process::abort(),
        _ => 4,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_buffer(
    ptr: *mut c_void,
    _: *mut c_void,
    empty: u8,
) -> *mut c_void {
    // SAFETY: Java calls this directly, with an active JNI local frame.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let raw = {
        let input = vec![0_u8, 1, 127, 255];
        let bytes = if empty == 0 { input.as_slice() } else { &[] };
        env.copy_byte_buffer(bytes).unwrap().into_raw()
    };
    // Rust's source is already dropped; Java must still see the owned bytes.
    raw
}

#[no_mangle]
extern "system" fn Java_JniSmoke_constructLoader(
    ptr: *mut c_void,
    _: *mut c_void,
    parent: *mut c_void,
    reject: u8,
) -> i32 {
    // SAFETY: current JNI call supplies the environment and a ClassLoader.
    let run = || -> Result<(), Error> {
        let env = unsafe { Env::from_raw(ptr) }?;
        let name = if reject == 0 {
            c"JniSmoke$FixtureLoader"
        } else {
            c"JniSmoke$RejectingLoader"
        };
        let class = env.find_class(name)?;
        let bytes = env.copy_byte_buffer(&[42])?;
        // SAFETY: both fixture classes have the exact constructor signature.
        unsafe { env.new_buffer_loader(&class, NonNull::new(parent), &bytes) }.map(drop)
    };
    match (reject, run()) {
        (0, Ok(())) | (1, Err(Error::PendingException)) => 0,
        (1, _) => std::process::abort(),
        _ => 1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_allocStateless(ptr: *mut c_void, _: *mut c_void) -> *mut c_void {
    // SAFETY: JVM supplied the environment for this frame.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke$Stateless").unwrap();
    // SAFETY: test class has no per-instance state or invariants.
    unsafe { class.alloc_instance() }.unwrap().into_raw()
}

#[no_mangle]
extern "system" fn Java_JniSmoke_vmThreads(ptr: *mut c_void, _: *mut c_void) -> i32 {
    // SAFETY: JVM supplied the live environment on this thread.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let native_thread =
        std::thread::scope(|scope| scope.spawn(|| vm.with_current_env(|_| ())).join().unwrap());
    if !matches!(native_thread, Ok(None)) {
        return 1;
    }
    let owned_ok = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let check = vm.with_attached_env(|outer| {
                    outer.version().unwrap();
                    vm.with_attached_env(|inner| inner.find_class(c"java/lang/Object").is_ok())
                });
                matches!(check, Ok(Ok(true)))
                    && matches!(vm.with_current_env(|_| ()), Ok(None))
                    && matches!(
                        vm.with_attached_env(|current| {
                            assert!(matches!(
                                current.find_class(c"lutinrs/IntentionallyAbsent"),
                                Err(Error::PendingException)
                            ));
                        }),
                        Err(Error::AttachmentException)
                    )
                    && matches!(vm.with_current_env(|_| ()), Ok(None))
            })
            .join()
            .unwrap()
    });
    if !owned_ok || vm.with_attached_env(|current| current.version()).is_err() {
        return 3;
    }
    // Verify that an explicitly handled exception leaves the attached
    // environment usable and does not escape back to the Java caller.
    let handled = |current: &Env<'_>| {
        assert!(matches!(
            current.find_class(c"lutinrs/IntentionallyAbsent"),
            Err(Error::PendingException)
        ));
        assert_eq!(current.discard_pending_exception(), Ok(true));
        assert_eq!(current.discard_pending_exception(), Ok(false));
        current.version()
    };
    match vm.with_current_env(handled) {
        Ok(Some(Ok(version))) if version >= 0x0001_0006 => 0,
        _ => 2,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_vmGlobalClass(
    ptr: *mut c_void,
    _: *mut c_void,
    throwing: u8,
) -> i32 {
    // SAFETY: Java supplied the current frame and environment.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let class = env.find_class(c"JniSmoke").unwrap();
    let global = vm.keep_class(&class).unwrap();
    drop(class);
    if throwing != 0 {
        assert!(matches!(
            env.find_class(c"lutinrs/IntentionallyAbsent"),
            Err(Error::PendingException)
        ));
        return i32::from(global.close().is_err());
    }
    // Two consumers obtain independent local references across separate
    // attachments without relying on FindClass for the application class.
    let success = std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            vm.with_attached_env(|current| global.local(current).unwrap().static_int(c"LEVEL"))
        });
        let second = scope.spawn(|| {
            vm.with_attached_env(|current| global.local(current).unwrap().static_int(c"LEVEL"))
        });
        matches!(first.join().unwrap(), Ok(Ok(42))) && matches!(second.join().unwrap(), Ok(Ok(42)))
    });
    if !success {
        return 1;
    }
    // Create a retained reference on a native thread and detach the
    // producer before accessing it elsewhere. No producer Env may survive.
    let produced = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                vm.with_attached_env(|current| {
                    let class = current.find_class(c"java/lang/Integer").unwrap();
                    vm.keep_class(&class).unwrap()
                })
                .unwrap()
            })
            .join()
            .unwrap()
    });
    if produced.local(&env).unwrap().static_int(c"MAX_VALUE") != Ok(i32::MAX) {
        return 2;
    }
    // Close one class and drop the other on a detached thread, and ensure
    // the temporary cleanup attachment has been relinquished afterward.
    let vm_ref = &vm;
    let cleaned = std::thread::scope(|scope| {
        scope
            .spawn(move || {
                let before = matches!(vm_ref.with_current_env(|_| ()), Ok(None));
                let closed = global.close().is_ok();
                drop(produced);
                let after = matches!(vm_ref.with_current_env(|_| ()), Ok(None));
                before && closed && after
            })
            .join()
            .unwrap()
    });
    i32::from(!cleaned)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_parentIdentity(
    ptr: *mut c_void,
    _: *mut c_void,
    parent: *mut c_void,
    different: *mut c_void,
    platform_parent: *mut c_void,
) -> i32 {
    // SAFETY: Java fixture supplied its current frame and ClassLoader arguments.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let app = env.find_class(c"JniSmoke").unwrap();
    let platform = env.find_class(c"java/sql/Driver").unwrap();
    let bootstrap = env.find_class(c"java/lang/String").unwrap();
    // SAFETY: both nullable or non-null parent references have the declared
    // ClassLoader type and are valid in this frame.
    let ok = unsafe {
        app.defining_parent_matches(NonNull::new(parent)) == Ok(true)
            && app.defining_parent_matches(NonNull::new(different)) == Ok(false)
            && platform.defining_parent_matches(NonNull::new(platform_parent)) == Ok(true)
            && bootstrap.defining_parent_matches(None) == Ok(false)
    };
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_readInt(ptr: *mut c_void, _: *mut c_void, wrong_type: u8) -> i32 {
    // SAFETY: current Java call supplied the JNI environment.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke").unwrap();
    let name = if wrong_type == 0 { c"LEVEL" } else { c"WRONG" };
    match (wrong_type, class.static_int(name)) {
        (0, Ok(value)) => value,
        (1, Err(Error::PendingException)) => 0,
        _ => std::process::abort(),
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_extras(
    ptr: *mut c_void,
    _: *mut c_void,
    target: *mut c_void,
    throws_java: u8,
) -> i32 {
    // SAFETY: this is the current JNI frame and Java supplied the exact fixture type.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke$ExtraFixture").unwrap();
    let reader = unsafe {
        raw::android::intent::NamedExtras::new(&env, NonNull::new(target).unwrap(), &class)
    }
    .unwrap();
    if throws_java != 0 {
        return match reader.string_extra("throw") {
            Err(Error::PendingException) => 0,
            _ => std::process::abort(),
        };
    }
    let ok = reader.int_extra("int", 0) == Ok(-27)
        && reader.int_extra("absent", -91) == Ok(-91)
        && reader
            .string_extra("名字\0🦀")
            .as_ref()
            .ok()
            .and_then(|str| str.as_deref())
            == Some("雪\0🦀")
        && reader.string_extra("empty") == Ok(Some(String::new()))
        && reader.string_extra("missing") == Ok(None)
        && reader.string_extra("bad") == Err(Error::InvalidUtf16);
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_metadata(
    ptr: *mut c_void,
    _: *mut c_void,
    target: *mut c_void,
    throwing: u8,
) -> i32 {
    // SAFETY: current JVM fixture frame and the live declared receiver.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke$ExtraFixture").unwrap();
    let receiver = NonNull::new(target).unwrap();
    let read = |getter: &core::ffi::CStr| {
        // SAFETY: every named fixture getter has the exact String signature.
        unsafe { raw::android::intent::read_text_metadata(&env, receiver, &class, getter) }
    };
    if throwing != 0 {
        return match read(c"throwingText") {
            Err(Error::PendingException) => 0,
            _ => std::process::abort(),
        };
    }
    // SAFETY: the fixture receiver is a live Java object in this frame.
    let ok = unsafe { env.object_class_name(receiver) } == Ok("JniSmoke$ExtraFixture".into())
        && read(c"getAction") == Ok(Some("fixture.action".into()))
        && read(c"getDataString") == Ok(Some("fixture:雪🦀\0".into()))
        && read(c"getType") == Ok(None)
        && read(c"emptyText") == Ok(Some(String::new()))
        && read(c"invalidText") == Err(Error::InvalidUtf16);
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_primitives(
    ptr: *mut c_void,
    _: *mut c_void,
    target: *mut c_void,
    mode: i32,
) -> i32 {
    // SAFETY: the Java frame supplies its own environment and declared receiver.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke$ExtraFixture").unwrap();
    let receiver = NonNull::new(target).unwrap();
    let boolean = |name, default| {
        // SAFETY: live fixture declares both exact boolean signatures.
        unsafe { raw::android::intent::read_bool_extra(&env, receiver, &class, name, default) }
    };
    let long = |name, default| {
        // SAFETY: the fixture declares the exact String/long signature.
        unsafe { raw::android::intent::read_long_extra(&env, receiver, &class, name, default) }
    };
    if mode == 1 {
        return i32::from(boolean("throw", Some(false)) != Err(Error::PendingException));
    }
    if mode == 2 {
        return i32::from(long("throw", 0) != Err(Error::PendingException));
    }
    let ok = boolean("yes", Some(false)) == Ok(true)
        && boolean("no", Some(true)) == Ok(false)
        && boolean("missing", Some(false)) == Ok(false)
        && boolean("missing", Some(true)) == Ok(true)
        && boolean("yes", None) == Ok(true)
        && boolean("null", None) == Ok(true)
        && boolean("missing", None) == Ok(false)
        && long("long", 0) == Ok(-9_876_543_210_123)
        && long("missing", i64::MIN) == Ok(i64::MIN)
        && long("missing", i64::MAX) == Ok(i64::MAX);
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_resourceValues(
    ptr: *mut c_void,
    _: *mut c_void,
    target: *mut c_void,
    mode: i32,
) -> i32 {
    // SAFETY: the real Java fixture passes a live environment and its receiver.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke$ResourceFixture").unwrap();
    let receiver = NonNull::new(target).unwrap();
    let text = |id| {
        // SAFETY: fixture implements the exact getString(int) signature.
        unsafe { raw::android::resources::read_string_resource(&env, receiver, &class, id) }
    };
    let integer = |name, id| {
        // SAFETY: fixture declares the selected int(int) signature.
        unsafe { raw::android::resources::read_int_resource(&env, receiver, &class, name, id) }
    };
    if mode == 1 {
        return i32::from(text(-1) != Err(Error::PendingException));
    }
    if mode == 2 {
        return i32::from(integer(c"getColor", -1) != Err(Error::PendingException));
    }
    let ok = text(7) == Ok("文字🦀".into())
        && text(0) == Ok(String::new())
        && integer(c"getColor", 7).map(|value| value as u32) == Ok(0xff123456)
        && integer(c"getDimensionPixelSize", 7) == Ok(19)
        && integer(c"getDimensionPixelSize", 0) == Ok(-3);
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_documentRequest(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    create: u8,
) -> i32 {
    // SAFETY: real JVM frame and verification-only Activity stub, no actual picker.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    unsafe {
        assert_eq!(
            main.request_create_document(activity, "text/plain", "../bad", 32),
            Err(Error::InvalidDocumentRequest)
        );
        assert_eq!(
            main.request_open_document(activity, "bad", 31),
            Err(Error::InvalidDocumentRequest)
        );
        if create == 0 {
            main.request_open_document(activity, "image/*", 31).unwrap();
        } else {
            main.request_create_document(activity, "text/plain", "工作.txt", 32)
                .unwrap();
        }
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_documentResult(
    ptr: *mut c_void,
    _: *mut c_void,
    data: *mut c_void,
    mode: i32,
) -> i32 {
    // SAFETY: JVM supplies synthetic result Intent, never dereferenced as a provider.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let result = unsafe {
        env.borrow_activity_result(31, if mode == 2 { 0 } else { -1 }, NonNull::new(data))
    }
    .unwrap();
    use raw::android::DocumentSelection;
    let actual = result
        .document_selection(if mode == 1 { 32 } else { 31 })
        .unwrap();
    assert_eq!(
        actual,
        match mode {
            0 => match actual {
                DocumentSelection::SelectedContentUri(ref value) => {
                    assert_eq!(value.as_uri(), "content://fixture/doc/1");
                    actual.clone()
                }
                _ => panic!("expected selected URI"),
            },
            1 => DocumentSelection::Unrelated,
            2 => DocumentSelection::Canceled,
            _ => DocumentSelection::MissingOrUnsupportedUri,
        }
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_makeSyntheticFd(_: *mut c_void, _: *mut c_void) -> i32 {
    use std::{
        io::{Seek, SeekFrom, Write},
        os::fd::IntoRawFd,
    };
    let path = std::env::temp_dir().join(format!("lutinrs-fd-fixture-{}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    std::fs::remove_file(path).unwrap();
    file.write_all(b"synthetic selected document").unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.into_raw_fd()
}

#[no_mangle]
extern "system" fn Java_JniSmoke_selectedFd(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame, synthetic result and disposable file descriptor.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let result = unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) }.unwrap();
    let raw::android::DocumentSelection::SelectedContentUri(selection) =
        result.document_selection(31).unwrap()
    else {
        panic!("expected picker result")
    };
    let _: &raw::android::SelectedDocument = &selection;
    let fd = unsafe { env.open_selected_document_read(NonNull::new(context).unwrap(), &selection) }
        .unwrap()
        .unwrap();
    let mut file = std::fs::File::from(fd);
    use std::io::Read;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"synthetic selected document");
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_audioOutputProfiles(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, mode: i32,
) -> i32 {
    use raw::android::{AudioProfileAssessment as A, AudioProfileChannels as C, AudioProfileRequest as Q};
    // SAFETY: actual JNI frame with the owned synthetic Context.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let result = unsafe { env.app_audio_output_profiles(NonNull::new(context).unwrap()) };
    if mode == 1 {
        assert!(matches!(result, Err(Error::ArrayTooLarge)));
    } else if mode == 2 {
        assert!(matches!(result, Ok(None)));
    } else {
        let outputs = result.unwrap().unwrap();
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].category.raw(), 2);
        assert_eq!(outputs[1].category.raw(), 8);
        assert_eq!(outputs[0].profiles.len(), 2);
        assert!(outputs[1].profiles.is_empty());
        let q = Q { format: 2, encapsulation: 0, sample_rate_hz: 48_000, channels: C::PositionMask(12) };
        assert_eq!(outputs[0].assess(q), A::AdvertisedTogether);
        assert_eq!(outputs[0].assess(Q { channels: C::PositionMask(4), ..q }), A::NotAdvertised);
        assert_eq!(outputs[0].assess(Q { channels: C::IndexMask(7), ..q }), A::NotFullyEnumerated);
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_writeCreated(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    intent: *mut c_void,
    fd: i32,
    scenario: i32,
) -> i32 {
    use raw::android::{CreatedDocumentWriteError as W, DocumentCreation as C};
    use std::{io::{Read, Seek, SeekFrom, Write}, os::fd::FromRawFd};
    // The host resolver simulates Java's descriptor lifetime; this File owns
    // the actual unlinked host fd and closes it when the fixture ends.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let result = unsafe { env.borrow_activity_result(32, -1, NonNull::new(intent)) }.unwrap();
    assert!(matches!(unsafe { result.document_creation(31) }.unwrap(), C::Unrelated));
    let C::Created(created) = (unsafe { result.document_creation(32) }).unwrap() else {
        panic!("expected an explicit synthetic CREATE_DOCUMENT result");
    };
    let mut calls = 0;
    let written = unsafe {
        env.write_created_document(NonNull::new(context).unwrap(), created, |fd| {
            calls += 1;
            if matches!(scenario, 1 | 5) {
                return Err(std::io::Error::other("synthetic unsuccessful writer"));
            }
            std::fs::File::from(fd.try_clone_to_owned()?).write_all(b"Rust save")?;
            Ok(9)
        })
    };
    match scenario {
        0 => assert!(matches!(written, Ok(Some(9)))),
        1 => assert!(matches!(written, Err(W::Write(_)))),
        2 => {
            assert!(matches!(written, Err(W::Bridge(Error::PendingException))));
            assert!(env.discard_pending_exception().unwrap());
        }
        3 => assert!(matches!(written, Err(W::DescriptorUnavailable { close: None }))),
        4 => assert!(matches!(written, Ok(None))),
        5 => {
            assert!(matches!(written, Err(W::WriteAndClose { close: Error::PendingException, .. })));
            assert!(env.discard_pending_exception().unwrap());
        }
        _ => panic!("unexpected writer fixture scenario"),
    }
    assert_eq!(calls, (scenario != 3 && scenario != 4) as u32);
    assert!(!env.exception_pending().unwrap());
    file.seek(SeekFrom::Start(0)).unwrap();
    let mut prefix = [0; 9];
    file.read_exact(&mut prefix).unwrap();
    assert_eq!(&prefix, if matches!(scenario, 0 | 2) { b"Rust save" } else { b"synthetic" });
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_readAppResult(
    ptr: *mut c_void,
    _: *mut c_void,
    data: *mut c_void,
) -> i32 {
    // SAFETY: live synthetic Intent received from verification-only app Activity stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let result: raw::android::ReceivedActivityResult<'_, '_> =
        unsafe { env.borrow_activity_result(37, -1, NonNull::new(data)) }.unwrap();
    assert_eq!(result.request_code, 37);
    assert!(result.is_ok());
    assert_eq!(
        result.data.unwrap().string_extra("value"),
        Ok(Some("app-only".into()))
    );
    let canceled = unsafe { env.borrow_activity_result(37, 0, None) }.unwrap();
    assert!(!canceled.is_ok());
    assert!(canceled.data.is_none());
    assert!(matches!(
        unsafe { env.borrow_activity_result(-1, 0, None) },
        Err(Error::InvalidActivityResultCode)
    ));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appResult(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    own_caller: u8,
) -> i32 {
    // SAFETY: actual JVM frame and verification-only app Activity.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    let mut data = unsafe { env.app_intent(activity, "dev.lutinrs.fixture.Detail") }.unwrap();
    data.put_string("value", "app-only").unwrap();
    use raw::android::AppActivityResultCode;
    unsafe { main.start_app_activity_for_result(activity, &data, 37) }.unwrap();
    assert_eq!(
        unsafe {
            main.set_app_activity_result(activity, AppActivityResultCode::Custom(-2), Some(&data))
        },
        Err(Error::InvalidActivityResultCode)
    );
    assert_eq!(
        unsafe { main.set_app_activity_result(activity, AppActivityResultCode::Ok, Some(&data)) },
        Ok(own_caller != 0)
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appIntents(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame and verification-only Activity ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let receiver = NonNull::new(activity).unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    // SAFETY: fixture is a live app-owned Context with matching signatures.
    let mut intent: raw::android::AppIntent<'_, '_> =
        unsafe { env.app_intent(receiver, "dev.lutinrs.fixture.Receiver") }.unwrap();
    intent.set_action("dev.lutinrs.fixture.ACTION").unwrap();
    intent.put_string("text", "收件🦀").unwrap();
    intent.put_int("int", -17).unwrap();
    intent.put_float("float", -0.0).unwrap();
    intent.put_double("double", f64::INFINITY).unwrap();
    intent.put_byte_array("bytes", &[0, 127, 128, 255]).unwrap();
    intent.put_byte_array("empty", &[]).unwrap();
    intent
        .put_int_array("ints", &[i32::MIN, 0, i32::MAX])
        .unwrap();
    intent
        .put_long_array("longs", &[i64::MIN, 0, i64::MAX])
        .unwrap();
    intent.put_long_array("empty_longs", &[]).unwrap();
    intent
        .put_string_array("array", &[Some("🦀"), None, Some(""), Some("字")])
        .unwrap();
    intent.put_string_array("empty_array", &[]).unwrap();
    {
        let view = intent.read().unwrap();
        assert_eq!(
            view.float_extra("float", 1.0).unwrap().to_bits(),
            (-0.0_f32).to_bits()
        );
        assert_eq!(view.double_extra("double", 1.0), Ok(f64::INFINITY));
        assert_eq!(view.float_extra("missing", 2.25), Ok(2.25));
        assert!(view.double_extra("missing", f64::NAN).unwrap().is_nan());
    }
    intent.put_long("long", i64::MIN).unwrap();
    intent.put_boolean("bool", true).unwrap();
    let view = intent.read().unwrap();
    assert_eq!(view.action(), Ok(Some("dev.lutinrs.fixture.ACTION".into())));
    assert_eq!(view.string_extra("text"), Ok(Some("收件🦀".into())));
    assert_eq!(view.int_extra("int", 0), Ok(-17));
    assert_eq!(view.long_extra("long", 0), Ok(i64::MIN));
    assert_eq!(view.bool_extra("bool", false), Ok(true));
    assert_eq!(
        view.byte_array_extra("bytes", 4),
        Ok(Some(vec![0, 127, 128, 255]))
    );
    assert_eq!(view.byte_array_extra("bytes", 3), Err(Error::ArrayTooLarge));
    assert_eq!(view.byte_array_extra("empty", 0), Ok(Some(vec![])));
    assert_eq!(view.byte_array_extra("missing", 0), Ok(None));
    assert_eq!(
        view.int_array_extra("ints", 3),
        Ok(Some(vec![i32::MIN, 0, i32::MAX]))
    );
    assert_eq!(view.int_array_extra("ints", 2), Err(Error::ArrayTooLarge));
    assert_eq!(
        view.long_array_extra("longs", 3),
        Ok(Some(vec![i64::MIN, 0, i64::MAX]))
    );
    assert_eq!(view.long_array_extra("empty_longs", 0), Ok(Some(vec![])));
    assert_eq!(view.long_array_extra("ints", 3), Ok(None));
    assert_eq!(view.byte_array_extra("text", 100), Ok(None));
    assert_eq!(
        view.string_array_extra("array", 4, 3),
        Ok(Some(vec![
            Some("🦀".into()),
            None,
            Some("".into()),
            Some("字".into())
        ]))
    );
    assert_eq!(
        view.string_array_extra("array", 3, 3),
        Err(Error::ArrayTooLarge)
    );
    assert_eq!(
        view.string_array_extra("array", 4, 2),
        Err(Error::StringTooLong)
    );
    assert_eq!(
        view.string_array_extra("empty_array", 0, 0),
        Ok(Some(vec![]))
    );
    assert_eq!(view.string_array_extra("missing", 0, 0), Ok(None));
    drop(view);
    // SAFETY: same fixture Context.
    unsafe { intent.send_broadcast(receiver) }.unwrap();
    let other = unsafe { env.app_intent(receiver, "other.app.Receiver") };
    assert!(matches!(other, Err(Error::InvalidComponentName)));
    let detail = unsafe { env.app_intent(receiver, "dev.lutinrs.fixture.Detail") }.unwrap();
    unsafe { main.start_app_activity(receiver, &detail) }.unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_privateShareProvider(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    use raw::android::{PrivateSharePath, PrivateShareProvider};
    // SAFETY: exact verified JVM fixture uses an in-memory PackageManager.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let activity = NonNull::new(activity).unwrap();
    for (authority, expected) in [
        ("dev.lutinrs.fixture.files", PrivateShareProvider::Ready),
        ("dev.lutinrs.fixture.disabled", PrivateShareProvider::Disabled),
        ("dev.lutinrs.fixture.exported", PrivateShareProvider::Exported),
        ("dev.lutinrs.fixture.nogrant", PrivateShareProvider::GrantsNotDeclared),
        ("dev.lutinrs.fixture.pathOnly", PrivateShareProvider::PathScopedGrants),
        ("dev.lutinrs.fixture.missing", PrivateShareProvider::Unavailable),
        ("dev.lutinrs.fixture.wrongAlias", PrivateShareProvider::Unavailable),
        ("dev.lutinrs.fixture.foreign", PrivateShareProvider::Unavailable),
        ("dev.other.files", PrivateShareProvider::Unavailable),
        ("0@dev.lutinrs.fixture.files", PrivateShareProvider::Unavailable),
    ] {
        if unsafe { env.private_share_provider(activity, authority) } != Ok(expected) { return 1; }
    }
    for (uri, expected) in [
        ("content://dev.lutinrs.fixture.pathOnly/one", PrivateSharePath::ManifestAllowsPath),
        ("content://dev.lutinrs.fixture.pathOnly/%6fne", PrivateSharePath::ManifestAllowsPath),
        ("content://dev.lutinrs.fixture.pathOnly/one-extra", PrivateSharePath::NotInDeclaredGrantPaths),
        ("content://dev.lutinrs.fixture.pathOnly/one?variant", PrivateSharePath::Unavailable),
        ("content://dev.lutinrs.fixture.nogrant/one", PrivateSharePath::Unavailable),
        ("content://dev.other.files/one", PrivateSharePath::Unavailable),
        ("content://dev.lutinrs.fixture.files/anything", PrivateSharePath::ManifestAllowsPath),
    ] {
        if unsafe { env.private_share_path(activity, uri) } != Ok(expected) { return 2; }
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_incomingImageClip(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use raw::android::IncomingImageClipResult::*;
    // SAFETY: synthetic own Intent in the current JVM test frame.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let intent = unsafe { env.borrow_intent(NonNull::new(intent).unwrap()) }.unwrap();
    match intent.incoming_image_clip() {
        Ok(NotImageShare) => 0,
        Ok(ExplicitStreamPresent) => 1,
        Ok(MissingClip) => 2,
        Ok(MalformedClip) => 3,
        Ok(OverBudget) => 4,
        Ok(Images(batch)) if batch.mime_type == "image/*" && batch.content_uris == [
            "content://fixture.shared/one", "content://fixture.shared/two", "content://fixture.shared/one",
        ] => 5,
        _ => -1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_incomingImageShares(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use raw::android::IncomingImageSharesResult::*;
    // SAFETY: current disposable JVM fixture with a live synthetic Intent.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let intent = unsafe { env.borrow_intent(NonNull::new(intent).unwrap()) }.unwrap();
    match intent.incoming_image_shares() {
        Ok(NotImageSendMultiple) => 0,
        Ok(UnsupportedPlatform) => 1,
        Ok(MissingStream) => 2,
        Ok(MalformedStream) => 3,
        Ok(OverBudget) => 4,
        Ok(Images(batch)) if batch.mime_type == "image/*" && batch.content_uris == [
            "content://fixture.shared/one", "content://fixture.shared/two", "content://fixture.shared/one",
        ] => 5,
        _ => -1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_boundedIntentCaption(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
    budget: i32,
) -> i32 {
    // SAFETY: current host fixture with a live synthetic Intent.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let intent = unsafe { env.borrow_intent(NonNull::new(intent).unwrap()) }.unwrap();
    match intent.string_extra_bounded("android.intent.extra.TEXT", budget as usize) {
        Ok(None) => 0,
        Ok(Some(value)) if value.is_empty() => 1,
        Err(raw::Error::StringTooLong) => 2,
        Ok(Some(value)) if value == "图🦀" => 3,
        _ => -1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_incomingImageShare(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use raw::android::IncomingImageShareResult::*;
    // SAFETY: current host JNI frame and verification-only delivered Intent.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let intent = unsafe { env.borrow_intent(NonNull::new(intent).unwrap()) }.unwrap();
    match intent.incoming_image_share() {
        Ok(NotImageSend) => 0,
        Ok(UnsupportedPlatform) => 1,
        Ok(MissingStream) => 2,
        Ok(MalformedStream) => 3,
        Ok(OverBudget) => 4,
        Ok(Image(image))
            if image.mime_type == "image/png" && image.content_uri == "content://fixture.shared/%F0%9F%A6%80" => 5,
        Err(raw::Error::PendingException) => -2,
        _ => -1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_clipboardImagePaste(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    expected_time: i64,
) -> i32 {
    use raw::android::{ClipboardImageOffer, ClipboardImagePaste};
    // SAFETY: actual JVM frame and a local in-memory clipboard fixture.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    let offer = (expected_time > 0).then_some(ClipboardImageOffer {
        copied_at_unix_millis: Some(expected_time),
    });
    match unsafe { main.paste_image_content_uri(activity, offer) } {
        Ok(ClipboardImagePaste::Unavailable) => 0,
        Ok(ClipboardImagePaste::ChangedSinceOffer) => 1,
        Ok(ClipboardImagePaste::ContentUri(value))
            if value == "content://dev.lutinrs.fixture/synthetic%20image" => 2,
        Err(raw::Error::StringTooLong) => 3,
        _ => -1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_clipboardImageOffer(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i64 {
    // SAFETY: actual JVM frame, using the in-memory clipboard ABI fixture.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    match unsafe { main.clipboard_image_offer(activity) } {
        Ok(Some(offer)) => offer.copied_at_unix_millis.unwrap_or(0),
        Ok(None) => -1,
        Err(raw::Error::PendingException) => -2,
        Err(error) => panic!("clipboard image metadata ABI: {error}"),
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_copySensitiveClipboard(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    expect_failure: u8,
) -> i32 {
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    let result = unsafe { main.copy_plain_text_with_sensitive_hint(activity, "fixture", "synthetic") };
    if expect_failure != 0 {
        assert_eq!(result, Err(raw::Error::PendingException));
    } else {
        assert_eq!(result, Ok(()));
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_clipboardBudget(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    budget: i32,
    fits: u8,
) -> i32 {
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    let result = unsafe { main.paste_plain_text_bounded(activity, budget as usize) };
    if fits != 0 {
        assert_eq!(result, Ok(Some("A界🦀".into())));
    } else {
        assert_eq!(result, Err(raw::Error::StringTooLong));
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_clipboard(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    non_text: u8,
) -> i32 {
    // SAFETY: current JVM fixture frame; Activity owns its in-memory clipboard stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let context = NonNull::new(activity).unwrap();
    // SAFETY: this is only the fixture's in-memory clipboard; no real device data.
    unsafe {
        assert_eq!(main.paste_plain_text(context), Ok(None));
        if non_text == 0 {
            main.copy_plain_text(context, "fixture", "剪贴板🦀")
                .unwrap();
            assert_eq!(main.paste_plain_text(context), Ok(Some("剪贴板🦀".into())));
            main.copy_plain_text(context, "fixture", "").unwrap();
            assert_eq!(main.paste_plain_text(context), Ok(Some(String::new())));
        }
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_windowInsetsMissing(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame and matching verification Activity stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    assert_eq!(unsafe { main.app_window_insets(activity) }, Ok(None));
    assert_eq!(
        unsafe { main.request_ime_visibility(activity, true) },
        Ok(false)
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_dialer(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    prefill: u8,
) -> i32 {
    use raw::android::DialNumber;
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let number = (prefill != 0).then(|| DialNumber::new("+12025550123").unwrap());
    let prepared = env.prepare_system_dialer(number).unwrap();
    assert!(prepared.matches(number).unwrap());
    // This is a host stub Activity that only stores the argument in memory.
    unsafe { main.show_system_dialer(NonNull::new(activity).unwrap(), number) }.unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_attachmentSharesheet(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    launch: u8,
) -> i32 {
    // SAFETY: actual JVM frame backed by an inert stand-in Activity.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    let own = "content://dev.lutinrs.fixture.pathOnly/%6fne";
    if launch == 0 {
        for (uri, mime) in [
            ("content://dev.lutinrs.fixture.pathOnly/one-neighbor", "image/png"),
            ("content://dev.external.files/one", "image/png"),
            (own, "image/*"),
            (own, "image/png;other"),
        ] {
            if unsafe { main.show_private_attachment_sharesheet(activity, uri, mime) } != Ok(false) {
                return 1;
            }
        }
        return 0;
    }
    if unsafe { main.show_private_attachment_sharesheet(activity, own, "image/png") } == Ok(true) { 0 } else { 2 }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_sharesheet(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    // SAFETY: JVM fixture; these calls build a synthetic in-memory chooser.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    unsafe { main.show_text_sharesheet(NonNull::new(activity).unwrap(), "分享🦀") }.unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_notificationTap(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    code: i32,
    note: i32,
    enabled: u8,
) -> i32 {
    use raw::android::TextNotification;
    // SAFETY: current JVM fixture, in-memory Activity and notification manager.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let activity = NonNull::new(activity).unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let mut intent = unsafe { env.app_intent(activity, "dev.lutinrs.fixture.SessionActivity") }.unwrap();
    intent.put_int("session", note).unwrap();
    let spec = TextNotification {
        id: code, channel_id: "fixture", small_icon: 123, title: "Tap fixture", text: "Only synthetic",
    };
    if unsafe { main.post_text_notification_with_activity_tap(
        activity, spec, core::num::NonZeroI32::new(code).unwrap(), &intent,
    ) } == Ok(enabled != 0) { 0 } else { 1 }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_notifications(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    available: u8,
) -> i32 {
    // SAFETY: current JVM frame and in-memory verification Activity.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let activity = NonNull::new(activity).unwrap();
    use raw::android::{NotificationImportance, TextNotification};
    unsafe {
        assert_eq!(main.app_notifications_enabled(activity), Ok(available != 0));
        if available != 0 {
            main.ensure_notification_channel(
                activity,
                "fixture",
                "Fixture",
                NotificationImportance::Low,
            )
            .unwrap();
        }
        let result = main.post_text_notification(
            activity,
            TextNotification {
                id: 17,
                channel_id: "fixture",
                small_icon: 123,
                title: "标题",
                text: "内容🦀",
            },
        );
        assert_eq!(result, Ok(available != 0));
        if available != 0 {
            main.cancel_notification(activity, 17).unwrap();
        }
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_communicationAudioFixture(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    mode: i32,
    exact: *mut c_void,
    stale: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM fixture with synthetic app AudioManager and callback.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let context = NonNull::new(context).unwrap();
    let listener_class = env.find_class(c"JniSmoke$FocusFixture").unwrap();
    let listener = unsafe { listener_class.alloc_instance() }.unwrap();
    use raw::android::{
        CommunicationAudioSession, CommunicationRoute, CommunicationRouteConfirmation,
        CommunicationRouteKind, CommunicationRouteStatus, FocusDecision,
    };
    let result = unsafe { main.prepare_communication_audio(&vm, context, &listener) };
    if mode == 0 {
        assert!(matches!(
            result,
            Err(Error::CommunicationPermissionUnavailable)
        ));
        return 0;
    }
    let mut session: CommunicationAudioSession<'_, '_> = result.unwrap();
    if mode == 99 {
        use raw::android::{AudioProfileAssessment as A, AudioProfileChannels as C, AudioProfileRequest as Q};
        let routes = session.available_routes(&main).unwrap().unwrap();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].kind(), routes[1].kind());
        let first = session.route_output_profiles(&main, routes[0]).unwrap().unwrap();
        let second = session.route_output_profiles(&main, routes[1]).unwrap().unwrap();
        let q = Q { format: 2, encapsulation: 0, sample_rate_hz: 48000, channels: C::PositionMask(12) };
        assert_eq!(first.assess(q), A::AdvertisedTogether);
        assert_eq!(second.assess(q), A::NotAdvertised);
        session.close(&main).unwrap();
        assert!(matches!(session.route_output_profiles(&main, routes[0]), Err(Error::CommunicationAudioClosed)));
        let next_listener = unsafe { listener_class.alloc_instance() }.unwrap();
        let mut next = unsafe { main.prepare_communication_audio(&vm, context, &next_listener) }.unwrap();
        assert!(matches!(next.route_output_profiles(&main, routes[0]), Err(Error::CommunicationRouteUnavailable)));
        next.close(&main).unwrap();
        return 0;
    }
    let focus_token = session.focus_callback_token().unwrap();
    let focus_receiver = NonNull::new(listener.as_raw()).unwrap();
    assert_eq!(
        unsafe { session.observe_focus_notification(&main, focus_token, focus_receiver, 1) },
        Err(Error::CommunicationFocusCallbackUnavailable)
    );
    let prepared: raw::android::AudioSessionState = session.state();
    assert!(!prepared.focus_registered);
    assert!(!prepared.may_feed_owned_output());
    assert_eq!(session.route_callback_token(), None);
    assert_eq!(session.current_route_status(&main), Err(Error::CommunicationRouteUnavailable));
    assert!(matches!(
        unsafe { main.prepare_communication_audio(&vm, context, &listener) },
        Err(Error::CommunicationAudioBusy)
    ));
    if mode == 1 {
        assert_eq!(session.start(&main), Ok(FocusDecision::Denied));
        assert!(!session.state().mode_requested);
        session.close(&main).unwrap();
        return 0;
    }
    assert_eq!(session.start(&main), Ok(FocusDecision::Granted));
    assert_eq!(session.start(&main), Ok(FocusDecision::Granted));
    assert!(session.state().mode_request_accepted);
    assert!(session.state().may_feed_owned_output());
    if mode == 2 {
        let route_class = env.find_class(c"JniSmoke$RouteFixture").unwrap();
        let route_callback = unsafe { route_class.alloc_instance() }.unwrap();
        assert_eq!(
            unsafe { session.register_route_listener(&main, context, &route_callback) },
            Ok(true)
        );
        assert!(session.state().route_listener_registered);
        let route_token = session.route_callback_token().unwrap();
        assert_eq!(
            unsafe { session.register_route_listener(&main, context, &route_callback) },
            Err(Error::CommunicationAudioBusy)
        );
        assert_eq!(unsafe { session.route_change_kind(&main, None) }, Ok(None));
        let receiver = NonNull::new(route_callback.as_raw()).unwrap();
        let routes: Vec<CommunicationRoute> = session.available_routes(&main).unwrap().unwrap();
        assert_eq!(routes.len(), 2);
        let speaker = routes
            .into_iter()
            .find(|x| x.kind() == CommunicationRouteKind::Speaker)
            .unwrap();
        assert_eq!(session.current_route_status(&main).unwrap(), Some(CommunicationRouteStatus {
            current: Some(CommunicationRouteKind::Earpiece),
            requested: None,
            confirmation: CommunicationRouteConfirmation::NoRequest,
        }));
        assert_eq!(session.select_route(&main, speaker), Ok(true));
        // Same category is not enough to confirm the exact requested device.
        assert_eq!(session.current_route_status(&main).unwrap(), Some(CommunicationRouteStatus {
            current: Some(CommunicationRouteKind::Speaker),
            requested: Some(CommunicationRouteKind::Speaker),
            confirmation: CommunicationRouteConfirmation::Unconfirmed,
        }));
        assert_eq!(session.current_route_status(&main).unwrap(), Some(CommunicationRouteStatus {
            current: Some(CommunicationRouteKind::Speaker),
            requested: Some(CommunicationRouteKind::Speaker),
            confirmation: CommunicationRouteConfirmation::Confirmed,
        }));
        let wrong_listener = unsafe { route_class.alloc_instance() }.unwrap();
        let wrong = NonNull::new(wrong_listener.as_raw()).unwrap();
        assert_eq!(
            unsafe { session.observe_route_notification(&main, route_token, wrong, NonNull::new(exact)) },
            Err(Error::CommunicationRouteUnavailable)
        );
        let stale = unsafe { session.observe_route_notification(&main, route_token, receiver, NonNull::new(stale)) }.unwrap();
        assert!(!stale.notification_matches_current);
        assert_eq!(stale.reported, Some(CommunicationRouteKind::Speaker));
        assert_eq!(stale.current.confirmation, CommunicationRouteConfirmation::Confirmed);
        let exact = unsafe { session.observe_route_notification(&main, route_token, receiver, NonNull::new(exact)) }.unwrap();
        assert!(exact.notification_matches_current);
        let absent = unsafe { session.observe_route_notification(&main, route_token, receiver, None) }.unwrap();
        assert!(!absent.notification_matches_current && absent.reported.is_none());
        let wrong_focus_listener = unsafe { listener_class.alloc_instance() }.unwrap();
        let wrong_focus = NonNull::new(wrong_focus_listener.as_raw()).unwrap();
        assert_eq!(
            unsafe { session.observe_focus_notification(&main, focus_token, wrong_focus, -2) },
            Err(Error::CommunicationFocusCallbackUnavailable)
        );
        assert!(session.state().focus_granted);
        unsafe { session.observe_focus_notification(&main, focus_token, focus_receiver, -2) }
            .unwrap();
        assert!(!session.state().focus_granted);
        assert!(!session.state().may_feed_owned_output());
        assert_eq!(
            unsafe { session.observe_route_notification(&main, route_token, receiver, None) },
            Err(Error::CommunicationRouteUnavailable)
        );
        assert_eq!(session.current_route_status(&main), Err(Error::CommunicationRouteUnavailable));
        assert_eq!(
            session.select_route(&main, speaker),
            Err(Error::CommunicationRouteUnavailable)
        );
        unsafe { session.observe_focus_notification(&main, focus_token, focus_receiver, 1) }.unwrap();
        assert!(session.state().focus_granted);
        assert!(session.state().may_feed_owned_output());
        unsafe { session.observe_focus_notification(&main, focus_token, focus_receiver, -1) }.unwrap();
        assert!(!session.state().may_feed_owned_output());
        assert!(session.state().needs_cleanup && session.state().focus_registered);
        assert_eq!(
            unsafe { session.observe_focus_notification(&main, focus_token, focus_receiver, 1) },
            Err(Error::CommunicationCleanupRequired)
        );
        assert_eq!(session.start(&main), Err(Error::CommunicationCleanupRequired));
        assert!(!session.state().may_feed_owned_output());
        session.close(&main).unwrap();
        session.close(&main).unwrap();
        assert_eq!(session.focus_callback_token(), None);
        assert_eq!(session.route_callback_token(), None);
        assert_eq!(
            unsafe { session.observe_focus_notification(&main, focus_token, focus_receiver, -2) },
            Err(Error::CommunicationAudioClosed)
        );
        let mut later =
            unsafe { main.prepare_communication_audio(&vm, context, &listener) }.unwrap();
        // Stale route rejected without another platform audio operation.
        assert_eq!(
            later.select_route(&main, speaker),
            Err(Error::CommunicationRouteUnavailable)
        );
        let new_token = later.focus_callback_token().unwrap();
        assert_ne!(new_token, focus_token);
        assert_eq!(later.start(&main), Ok(FocusDecision::Granted));
        assert_eq!(
            unsafe { later.observe_focus_notification(&main, focus_token, focus_receiver, -2) },
            Err(Error::CommunicationFocusCallbackUnavailable)
        );
        assert!(later.state().focus_granted && later.state().may_feed_owned_output());
        assert_eq!(
            unsafe { later.register_route_listener(&main, context, &route_callback) },
            Ok(true)
        );
        assert_ne!(later.route_callback_token(), Some(route_token));
        assert_eq!(
            unsafe { later.observe_route_notification(&main, route_token, receiver, None) },
            Err(Error::CommunicationRouteUnavailable)
        );
        later.close(&main).unwrap();
    } else {
        assert_eq!(
            session.close(&main),
            Err(Error::CommunicationCleanupFailed(0))
        );
        assert!(
            session.state().needs_cleanup
                && session.state().focus_registered
                && !session.state().mode_requested
                && !session.state().focus_granted
                && !session.state().may_feed_owned_output()
        );
        assert!(matches!(
            unsafe { main.prepare_communication_audio(&vm, context, &listener) },
            Err(Error::CommunicationAudioBusy)
        ));
        assert_eq!(
            session.start(&main),
            Err(Error::CommunicationCleanupRequired)
        );
        session.close(&main).unwrap();
        assert!(!session.state().open);
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_handlerRequests(ptr: *mut c_void, _: *mut c_void) -> i32 {
    use std::time::Duration;
    // SAFETY: actual JVM frame and synthetic app Handler/Runnable.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let class = env.find_class(c"JniSmoke$HandlerFixture").unwrap();
    let first = unsafe { class.alloc_instance() }.unwrap();
    let second = unsafe { class.alloc_instance() }.unwrap();
    let handler: raw::android::AppMainHandler<'_, '_> = env.app_main_handler().unwrap();
    let retained: raw::android::RetainedMainHandler<'_, '_> = handler.retain(&vm).unwrap();
    let callback = vm.keep_instance(&first).unwrap();
    assert_eq!(unsafe { handler.post(&first) }, Ok(true));
    assert_eq!(
        unsafe { handler.post_delayed(&second, Duration::from_millis(9876543210)) },
        Ok(true)
    );
    assert_eq!(
        unsafe { handler.post_delayed(&first, Duration::MAX) },
        Err(Error::InvalidCallbackDelay)
    );
    drop(handler);
    drop(first);
    let local = retained.local(&env).unwrap();
    let first = callback.local(&env).unwrap();
    // Removing from an unrelated Handler must not remove either queued item.
    let other = env.app_main_handler().unwrap();
    unsafe { other.remove(&second) }.unwrap();
    unsafe { local.remove(&first) }.unwrap();
    drop(local);
    drop(first);
    retained.close().unwrap();
    callback.close().unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_frameRequests(ptr: *mut c_void, _: *mut c_void) -> i32 {
    // SAFETY: actual JVM frame and verification-only frame callback class.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let class = env.find_class(c"JniSmoke$FrameFixture").unwrap();
    // SAFETY: fixture has no instance fields or constructor invariants.
    let first = unsafe { class.alloc_instance() }.unwrap();
    let second = unsafe { class.alloc_instance() }.unwrap();
    let retained: raw::VmGlobalInstance<'_, '_> = vm.keep_instance(&first).unwrap();
    // SAFETY: fixture implements the exact FrameCallback interface.
    unsafe { main.post_frame_callback(&first) }.unwrap();
    unsafe { main.post_frame_callback(&second) }.unwrap();
    drop(first);
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                vm.with_attached_env(|worker| {
                    let local = retained.local(worker).unwrap();
                    assert_eq!(
                        unsafe { worker.object_class_name(NonNull::new(local.as_raw()).unwrap()) }
                            .unwrap(),
                        "JniSmoke$FrameFixture"
                    );
                })
                .unwrap()
            })
            .join()
            .unwrap();
    });
    let duplicate = retained.local(&env).unwrap();
    // SAFETY: retains the original object identity.
    unsafe { main.remove_frame_callback(&duplicate) }.unwrap();
    drop(duplicate);
    retained.close().unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_permissionResults(
    ptr: *mut c_void,
    _: *mut c_void,
    names: *mut c_void,
    results: *mut c_void,
    mode: i32,
) -> i32 {
    // SAFETY: actual Java String[] and int[] fixture arguments.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    if mode >= 4 {
        use raw::android::{PermissionState, PlatformPermissionResult};
        let names = NonNull::new(names).unwrap();
        let results = NonNull::new(results).unwrap();
        let code = if mode == 6 { -1 } else { i32::MAX };
        let wide = unsafe { env.borrow_platform_permission_results(code, names, results, 8) };
        match mode {
            4 => {
                let decoded = wide.unwrap();
                assert_eq!(decoded.request_code, i32::MAX);
                assert_eq!(decoded.decisions.len(), 1);
                assert_eq!(decoded.decisions[0].permission, "dev.fixture.ONE");
                assert_eq!(decoded.decisions[0].state, PermissionState::Denied);
                assert_eq!(
                    unsafe { env.borrow_permission_results(code, names, results, 8) },
                    Err(Error::InvalidPermissionResult)
                );
            }
            5 => assert_eq!(
                wide,
                Ok(PlatformPermissionResult {
                    request_code: i32::MAX,
                    decisions: vec![]
                })
            ),
            6 | 7 => assert_eq!(wide, Err(Error::InvalidPermissionResult)),
            _ => unreachable!(),
        }
        return 0;
    }
    let result = unsafe {
        env.borrow_permission_results(
            17,
            NonNull::new(names).unwrap(),
            NonNull::new(results).unwrap(),
            if mode == 3 { 1 } else { 8 },
        )
    };
    use raw::android::{PermissionDecision, PermissionResult, PermissionState};
    match mode {
        0 => assert_eq!(
            result,
            Ok(PermissionResult {
                request_code: 17,
                decisions: vec![
                    PermissionDecision {
                        permission: "dev.fixture.ONE".into(),
                        state: PermissionState::Granted
                    },
                    PermissionDecision {
                        permission: "dev.fixture.TWO".into(),
                        state: PermissionState::Denied
                    }
                ]
            })
        ),
        1 => assert_eq!(
            result,
            Ok(PermissionResult {
                request_code: 17,
                decisions: vec![]
            })
        ),
        2 => assert_eq!(result, Err(Error::InvalidPermissionResult)),
        _ => assert_eq!(result, Err(Error::ArrayTooLarge)),
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_pendingPermissionRequest(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame and its verification-only Activity instance.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let names = ["dev.fixture.TWO", "dev.fixture.ONE"];
    let pending = raw::android::PendingPermissionRequest::new(i32::MAX, &names).unwrap();
    unsafe { main.request_pending_permissions(NonNull::new(activity).unwrap(), &pending) }.unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_activityThread(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame and verification-only matching Activity ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main: raw::android::MainThread<'_, '_> = env.android_main_thread().unwrap().unwrap();
    let receiver = NonNull::new(activity).unwrap();
    // SAFETY: the Java fixture owns the live Activity ABI stub.
    unsafe {
        assert_eq!(main.activity_title(receiver), Ok(None));
        main.set_activity_title(receiver, "标题🦀").unwrap();
        assert_eq!(main.activity_title(receiver), Ok(Some("标题🦀".into())));
        assert_eq!(main.requested_orientation(receiver), Ok(-1));
        main.set_requested_orientation(receiver, raw::android::RequestedOrientation::Landscape)
            .unwrap();
        assert_eq!(main.requested_orientation(receiver), Ok(0));
        assert_eq!(main.activity_is_finishing(receiver), Ok(false));
        assert_eq!(main.activity_is_destroyed(receiver), Ok(false));
        assert_eq!(main.move_activity_task_to_back(receiver, true), Ok(true));
        assert_eq!(main.move_activity_task_to_back(receiver, false), Ok(false));
        let insets: raw::android::AppWindowInsets =
            main.app_window_insets(receiver).unwrap().unwrap();
        assert_eq!(
            insets.system_bars,
            raw::android::Insets {
                left: 0,
                top: 24,
                right: 0,
                bottom: 48
            }
        );
        assert_eq!(insets.display_cutout.left, 10);
        assert_eq!(insets.keyboard.bottom, 300);
        assert!(insets.keyboard_visible);
        let icons: raw::android::AppSystemBarIcons =
            main.app_system_bar_icons(receiver).unwrap().unwrap();
        assert!(icons.dark_status_icons);
        assert!(!icons.dark_navigation_icons);
        assert_eq!(
            main.set_app_system_bar_icons(receiver, None, Some(true)),
            Ok(true)
        );
        assert_eq!(
            main.set_app_system_bar_icons(receiver, Some(false), None),
            Ok(true)
        );
        let icons = main.app_system_bar_icons(receiver).unwrap().unwrap();
        assert!(!icons.dark_status_icons);
        assert!(icons.dark_navigation_icons);
        assert_eq!(
            main.set_app_decor_fits_system_windows(receiver, false),
            Ok(true)
        );
        assert_eq!(main.request_ime_visibility(receiver, true), Ok(true));
        assert_eq!(main.request_ime_visibility(receiver, false), Ok(true));
        main.set_keep_screen_on(receiver, true).unwrap();
        main.set_keep_screen_on(receiver, false).unwrap();
        assert_eq!(
            main.activity_haptic_feedback(receiver, raw::android::HapticFeedback::ClockTick),
            Ok(true)
        );
        assert_eq!(
            main.activity_haptic_feedback(receiver, raw::android::HapticFeedback::LongPress),
            Ok(false)
        );
        main.show_toast(receiver, "提示🦀", raw::android::ToastLength::Long)
            .unwrap();
        assert_eq!(
            env.self_permission(receiver, "dev.fixture.GRANTED"),
            Ok(raw::android::PermissionState::Granted)
        );
        assert_eq!(
            env.self_permission(receiver, "dev.fixture.DENIED"),
            Ok(raw::android::PermissionState::Denied)
        );
        assert_eq!(
            main.should_show_permission_rationale(receiver, "dev.fixture.RATIONALE"),
            Ok(true)
        );
        assert_eq!(
            main.should_show_permission_rationale(receiver, "dev.fixture.DENIED"),
            Ok(false)
        );
        assert_eq!(
            main.request_permissions(receiver, &["dev.fixture.ONE", "dev.fixture.ONE"], 17),
            Err(Error::InvalidPermissionRequest)
        );
        assert_eq!(
            main.request_permissions(receiver, &["dev.fixture.ONE"], -1),
            Err(Error::InvalidPermissionRequest)
        );
        assert_eq!(
            main.request_permissions(receiver, &["not-a-permission"], 17),
            Err(Error::InvalidPermissionRequest)
        );
        main.request_permissions(receiver, &["dev.fixture.ONE", "dev.fixture.TWO"], 17)
            .unwrap();
        main.finish_activity(receiver).unwrap();
        assert_eq!(main.activity_is_finishing(receiver), Ok(true));
    }
    let vm = env.java_vm().unwrap();
    let worker = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                vm.with_attached_env(|worker| worker.android_main_thread().unwrap().is_none())
            })
            .join()
            .unwrap()
    });
    i32::from(!matches!(worker, Ok(true)))
}

#[no_mangle]
extern "system" fn Java_JniSmoke_configuration(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame plus exact verification-only Context ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual: raw::android::ResourceConfiguration =
        unsafe { env.app_configuration(NonNull::new(context).unwrap()) }.unwrap();
    let ok = actual.language_tags == ["en-US", "zh-Hant-TW"]
        && actual.orientation == raw::android::Orientation::Landscape
        && actual.night_mode == raw::android::NightMode::Dark
        && actual.layout_direction == raw::android::LayoutDirection::RightToLeft
        && actual.screen_width_dp == 800
        && actual.screen_height_dp == 480
        && actual.smallest_screen_width_dp == 360
        && actual.font_scale == 1.25;
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_metrics(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame and test-only matching Context ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let receiver = NonNull::new(context).unwrap();
    // SAFETY: the stub provides current Resources and matching metric signatures.
    let metrics: raw::android::ResourceMetrics =
        unsafe { env.app_resource_metrics(receiver) }.unwrap();
    let sp = unsafe { env.app_sp_to_px(receiver, 12.0) }.unwrap();
    let ok = metrics.density == 2.5
        && metrics.density_dpi == 400
        && metrics.width_pixels == 1080
        && metrics.height_pixels == 1920
        && metrics.dp_to_px(10.0) == 25.0
        && sp == 30.75;
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appDisplay(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    modern: u8,
) -> i32 {
    // SAFETY: actual JVM frame, synthetic display-associated Context.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual = unsafe { env.app_display_info(NonNull::new(context).unwrap()) }.unwrap();
    use raw::android::{AppDisplayInfo, DisplayRotation};
    assert_eq!(
        actual,
        (modern != 0).then_some(AppDisplayInfo {
            refresh_hz: 59.94,
            mode_refresh_hz: 120.,
            mode_width_pixels: 1080,
            mode_height_pixels: 2400,
            rotation: DisplayRotation::Deg90
        })
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appTheme(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    modern: u8,
) -> i32 {
    // SAFETY: actual JVM frame and synthetic app mode service.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let context = NonNull::new(context).unwrap();
    use raw::android::AppNightPreference;
    unsafe {
        assert_eq!(
            env.app_color_contrast(context),
            Ok((modern != 0).then_some(0.5))
        );
        assert_eq!(
            main.set_app_night_preference(context, AppNightPreference::Light),
            Ok(modern != 0)
        );
        assert_eq!(
            main.set_app_night_preference(context, AppNightPreference::Dark),
            Ok(modern != 0)
        );
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appLocales(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    modern: u8,
) -> i32 {
    // SAFETY: real JVM frame, app-only in-memory LocaleManager fixture.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let context = NonNull::new(context).unwrap();
    unsafe {
        if modern == 0 {
            assert_eq!(env.app_selected_locales(context), Ok(None));
            assert_eq!(
                main.set_app_selected_locales(context, &["ja-JP"]),
                Ok(false)
            );
        } else {
            assert_eq!(env.app_selected_locales(context), Ok(Some(vec![])));
            assert_eq!(
                main.set_app_selected_locales(context, &["ja-JP", "zh-Hant-TW", "ja-JP"]),
                Ok(true)
            );
            assert_eq!(
                env.app_selected_locales(context),
                Ok(Some(vec!["ja-JP".into(), "zh-Hant-TW".into()]))
            );
            assert_eq!(
                main.set_app_selected_locales(context, &["ja,JP"]),
                Err(Error::InvalidLocaleTag)
            );
            assert_eq!(
                main.set_app_selected_locales(context, &["en--US"]),
                Err(Error::PendingException)
            );
            // Test-only clearing after verifying preservation, so we can inspect the unchanged fixture.
            assert!(env.discard_pending_exception().unwrap());
            assert_eq!(
                env.app_selected_locales(context),
                Ok(Some(vec!["ja-JP".into(), "zh-Hant-TW".into()]))
            );
            assert_eq!(main.set_app_selected_locales(context, &[]), Ok(true));
            assert_eq!(env.app_selected_locales(context), Ok(Some(vec![])));
        }
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appInfo(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    legacy: u8,
) -> i32 {
    // SAFETY: the fixture supplies its current JVM frame and a matching Context ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual: raw::android::AppInfo =
        unsafe { env.app_info(NonNull::new(context).unwrap()) }.unwrap();
    let ok = actual.package_name == "dev.lutinrs.fixture"
        && actual.target_sdk == 35
        && actual.debuggable
        && if legacy != 0 {
            actual.version_name.is_none() && actual.version_code == 7
        } else {
            actual.version_name.as_deref() == Some("版本🦀") && actual.version_code == 4_294_967_297
        };
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_externalPaths(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    use std::path::PathBuf;
    // SAFETY: the actual JVM fixture supplies its app Context ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let receiver = NonNull::new(context).unwrap();
    // SAFETY: exact Android Context methods implemented by the fixture.
    let ok = unsafe {
        env.app_external_files_dir(receiver) == Ok(Some(PathBuf::from("/fixture/external/files")))
            && env.app_external_cache_dir(receiver) == Ok(None)
            && env.app_external_files_dirs(receiver)
                == Ok(vec![
                    Some("/fixture/external/files".into()),
                    None,
                    Some("/fixture/secondary/文件".into()),
                ])
            && env.app_external_cache_dirs(receiver)
                == Ok(vec![None, Some("/fixture/secondary/cache".into())])
    };
    i32::from(!ok)
}

#[no_mangle]
extern "system" fn Java_JniSmoke_powerInfo(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    modern: u8,
) -> i32 {
    // SAFETY: actual JVM frame and matching verification-only Context stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual: raw::android::AppPowerInfo =
        unsafe { env.app_power_info(NonNull::new(context).unwrap()) }.unwrap();
    assert!(actual.power_save_mode);
    assert_eq!(
        actual.thermal_status,
        (modern != 0).then_some(raw::android::ThermalStatus::Severe)
    );
    assert_eq!(
        raw::android::ThermalStatus::from(9),
        raw::android::ThermalStatus::Unknown(9)
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_connectivity(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    expected: i32,
) -> i32 {
    // SAFETY: actual JVM frame and matching verification-only app service.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual = unsafe { env.app_connectivity(NonNull::new(context).unwrap()) }.unwrap();
    use raw::android::{ConnectivityState, NetworkAvailability, PermissionState};
    assert_eq!(
        actual,
        match expected {
            0 => ConnectivityState::PermissionUnavailable(PermissionState::Denied),
            1 => ConnectivityState::Available(NetworkAvailability {
                internet_capability: true,
                validated: true,
                not_metered: false
            }),
            2 => ConnectivityState::NoDefaultNetwork,
            _ => ConnectivityState::CapabilityUnavailable,
        }
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_networkRegistration(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    callback: *mut c_void,
    mode: i32,
) {
    use raw::android::{
        DefaultNetworkClose as Close, DefaultNetworkRegistration as Register, PermissionState,
    };
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let result = unsafe {
        vm.register_app_default_network(
            &env,
            NonNull::new(context).unwrap(),
            NonNull::new(callback).unwrap(),
        )
    }
    .unwrap();
    match (mode, result) {
        (0, Register::PermissionUnavailable(PermissionState::Denied))
        | (1, Register::WrongCallbackType) => {}
        (2, Register::Registered(mut token)) => {
            let worker_vm = &vm;
            std::thread::scope(|scope| {
                scope
                    .spawn(move || {
                        worker_vm.with_attached_env(|worker| {
                            assert_eq!(token.unregister(worker), Ok(Close::Unregistered));
                            assert_eq!(token.unregister(worker), Ok(Close::AlreadyAttempted));
                        })
                        .unwrap()
                    })
                    .join()
                    .unwrap();
            });
        }
        (
            3,
            Register::Uncertain {
                mut subscription,
                error,
            },
        ) => {
            assert_eq!(error, raw::Error::PendingException);
            assert_eq!(
                subscription.unregister(&env),
                Err(raw::Error::PendingException)
            );
            assert!(env.discard_pending_exception().unwrap());
            assert_eq!(subscription.unregister(&env), Ok(Close::Unregistered));
        }
        (4, Register::Registered(mut token)) => {
            assert_eq!(
                token.unregister(&env),
                Ok(Close::Uncertain(raw::Error::PendingException))
            );
            assert_eq!(token.unregister(&env), Ok(Close::AlreadyAttempted));
            assert!(env.exception_pending().unwrap());
        }
        _ => panic!("unexpected network registration"),
    };
}

#[no_mangle]
extern "system" fn Java_JniSmoke_networkPayload(
    ptr: *mut c_void,
    _: *mut c_void,
    caps: *mut c_void,
) -> u8 {
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    match unsafe { env.network_availability_from_callback(NonNull::new(caps).unwrap()) } {
        Ok(flags) => (flags.internet_capability && flags.validated && !flags.not_metered) as u8,
        Err(raw::Error::UnexpectedJavaType("NetworkCapabilities")) => 0,
        value => panic!("unexpected payload: {value:?}"),
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_networkTracker(
    ptr: *mut c_void,
    _: *mut c_void,
    first: *mut c_void,
    equal: *mut c_void,
    other: *mut c_void,
    caps: *mut c_void,
) {
    use raw::android::{
        DefaultNetworkAccess as Access, DefaultNetworkSnapshot as State, DefaultNetworkTracker, NetworkAvailability,
    };
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let generation = core::num::NonZeroU64::new(1).unwrap();
    let stale = core::num::NonZeroU64::new(2).unwrap();
    let [first, equal, other, caps] = [first, equal, other, caps].map(|p| NonNull::new(p).unwrap());
    let mut tracker = DefaultNetworkTracker::new(&vm, generation);
    // SAFETY: verification references belong to this JVM frame. Deliberately
    // separate equal wrappers model distinct parcel deliveries by Android.
    unsafe {
        assert!(!env.is_same_object(first, equal).unwrap());
        assert_eq!(tracker.available(&env, stale, first).unwrap(), None);
        assert_eq!(
            tracker.available(&env, generation, first).unwrap(),
            Some(State::WaitingForCapabilities)
        );
        assert_eq!(tracker.available(&env, generation, equal).unwrap(), None);
        assert_eq!(tracker.access(), Access::NotReported);
        assert_eq!(tracker.blocked_status_changed(&env, stale, equal, true).unwrap(), None);
        assert_eq!(tracker.blocked_status_changed(&env, generation, other, true).unwrap(), None);
        assert_eq!(tracker.blocked_status_changed(&env, generation, equal, true).unwrap(), Some(Access::Blocked));
        assert_eq!(tracker.blocked_status_changed(&env, generation, first, true).unwrap(), None);
        assert_eq!(tracker.snapshot(), State::WaitingForCapabilities);

        assert_eq!(
            tracker
                .capabilities_changed(&env, generation, equal, caps)
                .unwrap(),
            Some(State::Available(NetworkAvailability {
                internet_capability: true,
                validated: true,
                not_metered: false,
            }))
        );
        assert_eq!(
            tracker
                .capabilities_changed(&env, generation, equal, caps)
                .unwrap(),
            None
        );
        assert_eq!(
            tracker.available(&env, generation, other).unwrap(),
            Some(State::WaitingForCapabilities)
        );
        assert_eq!(tracker.access(), Access::NotReported);
        assert_eq!(tracker.blocked_status_changed(&env, generation, first, false).unwrap(), None);
        assert_eq!(tracker.blocked_status_changed(&env, generation, other, false).unwrap(), Some(Access::NotBlocked));
        assert_eq!(
            tracker
                .capabilities_changed(&env, generation, equal, caps)
                .unwrap(),
            None
        );
        assert_eq!(tracker.lost(&env, generation, first).unwrap(), None);
        assert_eq!(tracker.lost(&env, stale, other).unwrap(), None);
        assert_eq!(
            tracker.lost(&env, generation, other).unwrap(),
            Some(State::NoDefault)
        );
        assert_eq!(
            tracker.available(&env, generation, first).unwrap(),
            Some(State::WaitingForCapabilities)
        );
        tracker.close();
        assert_eq!(tracker.access(), Access::NotReported);
        assert_eq!(tracker.blocked_status_changed(&env, generation, first, true).unwrap(), None);
        assert_eq!(tracker.available(&env, generation, other).unwrap(), None);
        assert_eq!(tracker.snapshot(), State::NoDefault);
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_storageCapacity(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    // SAFETY: actual JNI frame, synthetic app paths and StatFs fixture.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    use raw::android::{AppStorageArea, AppStorageCapacity};
    for area in [
        AppStorageArea::Files,
        AppStorageArea::Cache,
        AppStorageArea::ExternalFiles,
    ] {
        let actual = unsafe { env.app_storage_capacity(context, area) }
            .unwrap()
            .unwrap();
        assert_eq!(
            actual,
            AppStorageCapacity {
                available_bytes: 4294967296,
                free_bytes: 5368709120,
                total_bytes: 8589934592
            }
        );
    }
    assert_eq!(
        unsafe { env.app_storage_capacity(context, AppStorageArea::ExternalCache) },
        Ok(None)
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_clockInfo(ptr: *mut c_void, _: *mut c_void) -> i32 {
    // SAFETY: actual JVM frame and static synthetic clock ABI.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual: raw::android::AndroidClockSnapshot = env.android_clocks().unwrap();
    assert_eq!(
        actual,
        raw::android::AndroidClockSnapshot {
            elapsed_realtime_nanos: 9876543210123,
            uptime_millis: 9876543,
            current_thread_cpu_millis: 2147483666,
        }
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_memoryInfo(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
) -> i32 {
    // SAFETY: actual JVM frame and matching verification-only Context stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let actual = unsafe { env.app_memory_info(NonNull::new(context).unwrap()) }.unwrap();
    assert_eq!(
        actual,
        raw::android::AppMemoryInfo {
            memory_class_mb: 128,
            large_memory_class_mb: 256,
            low_ram_device: true,
            available_bytes: 357913941,
            total_bytes: 8589934592,
            low_memory_threshold_bytes: 536870912,
            low_memory: true,
        }
    );
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_preferences(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    wrong_type: u8,
) -> i32 {
    // SAFETY: current JVM fixture and its test-only Context ABI stub.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let receiver = NonNull::new(context).unwrap();
    // SAFETY: the stub implements the identical Android Context declaration.
    let prefs: raw::android::SharedPreferences<'_, '_> =
        unsafe { env.app_preferences(receiver, "fixture") }.unwrap();
    if wrong_type != 0 {
        return i32::from(prefs.int("text", 0) != Err(Error::PendingException));
    }
    // Proof of JNI signatures and guard behavior, not Android disk persistence.
    assert_eq!(prefs.string("missing", None), Ok(None));
    assert_eq!(
        prefs.string("missing", Some("默认🦀")),
        Ok(Some("默认🦀".into()))
    );
    assert_eq!(prefs.int("missing", -1), Ok(-1));
    assert_eq!(prefs.long("missing", i64::MIN), Ok(i64::MIN));
    assert_eq!(prefs.float("missing", -0.5), Ok(-0.5));
    assert_eq!(prefs.string_set("missing", 0, 0), Ok(None));
    assert_eq!(prefs.boolean("missing", true), Ok(true));
    assert_eq!(prefs.contains("missing"), Ok(false));
    let mut abandoned: raw::android::SharedPreferencesEditor<'_, '_> = prefs.edit().unwrap();
    abandoned.put_int("unused", 7).unwrap();
    drop(abandoned);
    assert_eq!(prefs.contains("unused"), Ok(false));
    let mut edit = prefs.edit().unwrap();
    edit.put_string("text", "姓名🦀").unwrap();
    edit.put_int("count", -17).unwrap();
    edit.put_long("wide", i64::MAX).unwrap();
    edit.put_float("ratio", -0.0).unwrap();
    edit.put_string_set("tags", &["z", "🦀", "z", ""]).unwrap();
    let mut long_tags = [
        "short".to_owned(),
        "a".repeat(128),
        "b".repeat(129),
        "中".repeat(140),
        "🦀".repeat(256),
        "d".repeat(4096),
        "e".repeat(4097),
    ];
    let refs: Vec<_> = long_tags.iter().map(String::as_str).collect();
    edit.put_string_set("long_tags", &refs).unwrap();
    edit.put_string_set("empty_tags", &[]).unwrap();
    edit.put_boolean("enabled", false).unwrap();
    assert_eq!(edit.apply(), Ok(()));
    assert_eq!(prefs.string("text", None), Ok(Some("姓名🦀".into())));
    assert_eq!(prefs.int("count", 0), Ok(-17));
    assert_eq!(prefs.long("wide", 0), Ok(i64::MAX));
    assert_eq!(
        prefs.float("ratio", 1.0).unwrap().to_bits(),
        (-0.0_f32).to_bits()
    );
    assert_eq!(prefs.boolean("enabled", true), Ok(false));
    assert_eq!(
        prefs.string_set("tags", 3, 3),
        Ok(Some(vec!["".into(), "z".into(), "🦀".into()]))
    );
    assert_eq!(prefs.string_set("tags", 2, 3), Err(Error::ArrayTooLarge));
    assert_eq!(prefs.string_set("tags", 3, 2), Err(Error::StringTooLong));
    let long_units = long_tags.iter().map(|value| value.encode_utf16().count()).sum::<usize>();
    long_tags.sort_unstable();
    assert_eq!(
        prefs.string_set("long_tags", long_tags.len(), long_units),
        Ok(Some(long_tags.to_vec()))
    );
    assert_eq!(
        prefs.string_set("long_tags", long_tags.len(), long_units - 1),
        Err(Error::StringTooLong)
    );
    assert_eq!(
        prefs.string_set("long_tags", long_tags.len() - 1, long_units),
        Err(Error::ArrayTooLarge)
    );
    assert_eq!(prefs.string_set("empty_tags", 0, 0), Ok(Some(vec![])));
    assert_eq!(prefs.contains("enabled"), Ok(true));
    let mut edit = prefs.edit().unwrap();
    edit.remove("count").unwrap();
    assert_eq!(edit.commit(), Ok(true));
    assert_eq!(prefs.contains("count"), Ok(false));
    let clear_fixture = unsafe { env.app_preferences(receiver, "fixture-clear") }.unwrap();
    let mut seed = clear_fixture.edit().unwrap();
    seed.put_string_set("tags", &["synthetic"]).unwrap();
    seed.commit().unwrap();
    let mut abandoned_clear = clear_fixture.edit().unwrap();
    abandoned_clear.clear().unwrap();
    drop(abandoned_clear);
    assert_eq!(clear_fixture.contains("tags"), Ok(true));
    let mut reset = clear_fixture.edit().unwrap();
    reset.put_string("keep", "value").unwrap();
    reset.clear().unwrap();
    assert_eq!(clear_fixture.contains("tags"), Ok(true));
    reset.commit().unwrap();
    assert_eq!(clear_fixture.contains("tags"), Ok(false));
    assert_eq!(clear_fixture.string("keep", None), Ok(Some("value".into())));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_storage(
    ptr: *mut c_void,
    _: *mut c_void,
    target: *mut c_void,
    throwing: u8,
) -> i32 {
    // SAFETY: current Java frame supplies its environment and fixture receiver.
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let class = env.find_class(c"JniSmoke$DirectoryFixture").unwrap();
    let receiver = NonNull::new(target).unwrap();
    let read = |name: &core::ffi::CStr| {
        // SAFETY: every named fixture method is declared with the exact File signature.
        unsafe {
            raw::android::storage::read_directory(&env, receiver, &class, name, "fixture directory")
        }
    };
    if throwing != 0 {
        return match read(c"throwingDirectory") {
            Err(Error::PendingException) => 0,
            _ => std::process::abort(),
        };
    }
    for _ in 0..64 {
        let ok = read(c"getFilesDir").as_deref() == Ok(std::path::Path::new("/fixture/文件"))
            && read(c"getCacheDir").as_deref() == Ok(std::path::Path::new("/fixture/cache"))
            && read(c"getNoBackupFilesDir").as_deref()
                == Ok(std::path::Path::new("/fixture/no_backup"))
            && read(c"getCodeCacheDir").as_deref()
                == Ok(std::path::Path::new("/fixture/code_cache"))
            && read(c"getDataDir").as_deref() == Ok(std::path::Path::new("/fixture"))
            // SAFETY: live fixture receiver and exact declaration of getPackageName.
            && unsafe { raw::android::storage::read_package_name(&env, receiver, &class) }.as_deref()
                == Ok("dev.lutinrs.fixture")
            && read(c"noDirectory") == Err(Error::NullResult("fixture directory"))
            && read(c"invalidDirectory") == Err(Error::InvalidDirectoryPath)
            && read(c"relativeDirectory") == Err(Error::InvalidDirectoryPath);
        if !ok {
            return 1;
        }
    }
    0
}

// Purely synthetic host call identifier; no platform Telecom service exists here.
#[no_mangle]
extern "system" fn Java_JniSmoke_voipCallId(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, throwing: u8,
) -> i32 {
    use raw::android::VoipControlError;
    use telecom_state::{AppCallSession, CallDirection, TransactionError};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control = NonNull::new(control).unwrap();
    let mut session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let unrelated = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let owner = unsafe { env.retain_app_voip_control(&vm, control, &session) }.unwrap();
    assert_eq!(owner.call_id(&env, &unrelated), Err(VoipControlError::WrongTransaction));
    session.platform_ready(true).unwrap();
    let result = owner.call_id(&env, &session);
    if throwing != 0 {
        if result != Err(VoipControlError::Jni(Error::PendingException)) || !env.exception_pending().unwrap() {
            std::process::abort();
        }
        return 0;
    }
    let id = result.unwrap();
    assert_eq!(id.as_bytes(), 0x8123456789ABCDEFFEDCBA9876543210_u128.to_be_bytes());
    assert_eq!(format!("{id:?}"), "AppVoipCallId(<redacted>)");
    session.platform_closed();
    assert_eq!(owner.call_id(&env, &session), Err(VoipControlError::State(TransactionError::NotReady)));
    0
}

// Strictly synthetic Java Consumer, not a Telecom service or actual call.
#[no_mangle]
extern "system" fn Java_JniSmoke_voipControl(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, executor: *mut c_void,
    activation: *mut c_void, hold: *mut c_void, throwing: u8,
) -> i32 {
    use raw::android::VoipControlError;
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control = NonNull::new(control).unwrap();
    let executor = NonNull::new(executor).unwrap();
    let activation = NonNull::new(activation).unwrap();
    let hold = NonNull::new(hold).unwrap();
    let mut session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let first = unsafe { env.retain_app_voip_control(&vm, control, &session) }.unwrap();
    let duplicate = unsafe { env.retain_app_voip_control(&vm, control, &session) }.unwrap();
    session.platform_ready(true).unwrap();
    let activate = session.begin(CallOrigin::App, CallTransition::Activate).unwrap();
    // The JVM fixture callbacks only append booleans; they never reenter Rust.
    let active = unsafe { first.submit_activation(&env, &mut session, activate, executor, activation) };
    if throwing != 0 {
        // The JVM verifies the original exception is still pending, never swallowed.
        if !matches!(active, Err(VoipControlError::SubmissionUncertain(Error::PendingException)))
            || session.phase() != CallPhase::Uncertain || session.pending().is_some()
            || !env.exception_pending().unwrap()
        {
            std::process::abort();
        }
        return 0;
    }
    let active = active.unwrap();
    assert_eq!(session.phase(), CallPhase::Dialing);
    assert!(matches!(
        unsafe { duplicate.submit_activation(&env, &mut session, activate, executor, activation) },
        Err(VoipControlError::WrongTransaction)
    ));
    assert!(matches!(unsafe { active.finish(&env, &mut session, hold, true) }, Err(VoipControlError::WrongObject)));
    assert_eq!(unsafe { active.finish(&env, &mut session, activation, true) }.unwrap(), Completion::Applied(CallPhase::Active));
    assert!(matches!(unsafe { active.finish(&env, &mut session, activation, true) }, Err(VoipControlError::WrongTransaction)));
    let pause = session.begin(CallOrigin::App, CallTransition::Hold).unwrap();
    let paused = unsafe { first.submit_activation(&env, &mut session, pause, executor, hold) }.unwrap();
    assert_eq!(unsafe { paused.finish(&env, &mut session, hold, false) }.unwrap(), Completion::Rejected(CallPhase::Active));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipBinding(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, mode: i32,
) -> i32 {
    use raw::android::{VoipBindingCheckError, VoipBindingReadiness};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    let name = match mode {
        1 => "dev.other.NotOurs",
        7 => "dev.lutinrs.fixture.NotConnection",
        _ => "dev.lutinrs.fixture.OwnConnection",
    };
    let result = unsafe { env.inspect_voip_binding_service(context, name) };
    let expected = match mode {
        0 => Ok(VoipBindingReadiness::MissingOwnCallsPermission),
        1 => Err(VoipBindingCheckError::InvalidOwnServiceName),
        2 => Ok(VoipBindingReadiness::ServiceNotAvailable),
        3 => Ok(VoipBindingReadiness::Ready),
        4 => Ok(VoipBindingReadiness::UnprotectedService),
        5 => Ok(VoipBindingReadiness::DisabledOrNotExported),
        6 => Err(VoipBindingCheckError::UnexpectedResolution),
        7 => Ok(VoipBindingReadiness::InvalidServiceClass),
        _ => return -1,
    };
    if result == expected && matches!(env.exception_pending(), Ok(false)) { 0 } else { -2 }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipAccountReported(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use raw::android::VoipAccountError;
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    let result = unsafe { env.prepare_voip_account(context, "fixture", "Synthetic app account") }
        .and_then(|account| unsafe { account.is_reported_registered(context) });
    match result {
        Ok(false) => 0,
        Ok(true) => 1,
        Err(VoipAccountError::PermissionUnavailable) => 2,
        _ => -1,
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipSubmitAdmission(
    ptr: *mut c_void, _: *mut c_void, activity: *mut c_void, executor: *mut c_void,
    receiver: *mut c_void, handshakes: *mut c_void, events: *mut c_void,
    other_events: *mut c_void, supplied_control: *mut c_void, throwing: u8,
) -> i32 {
    use raw::android::{VoipBindingReadiness, VoipControlError, VoipMuteObservation};
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let vm = env.java_vm().unwrap();
    let activity = NonNull::new(activity).unwrap();
    let executor = NonNull::new(executor).unwrap();
    let receiver = NonNull::new(receiver).unwrap();
    let handshakes = NonNull::new(handshakes).unwrap();
    let events = NonNull::new(events).unwrap();
    let mut outgoing = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let account = unsafe { env.prepare_voip_account(activity, "fixture", "Synthetic app account") }.unwrap();
    let good = account.prepare_audio_call(CallDirection::Outgoing, "fixture-peer@example.invalid", "Fixture", true).unwrap();
    let wrong = account.prepare_audio_call(CallDirection::Incoming, "fixture-peer@example.invalid", "Fixture", true).unwrap();
    let ready = "dev.lutinrs.fixture.OwnConnection";
    let missing = "dev.lutinrs.fixture.MissingConnection";
    let mut pending = unsafe { env.prepare_app_voip_admission(&vm, &mut outgoing, receiver) }.unwrap();
    assert!(matches!(
        unsafe { pending.submit_add_call(&main, activity, &mut outgoing, &wrong, ready, executor, handshakes, events) },
        Err(VoipControlError::WrongTransaction)
    ));
    assert!(matches!(
        unsafe { pending.submit_add_call(&main, activity, &mut outgoing, &good, missing, executor, handshakes, events) },
        Err(VoipControlError::BindingNotReady(VoipBindingReadiness::ServiceNotAvailable))
    ));
    pending.observe_mute_on_submit().unwrap();
    let sent = unsafe { pending.submit_add_call(&main, activity, &mut outgoing, &good, ready, executor, handshakes, events) };
    if throwing != 0 {
        if !matches!(sent, Err(VoipControlError::SubmissionUncertain(Error::PendingException)))
            || outgoing.phase() != CallPhase::Uncertain || !env.exception_pending().unwrap()
        {
            std::process::abort();
        }
        return 0;
    }
    sent.unwrap();
    assert_eq!(outgoing.phase(), CallPhase::AwaitingPlatform);
    assert!(matches!(
        unsafe { pending.submit_add_call(&main, activity, &mut outgoing, &good, ready, executor, handshakes, events) },
        Err(VoipControlError::AdmissionAlreadySubmitted)
    ));
    assert!(matches!(pending.take_mute_observer(&outgoing), Err(VoipControlError::WrongTransaction)));
    assert_eq!(pending.observe_mute_on_submit(), Err(VoipControlError::AdmissionAlreadySubmitted));
    let native_control = NonNull::new(supplied_control).unwrap();
    let _control = unsafe { pending.accept(&env, &mut outgoing, receiver, native_control) }.unwrap();
    let mut observer = pending.take_mute_observer(&outgoing).unwrap().unwrap();
    assert!(pending.take_mute_observer(&outgoing).unwrap().is_none());
    assert_eq!(observer.state(&outgoing), Ok(VoipMuteObservation::Unknown));
    let mut other_session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    other_session.platform_ready(true).unwrap();
    assert_eq!(unsafe { observer.observe(&env, &other_session, events, 1) },
        Err(VoipControlError::WrongTransaction));
    assert_eq!(unsafe { observer.observe(&env, &outgoing, NonNull::new(other_events).unwrap(), 1) },
        Err(VoipControlError::WrongObject));
    assert_eq!(unsafe { observer.observe(&env, &outgoing, events, 2) },
        Err(VoipControlError::InvalidMuteValue));
    assert_eq!(observer.state(&outgoing), Ok(VoipMuteObservation::Unknown));
    assert_eq!(unsafe { observer.observe(&env, &outgoing, events, 1) }, Ok(true));
    assert_eq!(observer.state(&outgoing), Ok(VoipMuteObservation::Muted));
    assert_eq!(unsafe { observer.observe(&env, &outgoing, events, 1) }, Ok(false));
    assert_eq!(unsafe { observer.observe(&env, &outgoing, events, 0) }, Ok(true));
    assert_eq!(observer.state(&outgoing), Ok(VoipMuteObservation::Unmuted));
    let end = outgoing.begin(CallOrigin::Platform, CallTransition::Disconnect).unwrap();
    outgoing.complete(end.id(), true).unwrap();
    assert_eq!(observer.state(&outgoing), Err(VoipControlError::WrongTransaction));
    assert_eq!(unsafe { observer.observe(&env, &outgoing, events, 1) },
        Err(VoipControlError::WrongTransaction));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipAdmission(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, receiver: *mut c_void,
    other: *mut c_void, error: *mut c_void, accepted: u8,
) -> i32 {
    use raw::android::{VoipControlError, VoipFailureDisposition};
    use telecom_state::{AppCallSession, CallDirection, CallPhase};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control = NonNull::new(control).unwrap();
    let receiver = NonNull::new(receiver).unwrap();
    let other = NonNull::new(other).unwrap();
    let error = NonNull::new(error).unwrap();
    let mut session = AppCallSession::new(CallDirection::Incoming).unwrap();
    let mut different = AppCallSession::new(CallDirection::Incoming).unwrap();
    let ticket = unsafe { env.prepare_app_voip_admission(&vm, &mut session, receiver) }.unwrap();
    assert_eq!(session.phase(), CallPhase::AwaitingPlatform);
    assert!(matches!(
        unsafe { env.prepare_app_voip_admission(&vm, &mut session, other) },
        Err(VoipControlError::WrongTransaction)
    ));
    assert!(matches!(
        unsafe { ticket.accept(&env, &mut different, receiver, control) },
        Err(VoipControlError::WrongTransaction)
    ));
    assert!(matches!(
        unsafe { ticket.accept(&env, &mut session, other, control) },
        Err(VoipControlError::WrongObject)
    ));
    if accepted != 0 {
        let _bound = unsafe { ticket.accept(&env, &mut session, receiver, control) }.unwrap();
        assert_eq!(session.phase(), CallPhase::Ringing);
        assert!(matches!(
            unsafe { ticket.accept(&env, &mut session, receiver, control) },
            Err(VoipControlError::WrongTransaction)
        ));
    } else {
        let failure = unsafe { ticket.fail(&env, &mut session, receiver, error) }.unwrap();
        assert_eq!(failure.disposition, VoipFailureDisposition::Uncertain);
        assert_eq!(session.phase(), CallPhase::Uncertain);
        assert!(matches!(
            unsafe { ticket.accept(&env, &mut session, receiver, control) },
            Err(VoipControlError::WrongTransaction)
        ));
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipTypedFailure(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, executor: *mut c_void,
    receiver: *mut c_void, exception: *mut c_void, list: *mut c_void, code: i32, route: u8,
) -> i32 {
    use raw::android::{VoipControlError, VoipFailureCode, VoipFailureDisposition, VoipRouteCatalog};
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control = NonNull::new(control).unwrap();
    let executor = NonNull::new(executor).unwrap();
    let receiver = NonNull::new(receiver).unwrap();
    let exception = NonNull::new(exception).unwrap();
    let list = NonNull::new(list).unwrap();
    let mut session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let control = unsafe { env.retain_app_voip_control(&vm, control, &session) }.unwrap();
    session.platform_ready(true).unwrap();
    let active = session.begin(CallOrigin::App, CallTransition::Activate).unwrap();
    let report = if route == 0 {
        let request = unsafe { control.submit_activation(&env, &mut session, active, executor, receiver) }.unwrap();
        let report = unsafe { request.finish_failure(&env, &mut session, receiver, exception) }.unwrap();
        assert!(matches!(
            unsafe { request.finish_failure(&env, &mut session, receiver, exception) },
            Err(VoipControlError::WrongTransaction)
        ));
        match code {
            3 => assert_eq!(session.phase(), CallPhase::Disconnected),
            5 => assert_eq!(session.phase(), CallPhase::Dialing),
            _ => assert_eq!(session.phase(), CallPhase::Uncertain),
        }
        report
    } else {
        session.complete(active.id(), true).unwrap();
        let mut catalog = VoipRouteCatalog::new(&vm, &session);
        unsafe { catalog.refresh(&env, &session, list) }.unwrap();
        let choice = catalog.choices(&session).unwrap().next().unwrap();
        let request = unsafe { control.request_route(&env, &mut session, &catalog, choice, executor, receiver) }.unwrap();
        let report = unsafe { request.finish_failure(&env, &mut session, receiver, exception) }.unwrap();
        assert!(matches!(
            unsafe { request.finish_failure(&env, &mut session, receiver, exception) },
            Err(VoipControlError::WrongTransaction)
        ));
        if code == 3 {
            assert_eq!(session.phase(), CallPhase::Disconnected);
        } else {
            assert_eq!(session.phase(), CallPhase::Active);
            assert_eq!(session.check_route_request().is_ok(), code == 5);
        }
        report
    };
    assert_eq!(report.code, VoipFailureCode::from(code));
    let expected = match code {
        3 => VoipFailureDisposition::NoLongerTracked,
        5 => VoipFailureDisposition::Refused,
        _ => VoipFailureDisposition::Uncertain,
    };
    assert_eq!(report.disposition, expected);
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipAudioAnswer(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, executor: *mut c_void,
    receiver: *mut c_void, other: *mut c_void,
) -> i32 {
    use raw::android::VoipControlError;
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control_ref = NonNull::new(control).unwrap();
    let executor = NonNull::new(executor).unwrap();
    let receiver = NonNull::new(receiver).unwrap();
    let other = NonNull::new(other).unwrap();
    let mut session = AppCallSession::new(CallDirection::Incoming).unwrap();
    let control = unsafe { env.retain_app_voip_control(&vm, control_ref, &session) }.unwrap();
    session.platform_ready(true).unwrap();
    let platform = session.begin(CallOrigin::Platform, CallTransition::Answer).unwrap();
    assert!(matches!(
        unsafe { control.submit_audio_answer(&env, &mut session, platform, executor, receiver) },
        Err(VoipControlError::WrongTransaction)
    ));
    session.complete(platform.id(), false).unwrap();
    let answer = session.begin(CallOrigin::App, CallTransition::Answer).unwrap();
    let pending = unsafe { control.submit_audio_answer(&env, &mut session, answer, executor, receiver) }.unwrap();
    assert_eq!(session.phase(), CallPhase::Ringing);
    assert!(matches!(
        unsafe { control.submit_audio_answer(&env, &mut session, answer, executor, other) },
        Err(VoipControlError::WrongTransaction)
    ));
    assert!(matches!(unsafe { pending.finish(&env, &mut session, other, true) }, Err(VoipControlError::WrongObject)));
    assert_eq!(
        unsafe { pending.finish(&env, &mut session, receiver, true) }.unwrap(),
        Completion::Applied(CallPhase::Active)
    );
    assert!(matches!(unsafe { pending.finish(&env, &mut session, receiver, true) }, Err(VoipControlError::WrongTransaction)));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipDisconnect(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, executor: *mut c_void,
    receiver: *mut c_void, other: *mut c_void,
) -> i32 {
    use raw::android::VoipControlError;
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control_ref = NonNull::new(control).unwrap();
    let executor = NonNull::new(executor).unwrap();
    let receiver = NonNull::new(receiver).unwrap();
    let other = NonNull::new(other).unwrap();
    let mut session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let control = unsafe { env.retain_app_voip_control(&vm, control_ref, &session) }.unwrap();
    session.platform_ready(true).unwrap();
    let active = session.begin(CallOrigin::App, CallTransition::Activate).unwrap();
    session.complete(active.id(), true).unwrap();
    let end = session.begin(CallOrigin::App, CallTransition::Disconnect).unwrap();
    assert!(matches!(
        unsafe { control.submit_activation(&env, &mut session, end, executor, receiver) },
        Err(VoipControlError::UnsupportedTransition)
    ));
    let pending = unsafe { control.submit_disconnect(&env, &mut session, end, executor, receiver) }.unwrap();
    assert_eq!(session.phase(), CallPhase::Active);
    assert!(matches!(
        unsafe { control.submit_disconnect(&env, &mut session, end, executor, other) },
        Err(VoipControlError::WrongTransaction)
    ));
    assert!(matches!(unsafe { pending.finish(&env, &mut session, other, true) }, Err(VoipControlError::WrongObject)));
    assert_eq!(
        unsafe { pending.finish(&env, &mut session, receiver, true) }.unwrap(),
        Completion::Applied(CallPhase::Disconnected)
    );
    assert!(matches!(unsafe { pending.finish(&env, &mut session, receiver, true) }, Err(VoipControlError::WrongTransaction)));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipRouteRequest(
    ptr: *mut c_void, _: *mut c_void, control: *mut c_void, executor: *mut c_void,
    initial: *mut c_void, replacement: *mut c_void, first: *mut c_void, second: *mut c_void, third: *mut c_void,
) -> i32 {
    use raw::android::{VoipControlError, VoipRouteCatalog, VoipRouteError, VoipRouteOutcomeStatus};
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, TransactionError};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let control = NonNull::new(control).unwrap();
    let executor = NonNull::new(executor).unwrap();
    let initial = NonNull::new(initial).unwrap();
    let replacement = NonNull::new(replacement).unwrap();
    let first = NonNull::new(first).unwrap();
    let second = NonNull::new(second).unwrap();
    let third = NonNull::new(third).unwrap();
    let mut session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let control = unsafe { env.retain_app_voip_control(&vm, control, &session) }.unwrap();
    session.platform_ready(true).unwrap();
    let t = session.begin(CallOrigin::App, CallTransition::Activate).unwrap();
    session.complete(t.id(), true).unwrap();
    let mut catalog = VoipRouteCatalog::new(&vm, &session);
    unsafe { catalog.refresh(&env, &session, initial) }.unwrap();
    let stale = catalog.choices(&session).unwrap().next().unwrap();
    unsafe { catalog.refresh(&env, &session, replacement) }.unwrap();
    let choices: Vec<_> = catalog.choices(&session).unwrap().collect();
    assert!(matches!(
        unsafe { control.request_route(&env, &mut session, &catalog, stale, executor, first) },
        Err(VoipControlError::Route(VoipRouteError::StaleChoice))
    ));
    assert!(matches!(
        unsafe { control.request_route(&env, &mut session, &catalog, choices[2], executor, first) },
        Err(VoipControlError::UnsupportedRoute)
    ));
    let pending = unsafe { control.request_route(&env, &mut session, &catalog, choices[0], executor, first) }.unwrap();
    assert!(matches!(
        unsafe { control.request_route(&env, &mut session, &catalog, choices[0], executor, second) },
        Err(VoipControlError::State(TransactionError::Busy))
    ));
    assert!(matches!(unsafe { pending.finish(&env, &mut session, second, true) }, Err(VoipControlError::WrongObject)));
    assert_eq!(unsafe { pending.finish(&env, &mut session, first, true) }.unwrap(), VoipRouteOutcomeStatus::AcceptedByPlatform);
    assert!(matches!(unsafe { pending.finish(&env, &mut session, first, true) }, Err(VoipControlError::WrongTransaction)));
    assert_eq!(session.phase(), CallPhase::Active);
    let wait = unsafe { control.request_route(&env, &mut session, &catalog, choices[0], executor, second) }.unwrap();
    assert_eq!(wait.expire(&mut session).unwrap(), VoipRouteOutcomeStatus::Uncertain);
    assert_eq!(session.phase(), CallPhase::Active);
    assert!(matches!(
        unsafe { control.request_route(&env, &mut session, &catalog, choices[0], executor, third) },
        Err(VoipControlError::State(TransactionError::NotReady))
    ));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipRouteCatalog(
    ptr: *mut c_void, _: *mut c_void, initial: *mut c_void, replacement: *mut c_void,
    invalid: *mut c_void, empty: *mut c_void, second: *mut c_void,
    report: *mut c_void, unknown: *mut c_void, duplicate: *mut c_void, mismatched: *mut c_void,
) -> i32 {
    use raw::android::{VoipEndpointKind, VoipRouteCatalog, VoipRouteError};
    use telecom_state::{AppCallSession, CallDirection};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let mut session = AppCallSession::new(CallDirection::Outgoing).unwrap();
    let foreign = AppCallSession::new(CallDirection::Incoming).unwrap();
    let mut catalog = VoipRouteCatalog::new(&vm, &session);
    session.platform_ready(true).unwrap();
    let initial = NonNull::new(initial).unwrap();
    let replacement = NonNull::new(replacement).unwrap();
    let invalid = NonNull::new(invalid).unwrap();
    let empty = NonNull::new(empty).unwrap();
    let second = NonNull::new(second).unwrap();
    unsafe { catalog.refresh(&env, &session, initial) }.unwrap();
    let options: Vec<_> = catalog.choices(&session).unwrap().collect();
    assert_eq!(options.len(), 2);
    assert_eq!(options[0].kind(), VoipEndpointKind::Speaker);
    assert_eq!(options[0].kind(), options[1].kind());
    assert_ne!(options[0], options[1]);
    assert!(matches!(catalog.endpoint(&env, &foreign, options[0]), Err(VoipRouteError::WrongSession)));
    let report = NonNull::new(report).unwrap();
    let unknown = NonNull::new(unknown).unwrap();
    let duplicate = NonNull::new(duplicate).unwrap();
    let mismatched = NonNull::new(mismatched).unwrap();
    assert!(!unsafe { env.is_same_object(report, second) }.unwrap());
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &session, report) }, Ok(Some(options[1])));
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &session, unknown) }, Ok(None));
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &session, mismatched) }, Err(VoipRouteError::InvalidEndpointIdentity));
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &foreign, report) }, Err(VoipRouteError::WrongSession));
    unsafe { catalog.refresh(&env, &session, duplicate) }.unwrap();
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &session, report) }, Err(VoipRouteError::AmbiguousEndpointIdentity));
    unsafe { catalog.refresh(&env, &session, replacement) }.unwrap();
    assert!(matches!(catalog.endpoint(&env, &session, options[0]), Err(VoipRouteError::StaleChoice)));
    let choice = catalog.choices(&session).unwrap().next().unwrap();
    {
        let retained = catalog.endpoint(&env, &session, choice).unwrap();
        assert!(unsafe { env.is_same_object(retained.as_raw(), second) }.unwrap());
    }
    // New list partially converts, then fails. It never resurrects the
    // previously observed options or publishes partially retained entries.
    assert!(unsafe { catalog.refresh(&env, &session, invalid) }.is_err());
    assert_eq!(catalog.choices(&session).unwrap().count(), 0);
    assert!(matches!(catalog.endpoint(&env, &session, choice), Err(VoipRouteError::StaleChoice)));
    unsafe { catalog.refresh(&env, &session, initial) }.unwrap();
    let choice = catalog.choices(&session).unwrap().next().unwrap();
    unsafe { catalog.refresh(&env, &session, empty) }.unwrap();
    assert_eq!(catalog.choices(&session).unwrap().count(), 0);
    assert!(matches!(catalog.endpoint(&env, &session, choice), Err(VoipRouteError::StaleChoice)));
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &session, report) }, Ok(None));
    session.platform_closed();
    assert_eq!(unsafe { catalog.resolve_reported_endpoint(&env, &session, report) }, Err(VoipRouteError::InactiveSession));
    assert!(matches!(catalog.endpoint(&env, &session, choice), Err(VoipRouteError::InactiveSession)));
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipEndpointList(
    ptr: *mut c_void, _: *mut c_void, list: *mut c_void, mode: i32,
) -> i32 {
    use raw::android::{VoipAccountError, VoipEndpointKind};
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(list) = NonNull::new(list) else { return -2 };
    let result = unsafe { env.voip_endpoint_list(list) };
    let matches = match (mode, result) {
        (0, Ok(options)) => {
            options.len() == 3
                && matches!(options.get(0), Ok(Some(choice)) if choice.kind() == VoipEndpointKind::Speaker)
                && matches!(options.get(1), Ok(Some(choice)) if choice.kind() == VoipEndpointKind::Speaker)
                && matches!(options.get(2), Ok(Some(choice)) if choice.kind() == VoipEndpointKind::Unknown(99))
                && matches!(options.get(3), Ok(None))
        }
        (1, Ok(options)) => options.is_empty() && matches!(options.get(0), Ok(None)),
        (2, Ok(options)) => matches!(options.get(0), Err(VoipAccountError::InvalidPlatformResult)),
        (3, Err(VoipAccountError::InvalidPlatformResult)) => true,
        (4, Err(VoipAccountError::TooManyEndpoints)) => true,
        (5, Ok(options)) => {
            return if matches!(options.get(0), Err(VoipAccountError::Jni(Error::PendingException)))
                && matches!(env.exception_pending(), Ok(true))
            { 0 } else { -4 };
        }
        _ => false,
    };
    if matches && matches!(env.exception_pending(), Ok(false)) { 0 } else { -3 }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_voipAck(ptr: *mut c_void, _: *mut c_void, consumer: *mut c_void, mode: i32) -> i32 {
    use raw::android::VoipHandshakeError;
    use telecom_state::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion};
    let run = || -> Result<(), Box<dyn std::error::Error>> {
        let env = unsafe { Env::from_raw(ptr) }?;
        let vm = env.java_vm()?;
        let mut session = AppCallSession::new(CallDirection::Incoming)?;
        session.platform_ready(true)?;
        let pending = session.begin(CallOrigin::Platform, CallTransition::Answer)?;
        let consumer = NonNull::new(consumer).ok_or("missing fixture Consumer")?;
        let mut ack = unsafe { env.retain_voip_handshake(&vm, consumer, &session, pending) }?;
        let result = ack.acknowledge(&env, &mut session, mode != 1);
        if mode == 2 {
            let uncertain = matches!(result, Err(VoipHandshakeError::Jni(Error::PendingException)))
                && session.phase() == CallPhase::Uncertain
                && matches!(ack.acknowledge(&env, &mut session, true), Err(VoipHandshakeError::AlreadyAttempted))
                && env.exception_pending()?;
            // This is a verification-only native boundary: consume exception
            // so Java can assert the exact uncertain outcome and call count.
            env.discard_pending_exception()?;
            if !uncertain { return Err("uncertain callback was retried or misclassified".into()); }
        } else {
            let expected = if mode == 0 { Completion::Applied(CallPhase::Active) } else { Completion::Rejected(CallPhase::Ringing) };
            if result? != expected || !matches!(ack.acknowledge(&env, &mut session, true), Err(VoipHandshakeError::AlreadyAttempted)) {
                return Err("acknowledgement result or duplicate".into());
            }
        }
        Ok(())
    };
    i32::from(run().is_err())
}

#[no_mangle]
extern "system" fn Java_JniSmoke_privateServiceContract(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, connection: *mut c_void, mode: i32,
) -> i32 {
    use raw::android::PrivateServiceSessionError;
    use service_binding::PrivateServiceBindingState;
    let run = || -> Result<(), String> {
        let env = unsafe { Env::from_raw(ptr) }.map_err(|error| error.to_string())?;
        let main = env.android_main_thread().map_err(|error| error.to_string())?
            .ok_or("not fixture main thread")?;
        let vm = env.java_vm().map_err(|error| error.to_string())?;
        let context = NonNull::new(context).ok_or("fixture Context is null")?;
        let connection = NonNull::new(connection).ok_or("fixture connection is null")?;
        let session = unsafe {
            main.prepare_private_service_session(&vm, context, "dev.lutinrs.fixture.PrivateWorker", connection)
        }.map_err(|error| error.to_string())?;
        match (mode, session.submit(&main), session.state()) {
            (0, Ok(true), PrivateServiceBindingState::Waiting)
            | (1, Ok(false), PrivateServiceBindingState::RejectedNeedsUnbind) => {}
            (2, Err(PrivateServiceSessionError::Jni(Error::PendingException)), PrivateServiceBindingState::UnknownNeedsUnbind) => {
                if !env.exception_pending().map_err(|error| error.to_string())?
                    || !matches!(session.unbind(&main), Err(PrivateServiceSessionError::Jni(Error::PendingException)))
                    || session.state() != PrivateServiceBindingState::UnknownNeedsUnbind
                {
                    return Err("pending Java exception did not prevent unbind".into());
                }
                if !env.discard_pending_exception().map_err(|error| error.to_string())? {
                    return Err("fixture exception was no longer pending".into());
                }
            }
            _ => return Err("unexpected private service submission outcome".into()),
        }
        session.unbind(&main).map_err(|error| error.to_string())?;
        if session.state() != PrivateServiceBindingState::Closed
            || !matches!(session.unbind(&main), Err(PrivateServiceSessionError::UnbindNotPending))
        {
            return Err("private service unbind was not one-shot".into());
        }
        Ok(())
    };
    match run() {
        Ok(()) => 0,
        Err(error) => { eprintln!("private service CheckJNI: {error}"); 1 }
    }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_normalizePlatformRefs(ptr: *mut c_void, _: *mut c_void) -> i32 {
    let result = || -> Result<bool, Error> {
        let env = unsafe { Env::from_raw(ptr)? };
        let class = env.find_class(c"java/lang/Object")?;
        let global = class.to_global()?;
        let original = NonNull::new(global.as_raw()).ok_or(Error::NullResult("global fixture"))?;
        let copied = unsafe { env.own_platform_object_ref(global.as_raw(), "borrowed global fixture")? };
        let cloned = NonNull::new(copied.as_raw()).ok_or(Error::NullResult("local copy fixture"))?;
        if !unsafe { env.is_same_object(original, cloned)? } { return Ok(false); }
        drop(copied);
        // The original global must still work after the owned local is dropped.
        let again = unsafe { env.own_platform_object_ref(global.as_raw(), "second borrowed global fixture")? };
        drop(again);
        let local = unsafe { class.alloc_instance()? }.into_raw();
        let owned = unsafe { env.own_platform_object_ref(local, "transferred local fixture")? };
        Ok(!owned.as_raw().is_null())
    };
    if matches!(result(), Ok(true)) { 0 } else { 1 }
}

#[no_mangle]
extern "system" fn Java_JniSmoke_persistedDocumentRead(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use raw::android::PersistableDocumentSelection as S;
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    let selection = unsafe {
        env.borrow_activity_result(31, if scenario == 3 { 0 } else { -1 }, NonNull::new(intent))
            .unwrap()
            .persistable_document_read(if scenario == 4 { 32 } else { 31 })
    }.unwrap();
    let selected = "content://fixture/doc/1";
    let other = "content://fixture/doc/other";
    let write_only = "content://fixture/doc/write-only";
    match (scenario, selection) {
        (1 | 2 | 5, S::NoPersistableReadGrant)
        | (3, S::Canceled)
        | (4, S::Unrelated)
        | (7, S::MissingOrUnsupportedUri) => {}
        (6, S::Offered(offer)) => {
            let result = unsafe { env.take_persistable_document_read(context, offer) };
            assert!(matches!(result, Err(Error::PendingException)));
            assert!(env.discard_pending_exception().unwrap());
        }
        (0, S::Offered(offer)) => {
            assert!(unsafe { env.find_persisted_document_read(context, selected) }.unwrap().is_none());
            assert!(unsafe { env.find_persisted_document_read(context, write_only) }.unwrap().is_none());
            assert!(matches!(
                unsafe { env.find_persisted_document_read(context, "file:///bad") },
                Err(Error::InvalidDocumentRequest)
            ));
            let token = unsafe { env.take_persistable_document_read(context, offer) }.unwrap();
            assert_eq!(token.as_uri(), selected);
            assert_eq!(token.selection().as_uri(), selected);
            drop(token); // Not a release.
            let recovered = unsafe { env.find_persisted_document_read(context, selected) }.unwrap().unwrap();
            assert_eq!(recovered.as_uri(), selected);
            unsafe { env.release_persisted_document_read(context, &recovered) }.unwrap();
            assert!(unsafe { env.find_persisted_document_read(context, selected) }.unwrap().is_none());
            assert!(unsafe { env.find_persisted_document_read(context, other) }.unwrap().is_some());
        }
        _ => return 1,
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_selectedDocumentSize(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use raw::android::{DocumentSelection, SelectedDocumentSize as S};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    let result = unsafe { env.borrow_activity_result(31, -1, NonNull::new(intent)) }.unwrap();
    let DocumentSelection::SelectedContentUri(selected) = result.document_selection(31).unwrap() else { return 1 };
    let size = unsafe { env.selected_document_size(context, &selected) };
    match scenario {
        0 => assert_eq!(size, Ok(S::Known(0))),
        1 | 7 => assert_eq!(size, Ok(S::Unknown)),
        2 => assert_eq!(size, Ok(S::Known(5_000_000_004))),
        3 | 8 => assert_eq!(size, Ok(S::Unavailable)),
        4 | 9 => assert_eq!(size, Err(Error::PendingException)), // Preserve class/message to Java.
        5 | 6 | 10 => assert_eq!(size, Err(Error::InvalidDocumentDescriptor)),
        _ => return 2,
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_cameraPair(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, scenario: i32,
) -> i32 {
    use raw::android::{CameraPairAdvertisement as A, CameraPairQueryError as Q};
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    let check = |first, second| unsafe { env.camera_pair_advertisement(context, first, second) };
    match scenario {
        0 => {
            assert_eq!(check("front", "aux"), Ok(A::AdvertisedTogether));
            assert_eq!(check("aux", "rear"), Ok(A::AdvertisedTogether));
            assert_eq!(check("front", "rear"), Ok(A::NotAdvertisedTogether));
            assert_eq!(check("rear", "absent"), Ok(A::NotAdvertisedTogether));
            assert_eq!(check("rear", "rear"), Err(Q::InvalidPair));
            assert_eq!(check("rear", ""), Err(Q::InvalidPair));
            assert_eq!(check("rear", "control\n"), Err(Q::InvalidPair));
            assert_eq!(check("rear", &"x".repeat(257)), Err(Q::InvalidPair));
        }
        1 => assert_eq!(check("front", "rear"), Ok(A::UnsupportedApi)),
        2 => assert_eq!(check("front", "rear"), Ok(A::ServiceUnavailable)),
        3 => assert_eq!(check("front", "rear"), Err(Q::TooManyGroups)),
        _ => return 1,
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_cameraConcurrentStreams(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, scenario: i32,
) -> i32 {
    use raw::android::{
        ConcurrentOutputRequest as Output, ConcurrentStreamCatalogQuery as Q,
        ConcurrentStreamQueryError as E, ConcurrentStreamSize as Size,
    };
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let context = NonNull::new(context).unwrap();
    let result = unsafe { env.mandatory_concurrent_camera_streams(context, "front") };
    match scenario {
        0 => assert_eq!(result, Ok(Q::NotListed)),
        1 => {
            let Ok(Q::Listed(catalog)) = result else { return 1 };
            assert_eq!(catalog.rows().len(), 2);
            let small = Size { width: 640, height: 480 };
            let large = Size { width: 1920, height: 1080 };
            assert_eq!(catalog.rows()[0].slots()[0].listed_sizes(), &[small, large]);
            assert_eq!(catalog.rows()[0].slots()[1].format(), 35);
            assert!(catalog.rows()[1].slots()[0].is_input());
            assert_eq!(catalog.find_listed_output_row(&[
                Output { format: 35, size: small },
                Output { format: 35, size: large },
            ]), Some(0));
            assert_eq!(catalog.find_listed_output_row(&[Output { format: 34, size: large }]), None);
        }
        2 | 4 | 8 => assert_eq!(result, Err(E::CatalogLimitExceeded)),
        3 | 7 => assert_eq!(result, Err(E::InvalidCatalog)),
        5 => {
            let Ok(Q::Listed(catalog)) = result else { return 2 };
            assert!(catalog.rows().is_empty());
        }
        6 => assert_eq!(result, Err(E::Bridge(Error::NullResult("concurrent stream row")))),
        9 => assert_eq!(result, Ok(Q::UnsupportedApi)),
        10 => assert_eq!(result, Ok(Q::ServiceUnavailable)),
        11 => {
            assert!(matches!(unsafe { env.mandatory_concurrent_camera_streams(context, "missing") },
                Err(E::Bridge(Error::PendingException))));
            assert!(env.discard_pending_exception().unwrap());
        }
        _ => return 3,
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_incomingDialFixture(
    ptr: *mut c_void, _: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use raw::android::IncomingDialIntent as D;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(intent) = NonNull::new(intent) else { return 2 };
    let Ok(view) = (unsafe { env.borrow_intent(intent) }) else { return 3 };
    let Ok(result) = view.incoming_plain_dial() else { return 4 };
    match (scenario, result) {
        (0, D::Number(number)) if number.as_str() == "+12025550123" => {
            if format!("{number:?}").contains("5550123") { return 5; }
        }
        (1, D::Number(number)) if number.as_str() == "2025550123" => {}
        (2, D::WithoutNumber) | (3, D::Unrelated) | (4..=11, D::UnsupportedNumber) => {}
        _ => return 6,
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_appAudioFocusFixture(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, scenario: i32,
) -> i32 {
    use raw::android::{
        AppFocusContent, AppFocusError as E, AppFocusGain, AppFocusOptions,
        AppFocusState as S, AppFocusUsage, FocusChange, FocusDecision,
    };
    let env = unsafe { Env::from_raw(ptr) }.unwrap();
    let vm = env.java_vm().unwrap();
    let main = env.android_main_thread().unwrap().unwrap();
    let context = NonNull::new(context).unwrap();
    let factory = env.find_class(c"JniSmoke$FocusFixture").unwrap();
    let listener = unsafe { factory.alloc_instance() }.unwrap();
    let other = unsafe { factory.alloc_instance() }.unwrap();
    let receiver = NonNull::new(listener.as_raw()).unwrap();
    let wrong = NonNull::new(other.as_raw()).unwrap();
    let options = AppFocusOptions {
        gain: AppFocusGain::Gain, usage: AppFocusUsage::Media, content: AppFocusContent::Speech,
        accept_delayed_gain: true, pause_when_ducked: true,
    };
    let request = unsafe { main.prepare_app_audio_focus(&vm, context, &listener, options) }.unwrap();
    if scenario == 3 {
        assert!(request.is_none());
        return 0;
    }
    let mut request = request.unwrap();
    let token = request.callback_token();
    assert_eq!(request.state(), S::Prepared);
    assert_eq!(unsafe { request.observe(&main, token, receiver, 1) }, Err(E::WrongOrInactiveCallback));
    match scenario {
        0 => {
            let mut foreign = unsafe { main.prepare_app_audio_focus(&vm, context, &other, options) }.unwrap().unwrap();
            assert_eq!(request.request(&main).unwrap(), FocusDecision::Granted);
            assert_eq!(request.request(&main), Err(E::RequestAlreadyAttempted));
            assert_eq!(unsafe { request.observe(&main, foreign.callback_token(), receiver, -2) }, Err(E::WrongOrInactiveCallback));
            assert_eq!(unsafe { request.observe(&main, token, wrong, -2) }, Err(E::WrongOrInactiveCallback));
            assert_eq!(unsafe { request.observe(&main, token, receiver, -2) }, Ok(FocusChange::LossTransient));
            assert_eq!(request.state(), S::Suspended);
            unsafe { request.observe(&main, token, receiver, 1) }.unwrap();
            assert_eq!(request.state(), S::Granted);
            unsafe { request.observe(&main, token, receiver, -3) }.unwrap();
            assert_eq!(request.state(), S::Duck);
            assert_eq!(unsafe { request.observe(&main, token, receiver, 54) }, Ok(FocusChange::Unknown(54)));
            assert_eq!(request.state(), S::Suspended);
            unsafe { request.observe(&main, token, receiver, -1) }.unwrap();
            assert_eq!(request.state(), S::CleanupRequired);
            assert_eq!(unsafe { request.observe(&main, token, receiver, 1) }, Err(E::WrongOrInactiveCallback));
            foreign.abandon(&main).unwrap(); // Prepared -> closed without a platform call.
        }
        1 => {
            assert_eq!(request.request(&main).unwrap(), FocusDecision::Denied);
            assert_eq!(request.state(), S::CleanupRequired);
        }
        2 => {
            assert_eq!(request.request(&main).unwrap(), FocusDecision::Delayed);
            assert_eq!(request.state(), S::Delayed);
            assert_eq!(unsafe { request.observe(&main, token, receiver, 1) }, Ok(FocusChange::Gain));
            assert_eq!(request.abandon(&main), Err(E::AbandonRejected(0)));
            assert_eq!(request.state(), S::CleanupRequired);
            assert_eq!(unsafe { request.observe(&main, token, receiver, 1) }, Err(E::WrongOrInactiveCallback));
        }
        4 => {
            assert_eq!(request.request(&main), Err(E::Bridge(Error::PendingException)));
            assert!(env.discard_pending_exception().unwrap());
            assert_eq!(request.state(), S::CleanupRequired);
        }
        _ => return 1,
    }
    request.abandon(&main).unwrap();
    assert_eq!(request.state(), S::Closed);
    request.abandon(&main).unwrap();
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_longArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 841 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 842 };
    let mut region = [-77; 2];
    if unsafe { env.long_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("long[]"))
        || unsafe { env.long_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("long[]"))
        || unsafe { env.long_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [-77; 2]
    {
        return 843;
    }
    if unsafe { env.long_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0x2_0000_0001, -0x3_0000_0002]
    {
        return 844;
    }
    let new_pair = [i64::MIN + 7, 0x1_0000_0003];
    if unsafe { env.long_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.long_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.long_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.long_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.long_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.long_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 845;
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_intArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 881 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 882 };
    let mut region = [-77; 2];
    if unsafe { env.int_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("int[]"))
        || unsafe { env.int_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("int[]"))
        || unsafe { env.int_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [-77; 2]
    {
        return 883;
    }
    if unsafe { env.int_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0x6000_0001, -0x5000_0002]
    {
        return 884;
    }
    let new_pair = [i32::MIN + 9, 0x7000_0007];
    if unsafe { env.int_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.int_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.int_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.int_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.int_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.int_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 885;
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_shortArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 891 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 892 };
    let mut region = [-77; 2];
    if unsafe { env.short_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("short[]"))
        || unsafe { env.short_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("short[]"))
        || unsafe { env.short_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [-77; 2]
    {
        return 893;
    }
    if unsafe { env.short_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0x6001, -0x5002]
    {
        return 894;
    }
    let new_pair = [i16::MIN + 9, 0x7007];
    if unsafe { env.short_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.short_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.short_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.short_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.short_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.short_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 895;
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_charArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 911 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 912 };
    let mut region = [0xbbbb; 2];
    if unsafe { env.char_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("char[]"))
        || unsafe { env.char_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("char[]"))
        || unsafe { env.char_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [0xbbbb; 2]
    {
        return 913;
    }
    if unsafe { env.char_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0xd83d, 0xde80]
    {
        return 914;
    }
    let new_pair = [0xd800, 0];
    if unsafe { env.char_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.char_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.char_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.char_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.char_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.char_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 915;
    }
    0
}




#[no_mangle]
extern "system" fn Java_JniSmoke_floatBitsRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 901 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 902 };
    let mut read = [-77.0_f32; 2];
    if unsafe { env.float_array_region_into(wrong, 0, &mut read) } != Err(Error::UnexpectedJavaType("float[]"))
        || unsafe { env.float_array_region_from(wrong, 0, &[9.0]) } != Err(Error::UnexpectedJavaType("float[]"))
        || unsafe { env.float_array_region_into(values, 3, &mut read) } != Err(Error::ArrayTooLarge)
        || read != [-77.0; 2]
    {
        return 903;
    }
    if unsafe { env.float_array_region_into(values, 1, &mut read) }.is_err()
        || read.map(f32::to_bits) != [0x8000_0000, 0x7fc0_1234]
    {
        return 904;
    }
    let input = [f32::from_bits(1), f32::from_bits(0x7fc0_5678)];
    if unsafe { env.float_array_region_from(values, 3, &input) } != Err(Error::ArrayTooLarge)
        || unsafe { env.float_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.float_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.float_array_region_from(values, 1, &input) }.is_err()
    {
        return 905;
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_doubleBitsRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 901 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 902 };
    let mut read = [-77.0_f64; 2];
    if unsafe { env.double_array_region_into(wrong, 0, &mut read) } != Err(Error::UnexpectedJavaType("double[]"))
        || unsafe { env.double_array_region_from(wrong, 0, &[9.0]) } != Err(Error::UnexpectedJavaType("double[]"))
        || unsafe { env.double_array_region_into(values, 3, &mut read) } != Err(Error::ArrayTooLarge)
        || read != [-77.0; 2]
    {
        return 903;
    }
    if unsafe { env.double_array_region_into(values, 1, &mut read) }.is_err()
        || read.map(f64::to_bits) != [0x8000_0000_0000_0000, 0x7ff8_0000_0000_1234]
    {
        return 904;
    }
    let input = [f64::from_bits(1), f64::from_bits(0x7ff8_0000_0000_5678)];
    if unsafe { env.double_array_region_from(values, 3, &input) } != Err(Error::ArrayTooLarge)
        || unsafe { env.double_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.double_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.double_array_region_from(values, 1, &input) }.is_err()
    {
        return 905;
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_booleanArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 921 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 922 };
    let mut read = [0x55_u8; 2];
    if unsafe { env.boolean_array_region_into(wrong, 0, &mut read) } != Err(Error::UnexpectedJavaType("boolean[]"))
        || unsafe { env.boolean_array_region_from(wrong, 0, &[1]) } != Err(Error::UnexpectedJavaType("boolean[]"))
        || unsafe { env.boolean_array_region_into(values, 3, &mut read) } != Err(Error::ArrayTooLarge)
        || read != [0x55; 2]
    {
        return 923;
    }
    if unsafe { env.boolean_array_region_into(values, 1, &mut read) }.is_err() || read != [0, 1] {
        return 924;
    }
    if unsafe { env.boolean_array_region_from(values, 1, &[1, 2]) } != Err(Error::InvalidBooleanArrayValue)
        || unsafe { env.boolean_array_region_into(values, 1, &mut read) }.is_err() || read != [0, 1]
    {
        return 925;
    }
    if unsafe { env.boolean_array_region_from(values, 3, &[1, 1]) } != Err(Error::ArrayTooLarge)
        || unsafe { env.boolean_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.boolean_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.boolean_array_region_from(values, 1, &[1, 0]) }.is_err()
    {
        return 926;
    }
    0
}

#[no_mangle]
extern "system" fn Java_JniSmoke_localIntArray(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 931 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 932 };
    if !matches!(unsafe { env.local_int_array(wrong) }, Err(Error::UnexpectedJavaType("int[]"))) {
        return 933;
    }
    let Ok(mut array) = (unsafe { env.local_int_array(values) }) else { return 934 };
    if array.len() != 4 || array.is_empty() { return 935; }
    let mut first = [-77; 2];
    if array.read_region(usize::MAX, &mut first) != Err(Error::ArrayTooLarge)
        || array.write_region(3, &[0, 0]) != Err(Error::ArrayTooLarge)
        || first != [-77; 2]
        || array.read_region(1, &mut first).is_err()
        || first != [-8, 17]
    {
        return 936;
    }
    if array.write_region(1, &[i32::MIN + 5]).is_err()
        || array.write_region(2, &[0x7000_0009]).is_err()
        || array.read_region(1, &mut first).is_err()
        || array.read_region(4, &mut []).is_err()
        || array.write_region(4, &[]).is_err()
        || first != [i32::MIN + 5, 0x7000_0009]
    {
        return 937;
    }
    0
}
