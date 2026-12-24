//! Read-only query for the calling app's Android dialer role.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{calls::method_id, intent::new_key};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// The calling app's current ROLE_DIALER state, not its eligibility,
/// permission status, or the identity of any other role holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppDialerRoleState {
    UnsupportedApi,
    ServiceUnavailable,
    RoleUnavailable,
    NotHeld,
    Held,
}

impl Env<'_> {
    /// Query the public API 29+ RoleManager for this app only. Does not
    /// request or change a role, start an Activity or initiate a call.
    /// The returned state is a momentary platform observation.
    ///
    /// # Safety
    /// `context` must be a live strong reference in the current JNI frame
    /// and VM, with the calling app's own Context and user. Do not pass
    /// a context created for another package or user.
    pub unsafe fn app_dialer_role_state(
        &self,
        context: NonNull<c_void>,
    ) -> Result<AppDialerRoleState, Error> {
        let class = self.find_class(c"android/content/Context")?;
        if !unsafe { class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        if self.android_api_level()? < 29 {
            return Ok(AppDialerRoleState::UnsupportedApi);
        }
        let manager_class = self.find_class(c"android/app/role/RoleManager")?;
        let get = method_id(
            self,
            &class,
            c"getSystemService",
            c"(Ljava/lang/Class;)Ljava/lang/Object;",
            "Context.getSystemService(Class) for RoleManager",
        )?;
        let table = self.ready_table()?;
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let argument = JValue {
            object: manager_class.0.ptr.as_ptr(),
        };
        // SAFETY: live, typed Context and java.lang.Class reference.
        let result = unsafe { call(self.ptr.as_ptr(), context.as_ptr(), get.as_ptr(), &argument) };
        if result.is_null() {
            return if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(AppDialerRoleState::ServiceUnavailable)
            };
        }
        let manager = self.owned_ref(result, delete, "RoleManager service")?;
        if !unsafe { manager_class.is_instance(manager.ptr) }? {
            return Err(Error::UnexpectedJavaType("RoleManager"));
        }
        let role = new_key(self, "android.app.role.DIALER")?;
        if !role_state(
            self,
            &manager_class,
            &manager,
            &role,
            c"isRoleAvailable",
            "RoleManager.isRoleAvailable",
        )? {
            return Ok(AppDialerRoleState::RoleUnavailable);
        }
        let held = role_state(
            self,
            &manager_class,
            &manager,
            &role,
            c"isRoleHeld",
            "RoleManager.isRoleHeld",
        )?;
        Ok(if held {
            AppDialerRoleState::Held
        } else {
            AppDialerRoleState::NotHeld
        })
    }
}

fn role_state(
    env: &Env<'_>,
    class: &LocalClass<'_, '_>,
    manager: &OwnedRef<'_, '_>,
    role: &OwnedRef<'_, '_>,
    method: &CStr,
    operation: &'static str,
) -> Result<bool, Error> {
    let id = method_id(env, class, method, c"(Ljava/lang/String;)Z", operation)?;
    let table = env.ready_table()?;
    let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
        .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
    let argument = JValue {
        object: role.ptr.as_ptr(),
    };
    // SAFETY: role method descriptor was checked against the real, live
    // RoleManager object. The input is one live java.lang.String.
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            manager.ptr.as_ptr(),
            id.as_ptr(),
            &argument,
        )
    };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(value != 0)
    }
}
