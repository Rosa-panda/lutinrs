//! Read-only preflight for Android's own-app transactional Telecom service.
//! No account registration, role acquisition, service bind, or call.

use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::calls::{copy_string, method_id, object_no_args};
use super::components::app_class_name;
use super::intent::new_key;
use super::voip_account::{construct, object};
use super::PermissionState;
use core::{
    ffi::{c_void, CStr},
    ptr::{self, addr_of, NonNull},
};
use std::ffi::CString;

const ACTION: &str = "android.telecom.ConnectionService";
const BIND_PERMISSION: &str = "android.permission.BIND_TELECOM_CONNECTION_SERVICE";
const OWN_CALLS_PERMISSION: &str = "android.permission.MANAGE_OWN_CALLS";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoipBindingReadiness {
    MissingOwnCallsPermission,
    ServiceNotAvailable,
    DisabledOrNotExported,
    UnprotectedService,
    InvalidServiceClass,
    /// The manifest and resolution checks passed, not permission to add
    /// a call or evidence that Android has bound the service.
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoipBindingCheckError {
    InvalidOwnServiceName,
    UnexpectedResolution,
    Jni(Error),
}
impl From<Error> for VoipBindingCheckError {
    fn from(value: Error) -> Self {
        Self::Jni(value)
    }
}
impl core::fmt::Display for VoipBindingCheckError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidOwnServiceName => f.write_str("Pass the full class name of a service in this app's own package, at most 256 bytes"),
            Self::UnexpectedResolution => f.write_str("Pass the app's own android.content.Context"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for VoipBindingCheckError {}

pub(super) fn field(
    env: &Env<'_>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    sig: &CStr,
) -> Result<NonNull<c_void>, Error> {
    let table = env.ready_table()?;
    let get = unsafe { addr_of!((*table).get_field_id).read() }
        .ok_or(Error::MissingFunction("GetFieldID"))?;
    let raw = unsafe {
        get(
            env.ptr.as_ptr(),
            class.0.ptr.as_ptr(),
            name.as_ptr(),
            sig.as_ptr(),
        )
    };
    env.checked_pointer(raw, "Android component metadata field")
}

pub(super) unsafe fn object_field<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    field: NonNull<c_void>,
) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
    let table = env.ready_table()?;
    let (get, delete) = unsafe {
        (
            addr_of!((*table).get_object_field).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetObjectField"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let raw = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), field.as_ptr()) };
    if raw.is_null() && !env.exception_pending()? {
        return Ok(None);
    }
    env.owned_ref(raw, delete, "Android component metadata object field")
        .map(Some)
}

pub(super) unsafe fn boolean_field(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    field: NonNull<c_void>,
) -> Result<bool, Error> {
    let table = env.ready_table()?;
    let get = unsafe { addr_of!((*table).get_boolean_field).read() }
        .ok_or(Error::MissingFunction("GetBooleanField"))?;
    let value = unsafe { get(env.ptr.as_ptr(), receiver.as_ptr(), field.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(value != 0)
}

unsafe fn concrete_service_class(
    env: &Env<'_>,
    context: NonNull<c_void>,
    context_class: &LocalClass<'_, '_>,
    name: &str,
) -> Result<bool, Error> {
    let loader = unsafe {
        object_no_args(
            env,
            context,
            context_class,
            c"getClassLoader",
            c"()Ljava/lang/ClassLoader;",
            "VoIP binding Context.getClassLoader",
        )?
    };
    let name = CString::new(name).map_err(|_| Error::InvalidClassName)?;
    let service = unsafe { env.load_owned_class(loader.ptr, &name)? };
    let parent = env.find_class(c"android/telecom/ConnectionService")?;
    let class = env.find_class(c"java/lang/Class")?;
    let assignable = method_id(
        env,
        &class,
        c"isAssignableFrom",
        c"(Ljava/lang/Class;)Z",
        "binding class assignability",
    )?;
    let modifiers = method_id(
        env,
        &class,
        c"getModifiers",
        c"()I",
        "binding class modifiers",
    )?;
    let table = env.ready_table()?;
    let (call_bool, call_int) = unsafe {
        (
            addr_of!((*table).call_boolean_method_a).read(),
            addr_of!((*table).call_int_method_a).read(),
        )
    };
    let call_bool = call_bool.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
    let call_int = call_int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
    let args = [JValue {
        object: service.0.ptr.as_ptr(),
    }];
    // SAFETY: parent and service are live Class objects in this VM.
    let matches = unsafe {
        call_bool(
            env.ptr.as_ptr(),
            parent.0.ptr.as_ptr(),
            assignable.as_ptr(),
            args.as_ptr(),
        )
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    let flags = unsafe {
        call_int(
            env.ptr.as_ptr(),
            service.0.ptr.as_ptr(),
            modifiers.as_ptr(),
            ptr::null(),
        )
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    const PUBLIC: i32 = 0x0001;
    const ABSTRACT: i32 = 0x0400;
    Ok(matches != 0 && flags & (PUBLIC | ABSTRACT) == PUBLIC)
}

impl Env<'_> {
    /// Check the exact separately declared service class in this app's
    /// package. Uses a package-restricted ConnectionService action lookup
    /// and requires the system BIND_TELECOM_CONNECTION_SERVICE protection.
    /// Neither a private IPC call nor a service bind is attempted.
    ///
    /// # Safety
    /// context is a live Context from the calling app in this JNI frame.
    pub unsafe fn inspect_voip_binding_service(
        &self,
        context: NonNull<c_void>,
        service_name: &str,
    ) -> Result<VoipBindingReadiness, VoipBindingCheckError> {
        const MAX_RESULTS: i32 = 64;
        let ctx = self.find_class(c"android/content/Context")?;
        if !unsafe { ctx.is_instance(context)? } {
            return Err(VoipBindingCheckError::UnexpectedResolution);
        }
        let package = unsafe { self.app_package_name(context)? };
        if service_name.len() > 256 || !app_class_name(&package, service_name) {
            return Err(VoipBindingCheckError::InvalidOwnServiceName);
        }
        if unsafe { self.self_permission(context, OWN_CALLS_PERMISSION)? }
            != PermissionState::Granted
        {
            return Ok(VoipBindingReadiness::MissingOwnCallsPermission);
        }
        let intent_class = self.find_class(c"android/content/Intent")?;
        let action = new_key(self, ACTION)?;
        let intent = unsafe {
            construct(
                self,
                &intent_class,
                c"(Ljava/lang/String;)V",
                &[JValue {
                    object: action.ptr.as_ptr(),
                }],
            )?
        };
        let restrict = method_id(
            self,
            &intent_class,
            c"setPackage",
            c"(Ljava/lang/String;)Landroid/content/Intent;",
            "binding query Intent.setPackage",
        )?;
        let pkg = new_key(self, &package)?;
        let intent = unsafe {
            object(
                self,
                intent.ptr,
                restrict,
                &[JValue {
                    object: pkg.ptr.as_ptr(),
                }],
                "binding query Intent.setPackage",
            )?
        };
        let manager = unsafe {
            object_no_args(
                self,
                context,
                &ctx,
                c"getPackageManager",
                c"()Landroid/content/pm/PackageManager;",
                "binding Context.getPackageManager",
            )?
        };
        let pm = self.find_class(c"android/content/pm/PackageManager")?;
        let query = method_id(
            self,
            &pm,
            c"queryIntentServices",
            c"(Landroid/content/Intent;I)Ljava/util/List;",
            "binding queryIntentServices",
        )?;
        let list = unsafe {
            object(
                self,
                manager.ptr,
                query,
                &[
                    JValue {
                        object: intent.ptr.as_ptr(),
                    },
                    JValue { int: 0 },
                ],
                "binding package-only queryIntentServices",
            )?
        };
        let list_class = self.find_class(c"java/util/List")?;
        let size = method_id(
            self,
            &list_class,
            c"size",
            c"()I",
            "binding services list size",
        )?;
        let get = method_id(
            self,
            &list_class,
            c"get",
            c"(I)Ljava/lang/Object;",
            "binding service entry",
        )?;
        let table = self.ready_table()?;
        let call_int = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let count = unsafe {
            call_int(
                self.ptr.as_ptr(),
                list.ptr.as_ptr(),
                size.as_ptr(),
                ptr::null(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if !(0..=MAX_RESULTS).contains(&count) {
            return Err(VoipBindingCheckError::UnexpectedResolution);
        }
        let resolve = self.find_class(c"android/content/pm/ResolveInfo")?;
        let service = self.find_class(c"android/content/pm/ServiceInfo")?;
        let service_field = field(
            self,
            &resolve,
            c"serviceInfo",
            c"Landroid/content/pm/ServiceInfo;",
        )?;
        let package_field = field(self, &service, c"packageName", c"Ljava/lang/String;")?;
        let name_field = field(self, &service, c"name", c"Ljava/lang/String;")?;
        let permission_field = field(self, &service, c"permission", c"Ljava/lang/String;")?;
        let exported = field(self, &service, c"exported", c"Z")?;
        let enabled = field(self, &service, c"enabled", c"Z")?;
        let mut status = VoipBindingReadiness::ServiceNotAvailable;
        for i in 0..count {
            let entry = unsafe {
                object(
                    self,
                    list.ptr,
                    get,
                    &[JValue { int: i }],
                    "binding ResolveInfo entry",
                )?
            };
            if !unsafe { resolve.is_instance(entry.ptr)? } {
                return Err(VoipBindingCheckError::UnexpectedResolution);
            }
            let value = unsafe { object_field(self, entry.ptr, service_field)? }
                .ok_or(VoipBindingCheckError::UnexpectedResolution)?;
            if !unsafe { service.is_instance(value.ptr)? } {
                return Err(VoipBindingCheckError::UnexpectedResolution);
            }
            let actual_package = unsafe { object_field(self, value.ptr, package_field)? }
                .ok_or(VoipBindingCheckError::UnexpectedResolution)?;
            if copy_string(actual_package)? != package {
                return Err(VoipBindingCheckError::UnexpectedResolution);
            }
            let name = unsafe { object_field(self, value.ptr, name_field)? }
                .ok_or(VoipBindingCheckError::UnexpectedResolution)?;
            if copy_string(name)? != service_name {
                continue;
            }
            if status != VoipBindingReadiness::ServiceNotAvailable {
                return Err(VoipBindingCheckError::UnexpectedResolution);
            }
            if !unsafe { boolean_field(self, value.ptr, enabled)? }
                || !unsafe { boolean_field(self, value.ptr, exported)? }
            {
                status = VoipBindingReadiness::DisabledOrNotExported;
                continue;
            }
            let permission = unsafe { object_field(self, value.ptr, permission_field)? }
                .map(copy_string)
                .transpose()?;
            status = if permission.as_deref() != Some(BIND_PERMISSION) {
                VoipBindingReadiness::UnprotectedService
            } else if unsafe { concrete_service_class(self, context, &ctx, service_name)? } {
                VoipBindingReadiness::Ready
            } else {
                VoipBindingReadiness::InvalidServiceClass
            };
        }
        Ok(status)
    }
}
