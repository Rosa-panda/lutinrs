//! Ordinary app-local theme preferences, without changing device-wide settings.
use super::super::{Env, Error, JValue, OwnedRef};
use super::{calls::method_id, intent::new_key, MainThread};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppNightPreference {
    Light = 1, // MODE_NIGHT_NO
    Dark = 2,  // MODE_NIGHT_YES
}
unsafe fn ui_mode_manager<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/content/Context")?;
    let id = method_id(
        env,
        &class,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
        "Context.getSystemService",
    )?;
    let name = new_key(env, "uimode")?;
    let args = [JValue {
        object: name.ptr.as_ptr(),
    }];
    let table = env.ready_table()?;
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: Android Context contract provides UiModeManager for this service.
    env.owned_ref(
        unsafe {
            call(
                env.ptr.as_ptr(),
                context.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "UiModeManager service",
    )
}
impl MainThread<'_, '_> {
    /// Persist a normal app-only light/dark choice in response to explicit
    /// user preference (API31+). Android may recreate Activity. This is
    /// not a global night mode change, nor a "follow system" reset.
    /// # Safety
    /// context is a live app-owned Context in this JNI frame.
    pub unsafe fn set_app_night_preference(
        &self,
        context: NonNull<c_void>,
        mode: AppNightPreference,
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? < 31 {
            return Ok(false);
        }
        let manager = unsafe { ui_mode_manager(env, context) }?;
        let class = env.find_class(c"android/app/UiModeManager")?;
        let id = method_id(
            env,
            &class,
            c"setApplicationNightMode",
            c"(I)V",
            "UiModeManager.setApplicationNightMode",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue { int: mode as i32 }];
        // SAFETY: exact app-only mode setter; enum deliberately offers no
        // location-/sensor-dependent automatic mode or global settings actions.
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(true)
        }
    }
}
impl Env<'_> {
    /// Read Android's color-contrast preference for accessible app design.
    /// API34+ reports a platform value between -1 and 1. No observation,
    /// listener, telemetry, or modification of the user preference.
    /// # Safety
    /// context is a live app-owned Context in this JNI frame.
    pub unsafe fn app_color_contrast(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<f32>, Error> {
        if self.android_api_level()? < 34 {
            return Ok(None);
        }
        let manager = unsafe { ui_mode_manager(self, context) }?;
        let class = self.find_class(c"android/app/UiModeManager")?;
        let id = method_id(
            self,
            &class,
            c"getContrast",
            c"()F",
            "UiModeManager.getContrast",
        )?;
        let table = self.ready_table()?;
        let call = unsafe { addr_of!((*table).call_float_method_a).read() }
            .ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        // SAFETY: live manager and exact no-argument float getter.
        let result = unsafe {
            call(
                self.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(Some(result))
        }
    }
}
