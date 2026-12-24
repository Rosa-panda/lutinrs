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
