//! The app's normal permission query and Android-managed consent request.
//! No silent granting, permission bypass or cross-app checks.
use super::super::{Env, Error, JValue};
use super::{calls::method_id, intent::new_key, MainThread};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionState {
    Granted,
    Denied,
    Other(i32),
}

fn permission_name(name: &str) -> bool {
    name.contains('.')
        && name.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

impl Env<'_> {
    /// Check only the supplied app Context's own current permission state.
    /// Does not request permission or inspect other apps/UIDs.
    /// # Safety
    /// Context is a live app-owned Android Context usable in this frame.
    pub unsafe fn self_permission(
        &self,
        context: NonNull<c_void>,
        permission: &str,
    ) -> Result<PermissionState, Error> {
        if !permission_name(permission) {
            return Err(Error::InvalidPermissionRequest);
        }
        let class = self.find_class(c"android/content/Context")?;
        let id = method_id(
            self,
            &class,
            c"checkSelfPermission",
            c"(Ljava/lang/String;)I",
            "Context.checkSelfPermission",
        )?;
        let name = new_key(self, permission)?;
        let table = self.ready_table()?;
        // SAFETY: exact CallIntMethodA slot.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let args = [JValue {
            object: name.ptr.as_ptr(),
        }];
        // SAFETY: live Context and exact permission String signature.
        let value = unsafe {
            call(
                self.ptr.as_ptr(),
                context.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(match value {
            0 => PermissionState::Granted,
            -1 => PermissionState::Denied,
            n => PermissionState::Other(n),
        })
    }
}

impl MainThread<'_, '_> {
    /// Ask Android whether this Activity should explain a permission before
    /// requesting it. False does not mean a permission is granted.
    /// # Safety
    /// activity is a live, usable app-owned Activity in this current frame.
    pub unsafe fn should_show_permission_rationale(
        &self,
        activity: NonNull<c_void>,
        permission: &str,
    ) -> Result<bool, Error> {
        if !permission_name(permission) {
            return Err(Error::InvalidPermissionRequest);
        }
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &class,
            c"shouldShowRequestPermissionRationale",
            c"(Ljava/lang/String;)Z",
            "Activity.shouldShowRequestPermissionRationale",
        )?;
        let name = new_key(env, permission)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallBooleanMethodA slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue {
            object: name.ptr.as_ptr(),
        }];
        // SAFETY: live app Activity and exact String descriptor.
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(value != 0)
        }
    }

    /// Initiate Android's normal runtime permission dialog for this app.
    /// Call only in response to an appropriate app action and explain why
    /// first. Android's manifest, permission policy and user's decision
    /// apply; returning does NOT mean permission was granted. Handle the
    /// Activity result or recheck self_permission before protected use.
    ///
    /// # Safety
    /// activity is a live, visible, app-owned Activity in this current
    /// frame and the app has declared the requested permissions.
    pub unsafe fn request_permissions(
        &self,
        activity: NonNull<c_void>,
        permissions: &[&str],
        request_code: i32,
    ) -> Result<(), Error> {
        let count =
            i32::try_from(permissions.len()).map_err(|_| Error::InvalidPermissionRequest)?;
        if count == 0 || request_code < 0 || permissions.iter().any(|name| !permission_name(name)) {
            return Err(Error::InvalidPermissionRequest);
        }
        let mut seen = HashSet::with_capacity(permissions.len());
        if permissions.iter().any(|name| !seen.insert(*name)) {
            return Err(Error::InvalidPermissionRequest);
        }
        let env = self.env();
        let string = env.find_class(c"java/lang/String")?;
        let activity_class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &activity_class,
            c"requestPermissions",
            c"([Ljava/lang/String;I)V",
            "Activity.requestPermissions",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact object-array allocation, element setter, local deletion and void call slots.
        let (new, set, delete, call) = unsafe {
            (
                addr_of!((*table).new_object_array).read(),
                addr_of!((*table).set_object_array_element).read(),
                addr_of!((*table).delete_local_ref).read(),
                addr_of!((*table).call_void_method_a).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetObjectArrayElement"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let call = call.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: String[] with valid jsize and null initial elements.
        let ptr = unsafe {
            new(
                env.ptr.as_ptr(),
                count,
                string.0.ptr.as_ptr(),
                core::ptr::null_mut(),
            )
        };
        let array = env.owned_ref(ptr, delete, "NewObjectArray")?;
        for (i, permission) in permissions.iter().enumerate() {
            let name = new_key(env, permission)?;
            // SAFETY: the index is < count, which fits jint; exact String element.
            unsafe {
                set(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    i as i32,
                    name.ptr.as_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        let args = [
            JValue {
                object: array.ptr.as_ptr(),
            },
            JValue { int: request_code },
        ];
        // SAFETY: live app Activity, String[] and nonnegative request code.
        unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::permission_name;
    #[test]
    fn permission_names_are_explicit_identifiers() {
        for good in ["android.permission.INTERNET", "dev.example.OWN"] {
            assert!(permission_name(good));
        }
        for bad in [
            "",
            "android",
            "android..permission",
            "android.permission.*",
            "android.permission/invalid",
            " a.b",
        ] {
            assert!(!permission_name(bad));
        }
    }
}
