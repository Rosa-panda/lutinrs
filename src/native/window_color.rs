//! Exact native producer/consumer color metadata, with no pixel conversion.
use super::{NativeWindow, Window, WindowError, status};
use crate::native::{AndroidDataSpace, ProducerDataSpace};
use core::{ffi::c_void, mem::transmute};
use std::sync::OnceLock;

type SetTag = unsafe extern "C" fn(*mut Window, i32) -> i32;
type GetTag = unsafe extern "C" fn(*mut Window) -> i32;

fn set_api() -> Option<SetTag> {
    static API: OnceLock<Option<SetTag>> = OnceLock::new();
    *API.get_or_init(|| {
        crate::native::image_reader::lookup_optional(
            c"libnativewindow.so",
            c"ANativeWindow_setBuffersDataSpace",
        )
        .map(|p| unsafe { transmute::<*mut c_void, SetTag>(p.as_ptr()) })
    })
}

fn get_api(default: bool) -> Option<GetTag> {
    static PRODUCER: OnceLock<Option<GetTag>> = OnceLock::new();
    static CONSUMER: OnceLock<Option<GetTag>> = OnceLock::new();
    let (slot, name) = if default {
        (&CONSUMER, c"ANativeWindow_getBuffersDefaultDataSpace")
    } else {
        (&PRODUCER, c"ANativeWindow_getBuffersDataSpace")
    };
    *slot.get_or_init(|| {
        crate::native::image_reader::lookup_optional(c"libnativewindow.so", name)
            .map(|p| unsafe { transmute::<*mut c_void, GetTag>(p.as_ptr()) })
    })
}

impl NativeWindow {
    /// Tag future queued buffers (API 28+); the app supplies matching
    /// initialized pixel data. This does not change pixels, consumer
    /// defaults, or metadata of buffers already queued.
    pub fn set_producer_data_space(&mut self, tag: ProducerDataSpace) -> Result<(), WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        let set = set_api().ok_or(WindowError::DataSpaceUnsupported)?;
        status("ANativeWindow_setBuffersDataSpace", unsafe {
            set(self.ptr.as_ptr(), tag.as_android().raw())
        })
    }

    /// Read this window's producer tag (API 28+), separate from defaults.
    /// Future native tags are returned as-is.
    pub fn producer_data_space(&self) -> Result<AndroidDataSpace, WindowError> {
        self.query_data_space(false)
    }

    /// Read the consumer's advertised default (API 34+), which is neither
    /// the producer override nor confirmation about a delivered image.
    pub fn consumer_default_data_space(&self) -> Result<AndroidDataSpace, WindowError> {
        self.query_data_space(true)
    }

    fn query_data_space(&self, default: bool) -> Result<AndroidDataSpace, WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        let get = get_api(default).ok_or(WindowError::DataSpaceUnsupported)?;
        // SAFETY: exact public NDK function and live app-owned window.
        let value = unsafe { get(self.ptr.as_ptr()) };
        if value < 0 {
            return Err(WindowError::Native {
                operation: if default {
                    "ANativeWindow_getBuffersDefaultDataSpace"
                } else {
                    "ANativeWindow_getBuffersDataSpace"
                },
                code: value,
            });
        }
        Ok(AndroidDataSpace::from_raw(value))
    }
}
