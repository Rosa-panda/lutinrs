//! App-private SharedPreferences with frame-scoped reads and explicit edits.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
};
use core::{
    cell::Cell,
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\', '\0'])
}

#[derive(Default)]
struct MethodCache(Cell<Option<NonNull<c_void>>>);
impl MethodCache {
    fn get(
        &self,
        env: &Env<'_>,
        class: &LocalClass<'_, '_>,
        name: &CStr,
        signature: &CStr,
    ) -> Result<NonNull<c_void>, Error> {
        if let Some(id) = self.0.get() {
            return Ok(id);
        }
        let id = method_id(env, class, name, signature, "SharedPreferences method ID")?;
        self.0.set(Some(id));
        Ok(id)
    }
}

#[derive(Default)]
struct ReadIds {
    string: MethodCache,
    int: MethodCache,
    long: MethodCache,
    float: MethodCache,
    boolean: MethodCache,
    contains: MethodCache,
}

#[derive(Default)]
struct EditIds {
    string: MethodCache,
    int: MethodCache,
    long: MethodCache,
    float: MethodCache,
    boolean: MethodCache,
    remove: MethodCache,
    apply: MethodCache,
    commit: MethodCache,
}

/// Private preference object and its method IDs, scoped to this JNI frame.
pub struct AppPreferences<'env, 'thread> {
    value: OwnedRef<'env, 'thread>,
    class: LocalClass<'env, 'thread>,
    methods: ReadIds,
}

/// An edit transaction. Dropping without apply/commit does not publish changes.
pub struct AppPreferenceEditor<'env, 'thread> {
    value: OwnedRef<'env, 'thread>,
    class: LocalClass<'env, 'thread>,
    methods: EditIds,
}

impl<'thread> Env<'thread> {
    /// Open a named preferences file using MODE_PRIVATE only.
    /// Does not expose Android's legacy world-readable or cross-process flags.
    ///
    /// # Safety
    /// Context is a live reference to this app's android.content.Context in
    /// this VM, usable on the calling thread through this call.
    pub unsafe fn app_preferences(
        &self,
        context: NonNull<c_void>,
        name: &str,
    ) -> Result<AppPreferences<'_, 'thread>, Error> {
        if !valid_name(name) {
            return Err(Error::InvalidPreferenceName);
        }
        let context_class = self.find_class(c"android/content/Context")?;
        let name = new_key(self, name)?;
        let id = method_id(
            self,
            &context_class,
            c"getSharedPreferences",
            c"(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
            "Context.getSharedPreferences",
        )?;
        let args = [
            JValue {
                object: name.ptr.as_ptr(),
            },
            JValue { int: 0 },
        ];
        // SAFETY: caller guarantees the Context; exact String/int descriptor
        // with MODE_PRIVATE (0) returns the app's SharedPreferences.
        let value =
            unsafe { call_object(self, context, id, &args, "Context.getSharedPreferences") }?;
        let class = self.find_class(c"android/content/SharedPreferences")?;
        Ok(AppPreferences {
            value,
            class,
            methods: ReadIds::default(),
        })
    }
}

/// Caller must provide a live receiver, resolved method ID, and exact args
/// for an object-returning Java method on the current environment.
unsafe fn call_object<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    id: NonNull<c_void>,
    args: &[JValue],
    operation: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    // SAFETY: exact typed JNI slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: caller guarantees the exact signature and live references.
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
            id.as_ptr(),
            args.as_ptr(),
        )
    };
    env.owned_ref(value, delete, operation)
}

impl<'env, 'thread> AppPreferences<'env, 'thread> {
    /// Get a string or the supplied nullable default. Wrong Java types raise
    /// ClassCastException, preserved as pending rather than silently coerced.
    pub fn string(&self, key: &str, default: Option<&str>) -> Result<Option<String>, Error> {
        let env = self.value.env;
        let id = self.methods.string.get(
            env,
            &self.class,
            c"getString",
            c"(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        )?;
        let key = new_key(env, key)?;
        let default = default.map(|text| new_key(env, text)).transpose()?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue {
                object: default
                    .as_ref()
                    .map_or(core::ptr::null_mut(), |v| v.ptr.as_ptr()),
            },
        ];
        // SAFETY: live SharedPreferences and exact nullable String signature.
        match unsafe {
            call_object(
                env,
                self.value.ptr,
                id,
                &args,
                "SharedPreferences.getString",
            )
        } {
            Ok(value) => copy_string(value).map(Some),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn int(&self, key: &str, default: i32) -> Result<i32, Error> {
        let env = self.value.env;
        let id = self
            .methods
            .int
            .get(env, &self.class, c"getInt", c"(Ljava/lang/String;I)I")?;
        let key = new_key(env, key)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallIntMethodA slot.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { int: default },
        ];
        // SAFETY: known method ID and two matching arguments.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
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

    pub fn long(&self, key: &str, default: i64) -> Result<i64, Error> {
        let env = self.value.env;
        let id = self
            .methods
            .long
            .get(env, &self.class, c"getLong", c"(Ljava/lang/String;J)J")?;
        let key = new_key(env, key)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallLongMethodA slot.
        let call = unsafe { addr_of!((*table).call_long_method_a).read() }
            .ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { long: default },
        ];
        // SAFETY: known method ID and two matching arguments.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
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

    pub fn float(&self, key: &str, default: f32) -> Result<f32, Error> {
        let env = self.value.env;
        let id =
            self.methods
                .float
                .get(env, &self.class, c"getFloat", c"(Ljava/lang/String;F)F")?;
        let key = new_key(env, key)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallFloatMethodA slot.
        let call = unsafe { addr_of!((*table).call_float_method_a).read() }
            .ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { float: default },
        ];
        // SAFETY: known method ID and two matching arguments.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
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

    pub fn boolean(&self, key: &str, default: bool) -> Result<bool, Error> {
        self.read_bool(key, Some(default))
    }

    pub fn contains(&self, key: &str) -> Result<bool, Error> {
        self.read_bool(key, None)
    }

    fn read_bool(&self, key: &str, default: Option<bool>) -> Result<bool, Error> {
        let env = self.value.env;
        let id = match default {
            Some(_) => self.methods.boolean.get(
                env,
                &self.class,
                c"getBoolean",
                c"(Ljava/lang/String;Z)Z",
            )?,
            None => self.methods.contains.get(
                env,
                &self.class,
                c"contains",
                c"(Ljava/lang/String;)Z",
            )?,
        };
        let key = new_key(env, key)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallBooleanMethodA slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue {
                boolean: u8::from(default.unwrap_or(false)),
            },
        ];
        // SAFETY: known method ID; contains reads only first argument.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(result != 0)
        }
    }

    pub fn edit(&self) -> Result<AppPreferenceEditor<'env, 'thread>, Error> {
        let env = self.value.env;
        // SAFETY: edit() returns a live Editor in this frame.
        let value = unsafe {
            object_no_args(
                env,
                self.value.ptr,
                &self.class,
                c"edit",
                c"()Landroid/content/SharedPreferences$Editor;",
                "SharedPreferences.edit",
            )
        }?;
        let class = env.find_class(c"android/content/SharedPreferences$Editor")?;
        Ok(AppPreferenceEditor {
            value,
            class,
            methods: EditIds::default(),
        })
    }
}

impl AppPreferenceEditor<'_, '_> {
    pub fn put_string(&mut self, key: &str, value: &str) -> Result<(), Error> {
        let env = self.value.env;
        let value = new_key(env, value)?;
        let id = self.methods.string.get(
            env,
            &self.class,
            c"putString",
            c"(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(
            id,
            key,
            Some(JValue {
                object: value.ptr.as_ptr(),
            }),
        )
    }

    pub fn put_int(&mut self, key: &str, value: i32) -> Result<(), Error> {
        let id = self.methods.int.get(
            self.value.env,
            &self.class,
            c"putInt",
            c"(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(id, key, Some(JValue { int: value }))
    }

    pub fn put_long(&mut self, key: &str, value: i64) -> Result<(), Error> {
        let id = self.methods.long.get(
            self.value.env,
            &self.class,
            c"putLong",
            c"(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(id, key, Some(JValue { long: value }))
    }

    pub fn put_float(&mut self, key: &str, value: f32) -> Result<(), Error> {
        let id = self.methods.float.get(
            self.value.env,
            &self.class,
            c"putFloat",
            c"(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(id, key, Some(JValue { float: value }))
    }

    pub fn put_boolean(&mut self, key: &str, value: bool) -> Result<(), Error> {
        let id = self.methods.boolean.get(
            self.value.env,
            &self.class,
            c"putBoolean",
            c"(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(
            id,
            key,
            Some(JValue {
                boolean: u8::from(value),
            }),
        )
    }

    pub fn remove(&mut self, key: &str) -> Result<(), Error> {
        let id = self.methods.remove.get(
            self.value.env,
            &self.class,
            c"remove",
            c"(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(id, key, None)
    }

    // Only the fixed Editor descriptors above can reach this call.
    fn put(&mut self, id: NonNull<c_void>, key: &str, second: Option<JValue>) -> Result<(), Error> {
        let env = self.value.env;
        let key = new_key(env, key)?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            second.unwrap_or(JValue { int: 0 }),
        ];
        // SAFETY: method descriptors above match the key and optional
        // value. remove reads only the first arg. The return is an Editor.
        let next = unsafe {
            call_object(
                env,
                self.value.ptr,
                id,
                &args,
                "SharedPreferences.Editor put/remove",
            )
        }?;
        // Keep the actual returned Editor; release the prior local handle.
        self.value = next;
        Ok(())
    }

    /// Publish changes to memory and request asynchronous disk persistence.
    /// Android does not return disk success here; pending writes can affect
    /// component transitions. Do not use as a per-frame persistence loop.
    pub fn apply(self) -> Result<(), Error> {
        let env = self.value.env;
        let id = self.methods.apply.get(env, &self.class, c"apply", c"()V")?;
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA slot.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: known no-argument Editor.apply.
        unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }

    /// Publish changes and synchronously report Android's disk-write result.
    /// This may perform disk IO; call off the Android UI thread.
    pub fn commit(self) -> Result<bool, Error> {
        let env = self.value.env;
        let id = self
            .methods
            .commit
            .get(env, &self.class, c"commit", c"()Z")?;
        let table = env.ready_table()?;
        // SAFETY: exact CallBooleanMethodA slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        // SAFETY: known no-argument Editor.commit.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(result != 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::valid_name;
    #[test]
    fn preferences_names_are_local_not_paths() {
        for valid in ["settings", "界面", "one.two"] {
            assert!(valid_name(valid));
        }
        for invalid in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
            assert!(!valid_name(invalid));
        }
    }
}
