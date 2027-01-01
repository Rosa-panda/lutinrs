//! Public Android JNI handoff from this app's Java SharedMemory object.
use super::super::{Env, Error, RawEnv};
use crate::native::{JavaSharedMemory, SharedMemoryError};
use core::{ffi::c_void, ptr::NonNull};
use std::{
    os::fd::{FromRawFd, OwnedFd},
    sync::OnceLock,
};

type Duplicate = unsafe extern "C" fn(*mut RawEnv, *mut c_void) -> i32;
fn api() -> Option<Duplicate> {
    static API: OnceLock<Option<Duplicate>> = OnceLock::new();
    *API.get_or_init(|| {
        crate::native::lookup_native_symbol(c"libandroid.so", c"ASharedMemory_dupFromJava")
            .map(|symbol| {
                // SAFETY: fixed public API27 NDK declaration.
                unsafe { core::mem::transmute::<*mut c_void, Duplicate>(symbol.as_ptr()) }
            })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum JavaSharedMemoryError {
    DeviceUnsupported { requires: &'static str },
    Jni(Error),
    Memory(SharedMemoryError),
}
impl From<Error> for JavaSharedMemoryError {
    fn from(error: Error) -> Self {
        Self::Jni(error)
    }
}
impl From<SharedMemoryError> for JavaSharedMemoryError {
    fn from(error: SharedMemoryError) -> Self {
        Self::Memory(error)
    }
}
impl core::fmt::Display for JavaSharedMemoryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::Memory(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for JavaSharedMemoryError {}

impl Env<'_> {
    /// Duplicate this app's Java SharedMemory as an independent Rust owner.
    /// Does not close, remap or change protection of the Java object.
    ///
    /// # Safety
    /// `java` is a live app-supplied strong JNI reference in this frame.
    /// The caller must synchronize Java close against this call and prevent
    /// concurrent process creation that could inherit descriptors while
    /// the NDK's temporary dup is being replaced with a CLOEXEC descriptor.
    pub unsafe fn duplicate_app_shared_memory(
        &self,
        java: NonNull<c_void>,
        max_bytes: usize,
    ) -> Result<JavaSharedMemory, JavaSharedMemoryError> {
        if max_bytes == 0 {
            return Err(SharedMemoryError::InvalidSize.into());
        }
        let duplicate = api().ok_or(JavaSharedMemoryError::DeviceUnsupported { requires: "ASharedMemory_dupFromJava (Android 10, API 29)" })?;
        self.ready_table()?;
        let class = self.find_class(c"android/os/SharedMemory")?;
        // SAFETY: caller supplies a live local/global JNI reference.
        if !unsafe { class.is_instance(java)? } {
            return Err(Error::UnexpectedJavaType("SharedMemory").into());
        }
        let raw = unsafe { duplicate(self.ptr.as_ptr(), java.as_ptr()) };
        if raw < 0 {
            let errno = std::io::Error::last_os_error().raw_os_error();
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            return Err(SharedMemoryError::Native {
                operation: "ASharedMemory_dupFromJava",
                errno,
            }
            .into());
        }
        // SAFETY: a successful NDK call transfers ownership of a new FD.
        let temporary = unsafe { OwnedFd::from_raw_fd(raw) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        Ok(JavaSharedMemory::from_native_duplicate(
            temporary, max_bytes,
        )?)
    }
}
