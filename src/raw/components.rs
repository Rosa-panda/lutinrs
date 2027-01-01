//! Narrow app-owned framework component operations; no cross-package routing.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::{new_key, ActivityIntent},
    MainThread,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

pub(super) fn app_class_name(package: &str, class: &str) -> bool {
    // The Activity that `ui_app!` applications declare keeps this library's name.
    class == "dev.lutinrs.ui.ResultActivity"
        || class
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

impl<'thread> Env<'thread> {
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

    /// Construct an explicit Intent addressed to a class within the
    /// supplied app's own package. No implicit intent resolution or other
    /// package is accepted. The Intent stays in the current JNI frame.
    /// # Safety
    /// context is a live app-owned Context in this VM, valid in this thread.
    pub unsafe fn app_intent(
        &self,
        context: NonNull<c_void>,
        receiver_class: &str,
    ) -> Result<Intent<'_, 'thread>, Error> {
        // SAFETY: caller promises a live app Context.
        let package = unsafe { self.app_package_name(context) }?;
        if !app_class_name(&package, receiver_class) {
            return Err(Error::InvalidComponentName);
        }
        let intent_class = self.find_class(c"android/content/Intent")?;
        let constructor = method_id(self, &intent_class, c"<init>", c"()V", "Intent constructor")?;
        let target = method_id(
            self,
            &intent_class,
            c"setClassName",
            c"(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            "Intent.setClassName",
        )?;
        let class_name = new_key(self, receiver_class)?;
        let table = self.ready_table()?;
        // SAFETY: exact NewObjectA, CallObjectMethodA and DeleteLocalRef slots.
        let (new, call, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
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
        Ok(Intent {
            value: explicit,
            class: intent_class,
            package,
        })
    }

    /// Request an explicit app-local broadcast without any extra payload.
    /// Framework delivery is asynchronous and not guaranteed by return.
    /// # Safety
    /// context is a live app-owned Context in this VM, valid in this thread.
    pub unsafe fn send_app_broadcast(
        &self,
        context: NonNull<c_void>,
        receiver_class: &str,
    ) -> Result<(), Error> {
        // SAFETY: caller promises a live app Context; constructor validates name.
        let intent = unsafe { self.app_intent(context, receiver_class) }?;
        // SAFETY: same original app Context.
        unsafe { intent.send_broadcast(context) }
    }
}

/// Old name of [`Intent`].
#[deprecated(note = "renamed to Intent")]
pub type AppIntent<'env, 'thread> = Intent<'env, 'thread>;

/// Explicit app-owned Intent with a local reference. No URI resolution,
/// permission flags, other-package targeting or implicit dispatch.
#[doc(alias = "android.content.Intent")]
#[doc(alias = "AppIntent")]
pub struct Intent<'env, 'thread> {
    value: OwnedRef<'env, 'thread>,
    class: LocalClass<'env, 'thread>,
    package: String,
}

impl<'env, 'thread> Intent<'env, 'thread> {
    pub(super) fn intent_ptr(&self) -> NonNull<c_void> {
        self.value.ptr
    }

    pub(super) fn check_owner(&self, env: &Env<'_>, package: &str) -> Result<(), Error> {
        if self.value.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        if self.package != package {
            return Err(Error::InvalidComponentName);
        }
        Ok(())
    }

    pub fn put_string(&mut self, key: &str, text: &str) -> Result<(), Error> {
        let env = self.value.env;
        let text = new_key(env, text)?;
        self.put(
            key,
            JValue {
                object: text.ptr.as_ptr(),
            },
            c"(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
        )
    }

    pub fn put_int(&mut self, key: &str, value: i32) -> Result<(), Error> {
        self.put(
            key,
            JValue { int: value },
            c"(Ljava/lang/String;I)Landroid/content/Intent;",
        )
    }

    pub fn put_long(&mut self, key: &str, value: i64) -> Result<(), Error> {
        self.put(
            key,
            JValue { long: value },
            c"(Ljava/lang/String;J)Landroid/content/Intent;",
        )
    }

    pub fn put_float(&mut self, key: &str, value: f32) -> Result<(), Error> {
        self.put(
            key,
            JValue { float: value },
            c"(Ljava/lang/String;F)Landroid/content/Intent;",
        )
    }

    pub fn put_double(&mut self, key: &str, value: f64) -> Result<(), Error> {
        self.put(
            key,
            JValue { double: value },
            c"(Ljava/lang/String;D)Landroid/content/Intent;",
        )
    }

    /// Copy bytes to an owned Java array. Keep IPC payloads small; Android
    /// enforces its own transaction limits independently of this check.
    pub fn put_byte_array(&mut self, key: &str, bytes: &[u8]) -> Result<(), Error> {
        let len = i32::try_from(bytes.len()).map_err(|_| Error::ArrayTooLarge)?;
        let env = self.value.env;
        let table = env.ready_table()?;
        // SAFETY: exact array creation, region copy and local deletion slots.
        let (new, set, delete) = unsafe {
            (
                addr_of!((*table).new_byte_array).read(),
                addr_of!((*table).set_byte_array_region).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewByteArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetByteArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: nonnegative JNI length and exact creation call.
        let array = env.owned_ref(
            unsafe { new(env.ptr.as_ptr(), len) },
            delete,
            "NewByteArray",
        )?;
        if len != 0 {
            // SAFETY: both input and array have len bytes; copies synchronously.
            unsafe {
                set(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    0,
                    len,
                    bytes.as_ptr().cast(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        self.put(
            key,
            JValue {
                object: array.ptr.as_ptr(),
            },
            c"(Ljava/lang/String;[B)Landroid/content/Intent;",
        )
    }

    /// Copy signed int values to an owned Java array. Keep IPC payloads small; Android
    /// enforces its own transaction limits independently of this check.
    pub fn put_int_array(&mut self, key: &str, values: &[i32]) -> Result<(), Error> {
        let len = i32::try_from(values.len()).map_err(|_| Error::ArrayTooLarge)?;
        let env = self.value.env;
        let table = env.ready_table()?;
        // SAFETY: exact array creation, region copy and local deletion slots.
        let (new, set, delete) = unsafe {
            (
                addr_of!((*table).new_int_array).read(),
                addr_of!((*table).set_int_array_region).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewIntArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetIntArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: nonnegative JNI length and exact creation call.
        let array = env.owned_ref(unsafe { new(env.ptr.as_ptr(), len) }, delete, "NewIntArray")?;
        if len != 0 {
            // SAFETY: both input and array have len elements; copies synchronously.
            unsafe {
                set(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    0,
                    len,
                    values.as_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        self.put(
            key,
            JValue {
                object: array.ptr.as_ptr(),
            },
            c"(Ljava/lang/String;[I)Landroid/content/Intent;",
        )
    }

    /// Copy signed long values to an owned Java array. Keep IPC payloads small; Android
    /// enforces its own transaction limits independently of this check.
    pub fn put_long_array(&mut self, key: &str, values: &[i64]) -> Result<(), Error> {
        let len = i32::try_from(values.len()).map_err(|_| Error::ArrayTooLarge)?;
        let env = self.value.env;
        let table = env.ready_table()?;
        // SAFETY: exact array creation, region copy and local deletion slots.
        let (new, set, delete) = unsafe {
            (
                addr_of!((*table).new_long_array).read(),
                addr_of!((*table).set_long_array_region).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLongArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetLongArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: nonnegative JNI length and exact creation call.
        let array = env.owned_ref(
            unsafe { new(env.ptr.as_ptr(), len) },
            delete,
            "NewLongArray",
        )?;
        if len != 0 {
            // SAFETY: both input and array have len elements; copies synchronously.
            unsafe {
                set(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    0,
                    len,
                    values.as_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        self.put(
            key,
            JValue {
                object: array.ptr.as_ptr(),
            },
            c"(Ljava/lang/String;[J)Landroid/content/Intent;",
        )
    }

    /// Copy strings (including null and empty entries) into a Java-owned
    /// String[] extra. Android's IPC transaction limit still applies.
    pub fn put_string_array(&mut self, key: &str, values: &[Option<&str>]) -> Result<(), Error> {
        let len = i32::try_from(values.len()).map_err(|_| Error::ArrayTooLarge)?;
        let env = self.value.env;
        let class = env.find_class(c"java/lang/String")?;
        let table = env.ready_table()?;
        // SAFETY: exact object-array creation and setter slots.
        let (new, set, delete) = unsafe {
            (
                addr_of!((*table).new_object_array).read(),
                addr_of!((*table).set_object_array_element).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetObjectArrayElement"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: zero or positive length, live String class, nullable initializer.
        let array = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    len,
                    class.0.ptr.as_ptr(),
                    core::ptr::null_mut(),
                )
            },
            delete,
            "NewObjectArray String",
        )?;
        for (index, value) in values.iter().enumerate() {
            if let Some(text) = value {
                let string = new_key(env, text)?;
                // SAFETY: index is in bounds and string belongs to this JVM.
                unsafe {
                    set(
                        env.ptr.as_ptr(),
                        array.ptr.as_ptr(),
                        index as i32,
                        string.ptr.as_ptr(),
                    )
                };
                if env.exception_pending()? {
                    return Err(Error::PendingException);
                }
            }
        }
        self.put(
            key,
            JValue {
                object: array.ptr.as_ptr(),
            },
            c"(Ljava/lang/String;[Ljava/lang/String;)Landroid/content/Intent;",
        )
    }

    pub fn put_boolean(&mut self, key: &str, value: bool) -> Result<(), Error> {
        self.put(
            key,
            JValue {
                boolean: u8::from(value),
            },
            c"(Ljava/lang/String;Z)Landroid/content/Intent;",
        )
    }

    /// Bring an existing instance to the front instead of stacking another
    /// one (FLAG_ACTIVITY_SINGLE_TOP | FLAG_ACTIVITY_CLEAR_TOP).
    pub fn reuse_activity(&mut self) -> Result<(), Error> {
        self.mutate(
            c"addFlags",
            c"(I)Landroid/content/Intent;",
            &[JValue { int: 0x2400_0000 }],
        )
    }

    pub fn set_action(&mut self, action: &str) -> Result<(), Error> {
        let value = new_key(self.value.env, action)?;
        self.mutate(
            c"setAction",
            c"(Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue {
                object: value.ptr.as_ptr(),
            }],
        )
    }

    fn put(&mut self, key: &str, value: JValue, signature: &CStr) -> Result<(), Error> {
        let name = new_key(self.value.env, key)?;
        self.mutate(
            c"putExtra",
            signature,
            &[
                JValue {
                    object: name.ptr.as_ptr(),
                },
                value,
            ],
        )
    }

    fn mutate(&mut self, method: &CStr, signature: &CStr, args: &[JValue]) -> Result<(), Error> {
        let env = self.value.env;
        let id = method_id(
            env,
            &self.class,
            method,
            signature,
            "Intent mutation method ID",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact object call and local deletion JNI slots.
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: private callers select only fixed matching signatures and live arguments.
        let next = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        self.value = env.owned_ref(next, delete, "Intent mutation")?;
        Ok(())
    }

    /// Scoped read view of this same mutable Java Intent.
    pub fn read(&self) -> Result<ActivityIntent<'env, 'thread>, Error> {
        // SAFETY: this owner holds a live matching Intent.
        unsafe { self.value.env.borrow_intent(self.value.ptr) }
    }

    /// Send to the explicitly addressed app-local receiver. Android decides
    /// asynchronous delivery.
    /// # Safety
    /// context is a live Context for the same app, same thread and VM.
    pub unsafe fn send_broadcast(&self, context: NonNull<c_void>) -> Result<(), Error> {
        // SAFETY: caller supplies a live Context; validate its app package.
        unsafe { self.dispatch(context, c"android/content/Context", c"sendBroadcast") }
    }

    unsafe fn dispatch(
        &self,
        context: NonNull<c_void>,
        class_name: &CStr,
        method: &CStr,
    ) -> Result<(), Error> {
        let env = self.value.env;
        // SAFETY: caller supplies live Context. Addressing remains bound to this package.
        if unsafe { env.app_package_name(context) }? != self.package {
            return Err(Error::InvalidComponentName);
        }
        let class = env.find_class(class_name)?;
        let id = method_id(
            env,
            &class,
            method,
            c"(Landroid/content/Intent;)V",
            "App-local Intent dispatch",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA slot.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            object: self.value.ptr.as_ptr(),
        }];
        // SAFETY: fixed dispatch methods have exact Intent parameter.
        unsafe {
            call(
                env.ptr.as_ptr(),
                context.as_ptr(),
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

impl MainThread<'_, '_> {
    /// Start the explicit app-owned Activity addressed by this Intent.
    /// Android decides lifecycle and delivery; no external/implicit launch.
    /// # Safety
    /// activity is a live usable Activity in this app and JNI frame.
    pub unsafe fn start_app_activity(
        &self,
        activity: NonNull<c_void>,
        intent: &Intent<'_, '_>,
    ) -> Result<(), Error> {
        if intent.value.env.ptr != self.env().ptr {
            return Err(Error::WrongVm);
        }
        // SAFETY: same thread environment and caller's live app Activity.
        unsafe { intent.dispatch(activity, c"android/app/Activity", c"startActivity") }
    }
}

/// Android's ordinary result codes for an app-owned Activity exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppActivityResultCode {
    Canceled,
    Ok,
    /// Positive app-defined result. Zero, -1 and other negative values are reserved.
    Custom(i32),
}
impl AppActivityResultCode {
    pub fn as_raw(self) -> Result<i32, Error> {
        match self {
            Self::Canceled => Ok(0),
            Self::Ok => Ok(-1),
            Self::Custom(code) if code > 0 => Ok(code),
            Self::Custom(_) => Err(Error::InvalidActivityResultCode),
        }
    }
}
/// Frame-scoped result delivered by Android to the app's own Activity
/// callback. The payload remains untrusted data; no URI is opened.
pub struct ReceivedActivityResult<'env, 'thread> {
    pub request_code: u16,
    pub result_code: i32,
    pub data: Option<ActivityIntent<'env, 'thread>>,
}
impl ReceivedActivityResult<'_, '_> {
    pub fn is_ok(&self) -> bool {
        self.result_code == -1
    }
}
impl<'thread> Env<'thread> {
    /// Borrow the optional Intent delivered to an Activity's result callback.
    /// Request codes correspond to the u16 values used by this bridge.
    /// Arbitrary Android result codes are preserved rather than coerced.
    /// # Safety
    /// data, if present, is a live Android Intent in this thread/VM supplied
    /// by the app's Activity result callback. Caller checks the request code
    /// matches an outstanding app-owned request before using the payload.
    pub unsafe fn borrow_activity_result(
        &self,
        request_code: i32,
        result_code: i32,
        data: Option<NonNull<c_void>>,
    ) -> Result<ReceivedActivityResult<'_, 'thread>, Error> {
        let request_code =
            u16::try_from(request_code).map_err(|_| Error::InvalidActivityResultCode)?;
        // SAFETY: caller promises a live nullable Intent from the result.
        let data = data
            .map(|value| unsafe { self.borrow_intent(value) })
            .transpose()?;
        Ok(ReceivedActivityResult {
            request_code,
            result_code,
            data,
        })
    }
}
impl MainThread<'_, '_> {
    /// Start an explicit app-owned Activity expecting a result with a
    /// caller-managed request code. The app's Activity result callback
    /// must forward the eventual code and optional Intent to Rust.
    /// # Safety
    /// activity must be a live usable app-owned Activity in this JNI frame.
    pub unsafe fn start_app_activity_for_result(
        &self,
        activity: NonNull<c_void>,
        intent: &Intent<'_, '_>,
        request_code: u16,
    ) -> Result<(), Error> {
        let env = self.env();
        if intent.value.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        // SAFETY: caller owns live Activity; explicit target bound to its package.
        if unsafe { env.app_package_name(activity) }? != intent.package {
            return Err(Error::InvalidComponentName);
        }
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &class,
            c"startActivityForResult",
            c"(Landroid/content/Intent;I)V",
            "Activity.startActivityForResult",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA slot.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [
            JValue {
                object: intent.value.ptr.as_ptr(),
            },
            JValue {
                int: i32::from(request_code),
            },
        ];
        // SAFETY: known descriptor and exact app-local Intent.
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

    /// Stage an Activity's result exclusively to a verified caller in the
    /// same app package. Returns false when no same-app caller is present.
    /// Caller may then explicitly finish the Activity. This helper cannot
    /// attach app data to another package's Activity result.
    /// # Safety
    /// activity must be a live app-owned Activity in this JNI frame.
    pub unsafe fn set_app_activity_result(
        &self,
        activity: NonNull<c_void>,
        result: AppActivityResultCode,
        data: Option<&Intent<'_, '_>>,
    ) -> Result<bool, Error> {
        let result = result.as_raw()?;
        let env = self.env();
        if data.is_some_and(|value| value.value.env.ptr != env.ptr) {
            return Err(Error::WrongVm);
        }
        // SAFETY: caller owns live Activity.
        let package = unsafe { env.app_package_name(activity) }?;
        if data.is_some_and(|value| value.package != package) {
            return Err(Error::InvalidComponentName);
        }
        let class = env.find_class(c"android/app/Activity")?;
        // SAFETY: exact Activity.getCallingPackage; Android supplies caller identity.
        let caller = match unsafe {
            object_no_args(
                env,
                activity,
                &class,
                c"getCallingPackage",
                c"()Ljava/lang/String;",
                "Activity.getCallingPackage",
            )
        } {
            Ok(value) => copy_string(value)?,
            Err(Error::NullResult(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        if caller != package {
            return Ok(false);
        }
        let id = method_id(
            env,
            &class,
            c"setResult",
            c"(ILandroid/content/Intent;)V",
            "Activity.setResult",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact void method and nullable owned same-app Intent.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [
            JValue { int: result },
            JValue {
                object: data.map_or(core::ptr::null_mut(), |value| value.value.ptr.as_ptr()),
            },
        ];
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
            Ok(true)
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
