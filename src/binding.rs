//! Connect one validated callback declaration to a frame-local JNI class.
use crate::{raw, InterfaceSpec, Method};
use core::{ffi::c_void, ptr::NonNull};
use std::{collections::BTreeSet, ffi::CString};

/// One native implementation of a method from the shared DEX declaration.
pub struct NativeBinding<'decl> {
    pub method: Method<'decl>,
    pub function: NonNull<c_void>,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Spec(crate::Error),
    BindingCount,
    UnknownMethod,
    DuplicateBinding,
    Metadata,
    Jni(raw::Error),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Spec(err) => write!(f, "invalid callback declaration: {err}"),
            Self::BindingCount => f.write_str("each declared method requires one native binding"),
            Self::UnknownMethod => f.write_str("native binding does not match a declared method"),
            Self::DuplicateBinding => f.write_str("native method was bound more than once"),
            Self::Metadata => {
                f.write_str("callback metadata is not a valid JNI name or descriptor")
            }
            Self::Jni(err) => write!(f, "direct JNI binding failed: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spec(err) => Some(err),
            Self::Jni(err) => Some(err),
            _ => None,
        }
    }
}

struct Prepared {
    name: CString,
    descriptor: CString,
    function: NonNull<c_void>,
}

fn prepare(
    spec: &InterfaceSpec<'_>,
    bindings: &[NativeBinding<'_>],
) -> Result<(CString, Vec<Prepared>), Error> {
    spec.validate().map_err(Error::Spec)?;
    if bindings.len() != spec.methods().len() {
        return Err(Error::BindingCount);
    }
    let class = CString::new(spec.validated_binary_name()).map_err(|_| Error::Metadata)?;
    let mut seen = BTreeSet::new();
    let rows = bindings
        .iter()
        .map(|binding| {
            if !spec.methods().contains(&binding.method) {
                return Err(Error::UnknownMethod);
            }
            if !seen.insert((binding.method.name, binding.method.params)) {
                return Err(Error::DuplicateBinding);
            }
            Ok(Prepared {
                name: CString::new(binding.method.name).map_err(|_| Error::Metadata)?,
                descriptor: CString::new(binding.method.validated_signature())
                    .map_err(|_| Error::Metadata)?,
                function: binding.function,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok((class, rows))
}

/// Load and register an embedded callback on Android. This uses only
/// the direct Rust JNI implementation. The result stays inside the supplied
/// JNI frame; this function does not provide a process-global cache.
///
/// # Safety
/// The DEX bytes must be the trusted build output of this exact spec. The
/// parent, when present, must be a live JNI ClassLoader reference in this VM.
/// Each function must have the declared JNI instance ABI, must not unwind
/// into Java, and must remain valid while the JVM might call it, including
/// after a failed registration. Call during initialization, not per event.
pub unsafe fn bind_embedded<'env, 'thread>(
    env: &'env raw::Env<'thread>,
    parent: Option<NonNull<c_void>>,
    spec: &InterfaceSpec<'_>,
    dex: &[u8],
    bindings: &[NativeBinding<'_>],
) -> Result<raw::LocalClass<'env, 'thread>, Error> {
    let (class_name, prepared) = prepare(spec, bindings)?;
    let methods = prepared
        .iter()
        .map(|row| {
            raw::NativeMethod::new(&row.name, &row.descriptor, row.function).ok_or(Error::Metadata)
        })
        .collect::<Result<Vec<_>, _>>()?;

    // SAFETY: caller promises trusted matching DEX and parent reference.
    let class =
        unsafe { env.load_embedded_dex_class(parent, dex, &class_name) }.map_err(Error::Jni)?;
    // SAFETY: loader identity was verified and caller guarantees callback ABI.
    unsafe { class.register_natives(&methods) }.map_err(Error::Jni)?;
    Ok(class)
}

/// One retained registration, scoped to an explicit VM owner. It is not an
/// implicit process singleton: callers choose how long to keep it alive.
///
/// Reuse is permitted only with the original parent loader identity. A
/// mismatched loader is a cache miss; the caller can explicitly bind another
/// class against the new parent. Dropping this guard releases the global
/// reference but does not unregister still-reachable Java callbacks.
pub struct RetainedBinding<'owner, 'vm> {
    class: raw::VmGlobalClass<'owner, 'vm>,
}

impl RetainedBinding<'_, '_> {
    /// Obtain a fresh local class reference for this parent, without copying
    /// the DEX or registering native methods again.
    ///
    /// # Safety
    /// parent must be None or a live java.lang.ClassLoader reference in env,
    /// usable on the current thread. The cached callback declaration and
    /// function pointers must still be valid for the application.
    pub unsafe fn local_for_parent<'env, 'thread>(
        &self,
        env: &'env raw::Env<'thread>,
        parent: Option<NonNull<c_void>>,
    ) -> Result<Option<raw::LocalClass<'env, 'thread>>, Error> {
        let local = self.class.local(env).map_err(Error::Jni)?;
        // SAFETY: caller supplies a live parent; local belongs to env.
        if unsafe { local.defining_parent_matches(parent) }.map_err(Error::Jni)? {
            Ok(Some(local))
        } else {
            Ok(None)
        }
    }

    /// Explicitly release the retained class reference, reporting VM errors.
    pub fn close(self) -> Result<(), Error> {
        self.class.close().map_err(Error::Jni)
    }
}

/// Bind one trusted app-owned callback and retain it independently of the
/// creating JNI frame. Use local_for_parent for subsequent Activity instances.
///
/// # Safety
/// The contracts of bind_embedded apply, including exact build-time DEX and
/// callback ABIs. All native functions must remain valid wherever the Java
/// callbacks may still be reachable, even after the retained guard drops.
pub unsafe fn bind_retained<'owner, 'vm>(
    vm: &'owner raw::Vm<'vm>,
    env: &raw::Env<'_>,
    parent: Option<NonNull<c_void>>,
    spec: &InterfaceSpec<'_>,
    dex: &[u8],
    bindings: &[NativeBinding<'_>],
) -> Result<RetainedBinding<'owner, 'vm>, Error> {
    // Reject a mismatched VM before loading or registering any class.
    vm.check_env(env).map_err(Error::Jni)?;
    // SAFETY: caller guarantees all contracts of bind_embedded.
    let class = unsafe { bind_embedded(env, parent, spec, dex, bindings) }?;
    let class = vm.keep_class(&class).map_err(Error::Jni)?;
    Ok(RetainedBinding { class })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Method<'static> = Method {
        name: "run",
        params: &["I"],
        ret: "V",
    };
    const TWO: Method<'static> = Method {
        name: "run",
        params: &["J"],
        ret: "V",
    };
    const SPEC: InterfaceSpec<'static> =
        InterfaceSpec::new("Lsample/Callback;", "Lsample/Listener;", &[ONE, TWO]);
    extern "system" fn stub() {}

    fn entry(method: Method<'_>) -> NativeBinding<'_> {
        NativeBinding {
            method,
            function: NonNull::new(stub as *mut c_void).unwrap(),
        }
    }

    #[test]
    fn exact_descriptors_follow_the_selected_overloads() {
        let (class, rows) = prepare(&SPEC, &[entry(TWO), entry(ONE)]).unwrap();
        assert_eq!(class.as_c_str(), c"sample.Callback");
        assert_eq!(rows[0].descriptor.as_c_str(), c"(J)V");
        assert_eq!(rows[1].descriptor.as_c_str(), c"(I)V");
    }

    #[test]
    fn rejects_incomplete_unknown_and_duplicate_bindings_before_loading() {
        assert!(matches!(
            prepare(&SPEC, &[entry(ONE)]),
            Err(Error::BindingCount)
        ));
        assert!(matches!(
            prepare(&SPEC, &[entry(ONE), entry(ONE)]),
            Err(Error::DuplicateBinding)
        ));
        let unknown = Method { ret: "I", ..TWO };
        assert!(matches!(
            prepare(&SPEC, &[entry(ONE), entry(unknown)]),
            Err(Error::UnknownMethod)
        ));
    }
}
