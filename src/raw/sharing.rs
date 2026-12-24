//! Explicit user-visible system text sharesheet. No direct external delivery.
use super::super::{Error, JValue};
use super::{calls::method_id, intent::new_key, MainThread};
use core::{
    ffi::c_void,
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
        // SAFETY: exact construction, object/static calls and deletion slots.
        let (new, call, get_static, call_static, void, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).call_void_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let get_static = get_static.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call_static = call_static.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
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
        // SAFETY: chooser wraps the prepared plain-text Intent. No package,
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
}
