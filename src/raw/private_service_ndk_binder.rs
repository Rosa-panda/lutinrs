//! Scoped JNI-to-NDK conversion for an observed same-process private-service endpoint.
use super::super::{Env, Error, LocalInstance};
use super::{MainThread, PrivateServiceSession, PrivateServiceSessionError};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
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
pub enum PrivateNdkBinderError {
    NativeInterfaceUnavailable,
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
        write!(f, "{self:?}")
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

    /// Reproject this scoped native Binder into a JNI local reference in
    /// the same frame. The caller owns only the returned local handle.
    pub fn java_local(&self) -> Result<LocalInstance<'_, 'thread>, PrivateNdkBinderError> {
        if self.env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let table = self.env.ready_table()?;
        let delete = unsafe { addr_of!((*table).delete_local_ref).read() }
            .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact public NDK converter; env and native strong ref are live.
        let java =
            unsafe { (self.api.to_java)(self.env.ptr.as_ptr().cast(), self.handle.as_ptr()) };
        Ok(LocalInstance(self.env.owned_ref(
            java,
            delete,
            "AIBinder_toJavaBinder",
        )?))
    }
}
impl Drop for ScopedLocalServiceBinder<'_, '_> {
    fn drop(&mut self) {
        // SAFETY: this owner releases the one acquisition from fromJavaBinder.
        unsafe { (self.api.dec)(self.handle.as_ptr()) };
    }
}

impl PrivateServiceSession<'_, '_> {
    /// Borrow a local NDK Binder after this app-private service has connected.
    /// Rejects remote endpoints, does not transact, and independently balances
    /// native reference ownership. The handle never escapes this operation.
    pub fn with_connected_native_binder<T>(
        &self,
        main: &MainThread<'_, '_>,
        body: impl FnOnce(&ScopedLocalServiceBinder<'_, '_>) -> T,
    ) -> Result<Option<T>, PrivateNdkBinderError> {
        let env = main.env();
        self.with_connected_binder(main, |java| {
            if env.android_api_level()? < 29 {
                return Err(PrivateNdkBinderError::NativeInterfaceUnavailable);
            }
            let api = api().ok_or(PrivateNdkBinderError::NativeInterfaceUnavailable)?;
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
