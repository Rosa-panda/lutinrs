//! Rust-generated SharedPreferences listener: exactly one public callback.
use crate::{binding::{self, NativeBinding}, raw, InterfaceSpec, Method};
use core::{ffi::c_void, ptr::NonNull};

const INTERFACE: &str = "Landroid/content/SharedPreferences$OnSharedPreferenceChangeListener;";
const METHOD: Method<'static> = Method {
    name: "onSharedPreferenceChanged",
    params: &["Landroid/content/SharedPreferences;", "Ljava/lang/String;"],
    ret: "V",
};
const METHODS: [Method<'static>; 1] = [METHOD];

pub fn preferences_listener_spec(class: &str) -> Result<InterfaceSpec<'_>, crate::Error> {
    crate::validate_app_subclass(class, INTERFACE)?;
    Ok(InterfaceSpec::new(class, INTERFACE, &METHODS))
}

/// JNIEnv, listener receiver, exact preferences instance, nullable Java String key.
pub type PreferencesChangedCallback = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void);

impl<'thread> raw::Env<'thread> {
    /// Bind the app's Rust-generated preferences listener class.
    ///
    /// # Safety
    /// Parent, generated DEX and Rust function must satisfy the
    /// `binding::bind_embedded` lifetime and provenance requirements.
    pub unsafe fn bind_preferences_listener_class<'a>(
        &'a self, parent: Option<NonNull<c_void>>, class: &str, dex: &[u8],
        callback: PreferencesChangedCallback,
    ) -> Result<raw::LocalClass<'a, 'thread>, binding::Error> {
        let spec = preferences_listener_spec(class).map_err(binding::Error::Spec)?;
        let function = NonNull::new((callback as *const ()).cast_mut().cast())
            .expect("a Rust function pointer is nonnull");
        let bindings = [NativeBinding { method: METHOD, function }];
        unsafe { binding::bind_embedded(self, parent, &spec, dex, &bindings) }
    }
}

#[cfg(test)]
#[test]
fn exact_preferences_listener_object_descriptor() {
    let spec = preferences_listener_spec("Ldev/example/PreferenceListener;").unwrap();
    assert_eq!(spec.methods()[0].jni_signature().unwrap(), "(Landroid/content/SharedPreferences;Ljava/lang/String;)V");
    assert!(spec.emit_dex().unwrap().starts_with(b"dex\n035\0"));
}
