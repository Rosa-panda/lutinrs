//! Read-only Direct Boot state for an app-owned Context.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, intent::new_key};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

/// The Context's storage scope and the framework's current user-unlock state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppDirectBootState {
    /// True even after user unlock if this Context targets device-protected storage.
    pub device_protected_context: bool,
    /// Whether credential-protected storage is available for this Context's
    /// user, or None if Android did not provide a UserManager service.
    /// This is not the current screen or keyguard lock state.
    pub user_unlocked: Option<bool>,
}

impl Env<'_> {
    /// Read app storage scope and Direct Boot state without touching files.
    /// These are sequential reads, not an unlock notification or a guarantee
    /// that subsequent file I/O will succeed. No state is changed.
    ///
    /// # Safety
    /// `context` is a live strong Context for the calling app and user,
    /// usable on this JNI thread until the call returns.
    pub unsafe fn app_direct_boot_state(
        &self, context: NonNull<c_void>,
    ) -> Result<AppDirectBootState, Error> {
        let class = self.find_class(c"android/content/Context")?;
        if !unsafe { class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let scope = method_id(self, &class, c"isDeviceProtectedStorage", c"()Z",
            "Context.isDeviceProtectedStorage")?;
        let service = method_id(self, &class, c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;", "Context.getSystemService")?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI entry signatures from the live thread's table.
        let (boolean, call, delete) = unsafe { (
            addr_of!((*table).call_boolean_method_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact no-argument boolean getter on the checked Context.
        let device_protected_context = unsafe {
            boolean(self.ptr.as_ptr(), context.as_ptr(), scope.as_ptr(), ptr::null())
        } != 0;
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let key = new_key(self, "user")?;
        let arguments = [JValue { object: key.ptr.as_ptr() }];
        // SAFETY: checked Context; one live Java String matching the signature.
        let raw = unsafe {
            call(self.ptr.as_ptr(), context.as_ptr(), service.as_ptr(), arguments.as_ptr())
        };
        let manager = match self.owned_ref(raw, delete, "Context.getSystemService(user)") {
            Ok(manager) => manager,
            Err(Error::NullResult(_)) => return Ok(AppDirectBootState {
                device_protected_context, user_unlocked: None,
            }),
            Err(error) => return Err(error),
        };
        let manager_class = self.find_class(c"android/os/UserManager")?;
        if !unsafe { manager_class.is_instance(manager.ptr) }? {
            return Err(Error::UnexpectedJavaType("UserManager"));
        }
        let unlocked = method_id(self, &manager_class, c"isUserUnlocked", c"()Z",
            "UserManager.isUserUnlocked")?;
        // SAFETY: exact no-argument boolean getter on the checked UserManager.
        let value = unsafe {
            boolean(self.ptr.as_ptr(), manager.ptr.as_ptr(), unlocked.as_ptr(), ptr::null())
        } != 0;
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(AppDirectBootState { device_protected_context, user_unlocked: Some(value) })
    }
}
