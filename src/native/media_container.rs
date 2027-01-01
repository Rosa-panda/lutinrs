//! Direct NDK AAC and AVC container data paths on app-owned regular files.
//! No paths, network URLs, protected media, append or arbitrary overwrite.
use super::{
    AtomicFile, AtomicFileCommitError, CodecFormat, CodecPacket, InputResult, MediaCodecError,
    MediaCodec, AvcSurfaceDecoder, SealedAppMemory,
};
use crate::raw::android::AssetRegion;
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
};
use std::{
    ffi::OsStr,
    fs::File,
    io::{Seek, SeekFrom},
    os::fd::AsRawFd,
    rc::Rc,
    sync::OnceLock,
};

/// Explicit MP4 track ends via an empty EOS sample are available on all
/// supported Android releases. This does not test muxer setup.
pub const fn mp4_explicit_track_end_supported() -> bool {
    true
}

#[repr(C)]
struct Muxer {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Extractor {
    _opaque: [u8; 0],
}
#[repr(C)]
struct SampleBufferInfo {
    offset: i32,
    size: i32,
    time_us: i64,
    flags: u32,
}
const _: () = {
    assert!(core::mem::offset_of!(SampleBufferInfo, time_us) == 8);
    assert!(core::mem::offset_of!(SampleBufferInfo, flags) == 16);
};
const SAMPLE_SYNC: u32 = 1;
const SAMPLE_END_OF_STREAM: u32 = 4;
const SAMPLE_ENCRYPTED: u32 = 2;
type SampleSize = unsafe extern "C" fn(*mut Extractor) -> isize;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaMuxer_new(fd: i32, format: u32) -> *mut Muxer;
    fn AMediaMuxer_delete(muxer: *mut Muxer) -> i32;
    fn AMediaMuxer_addTrack(muxer: *mut Muxer, format: *const c_void) -> isize;
    fn AMediaMuxer_setOrientationHint(muxer: *mut Muxer, degrees: i32) -> i32;
    fn AMediaMuxer_start(muxer: *mut Muxer) -> i32;
    fn AMediaMuxer_stop(muxer: *mut Muxer) -> i32;
    fn AMediaMuxer_writeSampleData(
        muxer: *mut Muxer,
        index: usize,
        data: *const u8,
        info: *const SampleBufferInfo,
    ) -> i32;
    fn AMediaExtractor_new() -> *mut Extractor;
    fn AMediaExtractor_delete(extractor: *mut Extractor) -> i32;
    fn AMediaExtractor_setDataSourceFd(
        extractor: *mut Extractor,
        fd: i32,
        offset: i64,
        length: i64,
    ) -> i32;
    fn AMediaExtractor_getTrackCount(extractor: *mut Extractor) -> usize;
    fn AMediaExtractor_getTrackFormat(extractor: *mut Extractor, index: usize) -> *mut c_void;
    fn AMediaExtractor_selectTrack(extractor: *mut Extractor, index: usize) -> i32;
    fn AMediaExtractor_unselectTrack(extractor: *mut Extractor, index: usize) -> i32;
    fn AMediaExtractor_seekTo(extractor: *mut Extractor, time_us: i64, mode: i32) -> i32;
    fn AMediaExtractor_getSampleTrackIndex(extractor: *mut Extractor) -> i32;
    fn AMediaExtractor_getSampleFlags(extractor: *mut Extractor) -> u32;
    fn AMediaExtractor_getSampleTime(extractor: *mut Extractor) -> i64;
    fn AMediaExtractor_readSampleData(
        extractor: *mut Extractor,
        buffer: *mut u8,
        capacity: usize,
    ) -> isize;
    fn AMediaExtractor_advance(extractor: *mut Extractor) -> bool;
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
static GET_SIZE: OnceLock<Option<SampleSize>> = OnceLock::new();
fn sample_size() -> Option<SampleSize> {
    *GET_SIZE.get_or_init(|| {
        let now = if cfg!(target_pointer_width = "64") {
            2
        } else {
            0
        };
        let library = NonNull::new(unsafe { dlopen(c"libmediandk.so".as_ptr(), now) })?;
        let symbol = NonNull::new(unsafe {
            dlsym(library.as_ptr(), c"AMediaExtractor_getSampleSize".as_ptr())
        });
        if symbol.is_none() {
            unsafe {
                dlclose(library.as_ptr());
            }
        }
        // Retain one process-lifetime link reference for the exact public API28 symbol.
        symbol.map(|ptr| unsafe { core::mem::transmute::<*mut c_void, SampleSize>(ptr.as_ptr()) })
    })
}
#[derive(Debug)]
#[non_exhaustive]
pub enum MediaContainerError {
    DeviceUnsupported { requires: &'static str },
    /// Android returned a null handle, without a status code.
    Unavailable { operation: &'static str },
    UnsupportedEditLayout,
    InvalidFile,
    InvalidFormat,
    InvalidTrack,
    InvalidPacket,
    InvalidTimestamp,
    DecoderRequired,
    NoTrackSelected,
    AlreadySelected,
    EncryptedSample,
    BufferTooSmall {
        required: usize,
    },
    Poisoned,
    Native {
        operation: &'static str,
        code: isize,
    },
    Io(std::io::Error),
    Codec(MediaCodecError),
}
impl From<std::io::Error> for MediaContainerError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
impl From<MediaCodecError> for MediaContainerError {
    fn from(value: MediaCodecError) -> Self {
        Self::Codec(value)
    }
}
impl core::fmt::Display for MediaContainerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "Use a device that provides {requires}"),
            Self::Unavailable { operation } => write!(f, "{operation} returned no handle; release unused media resources and check file access before retrying"),
            Self::UnsupportedEditLayout => f.write_str("The MP4 layout cannot be edited safely; use an AAC track without preroll or re-encode the audio"),
            Self::InvalidFile => f.write_str("Use a regular file: a nonempty in-bounds range for input or an empty read/write file for output"),
            Self::InvalidFormat => f.write_str("Check the container and track MIME type; supply matching codec configuration and valid audio or video dimensions"),
            Self::InvalidTrack => f.write_str("Select an existing track by its zero-based index and read only that track"),
            Self::InvalidPacket => f.write_str("Write complete samples in timestamp order before ending the track; start AVC with an Annex B sync frame and end after the last sample"),
            Self::InvalidTimestamp => f.write_str("Seek to a time that fits in signed 64-bit microseconds"),
            Self::DecoderRequired => f.write_str("Pass an AAC decoder, not an encoder, to queue extracted audio"),
            Self::NoTrackSelected => f.write_str("Select a track before reading samples or seeking"),
            Self::AlreadySelected => f.write_str("Open a new extractor to select another track"),
            Self::EncryptedSample => f.write_str("Use unencrypted media samples"),
            Self::BufferTooSmall { required } => write!(f, "Retry with at least {required} bytes of sample storage"),
            Self::Poisoned => f.write_str("Reopen the container after a failed operation; write at least one sample per track before finishing"),
            Self::Native { operation, code } => write!(f, "{operation} returned {code}; check the file and track format before reopening the container"),
            Self::Io(error) => write!(f, "Check media file access and available storage: {error}"),
            Self::Codec(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for MediaContainerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Codec(error) => Some(error),
            _ => None,
        }
    }
}
fn check(operation: &'static str, code: i32) -> Result<(), MediaContainerError> {
    if code == 0 {
        Ok(())
    } else {
        Err(MediaContainerError::Native {
            operation,
            code: code as isize,
        })
    }
}

fn valid_aac_format(format: &CodecFormat) -> Result<(), MediaContainerError> {
    if !format.is_aac()
        || !format.int(c"sample-rate").is_some_and(|rate| rate > 0)
        || !format
            .int(c"channel-count")
            .is_some_and(|count| matches!(count, 1 | 2))
    {
        return Err(MediaContainerError::InvalidFormat);
    }
    Ok(())
}

fn valid_avc_format(format: &CodecFormat) -> Result<(), MediaContainerError> {
    if !format.has_mime(c"video/avc")
        || !format
            .int(c"width")
            .is_some_and(|width| (1..=4096).contains(&width))
        || !format
            .int(c"height")
            .is_some_and(|height| (1..=4096).contains(&height))
        || !format
            .buffer_len(c"csd-0", 65_536)?
            .is_some_and(|length| length != 0)
        || !format
            .buffer_len(c"csd-1", 65_536)?
            .is_some_and(|length| length != 0)
    {
        return Err(MediaContainerError::InvalidFormat);
    }
    Ok(())
}

/// Explicit new AAC MP4 output on an empty app-owned regular file. The caller
/// transfers a file with read/write access and exclusive ownership. We never
/// open paths, truncate a file, append, or write protected media.
pub struct AacMp4Muxer(Mp4Writer<1>);

impl AacMp4Muxer {
    pub fn new(file: File, format: &CodecFormat) -> Result<Self, MediaContainerError> {
        Mp4Writer::open(file, [format], None, || valid_aac_format(format)).map(Self)
    }

    /// Write a complete encoded AAC sample with no Rust payload staging.
    pub fn write_sample(
        &mut self,
        bytes: &[u8],
        presentation_time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        self.0.write_sample(0, bytes, presentation_time_us, is_sync)
    }

    /// End this nonempty track at a strictly later presentation time than
    /// its final sample. Writes a zero-byte EOS timing marker, not a packet.
    /// Further samples are rejected; call finish to finalize the file.
    pub fn end_at(&mut self, end_time_us: i64) -> Result<(), MediaContainerError> {
        self.0.end_at(0, end_time_us)
    }

    pub fn finish(self) -> Result<File, MediaContainerError> {
        self.0.finish()
    }
}

/// Clockwise playback orientation stored in an MP4 video track matrix.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mp4VideoOrientation {
    Deg0 = 0,
    Deg90 = 90,
    Deg180 = 180,
    Deg270 = 270,
}

/// A single ordered AVC video track on an empty app-owned file.
/// This first writer supports strictly increasing PTS and starts at a sync
/// frame. Do not feed reordered B-frame output or a different codec format.
pub struct AvcMp4Muxer(Mp4Writer<1>);

impl AvcMp4Muxer {
    pub fn new(file: File, format: &CodecFormat) -> Result<Self, MediaContainerError> {
        Mp4Writer::open(file, [format], None, || valid_avc_format(format)).map(Self)
    }

    /// Write a playback hint before native start; encoded samples are not
    /// rotated or re-encoded. A player can choose to ignore the hint.
    pub fn new_with_orientation(
        file: File,
        format: &CodecFormat,
        orientation: Mp4VideoOrientation,
    ) -> Result<Self, MediaContainerError> {
        Mp4Writer::open(file, [format], Some(orientation), || valid_avc_format(format)).map(Self)
    }

    pub fn write_sample(
        &mut self,
        bytes: &[u8],
        time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        self.0.write_avc_sample(0, bytes, time_us, is_sync)
    }

    /// Directly borrow an encoded AVC payload from the encoder's output slot.
    /// Codec-configuration buffers belong in the track format, not the data.
    pub fn write_packet(&mut self, packet: &CodecPacket<'_>) -> Result<(), MediaContainerError> {
        let info = packet.info();
        if info.is_config() {
            return Err(MediaContainerError::InvalidPacket);
        }
        self.write_sample(packet.bytes(), info.presentation_time_us, info.is_sync())
    }

    /// End this nonempty track at a strictly later presentation time than
    /// its final sample. Writes a zero-byte EOS timing marker, not a packet.
    /// Further samples are rejected; call finish to finalize the file.
    pub fn end_at(&mut self, end_time_us: i64) -> Result<(), MediaContainerError> {
        self.0.end_at(0, end_time_us)
    }

    pub fn finish(self) -> Result<File, MediaContainerError> {
        self.0.finish()
    }
}

struct Mp4Writer<const N: usize> {
    raw: Option<NonNull<Muxer>>,
    file: Option<File>,
    tracks: [usize; N],
    started: bool,
    poisoned: bool,
    last_time: [Option<i64>; N],
    ended: [bool; N],
    _thread: PhantomData<Rc<()>>,
}
impl<const N: usize> Mp4Writer<N> {
    fn open(
        mut file: File,
        formats: [&CodecFormat; N],
        orientation: Option<Mp4VideoOrientation>,
        validate: impl FnOnce() -> Result<(), MediaContainerError>,
    ) -> Result<Self, MediaContainerError> {
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() != 0 {
            return Err(MediaContainerError::InvalidFile);
        }
        validate()?;
        file.seek(SeekFrom::Start(0))?;
        let raw = NonNull::new(unsafe { AMediaMuxer_new(file.as_raw_fd(), 0) })
            .ok_or(MediaContainerError::Unavailable { operation: "AMediaMuxer_new" })?;
        let mut result = Self {
            raw: Some(raw),
            file: Some(file),
            tracks: [0; N],
            started: false,
            poisoned: false,
            last_time: [None; N],
            ended: [false; N],
            _thread: PhantomData,
        };
        for (index, format) in formats.into_iter().enumerate() {
            let track = unsafe { AMediaMuxer_addTrack(raw.as_ptr(), format.as_raw()) };
            if track < 0 {
                return Err(MediaContainerError::Native {
                    operation: "AMediaMuxer_addTrack",
                    code: track,
                });
            }
            let track = track as usize;
            if result.tracks[..index].contains(&track) {
                return Err(MediaContainerError::InvalidTrack);
            }
            result.tracks[index] = track;
        }
        if let Some(orientation) = orientation {
            // SAFETY: this writer owns the live MP4 muxer, and the
            // documented orientation value is set before native start.
            check("AMediaMuxer_setOrientationHint", unsafe {
                AMediaMuxer_setOrientationHint(raw.as_ptr(), orientation as i32)
            })?;
        }
        check("AMediaMuxer_start", unsafe {
            AMediaMuxer_start(raw.as_ptr())
        })?;
        result.started = true;
        Ok(result)
    }
    fn write_avc_sample(
        &mut self,
        slot: usize,
        bytes: &[u8],
        time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        let nal = bytes
            .strip_prefix(&[0, 0, 1])
            .or_else(|| bytes.strip_prefix(&[0, 0, 0, 1]));
        let last = *self
            .last_time
            .get(slot)
            .ok_or(MediaContainerError::InvalidTrack)?;
        if nal.is_none_or(|unit| unit.is_empty())
            || last.is_none() && !is_sync
            || last.is_some_and(|previous| previous >= time_us)
        {
            return Err(MediaContainerError::InvalidPacket);
        }
        self.write_sample(slot, bytes, time_us, is_sync)
    }

    fn write_sample(
        &mut self,
        slot: usize,
        bytes: &[u8],
        presentation_time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        if self.poisoned || !self.started {
            return Err(MediaContainerError::Poisoned);
        }
        let track = *self
            .tracks
            .get(slot)
            .ok_or(MediaContainerError::InvalidTrack)?;
        if self.ended[slot] || bytes.is_empty()
            || presentation_time_us < 0
            || self.last_time[slot].is_some_and(|last| last > presentation_time_us)
        {
            return Err(MediaContainerError::InvalidPacket);
        }
        let size = i32::try_from(bytes.len()).map_err(|_| MediaContainerError::InvalidPacket)?;
        let info = SampleBufferInfo {
            offset: 0,
            size,
            time_us: presentation_time_us,
            flags: if is_sync { SAMPLE_SYNC } else { 0 },
        };
        let raw = self.raw.ok_or(MediaContainerError::Poisoned)?;
        let result = check("AMediaMuxer_writeSampleData", unsafe {
            AMediaMuxer_writeSampleData(raw.as_ptr(), track, bytes.as_ptr(), &info)
        });
        if result.is_err() {
            self.poisoned = true;
        } else {
            self.last_time[slot] = Some(presentation_time_us);
        }
        result
    }
    fn end_at(&mut self, slot: usize, end_time_us: i64) -> Result<(), MediaContainerError> {
        if self.poisoned || !self.started {
            return Err(MediaContainerError::Poisoned);
        }
        let track = *self.tracks.get(slot).ok_or(MediaContainerError::InvalidTrack)?;
        if self.ended[slot] || self.last_time[slot].is_none_or(|last| end_time_us <= last) {
            return Err(MediaContainerError::InvalidPacket);
        }
        let info = SampleBufferInfo {
            offset: 0,
            size: 0,
            time_us: end_time_us,
            flags: SAMPLE_END_OF_STREAM,
        };
        let raw = self.raw.ok_or(MediaContainerError::Poisoned)?;
        // NDK forms data + offset even for a zero-length buffer. Supply
        // a real non-null address; size remains zero and no byte is a sample.
        let backing = [0u8];
        let result = check("AMediaMuxer_writeSampleData(EOS)", unsafe {
            AMediaMuxer_writeSampleData(raw.as_ptr(), track, backing.as_ptr(), &info)
        });
        if result.is_err() {
            self.poisoned = true;
        } else {
            self.ended[slot] = true;
        }
        result
    }

    /// Finalize and return the original file only after native stop/delete
    /// succeed. No success is inferred from Drop or a partial output.
    fn finish(mut self) -> Result<File, MediaContainerError> {
        if self.poisoned || !self.started || self.last_time.iter().any(Option::is_none) {
            return Err(MediaContainerError::Poisoned);
        }
        self.close_native()?;
        self.file.take().ok_or(MediaContainerError::InvalidFile)
    }
    fn close_native(&mut self) -> Result<(), MediaContainerError> {
        let Some(raw) = self.raw.take() else {
            return Ok(());
        };
        let result = if self.started {
            check("AMediaMuxer_stop", unsafe {
                AMediaMuxer_stop(raw.as_ptr())
            })
        } else {
            Ok(())
        };
        self.started = false;
        let delete = check("AMediaMuxer_delete", unsafe {
            AMediaMuxer_delete(raw.as_ptr())
        });
        result.and(delete)
    }
}
impl<const N: usize> Drop for Mp4Writer<N> {
    fn drop(&mut self) {
        let _ = self.close_native();
    }
}

/// The atomic container could not finalize or the local file publication failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum AtomicAacError {
    Finalize(MediaContainerError),
    Publish(AtomicFileCommitError),
}
impl core::fmt::Display for AtomicAacError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Finalize(error) => write!(f, "AAC container not published: {error}"),
            Self::Publish(error) => write!(f, "Check storage and verify the target before retrying: {error}"),
        }
    }
}
impl std::error::Error for AtomicAacError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Finalize(error) => Some(error),
            Self::Publish(error) => Some(error),
        }
    }
}

/// A native AAC MP4 writer that only publishes a finalized container.
/// Android writes directly into the app-owned staging inode. Existing
/// readers keep the previous complete file until a new reader opens the
/// published replacement. Dropping without finish never changes the name.
pub struct AtomicAacMp4Muxer<'directory> {
    // Drop the native writer before unlinking the still-private stage.
    muxer: AacMp4Muxer,
    stage: AtomicFile<'directory>,
}
impl<'directory> AtomicAacMp4Muxer<'directory> {
    pub fn new(
        directory: &'directory File,
        target: &OsStr,
        format: &CodecFormat,
    ) -> Result<Self, MediaContainerError> {
        let stage = AtomicFile::begin(directory, target)?;
        let muxer = AacMp4Muxer::new(stage.try_clone_staging_file()?, format)?;
        Ok(Self { muxer, stage })
    }

    /// Hand an already encoded access unit to the native muxer.
    pub fn write_sample(
        &mut self,
        bytes: &[u8],
        time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        self.muxer.write_sample(bytes, time_us, is_sync)
    }

    /// Close native muxing before syncing and publishing the replacement.
    /// An error reported after publication is not a rollback.
    /// End the staged AAC track without publishing the file.
    pub fn end_at(&mut self, end_time_us: i64) -> Result<(), MediaContainerError> {
        self.muxer.end_at(end_time_us)
    }

    pub fn finish(self) -> Result<(), AtomicAacError> {
        let Self { muxer, stage } = self;
        drop(muxer.finish().map_err(AtomicAacError::Finalize)?);
        stage.commit().map_err(AtomicAacError::Publish)
    }
}

/// An uncommitted, app-local AVC MP4 that publishes only on native finalize.
pub struct AtomicAvcMp4Muxer<'directory> {
    muxer: AvcMp4Muxer,
    stage: AtomicFile<'directory>,
}
#[derive(Debug)]
#[non_exhaustive]
pub enum AtomicAvcError {
    Finalize(MediaContainerError),
    Publish(AtomicFileCommitError),
}
impl core::fmt::Display for AtomicAvcError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Finalize(error) => write!(f, "AVC container not published: {error}"),
            Self::Publish(error) => write!(f, "Check storage and verify the target before retrying: {error}"),
        }
    }
}
impl std::error::Error for AtomicAvcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Finalize(error) => Some(error),
            Self::Publish(error) => Some(error),
        }
    }
}
impl<'directory> AtomicAvcMp4Muxer<'directory> {
    pub fn new(
        directory: &'directory File,
        target: &OsStr,
        format: &CodecFormat,
    ) -> Result<Self, MediaContainerError> {
        Self::open(directory, target, format, None)
    }

    /// Stage a video track with a playback matrix. The destination still
    /// changes only after successful native finalization.
    pub fn new_with_orientation(
        directory: &'directory File,
        target: &OsStr,
        format: &CodecFormat,
        orientation: Mp4VideoOrientation,
    ) -> Result<Self, MediaContainerError> {
        Self::open(directory, target, format, Some(orientation))
    }

    fn open(
        directory: &'directory File,
        target: &OsStr,
        format: &CodecFormat,
        orientation: Option<Mp4VideoOrientation>,
    ) -> Result<Self, MediaContainerError> {
        let stage = AtomicFile::begin(directory, target)?;
        let file = stage.try_clone_staging_file()?;
        let muxer = match orientation {
            Some(orientation) => AvcMp4Muxer::new_with_orientation(file, format, orientation)?,
            None => AvcMp4Muxer::new(file, format)?,
        };
        Ok(Self { muxer, stage })
    }

    pub fn write_sample(
        &mut self,
        bytes: &[u8],
        time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        self.muxer.write_sample(bytes, time_us, is_sync)
    }

    pub fn write_packet(&mut self, packet: &CodecPacket<'_>) -> Result<(), MediaContainerError> {
        self.muxer.write_packet(packet)
    }

    /// End the staged AVC track without publishing the file.
    pub fn end_at(&mut self, end_time_us: i64) -> Result<(), MediaContainerError> {
        self.muxer.end_at(end_time_us)
    }

    /// Closes native writer before atomic publication; a durability error
    /// reported after publication does not imply rollback.
    pub fn finish(self) -> Result<(), AtomicAvcError> {
        let Self { muxer, stage } = self;
        drop(muxer.finish().map_err(AtomicAvcError::Finalize)?);
        stage.commit().map_err(AtomicAvcError::Publish)
    }
}

/// A paired AVC and AAC MP4 written directly into an app-owned staging inode.
/// The caller interleaves the streams on a common time base. Video timestamps
/// are strictly increasing and must begin at a sync frame; the AAC track
/// preserves nondecreasing timestamps. Neither lane waits for the other in
/// Rust. Both must have samples before successful atomic publication.
pub struct AtomicAvcAacMp4Muxer<'directory> {
    writer: Mp4Writer<2>,
    stage: AtomicFile<'directory>,
}
impl<'directory> AtomicAvcAacMp4Muxer<'directory> {
    pub fn new(
        directory: &'directory File,
        target: &OsStr,
        video: &CodecFormat,
        audio: &CodecFormat,
    ) -> Result<Self, MediaContainerError> {
        Self::open(directory, target, video, audio, None)
    }

    /// Attach the orientation hint to video playback only. AAC timestamps
    /// and bytes retain their normal independent track handling.
    pub fn new_with_orientation(
        directory: &'directory File,
        target: &OsStr,
        video: &CodecFormat,
        audio: &CodecFormat,
        orientation: Mp4VideoOrientation,
    ) -> Result<Self, MediaContainerError> {
        Self::open(directory, target, video, audio, Some(orientation))
    }

    fn open(
        directory: &'directory File,
        target: &OsStr,
        video: &CodecFormat,
        audio: &CodecFormat,
        orientation: Option<Mp4VideoOrientation>,
    ) -> Result<Self, MediaContainerError> {
        let stage = AtomicFile::begin(directory, target)?;
        let writer = Mp4Writer::open(stage.try_clone_staging_file()?, [video, audio], orientation, || {
            valid_avc_format(video)?;
            valid_aac_format(audio)
        })?;
        Ok(Self { writer, stage })
    }

    pub fn write_video_sample(
        &mut self,
        bytes: &[u8],
        time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        self.writer.write_avc_sample(0, bytes, time_us, is_sync)
    }

    pub fn write_audio_sample(
        &mut self,
        bytes: &[u8],
        time_us: i64,
        is_sync: bool,
    ) -> Result<(), MediaContainerError> {
        self.writer.write_sample(1, bytes, time_us, is_sync)
    }

    /// Borrow an already encoded sample directly, without a Rust copy.
    pub fn write_video_packet(
        &mut self,
        packet: &CodecPacket<'_>,
    ) -> Result<(), MediaContainerError> {
        let info = packet.info();
        if info.is_config() {
            return Err(MediaContainerError::InvalidPacket);
        }
        self.write_video_sample(packet.bytes(), info.presentation_time_us, info.is_sync())
    }

    pub fn write_audio_packet(
        &mut self,
        packet: &CodecPacket<'_>,
    ) -> Result<(), MediaContainerError> {
        let info = packet.info();
        if info.is_config() {
            return Err(MediaContainerError::InvalidPacket);
        }
        self.write_audio_sample(packet.bytes(), info.presentation_time_us, info.is_sync())
    }

    /// Set the final duration of the video track without ending audio.
    pub fn end_video_at(&mut self, end_time_us: i64) -> Result<(), MediaContainerError> {
        self.writer.end_at(0, end_time_us)
    }

    /// Set the final duration of the audio track without ending video.
    pub fn end_audio_at(&mut self, end_time_us: i64) -> Result<(), MediaContainerError> {
        self.writer.end_at(1, end_time_us)
    }

    /// Both lanes must have a complete sample or the staging file is
    /// discarded. A post-publication sync error is not a rollback.
    pub fn finish(self) -> Result<(), AtomicAvcError> {
        self.finish_with_audio_edit(0, 0, |_| Ok(()))
    }

    // Both the edit and any readback must succeed before publication.
    pub(super) fn finish_with_audio_edit(
        self,
        delay_us: u64,
        duration_us: u64,
        verify: impl FnOnce(File) -> std::io::Result<()>,
    ) -> Result<(), AtomicAvcError> {
        let Self { writer, stage } = self;
        let mut file = writer.finish().map_err(AtomicAvcError::Finalize)?;
        if !super::aac_export::edit::apply(&mut file, delay_us, duration_us)
            .map_err(|e| AtomicAvcError::Finalize(e.into()))?
        {
            return Err(AtomicAvcError::Finalize(MediaContainerError::UnsupportedEditLayout));
        }
        verify(file).map_err(|e| AtomicAvcError::Finalize(e.into()))?;
        stage.commit().map_err(AtomicAvcError::Publish)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtractedSample {
    pub len: usize,
    /// Container presentation time. Negative for samples that an MP4 edit
    /// list places before the track start (decoder preroll or AAC priming);
    /// such samples are still needed to decode the ones that follow.
    pub presentation_time_us: i64,
    pub is_sync: bool,
}
/// Result of feeding exactly one AAC access unit from the current sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AacDecodeInput {
    Queued(ExtractedSample),
    WouldBlock,
    EndOfStream,
}
/// Read a caller-authorized bounded AAC region of a regular file.
pub struct AacMediaExtractor(RegularMediaExtractor);

impl AacMediaExtractor {
    /// Open an uncompressed APK asset from its exact extent.
    pub fn from_asset_region(region: AssetRegion) -> Result<Self, MediaContainerError> {
        let (file, start, length) = region.into_file_extent();
        Self::new(file, start, length)
    }

    pub fn new(file: File, offset: u64, length: u64) -> Result<Self, MediaContainerError> {
        RegularMediaExtractor::new(file, offset, length).map(Self)
    }

    /// Read a checked byte range directly from app-owned, kernel-sealed
    /// anonymous memory. The media service receives only a descriptor
    /// and bounded extent, not a path, mutable view, or Rust callback.
    pub fn from_sealed_memory(
        memory: &SealedAppMemory,
        offset: u64,
        length: u64,
    ) -> Result<Self, MediaContainerError> {
        RegularMediaExtractor::from_sealed_memory(memory, offset, length).map(Self)
    }

    pub fn track_count(&self) -> usize {
        self.0.tracks
    }

    pub fn track_format(&self, index: usize) -> Result<CodecFormat, MediaContainerError> {
        self.0.track_format(index)
    }

    pub fn select_aac_track(&mut self, index: usize) -> Result<CodecFormat, MediaContainerError> {
        self.0.select_track(index, c"audio/mp4a-latm")
    }

    // Inspect the video origin before selecting audio. No video decoder or
    // second parse of the container is needed, regardless of the video codec.
    pub(super) fn probe_start_us(
        &mut self,
        index: usize,
        mime: &core::ffi::CStr,
    ) -> Result<Option<i64>, MediaContainerError> {
        self.0.select_track(index, mime)?;
        // Only a track with no samples has no clock to align to. Propagate
        // encryption, invalid metadata and native failures rather than guess.
        let start = self.0.current_sample()?.map(|sample| sample.presentation_time_us);
        // SAFETY: this is the only selected track on the live extractor.
        if let Err(error) = check("AMediaExtractor_unselectTrack", unsafe {
            AMediaExtractor_unselectTrack(self.0.raw.as_ptr(), index)
        }) {
            // Native selection state is unknown; never let it look usable.
            self.0.poisoned = true;
            return Err(error);
        }
        self.0.selected = None;
        self.0.current = None;
        self.0.ended = false; // EOF on an empty video track is not AAC EOF.
        Ok(start)
    }

    pub(super) fn sample_time_us(&mut self) -> Result<i64, MediaContainerError> {
        self.0.current_sample()?
            .map(|sample| sample.presentation_time_us)
            .ok_or(MediaContainerError::InvalidPacket)
    }

    // The remuxer's AAC media clock starts at the first access unit, not
    // necessarily at presentation time zero.
    pub(super) fn peek_sample_from(
        &mut self,
        origin_us: i64,
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.current_sample_from(origin_us)
    }

    pub(super) fn read_sample_from(
        &mut self,
        origin_us: i64,
        destination: &mut [u8],
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.read_sample(destination, Some(origin_us))
    }

    /// Reposition this selected AAC track to the native start position
    /// without reopening the source or consuming the resulting sample.
    /// The returned timestamp is the container's actual sample time.
    /// No attached decoder or downstream PCM queue is reset by this call.
    pub fn rewind(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.seek_native(std::time::Duration::ZERO, MediaSyncSeek::Closest)
    }

    /// Reposition the selected AAC track on an Android-reported sync sample
    /// without consuming it or reopening the source. The actual timestamp
    /// may differ from the requested position. For decoder reuse, the app
    /// must separately drain/restart the decoder and manage downstream PCM.
    pub fn seek_sync(
        &mut self,
        position: std::time::Duration,
        mode: MediaSyncSeek,
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.seek_sync(position, mode)
    }

    /// Inspect the positioned unencrypted sample without consuming it or
    /// copying its payload into caller storage. Native demuxing may still read
    /// data. Repeat calls reuse the validated metadata for this position.
    pub fn peek_sample(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.current_sample()
    }

    /// Advance past exactly one positioned unencrypted sample without copying
    /// its payload to the caller or using a decoder slot. The returned metadata
    /// describes the skipped sample, not the next one. As with ordinary reads,
    /// the NDK does not distinguish EOF from error when advancing returns false.
    pub fn skip_sample(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.skip_sample()
    }

    /// Read one complete sample into caller storage, without allocation.
    /// Capacity rejection leaves the current sample untouched.
    pub fn read_sample(
        &mut self,
        destination: &mut [u8],
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.read_sample(destination, None)
    }

    /// Feed one complete unencrypted AAC sample directly into an app AAC
    /// decoder slot, without Rust staging. WouldBlock and failed submissions
    /// keep the extractor's position; the caller still owns decoder EOS.
    /// A sample with a negative container time (MP4 edit-list priming) is
    /// refused with `InvalidPacket`; `decode_aac_pcm16` rebases instead.
    pub fn queue_sample(
        &mut self,
        decoder: &mut MediaCodec,
        wait: std::time::Duration,
    ) -> Result<AacDecodeInput, MediaContainerError> {
        self.queue_sample_from(decoder, 0, wait)
    }

    // Keep the first AAC access units even when an MP4 edit list gives
    // them negative PTS. Only the decoder timeline is rebased, in us.
    pub(super) fn queue_sample_from(
        &mut self,
        decoder: &mut MediaCodec,
        origin_us: i64,
        wait: std::time::Duration,
    ) -> Result<AacDecodeInput, MediaContainerError> {
        if !decoder.accepts_aac_samples() {
            return Err(MediaContainerError::DecoderRequired);
        }
        let Some(sample) = self.0.current_sample_from(origin_us)? else {
            return Ok(AacDecodeInput::EndOfStream);
        };
        // SAFETY: queue_prepared validates capacity and the NDK fills the
        // exact number of bytes synchronously without retaining the slot.
        match unsafe {
            decoder.queue_prepared(
                sample.len,
                u64::try_from(sample.presentation_time_us)
                    .map_err(|_| MediaContainerError::InvalidPacket)?,
                wait,
                |dest| self.0.read_current_into(dest, sample.len),
            )
        }? {
            InputResult::WouldBlock => Ok(AacDecodeInput::WouldBlock),
            InputResult::Queued => {
                self.0.advance_sample();
                Ok(AacDecodeInput::Queued(sample))
            }
        }
    }
}

/// Result of feeding one complete unencrypted AVC sample to a native Surface decoder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvcDecodeInput {
    Queued(ExtractedSample),
    WouldBlock,
    EndOfStream,
}

/// Which native sync sample to choose around a requested media time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaSyncSeek {
    Previous,
    Next,
    Closest,
}
/// Backward-compatible AVC name for the native sync seek mode.
pub use self::MediaSyncSeek as AvcSyncSeek;

impl MediaSyncSeek {
    fn native(self) -> i32 {
        match self {
            Self::Previous => 0,
            Self::Next => 1,
            Self::Closest => 2,
        }
    }
}

/// Bounded, caller-owned regular-file or stored-APK source for AVC video.
/// The underlying platform may accept MP4 and other supported containers.
pub struct AvcMediaExtractor(RegularMediaExtractor);

impl AvcMediaExtractor {
    pub fn new(file: File, offset: u64, length: u64) -> Result<Self, MediaContainerError> {
        RegularMediaExtractor::new(file, offset, length).map(Self)
    }

    pub fn from_asset_region(region: AssetRegion) -> Result<Self, MediaContainerError> {
        let (file, start, length) = region.into_file_extent();
        Self::new(file, start, length)
    }

    /// Read a checked byte range directly from app-owned, kernel-sealed
    /// anonymous memory. The media service receives only a descriptor
    /// and bounded extent, not a path, mutable view, or Rust callback.
    pub fn from_sealed_memory(
        memory: &SealedAppMemory,
        offset: u64,
        length: u64,
    ) -> Result<Self, MediaContainerError> {
        RegularMediaExtractor::from_sealed_memory(memory, offset, length).map(Self)
    }

    pub fn track_count(&self) -> usize {
        self.0.tracks
    }

    /// Inspect any track's format without selecting or advancing it.
    /// Use the format to decide whether to select an AVC track next.
    pub fn track_format(&self, index: usize) -> Result<CodecFormat, MediaContainerError> {
        self.0.track_format(index)
    }

    pub fn select_avc_track(&mut self, index: usize) -> Result<CodecFormat, MediaContainerError> {
        self.0.select_track(index, c"video/avc")
    }

    // Only the internal video source uses HEVC. Seeking, peeking and queuing
    // use the same NDK extractor; never expose this selection as public AVC.
    pub(super) fn select_hevc_track(&mut self, index: usize) -> Result<CodecFormat, MediaContainerError> {
        self.0.select_track(index, c"video/hevc")
    }

    /// Select an AVC track and open its surface decoder, without consuming a sample.
    /// `None` lets Android choose the component. If codec creation fails the
    /// track remains selected; retry with the same index and another name.
    /// Reopening an already selected track does not rewind the extractor.
    pub fn open_decoder<'window>(
        &mut self,
        index: usize,
        window: &'window mut super::NativeWindow,
        component: Option<&core::ffi::CStr>,
    ) -> Result<AvcSurfaceDecoder<'window>, MediaContainerError> {
        if self.0.poisoned {
            return Err(MediaContainerError::Poisoned);
        }
        let format = if self.0.selected == Some(index) {
            self.track_format(index)?
        } else {
            self.select_avc_track(index)?
        };
        Ok(match component {
            Some(name) => AvcSurfaceDecoder::from_track_format_by_name(window, &format, name)?,
            None => AvcSurfaceDecoder::from_track_format(window, &format)?,
        })
    }

    /// Reposition the selected AVC track and report the actual sync sample
    /// without consuming it. This does not flush or rewind any decoder.
    /// Keep the decoder and its output surface stopped/drained as appropriate.
    pub fn seek_sync(
        &mut self,
        position: std::time::Duration,
        mode: AvcSyncSeek,
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.seek_sync(position, mode)
    }

    /// Inspect the positioned unencrypted sample without consuming it or
    /// copying its payload into caller storage. Native demuxing may still read
    /// data. Repeat calls reuse the validated metadata for this position.
    pub fn peek_sample(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.current_sample()
    }

    /// Advance past exactly one positioned unencrypted sample without copying
    /// its payload to the caller or using a decoder slot. The returned metadata
    /// describes the skipped sample, not the next one. As with ordinary reads,
    /// the NDK does not distinguish EOF from error when advancing returns false.
    pub fn skip_sample(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.skip_sample()
    }

    /// Read one complete unencrypted AVC sample into app-owned storage.
    /// Rejects insufficient capacity without consuming that sample.
    pub fn read_sample(
        &mut self,
        destination: &mut [u8],
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        self.0.read_sample(destination, None)
    }

    /// Feed directly into the codec-owned input slot. Before submitting, use
    /// the selected track's format to configure the provided AVC decoder.
    /// A sample with a negative container time (MP4 edit list) is refused
    /// with `InvalidPacket` without consuming it or poisoning the source.
    pub fn queue_sample(
        &mut self,
        decoder: &mut AvcSurfaceDecoder<'_>,
        wait: std::time::Duration,
    ) -> Result<AvcDecodeInput, MediaContainerError> {
        self.queue_sample_from(decoder, 0, wait)
    }

    // As for AAC, only decoder input and the returned copy are rebased.
    pub(super) fn queue_sample_from(
        &mut self,
        decoder: &mut AvcSurfaceDecoder<'_>,
        origin_us: i64,
        wait: std::time::Duration,
    ) -> Result<AvcDecodeInput, MediaContainerError> {
        let Some(sample) = self.0.current_sample_from(origin_us)? else {
            return Ok(AvcDecodeInput::EndOfStream);
        };
        // SAFETY: validated slot capacity and plaintext sample length;
        // the synchronous native extractor owns framing and initializes it.
        match unsafe {
            decoder.queue_prepared(
                sample.len,
                u64::try_from(sample.presentation_time_us)
                    .map_err(|_| MediaContainerError::InvalidPacket)?,
                wait,
                |dest| self.0.read_current_into(dest, sample.len),
            )
        }? {
            InputResult::WouldBlock => Ok(AvcDecodeInput::WouldBlock),
            InputResult::Queued => {
                self.0.advance_sample();
                Ok(AvcDecodeInput::Queued(sample))
            }
        }
    }
}

struct RegularMediaExtractor {
    raw: NonNull<Extractor>,
    file: File,
    get_size: SampleSize,
    selected: Option<usize>,
    current: Option<ExtractedSample>,
    tracks: usize,
    ended: bool,
    poisoned: bool,
    _thread: PhantomData<Rc<()>>,
}
#[derive(Clone, Copy)]
struct ExtractorExtent {
    offset: i64,
    length: i64,
}
impl ExtractorExtent {
    fn checked(size: u64, offset: u64, length: u64) -> Result<Self, MediaContainerError> {
        if length == 0
            || offset
                .checked_add(length)
                .is_none_or(|end| end > size || end > i64::MAX as u64)
        {
            return Err(MediaContainerError::InvalidFile);
        }
        Ok(Self { offset: offset as i64, length: length as i64 })
    }
}
impl RegularMediaExtractor {
    fn new(file: File, offset: u64, length: u64) -> Result<Self, MediaContainerError> {
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(MediaContainerError::InvalidFile);
        }
        let extent = ExtractorExtent::checked(metadata.len(), offset, length)?;
        Self::open(file, extent)
    }

    fn from_sealed_memory(
        memory: &SealedAppMemory, offset: u64, length: u64,
    ) -> Result<Self, MediaContainerError> {
        // The private sealed type has already proven the immutable regular
        // file size. Check it before duplicating the descriptor; no second fstat.
        let extent = ExtractorExtent::checked(memory.len() as u64, offset, length)?;
        let file = File::from(memory.as_fd().try_clone_to_owned()?);
        Self::open(file, extent)
    }

    fn open(file: File, extent: ExtractorExtent) -> Result<Self, MediaContainerError> {
        let get_size = sample_size().ok_or(MediaContainerError::DeviceUnsupported {
            requires: "AMediaExtractor_getSampleSize (libmediandk.so)",
        })?;
        let raw = NonNull::new(unsafe { AMediaExtractor_new() })
            .ok_or(MediaContainerError::Unavailable { operation: "AMediaExtractor_new" })?;
        let mut result = Self {
            raw,
            file,
            get_size,
            selected: None,
            current: None,
            tracks: 0,
            ended: false,
            poisoned: false,
            _thread: PhantomData,
        };
        check("AMediaExtractor_setDataSourceFd", unsafe {
            AMediaExtractor_setDataSourceFd(
                raw.as_ptr(),
                result.file.as_raw_fd(),
                extent.offset,
                extent.length,
            )
        })?;
        let tracks = unsafe { AMediaExtractor_getTrackCount(raw.as_ptr()) };
        if tracks == 0 || tracks > 64 {
            return Err(MediaContainerError::InvalidFormat);
        }
        result.tracks = tracks;
        Ok(result)
    }
    fn track_format(&self, index: usize) -> Result<CodecFormat, MediaContainerError> {
        if index >= self.tracks {
            return Err(MediaContainerError::InvalidTrack);
        }
        let raw = unsafe { AMediaExtractor_getTrackFormat(self.raw.as_ptr(), index) };
        // SAFETY: this is a new NDK-owned format reference transferred to us.
        Ok(unsafe { CodecFormat::from_owned_raw(raw) }?)
    }
    fn select_track(
        &mut self,
        index: usize,
        mime: &core::ffi::CStr,
    ) -> Result<CodecFormat, MediaContainerError> {
        if self.poisoned {
            return Err(MediaContainerError::Poisoned);
        }
        if self.selected.is_some() {
            return Err(MediaContainerError::AlreadySelected);
        }
        let format = self.track_format(index)?;
        if !format.has_mime(mime) {
            return Err(MediaContainerError::InvalidFormat);
        }
        if let Err(error) = check("AMediaExtractor_selectTrack", unsafe {
            AMediaExtractor_selectTrack(self.raw.as_ptr(), index)
        }) {
            self.poisoned = true;
            return Err(error);
        }
        self.selected = Some(index);
        Ok(format)
    }
    fn read_sample(
        &mut self,
        destination: &mut [u8],
        origin_us: Option<i64>,
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        // Match peek_sample: only explicit rebasing requires a nonnegative PTS.
        let sample = match origin_us {
            Some(origin) => self.current_sample_from(origin)?,
            None => self.current_sample()?,
        };
        let Some(sample) = sample else {
            return Ok(None);
        };
        if sample.len > destination.len() {
            return Err(MediaContainerError::BufferTooSmall {
                required: sample.len,
            });
        }
        // SAFETY: unique caller storage holds at least sample.len bytes.
        unsafe { self.read_current_into(destination.as_mut_ptr(), sample.len) }?;
        self.advance_sample();
        Ok(Some(sample))
    }

    fn seek_sync(
        &mut self,
        position: std::time::Duration,
        mode: MediaSyncSeek,
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        let sample = self.seek_native(position, mode)?;
        if sample.is_some_and(|sample| !sample.is_sync) {
            self.poisoned = true;
            return Err(MediaContainerError::InvalidPacket);
        }
        Ok(sample)
    }

    fn seek_native(
        &mut self,
        position: std::time::Duration,
        mode: MediaSyncSeek,
    ) -> Result<Option<ExtractedSample>, MediaContainerError> {
        if self.poisoned {
            return Err(MediaContainerError::Poisoned);
        }
        if self.selected.is_none() {
            return Err(MediaContainerError::NoTrackSelected);
        }
        let time = i64::try_from(position.as_micros())
            .map_err(|_| MediaContainerError::InvalidTimestamp)?;
        // SAFETY: live owned extractor, checked time, fixed public NDK enum.
        if let Err(error) = check("AMediaExtractor_seekTo", unsafe {
            AMediaExtractor_seekTo(self.raw.as_ptr(), time, mode.native())
        }) {
            self.poisoned = true;
            return Err(error);
        }
        self.current = None;
        self.ended = false;
        self.current_sample()
    }

    // Refuse an invalid rebase without poisoning: the native cursor is
    // still valid, so the caller may skip or retry from another origin.
    fn current_sample_from(&mut self, origin_us: i64) -> Result<Option<ExtractedSample>, MediaContainerError> {
        let Some(mut sample) = self.current_sample()? else {
            return Ok(None);
        };
        // Rebase a copy, never the cached timestamp: WouldBlock can retry it.
        let Some(time) = sample.presentation_time_us.checked_sub(origin_us).filter(|&t| t >= 0) else {
            return Err(MediaContainerError::InvalidPacket);
        };
        sample.presentation_time_us = time;
        Ok(Some(sample))
    }

    // Inspection and ordinary reads return the original signed container PTS.
    fn current_sample(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        if self.poisoned {
            return Err(MediaContainerError::Poisoned);
        }
        let selected = self.selected.ok_or(MediaContainerError::NoTrackSelected)?;
        if self.ended {
            return Ok(None);
        }
        if let Some(sample) = self.current {
            return Ok(Some(sample));
        }
        let index = unsafe { AMediaExtractor_getSampleTrackIndex(self.raw.as_ptr()) };
        if index == -1 {
            self.ended = true;
            return Ok(None);
        }
        if index < 0 || index as usize != selected {
            self.poisoned = true;
            return Err(MediaContainerError::InvalidTrack);
        }
        let flags = unsafe { AMediaExtractor_getSampleFlags(self.raw.as_ptr()) };
        // AOSP uses a wrapped -1 for unavailable metadata. This is not
        // evidence that the sample is encrypted.
        if flags == u32::MAX {
            self.poisoned = true;
            return Err(MediaContainerError::InvalidPacket);
        }
        if flags & SAMPLE_ENCRYPTED != 0 {
            self.poisoned = true;
            return Err(MediaContainerError::EncryptedSample);
        }
        let size = unsafe { (self.get_size)(self.raw.as_ptr()) };
        if size <= 0 {
            self.poisoned = true;
            return Err(MediaContainerError::InvalidPacket);
        }
        let time = unsafe { AMediaExtractor_getSampleTime(self.raw.as_ptr()) };
        if time == -1 { // NDK sentinel for an unavailable sample time.
            self.poisoned = true;
            return Err(MediaContainerError::InvalidPacket);
        }
        let sample = ExtractedSample {
            len: size as usize,
            presentation_time_us: time,
            is_sync: flags & SAMPLE_SYNC != 0,
        };
        self.current = Some(sample);
        Ok(Some(sample))
    }

    fn skip_sample(&mut self) -> Result<Option<ExtractedSample>, MediaContainerError> {
        let sample = self.current_sample()?;
        if sample.is_some() {
            self.advance_sample();
        }
        Ok(sample)
    }

    /// SAFETY: the current nonempty validated sample is unchanged and
    /// destination is exclusively writable for at least size bytes.
    unsafe fn read_current_into(
        &mut self,
        destination: *mut u8,
        size: usize,
    ) -> Result<(), MediaContainerError> {
        let read = unsafe { AMediaExtractor_readSampleData(self.raw.as_ptr(), destination, size) };
        if read != size as isize {
            self.poisoned = true;
            return Err(MediaContainerError::Native {
                operation: "AMediaExtractor_readSampleData size",
                code: read,
            });
        }
        Ok(())
    }

    fn advance_sample(&mut self) {
        self.current = None;
        self.ended = !unsafe { AMediaExtractor_advance(self.raw.as_ptr()) };
    }
}
impl Drop for RegularMediaExtractor {
    fn drop(&mut self) {
        unsafe {
            AMediaExtractor_delete(self.raw.as_ptr());
        }
    }
}
