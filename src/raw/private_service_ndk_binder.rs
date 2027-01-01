//! Scoped JNI-to-NDK conversion for an observed same-process private-service endpoint.
use super::super::{Env, Error, LocalInstance};
use super::{MainThread, PrivateServiceSession, PrivateServiceSessionError};
use core::{
    ffi::c_void,
    ptr::NonNull,
};
use std::sync::OnceLock;

type FromJava = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type ToJava = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type BinderTest = unsafe extern "C" fn(*const c_void) -> bool;
type DecStrong = unsafe extern "C" fn(*mut c_void);
struct Api {
    from_java: FromJava,
    to_java: ToJava,
    remote: BinderTest,
    alive: BinderTest,
    dec: DecStrong,
}
static API: OnceLock<Option<Api>> = OnceLock::new();
fn api() -> Option<&'static Api> {
    API.get_or_init(|| {
        crate::native::resolve_ndk_table(c"libbinder_ndk.so", |lookup| {
            macro_rules! load {
                ($name:literal, $sig:ty) => {{
                    let symbol = lookup($name)?;
                    // SAFETY: fixed public NDK declarations independently ABI-checked.
                    unsafe { core::mem::transmute::<*mut c_void, $sig>(symbol.as_ptr()) }
                }};
            }
            Some(Api {
                from_java: load!(c"AIBinder_fromJavaBinder", FromJava),
                to_java: load!(c"AIBinder_toJavaBinder", ToJava),
                remote: load!(c"AIBinder_isRemote", BinderTest),
                alive: load!(c"AIBinder_isAlive", BinderTest),
                dec: load!(c"AIBinder_decStrong", DecStrong),
            })
        })
    })
    .as_ref()
}

#[derive(Debug)]
#[non_exhaustive]
pub enum PrivateNdkBinderError {
    DeviceUnsupported { requires: &'static str },
    NullConversion,
    RemoteEndpoint,
    Jni(Error),
    Session(PrivateServiceSessionError),
}
impl From<Error> for PrivateNdkBinderError {
    fn from(error: Error) -> Self {
        Self::Jni(error)
    }
}
impl From<PrivateServiceSessionError> for PrivateNdkBinderError {
    fn from(error: PrivateServiceSessionError) -> Self {
        Self::Session(error)
    }
}
impl core::fmt::Display for PrivateNdkBinderError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::NullConversion => f.write_str("Android returned no native binder for the service; unbind and bind again"),
            Self::RemoteEndpoint => f.write_str("The bound service runs in another process; bind only to a service declared in this app's own process"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::Session(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for PrivateNdkBinderError {}

/// One strong NDK Binder reference, confined to the current app thread and
/// callback observation. No public raw pointer, service lookup or transaction.
pub struct ScopedLocalServiceBinder<'env, 'thread> {
    env: &'env Env<'thread>,
    api: &'static Api,
    handle: NonNull<c_void>,
}
impl<'thread> ScopedLocalServiceBinder<'_, 'thread> {
    /// Read the native handle's current liveness bit. This is not a delivery
    /// acknowledgement or a promise about the app's subsequent binding state.
    pub fn is_alive(&self) -> bool {
        // SAFETY: the scope retains a live strong reference.
        unsafe { (self.api.alive)(self.handle.as_ptr()) }
    }

    /// Call the fixed scalar protocol on a connected app-owned Rust Binder.
    /// Java-owned or differently typed endpoints are rejected without a
    /// transaction. This is synchronous; handlers must not wait for the
    /// Android main thread while a binding callback is active.
    pub fn call_app_local_scalar(
        &self,
        operation: u16,
        value: i64,
    ) -> Result<i64, crate::native::LocalBinderError> {
        // SAFETY: construction rejected remote endpoints and this scope
        // holds a strong reference throughout the call.
        unsafe { crate::native::call_scoped_app_binder(self.handle, operation, value) }
    }

    /// Exchange an immutable descriptor with the app's own connected Rust
    /// Service. The returned descriptor is independently owned and can
    /// outlive the binding. The endpoint's configured bound applies to
    /// both directions, and writes and resizing remain disallowed.
    pub fn exchange_app_local_sealed_memory(
        &self,
        operation: u16,
        memory: &crate::native::SealedAppMemory,
    ) -> Result<crate::native::SealedAppMemory, crate::native::LocalBinderError> {
        // SAFETY: this scope holds the verified process-local strong owner.
        unsafe { crate::native::exchange_scoped_app_binder_memory(self.handle, operation, memory) }
    }

    /// Reproject this scoped native Binder into a JNI local reference in
    /// the same frame. The caller owns only the returned local handle.
    pub fn java_local(&self) -> Result<LocalInstance<'_, 'thread>, PrivateNdkBinderError> {
        if self.env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        // The public NDK docs describe a local result. Android 15's
        // JavaBBinder path can instead return its preexisting strong global.
        // Our native strong owner keeps it live while JNI normalizes it.
        let java = unsafe { (self.api.to_java)(self.env.ptr.as_ptr().cast(), self.handle.as_ptr()) };
        Ok(unsafe { self.env.own_platform_object_ref(java, "AIBinder_toJavaBinder")? })
    }
}
impl Drop for ScopedLocalServiceBinder<'_, '_> {
    fn drop(&mut self) {
        // SAFETY: this owner releases the one acquisition from fromJavaBinder.
        unsafe { (self.api.dec)(self.handle.as_ptr()) };
    }
}

impl<'thread> Env<'thread> {
    /// Export only a Rust-owned, process-local endpoint as the return
    /// value of this app's own non-exported Service.onBind callback.
    /// No ServiceManager publication, proxy import, or transaction occurs.
    ///
    /// # Safety
    /// service must be this app's actual live Service receiver for onBind,
    /// in the current JNI frame. Return the resulting local object only to
    /// that callback, not to another app or another process.
    pub unsafe fn return_private_service_binder<'env>(
        &'env self,
        service: NonNull<c_void>,
        binder: &crate::native::AppLocalBinder,
    ) -> Result<LocalInstance<'env, 'thread>, PrivateNdkBinderError> {
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let service_class = self.find_class(c"android/app/Service")?;
        if !unsafe { service_class.is_instance(service)? } {
            return Err(Error::UnexpectedJavaType("Service").into());
        }
        let name = unsafe { self.object_class_name(service)? };
        let readiness = unsafe { self.resolve_private_service(service, &name)? };
        if readiness != super::PrivateServiceResolution::Ready {
            return Err(PrivateServiceSessionError::Resolution(readiness).into());
        }
        let api = api().ok_or(PrivateNdkBinderError::DeviceUnsupported { requires: "AIBinder_fromJavaBinder and AIBinder_toJavaBinder (Android 10, API 29)" })?;
        // SAFETY: genuine local Rust-owned Binder and the same JNI frame.
        // The Rust strong owner stays live while we normalize the platform
        // reference's ownership, just as for the reverse projection.
        let object =
            unsafe { (api.to_java)(self.ptr.as_ptr().cast(), binder.as_native_binder().as_ptr()) };
        Ok(unsafe { self.own_platform_object_ref(object, "private Service onBind result")? })
    }
}

impl PrivateServiceSession<'_, '_> {
    /// Borrow a local NDK Binder after this app-private service has connected.
    /// Rejects remote endpoints, performs no implicit transaction, and
    /// independently balances native reference ownership. The handle never escapes this operation.
    pub fn with_connected_native_binder<T>(
        &self,
        main: &MainThread<'_, '_>,
        body: impl FnOnce(&ScopedLocalServiceBinder<'_, '_>) -> T,
    ) -> Result<Option<T>, PrivateNdkBinderError> {
        let env = main.env();
        self.with_connected_binder(main, |java| {
            let api = api().ok_or(PrivateNdkBinderError::DeviceUnsupported { requires: "AIBinder_fromJavaBinder and AIBinder_toJavaBinder (Android 10, API 29)" })?;
            // SAFETY: the exact Java Binder was validated in the session's
            // callback and remains live in this frame; converter adds one ref.
            let raw = unsafe { (api.from_java)(env.ptr.as_ptr().cast(), java.as_raw()) };
            let binder =
                NonNull::new(raw).map(|handle| ScopedLocalServiceBinder { env, api, handle });
            if env.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            let binder = binder.ok_or(PrivateNdkBinderError::NullConversion)?;
            // SAFETY: the scoped value has a strong reference. A remote
            // proxy is immediately rejected and decStrong runs on Drop.
            if unsafe { (api.remote)(binder.handle.as_ptr()) } {
                return Err(PrivateNdkBinderError::RemoteEndpoint);
            }
            Ok(body(&binder))
        })?
        .transpose()
    }
}
