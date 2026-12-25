//! Rust-generated Android API 33 committed Back callback.
use crate::{binding::{self, NativeBinding}, raw, InterfaceSpec, Method};
use core::{ffi::c_void, ptr::NonNull};

const INTERFACE: &str = "Landroid/window/OnBackInvokedCallback;";
const METHOD: Method<'static> = Method { name: "onBackInvoked", params: &[], ret: "V" };
const METHODS: [Method<'static>; 1] = [METHOD];

/// Build-time DEX specification for an app-owned Android 33+ Back receiver.
pub fn app_back_listener_spec(class: &str) -> Result<InterfaceSpec<'_>, crate::Error> {
    crate::validate_app_subclass(class, INTERFACE)?;
    Ok(InterfaceSpec::new(class, INTERFACE, &METHODS))
}

/// JNI signature for onBackInvoked: thread-local environment and receiver.
pub type AppBackInvokedCallback = unsafe extern "system" fn(*mut c_void, *mut c_void);

impl<'thread> raw::Env<'thread> {
    /// Bind a committed Back callback class without changing navigation.
    /// API 33+; older systems are detected before loading its interface.
    ///
    /// # Safety
    /// The parent, generated DEX and Rust function must satisfy
    /// `binding::bind_embedded`. Back may already be posted when a window
    /// unregisters; admit delivery only through the active registration.
    pub unsafe fn bind_app_back_listener_class<'a>(
        &'a self,
        parent: Option<NonNull<c_void>>,
        class: &str,
        dex: &[u8],
        callback: AppBackInvokedCallback,
    ) -> Result<Option<raw::LocalClass<'a, 'thread>>, binding::Error> {
        if self.android_api_level().map_err(binding::Error::Jni)? < 33 {
            return Ok(None);
        }
        let spec = app_back_listener_spec(class).map_err(binding::Error::Spec)?;
        let function = NonNull::new((callback as *const ()).cast_mut().cast())
            .expect("a Rust function pointer is nonnull");
        let bindings = [NativeBinding { method: METHOD, function }];
        unsafe { binding::bind_embedded(self, parent, &spec, dex, &bindings) }.map(Some)
    }
}

#[cfg(test)]
#[test]
fn exact_committed_back_descriptor() {
    let spec = app_back_listener_spec("Ldev/example/BackListener;").unwrap();
    assert_eq!(spec.methods()[0].jni_signature().unwrap(), "()V");
    assert!(spec.emit_dex().unwrap().starts_with(b"dex\n035\0"));
    assert!(matches!(app_back_listener_spec("Landroid/window/Other;"), Err(crate::Error::InvalidClass)));
}

const ANIMATION_INTERFACE: &str = "Landroid/window/OnBackAnimationCallback;";
const STARTED: Method<'static> = Method {
    name: "onBackStarted", params: &["Landroid/window/BackEvent;"], ret: "V",
};
const PROGRESSED: Method<'static> = Method {
    name: "onBackProgressed", params: &["Landroid/window/BackEvent;"], ret: "V",
};
const CANCELLED: Method<'static> = Method { name: "onBackCancelled", params: &[], ret: "V" };
const ANIMATION_METHODS: [Method<'static>; 4] = [STARTED, PROGRESSED, CANCELLED, METHOD];

/// Build a stateless implementation of Android's API 34 predictive Back callback.
pub fn app_back_animation_spec(class: &str) -> Result<InterfaceSpec<'_>, crate::Error> {
    crate::validate_app_subclass(class, ANIMATION_INTERFACE)?;
    Ok(InterfaceSpec::new(class, ANIMATION_INTERFACE, &ANIMATION_METHODS))
}

/// JNI environment, listener receiver, and the frame-local BackEvent object.
pub type AppBackProgressCallback = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);

#[derive(Clone, Copy)]
pub struct AppBackAnimationCallbacks {
    pub started: AppBackProgressCallback,
    pub progressed: AppBackProgressCallback,
    pub cancelled: AppBackInvokedCallback,
    pub invoked: AppBackInvokedCallback,
}

impl<'thread> raw::Env<'thread> {
    /// Bind the optional predictive listener on API 34+, without registering it.
    ///
    /// # Safety
    /// Parent, DEX and callbacks must meet `binding::bind_embedded`'s
    /// provenance and lifetime requirements. Admit events only through the
    /// app's live window registration, including after close.
    pub unsafe fn bind_app_back_animation_class<'a>(
        &'a self, parent: Option<NonNull<c_void>>, class: &str, dex: &[u8],
        callbacks: AppBackAnimationCallbacks,
    ) -> Result<Option<raw::LocalClass<'a, 'thread>>, binding::Error> {
        if self.android_api_level().map_err(binding::Error::Jni)? < 34 { return Ok(None); }
        let spec = app_back_animation_spec(class).map_err(binding::Error::Spec)?;
        let bind = |method, callback: *const ()| NativeBinding {
            method,
            function: NonNull::new(callback.cast_mut().cast())
                .expect("a Rust function pointer is nonnull"),
        };
        let bindings = [
            bind(STARTED, callbacks.started as *const ()),
            bind(PROGRESSED, callbacks.progressed as *const ()),
            bind(CANCELLED, callbacks.cancelled as *const ()),
            bind(METHOD, callbacks.invoked as *const ()),
        ];
        unsafe { binding::bind_embedded(self, parent, &spec, dex, &bindings) }.map(Some)
    }
}

#[cfg(test)]
#[test]
fn predictive_back_contains_all_four_exact_callbacks() {
    let spec = app_back_animation_spec("Ldev/example/PredictiveBack;").unwrap();
    let methods = spec.methods();
    assert_eq!(methods.iter().map(|m| m.name).collect::<Vec<_>>(),
        ["onBackStarted", "onBackProgressed", "onBackCancelled", "onBackInvoked"]);
    assert_eq!(methods[0].jni_signature().unwrap(), "(Landroid/window/BackEvent;)V");
    assert_eq!(methods[1].jni_signature().unwrap(), "(Landroid/window/BackEvent;)V");
    assert_eq!(methods[2].jni_signature().unwrap(), "()V");
    assert_eq!(methods[3].jni_signature().unwrap(), "()V");
    assert!(spec.emit_dex().unwrap().starts_with(b"dex\n035\0"));
}
