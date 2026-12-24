//! Read progress from an app-provided Android WindowInsetsAnimation object.
use super::super::Error;
use super::{calls::method_id, MainThread};
use core::{ffi::{c_void, CStr}, ptr::{self, addr_of, NonNull}};
use std::time::Duration;

/// Current SDK values from the caller's exact WindowInsetsAnimation.
/// Progress applies to that animation, not a particular descendant's
/// possibly adjusted geometry or a physical display timestamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppWindowInsetsAnimation {
    pub type_mask: u32,
    pub duration: Option<Duration>,
    pub raw_fraction: f32,
    /// A custom Android interpolator can legitimately overshoot or undershoot.
    pub interpolated_fraction: f32,
}

impl AppWindowInsetsAnimation {
    fn checked(
        type_mask: i32,
        duration_millis: i64,
        raw_fraction: f32,
        interpolated_fraction: f32,
    ) -> Result<Self, Error> {
        if !raw_fraction.is_finite()
            || !(0.0..=1.0).contains(&raw_fraction)
            || !interpolated_fraction.is_finite()
        {
            return Err(Error::InvalidWindowInsetsAnimation);
        }
        let duration = match duration_millis {
            -1 => None,
            n if n >= 0 => Some(Duration::from_millis(n as u64)),
            _ => return Err(Error::InvalidWindowInsetsAnimation),
        };
        Ok(Self {
            type_mask: type_mask as u32,
            duration,
            raw_fraction,
            interpolated_fraction,
        })
    }
}

impl MainThread<'_, '_> {
    /// Read one app view's incoming animation object, from API 30 onward.
    /// No callback is installed, no IME state is queried or changed, and
    /// no view-tree offset is computed from the global fraction.
    ///
    /// # Safety
    /// `animation` must be a live strong Java reference usable in the
    /// current app-owned main-thread JNI frame.
    pub unsafe fn app_window_insets_animation(
        &self,
        animation: NonNull<c_void>,
    ) -> Result<Option<AppWindowInsetsAnimation>, Error> {
        let env = self.env();
        if env.android_api_level()? < 30 {
            return Ok(None);
        }
        let class = env.find_class(c"android/view/WindowInsetsAnimation")?;
        if !unsafe { class.is_instance(animation) }? {
            return Err(Error::UnexpectedJavaType("WindowInsetsAnimation"));
        }
        let table = env.ready_table()?;
        // SAFETY: read the checked JNI slots without retaining the table.
        let (int, long, float) = unsafe { (
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).call_long_method_a).read(),
            addr_of!((*table).call_float_method_a).read(),
        ) };
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let long = long.ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let float = float.ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        let checked = || if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        };
        let type_method = method_id(env, &class, c"getTypeMask", c"()I", "WindowInsetsAnimation.getTypeMask")?;
        let duration_method = method_id(env, &class, c"getDurationMillis", c"()J", "WindowInsetsAnimation.getDurationMillis")?;
        let fraction = |name: &CStr| -> Result<f32, Error> {
            let method = method_id(env, &class, name, c"()F", "WindowInsetsAnimation progress")?;
            // SAFETY: exact no-argument float getter on the checked live object.
            let value = unsafe { float(env.ptr.as_ptr(), animation.as_ptr(), method.as_ptr(), ptr::null()) };
            checked()?;
            Ok(value)
        };
        // SAFETY: exact no-argument int and long getters on the checked object.
        let types = unsafe { int(env.ptr.as_ptr(), animation.as_ptr(), type_method.as_ptr(), ptr::null()) };
        checked()?;
        let millis = unsafe { long(env.ptr.as_ptr(), animation.as_ptr(), duration_method.as_ptr(), ptr::null()) };
        checked()?;
        let raw = fraction(c"getFraction")?;
        let interpolated = fraction(c"getInterpolatedFraction")?;
        AppWindowInsetsAnimation::checked(types, millis, raw, interpolated).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insets_animation_preserves_interpolator_overshoot_and_unknown_duration() {
        let value = AppWindowInsetsAnimation::checked(0x101, -1, 0.8, 1.25).unwrap();
        assert_eq!(value.type_mask, 0x101);
        assert_eq!(value.duration, None);
        assert_eq!(value.raw_fraction, 0.8);
        assert_eq!(value.interpolated_fraction, 1.25);
        let value = AppWindowInsetsAnimation::checked(0x20, 120, 0.2, -0.05).unwrap();
        assert_eq!(value.duration, Some(Duration::from_millis(120)));
        assert_eq!(value.interpolated_fraction, -0.05);
    }

    #[test]
    fn insets_animation_rejects_nonfinite_values_and_invalid_raw_progress() {
        use Error::InvalidWindowInsetsAnimation;
        for (time, raw, transformed) in [
            (-2, 0.3, 0.4), (1, -0.1, 0.2), (1, 1.1, 0.2),
            (1, f32::NAN, 0.2), (1, 0.5, f32::INFINITY),
        ] {
            assert_eq!(AppWindowInsetsAnimation::checked(1, time, raw, transformed), Err(InvalidWindowInsetsAnimation));
        }
    }
}
