//! App-private SharedPreferences with frame-scoped reads and explicit edits.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{
    calls::{BoundedUtf16Region, copy_string, copy_string_array_map, method_id, object_no_args, string_utf16_region_into},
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
    string_set: MethodCache,
    int: MethodCache,
    long: MethodCache,
    float: MethodCache,
    boolean: MethodCache,
    contains: MethodCache,
}

#[derive(Default)]
struct EditIds {
    string: MethodCache,
    string_set: MethodCache,
    int: MethodCache,
    long: MethodCache,
    float: MethodCache,
    boolean: MethodCache,
    remove: MethodCache,
    clear: MethodCache,
    apply: MethodCache,
    commit: MethodCache,
}

/// An exact Java preference string read into caller-provided UTF-16 storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferenceStringRead<'out> {
    Missing,
    Value(&'out [u16]),
    TooLong { required_utf16_units: usize },
}

/// Private preference object and its method IDs, scoped to this JNI frame.
#[doc(alias = "AppPreferences")]
pub struct SharedPreferences<'env, 'thread> {
    value: OwnedRef<'env, 'thread>,
    class: LocalClass<'env, 'thread>,
    methods: ReadIds,
}

/// Renamed to [`SharedPreferences`].
#[deprecated(note = "renamed to raw::android::SharedPreferences")]
pub type AppPreferences<'env, 'thread> = SharedPreferences<'env, 'thread>;
/// An edit transaction (`SharedPreferences.Editor`). Dropping without apply/commit does not publish changes.
#[doc(alias = "AppPreferenceEditor")]
pub struct SharedPreferencesEditor<'env, 'thread> {
    value: OwnedRef<'env, 'thread>,
    class: LocalClass<'env, 'thread>,
    methods: EditIds,
}
/// Renamed to [`SharedPreferencesEditor`].
#[deprecated(note = "renamed to raw::android::SharedPreferencesEditor")]
pub type AppPreferenceEditor<'env, 'thread> = SharedPreferencesEditor<'env, 'thread>;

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
    ) -> Result<SharedPreferences<'_, 'thread>, Error> {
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
        Ok(SharedPreferences {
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
            if args.is_empty() {
                core::ptr::null()
            } else {
                args.as_ptr()
            },
        )
    };
    env.owned_ref(value, delete, operation)
}

impl<'env, 'thread> SharedPreferences<'env, 'thread> {
    pub(super) fn into_instance(self) -> super::super::LocalInstance<'env, 'thread> {
        super::super::LocalInstance(self.value)
    }

    /// Get a string or the supplied nullable default. Wrong Java types raise
    /// ClassCastException, preserved as pending rather than silently coerced.
    pub fn string(&self, key: &str, default: Option<&str>) -> Result<Option<String>, Error> {
        self.string_value(key, default)?.map(copy_string).transpose()
    }

    /// Copy the full Java value without allocating an output String.
    /// A missing key, empty value and over-budget value remain distinct.
    /// Exact UTF-16 units, including unpaired surrogates, are preserved.
    /// Missing or oversized values do not write any caller storage; Android's
    /// wrong-type exception remains pending just as for `string`.
    pub fn string_utf16_into<'out>(
        &self, key: &str, scratch: &'out mut [u16],
    ) -> Result<PreferenceStringRead<'out>, Error> {
        let Some(value) = self.string_value(key, None)? else { return Ok(PreferenceStringRead::Missing); };
        // SAFETY: getString returned a live local Java String.
        match unsafe { string_utf16_region_into(self.value.env, value.ptr, scratch) }? {
            BoundedUtf16Region::Copied(units) => Ok(PreferenceStringRead::Value(units)),
            BoundedUtf16Region::TooLong(required_utf16_units) => {
                Ok(PreferenceStringRead::TooLong { required_utf16_units })
            }
        }
    }

    fn string_value(&self, key: &str, default: Option<&str>) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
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
            Ok(value) => Ok(Some(value)),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Read a private string set as a sorted, independent Rust snapshot.
    /// The Java Set returned by SharedPreferences is never mutated.
    /// Missing and empty sets are distinct; null entries are rejected.
    pub fn string_set(
        &self,
        key: &str,
        max_elements: usize,
        max_utf16_units: usize,
    ) -> Result<Option<Vec<String>>, Error> {
        let env = self.value.env;
        let id = self.methods.string_set.get(
            env,
            &self.class,
            c"getStringSet",
            c"(Ljava/lang/String;Ljava/util/Set;)Ljava/util/Set;",
        )?;
        let name = new_key(env, key)?;
        let args = [
            JValue {
                object: name.ptr.as_ptr(),
            },
            JValue {
                object: core::ptr::null_mut(),
            },
        ];
        // SAFETY: exact nullable Set getter, on this owned SharedPreferences.
        let set = match unsafe {
            call_object(
                env,
                self.value.ptr,
                id,
                &args,
                "SharedPreferences.getStringSet",
            )
        } {
            Ok(set) => set,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let class = env.find_class(c"java/util/Set")?;
        let size_id = method_id(env, &class, c"size", c"()I", "Set.size")?;
        let array_id = method_id(
            env,
            &class,
            c"toArray",
            c"([Ljava/lang/Object;)[Ljava/lang/Object;",
            "Set.toArray",
        )?;
        let string_class = env.find_class(c"java/lang/String")?;
        let table = env.ready_table()?;
        // SAFETY: typed int and array creation slots.
        let (size, new, delete) = unsafe {
            (
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).new_object_array).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let size = size.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let new = new.ok_or(Error::MissingFunction("NewObjectArray"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: no-argument Set.size on returned Set.
        let len = unsafe {
            size(
                env.ptr.as_ptr(),
                set.ptr.as_ptr(),
                size_id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if usize::try_from(len).map_err(|_| Error::ArrayTooLarge)? > max_elements {
            return Err(Error::ArrayTooLarge);
        }
        // SAFETY: a zero-length String[] directs Java to create the result
        // with the same reified component type. An incompatible value raises ArrayStoreException.
        let empty = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    0,
                    string_class.0.ptr.as_ptr(),
                    core::ptr::null_mut(),
                )
            },
            delete,
            "NewObjectArray String",
        )?;
        let args = [JValue {
            object: empty.ptr.as_ptr(),
        }];
        // SAFETY: exact Set.toArray(T[]) Java contract. This set belongs to
        // SharedPreferences, and neither this bridge nor app callers may mutate it.
        let array = unsafe { call_object(env, set.ptr, array_id, &args, "Set.toArray String[]") }?;
        // Keep the first pass's validation/error precedence: even after a
        // null element, decode the rest and enforce the original budgets.
        // The set only publishes non-null strings, so no intermediate
        // Vec<Option<String>> or second reservation is necessary.
        let mut saw_null = false;
        let mut out = unsafe {
            copy_string_array_map(array, max_elements, max_utf16_units, |value| {
                saw_null |= value.is_none();
                value
            })
        }?;
        if saw_null {
            return Err(Error::InvalidPreferenceValue);
        }
        out.sort_unstable();
        Ok(Some(out))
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

    pub fn edit(&self) -> Result<SharedPreferencesEditor<'env, 'thread>, Error> {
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
        Ok(SharedPreferencesEditor {
            value,
            class,
            methods: EditIds::default(),
        })
    }
}

impl SharedPreferencesEditor<'_, '_> {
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

    /// Stage a private string set. Duplicates are eliminated using the
    /// normal Java HashSet contract; applying remains explicit.
    pub fn put_string_set(&mut self, key: &str, values: &[&str]) -> Result<(), Error> {
        let env = self.value.env;
        let class = env.find_class(c"java/util/HashSet")?;
        let constructor = method_id(env, &class, c"<init>", c"()V", "HashSet constructor")?;
        let add_id = method_id(env, &class, c"add", c"(Ljava/lang/Object;)Z", "HashSet.add")?;
        let table = env.ready_table()?;
        // SAFETY: exact NewObjectA, CallBooleanMethodA and deletion slots.
        let (new, add, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let add = add.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact no-argument HashSet constructor.
        let set = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    constructor.as_ptr(),
                    core::ptr::null(),
                )
            },
            delete,
            "HashSet",
        )?;
        for value in values {
            let text = new_key(env, value)?;
            let args = [JValue {
                object: text.ptr.as_ptr(),
            }];
            // SAFETY: String is a Java Object; HashSet.add copies reference.
            unsafe {
                add(
                    env.ptr.as_ptr(),
                    set.ptr.as_ptr(),
                    add_id.as_ptr(),
                    args.as_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        let id = self.methods.string_set.get(
            env,
            &self.class,
            c"putStringSet",
            c"(Ljava/lang/String;Ljava/util/Set;)Landroid/content/SharedPreferences$Editor;",
        )?;
        self.put(
            id,
            key,
            Some(JValue {
                object: set.ptr.as_ptr(),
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

    /// Stage clearing this one app-private preferences file. Like Android's
    /// ordinary Editor contract, clear is applied before pending puts, and
    /// no changes become visible until the caller applies or commits.
    pub fn clear(&mut self) -> Result<(), Error> {
        let env = self.value.env;
        let id = self.methods.clear.get(
            env,
            &self.class,
            c"clear",
            c"()Landroid/content/SharedPreferences$Editor;",
        )?;
        // SAFETY: exact no-argument Editor.clear on owned matching object.
        self.value = unsafe {
            call_object(
                env,
                self.value.ptr,
                id,
                &[],
                "SharedPreferences.Editor.clear",
            )
        }?;
        Ok(())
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
