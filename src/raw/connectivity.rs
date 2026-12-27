//! Default-network observations and explicit, per-transport Internet requests.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{
    calls::{method_id, object_no_args},
    intent::new_key,
    PermissionState,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

/// Android's advertised capabilities for the app's active default network.
/// Validation is Android's assessment, not a guarantee any host is reachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkAvailability {
    pub internet_capability: bool,
    pub validated: bool,
    pub not_metered: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectivityState {
    PermissionUnavailable(PermissionState),
    NoDefaultNetwork,
    CapabilityUnavailable,
    Available(NetworkAvailability),
}
/// A link-local setting reported by Android, not an IP path MTU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLinkMtu {
    SystemDefault,
    Explicit(core::num::NonZeroU32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppDefaultNetworkLinkMtu {
    PermissionUnavailable(PermissionState),
    NoDefaultNetwork,
    LinkPropertiesUnavailable,
    Observed(AppLinkMtu),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLinkMtuError {
    Bridge(Error),
    UnsupportedApi(i32),
    InvalidMtu(i32),
}

impl From<Error> for AppLinkMtuError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl core::fmt::Display for AppLinkMtuError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for AppLinkMtuError {}

fn decode_link_mtu(raw: i32) -> Result<AppLinkMtu, AppLinkMtuError> {
    let mtu = u32::try_from(raw).map_err(|_| AppLinkMtuError::InvalidMtu(raw))?;
    Ok(match core::num::NonZeroU32::new(mtu) {
        Some(mtu) => AppLinkMtu::Explicit(mtu),
        None => AppLinkMtu::SystemDefault,
    })
}

impl Env<'_> {
    /// Observe the Android 11+ setting for the app's active link. Zero from
    /// LinkProperties means no override, not an inferred numeric MTU.
    /// Does not request permission, send packets, enumerate routes, expose
    /// identifiers or bind sockets. The network can change across lookups.
    ///
    /// # Safety
    /// Context must be the calling app's live Context in this JNI frame.
    pub unsafe fn app_default_network_link_mtu(
        &self,
        context: NonNull<c_void>,
    ) -> Result<AppDefaultNetworkLinkMtu, AppLinkMtuError> {
        use AppDefaultNetworkLinkMtu as State;
        let api = self.android_api_level()?;
        if api < 30 {
            return Err(AppLinkMtuError::UnsupportedApi(api));
        }
        // SAFETY: caller supplies a live Context for the calling app.
        let permission = unsafe { self.self_permission(context, "android.permission.ACCESS_NETWORK_STATE") }?;
        if permission != PermissionState::Granted {
            return Ok(State::PermissionUnavailable(permission));
        }
        // SAFETY: same live app Context.
        let manager = unsafe { connectivity_manager(self, context)? };
        let class = self.find_class(c"android/net/ConnectivityManager")?;
        // SAFETY: typed ConnectivityManager and exact Network getter.
        let network = match unsafe { object_no_args(
            self, manager.0.ptr, &class, c"getActiveNetwork",
            c"()Landroid/net/Network;", "ConnectivityManager.getActiveNetwork",
        ) } {
            Ok(network) => network,
            Err(Error::NullResult(_)) => return Ok(State::NoDefaultNetwork),
            Err(error) => return Err(error.into()),
        };
        let method = method_id(
            self, &class, c"getLinkProperties",
            c"(Landroid/net/Network;)Landroid/net/LinkProperties;", "ConnectivityManager.getLinkProperties",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI object call and local deletion slots.
        let (call, delete) = unsafe {
            (addr_of!((*table).call_object_method_a).read(), addr_of!((*table).delete_local_ref).read())
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue { object: network.ptr.as_ptr() }];
        // SAFETY: accept only the live Network object from this exact getter.
        let raw = unsafe { call(self.ptr.as_ptr(), manager.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
        let link = match self.owned_ref(raw, delete, "default LinkProperties") {
            Ok(link) => link,
            Err(Error::NullResult(_)) => return Ok(State::LinkPropertiesUnavailable),
            Err(error) => return Err(error.into()),
        };
        // SAFETY: exact SDK result; API level was checked above.
        let value = unsafe { read_link_mtu(self, link.ptr)? };
        Ok(State::Observed(value))
    }

    /// Read the MTU setting from a live Android 11+ LinkProperties object,
    /// for example an app-scoped network callback payload. No service call
    /// or permission check is made by this getter on the object.
    ///
    /// # Safety
    /// Properties must be a live reference in this JNI frame and not be
    /// concurrently mutated by the caller.
    pub unsafe fn network_link_mtu_from_properties(
        &self,
        properties: NonNull<c_void>,
    ) -> Result<AppLinkMtu, AppLinkMtuError> {
        let api = self.android_api_level()?;
        if api < 30 {
            return Err(AppLinkMtuError::UnsupportedApi(api));
        }
        // SAFETY: caller guarantees reference validity; helper checks its Java type.
        unsafe { read_link_mtu(self, properties) }
    }

    /// Observe the app's active network capability flags once. Only the
    /// standard ACCESS_NETWORK_STATE permission is checked, never requested.
    /// A disappearing network between getters is reported as unavailable.
    /// # Safety
    /// Context must be a live app-owned Android Context in the current
    /// VM/frame and obey the documented system-service contract.
    pub unsafe fn app_connectivity(
        &self,
        context: NonNull<c_void>,
    ) -> Result<ConnectivityState, Error> {
        // SAFETY: caller supplies live app Context; only its own permission.
        let permission =
            unsafe { self.self_permission(context, "android.permission.ACCESS_NETWORK_STATE") }?;
        if permission != PermissionState::Granted {
            return Ok(ConnectivityState::PermissionUnavailable(permission));
        }
        // SAFETY: same app Context as above.
        let manager = unsafe { connectivity_manager(self, context) }?;
        let table = self.ready_table()?;
        // SAFETY: exact object and local reference deletion slots.
        let (call, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let class = self.find_class(c"android/net/ConnectivityManager")?;
        // SAFETY: live manager, exact Network result.
        let network = match unsafe {
            object_no_args(
                self,
                manager.0.ptr,
                &class,
                c"getActiveNetwork",
                c"()Landroid/net/Network;",
                "ConnectivityManager.getActiveNetwork",
            )
        } {
            Ok(network) => network,
            Err(Error::NullResult(_)) => return Ok(ConnectivityState::NoDefaultNetwork),
            Err(error) => return Err(error),
        };
        let id = method_id(
            self,
            &class,
            c"getNetworkCapabilities",
            c"(Landroid/net/Network;)Landroid/net/NetworkCapabilities;",
            "getNetworkCapabilities",
        )?;
        let args = [JValue {
            object: network.ptr.as_ptr(),
        }];
        // SAFETY: exact Network -> NetworkCapabilities signature.
        let caps = match self.owned_ref(
            unsafe {
                call(
                    self.ptr.as_ptr(),
                    manager.0.ptr.as_ptr(),
                    id.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "NetworkCapabilities",
        ) {
            Ok(caps) => caps,
            Err(Error::NullResult(_)) => return Ok(ConnectivityState::CapabilityUnavailable),
            Err(error) => return Err(error),
        };
        // SAFETY: this is the exact NetworkCapabilities result above.
        Ok(ConnectivityState::Available(unsafe {
            self.network_availability_from_callback(caps.ptr)?
        }))
    }

    /// Decode only the three coarse flags in Android's supplied callback
    /// payload. Does not query the manager or identify the network.
    ///
    /// # Safety
    /// `caps` must be a live strong reference usable with this environment.
    pub unsafe fn network_availability_from_callback(
        &self,
        caps: NonNull<c_void>,
    ) -> Result<NetworkAvailability, Error> {
        let caps_class = self.find_class(c"android/net/NetworkCapabilities")?;
        // SAFETY: reference validity is the caller's contract.
        if !unsafe { caps_class.is_instance(caps) }? {
            return Err(Error::UnexpectedJavaType("NetworkCapabilities"));
        }
        let table = self.ready_table()?;
        // SAFETY: CallBooleanMethodA uses the exact JNI table slot.
        let boolean = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let id = method_id(
            self,
            &caps_class,
            c"hasCapability",
            c"(I)Z",
            "NetworkCapabilities.hasCapability",
        )?;
        let has = |constant| -> Result<bool, Error> {
            let args = [JValue { int: constant }];
            // SAFETY: actual capability object, documented int constants.
            let result =
                unsafe { boolean(self.ptr.as_ptr(), caps.as_ptr(), id.as_ptr(), args.as_ptr()) }
                    != 0;
            if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(result)
            }
        };
        Ok(NetworkAvailability {
            internet_capability: has(12)?, // NET_CAPABILITY_INTERNET
            validated: has(16)?,           // NET_CAPABILITY_VALIDATED
            not_metered: has(11)?,         // NET_CAPABILITY_NOT_METERED
        })
    }
}

/// Registration attempt. If Android threw after entering JNI, the token
/// is preserved: Rust cannot assume the service made no state change.
#[must_use = "retain the token and explicitly unregister at lifecycle teardown"]
pub enum DefaultNetworkRegistration<'owner, 'vm> {
    PermissionUnavailable(PermissionState),
    WrongCallbackType,
    Registered(DefaultNetworkSubscription<'owner, 'vm>),
    Uncertain {
        subscription: DefaultNetworkSubscription<'owner, 'vm>,
        error: Error,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum DefaultNetworkClose {
    AlreadyAttempted,
    Unregistered,
    /// Android was invoked, but its effect could not be established.
    Uncertain(Error),
}

/// The exact app-owned manager and callback used at registration. Does
/// not retain the Context or the producer JNIEnv. Dropping it only frees
/// JNI references; it does not silently call into the Android service.
#[must_use = "call unregister explicitly before destroying callback state"]
pub struct DefaultNetworkSubscription<'owner, 'vm> {
    manager: VmGlobalInstance<'owner, 'vm>,
    callback: VmGlobalInstance<'owner, 'vm>,
    attempted_close: bool,
}

/// A requested transport, not a claim about reachability or actual routing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InternetTransport {
    Wifi,
    Cellular,
}

fn internet_request<'env, 'thread>(
    env: &'env Env<'thread>,
    transport: InternetTransport,
) -> Result<LocalInstance<'env, 'thread>, Error> {
    let class = env.find_class(c"android/net/NetworkRequest$Builder")?;
    // SAFETY: public no-argument framework builder, owned entirely by this frame.
    let builder = unsafe { class.construct_no_args() }?;
    let table = env.ready_table()?;
    // SAFETY: exact JNI object-call and reference-deletion slots.
    let call = unsafe { addr_of!((*table).call_object_method_a).read() }
        .ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = unsafe { addr_of!((*table).delete_local_ref).read() }
        .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let id = match transport {
        InternetTransport::Wifi => 1,
        InternetTransport::Cellular => 0,
    };
    for (name, value) in [(c"addTransportType", id), (c"addCapability", 12)] {
        let method = method_id(env, &class, name, c"(I)Landroid/net/NetworkRequest$Builder;", "NetworkRequest.Builder")?;
        let args = [JValue { int: value }];
        // SAFETY: both fluent methods take one int and return a local builder ref.
        let next = unsafe { call(env.ptr.as_ptr(), builder.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
        drop(env.owned_ref(next, delete, "NetworkRequest.Builder")?);
    }
    // SAFETY: the builder is live, and build returns a fresh NetworkRequest.
    unsafe { object_no_args(env, builder.0.ptr, &class, c"build", c"()Landroid/net/NetworkRequest;", "NetworkRequest.build") }
        .map(LocalInstance)
}

const CALLBACK_ARG: &core::ffi::CStr = c"(Landroid/net/ConnectivityManager$NetworkCallback;)V";
const CALLBACK_NAME: &core::ffi::CStr = c"android/net/ConnectivityManager$NetworkCallback";

impl<'vm> Vm<'vm> {
    /// Subscribe to this app's default network (Android API 24+). Use the
    /// supplied `onCapabilitiesChanged` payload; do not query ConnectivityManager
    /// synchronously on the callback thread. Android can deliver events before
    /// this call returns. Give each subscription a fresh callback and give its
    /// Rust event receiver a distinct lifetime/generation.
    ///
    /// # Safety
    /// `context` and `callback` must be live strong JNI references usable in
    /// `env`; context must be the app's Android Context. Callback must be an
    /// initialized app-owned NetworkCallback not previously registered. Setup
    /// and teardown must be serialized by the caller; callbacks must not
    /// reenter borrowed Rust state across JNI. Close explicitly before freeing
    /// callback state, and discard already-queued late events by generation.
    pub unsafe fn register_app_default_network<'owner>(
        &'owner self,
        env: &Env<'_>,
        context: NonNull<c_void>,
        callback: NonNull<c_void>,
    ) -> Result<DefaultNetworkRegistration<'owner, 'vm>, Error> {
        // SAFETY: same context and callback contract as the shared registration.
        unsafe { self.register_network(env, context, callback, None) }
    }

    /// Actively request an Internet network, potentially waking a metered radio.
    /// Use two different callbacks to hold Wi-Fi and cellular concurrently.
    /// Pending until Android calls back; explicitly unregister even on app timeout.
    /// This does not bind the process or move any existing connection.
    ///
    /// # Safety
    /// Same live references, callback isolation and teardown requirements as
    /// `register_app_default_network`. The app must authorize the radio request.
    pub unsafe fn request_internet_network<'owner>(
        &'owner self,
        env: &Env<'_>,
        context: NonNull<c_void>,
        callback: NonNull<c_void>,
        transport: InternetTransport,
    ) -> Result<DefaultNetworkRegistration<'owner, 'vm>, Error> {
        // SAFETY: the caller supplies a fresh callback and a live app context.
        unsafe { self.register_network(env, context, callback, Some(transport)) }
    }

    unsafe fn register_network<'owner>(
        &'owner self,
        env: &Env<'_>,
        context: NonNull<c_void>,
        callback: NonNull<c_void>,
        transport: Option<InternetTransport>,
    ) -> Result<DefaultNetworkRegistration<'owner, 'vm>, Error> {
        self.check_env(env)?;
        // SAFETY: checked VM and caller's app-owned Context contract.
        let permission =
            unsafe { env.self_permission(context, "android.permission.ACCESS_NETWORK_STATE") }?;
        if permission != PermissionState::Granted {
            return Ok(DefaultNetworkRegistration::PermissionUnavailable(
                permission,
            ));
        }
        if transport.is_some() {
            // SAFETY: same live Context. Do not invoke requestNetwork without the grant.
            let change = unsafe { env.self_permission(context, "android.permission.CHANGE_NETWORK_STATE") }?;
            if change != PermissionState::Granted {
                return Ok(DefaultNetworkRegistration::PermissionUnavailable(change));
            }
        }
        let class = env.find_class(CALLBACK_NAME)?;
        // SAFETY: live reference supplied by the caller.
        if !unsafe { class.is_instance(callback) }? {
            return Ok(DefaultNetworkRegistration::WrongCallbackType);
        }
        // SAFETY: caller supplies an app Context.
        let manager = unsafe { connectivity_manager(env, context) }?;
        let request = transport.map(|kind| internet_request(env, kind)).transpose()?;
        let call = if request.is_some() {
            network_callback_call(env, c"requestNetwork", c"(Landroid/net/NetworkRequest;Landroid/net/ConnectivityManager$NetworkCallback;)V")?
        } else {
            network_callback_call(env, c"registerDefaultNetworkCallback", CALLBACK_ARG)?
        };
        // Keep both references before any mutating service call. Duplicate the
        // borrowed callback in this frame; never delete the caller's reference.
        let table = env.ready_table()?;
        // SAFETY: exact local reference creation/deletion JNI slots.
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: a live callback strong reference usable in this env.
        let duplicate = unsafe { new(env.ptr.as_ptr(), callback.as_ptr()) };
        let duplicate = LocalInstance(env.owned_ref(duplicate, delete, "NetworkCallback")?);
        let subscription = DefaultNetworkSubscription {
            manager: self.keep_instance(&manager)?,
            callback: self.keep_instance(&duplicate)?,
            attempted_close: false,
        };
        // SAFETY: both objects match the resolved registration descriptor.
        let result = unsafe { call_callback(env, call, manager.0.ptr, duplicate.0.ptr, request.as_ref()) };
        Ok(match result {
            Ok(()) => DefaultNetworkRegistration::Registered(subscription),
            Err(error) => DefaultNetworkRegistration::Uncertain {
                subscription,
                error,
            },
        })
    }
}

impl DefaultNetworkSubscription<'_, '_> {
    /// Unregister using the original objects. Errors before JNI dispatch leave
    /// the token open for retry. A Java exception is preserved, reported as
    /// uncertain, and never automatically retried. This is not a barrier for
    /// previously dispatched Rust work.
    pub fn unregister(&mut self, env: &Env<'_>) -> Result<DefaultNetworkClose, Error> {
        if self.attempted_close {
            return Ok(DefaultNetworkClose::AlreadyAttempted);
        }
        let manager = self.manager.local(env)?;
        let callback = self.callback.local(env)?;
        let call = network_callback_call(env, c"unregisterNetworkCallback", CALLBACK_ARG)?;
        self.attempted_close = true;
        // SAFETY: these are same-VM local copies of the exact registered objects.
        Ok(
            match unsafe { call_callback(env, call, manager.0.ptr, callback.0.ptr, None) } {
                Ok(()) => DefaultNetworkClose::Unregistered,
                Err(error) => DefaultNetworkClose::Uncertain(error),
            },
        )
    }
}

type CallbackCall = (super::super::CallVoidMethodAFn, NonNull<c_void>);

fn network_callback_call(
    env: &Env<'_>,
    name: &'static core::ffi::CStr,
    signature: &core::ffi::CStr,
) -> Result<CallbackCall, Error> {
    let class = env.find_class(c"android/net/ConnectivityManager")?;
    let method = method_id(env, &class, name, signature, "NetworkCallback method")?;
    let table = env.ready_table()?;
    // SAFETY: exact CallVoidMethodA JNI slot.
    let call = unsafe { addr_of!((*table).call_void_method_a).read() }
        .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    Ok((call, method))
}

unsafe fn call_callback(
    env: &Env<'_>,
    (call, method): CallbackCall,
    manager: NonNull<c_void>,
    callback: NonNull<c_void>,
    request: Option<&LocalInstance<'_, '_>>,
) -> Result<(), Error> {
    let args = [
        JValue { object: request.map_or(core::ptr::null_mut(), |r| r.0.ptr.as_ptr()) },
        JValue { object: callback.as_ptr() },
    ];
    let args = if request.is_some() { &args[..] } else { &args[1..] };
    // SAFETY: caller checked receiver, methods, and reference lifetimes.
    unsafe {
        call(
            env.ptr.as_ptr(),
            manager.as_ptr(),
            method.as_ptr(),
            args.as_ptr(),
        )
    };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(())
    }
}

unsafe fn connectivity_manager<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<LocalInstance<'env, 'thread>, Error> {
    let context_class = env.find_class(c"android/content/Context")?;
    let service = method_id(
        env,
        &context_class,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
        "Context.getSystemService",
    )?;
    let name = new_key(env, "connectivity")?;
    let table = env.ready_table()?;
    // SAFETY: exact object call and local reference deletion slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue {
        object: name.ptr.as_ptr(),
    }];
    // SAFETY: caller supplied the app's Android Context; exact method and arg.
    let object = unsafe {
        call(
            env.ptr.as_ptr(),
            context.as_ptr(),
            service.as_ptr(),
            args.as_ptr(),
        )
    };
    let manager = env.owned_ref(object, delete, "ConnectivityManager service")?;
    let class = env.find_class(c"android/net/ConnectivityManager")?;
    // SAFETY: returned local reference belongs to this env.
    if !unsafe { class.is_instance(manager.ptr) }? {
        return Err(Error::UnexpectedJavaType("ConnectivityManager"));
    }
    Ok(LocalInstance(manager))
}

unsafe fn read_link_mtu(env: &Env<'_>, properties: NonNull<c_void>) -> Result<AppLinkMtu, AppLinkMtuError> {
    let class = env.find_class(c"android/net/LinkProperties")?;
    // SAFETY: valid object from the caller; this confirms its runtime type.
    if !unsafe { class.is_instance(properties) }? {
        return Err(Error::UnexpectedJavaType("LinkProperties").into());
    }
    let method = method_id(env, &class, c"getMtu", c"()I", "LinkProperties.getMtu")?;
    let table = env.ready_table()?;
    // SAFETY: exact JNI int-call slot.
    let call = unsafe { addr_of!((*table).call_int_method_a).read() }
        .ok_or(Error::MissingFunction("CallIntMethodA"))?;
    // SAFETY: checked LinkProperties and its argument-free getter.
    let value = unsafe { call(env.ptr.as_ptr(), properties.as_ptr(), method.as_ptr(), core::ptr::null()) };
    if env.exception_pending()? {
        return Err(Error::PendingException.into());
    }
    decode_link_mtu(value)
}

#[cfg(test)]
mod link_mtu_tests {
    use super::*;

    #[test]
    fn distinguishes_default_explicit_and_invalid_signed_values() {
        assert_eq!(decode_link_mtu(0), Ok(AppLinkMtu::SystemDefault));
        assert_eq!(decode_link_mtu(1420), Ok(AppLinkMtu::Explicit(core::num::NonZeroU32::new(1420).unwrap())));
        assert_eq!(decode_link_mtu(-1), Err(AppLinkMtuError::InvalidMtu(-1)));
    }
}
