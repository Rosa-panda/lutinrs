//! Scoped Intent metadata and UTF-16 decoding for the typed Android API.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::calls::{BoundedJavaString, copy_string, copy_string_array, copy_string_bounded, copy_string_under_budget, method_id, object_no_args};
use super::MainThread;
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

    /// Read an explicit plain String extra, with a caller-selected UTF-16
    /// unit budget checked before copying. Missing or non-string is None;
    /// empty strings remain distinct. Over-budget is Error::StringTooLong.
    /// Never coerces other types or follows content URIs.
    pub fn string_extra_bounded(
        &self, name: &str, max_utf16_units: usize,
    ) -> Result<Option<String>, Error> {
        self.reader.string_extra_bounded(name, max_utf16_units)
    }

    /// Android returns the default when no boolean extra of this name matches.
    pub fn bool_extra(&self, name: &str, default: bool) -> Result<bool, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        // SAFETY: the owned live Intent matches the platform declaration.
        unsafe { read_bool_extra(env, self.intent.ptr, &class, name, Some(default)) }
    }

    /// Test whether the key exists, independent of the extra's type or value.
    pub fn has_extra(&self, name: &str) -> Result<bool, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        // SAFETY: the owned live Intent matches the platform declaration.
        unsafe { read_bool_extra(env, self.intent.ptr, &class, name, None) }
    }

    /// Read the signed 64-bit Android long value or the supplied default.
    pub fn long_extra(&self, name: &str, default: i64) -> Result<i64, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        // SAFETY: the owned live Intent matches the platform declaration.
        unsafe { read_long_extra(env, self.intent.ptr, &class, name, default) }
    }

    /// Read the typed float extra without integer conversion or coercion.
    pub fn float_extra(&self, name: &str, default: f32) -> Result<f32, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(
            env,
            &class,
            c"getFloatExtra",
            c"(Ljava/lang/String;F)F",
            "Intent float extra",
        )?;
        let key = new_key(env, name)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallFloatMethodA signature and matching live Intent.
        let call = unsafe { addr_of!((*table).call_float_method_a).read() }
            .ok_or(Error::MissingFunction("CallFloatMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { float: default },
        ];
        // SAFETY: exact String/float method signature and live arguments.
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                self.intent.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(value)
        }
    }

    /// Read the typed double extra without integer conversion or coercion.
    pub fn double_extra(&self, name: &str, default: f64) -> Result<f64, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(
            env,
            &class,
            c"getDoubleExtra",
            c"(Ljava/lang/String;D)D",
            "Intent double extra",
        )?;
        let key = new_key(env, name)?;
        let table = env.ready_table()?;
        // SAFETY: exact CallDoubleMethodA signature and matching live Intent.
        let call = unsafe { addr_of!((*table).call_double_method_a).read() }
            .ok_or(Error::MissingFunction("CallDoubleMethodA"))?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue { double: default },
        ];
        // SAFETY: exact String/double method signature and live arguments.
        let value = unsafe {
            call(
                env.ptr.as_ptr(),
                self.intent.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(value)
        }
    }

    /// Copy an optional byte-array extra, rejecting arrays larger than
    /// max_bytes before allocating. Missing and empty arrays are distinct.
    /// No object deserialization is performed.
    pub fn byte_array_extra(&self, name: &str, max_bytes: usize) -> Result<Option<Vec<u8>>, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(
            env,
            &class,
            c"getByteArrayExtra",
            c"(Ljava/lang/String;)[B",
            "Intent.getByteArrayExtra",
        )?;
        let key = new_key(env, name)?;
        let table = env.ready_table()?;
        // SAFETY: exact object, length, byte-region and delete slots.
        let (call, length, get, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).get_array_length).read(),
                addr_of!((*table).get_byte_array_region).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let get = get.ok_or(Error::MissingFunction("GetByteArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: key.ptr.as_ptr(),
        }];
        // SAFETY: exact String -> byte[] signature and owned receiver.
        let raw = unsafe {
            call(
                env.ptr.as_ptr(),
                self.intent.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let array = match env.owned_ref(raw, delete, "Intent.getByteArrayExtra") {
            Ok(array) => array,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        // SAFETY: framework method returned a live byte[].
        let len = unsafe { length(env.ptr.as_ptr(), array.ptr.as_ptr()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        let len = usize::try_from(len).map_err(|_| Error::ArrayTooLarge)?;
        if len > max_bytes {
            return Err(Error::ArrayTooLarge);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| Error::ArrayAllocationFailed)?;
        out.resize(len, 0u8);
        if len != 0 {
            // SAFETY: destination and source each have len bytes and JNI
            // copies synchronously; uint8 and jbyte have the same bits.
            unsafe {
                get(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    0,
                    len as i32,
                    out.as_mut_ptr().cast(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(Some(out))
    }

    /// Copy an optional int-array extra, rejecting arrays larger than
    /// max_elements before allocating. Missing and empty arrays are distinct.
    /// No object deserialization is performed.
    pub fn int_array_extra(
        &self,
        name: &str,
        max_elements: usize,
    ) -> Result<Option<Vec<i32>>, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(
            env,
            &class,
            c"getIntArrayExtra",
            c"(Ljava/lang/String;)[I",
            "Intent.getIntArrayExtra",
        )?;
        let key = new_key(env, name)?;
        let table = env.ready_table()?;
        // SAFETY: exact object, length, int-region and delete slots.
        let (call, length, get, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).get_array_length).read(),
                addr_of!((*table).get_int_array_region).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let get = get.ok_or(Error::MissingFunction("GetIntArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: key.ptr.as_ptr(),
        }];
        // SAFETY: exact String -> int[] signature and owned receiver.
        let raw = unsafe {
            call(
                env.ptr.as_ptr(),
                self.intent.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let array = match env.owned_ref(raw, delete, "Intent.getIntArrayExtra") {
            Ok(array) => array,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        // SAFETY: framework method returned a live int[].
        let len = unsafe { length(env.ptr.as_ptr(), array.ptr.as_ptr()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        let len = usize::try_from(len).map_err(|_| Error::ArrayTooLarge)?;
        if len > max_elements {
            return Err(Error::ArrayTooLarge);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| Error::ArrayAllocationFailed)?;
        out.resize(len, 0i32);
        if len != 0 {
            // SAFETY: destination and source each have len elements and JNI
            // copies synchronously using the exact fixed-width element type.
            unsafe {
                get(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    0,
                    len as i32,
                    out.as_mut_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(Some(out))
    }

    /// Copy an optional long-array extra, rejecting arrays larger than
    /// max_elements before allocating. Missing and empty arrays are distinct.
    /// No object deserialization is performed.
    pub fn long_array_extra(
        &self,
        name: &str,
        max_elements: usize,
    ) -> Result<Option<Vec<i64>>, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(
            env,
            &class,
            c"getLongArrayExtra",
            c"(Ljava/lang/String;)[J",
            "Intent.getLongArrayExtra",
        )?;
        let key = new_key(env, name)?;
        let table = env.ready_table()?;
        // SAFETY: exact object, length, long-region and delete slots.
        let (call, length, get, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).get_array_length).read(),
                addr_of!((*table).get_long_array_region).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let length = length.ok_or(Error::MissingFunction("GetArrayLength"))?;
        let get = get.ok_or(Error::MissingFunction("GetLongArrayRegion"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: key.ptr.as_ptr(),
        }];
        // SAFETY: exact String -> long[] signature and owned receiver.
        let raw = unsafe {
            call(
                env.ptr.as_ptr(),
                self.intent.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let array = match env.owned_ref(raw, delete, "Intent.getLongArrayExtra") {
            Ok(array) => array,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        // SAFETY: framework method returned a live long[].
        let len = unsafe { length(env.ptr.as_ptr(), array.ptr.as_ptr()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        let len = usize::try_from(len).map_err(|_| Error::ArrayTooLarge)?;
        if len > max_elements {
            return Err(Error::ArrayTooLarge);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| Error::ArrayAllocationFailed)?;
        out.resize(len, 0i64);
        if len != 0 {
            // SAFETY: destination and source each have len elements and JNI
            // copies synchronously using the exact fixed-width element type.
            unsafe {
                get(
                    env.ptr.as_ptr(),
                    array.ptr.as_ptr(),
                    0,
                    len as i32,
                    out.as_mut_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
        }
        Ok(Some(out))
    }

    /// Copy a String[] extra into Rust, preserving null elements and empty
    /// arrays. Both element count and aggregate UTF-16 length are bounded
    /// before allocation/copy. No arbitrary object decoding is performed.
    pub fn string_array_extra(
        &self,
        name: &str,
        max_elements: usize,
        max_utf16_units: usize,
    ) -> Result<Option<Vec<Option<String>>>, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(
            env,
            &class,
            c"getStringArrayExtra",
            c"(Ljava/lang/String;)[Ljava/lang/String;",
            "Intent.getStringArrayExtra",
        )?;
        let key = new_key(env, name)?;
        let table = env.ready_table()?;
        // SAFETY: exact typed JNI array and object call slots.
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
        // SAFETY: exact String[] result descriptor and live Intent.
        let raw = unsafe {
            call(
                env.ptr.as_ptr(),
                self.intent.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let array = match env.owned_ref(raw, delete, "Intent.getStringArrayExtra") {
            Ok(array) => array,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        // SAFETY: exact getStringArrayExtra return descriptor is String[].
        unsafe { copy_string_array(array, max_elements, max_utf16_units) }.map(Some)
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

    pub(super) fn data_string_under_budget(&self, utf16_units: usize) -> Result<Option<BoundedJavaString>, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        // SAFETY: this guard owns a live Intent and the getter returns a nullable String.
        match unsafe { object_no_args(env, self.intent.ptr, &class, c"getDataString",
            c"()Ljava/lang/String;", "Intent.getDataString") } {
            Ok(value) => copy_string_under_budget(value, utf16_units).map(Some),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn picker_clip_uris(&self, max_items: i32) -> Result<Vec<String>, Error> {
        super::incoming_share::picker_clip_uris(self.reader.env, self.intent.ptr, max_items)
    }

    /// Read one already-delivered image ACTION_SEND with an explicit
    /// EXTRA_STREAM. API 34+ only; older Android is reported separately.
    /// Does not read companion text, fall back to ClipData, handle lists,
    /// open a provider, take a grant, or choose a recipient.
    pub fn incoming_image_share(
        &self,
    ) -> Result<super::incoming_share::IncomingImageShareResult, Error> {
        super::incoming_share::inspect_image_share(self.reader.env, self.intent.ptr, || {
            self.has_extra("android.intent.extra.STREAM")
        })
    }

    /// Read an already-delivered image SEND_MULTIPLE typed stream list on
    /// API 34+. At most eight content URIs, 4096 UTF-16 units each and
    /// 16,384 total. Rejects all of a malformed list; no partial result,
    /// fallback, provider open, grant or dispatch.
    pub fn incoming_image_shares(
        &self,
    ) -> Result<super::incoming_share::IncomingImageSharesResult, Error> {
        super::incoming_share::inspect_image_shares(self.reader.env, self.intent.ptr, || {
            self.has_extra("android.intent.extra.STREAM")
        })
    }

    /// Opt in to URI-only ClipData fallback on an already-delivered
    /// image SEND or SEND_MULTIPLE. Never used when EXTRA_STREAM is
    /// present, even if its value is null or malformed. One item for
    /// SEND, at most eight for SEND_MULTIPLE; no provider or grant work.
    pub fn incoming_image_clip(
        &self,
    ) -> Result<super::incoming_share::IncomingImageClipResult, Error> {
        super::incoming_share::inspect_image_clip(self.reader.env, self.intent.ptr, || {
            self.has_extra("android.intent.extra.STREAM")
        })
    }

    /// Inspect an incoming ACTION_DIAL as a plain, untrusted dial-screen
    /// prefill. Does not launch the dialer, resolve contacts, or place calls.
    pub fn incoming_plain_dial(&self) -> Result<super::dialer::IncomingDialIntent, Error> {
        super::dialer::inspect_incoming_dial(self.reader.env, self.intent.ptr)
    }

    /// Read the flags returned on this exact Intent without granting access.
    pub fn flags(&self) -> Result<i32, Error> {
        let env = self.reader.env;
        let class = env.find_class(c"android/content/Intent")?;
        let id = method_id(env, &class, c"getFlags", c"()I", "Intent flags")?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI slot for a no-argument int method; this owns
        // the live Intent receiver in the current frame.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let value = unsafe { call(env.ptr.as_ptr(), self.intent.ptr.as_ptr(), id.as_ptr(), core::ptr::null()) };
        if env.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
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
    /// Borrow any live Android Intent received in this JNI frame (e.g.
    /// a receiver callback), creating a distinct local reference.
    /// The returned typed view never takes ownership of the caller's handle.
    /// # Safety
    /// intent must be a live android.content.Intent reference usable on this
    /// thread and VM throughout this call.
    pub unsafe fn borrow_intent(
        &self,
        intent: NonNull<c_void>,
    ) -> Result<ActivityIntent<'_, 'thread>, Error> {
        let table = self.ready_table()?;
        // SAFETY: exact NewLocalRef and DeleteLocalRef slots.
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: caller supplied a live Intent.
        let ptr = unsafe { new(self.ptr.as_ptr(), intent.as_ptr()) };
        let intent = self.owned_ref(ptr, delete, "NewLocalRef Intent")?;
        let class = self.find_class(c"android/content/Intent")?;
        // SAFETY: owned Intent matches the exact Java class.
        let reader = unsafe { NamedExtras::new(self, intent.ptr, &class) }?;
        Ok(ActivityIntent { reader, intent })
    }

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

impl MainThread<'_, '_> {
    /// Change the Intent returned by Activity.getIntent, without dispatching it.
    /// Android retains the same Java object; no extras or URI grants are copied.
    /// This uses the one-argument setIntent; it does not retain caller identity.
    /// # Safety
    /// The Activity and Intent must belong to the same VM and be usable in
    /// this main-thread frame. The Activity must belong to the calling app.
    pub unsafe fn replace_activity_intent(
        &self,
        activity: NonNull<c_void>,
        intent: &ActivityIntent<'_, '_>,
    ) -> Result<(), Error> {
        // SAFETY: the Activity and Intent are live in the caller's main-thread frame.
        unsafe { self.set_activity_intent(activity, intent, None) }
    }

    /// Retain the callback's Intent and its framework-provided ComponentCaller (API 35+).
    /// Returns false before API 35 without changing either. This does not share
    /// identity, compare callers, inspect their data, or grant URI access.
    /// Android's IllegalStateException outside the callback is left pending.
    /// # Safety
    /// Use the same app-owned Activity and live same-VM Intent from the
    /// current onNewIntent callback, in its main-thread JNI frame.
    pub unsafe fn replace_activity_intent_with_current_caller(
        &self,
        activity: NonNull<c_void>,
        intent: &ActivityIntent<'_, '_>,
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? < 35 {
            return Ok(false);
        }
        let class = env.find_class(c"android/app/Activity")?;
        // SAFETY: exact Android 15 method on the live Activity; Java decides
        // whether a current callback attribution exists.
        let caller = unsafe {
            object_no_args(
                env,
                activity,
                &class,
                c"getCurrentCaller",
                c"()Landroid/app/ComponentCaller;",
                "Activity.getCurrentCaller",
            )
        }?;
        // SAFETY: all three references belong to the same live main-thread frame.
        unsafe { self.set_activity_intent(activity, intent, Some(caller.ptr)) }?;
        Ok(true)
    }

    unsafe fn set_activity_intent(
        &self,
        activity: NonNull<c_void>,
        intent: &ActivityIntent<'_, '_>,
        caller: Option<NonNull<c_void>>,
    ) -> Result<(), Error> {
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        let descriptor = if caller.is_some() {
            c"(Landroid/content/Intent;Landroid/app/ComponentCaller;)V"
        } else {
            c"(Landroid/content/Intent;)V"
        };
        let method = method_id(env, &class, c"setIntent", descriptor, "Activity.setIntent")?;
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA JNI slot and matching argument prefix.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [
            JValue {
                object: intent.intent.ptr.as_ptr(),
            },
            JValue {
                object: caller.map_or(core::ptr::null_mut(), NonNull::as_ptr),
            },
        ];
        // SAFETY: the descriptor selects the exact one- or two-object signature,
        // and the caller supplies live references for the selected overload.
        unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                method.as_ptr(),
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

/// Caller supplies a live receiver matching the Intent boolean getter declarations.
/// Some(default) selects getBooleanExtra; None selects hasExtra.
pub(crate) unsafe fn read_bool_extra(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &str,
    default: Option<bool>,
) -> Result<bool, Error> {
    let key = new_key(env, name)?;
    let (method, signature) = if default.is_some() {
        (c"getBooleanExtra", c"(Ljava/lang/String;Z)Z")
    } else {
        (c"hasExtra", c"(Ljava/lang/String;)Z")
    };
    let id = method_id(
        env,
        class,
        method,
        signature,
        "Intent boolean extra method ID",
    )?;
    let table = env.table()?;
    // SAFETY: slot 39 is CallBooleanMethodA with a JNI jboolean result.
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
    // SAFETY: the method descriptor matches the first argument and, for
    // getBooleanExtra only, the second. hasExtra reads only one argument.
    let result = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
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

/// Caller supplies a live receiver matching Intent.getLongExtra.
pub(crate) unsafe fn read_long_extra(
    env: &Env<'_>,
    receiver: NonNull<c_void>,
    class: &LocalClass<'_, '_>,
    name: &str,
    default: i64,
) -> Result<i64, Error> {
    let key = new_key(env, name)?;
    let id = method_id(
        env,
        class,
        c"getLongExtra",
        c"(Ljava/lang/String;J)J",
        "Intent long extra method ID",
    )?;
    let table = env.table()?;
    // SAFETY: slot 54 is CallLongMethodA with a signed 64-bit JNI result.
    let call = unsafe { addr_of!((*table).call_long_method_a).read() }
        .ok_or(Error::MissingFunction("CallLongMethodA"))?;
    let args = [
        JValue {
            object: key.ptr.as_ptr(),
        },
        JValue { long: default },
    ];
    // SAFETY: the caller's receiver and exact String/long signature match.
    let result = unsafe {
        call(
            env.ptr.as_ptr(),
            receiver.as_ptr(),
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
        self.string_extra_bounded(name, usize::MAX)
    }

    fn string_extra_bounded(
        &self, name: &str, max_utf16_units: usize,
    ) -> Result<Option<String>, Error> {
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
            Ok(value) => copy_string_bounded(value, max_utf16_units).map(|(text, _)| Some(text)),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

const INLINE_KEY_BYTES: usize = 64;

// Keep heap conversion out of the common short helper. ASCII can reserve
// exactly one UTF-16 unit per byte, including medium-length values; samples
// bypass the full ASCII test on common mixed text.
#[inline(never)]
fn heap_key_units(name: &str) -> Vec<u16> {
    let bytes = name.as_bytes();
    let len = bytes.len();
    if bytes[0].is_ascii()
        && bytes[len / 4].is_ascii()
        && bytes[len / 2].is_ascii()
        && bytes[len - 1 - len / 4].is_ascii()
        && bytes[len - 1].is_ascii()
        && bytes.is_ascii()
    {
        return bytes.iter().copied().map(u16::from).collect();
    }
    // Dense three-byte BMP text can use one exact allocation and a
    // branch-free extraction of the three UTF-8 payload bytes per unit.
    // The input is a valid str: if every third byte starts a three-byte
    // scalar, each triple is complete and cannot encode a surrogate.
    if len >= 96 && len.is_multiple_of(3) && bytes[0] & 0xf0 == 0xe0 {
        let (triples, _) = bytes.as_chunks::<3>();
        let is_bmp_lead = |triple: &[u8; 3]| triple[0] & 0xf0 == 0xe0;
        let count = triples.len();
        let (blocks, tail) = bytes.as_chunks::<24>();
        if is_bmp_lead(&triples[count / 4])
            && is_bmp_lead(&triples[count / 2])
            && is_bmp_lead(&triples[count - 1 - count / 4])
            && is_bmp_lead(&triples[count - 1])
            && blocks.iter().all(|block| {
                let (words, _) = block.as_chunks::<8>();
                let a = u64::from_le_bytes(words[0]);
                let b = u64::from_le_bytes(words[1]);
                let c = u64::from_le_bytes(words[2]);
                // The lead byte moves by one lane in each successive
                // eight-byte word; eight complete triples make 24 bytes.
                ((a ^ 0x00e0_0000_e000_00e0) & 0x00f0_0000_f000_00f0)
                    | ((b ^ 0xe000_00e0_0000_e000) & 0xf000_00f0_0000_f000)
                    | ((c ^ 0x0000_e000_00e0_0000) & 0x0000_f000_00f0_0000) == 0
            })
            && tail.as_chunks::<3>().0.iter().all(is_bmp_lead)
        {
            return triples.iter().map(|triple| {
                (u16::from(triple[0] & 0x0f) << 12)
                    | (u16::from(triple[1] & 0x3f) << 6)
                    | u16::from(triple[2] & 0x3f)
            }).collect();
        }
    }
    name.encode_utf16().collect()
}

// UTF-8 byte length bounds the number of UTF-16 units of a Rust str.
// Use caller-owned aligned scratch for small strings, and keep the
// heap conversion for anything larger.
fn key_utf16<'a>(name: &str, scratch: &'a mut [u16; INLINE_KEY_BYTES]) -> std::borrow::Cow<'a, [u16]> {
    use std::borrow::Cow;
    if name.len() > scratch.len() {
        return Cow::Owned(heap_key_units(name));
    }
    if name.is_ascii() {
        for (slot, &byte) in scratch.iter_mut().zip(name.as_bytes()) {
            *slot = u16::from(byte);
        }
        return Cow::Borrowed(&scratch[..name.len()]);
    }
    let mut len = 0;
    for unit in name.encode_utf16() {
        scratch[len] = unit;
        len += 1;
    }
    Cow::Borrowed(&scratch[..len])
}

pub(super) fn new_key<'env, 'thread>(
    env: &'env Env<'thread>,
    name: &str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    let mut scratch = [0_u16; INLINE_KEY_BYTES];
    let key = key_utf16(name, &mut scratch);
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
    // SAFETY: live input has exactly len UTF-16 units and a non-null
    // aligned pointer. No units are read at length zero.
    let value = unsafe { new(env.ptr.as_ptr(), key.as_ptr(), len) };
    env.owned_ref(value, delete, "NewString")
}

#[cfg(test)]
#[test]
fn key_utf16_inline_preserves_exact_units_and_heap_boundary() {
    use std::borrow::Cow;
    let mut scratch = [0xa5a5; INLINE_KEY_BYTES];
    fn check(text:&str,scratch:&mut [u16;INLINE_KEY_BYTES]) {
        let expected:Vec<_>=text.encode_utf16().collect();
        let actual=key_utf16(text,scratch);
        assert_eq!(actual.as_ref(),expected);
        assert!(actual.as_ptr().is_aligned());
        assert_eq!(matches!(actual,Cow::Borrowed(_)),text.len()<=INLINE_KEY_BYTES);
    }
    for text in ["","A","hello", "\0", "中文", "🦀", "A\0中😀", "e\u{301}", "末", "𐍈"] {
        check(text,&mut scratch);
    }
    for count in 0..=70 {
        for sample in ["a","\0","中","é","😀","a中🦀"] {
            check(&sample.repeat(count),&mut scratch);
        }
    }
    for len in [65,127,128,129,511,512,513,1024,16384,65536] {
        let ascii:String=(0..len).map(|i| char::from((i%128) as u8)).collect();
        check(&ascii,&mut scratch);
        for pos in [0,len/3,len/2,len] {
            let mixed=format!("{}🦀{}",&ascii[..pos],&ascii[pos..]);
            check(&mixed,&mut scratch);
        }
    }
    // The heap ASCII specialization also covers the former gap between
    // the inline scratch and the old 512-byte fast-path threshold.
    for len in (INLINE_KEY_BYTES + 1)..512 {
        let ascii: String = (0..len).map(|i| char::from((i % 128) as u8)).collect();
        check(&ascii, &mut scratch);
        let mut mixed = ascii.clone();
        mixed.insert_str(len / 2, "中🦀");
        check(&mixed, &mut scratch);
    }
    let mut seed=1_u32;
    let mut text=String::new();
    for _ in 0..512 {
        seed=seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let scalar=char::from_u32(seed % 0x11_0000).unwrap_or('\u{fffd}');
        text.push(scalar);
        check(&text,&mut scratch);
        if text.len()>96 {text.clear();}
    }
}

#[cfg(test)]
#[test]
fn heap_key_three_byte_blocks_keep_all_scalars_and_reject_mixed_boundaries() {
    let all: Vec<char> = (0x800..=0xffff).filter_map(char::from_u32).collect();
    for chunk in all.chunks(511) {
        let text: String = chunk.iter().collect();
        let expected: Vec<_> = text.encode_utf16().collect();
        assert_eq!(heap_key_units(&text), expected);
    }
    // Replacement spans deliberately preserve a byte length divisible
    // by three. A non-three-byte lead in any mask lane must force the
    // general decoder, including the last partial 24-byte block.
    for count in [32, 33, 63, 64, 65, 127, 128, 129] {
        for at in 0..=count {
            for inserted in ["abc", "éx", "😀ab", "\0ab", "ééé"] {
                let text = format!("{}{inserted}{}", "中".repeat(at), "日".repeat(count - at));
                assert_eq!(text.len() % 3, 0);
                assert_eq!(heap_key_units(&text), text.encode_utf16().collect::<Vec<_>>());
            }
        }
    }
}
