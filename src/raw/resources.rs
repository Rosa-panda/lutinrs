//! Localized and density-aware resource helpers on the supplied Android Context.
use super::super::{Env, Error, JValue, LocalClass};
use super::calls::{copy_string, method_id, object_no_args};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

impl Env<'_> {
    /// Return the current localized plain string for this Android resource ID.
    /// Java exceptions, including Resources.NotFoundException, remain pending.
    /// # Safety
    /// Context must be a live android.content.Context in this VM, valid
    /// on the current thread for the duration of this call.
    pub unsafe fn app_string_resource(
        &self,
        context: NonNull<c_void>,
        resource: i32,
    ) -> Result<String, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: exact live Context receiver and getString(int) declaration.
        unsafe { read_string_resource(self, context, &class, resource) }
    }

    /// Resolve a color resource through this Context's current theme.
    /// Return Android's original ARGB bits, not a reformatted RGB value.
    /// # Safety
    /// Context must be a live android.content.Context in this VM, valid
    /// on the current thread for the duration of this call.
    pub unsafe fn app_color_resource(
        &self,
        context: NonNull<c_void>,
        resource: i32,
    ) -> Result<u32, Error> {
        let class = self.find_class(c"android/content/Context")?;
        // SAFETY: getColor(int) on the live Context exists on every supported release.
        unsafe { read_int_resource(self, context, &class, c"getColor", resource) }
            .map(|value| value as u32)
    }

    /// Resolve a dimension resource as Android's rounded size in screen pixels.
    /// This is not dp, and does not guess the density or apply Rust rounding.
    /// # Safety
    /// Context must be a live android.content.Context in this VM, valid
    /// on the current thread for the duration of this call.
    pub unsafe fn app_dimension_pixels(
        &self,
        context: NonNull<c_void>,
        resource: i32,
    ) -> Result<i32, Error> {
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: known zero-arg Resources getter on the caller's Context.
        let resources = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getResources",
                c"()Landroid/content/res/Resources;",
                "Context.getResources",
            )
        }?;
        let class = self.find_class(c"android/content/res/Resources")?;
        // SAFETY: the local Resources object and known getDimensionPixelSize signature.
        unsafe {
            read_int_resource(
                self,
                resources.ptr,
                &class,
                c"getDimensionPixelSize",
                resource,
            )
        }
    }
}

/// The receiver must have a matching getString(int) Java declaration.
pub(crate) unsafe fn read_string_resource(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    resource: i32,
) -> Result<String, Error> {
    let id = method_id(
        env,
        class,
        c"getString",
        c"(I)Ljava/lang/String;",
        "resource string method ID",
    )?;
    let table = env.table()?;
    // SAFETY: exact stable CallObjectMethodA and DeleteLocalRef slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue { int: resource }];
    // SAFETY: receiver and descriptor provided by caller; one jint arg.
    let result = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            id.as_ptr(),
            args.as_ptr(),
        )
    };
    copy_string(env.owned_ref(result, delete, "getString")?)
}

/// The receiver must have the named matching int(int) Java declaration.
pub(crate) unsafe fn read_int_resource(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    getter: &CStr,
    resource: i32,
) -> Result<i32, Error> {
    let id = method_id(env, class, getter, c"(I)I", "integer resource method ID")?;
    let table = env.table()?;
    // SAFETY: slot 51 is CallIntMethodA.
    let call = unsafe { addr_of!((*table).call_int_method_a).read() }
        .ok_or(Error::MissingFunction("CallIntMethodA"))?;
    let args = [JValue { int: resource }];
    // SAFETY: receiver and exact descriptor supplied by the caller.
    let result = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            id.as_ptr(),
            args.as_ptr(),
        )
    };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(result)
    }
}
