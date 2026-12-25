//! Foreground clipboard operations for explicit app UI actions.
//! No listener, background polling, coercion, provider or URI resolution.
use super::super::{Env, Error, JValue, OwnedRef};
use super::{
    calls::{copy_string_bounded, method_id, object_no_args},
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

/// Image MIME metadata exposed by the platform for the current primary clip.
///
/// This does not prove that the clip contains a usable image or identify a
/// future clipboard read. A clip can be replaced before the user pastes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardImageOffer {
    /// Platform wall-clock copy time in milliseconds since the Unix epoch.
    /// `None` means the description carried no positive copy time.
    pub copied_at_unix_millis: Option<i64>,
}

/// One explicit image paste result from the then-current clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardImagePaste {
    Unavailable,
    /// The earlier known copy time differed or was no longer observable.
    ChangedSinceOffer,
    /// Bounded content URI text; not a permission or validated image.
    ContentUri(String),
}

fn image_description(
    env: &Env<'_>,
    description: &OwnedRef<'_, '_>,
) -> Result<Option<ClipboardImageOffer>, Error> {
    let class = env.find_class(c"android/content/ClipDescription")?;
    let image_pattern = new_key(env, "image/*")?;
    let table = env.ready_table()?;
    // SAFETY: these are the exact typed JNI Boolean and Long slots.
    let (call_boolean, call_long) = unsafe {
        (
            addr_of!((*table).call_boolean_method_a).read(),
            addr_of!((*table).call_long_method_a).read(),
        )
    };
    let call_boolean = call_boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
    let has_mime_type = method_id(
        env, &class, c"hasMimeType", c"(Ljava/lang/String;)Z", "ClipDescription.hasMimeType",
    )?;
    let args = [JValue { object: image_pattern.ptr.as_ptr() }];
    // SAFETY: live ClipDescription, exact method, and one live String argument.
    let matches = unsafe {
        call_boolean(env.ptr.as_ptr(), description.ptr.as_ptr(), has_mime_type.as_ptr(), args.as_ptr())
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    if matches == 0 {
        return Ok(None);
    }
    let call_long = call_long.ok_or(Error::MissingFunction("CallLongMethodA"))?;
    let get_timestamp = method_id(
        env, &class, c"getTimestamp", c"()J", "ClipDescription.getTimestamp",
    )?;
    // SAFETY: exact no-argument Long getter on this same description.
    let timestamp = unsafe {
        call_long(env.ptr.as_ptr(), description.ptr.as_ptr(), get_timestamp.as_ptr(), core::ptr::null())
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(Some(ClipboardImageOffer {
        copied_at_unix_millis: (timestamp > 0).then_some(timestamp),
    }))
}

unsafe fn primary_clip<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
    // SAFETY: caller supplies the live foreground app Context.
    let clipboard = unsafe { manager(env, context) }?;
    let clipboard_class = env.find_class(c"android/content/ClipboardManager")?;
    // SAFETY: known nullable ClipData getter.
    match unsafe {
        object_no_args(
            env,
            clipboard.ptr,
            &clipboard_class,
            c"getPrimaryClip",
            c"()Landroid/content/ClipData;",
            "ClipboardManager.getPrimaryClip",
        )
    } {
        Ok(clip) => Ok(Some(clip)),
        Err(Error::NullResult(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

fn first_item<'env, 'thread>(
    env: &'env Env<'thread>,
    clip: &OwnedRef<'env, 'thread>,
) -> Result<Option<OwnedRef<'env, 'thread>>, Error> {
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
    env.owned_ref(item, delete, "ClipData.getItemAt").map(Some)
}

pub(super) fn content_uri_shape(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("content://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty()
        && !authority.chars().any(char::is_whitespace)
        && !text.chars().any(char::is_control)
}

impl MainThread<'_, '_> {
    /// Read only the first content URI from the current clip when the
    /// user explicitly pastes an image. Checks the MIME metadata from the
    /// same returned ClipData before touching any item. A known copy time
    /// from `offer` may reject stale data; equality is not identity.
    ///
    /// Available on API 26+. The result is only URI text (up to 4096
    /// UTF-16 code units). No
    /// content provider is opened, no MIME or image bytes are verified,
    /// and no permission is taken or persisted by this bridge.
    ///
    /// # Safety
    /// `context` must be a live foreground app Context in this JNI frame.
    /// Call only for an explicit user paste of image content.
    pub unsafe fn paste_image_content_uri(
        &self,
        context: NonNull<c_void>,
        offer: Option<ClipboardImageOffer>,
    ) -> Result<ClipboardImagePaste, Error> {
        let env = self.env();
        // SAFETY: caller supplies the live foreground app Context.
        let Some(clip) = (unsafe { primary_clip(env, context) })? else {
            return Ok(ClipboardImagePaste::Unavailable);
        };
        let class = env.find_class(c"android/content/ClipData")?;
        // SAFETY: this metadata is from the same live ClipData as the item.
        let description = unsafe {
            object_no_args(env, clip.ptr, &class, c"getDescription",
                c"()Landroid/content/ClipDescription;", "ClipData.getDescription")
        }?;
        let Some(description) = image_description(env, &description)? else {
            return Ok(ClipboardImagePaste::Unavailable);
        };
        if offer.and_then(|value| value.copied_at_unix_millis)
            .is_some_and(|previous| description.copied_at_unix_millis != Some(previous))
        {
            return Ok(ClipboardImagePaste::ChangedSinceOffer);
        }
        let Some(item) = first_item(env, &clip)? else {
            return Ok(ClipboardImagePaste::Unavailable);
        };
        let class = env.find_class(c"android/content/ClipData$Item")?;
        // SAFETY: exact nullable URI getter. No coercion or provider call.
        let uri = match unsafe {
            object_no_args(env, item.ptr, &class, c"getUri", c"()Landroid/net/Uri;", "ClipData.Item.getUri")
        } {
            Ok(uri) => uri,
            Err(Error::NullResult(_)) => return Ok(ClipboardImagePaste::Unavailable),
            Err(error) => return Err(error),
        };
        let object = env.find_class(c"java/lang/Object")?;
        // SAFETY: this live Android Uri implements Object.toString.
        let text = unsafe {
            object_no_args(env, uri.ptr, &object, c"toString", c"()Ljava/lang/String;", "Uri.toString")
        }?;
        let (text, _) = copy_string_bounded(text, 4096)?;
        if !content_uri_shape(&text) {
            return Ok(ClipboardImagePaste::Unavailable);
        }
        Ok(ClipboardImagePaste::ContentUri(text))
    }

    /// Query Android's current primary clip description for `image/*`.
    ///
    /// Returns `None` when no compatible description is observable; this
    /// cannot distinguish missing clipboard data from lack of focus. Does
    /// not read the clip payload, open URIs, or subscribe to changes.
    /// Available on API 26+ (for the copy timestamp).
    ///
    /// # Safety
    /// `context` must be a live foreground app Context in this JNI frame.
    /// Call only in response to an app UI action that can offer an image
    /// paste; do not poll or log the returned metadata.
    pub unsafe fn clipboard_image_offer(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<ClipboardImageOffer>, Error> {
        let env = self.env();
        // SAFETY: caller guarantees a live app Context.
        let clipboard = unsafe { manager(env, context) }?;
        let clipboard_class = env.find_class(c"android/content/ClipboardManager")?;
        // SAFETY: exact public, nullable description getter. It does not
        // request ClipData or the URI grants associated with payload reads.
        let description = match unsafe {
            object_no_args(
                env,
                clipboard.ptr,
                &clipboard_class,
                c"getPrimaryClipDescription",
                c"()Landroid/content/ClipDescription;",
                "ClipboardManager.getPrimaryClipDescription",
            )
        } {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        image_description(env, &description)
    }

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
        // SAFETY: same foreground Context and explicit action contract.
        unsafe { self.copy_plain_text_inner(context, label, text, false) }
    }

    /// Copy plain text with Android's optional sensitive-preview hint.
    /// This neither encrypts nor protects access to the clipboard. The OS
    /// and receiving apps decide whether to honor the display hint. Use a
    /// non-sensitive label and do not use this to copy text automatically.
    /// # Safety
    /// Same foreground Context and explicit action as [Self::copy_plain_text].
    pub unsafe fn copy_plain_text_with_sensitive_hint(
        &self,
        context: NonNull<c_void>,
        label: &str,
        text: &str,
    ) -> Result<(), Error> {
        // SAFETY: same foreground Context and explicit action contract.
        unsafe { self.copy_plain_text_inner(context, label, text, true) }
    }

    unsafe fn copy_plain_text_inner(
        &self,
        context: NonNull<c_void>,
        label: &str,
        text: &str,
        sensitive: bool,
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
        if sensitive {
            // SAFETY: this is a fresh private plain-text ClipData, not the current clipboard.
            unsafe { mark_sensitive_plain_clip(env, &clip) }?;
        }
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
        // SAFETY: this wrapper has the same foreground and explicit-paste contract.
        unsafe { self.paste_plain_text_bounded(context, usize::MAX) }
    }

    /// Read the first existing plain-text item with a UTF-16 code-unit budget.
    /// Over-budget text returns StringTooLong before Rust copies it; it is
    /// never truncated. Empty text is Some("") even at budget zero. Missing
    /// clipboard, URI-only items, and similar non-text items return None.
    /// For non-String items, check the CharSequence length before converting
    /// it to String, then recheck the returned String before copying. The
    /// budget does not constrain Android's clipboard transport.
    /// # Safety
    /// Same foreground Context and explicit-paste requirements as
    /// [Self::paste_plain_text]. Does not open a content provider or coerce text.
    pub unsafe fn paste_plain_text_bounded(
        &self,
        context: NonNull<c_void>,
        max_utf16_units: usize,
    ) -> Result<Option<String>, Error> {
        let env = self.env();
        // SAFETY: caller supplies the live foreground app Context.
        let Some(clip) = (unsafe { primary_clip(env, context) })? else {
            return Ok(None);
        };
        let Some(item) = first_item(env, &clip)? else {
            return Ok(None);
        };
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
        if max_utf16_units != usize::MAX {
            let string = env.find_class(c"java/lang/String")?;
            // SAFETY: getText returned a live object in the same JNI frame.
            if unsafe { string.is_instance(text.ptr) }? {
                // The object is already a String; no CharSequence conversion.
                return copy_string_bounded(text, max_utf16_units).map(|(text, _)| Some(text));
            }
            let sequence = env.find_class(c"java/lang/CharSequence")?;
            let length = method_id(
                env,
                &sequence,
                c"length",
                c"()I",
                "CharSequence.length",
            )?;
            let table = env.ready_table()?;
            // SAFETY: exact JNI CallIntMethodA function-pointer slot.
            let call = unsafe { addr_of!((*table).call_int_method_a).read() }
                .ok_or(Error::MissingFunction("CallIntMethodA"))?;
            // SAFETY: getText returned a live CharSequence and length has no arguments.
            let units = unsafe {
                call(
                    env.ptr.as_ptr(),
                    text.ptr.as_ptr(),
                    length.as_ptr(),
                    core::ptr::null(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            let units = usize::try_from(units).map_err(|_| Error::StringTooLong)?;
            if units > max_utf16_units {
                return Err(Error::StringTooLong);
            }
        }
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
        copy_string_bounded(text, max_utf16_units).map(|(text, _)| Some(text))
    }
}

/// Caller supplies a newly created ClipData before publishing it.
unsafe fn mark_sensitive_plain_clip(
    env: &Env<'_>,
    clip: &OwnedRef<'_, '_>,
) -> Result<(), Error> {
    let class = env.find_class(c"android/content/ClipData")?;
    // SAFETY: the newly created ClipData exposes its own live description.
    let description = unsafe {
        object_no_args(
            env,
            clip.ptr,
            &class,
            c"getDescription",
            c"()Landroid/content/ClipDescription;",
            "ClipData.getDescription",
        )
    }?;
    let bundle = env.find_class(c"android/os/PersistableBundle")?;
    // SAFETY: this public no-argument constructor creates an empty bundle.
    let extras = unsafe { bundle.construct_no_args() }?;
    let put = method_id(
        env,
        &bundle,
        c"putBoolean",
        c"(Ljava/lang/String;Z)V",
        "PersistableBundle.putBoolean",
    )?;
    // Public API 33 constant's documented literal; the bundle and setExtras
    // are already available on this library's minimum API 26.
    let key = new_key(env, "android.content.extra.IS_SENSITIVE")?;
    let table = env.ready_table()?;
    // SAFETY: exact JNI CallVoidMethodA function-pointer slot.
    let call = unsafe { addr_of!((*table).call_void_method_a).read() }
        .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    let args = [
        JValue { object: key.ptr.as_ptr() },
        JValue { boolean: 1 },
    ];
    // SAFETY: live PersistableBundle and exact String/boolean arguments.
    unsafe { call(env.ptr.as_ptr(), extras.as_raw(), put.as_ptr(), args.as_ptr()) };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    let class = env.find_class(c"android/content/ClipDescription")?;
    let set = method_id(
        env,
        &class,
        c"setExtras",
        c"(Landroid/os/PersistableBundle;)V",
        "ClipDescription.setExtras",
    )?;
    let args = [JValue { object: extras.as_raw() }];
    // SAFETY: receiver and bundle are live locals in this frame.
    unsafe { call(env.ptr.as_ptr(), description.ptr.as_ptr(), set.as_ptr(), args.as_ptr()) };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(())
    }
}
