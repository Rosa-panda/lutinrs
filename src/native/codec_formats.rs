//! Optional diagnostics on the exact app-owned codec or dequeued output slot.
use super::{Codec, CodecFormat, Format, MediaCodecError, NativeAudioCodec};
use core::{ffi::c_void, mem::transmute};
use std::sync::OnceLock;

type InputFormat = unsafe extern "C" fn(*mut Codec) -> *mut Format;
type BufferFormat = unsafe extern "C" fn(*mut Codec, usize) -> *mut Format;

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
