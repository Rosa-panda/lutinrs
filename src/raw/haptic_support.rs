//! Bounded read-only native haptic-effect support query.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, MainThread};
use core::{ffi::{c_void, CStr}, num::NonZeroU32, ptr::{addr_of, NonNull}};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PredefinedHapticPrimitive {
    Click,
    Thud,
    Spin,
    QuickRise,
    SlowRise,
    QuickFall,
    Tick,
    LowTick,
}
impl PredefinedHapticPrimitive {
    const fn raw(self) -> i32 {
        match self {
            Self::Click => 1,
            Self::Thud => 2,
            Self::Spin => 3,
            Self::QuickRise => 4,
            Self::SlowRise => 5,
            Self::QuickFall => 6,
            Self::Tick => 7,
            Self::LowTick => 8,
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
#[non_exhaustive]
pub enum HapticSupportError {
    EffectLimit,
    OutputTooShort,
    InvalidReplyLength,
    InvalidDuration,
    Jni(Error),
}
impl core::fmt::Display for HapticSupportError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::EffectLimit => f.write_str("Query at most 8 haptic effects or primitives per call"),
            Self::OutputTooShort => f.write_str("Pass an output slice with one slot per queried effect"),
            Self::InvalidReplyLength => f.write_str("Android returned a different number of answers than effects asked; treat support as unknown"),
            Self::InvalidDuration => f.write_str("Android returned a negative primitive duration; treat that primitive as unsupported"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for HapticSupportError {}
impl From<Error> for HapticSupportError {
    fn from(error: Error) -> Self { Self::Jni(error) }
}

impl Env<'_> {
    /// Query up to eight entries from the exact supplied Vibrator.
    /// Results preserve order and duplicates.
    /// No vibration, permission request, or device selection is performed.
    /// Caller output is updated only after complete JNI validation.
    ///
    /// # Safety
    /// `vibrator` is a live strong reference provided to the calling app,
    /// usable on this thread and in this JNI frame through the call.
    pub unsafe fn app_haptic_effect_support(
        &self, vibrator: NonNull<c_void>, effects: &[PredefinedHapticEffect],
        output: &mut [HapticEffectSupport],
    ) -> Result<usize, HapticSupportError> {
        let count = effects.len();
        check_haptic_bounds(count, output.len())?;
        let mut values = [0_i32; EFFECT_LIMIT];
        for (value, effect) in values.iter_mut().zip(effects) {
            *value = effect.raw();
        }
        let values = unsafe { self.haptic_int_query(
            vibrator, c"areEffectsSupported", values, count,
        ) }?;
        for (slot, &raw) in output.iter_mut().zip(&values[..count]) {
            *slot = HapticEffectSupport::from_raw(raw);
        }
        Ok(count)
    }

    /// Estimates of the selected native primitives in whole milliseconds.
    /// None per entry means Android reported zero (unsupported).
    /// Not a playback duration,
    /// completion notification or guarantee. No vibration occurs.
    ///
    /// # Safety
    /// `vibrator` is live and strong in this frame on this JNI thread.
    pub unsafe fn app_haptic_primitive_durations(
        &self, vibrator: NonNull<c_void>, primitives: &[PredefinedHapticPrimitive],
        output: &mut [Option<NonZeroU32>],
    ) -> Result<usize, HapticSupportError> {
        let count = primitives.len();
        check_haptic_bounds(count, output.len())?;
        let mut values = [0_i32; EFFECT_LIMIT];
        for (value, primitive) in values.iter_mut().zip(primitives) {
            *value = primitive.raw();
        }
        let values = unsafe { self.haptic_int_query(
            vibrator, c"getPrimitiveDurations", values, count,
        ) }?;
        copy_haptic_durations(&values[..count], output)?;
        Ok(count)
    }

    // Caller bounds count and supplies one of the SDK's ([I)[I queries.
    unsafe fn haptic_int_query(
        &self, vibrator: NonNull<c_void>, name: &CStr,
        mut values: [i32; EFFECT_LIMIT], count: usize,
    ) -> Result<[i32; EFFECT_LIMIT], HapticSupportError> {
        let class = self.find_class(c"android/os/Vibrator")?;
        if !unsafe { class.is_instance(vibrator) }? {
            return Err(Error::UnexpectedJavaType("Vibrator").into());
        }
        if count == 0 {
            return Ok(values);
        }
        let method = method_id(self, &class, name, c"([I)[I", "Vibrator int-array query")?;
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
        }, delete, "Vibrator int-array query")?;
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
        Ok(values)
    }
}

fn check_haptic_bounds(count: usize, output: usize) -> Result<(), HapticSupportError> {
    if count > EFFECT_LIMIT {
        return Err(HapticSupportError::EffectLimit);
    }
    if output < count {
        return Err(HapticSupportError::OutputTooShort);
    }
    Ok(())
}

fn copy_haptic_durations(raw: &[i32], output: &mut [Option<NonZeroU32>]) -> Result<(), HapticSupportError> {
    if raw.iter().any(|&value| value < 0) {
        return Err(HapticSupportError::InvalidDuration);
    }
    for (slot, &value) in output.iter_mut().zip(raw) {
        *slot = NonZeroU32::new(value as u32);
    }
    Ok(())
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

#[cfg(test)]
#[test]
fn primitive_duration_conversion_rejects_negatives_before_writing() {
    let guard = NonZeroU32::new(99);
    let mut output = [guard; 4];
    assert_eq!(copy_haptic_durations(&[15, 0, -3], &mut output), Err(HapticSupportError::InvalidDuration));
    assert_eq!(output, [guard; 4]);
    copy_haptic_durations(&[15, 0, i32::MAX], &mut output).unwrap();
    assert_eq!(output, [NonZeroU32::new(15), None, NonZeroU32::new(i32::MAX as u32), guard]);
    use PredefinedHapticPrimitive::*;
    assert_eq!([Click, Thud, Spin, QuickRise, SlowRise, QuickFall, Tick, LowTick]
        .map(PredefinedHapticPrimitive::raw), [1, 2, 3, 4, 5, 6, 7, 8]);
}

/// Semantic UI feedback requested from an app's own View.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewHapticFeedback {
    LongPress,
    ContextClick,
    Confirm,
    Reject,
    SegmentTick,
    SegmentFrequentTick,
}

impl ViewHapticFeedback {
    /// The HapticFeedbackConstants value (all exist on API 35).
    const fn platform(self) -> i32 {
        match self {
            Self::LongPress => 0,
            Self::ContextClick => 6,
            Self::Confirm => 16,
            Self::Reject => 17,
            Self::SegmentTick => 26,
            Self::SegmentFrequentTick => 27,
        }
    }
}

/// Android's report, not an observation of a physical actuator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewHapticOutcome {
    Accepted,
    NotPerformed,
}

impl MainThread<'_, '_> {
    /// Request semantic feedback for an explicit app UI interaction. Android
    /// decides how to render it. No flag overrides user or View settings.
    /// Never substitutes a different effect.
    /// # Safety
    /// Object is a live JNI reference in this main-thread frame; a View
    /// must belong to the app and be usable for the user interaction.
    pub unsafe fn perform_view_haptic_feedback(
        &self,
        view: NonNull<c_void>,
        effect: ViewHapticFeedback,
    ) -> Result<ViewHapticOutcome, Error> {
        let env = self.env();
        let value = effect.platform();
        let class = env.find_class(c"android/view/View")?;
        // SAFETY: caller provides a live same-frame object; type is checked.
        if !unsafe { class.is_instance(view) }? {
            return Err(Error::UnexpectedJavaType("View"));
        }
        let id = method_id(
            env,
            &class,
            c"performHapticFeedback",
            c"(I)Z",
            "View.performHapticFeedback",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact boolean JNI slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue { int: value }];
        // SAFETY: checked View and the exact one-argument public API.
        let accepted = unsafe { call(env.ptr.as_ptr(), view.as_ptr(), id.as_ptr(), args.as_ptr()) };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else if accepted != 0 {
            Ok(ViewHapticOutcome::Accepted)
        } else {
            Ok(ViewHapticOutcome::NotPerformed)
        }
    }
}
