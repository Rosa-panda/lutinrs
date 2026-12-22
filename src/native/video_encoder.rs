//! App-owned EGL/MediaCodec Surface encoder, without camera or raw pixel staging.
use super::{CodecFormat, CodecOutput, MediaCodecError, NativeAudioCodec, check};
use crate::native::NativeWindow;
use core::{ffi::c_void, ptr::NonNull};
use std::time::Duration;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaCodec_createInputSurface(codec: *mut super::Codec, out: *mut *mut c_void) -> i32;
    fn AMediaCodec_setParameters(codec: *mut super::Codec, params: *const super::Format) -> i32;
    fn AMediaCodec_signalEndOfInputStream(codec: *mut super::Codec) -> i32;
}

/// Bounded ordinary AVC encoder settings for a native input Surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AvcSurfaceEncodeConfig {
    pub width: u32,
    pub height: u32,
    pub bitrate: u32,
    pub frames_per_second: u32,
    pub keyframe_seconds: u32,
}
impl AvcSurfaceEncodeConfig {
    fn format(self) -> Result<CodecFormat, MediaCodecError> {
        if !(16..=4096).contains(&self.width)
            || !(16..=4096).contains(&self.height)
            || !self.width.is_multiple_of(2)
            || !self.height.is_multiple_of(2)
            || !(16_000..=40_000_000).contains(&self.bitrate)
            || !(1..=120).contains(&self.frames_per_second)
            || !(1..=10).contains(&self.keyframe_seconds)
        {
            return Err(MediaCodecError::InvalidConfig);
        }
        let mut format = CodecFormat::new()?;
        format.set_string(c"mime", c"video/avc");
        format.set_int(c"width", self.width as i32);
        format.set_int(c"height", self.height as i32);
        format.set_int(c"bitrate", self.bitrate as i32);
        format.set_int(c"frame-rate", self.frames_per_second as i32);
        format.set_int(c"i-frame-interval", self.keyframe_seconds as i32);
        // Public MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface.
        format.set_int(c"color-format", 0x7F00_0789);
        Ok(format)
    }
}

/// Synchronous app-owned AVC encoder with a separate native producer.
/// Works with a recordable EGL config; no camera or external surface import.
pub struct NativeAvcSurfaceEncoder {
    core: NativeAudioCodec,
    input: NativeWindow,
}

/// Exclusive output side of an encoder while its input window is borrowed.
pub struct AvcSurfaceEncoderOutput<'a> {
    core: &'a mut NativeAudioCodec,
}
impl AvcSurfaceEncoderOutput<'_> {
    /// Request a sync frame on the same app-owned encoder while its input
    /// Surface is borrowed. A successful request is not a frame observation.
    /// Confirm with the flag and timestamp of a later output packet.
    pub fn request_sync_frame(&mut self) -> Result<(), MediaCodecError> {
        request_sync_frame(self.core)
    }

    pub fn poll(&mut self, timeout: Duration) -> Result<CodecOutput<'_>, MediaCodecError> {
        self.core.output(timeout)
    }
}

impl NativeAvcSurfaceEncoder {
    pub fn new(config: AvcSurfaceEncodeConfig) -> Result<Self, MediaCodecError> {
        let mut core = NativeAudioCodec::configure(
            config.format()?,
            c"video/avc",
            true,
            core::ptr::null_mut(),
        )?;
        let mut surface = core::ptr::null_mut();
        // SAFETY: configured encoder before start; success transfers one
        // native ANativeWindow reference to the app.
        check("AMediaCodec_createInputSurface", unsafe {
            AMediaCodec_createInputSurface(core.raw.as_ptr(), &mut surface)
        })?;
        let raw = NonNull::new(surface).ok_or(MediaCodecError::Unavailable)?;
        let input = unsafe { NativeWindow::adopt_owned(raw) };
        core.start()?;
        Ok(Self { core, input })
    }

    /// Split native producer and codec output for one owning thread.
    /// Poll output as needed while rendering so the codec doesn't stall.
    /// Drop the rendering/window borrow before closing or signaling EOS.
    pub fn split(
        &mut self,
    ) -> Result<(&mut NativeWindow, AvcSurfaceEncoderOutput<'_>), MediaCodecError> {
        self.core.ready()?;
        if self.core.input_eos {
            return Err(MediaCodecError::InputEnded);
        }
        Ok((
            &mut self.input,
            AvcSurfaceEncoderOutput {
                core: &mut self.core,
            },
        ))
    }

    /// Ask the codec to produce a sync frame soon (API 26+).
    /// No automatic retries and no synthetic output flags. If the codec
    /// ignores the hint, output packets remain the only authority.
    pub fn request_sync_frame(&mut self) -> Result<(), MediaCodecError> {
        request_sync_frame(&mut self.core)
    }

    pub fn finish_input(&mut self) -> Result<(), MediaCodecError> {
        self.core.ready()?;
        if self.core.input_eos {
            return Err(MediaCodecError::InputEnded);
        }
        if let Err(error) = check("AMediaCodec_signalEndOfInputStream", unsafe {
            AMediaCodec_signalEndOfInputStream(self.core.raw.as_ptr())
        }) {
            self.core.poisoned = true;
            return Err(error);
        }
        self.core.input_eos = true;
        Ok(())
    }

    pub fn poll_output(&mut self, timeout: Duration) -> Result<CodecOutput<'_>, MediaCodecError> {
        self.core.output(timeout)
    }

    pub fn close(self) -> Result<(), MediaCodecError> {
        self.core.close()
    }
}

fn request_sync_frame(core: &mut NativeAudioCodec) -> Result<(), MediaCodecError> {
    core.ready()?;
    if core.input_eos {
        return Err(MediaCodecError::InputEnded);
    }
    let mut params = CodecFormat::new()?;
    // Android's public MediaCodec parameter key is request-sync with integer zero.
    params.set_int(c"request-sync", 0);
    // SAFETY: the started exclusive AVC encoder and NDK params live for the
    // call. Android does not adopt the AMediaFormat (caller drops it).
    check("AMediaCodec_setParameters(request-sync)", unsafe {
        AMediaCodec_setParameters(core.raw.as_ptr(), params.raw.as_ptr())
    })
}
