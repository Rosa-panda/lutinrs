//! Rust-generated implementation of Android's communication route listener.
use crate::{binding::{self, NativeBinding}, raw, InterfaceSpec, Method};
use core::{ffi::c_void, ptr::NonNull};

const INTERFACE: &str = "Landroid/media/AudioManager$OnCommunicationDeviceChangedListener;";
const METHOD: Method<'static> = Method {
    name: "onCommunicationDeviceChanged",
    params: &["Landroid/media/AudioDeviceInfo;"],
    ret: "V",
};
const METHODS: [Method<'static>; 1] = [METHOD];

/// Build-time specification for an app-owned API 31 route listener.
/// Call `emit_dex` on this specification in the app's build script.
pub fn communication_route_listener_spec(class: &str) -> Result<InterfaceSpec<'_>, crate::Error> {
    crate::validate_app_subclass(class, INTERFACE)?;
    Ok(InterfaceSpec::new(class, INTERFACE, &METHODS))
}

/// JNI instance callback: environment, exact listener receiver, nullable
/// AudioDeviceInfo. The app supplies and manages the callback's Rust state.
pub type CommunicationRouteChangedCallback =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);

impl<'thread> raw::Env<'thread> {
    /// Bind the exact generated API 31 interface. Never registers a route
    /// listener, requests focus, switches a route, or captures audio.
    /// Returns None below API 31 without loading the generated class.
    ///
    /// # Safety
    /// Parent, DEX and callback must satisfy `binding::bind_embedded`'s
    /// contract. Keep the native code valid while Android can call it.
    /// Match the exact receiver and use the app's saved session generation
    /// when forwarding callbacks.
    pub unsafe fn bind_communication_route_listener_class<'a>(
        &'a self,
        parent: Option<NonNull<c_void>>,
        class: &str,
        dex: &[u8],
        callback: CommunicationRouteChangedCallback,
    ) -> Result<Option<raw::LocalClass<'a, 'thread>>, binding::Error> {
        if self.android_api_level().map_err(binding::Error::Jni)? < 31 {
            return Ok(None);
        }
        let spec = communication_route_listener_spec(class).map_err(binding::Error::Spec)?;
        let function = NonNull::new((callback as *const ()).cast_mut().cast())
            .expect("a Rust function pointer is nonnull");
        let methods = [NativeBinding { method: METHOD, function }];
        unsafe { binding::bind_embedded(self, parent, &spec, dex, &methods) }.map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_route_listener_method_declares_nullable_device_reference() {
        let name = "Ldev/example/OwnRouteListener;";
        let spec = communication_route_listener_spec(name).unwrap();
        assert_eq!(spec.methods(), [METHOD]);
        assert_eq!(spec.methods()[0].jni_signature().unwrap(), "(Landroid/media/AudioDeviceInfo;)V");
        let dex = spec.emit_dex().unwrap();
        assert!(dex.starts_with(b"dex\n035\0"));
        assert_eq!(dex, communication_route_listener_spec(name).unwrap().emit_dex().unwrap());
        assert!(matches!(communication_route_listener_spec("Landroid/media/Fake;"), Err(crate::Error::InvalidClass)));
    }
}

const FOCUS_INTERFACE: &str = "Landroid/media/AudioManager$OnAudioFocusChangeListener;";
const FOCUS_METHOD: Method<'static> = Method {
    name: "onAudioFocusChange",
    params: &["I"],
    ret: "V",
};
const FOCUS_METHODS: [Method<'static>; 1] = [FOCUS_METHOD];

/// Build-time specification for the app's AudioFocusRequest listener.
/// The generated class requires the bridge's Android 26+ DEX loader.
pub fn audio_focus_listener_spec(class: &str) -> Result<InterfaceSpec<'_>, crate::Error> {
    crate::validate_app_subclass(class, FOCUS_INTERFACE)?;
    Ok(InterfaceSpec::new(class, FOCUS_INTERFACE, &FOCUS_METHODS))
}

/// JNI instance callback: environment, exact listener receiver, signed
/// Android focus-change value. Unknown values are passed through unchanged.
pub type AppAudioFocusChangeCallback =
    unsafe extern "system" fn(*mut c_void, *mut c_void, i32);

impl<'thread> raw::Env<'thread> {
    /// Bind the generated focus listener without building or requesting audio
    /// focus. None means the bridge DEX loader's API floor was not met.
    ///
    /// # Safety
    /// Parent, DEX and callback must satisfy the embedded binding contract.
    /// Match the receiver and the original focus token when passing the event
    /// into the existing app-owned audio session.
    pub unsafe fn bind_audio_focus_listener_class<'a>(
        &'a self,
        parent: Option<NonNull<c_void>>,
        class: &str,
        dex: &[u8],
        callback: AppAudioFocusChangeCallback,
    ) -> Result<Option<raw::LocalClass<'a, 'thread>>, binding::Error> {
        if self.android_api_level().map_err(binding::Error::Jni)? < 26 {
            return Ok(None);
        }
        let spec = audio_focus_listener_spec(class).map_err(binding::Error::Spec)?;
        let function = NonNull::new((callback as *const ()).cast_mut().cast())
            .expect("a Rust function pointer is nonnull");
        let methods = [NativeBinding { method: FOCUS_METHOD, function }];
        unsafe { binding::bind_embedded(self, parent, &spec, dex, &methods) }.map(Some)
    }
}

#[cfg(test)]
#[test]
fn audio_focus_listener_uses_signed_jni_int() {
    let name = "Ldev/example/OwnFocusListener;";
    let spec = audio_focus_listener_spec(name).unwrap();
    assert_eq!(spec.methods()[0].jni_signature().unwrap(), "(I)V");
    assert_eq!(spec.emit_dex().unwrap(), audio_focus_listener_spec(name).unwrap().emit_dex().unwrap());
    assert!(matches!(audio_focus_listener_spec("Landroid/media/FakeFocus;"), Err(crate::Error::InvalidClass)));
}
