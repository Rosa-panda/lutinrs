//! Correlate Android default-network callbacks without retrieving network IDs.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{calls::method_id, NetworkAvailability};
use core::{
    ffi::c_void,
    num::NonZeroU64,
    ptr::{addr_of, NonNull},
};

/// Current coarse state for the application's own default network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultNetworkSnapshot {
    NoDefault,
    WaitingForCapabilities,
    Available(NetworkAvailability),
}

/// Latest platform policy bit for this app and the current default network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultNetworkAccess {
    NotReported,
    Blocked,
    NotBlocked,
}

/// The only durable payload is a private VM reference to the current Network.
/// Do not share borrowed JNI callback arguments or perform synchronous
/// ConnectivityManager queries from callbacks. Serialize this tracker on an
/// app-owned handler/worker and give each registration a fresh generation.
pub struct DefaultNetworkTracker<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    generation: Option<NonZeroU64>,
    current: Option<VmGlobalInstance<'owner, 'vm>>,
    snapshot: DefaultNetworkSnapshot,
    access: DefaultNetworkAccess,
}

impl<'owner, 'vm> DefaultNetworkTracker<'owner, 'vm> {
    pub fn new(vm: &'owner Vm<'vm>, generation: NonZeroU64) -> Self {
        Self {
            vm,
            generation: Some(generation),
            current: None,
            snapshot: DefaultNetworkSnapshot::NoDefault,
            access: DefaultNetworkAccess::NotReported,
        }
    }

    pub fn snapshot(&self) -> DefaultNetworkSnapshot {
        self.snapshot
    }

    /// The reported app-access bit, independent of network capabilities.
    /// NotBlocked does not imply reachability or successful internet use.
    pub fn access(&self) -> DefaultNetworkAccess {
        self.access
    }

    /// Fence queued events before explicitly unregistering the Android callback.
    pub fn close(&mut self) {
        self.generation = None;
        self.current = None;
        self.snapshot = DefaultNetworkSnapshot::NoDefault;
        self.access = DefaultNetworkAccess::NotReported;
    }

    /// Return a state update only when the current default changes.
    ///
    /// # Safety
    /// The event must originate from the app's own ordered default-network
    /// callback stream. A matched generation's `network` must be a live strong
    /// JNI Network reference usable with `env`.
    pub unsafe fn available(
        &mut self,
        env: &Env<'_>,
        generation: NonZeroU64,
        network: NonNull<c_void>,
    ) -> Result<Option<DefaultNetworkSnapshot>, Error> {
        if self.generation != Some(generation) {
            return Ok(None);
        }
        self.vm.check_env(env)?;
        // SAFETY: reference belongs to the same VM and this callback frame.
        if unsafe { self.matches(env, network) }? {
            return Ok(None);
        }
        let network_class = env.find_class(c"android/net/Network")?;
        // SAFETY: this is a live callback strong reference.
        if !unsafe { network_class.is_instance(network) }? {
            return Err(Error::UnexpectedJavaType("Network"));
        }
        let table = env.ready_table()?;
        // SAFETY: exact JNI slots for frame-local reference ownership.
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: duplicate the borrowed reference; do not delete the original.
        let local = unsafe { new(env.ptr.as_ptr(), network.as_ptr()) };
        let local = LocalInstance(env.owned_ref(local, delete, "Network")?);
        self.current = Some(self.vm.keep_instance(&local)?);
        self.snapshot = DefaultNetworkSnapshot::WaitingForCapabilities;
        self.access = DefaultNetworkAccess::NotReported;
        Ok(Some(self.snapshot))
    }

    /// Parse capabilities only for the current network and generation.
    ///
    /// # Safety
    /// The event must belong to the app's own ordered default-network callback
    /// stream. Matched generation arguments must be live JNI strong references
    /// from this frame, of Network and NetworkCapabilities respectively.
    pub unsafe fn capabilities_changed(
        &mut self,
        env: &Env<'_>,
        generation: NonZeroU64,
        network: NonNull<c_void>,
        caps: NonNull<c_void>,
    ) -> Result<Option<DefaultNetworkSnapshot>, Error> {
        // SAFETY: matched generation references obey this method's contract.
        if self.generation != Some(generation) || !unsafe { self.matches(env, network) }? {
            return Ok(None);
        }
        let next = DefaultNetworkSnapshot::Available(
            // SAFETY: actual callback payload supplied by the caller.
            unsafe { env.network_availability_from_callback(caps) }?,
        );
        if self.snapshot == next {
            return Ok(None);
        }
        self.snapshot = next;
        Ok(Some(next))
    }

    /// Apply only a matching Android API29 policy event. Duplicate
    /// notifications and stale networks/registrations do not change state.
    ///
    /// # Safety
    /// The event belongs to the same ordered callback stream for this app;
    /// a matched generation's network argument is a live reference usable
    /// in this JNI frame. Do not substitute a synchronous policy query.
    pub unsafe fn blocked_status_changed(
        &mut self,
        env: &Env<'_>,
        generation: NonZeroU64,
        network: NonNull<c_void>,
        blocked: bool,
    ) -> Result<Option<DefaultNetworkAccess>, Error> {
        if self.generation != Some(generation) || !unsafe { self.matches(env, network) }? {
            return Ok(None);
        }
        let next = if blocked {
            DefaultNetworkAccess::Blocked
        } else {
            DefaultNetworkAccess::NotBlocked
        };
        if next == self.access {
            return Ok(None);
        }
        self.access = next;
        Ok(Some(next))
    }

    /// Ignore late losses for an old default (including an old generation).
    ///
    /// # Safety
    /// The matched generation's event must come from the same ordered stream
    /// and `network` must be a live JNI Network reference usable in the frame.
    pub unsafe fn lost(
        &mut self,
        env: &Env<'_>,
        generation: NonZeroU64,
        network: NonNull<c_void>,
    ) -> Result<Option<DefaultNetworkSnapshot>, Error> {
        // SAFETY: matched generation reference obeys this method's contract.
        if self.generation != Some(generation) || !unsafe { self.matches(env, network) }? {
            return Ok(None);
        }
        self.current = None;
        self.snapshot = DefaultNetworkSnapshot::NoDefault;
        self.access = DefaultNetworkAccess::NotReported;
        Ok(Some(self.snapshot))
    }

    unsafe fn matches(&self, env: &Env<'_>, incoming: NonNull<c_void>) -> Result<bool, Error> {
        let Some(current) = &self.current else {
            return Ok(false);
        };
        let current = current.local(env)?;
        let class = env.find_class(c"android/net/Network")?;
        // SAFETY: incoming is a live same-frame reference.
        if !unsafe { class.is_instance(incoming) }? {
            return Err(Error::UnexpectedJavaType("Network"));
        }
        // Object identity is not network equality. New parcels may yield new
        // Java instances for the same network; use its public equals method.
        let method = method_id(
            env,
            &class,
            c"equals",
            c"(Ljava/lang/Object;)Z",
            "Network.equals",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI boolean call slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue {
            object: incoming.as_ptr(),
        }];
        // SAFETY: both Network refs and exact method descriptor are live.
        let equal = unsafe {
            call(
                env.ptr.as_ptr(),
                current.as_raw(),
                method.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(equal != 0)
    }
}
