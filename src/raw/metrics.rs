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
