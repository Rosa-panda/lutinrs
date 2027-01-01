//! Foreground, application-authorized microphone input. No callbacks, files or transport.
use super::{
    status, timeout_ns, AAudioStreamBuilder_openStream, AAudioStreamBuilder_setChannelCount,
    AAudioStreamBuilder_setDirection, AAudioStreamBuilder_setFormat,
    AAudioStreamBuilder_setSampleRate, AAudioStream_close, AAudioStream_getChannelCount,
    AAudioStream_getDirection, AAudioStream_getFormat, AAudioStream_getSampleRate,
    AAudioStream_getXRunCount, AAudioStream_requestStart, AAudioStream_requestStop,
    AAudio_createStreamBuilder, AudioError, AudioLibrary, Builder, EffectSessionApi, Stream,
    StreamBuilder,
};
use core::{
    ffi::c_void,
    num::NonZeroI32,
    ptr::{self, NonNull},
    time::Duration,
};

#[link(name = "aaudio")]
unsafe extern "C" {
    fn AAudioStream_read(
        stream: *mut Stream,
        buffer: *mut c_void,
        frames: i32,
        timeout_ns: i64,
    ) -> i32;
}

/// PCM16 mono voice input (AAudio input stream). Needs RECORD_AUDIO
/// granted. Android gives the microphone to one recorder at a time, so another
/// SDK's open recorder in the same app makes this one silent or fail.
///
/// Not `Send`: open, read and drop it on the same worker thread. Create it
/// inside that thread rather than opening it on the UI thread and moving it.
#[doc(alias = "VoiceInput")]
pub struct AudioInputStream {
    raw: NonNull<Stream>,
    rate: u32,
    session: Option<NonZeroI32>,
    started: bool,
}
/// Renamed to [`AudioInputStream`], paired with [`AudioOutputStream`](crate::audio::AudioOutputStream).
#[deprecated(note = "renamed to audio::AudioInputStream")]
pub type VoiceInput = AudioInputStream;
impl AudioInputStream {
    /// Request Android's VOICE_COMMUNICATION input preset. This does not promise
    /// any particular echo canceller or noise suppression implementation.
    /// A separate `start` is required; use `effects` to allocate an app session.
    pub fn open(sample_rate_hz: u32, effects: bool) -> Result<Self, AudioError> {
        if !(8_000..=48_000).contains(&sample_rate_hz) {
            return Err(AudioError::InvalidConfig);
        }
        let library = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setUsage (Android 9, API 28)" })?;
        let preset = library.symbol(c"AAudioStreamBuilder_setInputPreset");
        if preset.is_null() {
            return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setUsage (Android 9, API 28)" });
        }
        let api = effects.then(EffectSessionApi::load).transpose()?;
        let mut builder = ptr::null_mut();
        // SAFETY: matching NDK ABI. Owned builder and stream are each immediately
        // guarded. No native callback, Rust pointer or shared buffer is retained.
        unsafe {
            status(
                "AAudio_createStreamBuilder",
                AAudio_createStreamBuilder(&mut builder),
            )?;
            let _owner = StreamBuilder(NonNull::new(builder).ok_or(AudioError::NullBuilder)?);
            let set_preset = core::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(*mut Builder, i32),
            >(preset);
            AAudioStreamBuilder_setDirection(builder, 1); // AAUDIO_DIRECTION_INPUT
            AAudioStreamBuilder_setFormat(builder, 1); // AAUDIO_FORMAT_PCM_I16
            AAudioStreamBuilder_setChannelCount(builder, 1);
            AAudioStreamBuilder_setSampleRate(builder, sample_rate_hz as i32);
            set_preset(builder, 7); // AAUDIO_INPUT_PRESET_VOICE_COMMUNICATION
            if let Some(api) = &api {
                (api.set)(builder, super::ALLOCATE_EFFECT_SESSION);
            }
            let mut raw = ptr::null_mut();
            status(
                "AAudioStreamBuilder_openStream input",
                AAudioStreamBuilder_openStream(builder, &mut raw),
            )?;
            let mut input = Self {
                raw: NonNull::new(raw).ok_or(AudioError::NullStream)?,
                rate: sample_rate_hz,
                session: None,
                started: false,
            };
            if AAudioStream_getDirection(raw) != 1
                || AAudioStream_getFormat(raw) != 1
                || AAudioStream_getChannelCount(raw) != 1
                || AAudioStream_getSampleRate(raw) != sample_rate_hz as i32
            {
                return Err(AudioError::NegotiationMismatch);
            }
            if let Some(api) = api {
                let id = (api.get)(raw);
                if id <= 0 {
                    return Err(AudioError::InvalidEffectSession(id));
                }
                input.session = NonZeroI32::new(id);
            }
            Ok(input)
        }
    }
    pub fn sample_rate_hz(&self) -> u32 {
        self.rate
    }
    /// Valid only until this stream is closed. Detach effects first.
    pub fn effect_session_id(&self) -> Option<NonZeroI32> {
        self.session
    }
    pub fn start(&mut self) -> Result<(), AudioError> {
        if !self.started {
            status("AAudioStream_requestStart input", unsafe {
                AAudioStream_requestStart(self.raw.as_ptr())
            })?;
            self.started = true;
        }
        Ok(())
    }
    /// Read on a worker. Returns the valid prefix only, including partial or
    /// empty reads. Duration::ZERO polls. Do not forward unused old samples.
    pub fn read<'a>(
        &mut self,
        pcm: &'a mut [i16],
        timeout: Duration,
    ) -> Result<&'a [i16], AudioError> {
        if !self.started
            || pcm.is_empty()
            || pcm.len() > self.rate as usize
            || timeout > Duration::from_secs(1)
        {
            return Err(AudioError::InvalidConfig);
        }
        // SAFETY: negotiated mono PCM16; the slice covers exactly this many frames.
        let n = unsafe {
            AAudioStream_read(
                self.raw.as_ptr(),
                pcm.as_mut_ptr().cast(),
                pcm.len() as i32,
                timeout_ns(timeout)?,
            )
        };
        if n < 0 {
            return Err(AudioError::Native {
                operation: "AAudioStream_read",
                code: n,
            });
        }
        pcm.get(..n as usize)
            .ok_or(AudioError::InvalidCallbackBuffer)
    }
    pub fn xruns(&self) -> Option<u32> {
        u32::try_from(unsafe { AAudioStream_getXRunCount(self.raw.as_ptr()) }).ok()
    }
    pub fn stop(&mut self) -> Result<(), AudioError> {
        if self.started {
            status("AAudioStream_requestStop input", unsafe {
                AAudioStream_requestStop(self.raw.as_ptr())
            })?;
            self.started = false;
        }
        Ok(())
    }
}
impl Drop for AudioInputStream {
    fn drop(&mut self) {
        let _ = self.stop();
        // SAFETY: unique owner, no async callbacks, all reads have returned.
        unsafe {
            AAudioStream_close(self.raw.as_ptr());
        }
    }
}
