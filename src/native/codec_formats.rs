//! Optional diagnostics on the exact app-owned codec or dequeued output slot.
use super::{Codec, CodecFormat, Format, MediaCodecError, NativeAudioCodec};
use core::{
    ffi::{c_char, c_void},
    mem::transmute,
};
use std::sync::OnceLock;

type InputFormat = unsafe extern "C" fn(*mut Codec) -> *mut Format;
type BufferFormat = unsafe extern "C" fn(*mut Codec, usize) -> *mut Format;

type FormatRect = unsafe extern "C" fn(
    *mut Format,
    *const c_char,
    *mut i32,
    *mut i32,
    *mut i32,
    *mut i32,
) -> bool;

fn rect_api() -> Option<FormatRect> {
    static API: OnceLock<Option<FormatRect>> = OnceLock::new();
    *API.get_or_init(|| {
        crate::native::image_reader::lookup_optional(c"libmediandk.so", c"AMediaFormat_getRect")
            // SAFETY: fixed public API 28 symbol and exact checked ABI.
            .map(|p| unsafe { transmute::<*mut c_void, FormatRect>(p.as_ptr()) })
    })
}

impl CodecFormat {
    /// Read named Android integer color metadata without interpreting
    /// ADataSpace flags or defaulting missing fields to SDR or limited range.
    pub fn video_color(&self) -> crate::native::CodecVideoColor {
        crate::native::CodecVideoColor::from_android(
            self.int(c"color-standard"),
            self.int(c"color-transfer"),
            self.int(c"color-range"),
        )
    }

    /// Get declared pre-rotation frame and crop geometry. Never use this
    /// to infer stride, bytes, planes or allocation size of an output slot.
    /// Older systems can still supply complete individual crop keys.
    pub fn video_frame_geometry(
        &self,
    ) -> Result<crate::native::VideoFrameGeometry, crate::native::VideoFrameGeometryError> {
        let packed = rect_api().and_then(|get| {
            let (mut left, mut top, mut right, mut bottom) = (0, 0, 0, 0);
            // SAFETY: four independent out parameters stay live throughout
            // the call, along with this owned format and the static key.
            unsafe {
                get(
                    self.raw.as_ptr(),
                    c"crop".as_ptr(),
                    &mut left,
                    &mut top,
                    &mut right,
                    &mut bottom,
                )
            }
            .then_some([left, top, right, bottom])
        });
        crate::native::VideoFrameGeometry::from_android(
            self.int(c"width"),
            self.int(c"height"),
            packed,
            [
                self.int(c"crop-left"),
                self.int(c"crop-top"),
                self.int(c"crop-right"),
                self.int(c"crop-bottom"),
            ],
        )
    }
}

fn input_api() -> Option<InputFormat> {
    static API: OnceLock<Option<InputFormat>> = OnceLock::new();
    *API.get_or_init(|| {
        crate::native::image_reader::lookup_optional(
            c"libmediandk.so",
            c"AMediaCodec_getInputFormat",
        )
        .map(|p| unsafe { transmute::<*mut c_void, InputFormat>(p.as_ptr()) })
    })
}
fn buffer_api() -> Option<BufferFormat> {
    static API: OnceLock<Option<BufferFormat>> = OnceLock::new();
    *API.get_or_init(|| {
        crate::native::image_reader::lookup_optional(
            c"libmediandk.so",
            c"AMediaCodec_getBufferFormat",
        )
        .map(|p| unsafe { transmute::<*mut c_void, BufferFormat>(p.as_ptr()) })
    })
}

impl NativeAudioCodec {
    /// Read the input format the codec accepted at configuration time.
    /// Public API 28+, returns None when the symbol is unavailable. The
    /// returned format owns its allocation independently of the codec.
    pub fn accepted_input_format(&self) -> Result<Option<CodecFormat>, MediaCodecError> {
        self.ready()?;
        let Some(get) = input_api() else {
            return Ok(None);
        };
        // SAFETY: configured and started own codec. NDK returns one owned format.
        CodecFormat::from_raw(unsafe { get(self.raw.as_ptr()) }).map(Some)
    }

    pub(super) fn dequeued_buffer_format(
        &self,
        index: usize,
    ) -> Result<Option<CodecFormat>, MediaCodecError> {
        if self.poisoned || self.pending_output != Some(index) {
            return Err(MediaCodecError::InvalidBuffer);
        }
        let Some(get) = buffer_api() else {
            return Ok(None);
        };
        // SAFETY: exact outgoing slot is still dequeued; no other owner can
        // close or dequeue before this call. NDK returns one owned format.
        CodecFormat::from_raw(unsafe { get(self.raw.as_ptr(), index) }).map(Some)
    }
}
