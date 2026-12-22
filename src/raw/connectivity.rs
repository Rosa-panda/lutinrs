//! Read-only default-network availability for the calling app.
//! No addresses, network identifiers, scans or active network operations.
use super::super::{Env, Error, JValue};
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
impl Env<'_> {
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
        let context_class = self.find_class(c"android/content/Context")?;
        let service = method_id(
            self,
            &context_class,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            "Context.getSystemService",
        )?;
        let name = new_key(self, "connectivity")?;
        let table = self.ready_table()?;
        // SAFETY: exact object/boolean call and local deletion slots.
        let (call, boolean, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: name.ptr.as_ptr(),
        }];
        // SAFETY: Android's connectivity service returns ConnectivityManager.
        let manager = self.owned_ref(
            unsafe {
                call(
                    self.ptr.as_ptr(),
                    context.as_ptr(),
                    service.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "ConnectivityManager service",
        )?;
        let class = self.find_class(c"android/net/ConnectivityManager")?;
        // SAFETY: live manager, exact Network result.
        let network = match unsafe {
            object_no_args(
                self,
                manager.ptr,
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
                    manager.ptr.as_ptr(),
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
        let caps_class = self.find_class(c"android/net/NetworkCapabilities")?;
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
            let result = unsafe {
                boolean(
                    self.ptr.as_ptr(),
                    caps.ptr.as_ptr(),
                    id.as_ptr(),
                    args.as_ptr(),
                )
            } != 0;
            if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(result)
            }
        };
        Ok(ConnectivityState::Available(NetworkAvailability {
            internet_capability: has(12)?, // NET_CAPABILITY_INTERNET
            validated: has(16)?,           // NET_CAPABILITY_VALIDATED
            not_metered: has(11)?,         // NET_CAPABILITY_NOT_METERED
        }))
    }
}
