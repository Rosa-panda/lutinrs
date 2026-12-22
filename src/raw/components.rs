//! Narrow app-owned framework component operations; no cross-package routing.
use super::super::{Env, Error, JValue};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

fn app_class_name(package: &str, class: &str) -> bool {
    class
        .strip_prefix(package)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| {
            rest.split('.').all(|segment| {
                let mut bytes = segment.bytes();
                bytes
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b'$'))
                    && bytes.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$'))
            })
        })
}

impl Env<'_> {
    /// Return a live Java object's runtime class name.
    /// # Safety
    /// object must be a live JNI object reference in this VM, valid on the
    /// calling thread through this call.
    pub unsafe fn object_class_name(&self, object_ref: NonNull<c_void>) -> Result<String, Error> {
        let object = self.find_class(c"java/lang/Object")?;
        // SAFETY: caller supplies a live Java object; Object.getClass is final.
        let class = unsafe {
            object_no_args(
                self,
                object_ref,
                &object,
                c"getClass",
                c"()Ljava/lang/Class;",
                "Object.getClass",
            )
        }?;
        let class_class = self.find_class(c"java/lang/Class")?;
        // SAFETY: Object.getClass returns a live Class reference.
        let name = unsafe {
            object_no_args(
                self,
                class.ptr,
                &class_class,
                c"getName",
                c"()Ljava/lang/String;",
                "Class.getName",
            )
        }?;
        copy_string(name)
    }

    /// Request an explicit broadcast to a receiver declared in the supplied
    /// app's own package. The framework determines whether it can be delivered;
    /// return does not mean onReceive has executed. No implicit or external
    /// broadcasts, permission changes, or cross-user APIs are provided.
    ///
    /// # Safety
    /// Context must be a live Context for this app in the current VM and
    /// usable in this thread throughout the call.
    pub unsafe fn send_app_broadcast(
        &self,
        context: NonNull<c_void>,
        receiver_class: &str,
    ) -> Result<(), Error> {
        // SAFETY: caller promises a live app Context.
        let package = unsafe { self.app_package_name(context) }?;
        if !app_class_name(&package, receiver_class) {
            return Err(Error::InvalidComponentName);
        }
        let intent_class = self.find_class(c"android/content/Intent")?;
        let context_class = self.find_class(c"android/content/Context")?;
        let constructor = method_id(self, &intent_class, c"<init>", c"()V", "Intent constructor")?;
        let target = method_id(
            self,
            &intent_class,
            c"setClassName",
            c"(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            "Intent.setClassName",
        )?;
        let send = method_id(
            self,
            &context_class,
            c"sendBroadcast",
            c"(Landroid/content/Intent;)V",
            "Context.sendBroadcast",
        )?;
        let class_name = new_key(self, receiver_class)?;
        let table = self.ready_table()?;
        // SAFETY: exact NewObjectA, CallObjectMethodA, CallVoidMethodA and DeleteLocalRef slots.
        let (new, call, send_void, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_void_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let send_void = send_void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact zero-argument Intent constructor.
        let intent = unsafe {
            new(
                self.ptr.as_ptr(),
                intent_class.0.ptr.as_ptr(),
                constructor.as_ptr(),
                core::ptr::null(),
            )
        };
        let intent = self.owned_ref(intent, delete, "Intent constructor")?;
        let args = [
            JValue {
                object: context.as_ptr(),
            },
            JValue {
                object: class_name.ptr.as_ptr(),
            },
        ];
        // SAFETY: exact Context/String descriptor; class name belongs to
        // the Context's package, and Android sets that package on the component.
        let explicit = unsafe {
            call(
                self.ptr.as_ptr(),
                intent.ptr.as_ptr(),
                target.as_ptr(),
                args.as_ptr(),
            )
        };
        let explicit = self.owned_ref(explicit, delete, "Intent.setClassName")?;
        let args = [JValue {
            object: explicit.ptr.as_ptr(),
        }];
        // SAFETY: the receiver is the caller's Context, with the explicit app Intent.
        unsafe {
            send_void(
                self.ptr.as_ptr(),
                context.as_ptr(),
                send.as_ptr(),
                args.as_ptr(),
            )
        };
        if self.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::app_class_name;

    #[test]
    fn app_receiver_name_stays_within_its_package() {
        let package = "dev.lutinrs.demo";
        for good in [
            "dev.lutinrs.demo.Receiver",
            "dev.lutinrs.demo.nested.Outer$Inner",
        ] {
            assert!(app_class_name(package, good));
        }
        for bad in [
            "dev.lutinrs.demoevil.Receiver",
            "other.app.Receiver",
            "dev.lutinrs.demo.",
            "dev.lutinrs.demo..Receiver",
            "dev.lutinrs.demo.2Receiver",
            "dev.lutinrs.demo/Receiver",
            "dev.lutinrs.demo.Some\0Receiver",
        ] {
            assert!(!app_class_name(package, bad));
        }
    }
}
