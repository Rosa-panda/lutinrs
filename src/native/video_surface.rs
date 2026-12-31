//! App-owned, unencrypted AVC streamed directly into a native producer surface.
use super::codec_render_observer::Subscription;
use super::{
    check, timeout, AMediaCodec_dequeueOutputBuffer, AMediaCodec_getOutputFormat,
    AMediaCodec_releaseOutputBuffer, BufferInfo, Codec, CodecFormat, CodecPacketInfo, CodecRenderReports, InputResult,
    MediaCodecError, NativeAudioCodec, AGAIN, BUFFERS_CHANGED, FORMAT_CHANGED,
};
use crate::native::{AppYuvReader, NativeWindow, TimerClock, TimerDeadline, YuvConsumer};
use core::ffi::{c_void, CStr};
use std::time::Duration;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaCodec_setOutputSurface(codec: *mut Codec, window: *mut c_void) -> i32;
    fn AMediaCodec_flush(codec: *mut Codec) -> i32;
    fn AMediaCodec_releaseOutputBufferAtTime(codec: *mut Codec, index: usize, time_ns: i64) -> i32;
}

#[derive(Clone, Copy, Debug)]
pub struct AvcSurfaceConfig<'a> {
    pub width: u32,
    pub height: u32,
    /// One AVC sequence parameter set including a four-byte Annex B start code.
    pub sps: &'a [u8],
    /// One AVC picture parameter set including a four-byte Annex B start code.
    pub pps: &'a [u8],
}
impl AvcSurfaceConfig<'_> {
    fn format(self) -> Result<CodecFormat, MediaCodecError> {
        fn nal(data: &[u8], kind: u8) -> bool {
            (6..=65536).contains(&data.len())
                && data.starts_with(&[0, 0, 0, 1])
                && data[4] & 0x9f == kind
        }
        if !(1..=4096).contains(&self.width)
            || !(1..=4096).contains(&self.height)
            || !nal(self.sps, 7)
            || !nal(self.pps, 8)
        {
            return Err(MediaCodecError::InvalidConfig);
        }
        let mut format = CodecFormat::new()?;
        format.set_string(c"mime", c"video/avc");
        format.set_int(c"width", self.width as i32);
        format.set_int(c"height", self.height as i32);
        format.set_bytes(c"csd-0", self.sps);
        format.set_bytes(c"csd-1", self.pps);
        Ok(format)
    }
}

/// Native AVC decoder targeting the app's own producer. Output is returned
/// to that surface instead of ever retrieving or mapping decoded bytes in
/// Rust. The window is borrowed until the codec is stopped and released.
pub struct NativeAvcSurfaceDecoder<'window> {
    // Retire this token before the codec is stopped/deleted on Drop.
    render_subscription: Option<Subscription>,
    render_registered: bool,
    // Reuse the private native owner/input-slot machinery. Its audio output
    // methods are not exposed for a surface codec.
    core: NativeAudioCodec,
    saw_output: bool,
    // Drop the codec before releasing its native producer and consumer.
    target: DecoderTarget<'window>,
}

enum DecoderTarget<'window> {
    Window(&'window mut NativeWindow),
    Reader(Box<AppYuvReader>),
}

/// Results of synchronous output polling; format and buffer changes are
/// not frames. Terminal EOS is reported after the last output is returned.
pub enum SurfaceVideoOutput<'codec> {
    WouldBlock,
    FormatChanged(CodecFormat),
    BuffersChanged,
    EndOfStream,
    Frame(SurfaceVideoFrame<'codec>),
}

impl<'window> NativeAvcSurfaceDecoder<'window> {
    /// Open the public unencrypted decoder. Native availability is device
    /// dependent. Supply trustworthy CSD and access units; requested geometry
    /// is not a limit on native parser/decoder internal resources.
    pub fn new(
        window: &'window mut NativeWindow,
        config: AvcSurfaceConfig<'_>,
    ) -> Result<Self, MediaCodecError> {
        Self::open(DecoderTarget::Window(window), config, None)
    }

    /// Open a specific AVC decoder. Never silently retry with a different component.
    pub fn new_by_name(
        window: &'window mut NativeWindow,
        config: AvcSurfaceConfig<'_>,
        name: &CStr,
    ) -> Result<Self, MediaCodecError> {
        Self::open(DecoderTarget::Window(window), config, Some(name))
    }

    fn open(
        mut target: DecoderTarget<'window>,
        config: AvcSurfaceConfig<'_>,
        name: Option<&CStr>,
    ) -> Result<Self, MediaCodecError> {
        // Only the native handle goes to MediaCodec, never a Rust reference.
        let window = match &mut target {
            DecoderTarget::Window(window) => &mut **window,
            DecoderTarget::Reader(reader) => reader.split().0,
        };
        if window.is_poisoned() {
            return Err(MediaCodecError::Poisoned);
        }
        let mut core = NativeAudioCodec::configure(
            config.format()?,
            c"video/avc",
            super::CodecRole::Decoder(name),
            window.as_raw().as_ptr(),
        )?;
        core.start()?;
        Ok(Self {
            render_subscription: None,
            render_registered: false,
            core,
            saw_output: false,
            target,
        })
    }

    /// Configure from a bounded, app-owned AVC extractor's track format.
    /// Only the small codec-specific metadata is copied into Rust.
    pub fn from_track_format(
        window: &'window mut NativeWindow,
        format: &CodecFormat,
    ) -> Result<Self, MediaCodecError> {
        Self::open_track(DecoderTarget::Window(window), format, None)
    }

    /// Like `from_track_format`, using only the requested component.
    pub fn from_track_format_by_name(
        window: &'window mut NativeWindow,
        format: &CodecFormat,
        name: &CStr,
    ) -> Result<Self, MediaCodecError> {
        Self::open_track(DecoderTarget::Window(window), format, Some(name))
    }

    pub(in crate::native) fn with_yuv_reader(
        reader: AppYuvReader,
        format: &CodecFormat,
        name: Option<&CStr>,
    ) -> Result<Self, MediaCodecError> {
        Self::open_track(DecoderTarget::Reader(Box::new(reader)), format, name)
    }

    pub(in crate::native) fn yuv_consumer(&mut self) -> Result<YuvConsumer<'_>, MediaCodecError> {
        match &mut self.target {
            DecoderTarget::Reader(reader) => Ok(reader.split().1),
            DecoderTarget::Window(_) => Err(MediaCodecError::InvalidConfig),
        }
    }

    fn open_track(
        target: DecoderTarget<'window>,
        format: &CodecFormat,
        name: Option<&CStr>,
    ) -> Result<Self, MediaCodecError> {
        if !format.has_mime(c"video/avc") {
            return Err(MediaCodecError::InvalidConfig);
        }
        let dimension = |key| {
            format
                .int(key)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or(MediaCodecError::InvalidConfig)
        };
        let sps = format
            .buffer(c"csd-0", 65_536)?
            .ok_or(MediaCodecError::InvalidConfig)?;
        let pps = format
            .buffer(c"csd-1", 65_536)?
            .ok_or(MediaCodecError::InvalidConfig)?;
        Self::open(
            target,
            AvcSurfaceConfig {
                width: dimension(c"width")?,
                height: dimension(c"height")?,
                sps: &sps,
                pps: &pps,
            },
            name,
        )
    }

    /// # Safety
    /// The caller initializes exactly length bytes on success, retains no
    /// pointer, and the data is one app-owned unencrypted AVC access unit.
    pub(in crate::native) unsafe fn queue_prepared<E: From<MediaCodecError>>(
        &mut self,
        length: usize,
        time_us: u64,
        wait: Duration,
        write: impl FnOnce(*mut u8) -> Result<(), E>,
    ) -> Result<InputResult, E> {
        unsafe { self.core.queue_prepared(length, time_us, wait, write) }
    }

    /// Queue one complete access unit, already framed in Annex B order.
    /// This is not a container parser or an end-to-end playback scheduler.
    pub fn queue_access_unit(
        &mut self,
        bytes: &[u8],
        presentation_time_us: u64,
        wait: Duration,
    ) -> Result<InputResult, MediaCodecError> {
        let nal = bytes
            .strip_prefix(&[0, 0, 1])
            .or_else(|| bytes.strip_prefix(&[0, 0, 0, 1]));
        if nal.is_none_or(|unit| unit.is_empty()) {
            return Err(MediaCodecError::InvalidBuffer);
        }
        self.core.queue(bytes, presentation_time_us, false, wait)
    }

    pub fn finish_input(&mut self, wait: Duration) -> Result<InputResult, MediaCodecError> {
        self.core.queue(&[], 0, true, wait)
    }

    /// Observe render timestamps before output polling (API 33+). The
    /// platform may delay or omit samples. This does not change synchronous
    /// buffer ownership or imply presentation on a display.
    pub fn observe_rendered_frames(&mut self) -> Result<CodecRenderReports, MediaCodecError> {
        self.core.ready()?;
        if self.render_registered || self.saw_output {
            return Err(MediaCodecError::RenderObservationAlreadyStarted);
        }
        let (subscription, reports) = Subscription::start(self.core.raw)?;
        self.render_registered = true;
        self.render_subscription = Some(subscription);
        Ok(reports)
    }

    /// Close the observation and freeze its snapshot. A new subscription
    /// requires a new codec so late native events cannot be retagged.
    pub fn stop_render_observation(&mut self) -> Result<(), MediaCodecError> {
        if let Some(subscription) = self.render_subscription.take() {
            drop(subscription);
            Subscription::clear(self.core.raw)?;
        }
        Ok(())
    }

    /// Move this running decoder to a different compatible app-owned Surface.
    /// The old borrow ends on success and the returned decoder borrows only
    /// the new producer. Android may still have frames already submitted to
    /// the old consumer; the caller owns their draining and release.
    ///
    /// Do not use this to switch between incompatible usage types. There must
    /// be no held input/output slot, active render observation, or input EOS.
    /// A failure consumes and closes the decoder rather than guessing which
    /// Surface the native codec kept.
    pub fn retarget_output<'next>(
        self,
        next: &'next mut NativeWindow,
    ) -> Result<NativeAvcSurfaceDecoder<'next>, MediaCodecError> {
        self.core.ready()?;
        if self.render_subscription.is_some() {
            return Err(MediaCodecError::RenderObservationActive);
        }
        if self.core.input_eos {
            return Err(MediaCodecError::InputEnded);
        }
        if self.core.pending_input.is_some() {
            return Err(MediaCodecError::InvalidBuffer);
        }
        // SAFETY: both windows are owned by the app and their lifetime
        // guards extend through the synchronous native setter. On failure
        // self is dropped before returning; the new borrow is still alive.
        check("AMediaCodec_setOutputSurface", unsafe {
            AMediaCodec_setOutputSurface(self.core.raw.as_ptr(), next.as_raw().as_ptr())
        })?;
        Ok(NativeAvcSurfaceDecoder {
            render_subscription: self.render_subscription,
            render_registered: self.render_registered,
            core: self.core,
            saw_output: self.saw_output,
            target: DecoderTarget::Window(next),
        })
    }

    /// Abandon codec buffers before seeking in the same stream format.
    /// A fresh codec or a post-flush decoder without observed output must
    /// not be flushed: Android can lose early codec-specific data. Start
    /// the new input sequence at a sync frame. Already submitted images
    /// can remain at the Surface consumer and must be handled by the app.
    pub fn flush_for_seek(&mut self) -> Result<(), MediaCodecError> {
        self.core.ready()?;
        if self.render_subscription.is_some() {
            return Err(MediaCodecError::RenderObservationActive);
        }
        if !self.saw_output {
            return Err(MediaCodecError::FlushNotReady);
        }
        // SAFETY: synchronous codec, no outstanding output guard, owned producer.
        if let Err(error) = check("AMediaCodec_flush AVC", unsafe {
            AMediaCodec_flush(self.core.raw.as_ptr())
        }) {
            self.core.poisoned = true;
            return Err(error);
        }
        self.core.pending_input = None;
        self.core.pending_output = None;
        self.core.input_eos = false;
        self.core.output_eos = false;
        self.saw_output = false;
        Ok(())
    }

    /// Poll the exclusive output slot. The app must service its surface
    /// consumer and treat submission, visibility and display as separate.
    pub fn poll_output(
        &mut self,
        wait: Duration,
    ) -> Result<SurfaceVideoOutput<'_>, MediaCodecError> {
        let core = &mut self.core;
        core.ready()?;
        if core.output_eos {
            return Ok(SurfaceVideoOutput::EndOfStream);
        }
        let mut out = BufferInfo::default();
        // SAFETY: exclusive codec control and valid output storage.
        let index =
            unsafe { AMediaCodec_dequeueOutputBuffer(core.raw.as_ptr(), &mut out, timeout(wait)?) };
        match index {
            AGAIN => return Ok(SurfaceVideoOutput::WouldBlock),
            FORMAT_CHANGED => {
                let format = CodecFormat::from_raw(unsafe {
                    AMediaCodec_getOutputFormat(core.raw.as_ptr())
                })?;
                self.saw_output = true;
                return Ok(SurfaceVideoOutput::FormatChanged(format));
            }
            BUFFERS_CHANGED => return Ok(SurfaceVideoOutput::BuffersChanged),
            code if code < 0 => {
                core.poisoned = true;
                return Err(MediaCodecError::Native {
                    operation: "AMediaCodec_dequeueOutputBuffer video",
                    code,
                });
            }
            _ => {}
        }
        let info = CodecPacketInfo {
            presentation_time_us: out.time_us,
            flags: out.flags,
        };
        let index = index as usize;
        core.pending_output = Some(index);
        if out.size < 0 {
            core.release(index, info.is_eos())?;
            return Err(MediaCodecError::InvalidBuffer);
        }
        if out.size == 0 || info.is_config() {
            core.release(index, info.is_eos())?;
            return Ok(if info.is_eos() {
                SurfaceVideoOutput::EndOfStream
            } else {
                SurfaceVideoOutput::WouldBlock
            });
        }
        self.saw_output = true;
        Ok(SurfaceVideoOutput::Frame(SurfaceVideoFrame {
            core,
            index,
            info,
            released: false,
        }))
    }

    /// Diagnose the component selected for this app-owned decoder.
    pub fn component_name(&self) -> Result<Option<super::CodecComponentName<'_>>, MediaCodecError> {
        self.core.component_name()
    }

    /// Read the input format accepted by this decoder, if supported.
    pub fn accepted_input_format(&self) -> Result<Option<CodecFormat>, MediaCodecError> {
        self.core.accepted_input_format()
    }

    pub fn close(mut self) -> Result<(), MediaCodecError> {
        let observation = self.stop_render_observation();
        let codec = self.core.close();
        observation.and(codec)
    }
}

/// The exact dequeued surface output slot. Dropping it does not render it.
pub struct SurfaceVideoFrame<'codec> {
    core: &'codec mut NativeAudioCodec,
    index: usize,
    info: CodecPacketInfo,
    released: bool,
}
impl SurfaceVideoFrame<'_> {
    pub fn info(&self) -> CodecPacketInfo {
        self.info
    }

    /// Read format metadata for this live output slot without mapping pixels.
    /// Returned metadata is independent of whether the slot is rendered.
    pub fn buffer_format(&self) -> Result<Option<CodecFormat>, MediaCodecError> {
        if self.released {
            return Err(MediaCodecError::InvalidBuffer);
        }
        self.core.dequeued_buffer_format(self.index)
    }

    /// Return the slot to Android for rendering with its codec presentation time.
    pub fn submit(mut self) -> Result<(), MediaCodecError> {
        self.submit_inner(None)
    }

    /// Return the slot to Android with an explicit CLOCK_MONOTONIC target.
    /// Success is submission, not a guarantee of actual presentation time.
    /// An invalid target returns an error and discards this slot.
    pub fn submit_at(mut self, deadline: TimerDeadline) -> Result<(), MediaCodecError> {
        if deadline.clock() != TimerClock::Monotonic {
            return Err(MediaCodecError::InvalidTimestamp);
        }
        let nanos = i64::try_from(deadline.elapsed_timestamp().as_nanos())
            .map_err(|_| MediaCodecError::InvalidTimestamp)?;
        self.submit_inner(Some(nanos))
    }

    pub fn discard(mut self) -> Result<(), MediaCodecError> {
        self.released = true;
        self.core.release(self.index, self.info.is_eos())
    }

    fn submit_inner(&mut self, nanos: Option<i64>) -> Result<(), MediaCodecError> {
        self.released = true;
        // SAFETY: this guard owns the one dequeued slot and its core cannot
        // be used concurrently; Android receives exactly one return call.
        let result = unsafe {
            if let Some(nanos) = nanos {
                AMediaCodec_releaseOutputBufferAtTime(self.core.raw.as_ptr(), self.index, nanos)
            } else {
                AMediaCodec_releaseOutputBuffer(self.core.raw.as_ptr(), self.index, true)
            }
        };
        let result = check("AMediaCodec_releaseOutputBuffer video", result);
        if result.is_ok() {
            self.core.pending_output = None;
            self.core.output_eos = self.info.is_eos();
        } else {
            self.core.poisoned = true;
        }
        result
    }
}
impl Drop for SurfaceVideoFrame<'_> {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            let _ = self.core.release(self.index, self.info.is_eos());
        }
    }
}
