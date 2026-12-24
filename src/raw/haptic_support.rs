//! Bounded read-only native haptic-effect support query.
use super::super::{Env, Error, JValue};
use super::calls::method_id;
use core::{ffi::c_void, ptr::{addr_of, NonNull}};

const EFFECT_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PredefinedHapticEffect {
    Click,
    DoubleClick,
    Tick,
    HeavyClick,
}
impl PredefinedHapticEffect {
    const fn raw(self) -> i32 {
        match self {
            Self::Click => 0,
            Self::DoubleClick => 1,
            Self::Tick => 2,
            Self::HeavyClick => 5,
        }
    }
}

/// Native hardware support, not Android's ability to use a fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HapticEffectSupport {
    NotReported,
    Supported,
    Unsupported,
    Unrecognized(i32),
}
impl HapticEffectSupport {
    fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::NotReported,
            1 => Self::Supported,
            2 => Self::Unsupported,
            other => Self::Unrecognized(other),
        }
    }

    pub const fn raw(self) -> i32 {
        match self {
            Self::NotReported => 0,
            Self::Supported => 1,
            Self::Unsupported => 2,
            Self::Unrecognized(value) => value,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HapticSupportError {
    EffectLimit,
    OutputTooShort,
    InvalidReplyLength,
    Jni(Error),
}
impl core::fmt::Display for HapticSupportError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { write!(f, "{self:?}") }
}
impl std::error::Error for HapticSupportError {}
impl From<Error> for HapticSupportError {
    fn from(error: Error) -> Self { Self::Jni(error) }
}

impl Env<'_> {
    /// Query up to eight entries from the exact supplied Vibrator (API 30+).
    /// Returns None on older Android. Results preserve order and duplicates.
    /// No vibration, permission request, or device selection is performed.
    /// Caller output is updated only after complete JNI validation.
    ///
    /// # Safety
    /// `vibrator` is a live strong reference provided to the calling app,
    /// usable on this thread and in this JNI frame through the call.
    pub unsafe fn app_haptic_effect_support(
        &self, vibrator: NonNull<c_void>, effects: &[PredefinedHapticEffect],
        output: &mut [HapticEffectSupport],
    ) -> Result<Option<usize>, HapticSupportError> {
        let count = effects.len();
        if count > EFFECT_LIMIT {
            return Err(HapticSupportError::EffectLimit);
        }
        if output.len() < count {
            return Err(HapticSupportError::OutputTooShort);
        }
        if self.android_api_level()? < 30 {
            return Ok(None);
        }
        let class = self.find_class(c"android/os/Vibrator")?;
        if !unsafe { class.is_instance(vibrator) }? {
            return Err(Error::UnexpectedJavaType("Vibrator").into());
        }
        if count == 0 {
            return Ok(Some(0));
        }
        let method = method_id(self, &class, c"areEffectsSupported", c"([I)[I",
            "Vibrator.areEffectsSupported")?;
        let table = self.ready_table()?;
        // SAFETY: each typed function pointer is read from its checked JNI slot.
        let (new, write, call, length, read, delete) = unsafe { (
            addr_of!((*table).new_int_array).read(),
            addr_of!((*table).set_int_array_region).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).get_array_length).read(),
            addr_of!((*table).get_int_array_region).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let new = new.ok_or(Error::MissingFunction("NewIntArray"))?;
        let write = write.ok_or(Error::MissingFunction("SetIntArrayRegion"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let read = read.ok_or(Error::MissingFunction("GetIntArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let mut values = [0_i32; EFFECT_LIMIT];
        for (value, effect) in values.iter_mut().zip(effects) {
            *value = effect.raw();
        }
        let n = count as i32;
        // SAFETY: count is positive and at most the fixed stack capacity.
        let query = self.owned_ref(unsafe { new(self.ptr.as_ptr(), n) }, delete, "NewIntArray")?;
        // SAFETY: owned int array and initialized input storage of at least n.
        unsafe { write(self.ptr.as_ptr(), query.ptr.as_ptr(), 0, n, values.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let args = [JValue { object: query.ptr.as_ptr() }];
        // SAFETY: checked Vibrator, strong int[] arg and exact ([I)[I method.
        let returned = self.owned_ref(unsafe {
            call(self.ptr.as_ptr(), vibrator.as_ptr(), method.as_ptr(), args.as_ptr())
        }, delete, "Vibrator.areEffectsSupported")?;
        // SAFETY: the declared return type is int[] and the local reference is live.
        let returned_length = unsafe { length(self.ptr.as_ptr(), returned.ptr.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if returned_length != n {
            return Err(HapticSupportError::InvalidReplyLength);
        }
        // SAFETY: exact resolved int[] return type, length matches n.
        unsafe { read(self.ptr.as_ptr(), returned.ptr.as_ptr(), 0, n, values.as_mut_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        for (slot, &raw) in output.iter_mut().zip(&values[..count]) {
            *slot = HapticEffectSupport::from_raw(raw);
        }
        Ok(Some(count))
    }
}

#[cfg(test)]
#[test]
fn native_haptic_support_distinguishes_no_from_not_reported() {
    use HapticEffectSupport::*;
    assert_eq!([0, 1, 2, -3, 8].map(HapticEffectSupport::from_raw),
        [NotReported, Supported, Unsupported, Unrecognized(-3), Unrecognized(8)]);
    assert_eq!([PredefinedHapticEffect::Click, PredefinedHapticEffect::DoubleClick,
        PredefinedHapticEffect::Tick, PredefinedHapticEffect::HeavyClick]
        .map(PredefinedHapticEffect::raw), [0, 1, 2, 5]);
}
