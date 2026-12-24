//! Per-application language selection on modern Android, never system locale.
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

unsafe fn locale_manager<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/content/Context")?;
    let service = method_id(
        env,
        &class,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
        "Context.getSystemService",
    )?;
    let name = new_key(env, "locale")?;
    let args = [JValue {
        object: name.ptr.as_ptr(),
    }];
    let table = env.ready_table()?;
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: documented Android Context locale service, caller owns Context.
    env.owned_ref(
        unsafe {
            call(
                env.ptr.as_ptr(),
                context.as_ptr(),
                service.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "LocaleManager service",
    )
}
impl Env<'_> {
    /// Read this app's selected locales, ordered by the platform. Empty
    /// means no app-specific override, not an empty system language list.
    /// API below 33 returns None; no other apps' locale settings are queried.
    /// # Safety
    /// context is a live app-owned Context in this JNI frame.
    pub unsafe fn app_selected_locales(
        &self,
        context: NonNull<c_void>,
    ) -> Result<Option<Vec<String>>, Error> {
        if self.android_api_level()? < 33 {
            return Ok(None);
        }
        let manager = unsafe { locale_manager(self, context) }?;
        let class = self.find_class(c"android/app/LocaleManager")?;
        // SAFETY: documented exact app locale getter on live manager.
        let value = unsafe {
            object_no_args(
                self,
                manager.ptr,
                &class,
                c"getApplicationLocales",
                c"()Landroid/os/LocaleList;",
                "LocaleManager.getApplicationLocales",
            )
        }?;
        let class = self.find_class(c"android/os/LocaleList")?;
        let tags = unsafe {
            object_no_args(
                self,
                value.ptr,
                &class,
                c"toLanguageTags",
                c"()Ljava/lang/String;",
                "LocaleList.toLanguageTags",
            )
        }?;
        let tags = copy_string(tags)?;
        Ok(Some(if tags.is_empty() {
            Vec::new()
        } else {
            tags.split(',').map(str::to_owned).collect()
        }))
    }
}
impl MainThread<'_, '_> {
    /// Set only this application's preferred BCP47 locales as chosen by
    /// the app user, in preference order. Empty restores system defaults.
    /// Android may recreate the Activity. Returns false below API 33;
    /// no system-wide locale or other-app settings are modified.
    /// # Safety
    /// context is a live Context owned by this application in this frame.
    pub unsafe fn set_app_selected_locales(
        &self,
        context: NonNull<c_void>,
        tags: &[&str],
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? < 33 {
            return Ok(false);
        }
        if tags.iter().any(|tag| {
            tag.is_empty()
                || tag.contains(',')
                || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            return Err(Error::InvalidLocaleTag);
        }
        let locale_list = env.find_class(c"android/os/LocaleList")?;
        let builder_class = env.find_class(c"java/util/Locale$Builder")?;
        let ctor = method_id(
            env,
            &builder_class,
            c"<init>",
            c"()V",
            "Locale.Builder constructor",
        )?;
        let validate = method_id(
            env,
            &builder_class,
            c"setLanguageTag",
            c"(Ljava/lang/String;)Ljava/util/Locale$Builder;",
            "Locale.Builder.setLanguageTag",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI calls; Java performs strict BCP47 parsing.
        let (new, call, get, static_call, void, delete) = unsafe {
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
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let static_call = static_call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // Use a single frame-local verifier. Invalid syntax leaves a Java
        // exception pending and prevents any call to setApplicationLocales.
        let mut verifier = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    builder_class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    core::ptr::null(),
                )
            },
            delete,
            "Locale.Builder",
        )?;
        for tag in tags {
            let text = new_key(env, tag)?;
            let args = [JValue {
                object: text.ptr.as_ptr(),
            }];
            // SAFETY: strict Locale.Builder parser, exact descriptor.
            verifier = env.owned_ref(
                unsafe {
                    call(
                        env.ptr.as_ptr(),
                        verifier.ptr.as_ptr(),
                        validate.as_ptr(),
                        args.as_ptr(),
                    )
                },
                delete,
                "Locale.Builder.setLanguageTag",
            )?;
        }
        let joined = new_key(env, &tags.join(","))?;
        let parse = unsafe {
            get(
                env.ptr.as_ptr(),
                locale_list.0.ptr.as_ptr(),
                c"forLanguageTags".as_ptr(),
                c"(Ljava/lang/String;)Landroid/os/LocaleList;".as_ptr(),
            )
        };
        let parse = env.checked_pointer(parse, "LocaleList.forLanguageTags")?;
        let args = [JValue {
            object: joined.ptr.as_ptr(),
        }];
        let list = env.owned_ref(
            unsafe {
                static_call(
                    env.ptr.as_ptr(),
                    locale_list.0.ptr.as_ptr(),
                    parse.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "LocaleList.forLanguageTags",
        )?;
        let manager = unsafe { locale_manager(env, context) }?;
        let class = env.find_class(c"android/app/LocaleManager")?;
        let id = method_id(
            env,
            &class,
            c"setApplicationLocales",
            c"(Landroid/os/LocaleList;)V",
            "LocaleManager.setApplicationLocales",
        )?;
        let args = [JValue {
            object: list.ptr.as_ptr(),
        }];
        // SAFETY: own app manager, exact LocaleList argument.
        unsafe {
            void(
                env.ptr.as_ptr(),
                manager.ptr.as_ptr(),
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
