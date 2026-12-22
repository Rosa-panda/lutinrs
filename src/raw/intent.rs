//! Scoped Intent metadata and UTF-16 decoding for the typed Android API.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// The current Intent returned by a live Android Activity.
/// This reference is local to the current JNI frame and not a snapshot
/// of extras if another part of the app mutates that same Java object.
pub struct ActivityIntent<'env, 'thread> {
    reader: NamedExtras<'env, 'thread>,
    _intent: OwnedRef<'env, 'thread>,
}

impl ActivityIntent<'_, '_> {
    /// Android returns the supplied default when no int extra matches.
    pub fn int_extra(&self, name: &str, default: i32) -> Result<i32, Error> {
        self.reader.int_extra(name, default)
    }

    /// None for an absent, null or non-string extra; Some("") for an empty
    /// string. Unpaired UTF-16 surrogates return an error rather than
    /// silently changing input. Java exceptions remain pending.
    pub fn string_extra(&self, name: &str) -> Result<Option<String>, Error> {
        self.reader.string_extra(name)
    }
}

impl<'thread> Env<'thread> {
    /// Read Activity.getIntent() without transferring ownership of Activity.
    ///
    /// # Safety
    /// The argument must be a live JNI reference to android.app.Activity in
    /// this VM, valid and usable on this thread through this call.
    pub unsafe fn activity_intent(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<ActivityIntent<'_, 'thread>>, Error> {
        let class = self.find_class(c"android/app/Activity")?;
        let method = method_id(
            self,
            &class,
            c"getIntent",
            c"()Landroid/content/Intent;",
            "Activity.getIntent method ID",
        )?;
        let table = self.table()?;
        // SAFETY: read the stable, typed JNI table entries.
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: caller guarantees the receiver; getIntent takes no args.
        let value = unsafe {
            call(
                self.ptr.as_ptr(),
                activity.as_ptr(),
                method.as_ptr(),
                core::ptr::null(),
            )
        };
        let intent = match self.owned_ref(value, delete, "Activity.getIntent") {
            Ok(intent) => intent,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let class = self.find_class(c"android/content/Intent")?;
        // SAFETY: owned local Intent outlives reader use and matches class.
        let reader = unsafe { NamedExtras::new(self, intent.ptr, &class) }?;
        Ok(Some(ActivityIntent {
            reader,
            _intent: intent,
        }))
    }
}

// Shared with the desktop JVM fixture, which supplies its own compatible Java receiver.
pub(crate) struct NamedExtras<'env, 'thread> {
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    int: NonNull<c_void>,
    string: NonNull<c_void>,
}

impl<'env, 'thread> NamedExtras<'env, 'thread> {
    /// Caller guarantees a live instance of the given class in env for
    /// all uses of this object. Method descriptors are resolved once.
    pub(crate) unsafe fn new(
        env: &'env Env<'thread>,
        receiver: NonNull<c_void>,
        class: &LocalClass<'_, 'thread>,
    ) -> Result<Self, Error> {
        let int = method_id(
            env,
            class,
            c"getIntExtra",
            c"(Ljava/lang/String;I)I",
            "getIntExtra method ID",
        )?;
        let string = method_id(
            env,
            class,
            c"getStringExtra",
            c"(Ljava/lang/String;)Ljava/lang/String;",
            "getStringExtra method ID",
        )?;
        Ok(Self {
            env,
            receiver,
            int,
            string,
        })
    }

    pub(crate) fn int_extra(&self, name: &str, default: i32) -> Result<i32, Error> {
        let env = self.env;
        let key = new_key(env, name)?;
        let table = env.table()?;
        // SAFETY: slot 51 is CallIntMethodA.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { int: default },
        ];
        // SAFETY: new guarantees receiver; the fixed descriptor requires String and int.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                self.receiver.as_ptr(),
                self.int.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(result)
        }
    }

    pub(crate) fn string_extra(&self, name: &str) -> Result<Option<String>, Error> {
        let env = self.env;
        let key = new_key(env, name)?;
        let table = env.table()?;
        // SAFETY: read the stable, typed entries.
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: key.ptr.as_ptr(),
        }];
        // SAFETY: new guarantees receiver; exact descriptor requires a String argument
        // and returns java.lang.String or null.
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                self.receiver.as_ptr(),
                self.string.as_ptr(),
                args.as_ptr(),
            )
        };
        match env.owned_ref(value, delete, "getStringExtra") {
            Ok(value) => copy_string(value).map(Some),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn method_id(
    env: &Env<'_>,
    class: &LocalClass<'_, '_>,
    name: &CStr,
    signature: &CStr,
    operation: &'static str,
) -> Result<NonNull<c_void>, Error> {
    let table = env.ready_table()?;
    // SAFETY: slot 33 is GetMethodID and all private callers pass a class
    // from this env with live JNI C strings for the known descriptors.
    let get = unsafe { addr_of!((*table).get_method_id).read() }
        .ok_or(Error::MissingFunction("GetMethodID"))?;
    let id = unsafe {
        get(
            env.ptr.as_ptr(),
            class.0.ptr.as_ptr(),
            name.as_ptr(),
            signature.as_ptr(),
        )
    };
    env.checked_pointer(id, operation)
}

fn new_key<'env, 'thread>(
    env: &'env Env<'thread>,
    name: &str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    let key: Vec<_> = name.encode_utf16().collect();
    let len = i32::try_from(key.len()).map_err(|_| Error::StringTooLong)?;
    // SAFETY: stable entries NewString and DeleteLocalRef.
    let (new, delete) = unsafe {
        (
            addr_of!((*table).new_string).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let new = new.ok_or(Error::MissingFunction("NewString"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: live input has exactly len UTF-16 units. Even an empty Vec
    // has a non-null aligned pointer and no units are read at length zero.
    let value = unsafe { new(env.ptr.as_ptr(), key.as_ptr(), len) };
    env.owned_ref(value, delete, "NewString")
}

fn copy_string(value: OwnedRef<'_, '_>) -> Result<String, Error> {
    let env = value.env;
    let table = env.ready_table()?;
    // SAFETY: the caller obtained a String via an exact return descriptor.
    let (len, copy) = unsafe {
        (
            addr_of!((*table).get_string_length).read(),
            addr_of!((*table).get_string_region).read(),
        )
    };
    let len = len.ok_or(Error::MissingFunction("GetStringLength"))?;
    let len = unsafe { len(env.ptr.as_ptr(), value.ptr.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    let size = usize::try_from(len).map_err(|_| Error::StringTooLong)?;
    if size == 0 {
        return Ok(String::new());
    }
    let copy = copy.ok_or(Error::MissingFunction("GetStringRegion"))?;
    let mut units = vec![0_u16; size];
    // SAFETY: String is immutable; the region length just returned by the
    // JVM fits in the live output buffer of size UTF-16 units.
    unsafe {
        copy(
            env.ptr.as_ptr(),
            value.ptr.as_ptr(),
            0,
            len,
            units.as_mut_ptr(),
        )
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    String::from_utf16(&units).map_err(|_| Error::InvalidUtf16)
}
