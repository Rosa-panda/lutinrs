//! Density-aware resource metrics from the actual app Context.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{
    app_info::{field_id, int_field},
    calls::object_no_args,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

/// Snapshot of resource metrics, not a guarantee of actual window bounds.
/// Refresh after Android changes the Context's configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResourceMetrics {
    pub density_dpi: i32,
    pub density: f32,
    pub width_pixels: i32,
    pub height_pixels: i32,
}

impl ResourceMetrics {
    /// Convert density-independent pixels locally using this density snapshot.
    /// This exactly uses the linear DIP factor, not the nonlinear SP scale.
    pub fn dp_to_px(&self, dp: f32) -> f32 {
        dp * self.density
    }
}

impl<'thread> Env<'thread> {
    /// Read resource metrics for the supplied Context. Values are separate
    /// reads, not an atomic window-metrics snapshot.
    /// # Safety
    /// Context must be a live app Context in this VM usable on the current
    /// thread through this call.
    pub unsafe fn app_resource_metrics(
        &self,
        context: NonNull<c_void>,
    ) -> Result<ResourceMetrics, Error> {
        // SAFETY: caller guarantees the supplied live Context.
        let metrics = unsafe { get_metrics(self, context) }?;
        let class = self.find_class(c"android/util/DisplayMetrics")?;
        // SAFETY: the returned DisplayMetrics and declared fields match.
        let (density_dpi, width_pixels, height_pixels, density) = unsafe {
            (
                int_field(self, metrics.ptr, &class, c"densityDpi")?,
                int_field(self, metrics.ptr, &class, c"widthPixels")?,
                int_field(self, metrics.ptr, &class, c"heightPixels")?,
                float_field(self, metrics.ptr, &class, c"density")?,
            )
        };
        Ok(ResourceMetrics {
            density_dpi,
            density,
            width_pixels,
            height_pixels,
        })
    }

    /// Convert SP through Android's TypedValue.applyDimension and current
    /// resource metrics, including the platform's nonlinear font scaling
    /// when present. Do not approximate this as sp * scaledDensity.
    /// # Safety
    /// Context must be a live app Context in this VM usable on the current
    /// thread through this call.
    pub unsafe fn app_sp_to_px(&self, context: NonNull<c_void>, sp: f32) -> Result<f32, Error> {
        // SAFETY: caller guarantees the supplied live Context.
        let metrics = unsafe { get_metrics(self, context) }?;
        self.apply_sp_to_px(&metrics, sp)
    }

    // The same metrics object supplies both Android's nonlinear SP
    // conversion and the logical DIP density. No cached configuration or
    // independent resource lookup is used for the ratio.
    #[cfg(all(feature = "ui", target_os = "android"))]
    pub(crate) unsafe fn app_sp_to_dp(
        &self, context: NonNull<c_void>, sp: f32,
    ) -> Result<Option<f32>, Error> {
        if !valid_text_dimension(sp) {
            return Ok(None);
        }
        // SAFETY: same live Context precondition as app_sp_to_px.
        let metrics = unsafe { get_metrics(self, context) }?;
        let class = self.find_class(c"android/util/DisplayMetrics")?;
        // SAFETY: the exact DisplayMetrics instance and public float field.
        let density = unsafe { float_field(self, metrics.ptr, &class, c"density") }?;
        if !density.is_finite() || density <= 0.0 {
            return Ok(None);
        }
        let pixels = self.apply_sp_to_px(&metrics, sp)?;
        Ok(text_pixels_to_dp(pixels, density))
    }

    fn apply_sp_to_px(
        &self, metrics: &OwnedRef<'_, '_>, sp: f32,
    ) -> Result<f32, Error> {
        let class = self.find_class(c"android/util/TypedValue")?;
        let table = self.ready_table()?;
        // SAFETY: slots 113 and 137 for static method ID and typed float call.
        let (get, call) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_float_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticFloatMethodA"))?;
        // SAFETY: exact public TypedValue.applyDimension descriptor.
        let id = unsafe {
            get(
                self.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"applyDimension".as_ptr(),
                c"(IFLandroid/util/DisplayMetrics;)F".as_ptr(),
            )
        };
        let id = self.checked_pointer(id, "TypedValue.applyDimension")?;
        let args = [
            JValue { int: 2 }, // TypedValue.COMPLEX_UNIT_SP
            JValue { float: sp },
            JValue {
                object: metrics.ptr.as_ptr(),
            },
        ];
        // SAFETY: exact matching argument types and live class/metrics references.
        let result = unsafe {
            call(
                self.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if self.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(result)
        }
    }
}

#[cfg(any(test, all(feature = "ui", target_os = "android")))]
fn valid_text_dimension(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

#[cfg(any(test, all(feature = "ui", target_os = "android")))]
fn text_pixels_to_dp(pixels: f32, density: f32) -> Option<f32> {
    if !valid_text_dimension(pixels) || !density.is_finite() || density <= 0.0 {
        return None;
    }
    let dp = pixels / density;
    valid_text_dimension(dp).then_some(dp)
}

#[cfg(test)]
#[test]
fn text_dp_preserves_platform_conversion_and_rejects_invalid_ratios() {
    // Synthetic nonlinear platform results: do not reconstruct them from
    // the fontScale setting or the nominal size.
    assert_eq!(text_pixels_to_dp(32.0, 2.0), Some(16.0));
    assert_eq!(text_pixels_to_dp(80.0, 2.0), Some(40.0));
    assert_eq!(text_pixels_to_dp(0.0, 2.0), Some(0.0));
    assert_eq!(text_pixels_to_dp(1.25, 1.25), Some(1.0));
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        assert!(!valid_text_dimension(bad));
        assert_eq!(text_pixels_to_dp(bad, 2.0), None);
        assert_eq!(text_pixels_to_dp(1.0, bad), None);
    }
    assert!(valid_text_dimension(0.0));
    assert!(valid_text_dimension(16.0));
    assert_eq!(text_pixels_to_dp(1.0, 0.0), None);
    assert_eq!(text_pixels_to_dp(f32::MAX, f32::MIN_POSITIVE), None);
}

/// Caller supplies a live Android Context.
unsafe fn get_metrics<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let context_class = env.find_class(c"android/content/Context")?;
    // SAFETY: public exact zero-argument Context getter.
    let resources = unsafe {
        object_no_args(
            env,
            context,
            &context_class,
            c"getResources",
            c"()Landroid/content/res/Resources;",
            "Context.getResources",
        )
    }?;
    let resource_class = env.find_class(c"android/content/res/Resources")?;
    // SAFETY: correct live Resources object and exact result type.
    unsafe {
        object_no_args(
            env,
            resources.ptr,
            &resource_class,
            c"getDisplayMetrics",
            c"()Landroid/util/DisplayMetrics;",
            "Resources.getDisplayMetrics",
        )
    }
}

pub(super) unsafe fn float_field(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &core::ffi::CStr,
) -> Result<f32, Error> {
    let id = field_id(env, class, name, c"F")?;
    let table = env.ready_table()?;
    // SAFETY: GetFloatField slot 102 matches the exact JNI type.
    let get = unsafe { addr_of!((*table).get_float_field).read() }
        .ok_or(Error::MissingFunction("GetFloatField"))?;
    // SAFETY: receiver and exact float field supplied by caller.
    let value = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr()) };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(value)
    }
}
