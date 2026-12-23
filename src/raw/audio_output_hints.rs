//! Typed AudioManager defaults for planning output, not stream negotiation.
use super::super::{Env, Error, JValue};
use super::{
    audio_output_inventory::{audio_manager_from_context, object_calls},
    calls::method_id,
};
use core::{
    ffi::{c_void, CStr},
    num::NonZeroU32,
    ptr::{addr_of, NonNull},
};

const RATE: &CStr = c"android.media.property.OUTPUT_SAMPLE_RATE";
const FRAMES: &CStr = c"android.media.property.OUTPUT_FRAMES_PER_BUFFER";
const MAX_DECIMAL_UNITS: usize = 10;

/// Optional Android hints for a default low-latency output path. The
/// opened stream's negotiated sample rate and frames-per-burst remain
/// authoritative; these hints do not identify any device or route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppAudioOutputHints {
    pub sample_rate_hz: Option<NonZeroU32>,
    pub frames_per_buffer: Option<NonZeroU32>,
}

impl Env<'_> {
    /// Read the two public output-only properties. An unavailable
    /// property is independently `None`; a malformed one is an error.
    /// This neither opens a stream nor requires a listener.
    ///
    /// # Safety
    /// Context must be a live strong reference from this environment's VM.
    pub unsafe fn app_audio_output_hints(
        &self,
        context: NonNull<c_void>,
    ) -> Result<AppAudioOutputHints, Error> {
        let manager = unsafe { audio_manager_from_context(self, context) }?;
        let class = self.find_class(c"android/media/AudioManager")?;
        let property = method_id(
            self,
            &class,
            c"getProperty",
            c"(Ljava/lang/String;)Ljava/lang/String;",
            "AudioManager.getProperty",
        )?;
        Ok(AppAudioOutputHints {
            sample_rate_hz: read_hint(self, manager.0.ptr, property, RATE)?,
            frames_per_buffer: read_hint(self, manager.0.ptr, property, FRAMES)?,
        })
    }
}

fn read_hint(
    env: &Env<'_>,
    manager: NonNull<c_void>,
    method: NonNull<c_void>,
    key: &CStr,
) -> Result<Option<NonZeroU32>, Error> {
    let table = env.ready_table()?;
    let (new_key, length, region) = unsafe {
        (
            addr_of!((*table).new_string_utf).read(),
            addr_of!((*table).get_string_length).read(),
            addr_of!((*table).get_string_region).read(),
        )
    };
    let new_key = new_key.ok_or(Error::MissingFunction("NewStringUTF"))?;
    let length = length.ok_or(Error::MissingFunction("GetStringLength"))?;
    let region = region.ok_or(Error::MissingFunction("GetStringRegion"))?;
    let (call, delete) = object_calls(env)?;
    // Fixed ASCII keys are also valid modified UTF-8.
    let raw_key = unsafe { new_key(env.ptr.as_ptr(), key.as_ptr()) };
    let key = env.owned_ref(raw_key, delete, "audio property key")?;
    let args = [JValue {
        object: key.ptr.as_ptr(),
    }];
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            manager.as_ptr(),
            method.as_ptr(),
            args.as_ptr(),
        )
    };
    match env.owned_ref(value, delete, "audio output property") {
        Err(Error::NullResult(_)) => Ok(None),
        Err(error) => Err(error),
        Ok(value) => {
            let len = unsafe { length(env.ptr.as_ptr(), value.ptr.as_ptr()) };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            let malformed = Error::InvalidAudioOutputHint;
            if !(1..=MAX_DECIMAL_UNITS as i32).contains(&len) {
                return Err(malformed);
            }
            let mut units = [0_u16; MAX_DECIMAL_UNITS];
            unsafe {
                region(
                    env.ptr.as_ptr(),
                    value.ptr.as_ptr(),
                    0,
                    len,
                    units.as_mut_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            parse_hint(&units[..len as usize])
                .map(Some)
                .ok_or(malformed)
        }
    }
}

fn parse_hint(units: &[u16]) -> Option<NonZeroU32> {
    if units.is_empty() || units.len() > MAX_DECIMAL_UNITS {
        return None;
    }
    let positive = units.iter().try_fold(0_i32, |value, &unit| {
        let digit = unit.checked_sub(u16::from(b'0')).filter(|n| *n <= 9)?;
        value.checked_mul(10)?.checked_add(i32::from(digit))
    })?;
    NonZeroU32::new(positive as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_positive_decimal_values_in_android_signed_int_range() {
        for (s, expected) in [
            ("48000", Some(48_000)),
            ("192", Some(192)),
            ("2147483647", Some(i32::MAX as u32)),
            ("0", None),
            ("", None),
            ("-1", None),
            ("+1", None),
            (" 48", None),
            ("４", None),
            ("2147483648", None),
            ("00000000001", None),
        ] {
            let units: Vec<_> = s.encode_utf16().collect();
            assert_eq!(parse_hint(&units).map(NonZeroU32::get), expected, "{s}");
        }
    }
}
