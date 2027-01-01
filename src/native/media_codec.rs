//! Direct NDK byte-buffer AAC and app-surface video codecs. No microphone, camera, network,
//! protected media, or other-app buffers. Rust owns codec and packet lifetime.
use core::{
    ffi::{c_char, c_long, c_void, CStr},
    marker::PhantomData,
    ptr::{self, NonNull},
};
use std::rc::Rc;

#[repr(C)]
struct Format {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Codec {
    _opaque: [u8; 0],
}
#[repr(C)]
#[derive(Default)]
struct BufferInfo {
    offset: i32,
    size: i32,
    time_us: i64,
    flags: u32,
}
const _: () = {
    assert!(core::mem::offset_of!(BufferInfo, time_us) == 8);
    assert!(core::mem::offset_of!(BufferInfo, flags) == 16);
};
const ENCODE: u32 = 1;
const CONFIG: u32 = 2;
const EOS: u32 = 4;
const AGAIN: isize = -1;
const FORMAT_CHANGED: isize = -2;
const BUFFERS_CHANGED: isize = -3;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaFormat_new() -> *mut Format;
    fn AMediaFormat_delete(format: *mut Format) -> i32;
    fn AMediaFormat_setInt32(format: *mut Format, name: *const c_char, value: i32);
    fn AMediaFormat_setString(format: *mut Format, name: *const c_char, value: *const c_char);
    fn AMediaFormat_setBuffer(
        format: *mut Format,
        name: *const c_char,
        data: *const c_void,
        size: usize,
    );
    fn AMediaFormat_getBuffer(
        format: *mut Format,
        name: *const c_char,
        data: *mut *mut c_void,
        size: *mut usize,
    ) -> bool;
    fn AMediaFormat_getString(
        format: *mut Format,
        name: *const c_char,
        out: *mut *const c_char,
    ) -> bool;
    fn AMediaFormat_getInt32(format: *mut Format, name: *const c_char, value: *mut i32) -> bool;
    fn AMediaFormat_getInt64(format: *mut Format, name: *const c_char, value: *mut i64) -> bool;
    fn AMediaCodec_createCodecByName(name: *const c_char) -> *mut Codec;
    fn AMediaCodec_createEncoderByType(mime: *const c_char) -> *mut Codec;
    fn AMediaCodec_createDecoderByType(mime: *const c_char) -> *mut Codec;
    fn AMediaCodec_delete(codec: *mut Codec) -> i32;
    fn AMediaCodec_configure(
        codec: *mut Codec,
        format: *const Format,
        window: *mut c_void,
        crypto: *mut c_void,
        flags: u32,
    ) -> i32;
    fn AMediaCodec_start(codec: *mut Codec) -> i32;
    fn AMediaCodec_stop(codec: *mut Codec) -> i32;
    fn AMediaCodec_flush(codec: *mut Codec) -> i32;
    fn AMediaCodec_dequeueInputBuffer(codec: *mut Codec, timeout_us: i64) -> isize;
    fn AMediaCodec_getInputBuffer(codec: *mut Codec, index: usize, size: *mut usize) -> *mut u8;
    fn AMediaCodec_queueInputBuffer(
        codec: *mut Codec,
        index: usize,
        offset: c_long,
        size: usize,
        time_us: u64,
        flags: u32,
    ) -> i32;
    fn AMediaCodec_dequeueOutputBuffer(
        codec: *mut Codec,
        info: *mut BufferInfo,
        timeout_us: i64,
    ) -> isize;
    fn AMediaCodec_getOutputBuffer(codec: *mut Codec, index: usize, size: *mut usize) -> *mut u8;
    fn AMediaCodec_getOutputFormat(codec: *mut Codec) -> *mut Format;
    fn AMediaCodec_releaseOutputBuffer(codec: *mut Codec, index: usize, render: bool) -> i32;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MediaCodecError {
    DeviceUnsupported { requires: &'static str },
    InvalidConfig,
    /// The selected component explicitly rejected this size (API 36+).
    UnsupportedVideoSize { width: u32, height: u32 },
    InvalidTimeout,
    FlushNotReady,
    RenderObservationUnavailable,
    RenderObservationActive,
    RenderObservationAlreadyStarted,
    InvalidTimestamp,
    InvalidDuration,
    Unavailable,
    InputEnded,
    OutputEnded,
    Poisoned,
    InvalidBuffer,
    PcmFormatMismatch,
    PcmDestinationClosed,
    InputTooLarge {
        capacity: usize,
    },
    Native {
        operation: &'static str,
        code: isize,
    },
}
impl core::fmt::Display for MediaCodecError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "Use a device that provides {requires}"),
            Self::InvalidConfig => f.write_str("Check the codec name, bitrate and format; match decoder configuration bytes to the input track"),
            Self::UnsupportedVideoSize { width, height } => write!(f, "Choose a codec that supports {width}x{height} or resize the video"),
            Self::InvalidTimeout => f.write_str("Shorten the timeout to fit in signed 64-bit microseconds"),
            Self::FlushNotReady => f.write_str("Wait for video output before seeking, or drain the AAC decoder through output EOS before restarting"),
            Self::RenderObservationUnavailable => f.write_str("Release unused render observers and file descriptors before retrying"),
            Self::RenderObservationActive => f.write_str("Call stop_render_observation before flushing or changing the output surface"),
            Self::RenderObservationAlreadyStarted => f.write_str("Register render observation only once, before polling output"),
            Self::InvalidTimestamp => f.write_str("Use nonnegative i64 microseconds for input or a monotonic deadline that fits in i64 nanoseconds for rendering"),
            Self::InvalidDuration => f.write_str("Skip the track or repair its negative duration"),
            Self::Unavailable => f.write_str("Release unused codec resources and check that the requested component is available"),
            Self::InputEnded => f.write_str("Stop queuing after input EOS and drain the remaining output"),
            Self::OutputEnded => f.write_str("Stop polling after output EOS; restart or close the codec"),
            Self::Poisoned => f.write_str("Release outstanding output and reopen the codec before continuing"),
            Self::InvalidBuffer => f.write_str("Check the buffer size limit and packet bounds; discard invalid codec output"),
            Self::PcmFormatMismatch => f.write_str("Match the PCM16 destination sample rate and channels to the decoder output"),
            Self::PcmDestinationClosed => f.write_str("Use a PCM producer whose input is still open"),
            Self::InputTooLarge { capacity } => write!(f, "Queue at most {capacity} bytes per input buffer; keep encoded access units intact"),
            Self::Native { operation, code } => write!(f, "{operation} returned {code}; check the track format and reopen the codec"),
        }
    }
}
impl std::error::Error for MediaCodecError {}
fn check(operation: &'static str, status: i32) -> Result<(), MediaCodecError> {
    if status == 0 {
        Ok(())
    } else {
        Err(MediaCodecError::Native {
            operation,
            code: status as isize,
        })
    }
}
fn timeout(value: std::time::Duration) -> Result<i64, MediaCodecError> {
    i64::try_from(value.as_micros()).map_err(|_| MediaCodecError::InvalidTimeout)
}
/// Format fields from an actual codec, independent of the owning codec.
pub struct CodecFormat {
    raw: NonNull<Format>,
    _thread: PhantomData<Rc<()>>,
}
impl CodecFormat {
    fn new() -> Result<Self, MediaCodecError> {
        Self::from_raw(unsafe { AMediaFormat_new() })
    }
    pub(super) fn as_raw(&self) -> *const c_void {
        self.raw.as_ptr().cast()
    }
    /// The caller transfers a fresh NDK AMediaFormat ownership reference.
    pub(super) unsafe fn from_owned_raw(raw: *mut c_void) -> Result<Self, MediaCodecError> {
        Self::from_raw(raw.cast())
    }
    pub(super) fn is_aac(&self) -> bool {
        self.has_mime(c"audio/mp4a-latm")
    }
    fn mime_ptr(&self) -> Option<*const c_char> {
        let mut value = ptr::null();
        let found = unsafe { AMediaFormat_getString(self.raw.as_ptr(), c"mime".as_ptr(), &mut value) };
        (found && !value.is_null()).then_some(value)
    }
    pub(super) fn mime(&mut self) -> Option<&CStr> {
        // SAFETY: the exclusive borrow prevents another getString call or
        // deletion of this format while the native string is borrowed.
        Some(unsafe { CStr::from_ptr(self.mime_ptr()?) })
    }
    pub(super) fn has_mime(&self, expected: &CStr) -> bool {
        // Native string remains valid for this immediate comparison.
        self.mime_ptr().is_some_and(|p| unsafe { CStr::from_ptr(p) } == expected)
    }
    fn from_raw(raw: *mut Format) -> Result<Self, MediaCodecError> {
        Ok(Self {
            raw: NonNull::new(raw).ok_or(MediaCodecError::Unavailable)?,
            _thread: PhantomData,
        })
    }
    fn set_int(&mut self, key: &CStr, value: i32) {
        unsafe {
            AMediaFormat_setInt32(self.raw.as_ptr(), key.as_ptr(), value);
        }
    }
    fn set_string(&mut self, key: &CStr, value: &CStr) {
        unsafe {
            AMediaFormat_setString(self.raw.as_ptr(), key.as_ptr(), value.as_ptr());
        }
    }
    fn set_bytes(&mut self, key: &CStr, value: &[u8]) {
        unsafe {
            AMediaFormat_setBuffer(
                self.raw.as_ptr(),
                key.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
            );
        }
    }
    fn checked_buffer(
        &self,
        key: &CStr,
        max_bytes: usize,
    ) -> Result<Option<(*const u8, usize)>, MediaCodecError> {
        let mut data = ptr::null_mut();
        let mut size = 0;
        // SAFETY: the live format receives a C string and valid output slots.
        if !unsafe { AMediaFormat_getBuffer(self.raw.as_ptr(), key.as_ptr(), &mut data, &mut size) }
        {
            return Ok(None);
        }
        if size > max_bytes || size > isize::MAX as usize || (size != 0 && data.is_null()) {
            return Err(MediaCodecError::InvalidBuffer);
        }
        Ok(Some((data.cast(), size)))
    }

    /// Read a bounded codec-specific entry size without copying its payload.
    /// `None` means absent or not a buffer; `Some(0)` means an empty buffer.
    /// No reference to the native entry escapes the format.
    pub fn buffer_len(
        &self,
        key: &CStr,
        max_bytes: usize,
    ) -> Result<Option<usize>, MediaCodecError> {
        self.checked_buffer(key, max_bytes)
            .map(|view| view.map(|(_, size)| size))
    }

    /// Copy bounded codec-specific metadata while the format owns its storage.
    pub fn buffer(&self, key: &CStr, max_bytes: usize) -> Result<Option<Vec<u8>>, MediaCodecError> {
        match self.checked_buffer(key, max_bytes)? {
            None => Ok(None),
            Some((_, 0)) => Ok(Some(Vec::new())),
            // SAFETY: the format holds the live readable entry; it is
            // copied in this scope, not exposed as a borrowed native slice.
            Some((data, size)) => Ok(Some(
                unsafe { core::slice::from_raw_parts(data, size) }.to_vec(),
            )),
        }
    }
    /// Read an exactly typed signed 64-bit format value. Android does not
    /// coerce a differently typed entry to this representation.
    pub fn int64(&self, key: &CStr) -> Option<i64> {
        let mut value = 0;
        // SAFETY: the format and key are live; Android writes one int64_t.
        unsafe { AMediaFormat_getInt64(self.raw.as_ptr(), key.as_ptr(), &mut value) }
            .then_some(value)
    }

    /// Optional track duration reported by Android, in microseconds.
    /// Missing or differently typed metadata is not a zero-duration track.
    /// A negative native value is rejected, not converted modulo 2^64.
    /// This does not guarantee seekable coverage or the final decoded frame.
    pub fn reported_duration(&self) -> Result<Option<std::time::Duration>, MediaCodecError> {
        self.int64(c"durationUs")
            .map(|micros| {
                u64::try_from(micros)
                    .map(std::time::Duration::from_micros)
                    .map_err(|_| MediaCodecError::InvalidDuration)
            })
            .transpose()
    }

    pub fn int(&self, key: &CStr) -> Option<i32> {
        let mut value = 0;
        unsafe { AMediaFormat_getInt32(self.raw.as_ptr(), key.as_ptr(), &mut value) }
            .then_some(value)
    }
}
impl Drop for CodecFormat {
    fn drop(&mut self) {
        unsafe {
            AMediaFormat_delete(self.raw.as_ptr());
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AacAudioConfig {
    pub sample_rate: u32,
    pub channels: u8,
    pub bitrate: u32,
}
impl AacAudioConfig {
    fn format(self, decoder_config: Option<&[u8]>) -> Result<CodecFormat, MediaCodecError> {
        if ![
            8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000,
        ]
        .contains(&self.sample_rate)
            || !matches!(self.channels, 1 | 2)
            || !(8_000..=512_000).contains(&self.bitrate)
            || decoder_config.is_some_and(|x| x.is_empty() || x.len() > 1024)
        {
            return Err(MediaCodecError::InvalidConfig);
        }
        let mut format = CodecFormat::new()?;
        format.set_string(c"mime", c"audio/mp4a-latm");
        format.set_int(c"sample-rate", self.sample_rate as i32);
        format.set_int(c"channel-count", self.channels as i32);
        format.set_int(c"aac-profile", 2); // AAC-LC
        if let Some(bytes) = decoder_config {
            format.set_bytes(c"csd-0", bytes);
        } else {
            format.set_int(c"bitrate", self.bitrate as i32);
        }
        Ok(format)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputResult {
    Queued,
    WouldBlock,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CodecPacketInfo {
    pub presentation_time_us: i64,
    pub flags: u32,
}
impl CodecPacketInfo {
    pub fn is_sync(self) -> bool {
        self.flags & 1 != 0
    }
    pub fn is_config(self) -> bool {
        self.flags & CONFIG != 0
    }
    pub fn is_eos(self) -> bool {
        self.flags & EOS != 0
    }
}
pub enum CodecOutput<'a> {
    WouldBlock,
    FormatChanged(CodecFormat),
    BuffersChanged,
    Packet(CodecPacket<'a>),
}

/// Synchronous audio codec on one application worker thread. Input can be
/// copied or generated into the NDK buffer; output is borrowed until release.
/// All timeouts are bounded by the caller, never an implicit infinite wait.
#[doc(alias = "NativeAudioCodec")]
#[doc(alias = "AMediaCodec")]
pub struct MediaCodec {
    raw: NonNull<Codec>,
    started: bool,
    poisoned: bool,
    decoder: bool,
    aac_decoder: bool,
    pcm16: Option<(u32, usize)>,
    input_eos: bool,
    output_eos: bool,
    pending_input: Option<usize>,
    pending_output: Option<usize>,
    _thread: PhantomData<Rc<()>>,
}
enum CodecRole<'a> {
    Encoder(Option<&'a CStr>),
    Decoder(Option<&'a CStr>),
}

impl MediaCodec {
    pub fn aac_encoder(config: AacAudioConfig) -> Result<Self, MediaCodecError> {
        Self::open(config.format(None)?, true)
    }
    pub fn aac_decoder(
        config: AacAudioConfig,
        decoder_config: &[u8],
    ) -> Result<Self, MediaCodecError> {
        Self::open(config.format(Some(decoder_config))?, false)
    }
    fn open(format: CodecFormat, encoder: bool) -> Result<Self, MediaCodecError> {
        let role = if encoder { CodecRole::Encoder(None) } else { CodecRole::Decoder(None) };
        let mut codec = Self::configure(format, c"audio/mp4a-latm", role, ptr::null_mut())?;
        codec.start()?;
        Ok(codec)
    }
    fn configure(
        format: CodecFormat,
        mime: &CStr,
        role: CodecRole<'_>,
        window: *mut c_void,
    ) -> Result<Self, MediaCodecError> {
        let encoder = matches!(role, CodecRole::Encoder(_));
        let raw = match role {
            CodecRole::Encoder(None) => unsafe { AMediaCodec_createEncoderByType(mime.as_ptr()) },
            CodecRole::Decoder(None) => unsafe { AMediaCodec_createDecoderByType(mime.as_ptr()) },
            CodecRole::Decoder(Some(name)) | CodecRole::Encoder(Some(name)) => {
                if name.is_empty() || !name.to_bytes().is_ascii() {
                    return Err(MediaCodecError::InvalidConfig);
                }
                // SAFETY: live NUL-terminated component name, borrowed only for this call.
                unsafe { AMediaCodec_createCodecByName(name.as_ptr()) }
            }
        };
        let codec = Self {
            raw: NonNull::new(raw).ok_or(MediaCodecError::Unavailable)?,
            started: false,
            poisoned: false,
            decoder: !encoder,
            aac_decoder: !encoder && mime == c"audio/mp4a-latm",
            pcm16: None,
            input_eos: false,
            output_eos: false,
            pending_input: None,
            pending_output: None,
            _thread: PhantomData,
        };
        if mime == c"video/avc" || mime == c"video/hevc" {
            codec.check_video_size(
                format.int(c"width").ok_or(MediaCodecError::InvalidConfig)?,
                format.int(c"height").ok_or(MediaCodecError::InvalidConfig)?,
            )?;
        }
        check("AMediaCodec_configure", unsafe {
            AMediaCodec_configure(
                codec.raw.as_ptr(),
                format.raw.as_ptr(),
                window,
                ptr::null_mut(),
                if encoder { ENCODE } else { 0 },
            )
        })?;
        Ok(codec)
    }
    fn start(&mut self) -> Result<(), MediaCodecError> {
        check("AMediaCodec_start", unsafe {
            AMediaCodec_start(self.raw.as_ptr())
        })?;
        self.started = true;
        Ok(())
    }
    fn ready(&self) -> Result<(), MediaCodecError> {
        if self.poisoned || !self.started || self.pending_output.is_some() {
            Err(MediaCodecError::Poisoned)
        } else {
            Ok(())
        }
    }
    /// Queue ordinary unencrypted app data. EOS can be submitted with zero
    /// bytes and prevents further input. Oversize input retains the same
    /// slot for a smaller submission rather than losing a native buffer.
    pub fn queue(
        &mut self,
        bytes: &[u8],
        presentation_time_us: u64,
        end_of_stream: bool,
        wait: std::time::Duration,
    ) -> Result<InputResult, MediaCodecError> {
        let Some((index, dest)) = self.input_slot(bytes.len(), presentation_time_us, wait)? else {
            return Ok(InputResult::WouldBlock);
        };
        if !bytes.is_empty() {
            // SAFETY: this app exclusively owns the dequeued input slot; the
            // length fits and the app's source cannot alias codec storage.
            unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), dest, bytes.len()) };
        }
        self.submit_input(index, bytes.len(), presentation_time_us, end_of_stream)
    }

    /// Produce exactly `length` initialized bytes directly in a dequeued
    /// native codec slot. The producer runs once for each byte in ascending
    /// order, only after capacity and timestamp checks succeed. The producer
    /// is never called on WouldBlock or invalid input. A panic before submit
    /// keeps the slot pending for retry; no partial bytes are sent.
    pub fn queue_generated(
        &mut self,
        length: usize,
        presentation_time_us: u64,
        end_of_stream: bool,
        wait: std::time::Duration,
        mut byte_at: impl FnMut(usize) -> u8,
    ) -> Result<InputResult, MediaCodecError> {
        let Some((index, dest)) = self.input_slot(length, presentation_time_us, wait)? else {
            return Ok(InputResult::WouldBlock);
        };
        for offset in 0..length {
            // SAFETY: the app owns this slot until submit; capacity was
            // checked, offset is in bounds, and a byte is always initialized.
            unsafe { dest.add(offset).write(byte_at(offset)) };
        }
        self.submit_input(index, length, presentation_time_us, end_of_stream)
    }

    pub(super) fn accepts_aac_samples(&self) -> bool {
        self.decoder
    }

    /// # Safety
    /// On Ok the writer must initialize all requested bytes, and it must
    /// never retain the pointer or access more than the requested length.
    pub(super) unsafe fn queue_prepared<E: From<MediaCodecError>>(
        &mut self,
        length: usize,
        time_us: u64,
        wait: std::time::Duration,
        writer: impl FnOnce(*mut u8) -> Result<(), E>,
    ) -> Result<InputResult, E> {
        let Some((index, dest)) = self.input_slot(length, time_us, wait)? else {
            return Ok(InputResult::WouldBlock);
        };
        writer(dest)?;
        Ok(self.submit_input(index, length, time_us, false)?)
    }

    fn input_slot(
        &mut self,
        length: usize,
        presentation_time_us: u64,
        wait: std::time::Duration,
    ) -> Result<Option<(usize, *mut u8)>, MediaCodecError> {
        self.ready()?;
        if self.input_eos {
            return Err(MediaCodecError::InputEnded);
        }
        if presentation_time_us > i64::MAX as u64 {
            return Err(MediaCodecError::InvalidTimestamp);
        }
        if length > isize::MAX as usize {
            return Err(MediaCodecError::InvalidBuffer);
        }
        let timeout = timeout(wait)?;
        let index = match self.pending_input {
            Some(index) => index,
            None => {
                let result = unsafe { AMediaCodec_dequeueInputBuffer(self.raw.as_ptr(), timeout) };
                if result == AGAIN {
                    return Ok(None);
                }
                if result < 0 {
                    self.poisoned = true;
                    return Err(MediaCodecError::Native {
                        operation: "AMediaCodec_dequeueInputBuffer",
                        code: result,
                    });
                }
                let index = result as usize;
                self.pending_input = Some(index);
                index
            }
        };
        let mut capacity = 0;
        let dest = unsafe { AMediaCodec_getInputBuffer(self.raw.as_ptr(), index, &mut capacity) };
        if dest.is_null() && length != 0 {
            self.poisoned = true;
            return Err(MediaCodecError::InvalidBuffer);
        }
        if length > capacity {
            return Err(MediaCodecError::InputTooLarge { capacity });
        }
        Ok(Some((index, dest)))
    }
    fn submit_input(
        &mut self,
        index: usize,
        length: usize,
        presentation_time_us: u64,
        end_of_stream: bool,
    ) -> Result<InputResult, MediaCodecError> {
        let result = check("AMediaCodec_queueInputBuffer", unsafe {
            AMediaCodec_queueInputBuffer(
                self.raw.as_ptr(),
                index,
                0,
                length,
                presentation_time_us,
                if end_of_stream { EOS } else { 0 },
            )
        });
        if let Err(error) = result {
            self.poisoned = true;
            return Err(error);
        }
        self.pending_input = None;
        self.input_eos = end_of_stream;
        Ok(InputResult::Queued)
    }
    pub fn output(
        &mut self,
        wait: std::time::Duration,
    ) -> Result<CodecOutput<'_>, MediaCodecError> {
        self.ready()?;
        if self.output_eos {
            return Err(MediaCodecError::OutputEnded);
        }
        let mut info = BufferInfo::default();
        let result = unsafe {
            AMediaCodec_dequeueOutputBuffer(self.raw.as_ptr(), &mut info, timeout(wait)?)
        };
        match result {
            AGAIN => return Ok(CodecOutput::WouldBlock),
            FORMAT_CHANGED => {
                // Discard old negotiated state before reading a new format.
                self.pcm16 = None;
                let format = CodecFormat::from_raw(unsafe {
                    AMediaCodec_getOutputFormat(self.raw.as_ptr())
                })?;
                if self.aac_decoder && format.has_mime(c"audio/raw")
                    // MediaFormat documents an omitted encoding as PCM16.
                    && format.int(c"pcm-encoding").unwrap_or(2) == 2
                {
                    let rate = format
                        .int(c"sample-rate")
                        .and_then(|n| u32::try_from(n).ok());
                    let channels = format
                        .int(c"channel-count")
                        .and_then(|n| usize::try_from(n).ok());
                    if let (Some(rate), Some(channels)) = (rate, channels) {
                        if rate != 0 && (1..=8).contains(&channels) {
                            self.pcm16 = Some((rate, channels));
                        }
                    }
                }
                return Ok(CodecOutput::FormatChanged(format));
            }
            BUFFERS_CHANGED => return Ok(CodecOutput::BuffersChanged),
            r if r < 0 => {
                self.poisoned = true;
                return Err(MediaCodecError::Native {
                    operation: "AMediaCodec_dequeueOutputBuffer",
                    code: r,
                });
            }
            _ => {}
        }
        let index = result as usize;
        self.pending_output = Some(index);
        let mut capacity = 0;
        let data = unsafe { AMediaCodec_getOutputBuffer(self.raw.as_ptr(), index, &mut capacity) };
        // NDK already returns base of valid data, NOT Java's unadjusted
        // buffer base. The legacy info.offset is invalid before API 36.
        let size = usize::try_from(info.size)
            .ok()
            .filter(|n| *n <= capacity && *n <= isize::MAX as usize);
        if let Some(size) = size {
            if size == 0 || !data.is_null() {
                return Ok(CodecOutput::Packet(CodecPacket {
                    owner: self,
                    index,
                    data: NonNull::new(data).unwrap_or_else(NonNull::dangling),
                    size,
                    info: CodecPacketInfo {
                        presentation_time_us: info.time_us,
                        flags: info.flags,
                    },
                    released: false,
                }));
            }
        }
        self.poisoned = true;
        self.release(index, info.flags & EOS != 0)?;
        Err(MediaCodecError::InvalidBuffer)
    }
    fn release(&mut self, index: usize, eos: bool) -> Result<(), MediaCodecError> {
        let result = check("AMediaCodec_releaseOutputBuffer", unsafe {
            AMediaCodec_releaseOutputBuffer(self.raw.as_ptr(), index, false)
        });
        if result.is_err() {
            self.poisoned = true;
        } else {
            self.pending_output = None;
            self.output_eos = eos;
        }
        result
    }
    /// Restart a drained synchronous AAC decoder with the same configuration.
    ///
    /// Both EOS markers must have been submitted/observed and the terminal
    /// packet released. This avoids the early-flush codec-specific-data case.
    /// Feed a new AAC access unit after success; no second `start` is needed.
    /// Leave the previous negotiated PCM format in place until Android reports
    /// a change, since a same-format flush need not emit a new format event.
    /// Use a new decoder for different configuration or Android components on
    /// which EOS flush fails. This does not reset downstream PCM consumers.
    pub fn restart_drained_aac(&mut self) -> Result<(), MediaCodecError> {
        self.ready()?;
        if !self.aac_decoder || !self.input_eos || !self.output_eos || self.pcm16.is_none() {
            return Err(MediaCodecError::FlushNotReady);
        }
        // SAFETY: this synchronous decoder is owned by the current thread.
        // ready() and &mut self exclude any outstanding output packet.
        if let Err(error) = check("AMediaCodec_flush", unsafe {
            AMediaCodec_flush(self.raw.as_ptr())
        }) {
            self.poisoned = true;
            return Err(error);
        }
        self.pending_input = None; // Native flush invalidates all buffer indices.
        self.input_eos = false;
        self.output_eos = false;
        Ok(())
    }

    pub fn close(mut self) -> Result<(), MediaCodecError> {
        self.stop()
    }
    fn stop(&mut self) -> Result<(), MediaCodecError> {
        if !self.started {
            return Ok(());
        }
        let result = check("AMediaCodec_stop", unsafe {
            AMediaCodec_stop(self.raw.as_ptr())
        });
        if result.is_ok() {
            self.started = false;
            self.pending_input = None;
            self.pending_output = None;
        }
        result
    }
}
impl Drop for MediaCodec {
    fn drop(&mut self) {
        let _ = self.stop();
        unsafe {
            AMediaCodec_delete(self.raw.as_ptr());
        }
    }
}
pub struct CodecPacket<'a> {
    owner: &'a mut MediaCodec,
    index: usize,
    data: NonNull<u8>,
    size: usize,
    info: CodecPacketInfo,
    released: bool,
}
impl CodecPacket<'_> {
    pub fn info(&self) -> CodecPacketInfo {
        self.info
    }
    /// Get the format of this exact dequeued packet, not a later format event.
    /// The returned metadata remains owned after the packet is released.
    pub fn buffer_format(&self) -> Result<Option<CodecFormat>, MediaCodecError> {
        if self.released {
            return Err(MediaCodecError::InvalidBuffer);
        }
        self.owner.dequeued_buffer_format(self.index)
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: NDK owns stable initialized bytes in the dequeued slot;
        // exclusive owner borrow prevents dequeue/stop while this view lives.
        unsafe { core::slice::from_raw_parts(self.data.as_ptr(), self.size) }
    }
    /// Copy a prefix of verified native PCM16 frames from this decoder
    /// slot directly into a preallocated producer ring, without staging.
    /// The caller must use the destination's actual sample rate. No resampling.
    ///
    /// Keep this packet until all frames are accepted. Pass the total frames
    /// previously accepted as the next `start_frame` after backpressure.
    /// A retired destination leaves this packet and cursor untouched; retry
    /// with a fresh producer whose actual output format still matches.
    pub fn feed_pcm16(
        &self,
        producer: &mut crate::audio::PcmProducer<i16>,
        sample_rate_hz: u32,
        start_frame: usize,
    ) -> Result<usize, MediaCodecError> {
        if self.info.is_config() || self.owner.pcm16 != Some((sample_rate_hz, producer.channels()))
        {
            return Err(MediaCodecError::PcmFormatMismatch);
        }
        let frame_bytes = producer.channels() * core::mem::size_of::<i16>();
        let offset = start_frame
            .checked_mul(frame_bytes)
            .ok_or(MediaCodecError::InvalidBuffer)?;
        let bytes = self
            .bytes()
            .get(offset..)
            .ok_or(MediaCodecError::InvalidBuffer)?;
        producer
            .push_native_pcm16_bytes(bytes)
            .map_err(|error| match error {
                crate::audio::PcmRingError::InputClosed => MediaCodecError::PcmDestinationClosed,
                _ => MediaCodecError::InvalidBuffer,
            })
    }
    pub fn release(mut self) -> Result<(), MediaCodecError> {
        self.finish()
    }
    fn finish(&mut self) -> Result<(), MediaCodecError> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        self.owner.release(self.index, self.info.is_eos())
    }
}
impl Drop for CodecPacket<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[path = "codec_formats.rs"]
mod codec_formats;

#[path = "codec_component.rs"]
mod codec_component;
pub use codec_component::CodecComponentName;

#[path = "codec_render_observer.rs"]
mod codec_render_observer;
pub use codec_render_observer::CodecRenderReports;

#[path = "video_surface.rs"]
mod video_surface;
pub use video_surface::{
    AvcSurfaceConfig, AvcSurfaceDecoder, SurfaceVideoFrame, SurfaceVideoOutput,
};

#[path = "video_encoder.rs"]
mod video_encoder;
pub use video_encoder::{AvcEncoderControls, AvcSurfaceEncodeConfig, AvcSurfaceEncoderOutput, AvcSurfaceEncoder};
