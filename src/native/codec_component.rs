//! Scoped diagnostic name for one app-owned NDK codec, not system enumeration.
use super::{Codec, MediaCodecError, NativeAudioCodec, check};
use core::{
    ffi::{CStr, c_char, c_void},
    ptr::{self, NonNull},
};
use std::sync::OnceLock;

type GetName = unsafe extern "C" fn(*mut Codec, *mut *mut c_char) -> i32;
type ReleaseName = unsafe extern "C" fn(*mut Codec, *mut c_char);
type NameApi = (GetName, ReleaseName);

fn api() -> Option<&'static NameApi> {
    static API: OnceLock<Option<NameApi>> = OnceLock::new();
    API.get_or_init(|| {
        use crate::native::image_reader::lookup_optional;
        let get = lookup_optional(c"libmediandk.so", c"AMediaCodec_getName")?;
        let release = lookup_optional(c"libmediandk.so", c"AMediaCodec_releaseName")?;
        // SAFETY: exact public API 28 signatures from the same loaded NDK library.
        Some(unsafe {
            (
                core::mem::transmute::<*mut c_void, GetName>(get.as_ptr()),
                core::mem::transmute::<*mut c_void, ReleaseName>(release.as_ptr()),
            )
        })
    })
    .as_ref()
}

/// A component name reported by the active codec, with matching NDK release.
/// Its contents alone do not certify hardware acceleration or performance.
pub struct CodecComponentName<'owner> {
    owner: &'owner NativeAudioCodec,
    name: NonNull<c_char>,
    release: ReleaseName,
}
impl CodecComponentName<'_> {
    pub fn as_c_str(&self) -> &CStr {
        // SAFETY: on successful getName, Android supplied a live NUL-terminated
        // allocation. This reference cannot outlive our paired release.
        unsafe { CStr::from_ptr(self.name.as_ptr()) }
    }
}
impl Drop for CodecComponentName<'_> {
    fn drop(&mut self) {
        // SAFETY: exact codec kept borrowed, and exactly one owned allocation.
        unsafe { (self.release)(self.owner.raw.as_ptr(), self.name.as_ptr()) }
    }
}
impl NativeAudioCodec {
    /// Read only this codec's implementation name. API 26–27 (or a missing
    /// get/release pair) returns None without calling either function.
    pub fn component_name(&self) -> Result<Option<CodecComponentName<'_>>, MediaCodecError> {
        self.ready()?;
        let Some(&(get, release)) = api() else {
            return Ok(None);
        };
        let mut name = ptr::null_mut();
        check("AMediaCodec_getName", unsafe {
            get(self.raw.as_ptr(), &mut name)
        })?;
        // AOSP can return success with null if native strdup failed.
        let name = NonNull::new(name).ok_or(MediaCodecError::Unavailable)?;
        let name = CodecComponentName {
            owner: self,
            name,
            release,
        };
        if name.as_c_str().is_empty() {
            return Err(MediaCodecError::Unavailable);
        }
        Ok(Some(name))
    }
}
