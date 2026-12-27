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
        self.allocated_name()
    }

    // getName is valid immediately after component allocation, before configure.
    fn allocated_name(&self) -> Result<Option<CodecComponentName<'_>>, MediaCodecError> {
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

    pub(super) fn check_video_size(&self, width: i32, height: i32) -> Result<(), MediaCodecError> {
        let Some(&(info_for, video_for, supports)) = video_api() else {
            return Ok(());
        };
        // Some legacy component names have no matching NDK store entry.
        // Unknown capabilities must not be treated as a negative answer.
        let Ok(Some(name)) = self.allocated_name() else {
            return Ok(());
        };
        let (mut info, mut caps) = (ptr::null(), ptr::null());
        // SAFETY: name stays borrowed. Both results are framework-owned;
        // only dereference successful, non-null outputs via their NDK APIs.
        unsafe {
            if info_for(name.as_c_str().as_ptr(), &mut info) == 0
                && !info.is_null()
                && video_for(info, &mut caps) == 0
                && !caps.is_null()
                && supports(caps, width, height) == 0
            {
                return Err(MediaCodecError::UnsupportedVideoSize {
                    width: width as u32,
                    height: height as u32,
                });
            }
        }
        Ok(())
    }
}

type GetInfo = unsafe extern "C" fn(*const c_char, *mut *const c_void) -> i32;
type GetVideo = unsafe extern "C" fn(*const c_void, *mut *const c_void) -> i32;
type SupportsSize = unsafe extern "C" fn(*const c_void, i32, i32) -> i32;
type VideoApi = (GetInfo, GetVideo, SupportsSize);

fn video_api() -> Option<&'static VideoApi> {
    static API: OnceLock<Option<VideoApi>> = OnceLock::new();
    API.get_or_init(|| {
        use crate::native::image_reader::lookup_optional;
        let symbol = |name| lookup_optional(c"libmediandk.so", name);
        let info = symbol(c"AMediaCodecStore_getCodecInfo")?;
        let video = symbol(c"AMediaCodecInfo_getVideoCapabilities")?;
        let size = symbol(c"ACodecVideoCapabilities_isSizeSupported")?;
        // SAFETY: API 36 NdkMediaCodecStore.h and NdkMediaCodecInfo.h signatures.
        Some(unsafe {
            (
                core::mem::transmute::<*mut c_void, GetInfo>(info.as_ptr()),
                core::mem::transmute::<*mut c_void, GetVideo>(video.as_ptr()),
                core::mem::transmute::<*mut c_void, SupportsSize>(size.as_ptr()),
            )
        })
    })
    .as_ref()
}
