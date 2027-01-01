//! Write whole Android apps in Rust: a general-purpose library meant to be
//! called by AI assistants, for new devices (floor: devices shipping Android
//! 15 with kernel 6.6+, see the README).
//!
//! Start with `ui::App` and `ui_app!` (feature `ui`); background work is [`task::Task`].
//! `cargo api <purpose>` finds an item, and `llms.txt` / `AGENTS.md` in the
//! repository map tasks to items.
//!
//! The library has no dependencies with default features and can be used by
//! build scripts on the host, for example to emit callback classes as DEX.
//! Enable `runtime` for the jni-rs adapter.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(feature = "audio")]
pub mod audio;
pub mod history;
pub mod task;
#[cfg(feature = "ui")]
pub mod ui;
pub mod binding;
pub mod native;
#[cfg(feature = "network")]
pub mod network;
#[cfg(feature = "network")]
pub mod tls;
pub mod service_binding;
mod service_connection_dex;
pub use service_connection_dex::{private_service_connection_spec, PrivateServiceComponentEvent, PrivateServiceConnected, PrivateServiceConnectionCallbacks};
mod dex;
pub mod raw;
#[cfg(feature = "telecom")]
pub mod telecom;
#[cfg(feature = "telecom")]
mod telecom_state;
#[cfg(feature = "runtime")]
pub mod runtime;

pub use dex::Method;
mod spec;
pub use spec::InterfaceSpec;
mod preferences_listener_dex;
pub use preferences_listener_dex::{preferences_listener_spec, PreferencesChangedCallback};
mod app_back_dex;
pub use app_back_dex::{app_back_animation_spec, app_back_listener_spec, AppBackAnimationCallbacks, AppBackInvokedCallback, AppBackProgressCallback};

mod communication_route_dex;
pub use communication_route_dex::{
    audio_focus_listener_spec, communication_route_listener_spec, AppAudioFocusChangeCallback,
    CommunicationRouteChangedCallback,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    InvalidClass,
    InvalidMethodName,
    InvalidDescriptor,
    DuplicateMethod,
    InvalidLibraryName,
    TooManyMethodsOrParameters,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidClass => "Use a JNI class descriptor like Lcom/example/Callback; that is not a java.lang class and differs from the superclass",
            Self::InvalidMethodName => "Use a Java method name of at most 128 ASCII letters, digits, _ or $ that does not start with a digit",
            Self::InvalidDescriptor => "Use JNI type descriptors such as I, J, Z, [B or Ljava/lang/String; for parameters and the return type",
            Self::DuplicateMethod => "Declare each method name and parameter list once; overloads cannot differ only by return type",
            Self::InvalidLibraryName => "Pass the bare library name, such as myapp for libmyapp.so: at most 128 ASCII letters, digits or _, without lib, .so or a path",
            Self::TooManyMethodsOrParameters => "Split the class: declare at most 128 methods, each with at most 254 parameter slots (long and double take two)",
        })
    }
}

impl std::error::Error for Error {}

/// Emit one class implementing an interface with native instance methods.
/// The class has no constructor; instantiate it using the runtime adapter.
/// This function validates syntax, not whether the Android interface exists
/// or whether every required method is present on the target API level.
pub fn interface(class: &str, interface: &str, methods: &[Method<'_>]) -> Result<Vec<u8>, Error> {
    InterfaceSpec::new(class, interface, methods).emit_dex()
}

/// Emit a build-time class that calls its superclass's no-arg constructor
/// and loads the named native library. The app packages the emitted class
/// and exports the JNI symbols for its native instance methods; this
/// function does not modify an APK, manifest or signing configuration.
/// Callers must choose an accessible superclass with a no-arg constructor.
pub fn manifest_class(
    class: &str,
    superclass: &str,
    library: &str,
    methods: &[Method<'_>],
) -> Result<Vec<u8>, Error> {
    validate_classes(class, superclass)?;
    if matches!(
        class,
        "Ljava/lang/Object;" | "Ljava/lang/System;" | "Ljava/lang/String;"
    ) {
        return Err(Error::InvalidClass);
    }
    if library.len() > 128 || !identifier(library) {
        return Err(Error::InvalidLibraryName);
    }
    validate_methods(methods)?;
    Ok(dex::loading_class(class, superclass, library, methods))
}

/// Emit an Android Service subclass with one native onBind override.
/// It has a framework-instantiable constructor and loads the specified
/// app library. Declare it as non-exported in the application's manifest;
/// the DEX itself cannot establish a component visibility boundary.
pub fn private_app_service_class(class: &str, library: &str) -> Result<Vec<u8>, Error> {
    private_app_service_class_with_binding_lifecycle(class, library, false)
}

/// Optionally emit the exact native onUnbind and onRebind overrides in
/// addition to onBind. A consumer selecting lifecycle callbacks must
/// provide both native functions. Android still owns all dispatch.
pub fn private_app_service_class_with_binding_lifecycle(
    class: &str,
    library: &str,
    lifecycle: bool,
) -> Result<Vec<u8>, Error> {
    const PARENT: &str = "Landroid/app/Service;";
    validate_app_subclass(class, PARENT)?;
    const CONTRACT: [Method<'static>; 3] = [
        Method {
            name: "onBind",
            params: &["Landroid/content/Intent;"],
            ret: "Landroid/os/IBinder;",
        },
        Method {
            name: "onUnbind",
            params: &["Landroid/content/Intent;"],
            ret: "Z",
        },
        Method {
            name: "onRebind",
            params: &["Landroid/content/Intent;"],
            ret: "V",
        },
    ];
    let methods = if lifecycle { &CONTRACT[..] } else { &CONTRACT[..1] };
    manifest_class(class, PARENT, library, methods)
}

/// Emit the complete public ComponentCallbacks2 interface contract for a
/// Rust-owned application callback. The caller allocates and registers
/// the instance explicitly. Android determines which events arrive.
pub fn app_trim_callback_class(class: &str) -> Result<Vec<u8>, Error> {
    const CALLBACK: &str = "Landroid/content/ComponentCallbacks2;";
    validate_app_subclass(class, CALLBACK)?;
    interface(class, CALLBACK, &[
        Method { name: "onConfigurationChanged", params: &["Landroid/content/res/Configuration;"], ret: "V" },
        Method { name: "onLowMemory", params: &[], ret: "V" },
        Method { name: "onTrimMemory", params: &["I"], ret: "V" },
    ])
}

/// Emit the foreground app's inert Telecom binding service class. It
/// extends Android's public ConnectionService and only calls super().
/// It contains no initializer, native loading, or call callbacks. This
/// does not declare, start or bind the component, or grant permissions.
pub fn telecom_binding_class(class: &str) -> Result<Vec<u8>, Error> {
    const PARENT: &str = "Landroid/telecom/ConnectionService;";
    validate_app_subclass(class, PARENT)?;
    Ok(dex::constructor_only_class(class, PARENT))
}

/// Emit a final app-owned Android NetworkCallback with a real super()
/// constructor and exact native overrides for available, capabilities, and
/// lost notifications. No initializer or native library loader is emitted.
/// Load it with the app's loader as parent and register the methods before
/// constructing or handing the instance to Android.
pub fn default_network_callback_class(class: &str) -> Result<Vec<u8>, Error> {
    emit_default_network_callback(class, false)
}

/// Opt in to the API29 app-network policy event in addition to the three
/// baseline network callbacks. Register the extra native override with JNI
/// descriptor `(Landroid/net/Network;Z)V` before constructing the class.
/// This generator does not query or alter any policy.
pub fn default_network_policy_callback_class(class: &str) -> Result<Vec<u8>, Error> {
    emit_default_network_callback(class, true)
}

fn emit_default_network_callback(class: &str, include_policy: bool) -> Result<Vec<u8>, Error> {
    const PARENT: &str = "Landroid/net/ConnectivityManager$NetworkCallback;";
    const NETWORK: &str = "Landroid/net/Network;";
    const CAPABILITIES: &str = "Landroid/net/NetworkCapabilities;";
    validate_app_subclass(class, PARENT)?;
    let methods = [
        Method { name: "onAvailable", ret: "V", params: &[NETWORK] },
        Method { name: "onCapabilitiesChanged", ret: "V", params: &[NETWORK, CAPABILITIES] },
        Method { name: "onLost", ret: "V", params: &[NETWORK] },
        Method { name: "onBlockedStatusChanged", ret: "V", params: &[NETWORK, "Z"] },
    ];
    let count = methods.len() - usize::from(!include_policy);
    Ok(dex::registered_subclass(class, PARENT, &methods[..count]))
}

/// Build a Rust-owned subclass for Android's public AudioDeviceCallback.
/// Register the exact callbacks with JNI before constructing the object.
pub fn audio_output_callback_class(class: &str) -> Result<Vec<u8>, Error> {
    const PARENT: &str = "Landroid/media/AudioDeviceCallback;";
    const INFO: &str = "[Landroid/media/AudioDeviceInfo;";
    validate_app_subclass(class, PARENT)?;
    let methods = [
        Method { name: "onAudioDevicesAdded", ret: "V", params: &[INFO] },
        Method { name: "onAudioDevicesRemoved", ret: "V", params: &[INFO] },
    ];
    Ok(dex::registered_subclass(class, PARENT, &methods))
}

fn validate_app_subclass(class: &str, parent: &str) -> Result<(), Error> {
    validate_classes(class, parent)?;
    if !class.contains('/')
        || ["Landroid/", "Ljava/", "Ljavax/", "Ldalvik/", "Lcom/android/"]
            .iter()
            .any(|prefix| class.starts_with(prefix))
    {
        return Err(Error::InvalidClass);
    }
    Ok(())
}

fn validate_classes(class: &str, parent: &str) -> Result<(), Error> {
    if !class_descriptor(class) || !class_descriptor(parent) || class == parent {
        return Err(Error::InvalidClass);
    }
    Ok(())
}

fn identifier(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

fn class_descriptor(s: &str) -> bool {
    s.len() <= 512
        && s.strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .is_some_and(|s| s.split('/').all(identifier))
}

fn valid_type(s: &str, return_position: bool) -> bool {
    let base = s.trim_start_matches('[');
    let arrays = s.len() - base.len();
    arrays <= 255
        && (class_descriptor(base)
            || matches!(base, "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D")
            || (arrays == 0 && return_position && base == "V"))
}

fn validate_methods(methods: &[Method<'_>]) -> Result<(), Error> {
    // Keep this single-class writer below DEX's 16-bit type-index limits,
    // including the worst case where each reference is distinct.
    if methods.len() > 128 {
        return Err(Error::TooManyMethodsOrParameters);
    }
    let mut seen = std::collections::BTreeSet::new();
    for m in methods {
        if m.name.len() > 128 || !identifier(m.name) {
            return Err(Error::InvalidMethodName);
        }
        if m.params.len() > 254 {
            return Err(Error::TooManyMethodsOrParameters);
        }
        let slots = m
            .params
            .iter()
            .map(|p| if matches!(*p, "J" | "D") { 2 } else { 1 })
            .sum::<u16>();
        if slots > 254 {
            return Err(Error::TooManyMethodsOrParameters);
        }
        if !valid_type(m.ret, true) || !m.params.iter().all(|p| valid_type(p, false)) {
            return Err(Error::InvalidDescriptor);
        }
        // Java callback overloads cannot differ only by return type.
        if !seen.insert((m.name, m.params)) {
            return Err(Error::DuplicateMethod);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLASS: &str = "Ldev/lutinrs/Callback;";
    const RUNNABLE: &str = "Ljava/lang/Runnable;";
    const RUN: Method<'_> = Method {
        name: "run",
        params: &[],
        ret: "V",
    };

    #[test]
    fn runtime_class_generation_is_deterministic() {
        let a = interface(CLASS, RUNNABLE, &[RUN]).unwrap();
        let b = interface(CLASS, RUNNABLE, &[RUN]).unwrap();
        assert_eq!(a, b);
        assert_eq!(&a[..4], b"dex\n");
        assert_eq!(
            u32::from_le_bytes(a[32..36].try_into().unwrap()) as usize,
            a.len()
        );
    }

    #[test]
    fn rejects_bad_signatures_before_codegen() {
        assert_eq!(interface(CLASS, CLASS, &[RUN]), Err(Error::InvalidClass));
        assert_eq!(interface("bad", RUNNABLE, &[RUN]), Err(Error::InvalidClass));
        assert_eq!(
            interface(CLASS, RUNNABLE, &[RUN, RUN]),
            Err(Error::DuplicateMethod)
        );
        for bad in ["", "V", "[V", "[", "Lbad/;", "I\0", "é"] {
            let m = Method {
                name: "run",
                params: &[bad],
                ret: "V",
            };
            assert_eq!(
                interface(CLASS, RUNNABLE, &[m]),
                Err(Error::InvalidDescriptor)
            );
        }
        let m = Method {
            name: "<init>",
            params: &[],
            ret: "V",
        };
        assert_eq!(
            interface(CLASS, RUNNABLE, &[m]),
            Err(Error::InvalidMethodName)
        );
    }

    #[test]
    fn audio_device_callback_dex_signatures_are_fixed_and_app_owned() {
        let class = "Ldev/example/Outputs;";
        let first = audio_output_callback_class(class).unwrap();
        assert_eq!(first, audio_output_callback_class(class).unwrap());
        assert_eq!(
            audio_output_callback_class("Landroid/media/Outputs;"),
            Err(Error::InvalidClass)
        );
        for value in [
            "Landroid/media/AudioDeviceCallback;",
            "[Landroid/media/AudioDeviceInfo;",
            "onAudioDevicesAdded",
            "onAudioDevicesRemoved",
        ] {
            assert!(first.windows(value.len()).any(|part| part == value.as_bytes()));
        }
    }

    #[test]
    fn network_callback_class_has_native_methods_and_no_library_loader() {
        let dex = default_network_callback_class("Ldev/example/Callback;").unwrap();
        assert_eq!(dex, default_network_callback_class("Ldev/example/Callback;").unwrap());
        assert_eq!(default_network_callback_class("Landroid/net/Callback;"), Err(Error::InvalidClass));
        for plain in [
            "Landroid/net/ConnectivityManager$NetworkCallback;",
            "onAvailable",
            "onCapabilitiesChanged",
            "onLost",
        ] {
            assert!(dex.windows(plain.len()).any(|w| w == plain.as_bytes()));
        }
        for forbidden in ["<clinit>", "loadLibrary"] {
            assert!(!dex.windows(forbidden.len()).any(|w| w == forbidden.as_bytes()));
        }
    }

    #[test]
    fn network_policy_callback_is_an_explicit_additive_opt_in() {
        let name = "Ldev/example/Callback;";
        let baseline = default_network_callback_class(name).unwrap();
        let extended = default_network_policy_callback_class(name).unwrap();
        let method = b"onBlockedStatusChanged";
        assert!(!baseline.windows(method.len()).any(|w| w == method));
        assert!(extended.windows(method.len()).any(|w| w == method));
        assert_eq!(extended, default_network_policy_callback_class(name).unwrap());
    }

    #[test]
    fn telecom_binding_class_requires_an_app_class() {
        assert!(telecom_binding_class("Ldev/example/OwnBinding;").is_ok());
        assert_eq!(telecom_binding_class("LBinding;"), Err(Error::InvalidClass));
        assert_eq!(telecom_binding_class("Landroid/telecom/Fake;"), Err(Error::InvalidClass));
        assert_eq!(telecom_binding_class("Ldev/example/Bad-Name;"), Err(Error::InvalidClass));
    }

    #[test]
    fn manifest_class_accepts_framework_receiver_shape() {
        let parent = "Landroid/content/BroadcastReceiver;";
        let methods = [Method {
            name: "onReceive",
            params: &["Landroid/content/Context;", "Landroid/content/Intent;"],
            ret: "V",
        }];
        assert_eq!(
            manifest_class(CLASS, parent, "bad name", &methods),
            Err(Error::InvalidLibraryName)
        );
        assert_ne!(
            manifest_class(CLASS, parent, "bridge", &methods).unwrap(),
            interface(CLASS, RUNNABLE, &[RUN]).unwrap()
        );
    }

    #[test]
    fn rejects_excess_parameter_slots() {
        let params = ["J"; 128];
        let m = Method {
            name: "run",
            params: &params,
            ret: "V",
        };
        assert_eq!(
            interface(CLASS, RUNNABLE, &[m]),
            Err(Error::TooManyMethodsOrParameters)
        );
    }
}
