//! Read-only preflight for an explicit, non-exported application Service.
use super::super::{Env, Error, JValue};
use super::{
    calls::{copy_string, method_id, object_no_args},
    components::app_class_name,
    voip_binding::{boolean_field, field, object_field},
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateServiceResolution {
    Unavailable,
    Disabled,
    Exported,
    /// The explicit service matched the caller package and private manifest
    /// metadata. This does not bind, start, or confer permission.
    Ready,
}

fn decision(
    expected_package: &str,
    expected_class: &str,
    actual_package: &str,
    actual_class: &str,
    enabled: bool,
    exported: bool,
) -> Result<PrivateServiceResolution, Error> {
    if actual_package != expected_package || actual_class != expected_class {
        return Err(Error::InvalidComponentName);
    }
    Ok(if !enabled {
        PrivateServiceResolution::Disabled
    } else if exported {
        PrivateServiceResolution::Exported
    } else {
        PrivateServiceResolution::Ready
    })
}

impl Env<'_> {
    /// Query only an explicit service in this app's package. Both package
    /// and exact class are checked after resolution, and exported services
    /// are not accepted. Never starts, binds or probes other packages.
    ///
    /// # Safety
    /// The Context is owned by this app and is valid in this JNI frame.
    pub unsafe fn resolve_private_service(
        &self,
        context: NonNull<c_void>,
        name: &str,
    ) -> Result<PrivateServiceResolution, Error> {
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        let context_class = self.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context)? } {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let package = unsafe { self.app_package_name(context)? };
        if name.len() > 256 || !app_class_name(&package, name) {
            return Err(Error::InvalidComponentName);
        }
        let intent = unsafe { self.app_intent(context, name)? };
        let manager = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getPackageManager",
                c"()Landroid/content/pm/PackageManager;",
                "private Service PackageManager",
            )?
        };
        let manager_class = self.find_class(c"android/content/pm/PackageManager")?;
        let lookup = method_id(
            self,
            &manager_class,
            c"resolveService",
            c"(Landroid/content/Intent;I)Landroid/content/pm/ResolveInfo;",
            "private Service resolveService",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI call slots and live manager/Intent handles.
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
                object: intent.intent_ptr().as_ptr(),
            },
            JValue { int: 0 },
        ];
        let raw = unsafe {
            call(
                self.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                lookup.as_ptr(),
                args.as_ptr(),
            )
        };
        if raw.is_null() && !self.exception_pending()? {
            return Ok(PrivateServiceResolution::Unavailable);
        }
        let entry = self.owned_ref(raw, delete, "private Service ResolveInfo")?;
        let resolve = self.find_class(c"android/content/pm/ResolveInfo")?;
        if !unsafe { resolve.is_instance(entry.ptr)? } {
            return Err(Error::UnexpectedJavaType("ResolveInfo"));
        }
        let service = self.find_class(c"android/content/pm/ServiceInfo")?;
        let service_field = field(
            self,
            &resolve,
            c"serviceInfo",
            c"Landroid/content/pm/ServiceInfo;",
        )?;
        let info = unsafe { object_field(self, entry.ptr, service_field)? }
            .ok_or(Error::UnexpectedJavaType("ServiceInfo"))?;
        if !unsafe { service.is_instance(info.ptr)? } {
            return Err(Error::UnexpectedJavaType("ServiceInfo"));
        }
        let package_field = field(self, &service, c"packageName", c"Ljava/lang/String;")?;
        let class_field = field(self, &service, c"name", c"Ljava/lang/String;")?;
        let enabled_field = field(self, &service, c"enabled", c"Z")?;
        let exported_field = field(self, &service, c"exported", c"Z")?;
        let actual_package = unsafe { object_field(self, info.ptr, package_field)? }
            .ok_or(Error::InvalidComponentName)?;
        let actual_name = unsafe { object_field(self, info.ptr, class_field)? }
            .ok_or(Error::InvalidComponentName)?;
        decision(
            &package,
            name,
            &copy_string(actual_package)?,
            &copy_string(actual_name)?,
            unsafe { boolean_field(self, info.ptr, enabled_field)? },
            unsafe { boolean_field(self, info.ptr, exported_field)? },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_service_requires_exact_package_class_and_nonexported_metadata() {
        let (package, class) = ("dev.owned", "dev.owned.Worker");
        assert_eq!(
            decision(package, class, package, class, true, false),
            Ok(PrivateServiceResolution::Ready)
        );
        assert_eq!(
            decision(package, class, package, class, false, false),
            Ok(PrivateServiceResolution::Disabled)
        );
        assert_eq!(
            decision(package, class, package, class, true, true),
            Ok(PrivateServiceResolution::Exported)
        );
        assert_eq!(
            decision(package, class, "dev.other", class, true, false),
            Err(Error::InvalidComponentName)
        );
        assert_eq!(
            decision(package, class, package, "dev.owned.Changed", true, false),
            Err(Error::InvalidComponentName)
        );
    }
}
