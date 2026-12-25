//! Explicit user-visible Android sharesheets. No direct external delivery.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
#[cfg(target_os = "android")]
use super::PublishedGalleryImage;
use super::{calls::method_id, intent::new_key, share_provider::parse_share_uri, MainThread, PrivateSharePath};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

impl MainThread<'_, '_> {
    /// Open Android's normal text sharesheet in response to an app user's
    /// explicit Share action. Only the supplied text is offered; the user
    /// chooses a destination or dismisses it. No recipient, URI grants,
    /// attachments, background send, or result claiming delivery.
    /// # Safety
    /// Activity is a live app-owned foreground Activity in this JNI frame.
    pub unsafe fn show_text_sharesheet(
        &self,
        activity: NonNull<c_void>,
        text: &str,
    ) -> Result<(), Error> {
        let env = self.env();
        let class = env.find_class(c"android/content/Intent")?;
        let ctor = method_id(
            env,
            &class,
            c"<init>",
            c"(Ljava/lang/String;)V",
            "Intent action constructor",
        )?;
        let set_type = method_id(
            env,
            &class,
            c"setType",
            c"(Ljava/lang/String;)Landroid/content/Intent;",
            "Intent.setType",
        )?;
        let put = method_id(
            env,
            &class,
            c"putExtra",
            c"(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
            "Intent.putExtra",
        )?;
        let action = new_key(env, "android.intent.action.SEND")?;
        let mime = new_key(env, "text/plain")?;
        let key = new_key(env, "android.intent.extra.TEXT")?;
        let text = new_key(env, text)?;
        let table = env.ready_table()?;
        // SAFETY: exact construction, object call and local deletion slots.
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
        let args = [JValue {
            object: action.ptr.as_ptr(),
        }];
        // SAFETY: exact action constructor, app supplies only plain text.
        let payload = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "Intent ACTION_SEND",
        )?;
        let args = [JValue {
            object: mime.ptr.as_ptr(),
        }];
        let payload = env.owned_ref(
            unsafe {
                call(
                    env.ptr.as_ptr(),
                    payload.ptr.as_ptr(),
                    set_type.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "Intent.setType",
        )?;
        let args = [
            JValue {
                object: key.ptr.as_ptr(),
            },
            JValue {
                object: text.ptr.as_ptr(),
            },
        ];
        let payload = env.owned_ref(
            unsafe {
                call(
                    env.ptr.as_ptr(),
                    payload.ptr.as_ptr(),
                    put.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "Intent.putExtra",
        )?;
        show_chooser(env, activity, &class, &payload)
    }

    /// Open the Android chooser for one app-owned attachment after an
    /// explicit Share action. MIME must be concrete. Returns false if
    /// the provider/path does not pass the manifest preflight.
    ///
    /// The payload carries only the read-grant flag for the one URI. There is no write, prefix, persisted or explicit-recipient
    /// grant, no provider read, and no claim that the user completed sharing.
    ///
    /// # Safety
    /// `activity` is this app's live foreground Activity in this JNI
    /// frame. The caller must present appropriate Share UI and only pass
    /// content the user chose to share. Never call in background.
    pub unsafe fn show_private_attachment_sharesheet(
        &self,
        activity: NonNull<c_void>,
        uri: &str,
        mime: &str,
    ) -> Result<bool, Error> {
        if !concrete_mime(mime) {
            return Ok(false);
        }
        let env = self.env();
        let activity_class = env.find_class(c"android/app/Activity")?;
        if !unsafe { activity_class.is_instance(activity) }? {
            return Err(Error::UnexpectedJavaType("Activity"));
        }
        // SAFETY: caller supplied the live own Activity checked above.
        if unsafe { env.private_share_path(activity, uri) }? != PrivateSharePath::ManifestAllowsPath {
            return Ok(false);
        }
        show_binary_chooser(env, activity, uri, mime)?;
        Ok(true)
    }

    /// Offer the same previously published image to Android's system chooser
    /// after a new, explicit user Share action. Does not publish again, read
    /// the file, select a recipient, or prove that the row still exists.
    /// Android controls chooser display and any temporary read grant.
    ///
    /// # Safety
    /// The Activity must be this app's live foreground Activity in this
    /// frame. Call only for a user-selected image, never from the background.
    #[cfg(target_os = "android")]
    pub unsafe fn show_published_gallery_image_sharesheet(
        &self, activity: NonNull<c_void>, image: &PublishedGalleryImage,
    ) -> Result<bool, Error> {
        let env = self.env();
        let activity_class = env.find_class(c"android/app/Activity")?;
        if !unsafe { activity_class.is_instance(activity) }? {
            return Err(Error::UnexpectedJavaType("Activity"));
        }
        // SAFETY: the live caller-owned Activity was validated above.
        let caller_package = unsafe { env.app_package_name(activity) }?;
        let Some(uri) = image.owned_media_uri_for(&caller_package) else { return Ok(false); };
        show_binary_chooser(env, activity, uri, image.format().mime_type())?;
        Ok(true)
    }
}

// Only called after the distinct private-provider or gallery receipt checks.
fn show_binary_chooser(env: &Env<'_>, activity: NonNull<c_void>, uri: &str, mime: &str) -> Result<(), Error> {
    let uri = parse_share_uri(env, uri)?;
    let class = env.find_class(c"android/content/Intent")?;
    let ctor = method_id(env, &class, c"<init>", c"(Ljava/lang/String;)V", "Intent action constructor")?;
    let action = new_key(env, "android.intent.action.SEND")?;
    let mime = new_key(env, mime)?;
    let stream = new_key(env, "android.intent.extra.STREAM")?;
    let table = env.ready_table()?;
    // SAFETY: exact object construction/call and local delete slots.
    let (new, call, void, delete) = unsafe {
        (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).call_void_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue { object: action.ptr.as_ptr() }];
    // SAFETY: exact Intent(String) constructor and String reference.
    let payload = env.owned_ref(unsafe {
        new(env.ptr.as_ptr(), class.0.ptr.as_ptr(), ctor.as_ptr(), args.as_ptr())
    }, delete, "attachment ACTION_SEND")?;
    let mutate = |name: &CStr, descriptor: &CStr, label: &'static str, args: &[JValue]| -> Result<(), Error> {
        let method = method_id(env, &class, name, descriptor, label)?;
        // SAFETY: call sites provide the exact known Intent method and arguments.
        env.owned_ref(unsafe {
            call(env.ptr.as_ptr(), payload.ptr.as_ptr(), method.as_ptr(), args.as_ptr())
        }, delete, label)?;
        Ok(())
    };
    mutate(c"setType", c"(Ljava/lang/String;)Landroid/content/Intent;", "attachment MIME",
        &[JValue { object: mime.ptr.as_ptr() }])?;
    mutate(c"putExtra", c"(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;", "attachment EXTRA_STREAM",
        &[JValue { object: stream.ptr.as_ptr() }, JValue { object: uri.ptr.as_ptr() }])?;
    // FLAG_GRANT_READ_URI_PERMISSION only. Do not accept caller flags.
    mutate(c"addFlags", c"(I)Landroid/content/Intent;", "attachment read flag", &[JValue { int: 1 }])?;
    let clip = raw_uri_clip(env, &uri)?;
    let set_clip = method_id(env, &class, c"setClipData", c"(Landroid/content/ClipData;)V", "attachment ClipData")?;
    let args = [JValue { object: clip.ptr.as_ptr() }];
    // SAFETY: exact Intent.setClipData descriptor and live local ClipData.
    unsafe { void(env.ptr.as_ptr(), payload.ptr.as_ptr(), set_clip.as_ptr(), args.as_ptr()) };
    if env.exception_pending()? { return Err(Error::PendingException); }
    show_chooser(env, activity, &class, &payload)
}

fn concrete_mime(mime: &str) -> bool {
    let token = |s: &str| !s.is_empty() && s.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'.' | b'+')
    });
    mime.len() <= 127 && mime.split_once('/').is_some_and(|(a, b)| token(a) && token(b))
}

fn raw_uri_clip<'env, 'thread>(
    env: &'env Env<'thread>, uri: &OwnedRef<'_, '_>,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/content/ClipData")?;
    let table = env.ready_table()?;
    // SAFETY: exact static method and local-reference release slots.
    let (lookup, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let lookup = lookup.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: exact public ClipData.newRawUri; unlike newUri it needs no resolver.
    let method = unsafe {
        lookup(env.ptr.as_ptr(), class.0.ptr.as_ptr(), c"newRawUri".as_ptr(),
            c"(Ljava/lang/CharSequence;Landroid/net/Uri;)Landroid/content/ClipData;".as_ptr())
    };
    let method = env.checked_pointer(method, "ClipData.newRawUri")?;
    let label = new_key(env, "")?;
    let args = [JValue { object: label.ptr.as_ptr() }, JValue { object: uri.ptr.as_ptr() }];
    // SAFETY: Java String implements CharSequence; Uri is a live local reference.
    let value = unsafe { call(env.ptr.as_ptr(), class.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
    env.owned_ref(value, delete, "ClipData.newRawUri")
}

fn show_chooser(
    env: &Env<'_>, activity: NonNull<c_void>, class: &LocalClass<'_, '_>, payload: &OwnedRef<'_, '_>,
) -> Result<(), Error> {
    let table = env.ready_table()?;
    // SAFETY: exact static object, Activity void, and local deletion slots.
    let (get_static, call_static, void, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).call_void_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get_static = get_static.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call_static = call_static.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: exact createChooser(Intent, CharSequence) static method.
    let chooser_id = unsafe {
        get_static(
            env.ptr.as_ptr(),
            class.0.ptr.as_ptr(),
            c"createChooser".as_ptr(),
            c"(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;"
                .as_ptr(),
        )
    };
    let chooser_id = env.checked_pointer(chooser_id, "Intent.createChooser")?;
    let args = [
        JValue {
            object: payload.ptr.as_ptr(),
        },
        JValue {
            object: core::ptr::null_mut(),
        },
    ];
    // SAFETY: chooser wraps the prepared Intent. No package,
    // component or target recipient is selected by this function.
    let chooser = env.owned_ref(
        unsafe {
            call_static(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                chooser_id.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "Intent.createChooser",
    )?;
    let class = env.find_class(c"android/app/Activity")?;
    let start = method_id(
        env,
        &class,
        c"startActivity",
        c"(Landroid/content/Intent;)V",
        "Activity.startActivity chooser",
    )?;
    let args = [JValue {
        object: chooser.ptr.as_ptr(),
    }];
    // SAFETY: caller owns live foreground Activity; only the OS chooser
    // is launched, not a selected target; Android controls user interaction.
    unsafe {
        void(
            env.ptr.as_ptr(),
            activity.as_ptr(),
            start.as_ptr(),
            args.as_ptr(),
        )
    };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(())
    }
}
