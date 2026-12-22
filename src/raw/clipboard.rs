//! Plain-text clipboard copy/paste for an explicit app UI action only.
//! No listener, background polling, coercion, provider or URI resolution.
use super::super::{Env, Error, JValue, OwnedRef};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
    MainThread,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

/// Caller supplies a live app Context.
unsafe fn manager<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/content/Context")?;
    let id = method_id(
        env,
        &class,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
        "Context.getSystemService",
    )?;
    let name = new_key(env, "clipboard")?;
    let table = env.ready_table()?;
    // SAFETY: exact object-call and local deletion slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue {
        object: name.ptr.as_ptr(),
    }];
    // SAFETY: known system clipboard service of the live app Context.
    let value = unsafe {
        call(
            env.ptr.as_ptr(),
            context.as_ptr(),
            id.as_ptr(),
            args.as_ptr(),
        )
    };
    env.owned_ref(value, delete, "Context clipboard service")
}

impl MainThread<'_, '_> {
    /// Copy plain text when the person explicitly invokes an app copy action.
    /// Android owns the clipboard and its access/visibility policy. Do not
    /// use this to copy secrets automatically or log the provided text.
    /// # Safety
    /// context is a live foreground app Context usable in this frame. The
    /// app must have an appropriate user-initiated copy action.
    pub unsafe fn copy_plain_text(
        &self,
        context: NonNull<c_void>,
        label: &str,
        text: &str,
    ) -> Result<(), Error> {
        let env = self.env();
        // SAFETY: caller guarantees a live app Context.
        let clipboard = unsafe { manager(env, context) }?;
        let clipboard_class = env.find_class(c"android/content/ClipboardManager")?;
        let clip_class = env.find_class(c"android/content/ClipData")?;
        let label = new_key(env, label)?;
        let text = new_key(env, text)?;
        let table = env.ready_table()?;
        // SAFETY: exact static method lookup, static object call, deletion, and void call slots.
        let (get, make, delete, call) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
                addr_of!((*table).call_void_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let make = make.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let call = call.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: exact public ClipData.newPlainText signature.
        let make_id = unsafe {
            get(
                env.ptr.as_ptr(),
                clip_class.0.ptr.as_ptr(),
                c"newPlainText".as_ptr(),
                c"(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
                    .as_ptr(),
            )
        };
        let make_id = env.checked_pointer(make_id, "ClipData.newPlainText")?;
        let args = [
            JValue {
                object: label.ptr.as_ptr(),
            },
            JValue {
                object: text.ptr.as_ptr(),
            },
        ];
        // SAFETY: both live Java Strings implement CharSequence.
        let clip = unsafe {
            make(
                env.ptr.as_ptr(),
                clip_class.0.ptr.as_ptr(),
                make_id.as_ptr(),
                args.as_ptr(),
            )
        };
        let clip = env.owned_ref(clip, delete, "ClipData.newPlainText")?;
        let id = method_id(
            env,
            &clipboard_class,
            c"setPrimaryClip",
            c"(Landroid/content/ClipData;)V",
            "ClipboardManager.setPrimaryClip",
        )?;
        let args = [JValue {
            object: clip.ptr.as_ptr(),
        }];
        // SAFETY: exact ClipData parameter and live ClipboardManager.
        unsafe {
            call(
                env.ptr.as_ptr(),
                clipboard.ptr.as_ptr(),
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

    /// Read only the first existing plain-text item during an explicit paste
    /// action. None on missing/inaccessible clipboard or non-text item.
    ///
    /// This never coerces other clip types, opens content providers, reads
    /// URIs/Intents, listens for changes, or bypasses foreground policy.
    /// # Safety
    /// context is a live foreground app Context in this frame; the app must
    /// call this only for the person's explicit paste action.
    pub unsafe fn paste_plain_text(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<String>, Error> {
        let env = self.env();
        // SAFETY: caller supplies the live foreground app Context.
        let clipboard = unsafe { manager(env, context) }?;
        let clipboard_class = env.find_class(c"android/content/ClipboardManager")?;
        // SAFETY: known nullable ClipData getter.
        let clip = match unsafe {
            object_no_args(
                env,
                clipboard.ptr,
                &clipboard_class,
                c"getPrimaryClip",
                c"()Landroid/content/ClipData;",
                "ClipboardManager.getPrimaryClip",
            )
        } {
            Ok(clip) => clip,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let class = env.find_class(c"android/content/ClipData")?;
        let count_id = method_id(
            env,
            &class,
            c"getItemCount",
            c"()I",
            "ClipData.getItemCount",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI typed call and local delete slots.
        let (count, get_item, delete) = unsafe {
            (
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let count = count.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let get_item = get_item.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: no-arg exact int method on live ClipData.
        let len = unsafe {
            count(
                env.ptr.as_ptr(),
                clip.ptr.as_ptr(),
                count_id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if len <= 0 {
            return Ok(None);
        }
        let id = method_id(
            env,
            &class,
            c"getItemAt",
            c"(I)Landroid/content/ClipData$Item;",
            "ClipData.getItemAt",
        )?;
        let args = [JValue { int: 0 }];
        // SAFETY: first index checked above, exact Item return signature.
        let item = unsafe {
            get_item(
                env.ptr.as_ptr(),
                clip.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let item = env.owned_ref(item, delete, "ClipData.getItemAt")?;
        let item_class = env.find_class(c"android/content/ClipData$Item")?;
        // SAFETY: only getText, not coerceToText or any URI-related method.
        let text = match unsafe {
            object_no_args(
                env,
                item.ptr,
                &item_class,
                c"getText",
                c"()Ljava/lang/CharSequence;",
                "ClipData.Item.getText",
            )
        } {
            Ok(text) => text,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let object = env.find_class(c"java/lang/Object")?;
        // SAFETY: live CharSequence object and exact String return.
        let text = unsafe {
            object_no_args(
                env,
                text.ptr,
                &object,
                c"toString",
                c"()Ljava/lang/String;",
                "CharSequence.toString",
            )
        }?;
        copy_string(text).map(Some)
    }
}
