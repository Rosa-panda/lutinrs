//! Scoped Intent metadata and UTF-16 decoding for the typed Android API.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::calls::{copy_string, method_id, object_no_args};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// The current Intent returned by a live Android Activity.
/// This reference is local to the current JNI frame and not a snapshot
/// of extras if another part of the app mutates that same Java object.
pub struct ActivityIntent<'env, 'thread> {
    reader: NamedExtras<'env, 'thread>,
    intent: OwnedRef<'env, 'thread>,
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

    /// Read the optional action assigned to the current Intent.
    pub fn action(&self) -> Result<Option<String>, Error> {
        self.text_metadata(c"getAction")
    }

    /// Read the optional data URI as supplied by Android, without opening it,
    /// resolving providers, or interpreting it as a trusted input.
    pub fn data_string(&self) -> Result<Option<String>, Error> {
        self.text_metadata(c"getDataString")
    }

    /// Read the explicit MIME type without resolving a content provider.
    pub fn mime_type(&self) -> Result<Option<String>, Error> {
        self.text_metadata(c"getType")
    }

    fn text_metadata(&self, getter: &CStr) -> Result<Option<String>, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        // SAFETY: the Intent guard owns the matching live receiver; only
        // the three known zero-argument String getters are passed here.
        unsafe { read_text_metadata(env, self.intent.ptr, &class, getter) }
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
        Ok(Some(ActivityIntent { reader, intent }))
    }
}

/// Caller supplies a live receiver with the matching zero-argument String getter.
pub(crate) unsafe fn read_text_metadata(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    getter: &CStr,
) -> Result<Option<String>, Error> {
    // SAFETY: caller guarantees the receiver, method name and exact descriptor.
    match unsafe {
        object_no_args(
            env,
            receiver,
            class,
            getter,
            c"()Ljava/lang/String;",
            "Intent string metadata",
        )
    } {
        Ok(value) => copy_string(value).map(Some),
        Err(Error::NullResult(_)) => Ok(None),
        Err(error) => Err(error),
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
