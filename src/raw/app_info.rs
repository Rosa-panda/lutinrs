//! Owned metadata about the supplied app Context, not a package inventory.
use super::super::{Env, Error, JValue, LocalClass, LocalInstance};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub package_name: String,
    pub version_name: Option<String>,
    pub version_code: i64,
    pub target_sdk: i32,
    /// Built for debugging, like a package from `cargo lutinrs apk` without `--release`.
    pub debuggable: bool,
}

impl<'thread> Env<'thread> {
    /// Resolve the current app's actual Application object without retaining
    /// the supplied Activity. No fallback to a screen-scoped Context.
    /// A missing application is reported as None.
    ///
    /// # Safety
    /// The reference is the calling app's live Context, valid in this JNI
    /// frame and on this thread through the call.
    pub unsafe fn app_process_application(
        &self, context: NonNull<c_void>,
    ) -> Result<Option<LocalInstance<'_, 'thread>>, Error> {
        let class = self.find_class(c"android/content/Context")?;
        if !unsafe { class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let application = match unsafe {
            object_no_args(self, context, &class, c"getApplicationContext",
                c"()Landroid/content/Context;", "Context.getApplicationContext")
        } {
            Ok(application) => application,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let application_class = self.find_class(c"android/app/Application")?;
        if !unsafe { application_class.is_instance(application.ptr) }? {
            return Err(Error::UnexpectedJavaType("Application"));
        }
        Ok(Some(LocalInstance(application)))
    }


    /// Query the supplied app Context's own package, version and target SDK.
    /// No package enumeration or visibility permission is used. API 26/27
    /// read the legacy int version code; API 28+ reads the full long value.
    ///
    /// # Safety
    /// Context must be a live android.content.Context for this app, in the
    /// same VM and usable on the current thread throughout this call.
    pub unsafe fn app_info(&self, context: NonNull<c_void>) -> Result<AppInfo, Error> {
        // SAFETY: caller guarantees the live app Context.
        let package_name = unsafe { self.app_package_name(context) }?;
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: known public Context getter returns ApplicationInfo.
        let application = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getApplicationInfo",
                c"()Landroid/content/pm/ApplicationInfo;",
                "Context.getApplicationInfo",
            )
        }?;
        let application_class = self.find_class(c"android/content/pm/ApplicationInfo")?;
        // SAFETY: application is the exact type and targetSdkVersion is an int.
        let target_sdk = unsafe {
            int_field(
                self,
                application.ptr,
                &application_class,
                c"targetSdkVersion",
            )
        }?;
        // SAFETY: as above; `flags` is an int, FLAG_DEBUGGABLE is 2.
        let flags = unsafe { int_field(self, application.ptr, &application_class, c"flags") }?;
        // SAFETY: known public Context getter returns PackageManager.
        let manager = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getPackageManager",
                c"()Landroid/content/pm/PackageManager;",
                "Context.getPackageManager",
            )
        }?;
        let manager_class = self.find_class(c"android/content/pm/PackageManager")?;
        // The stable int flags overload works with flags=0 on the API 26+
        // floor, including API 33+. Only query the Context's own package.
        let id = method_id(
            self,
            &manager_class,
            c"getPackageInfo",
            c"(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            "PackageManager.getPackageInfo",
        )?;
        let key = new_key(self, &package_name)?;
        let table = self.ready_table()?;
        // SAFETY: exact CallObjectMethodA and DeleteLocalRef slots.
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { int: 0 },
        ];
        // SAFETY: exact PackageManager declaration and live matching args.
        let info = unsafe {
            call(
                self.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let info = self.owned_ref(info, delete, "PackageManager.getPackageInfo")?;
        let info_class = self.find_class(c"android/content/pm/PackageInfo")?;
        // SAFETY: PackageInfo.versionName is a nullable String field.
        let version_name = unsafe { string_field(self, info.ptr, &info_class, c"versionName") }?;
        // SAFETY: PackageInfo and its class match.
        let version_code =
            unsafe { version_code(self, info.ptr, &info_class, self.android_api_level()?) }?;
        Ok(AppInfo {
            package_name,
            version_name,
            version_code,
            target_sdk,
            debuggable: flags & 2 != 0,
        })
    }
}

pub(super) fn field_id(
    env: &Env<'_>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    signature: &CStr,
) -> Result<NonNull<c_void>, Error> {
    let table = env.ready_table()?;
    // SAFETY: JNI GetFieldID at slot 94.
    let get = unsafe { addr_of!((*table).get_field_id).read() }
        .ok_or(Error::MissingFunction("GetFieldID"))?;
    // SAFETY: private callers supply a live class and exact field signature.
    let id = unsafe {
        get(
            env.ptr.as_ptr(),
            class.0.ptr.as_ptr(),
            name.as_ptr(),
            signature.as_ptr(),
        )
    };
    env.checked_pointer(id, "GetFieldID")
}

pub(super) unsafe fn int_field(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
) -> Result<i32, Error> {
    let id = field_id(env, class, name, c"I")?;
    let table = env.ready_table()?;
    // SAFETY: JNI GetIntField at slot 100.
    let get = unsafe { addr_of!((*table).get_int_field).read() }
        .ok_or(Error::MissingFunction("GetIntField"))?;
    // SAFETY: caller supplies a receiver with the named int field.
    let value = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr()) };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(value)
    }
}

unsafe fn string_field(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
) -> Result<Option<String>, Error> {
    let id = field_id(env, class, name, c"Ljava/lang/String;")?;
    let table = env.ready_table()?;
    // SAFETY: exact GetObjectField and DeleteLocalRef slots.
    let (get, delete) = unsafe {
        (
            addr_of!((*table).get_object_field).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetObjectField"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: caller supplies a receiver with the named String field.
    let value = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr()) };
    match env.owned_ref(value, delete, "GetObjectField") {
        Ok(value) => copy_string(value).map(Some),
        Err(Error::NullResult(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

unsafe fn version_code(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    sdk: i32,
) -> Result<i64, Error> {
    if sdk < 28 {
        // SAFETY: PackageInfo.versionCode is a legacy int field.
        return unsafe { int_field(env, receiver, class, c"versionCode") }.map(i64::from);
    }
    let id = method_id(
        env,
        class,
        c"getLongVersionCode",
        c"()J",
        "PackageInfo.getLongVersionCode",
    )?;
    let table = env.ready_table()?;
    // SAFETY: exact CallLongMethodA slot.
    let call = unsafe { addr_of!((*table).call_long_method_a).read() }
        .ok_or(Error::MissingFunction("CallLongMethodA"))?;
    // SAFETY: API checked and exact no-arg PackageInfo method declaration.
    let result = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            id.as_ptr(),
            core::ptr::null(),
        )
    };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(result)
    }
}
