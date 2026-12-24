//! Exact typed JNI callback table for Rust-generated private-service DEX.
use crate::{binding::NativeBinding, InterfaceSpec, Method};
use core::{ffi::c_void, ptr::NonNull};

const COMPONENT: &str = "Landroid/content/ComponentName;";
const BINDER: &str = "Landroid/os/IBinder;";
const METHODS: [Method<'static>; 4] = [
    Method {
        name: "onServiceConnected",
        params: &[COMPONENT, BINDER],
        ret: "V",
    },
    Method {
        name: "onServiceDisconnected",
        params: &[COMPONENT],
        ret: "V",
    },
    Method {
        name: "onBindingDied",
        params: &[COMPONENT],
        ret: "V",
    },
    Method {
        name: "onNullBinding",
        params: &[COMPONENT],
        ret: "V",
    },
];

/// Emit the exact build-time declaration for a stateless implementation of
/// Android ServiceConnection. Android dispatches binding death from API 26
/// and null binding from API 28. The caller owns the receiving Rust state.
pub const fn private_service_connection_spec(class: &str) -> InterfaceSpec<'_> {
    InterfaceSpec::new(class, "Landroid/content/ServiceConnection;", &METHODS)
}

/// JNI instance callback: JNIEnv, receiver, ComponentName, and IBinder.
pub type PrivateServiceConnected =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void);
/// JNI instance callback: JNIEnv, receiver and ComponentName.
pub type PrivateServiceComponentEvent =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);

/// Four correctly shaped function types for the generated callback class.
/// The functions must not unwind into Java.
#[derive(Clone, Copy)]
pub struct PrivateServiceConnectionCallbacks {
    pub connected: PrivateServiceConnected,
    pub disconnected: PrivateServiceComponentEvent,
    pub binding_died: PrivateServiceComponentEvent,
    pub null_binding: PrivateServiceComponentEvent,
}

impl PrivateServiceConnectionCallbacks {
    pub fn bindings(self) -> [NativeBinding<'static>; 4] {
        let functions = [
            self.connected as *const (),
            self.disconnected as *const (),
            self.binding_died as *const (),
            self.null_binding as *const (),
        ];
        core::array::from_fn(|i| NativeBinding {
            method: METHODS[i],
            function: NonNull::new(functions[i].cast_mut().cast())
                .expect("function pointer is non-null"),
        })
    }
}

impl<'thread> crate::raw::Env<'thread> {
    /// Load one trusted app-generated ServiceConnection class. Allocate
    /// instances while this local class handle lives. This never binds a service.
    ///
    /// # Safety
    /// Parent and trusted DEX must satisfy bind_embedded's contract. JNI
    /// functions must stay valid while callbacks can be reached and must
    /// not unwind. Route per-attempt state by exact callback identity.
    pub unsafe fn bind_private_service_connection_class<'env>(
        &'env self,
        parent: Option<NonNull<c_void>>,
        class: &str,
        dex: &[u8],
        callbacks: PrivateServiceConnectionCallbacks,
    ) -> Result<crate::raw::LocalClass<'env, 'thread>, crate::binding::Error> {
        let spec = private_service_connection_spec(class);
        let methods = callbacks.bindings();
        unsafe { crate::binding::bind_embedded(self, parent, &spec, dex, &methods) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn connected(
        _: *mut c_void,
        _: *mut c_void,
        _: *mut c_void,
        _: *mut c_void,
    ) {
    }
    unsafe extern "system" fn component(_: *mut c_void, _: *mut c_void, _: *mut c_void) {}

    #[test]
    fn all_four_callbacks_match_exact_jni_descriptors() {
        let callbacks = PrivateServiceConnectionCallbacks {
            connected,
            disconnected: component,
            binding_died: component,
            null_binding: component,
        };
        let spec = private_service_connection_spec("Ldev/lutinrs/OwnServiceConnection;");
        let bindings = callbacks.bindings();
        let names = [
            "onServiceConnected",
            "onServiceDisconnected",
            "onBindingDied",
            "onNullBinding",
        ];
        for (i, (bound, expected)) in bindings.iter().zip(spec.methods()).enumerate() {
            assert_eq!(bound.method, *expected);
            assert_eq!(bound.method.name, names[i]);
            assert_eq!(
                bound.method.jni_signature().unwrap(),
                if i == 0 {
                    "(Landroid/content/ComponentName;Landroid/os/IBinder;)V"
                } else {
                    "(Landroid/content/ComponentName;)V"
                }
            );
        }
        let dex = spec.emit_dex().unwrap();
        assert!(dex.starts_with(b"dex\n035\0"));
        for name in names {
            assert!(dex
                .windows(name.len())
                .any(|bytes| bytes == name.as_bytes()));
        }
    }
}
