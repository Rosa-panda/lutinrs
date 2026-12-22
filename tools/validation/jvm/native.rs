// This fixture exercises the exact in-repo Rust source via a real JVM.
#[path = "../../../src/raw.rs"]
#[allow(dead_code)]
mod raw;

use core::{ffi::c_void, ptr::NonNull};
use raw::{Env, Error, NativeMethod};

#[no_mangle]
extern "system" fn Java_JniSmoke_bind(ptr: *mut c_void, _: *mut c_void) -> i32 {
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
        let class = env.find_class(c"JniSmoke")?;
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
