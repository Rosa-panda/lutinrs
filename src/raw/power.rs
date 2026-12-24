//! Read-only power and thermal hints for voluntary app workload reduction.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, intent::new_key};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

/// Preserve future Android status values rather than mapping them to "none".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThermalStatus {
    None,
    Light,
    Moderate,
    Severe,
    Critical,
    Emergency,
    Shutdown,
    Unknown(i32),
}
impl From<i32> for ThermalStatus {
    fn from(value: i32) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Light,
            2 => Self::Moderate,
            3 => Self::Severe,
            4 => Self::Critical,
            5 => Self::Emergency,
            6 => Self::Shutdown,
            value => Self::Unknown(value),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppPowerInfo {
    pub power_save_mode: bool,
    /// Not available on SDK levels below 29. Thermal throttling status
    /// is a coarse workload hint, not a temperature or private sensor reading.
    pub thermal_status: Option<ThermalStatus>,
}
impl Env<'_> {
    /// Read normal PowerManager workload hints. No wakelock, device
    /// administration, optimization exemption, service, or listener is used.
    /// # Safety
    /// context must be a live app-owned Android Context in this thread/VM
    /// adhering to the Android Context service contract.
    pub unsafe fn app_power_info(&self, context: NonNull<c_void>) -> Result<AppPowerInfo, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        let service = method_id(
            self,
            &context_class,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            "Context.getSystemService",
        )?;
        let name = new_key(self, "power")?;
        let class = self.find_class(c"android/os/PowerManager")?;
        let table = self.ready_table()?;
        // SAFETY: exact typed JNI slots.
        let (call, delete, boolean) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
                addr_of!((*table).call_boolean_method_a).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue {
            object: name.ptr.as_ptr(),
        }];
        // SAFETY: caller supplies live Context; Android service "power"
        // returns PowerManager, with null/exception propagated.
        let manager = self.owned_ref(
            unsafe {
                call(
                    self.ptr.as_ptr(),
                    context.as_ptr(),
                    service.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "PowerManager service",
        )?;
        let saver = method_id(
            self,
            &class,
            c"isPowerSaveMode",
            c"()Z",
            "PowerManager.isPowerSaveMode",
        )?;
        // SAFETY: exact no-argument boolean method on live PowerManager.
        let power_save_mode = unsafe {
            boolean(
                self.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                saver.as_ptr(),
                core::ptr::null(),
            )
        } != 0;
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let thermal_status = if self.android_api_level()? >= 29 {
            let id = method_id(
                self,
                &class,
                c"getCurrentThermalStatus",
                c"()I",
                "PowerManager.getCurrentThermalStatus",
            )?;
            // SAFETY: exact CallIntMethodA slot.
            let int = unsafe { addr_of!((*table).call_int_method_a).read() }
                .ok_or(Error::MissingFunction("CallIntMethodA"))?;
            // SAFETY: exact no-argument int method on live PowerManager.
            let status = unsafe {
                int(
                    self.ptr.as_ptr(),
                    manager.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            Some(status.into())
        } else {
            None
        };
        Ok(AppPowerInfo {
            power_save_mode,
            thermal_status,
        })
    }
}
