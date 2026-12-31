//! Direct Boot context selection and read-only state for the owning app.
use super::super::{Env, Error, JValue, LocalInstance};
use super::{calls::{method_id, object_no_args}, intent::new_key, AppPreferences};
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

/// A scoped, app-owned Android Context aimed at device-protected storage.
pub struct DeviceProtectedAppContext<'env, 'thread>(LocalInstance<'env, 'thread>);

impl<'env, 'thread> DeviceProtectedAppContext<'env, 'thread> {
    pub fn as_raw(&self) -> NonNull<c_void> { self.0.0.ptr }

    /// Open MODE_PRIVATE preferences in this exact device-protected
    /// Context. An equal name in the ordinary credential-protected
    /// Context is a different file. No lookup or fallback is attempted in it.
    pub fn preferences(&self, name: &str) -> Result<AppPreferences<'env, 'thread>, Error> {
        // SAFETY: this type only contains a live local app-owned Context
        // returned by the checked device-protected factory on this thread.
        unsafe { self.0.0.env.app_preferences(self.as_raw(), name) }
    }

    pub fn into_instance(self) -> LocalInstance<'env, 'thread> { self.0 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceProtectedContextError { Bridge(Error), UnexpectedStorageScope }

impl From<Error> for DeviceProtectedContextError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for DeviceProtectedContextError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::UnexpectedStorageScope => f.write_str("Android did not return a device-protected Context"),
        }
    }
}
impl std::error::Error for DeviceProtectedContextError {}

impl<'thread> Env<'thread> {
    /// Get a frame-local device-protected Context. This does not mutate the
    /// original Context, copy files or change user unlock state. Only use it
    /// for this app's data meant to be available before unlock. Android added
    /// this in API 24 and the library floor is API 26, so the result is always
    /// `Some` on a supported device (the `Option` is kept for source
    /// compatibility).
    ///
    /// # Safety
    /// Supply this app's live Context for its own Android user in this JNI frame.
    pub unsafe fn app_device_protected_context(
        &self, context: NonNull<c_void>,
    ) -> Result<Option<DeviceProtectedAppContext<'_, 'thread>>, DeviceProtectedContextError> {
        let class = self.find_class(c"android/content/Context")?;
        if !unsafe { class.is_instance(context) }? { return Err(Error::UnexpectedJavaType("Context").into()); }
        // SAFETY: checked own Context and exact public SDK method.
        let protected = unsafe { object_no_args(self, context, &class, c"createDeviceProtectedStorageContext",
            c"()Landroid/content/Context;", "Context.createDeviceProtectedStorageContext") }?;
        let scope = method_id(self, &class, c"isDeviceProtectedStorage", c"()Z",
            "Context.isDeviceProtectedStorage")?;
        let table = self.ready_table()?;
        let boolean = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        // SAFETY: framework method returned a live Context of the same app/user.
        let actual = unsafe { boolean(self.ptr.as_ptr(), protected.ptr.as_ptr(), scope.as_ptr(), ptr::null()) };
        if self.exception_pending()? { return Err(Error::PendingException.into()); }
        if actual == 0 { return Err(DeviceProtectedContextError::UnexpectedStorageScope); }
        Ok(Some(DeviceProtectedAppContext(LocalInstance(protected))))
    }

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
