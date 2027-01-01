//! App-owned EGL/MediaCodec Surface encoder, without camera or raw pixel staging.
use super::{CodecFormat, CodecOutput, MediaCodecError, MediaCodec, check};
use crate::native::NativeWindow;
use core::{ffi::c_void, ptr::NonNull};
use std::time::Duration;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaCodec_createInputSurface(codec: *mut super::Codec, out: *mut *mut c_void) -> i32;
    fn AMediaCodec_setParameters(codec: *mut super::Codec, params: *const super::Format) -> i32;
    fn AMediaCodec_signalEndOfInputStream(codec: *mut super::Codec) -> i32;
}

fn bitrate_value(bits_per_second: u32) -> Result<i32, MediaCodecError> {
    if !(16_000..=40_000_000).contains(&bits_per_second) {
        return Err(MediaCodecError::InvalidConfig);
    }
    Ok(bits_per_second as i32)
}

/// Controls sent together to the started AVC encoder. Native acceptance
/// is not atomic application and does not report the effective bitrate.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AvcEncoderControls {
    pub target_bitrate: Option<u32>,
    pub request_sync_frame: bool,
}
impl AvcEncoderControls {
    const SYNC_ONLY: Self = Self {
        target_bitrate: None,
        request_sync_frame: true,
    };

    fn format(self) -> Result<CodecFormat, MediaCodecError> {
        let bitrate = self.target_bitrate.map(bitrate_value).transpose()?;
        if bitrate.is_none() && !self.request_sync_frame {
            return Err(MediaCodecError::InvalidConfig);
        }
        let mut params = CodecFormat::new()?;
        if let Some(bitrate) = bitrate {
            params.set_int(c"video-bitrate", bitrate);
        }
        if self.request_sync_frame {
            params.set_int(c"request-sync", 0);
        }
        Ok(params)
    }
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
            || !(1..=120).contains(&self.frames_per_second)
            || !(1..=10).contains(&self.keyframe_seconds)
        {
            return Err(MediaCodecError::InvalidConfig);
        }
        let bitrate = bitrate_value(self.bitrate)?;
        let mut format = CodecFormat::new()?;
        format.set_string(c"mime", c"video/avc");
        format.set_int(c"width", self.width as i32);
        format.set_int(c"height", self.height as i32);
        format.set_int(c"bitrate", bitrate);
        format.set_int(c"frame-rate", self.frames_per_second as i32);
        format.set_int(c"i-frame-interval", self.keyframe_seconds as i32);
        // Public MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface.
        format.set_int(c"color-format", 0x7F00_0789);
        Ok(format)
    }
}

/// Synchronous app-owned AVC encoder with a separate native producer.
/// Works with a recordable EGL config; no camera or external surface import.
#[doc(alias = "NativeAvcSurfaceEncoder")]
#[doc(alias = "AMediaCodec")]
pub struct AvcSurfaceEncoder {
    core: MediaCodec,
    input: NativeWindow,
}

/// Exclusive output side of an encoder while its input window is borrowed.
pub struct AvcSurfaceEncoderOutput<'a> {
    core: &'a mut MediaCodec,
}
impl AvcSurfaceEncoderOutput<'_> {
    /// Request a sync frame on the same app-owned encoder while its input
    /// Surface is borrowed. A successful request is not a frame observation.
    /// Confirm with the flag and timestamp of a later output packet.
    pub fn request_sync_frame(&mut self) -> Result<(), MediaCodecError> {
        self.set_controls(AvcEncoderControls::SYNC_ONLY)
    }

    /// Send an optional rate target and/or sync request while drawing into
    /// the input Surface, without stopping or replacing the codec.
    pub fn set_controls(&mut self, controls: AvcEncoderControls) -> Result<(), MediaCodecError> {
        set_controls(self.core, controls)
    }

    pub fn poll(&mut self, timeout: Duration) -> Result<CodecOutput<'_>, MediaCodecError> {
        self.core.output(timeout)
    }

    /// Signal end of input while the input Surface is still connected.
    /// Call it after the last swap and keep the EGL window surface alive
    /// until [`Self::poll`] returns the EOS packet: tearing the producer
    /// down first can drop frames that were swapped but not yet acquired.
    pub fn finish_input(&mut self) -> Result<(), MediaCodecError> {
        finish_input(self.core)
    }
}

impl AvcSurfaceEncoder {
    pub fn new(config: AvcSurfaceEncodeConfig) -> Result<Self, MediaCodecError> {
        Self::open(config, None)
    }

    /// Open only the requested AVC encoder, without a hidden fallback.
    pub fn new_by_name(config: AvcSurfaceEncodeConfig, name: &core::ffi::CStr) -> Result<Self, MediaCodecError> {
        Self::open(config, Some(name))
    }

    fn open(config: AvcSurfaceEncodeConfig, name: Option<&core::ffi::CStr>) -> Result<Self, MediaCodecError> {
        let mut core = MediaCodec::configure(
            config.format()?,
            c"video/avc",
            super::CodecRole::Encoder(name),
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

    /// Diagnose the component selected for this app-owned encoder; the name
    /// is not an indication of hardware acceleration.
    pub fn component_name(&self) -> Result<Option<super::CodecComponentName<'_>>, MediaCodecError> {
        self.core.component_name()
    }

    /// Read the configured Surface encoder's accepted input format.
    pub fn accepted_input_format(&self) -> Result<Option<CodecFormat>, MediaCodecError> {
        self.core.accepted_input_format()
    }

    /// Split native producer and codec output for one owning thread.
    /// Poll output as needed while rendering so the codec doesn't stall.
    /// Signal EOS with [`AvcSurfaceEncoderOutput::finish_input`] and drain
    /// to the EOS packet before dropping the rendering/window borrow; drop
    /// that borrow before closing.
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

    /// Ask the codec to produce a sync frame soon.
    /// No automatic retries and no synthetic output flags. If the codec
    /// ignores the hint, output packets remain the only authority.
    pub fn request_sync_frame(&mut self) -> Result<(), MediaCodecError> {
        self.set_controls(AvcEncoderControls::SYNC_ONLY)
    }

    /// Change the rate target and/or request a sync frame. Invalid or empty
    /// controls are refused before native parameter dispatch.
    pub fn set_controls(&mut self, controls: AvcEncoderControls) -> Result<(), MediaCodecError> {
        set_controls(&mut self.core, controls)
    }

    pub fn finish_input(&mut self) -> Result<(), MediaCodecError> {
        finish_input(&mut self.core)
    }

    pub fn poll_output(&mut self, timeout: Duration) -> Result<CodecOutput<'_>, MediaCodecError> {
        self.core.output(timeout)
    }

    pub fn close(self) -> Result<(), MediaCodecError> {
        self.core.close()
    }
}

fn finish_input(core: &mut MediaCodec) -> Result<(), MediaCodecError> {
    core.ready()?;
    if core.input_eos {
        return Err(MediaCodecError::InputEnded);
    }
    // SAFETY: live started Surface encoder owned through `core`.
    if let Err(error) = check("AMediaCodec_signalEndOfInputStream", unsafe {
        AMediaCodec_signalEndOfInputStream(core.raw.as_ptr())
    }) {
        core.poisoned = true;
        return Err(error);
    }
    core.input_eos = true;
    Ok(())
}

fn set_controls(
    core: &mut MediaCodec,
    controls: AvcEncoderControls,
) -> Result<(), MediaCodecError> {
    core.ready()?;
    if core.input_eos {
        return Err(MediaCodecError::InputEnded);
    }
    let params = controls.format()?;
    // SAFETY: the started exclusive AVC encoder and NDK params live for the
    // call. Android does not adopt the AMediaFormat (caller drops it).
    check("AMediaCodec_setParameters", unsafe {
        AMediaCodec_setParameters(core.raw.as_ptr(), params.raw.as_ptr())
    })
}
