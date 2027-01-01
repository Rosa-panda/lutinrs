//! Retain only the latest generation of choices for one app-owned VoIP call.
//! No device enumeration, endpoint metadata disclosure or route change.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{
    VoipAccountError, VoipEndpointKind,
    calls::method_id,
    voip_account::{object, read_int},
    voip_control::retain_object,
};
use crate::telecom_state::{AppCallSession, CallPhase};
use core::{
    ffi::c_void,
    marker::PhantomData,
    num::NonZeroU64,
    ptr::{NonNull, addr_of},
    sync::atomic::{AtomicU64, Ordering},
};
use std::rc::Rc;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn new_generation() -> Result<NonZeroU64, VoipRouteError> {
    let value = NEXT_GENERATION
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| VoipRouteError::Exhausted)?;
    NonZeroU64::new(value).ok_or(VoipRouteError::Exhausted)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoipRouteError {
    WrongSession,
    InactiveSession,
    StaleChoice,
    Exhausted,
    AllocationFailed,
    InvalidList,
    InvalidEndpointIdentity,
    AmbiguousEndpointIdentity,
    Platform(VoipAccountError),
    Jni(Error),
}
impl From<VoipAccountError> for VoipRouteError {
    fn from(error: VoipAccountError) -> Self {
        Self::Platform(error)
    }
}
impl From<Error> for VoipRouteError {
    fn from(error: Error) -> Self {
        Self::Jni(error)
    }
}
impl core::fmt::Display for VoipRouteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongSession => f.write_str("This route list belongs to another call; read the routes from the current call"),
            Self::InactiveSession => f.write_str("The call is waiting on Telecom or has ended; change routes only on an active call"),
            Self::StaleChoice => f.write_str("The route list changed since this choice was read; read the routes again and choose again"),
            Self::Exhausted => f.write_str("The process used up its route list IDs; restart the process"),
            Self::AllocationFailed => f.write_str("Allocating the route list failed; free memory and retry"),
            Self::InvalidList => f.write_str("Telecom returned a route list with an empty entry; read the routes again"),
            Self::InvalidEndpointIdentity => f.write_str("Telecom reported an object that is not a CallEndpoint; read the routes again"),
            Self::AmbiguousEndpointIdentity => f.write_str("Telecom reported two routes with the same identity; read the routes again"),
            Self::Platform(error) => core::fmt::Display::fmt(error, f),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for VoipRouteError {}

/// Opaque choice from one observed availability event. Kind is descriptive,
/// never identity. This token contains no hardware address, name or OS ID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VoipRouteChoice {
    generation: NonZeroU64,
    index: usize,
    kind: VoipEndpointKind,
}
impl VoipRouteChoice {
    pub fn kind(self) -> VoipEndpointKind {
        self.kind
    }
}
impl core::fmt::Debug for VoipRouteChoice {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VoipRouteChoice")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Small, owner-thread catalog of the most recent app-owned callback list.
/// The caller feeds serialized callbacks and clears this catalog on teardown.
/// No app permission is requested and no hardware or route is touched.
pub struct VoipRouteCatalog<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    session: u64,
    generation: Option<NonZeroU64>,
    entries: Vec<(VoipEndpointKind, VmGlobalInstance<'owner, 'vm>)>,
    _thread: PhantomData<Rc<()>>,
}

/// Borrow the exact platform object while its catalog and session cannot be
/// refreshed or torn down. This guard does not issue any Telecom request.
pub struct RetainedVoipEndpoint<'catalog, 'thread> {
    object: LocalInstance<'catalog, 'thread>,
    kind: VoipEndpointKind,
}

impl RetainedVoipEndpoint<'_, '_> {
    pub fn kind(&self) -> VoipEndpointKind {
        self.kind
    }

    /// Borrow the exact local JNI reference for the scope of this guard.
    /// Do not retain the pointer or reuse it for a later selection.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.object.0.ptr
    }
}
impl<'owner, 'vm> VoipRouteCatalog<'owner, 'vm> {
    pub fn new(vm: &'owner Vm<'vm>, session: &AppCallSession) -> Self {
        Self {
            vm,
            session: session.identity(),
            generation: None,
            entries: Vec::new(),
            _thread: PhantomData,
        }
    }

    fn check(&self, session: &AppCallSession) -> Result<(), VoipRouteError> {
        if session.identity() != self.session {
            return Err(VoipRouteError::WrongSession);
        }
        if matches!(
            session.phase(),
            CallPhase::AwaitingPlatform | CallPhase::Disconnected | CallPhase::Uncertain
        ) {
            return Err(VoipRouteError::InactiveSession);
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.generation = None;
        self.entries.clear();
    }

    /// Replace the complete list. Once the next callback is observed, old
    /// choices are invalid even if building the new catalog fails.
    ///
    /// # Safety
    /// list is the latest live available-endpoints callback parameter for
    /// this exact app-owned call, in env's frame/VM (or a matching
    /// disposable fixture). Calls are serialized in callback order.
    /// The list cannot be modified or reenter the catalog during read.
    pub unsafe fn refresh(
        &mut self,
        env: &Env<'_>,
        session: &AppCallSession,
        list: NonNull<c_void>,
    ) -> Result<(), VoipRouteError> {
        self.check(session)?;
        self.clear();
        self.vm.check_env(env)?;
        let options = unsafe { env.voip_endpoint_list(list)? };
        let result = (|| {
            self.entries
                .try_reserve_exact(options.len())
                .map_err(|_| VoipRouteError::AllocationFailed)?;
            for index in 0..options.len() {
                let endpoint = options.get(index)?.ok_or(VoipRouteError::InvalidList)?;
                let retained = unsafe { retain_object(env, self.vm, endpoint.as_raw())? };
                self.entries.push((endpoint.kind(), retained));
            }
            new_generation()
        })();
        match result {
            Ok(generation) => {
                self.generation = Some(generation);
                Ok(())
            }
            Err(error) => {
                // Drop any partial global refs, retain the Vec capacity and
                // do not make either generation observable.
                self.entries.clear();
                Err(error)
            }
        }
    }

    /// List fresh application UI choices. If no valid list is retained,
    /// this produces no entries, never fallback hardware guesses.
    pub fn choices(
        &self,
        session: &AppCallSession,
    ) -> Result<impl Iterator<Item = VoipRouteChoice> + '_, VoipRouteError> {
        self.check(session)?;
        Ok(self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, (kind, _))| {
                Some(VoipRouteChoice {
                    generation: self.generation?,
                    index,
                    kind: *kind,
                })
            }))
    }

    /// Correlate one `onCallEndpointChanged` value to an exact member of
    /// the current availability catalog. Android may deliver a different
    /// Java wrapper for the same endpoint after a Binder parcel. The private
    /// ParcelUuid is compared in Java and never exposed, copied or persisted.
    /// Missing or unmatched IDs never fall back to matching by category.
    /// This observes the reported route; it does not resolve a pending
    /// route request or prove where media samples actually flowed.
    ///
    /// # Safety
    /// reported is a live JNI reference from this exact app-owned call's
    /// current CallEventCallback, delivered in order by the serial adapter.
    /// Do not pass an event from another call, an earlier catalog epoch,
    /// a synthesized value outside tests, or a reference from another frame.
    pub unsafe fn resolve_reported_endpoint(
        &self,
        env: &Env<'_>,
        session: &AppCallSession,
        reported: NonNull<c_void>,
    ) -> Result<Option<VoipRouteChoice>, VoipRouteError> {
        self.check(session)?;
        self.vm.check_env(env)?;
        let Some(generation) = self.generation else {
            return Ok(None);
        };
        if self.entries.is_empty() {
            return Ok(None);
        }
        let endpoint_class = env.find_class(c"android/telecom/CallEndpoint")?;
        if !unsafe { endpoint_class.is_instance(reported)? } {
            return Err(VoipRouteError::InvalidEndpointIdentity);
        }
        let uuid_class = env.find_class(c"android/os/ParcelUuid")?;
        let identifier = method_id(
            env,
            &endpoint_class,
            c"getIdentifier",
            c"()Landroid/os/ParcelUuid;",
            "CallEndpoint identifier",
        )?;
        let equals = method_id(
            env,
            &uuid_class,
            c"equals",
            c"(Ljava/lang/Object;)Z",
            "ParcelUuid equality",
        )?;
        let table = env.ready_table()?;
        let compare = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let actual_kind = VoipEndpointKind::from(unsafe {
            read_int(env, reported, &endpoint_class, c"getEndpointType")?
        });
        let reported_uuid = unsafe {
            object(
                env,
                reported,
                identifier,
                &[],
                "reported call endpoint identifier",
            )?
        };
        if !unsafe { uuid_class.is_instance(reported_uuid.ptr)? } {
            return Err(VoipRouteError::InvalidEndpointIdentity);
        }
        let mut observed = None;
        for (index, (kind, endpoint)) in self.entries.iter().enumerate() {
            let endpoint = endpoint.local(env)?;
            let candidate = unsafe {
                object(
                    env,
                    endpoint.0.ptr,
                    identifier,
                    &[],
                    "selectable call endpoint identifier",
                )?
            };
            if !unsafe { uuid_class.is_instance(candidate.ptr)? } {
                return Err(VoipRouteError::InvalidEndpointIdentity);
            }
            let args = [JValue {
                object: candidate.ptr.as_ptr(),
            }];
            let equal = unsafe {
                compare(
                    env.ptr.as_ptr(),
                    reported_uuid.ptr.as_ptr(),
                    equals.as_ptr(),
                    args.as_ptr(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            match equal {
                0 => continue,
                1 => {}
                _ => return Err(VoipRouteError::InvalidEndpointIdentity),
            }
            if actual_kind != *kind {
                return Err(VoipRouteError::InvalidEndpointIdentity);
            }
            if observed.is_some() {
                return Err(VoipRouteError::AmbiguousEndpointIdentity);
            }
            observed = Some(VoipRouteChoice {
                generation,
                index,
                kind: *kind,
            });
        }
        Ok(observed)
    }

    /// Acquire a nonescaping JNI view of one exact, still-current member.
    pub fn endpoint<'catalog, 'thread>(
        &'catalog self,
        env: &'catalog Env<'thread>,
        session: &'catalog AppCallSession,
        choice: VoipRouteChoice,
    ) -> Result<RetainedVoipEndpoint<'catalog, 'thread>, VoipRouteError> {
        let (object, kind) = self.current_object(env, session, choice)?;
        Ok(RetainedVoipEndpoint { object, kind })
    }

    /// Used only for synchronous submission after freshness/liveness checks.
    /// The caller must not retain the returned reference past the request.
    pub(super) fn current_object<'env, 'thread>(
        &self,
        env: &'env Env<'thread>,
        session: &AppCallSession,
        choice: VoipRouteChoice,
    ) -> Result<(LocalInstance<'env, 'thread>, VoipEndpointKind), VoipRouteError> {
        self.check(session)?;
        if self.generation != Some(choice.generation) {
            return Err(VoipRouteError::StaleChoice);
        }
        let (kind, retained) = self
            .entries
            .get(choice.index)
            .ok_or(VoipRouteError::StaleChoice)?;
        if *kind != choice.kind {
            return Err(VoipRouteError::StaleChoice);
        }
        Ok((retained.local(env)?, *kind))
    }
}
