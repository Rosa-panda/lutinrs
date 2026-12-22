//! Minimal direct JNI ABI boundary owned by LutinRS.
//!
//! This module has no jni-rs dependency. It only reads two stable JNI
//! function-table entries. Reference ownership and general calls are not
//! exposed until their lifecycle rules have independent tests.
use core::{ffi::c_void, marker::PhantomData, ptr::NonNull};

type RawEnv = *const NativeInterface;
type VersionFn = unsafe extern "system" fn(*mut RawEnv) -> i32;
type ExceptionCheckFn = unsafe extern "system" fn(*mut RawEnv) -> u8;

#[repr(C)]
struct NativeInterface {
    reserved: [*mut c_void; 4],
    get_version: Option<VersionFn>,
    // The JNI spec assigns GetVersion index 4 and ExceptionCheck index 228.
    between: [Option<unsafe extern "system" fn()>; 223],
    exception_check: Option<ExceptionCheckFn>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    NullEnv,
    NullTable,
    PendingException,
    MissingFunction(&'static str),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NullEnv => f.write_str("JNIEnv pointer is null"),
            Self::NullTable => f.write_str("JNI function table is null"),
            Self::PendingException => f.write_str("JNI call requires no pending Java exception"),
            Self::MissingFunction(name) => write!(f, "JNI table does not contain {name}"),
        }
    }
}

impl std::error::Error for Error {}

/// View of a live JNI environment on the current thread. It cannot be
/// transferred or shared across threads.
///
/// ```compile_fail
/// fn requires_send_sync<T: Send + Sync>() {}
/// requires_send_sync::<lutin_android_bridge::raw::Env<'static>>();
/// ```
pub struct Env<'thread> {
    ptr: NonNull<RawEnv>,
    _thread: PhantomData<&'thread mut RawEnv>,
}

impl<'thread> Env<'thread> {
    /// Borrow the environment supplied by Android/the JVM to this native call.
    ///
    /// # Safety
    /// Non-null `ptr` must be a valid, properly aligned `JNIEnv*` for the
    /// current attached thread, using the platform JNI ABI with support for
    /// JNI 1.2 or later. It must remain valid for the requested lifetime.
    /// Do not give this wrapper a lifetime longer than the attachment or use
    /// it after detachment. Java references have their own lifetimes.
    pub unsafe fn from_raw(ptr: *mut c_void) -> Result<Self, Error> {
        let ptr = NonNull::new(ptr.cast::<RawEnv>()).ok_or(Error::NullEnv)?;
        let env = Self {
            ptr,
            _thread: PhantomData,
        };
        env.table()?;
        Ok(env)
    }

    fn table(&self) -> Result<*const NativeInterface, Error> {
        // SAFETY: from_raw requires a live aligned JNIEnv* on this thread.
        // Read only the table pointer, not a reference to the foreign table.
        let table = unsafe { self.ptr.as_ptr().read() };
        if table.is_null() {
            Err(Error::NullTable)
        } else {
            Ok(table)
        }
    }

    /// Query the VM's JNI version, refusing to call through a pending exception.
    pub fn version(&self) -> Result<i32, Error> {
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let table = self.table()?;
        // SAFETY: this slot and its ABI are fixed by JNI; we verify offsets
        // against Android NDK headers. The returned pointer lives in the VM.
        let function = unsafe { core::ptr::addr_of!((*table).get_version).read() }
            .ok_or(Error::MissingFunction("GetVersion"))?;
        Ok(unsafe { function(self.ptr.as_ptr()) })
    }

    /// Check the pending-exception flag without creating a local reference.
    pub fn exception_pending(&self) -> Result<bool, Error> {
        let table = self.table()?;
        // SAFETY: slot 228 is JNI 1.2 ExceptionCheck, verified against the NDK.
        let function = unsafe { core::ptr::addr_of!((*table).exception_check).read() }
            .ok_or(Error::MissingFunction("ExceptionCheck"))?;
        Ok(unsafe { function(self.ptr.as_ptr()) } != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn fake_version(_: *mut RawEnv) -> i32 {
        0x0001_0006
    }
    unsafe extern "system" fn fake_exception(_: *mut RawEnv) -> u8 {
        0
    }
    unsafe extern "system" fn pending(_: *mut RawEnv) -> u8 {
        1
    }

    #[test]
    fn rust_layout_matches_the_jni_slots() {
        let size = core::mem::size_of::<*mut c_void>();
        assert_eq!(
            core::mem::offset_of!(NativeInterface, get_version),
            4 * size
        );
        assert_eq!(
            core::mem::offset_of!(NativeInterface, exception_check),
            228 * size
        );
    }

    #[test]
    fn invokes_only_the_selected_slots() {
        let table = NativeInterface {
            reserved: [core::ptr::null_mut(); 4],
            get_version: Some(fake_version),
            between: [None; 223],
            exception_check: Some(fake_exception),
        };
        let mut ptr: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) }.unwrap();
        assert_eq!(env.version().unwrap(), 0x0001_0006);
        assert!(!env.exception_pending().unwrap());
        let table = NativeInterface {
            exception_check: Some(pending),
            ..table
        };
        let mut ptr: RawEnv = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) }.unwrap();
        assert!(env.exception_pending().unwrap());
        assert_eq!(env.version(), Err(Error::PendingException));
    }

    #[test]
    fn rejects_null_handles_and_missing_entries() {
        assert!(matches!(
            unsafe { Env::from_raw(core::ptr::null_mut()) },
            Err(Error::NullEnv)
        ));
        let mut ptr: RawEnv = core::ptr::null();
        assert!(matches!(
            unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) },
            Err(Error::NullTable)
        ));
        let table = NativeInterface {
            reserved: [core::ptr::null_mut(); 4],
            get_version: None,
            between: [None; 223],
            exception_check: None,
        };
        ptr = &table;
        let env = unsafe { Env::from_raw(core::ptr::addr_of_mut!(ptr).cast()) }.unwrap();
        assert_eq!(env.version(), Err(Error::MissingFunction("ExceptionCheck")));
        assert_eq!(
            env.exception_pending(),
            Err(Error::MissingFunction("ExceptionCheck"))
        );
    }
}
