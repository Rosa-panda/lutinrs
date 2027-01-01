//! Character mapping for one already-delivered app KeyEvent.
use super::calls::method_id;
use super::super::{Env, Error, JValue};
use core::{ffi::c_void, ptr::{addr_of, NonNull}};

/// Android's KeyCharacterMap result for the supplied hardware-key event.
/// A dead accent is not committed text and is intentionally not combined here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppKeyCharacter {
    Unmapped,
    Character(char),
    DeadAccent(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppKeyCharacterError {
    Jni(Error),
    InvalidScalar,
    UnsupportedCompositionOperand,
}

impl From<Error> for AppKeyCharacterError {
    fn from(error: Error) -> Self { Self::Jni(error) }
}

impl core::fmt::Display for AppKeyCharacterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::InvalidScalar => f.write_str("Android key mapping did not return a Unicode scalar"),
            Self::UnsupportedCompositionOperand => f.write_str("dead-key composition requires nonzero BMP scalars"),
        }
    }
}

impl std::error::Error for AppKeyCharacterError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Jni(error) => Some(error),
            Self::InvalidScalar | Self::UnsupportedCompositionOperand => None,
        }
    }
}

fn decode(raw: i32) -> Result<AppKeyCharacter, AppKeyCharacterError> {
    // Android KeyCharacterMap.COMBINING_ACCENT and COMBINING_ACCENT_MASK.
    const ACCENT: u32 = 0x8000_0000;
    let bits = raw as u32;
    if bits == 0 {
        return Ok(AppKeyCharacter::Unmapped);
    }
    let scalar = bits & !ACCENT;
    let character = char::from_u32(scalar).filter(|&c| c != '\0')
        .ok_or(AppKeyCharacterError::InvalidScalar)?;
    Ok(if bits & ACCENT != 0 {
        AppKeyCharacter::DeadAccent(character)
    } else {
        AppKeyCharacter::Character(character)
    })
}

fn composition_operand(character: char) -> Result<i32, AppKeyCharacterError> {
    let value = character as u32;
    // AOSP KeyCharacterMap packs the operands into a cache key and puts the
    // base in one UTF-16 code unit. Reject outside that domain before JNI.
    if !(1..=0xffff).contains(&value) {
        return Err(AppKeyCharacterError::UnsupportedCompositionOperand);
    }
    Ok(value as i32)
}

impl Env<'_> {
    /// Ask Android to combine one dead accent with one base character.
    /// No combination returns None; the caller decides how to keep the
    /// original inputs. This is not IME or multi-character normalization.
    /// Null and supplementary characters are rejected before JNI because
    /// the platform's historical implementation packs UTF-16 code units.
    pub fn compose_app_dead_key(
        &self,
        accent: char,
        base: char,
    ) -> Result<Option<char>, AppKeyCharacterError> {
        let accent = composition_operand(accent)?;
        let base = composition_operand(base)?;
        let class = self.find_class(c"android/view/KeyCharacterMap")?;
        let table = self.ready_table()?;
        // SAFETY: JNI slot layouts are checked against NDK headers.
        let (get, call) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_int_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticIntMethodA"))?;
        let raw_class = class.0.ptr.as_ptr();
        // SAFETY: exact SDK static method on the frame-local class.
        let id = unsafe {
            get(self.ptr.as_ptr(), raw_class, c"getDeadChar".as_ptr(), c"(II)I".as_ptr())
        };
        let id = self.checked_pointer(id, "KeyCharacterMap.getDeadChar")?;
        let args = [JValue { int: accent }, JValue { int: base }];
        // SAFETY: the two JNI integers match the verified method descriptor.
        let result = unsafe { call(self.ptr.as_ptr(), raw_class, id.as_ptr(), args.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if result == 0 {
            return Ok(None);
        }
        char::from_u32(result as u32).map(Some).ok_or(AppKeyCharacterError::InvalidScalar)
    }

    /// Map one KeyEvent already delivered to this app. None uses the
    /// event's recorded meta state; Some uses exactly the supplied mask.
    /// This does not attach a listener, log events, compose IME text, or
    /// consume the event. Callers decide which key actions they accept.
    ///
    /// # Safety
    /// The caller supplies an app-owned live JNI strong reference usable
    /// in the current frame, and prevents recycling during the call.
    pub unsafe fn app_key_character(
        &self,
        event: NonNull<c_void>,
        meta_state: Option<i32>,
    ) -> Result<AppKeyCharacter, AppKeyCharacterError> {
        let class = self.find_class(c"android/view/KeyEvent")?;
        // SAFETY: current app frame and live reference required by caller.
        if !unsafe { class.is_instance(event)? } {
            return Err(Error::UnexpectedJavaType("KeyEvent").into());
        }
        let signature = if meta_state.is_some() { c"(I)I" } else { c"()I" };
        let id = method_id(self, &class, c"getUnicodeChar", signature, "KeyEvent.getUnicodeChar")?;
        let args = meta_state.map(|value| JValue { int: value });
        let args = args.as_ref().map_or(core::ptr::null(), core::ptr::from_ref);
        let table = self.ready_table()?;
        // SAFETY: fixed GetUnicodeChar overload selected by the argument
        // shape. No argument slot is borrowed past the synchronous call.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: validated instance and method ID, arguments match JNI ABI.
        let bits = unsafe { call(self.ptr.as_ptr(), event.as_ptr(), id.as_ptr(), args) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        decode(bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_key_operands_never_alias_android_cache_words() {
        assert_eq!(composition_operand('e'), Ok(101));
        assert_eq!(composition_operand('\u{fffd}'), Ok(0xfffd));
        for invalid in ['\0', '😀'] {
            assert_eq!(composition_operand(invalid), Err(AppKeyCharacterError::UnsupportedCompositionOperand));
        }
    }

    #[test]
    fn distinguishes_unmapped_scalar_and_uncommitted_dead_accent() {
        use AppKeyCharacter::*;
        assert_eq!(decode(0), Ok(Unmapped));
        assert_eq!(decode(0x1f600), Ok(Character('😀')));
        assert_eq!(decode(0x8000_0060_u32 as i32), Ok(DeadAccent('`')));
        for malformed in [0x8000_0000_u32, 0xd800, 0x11_0000, 0x8000_dfff] {
            assert_eq!(decode(malformed as i32), Err(AppKeyCharacterError::InvalidScalar));
        }
    }
}
