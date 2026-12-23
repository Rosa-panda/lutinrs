//! App-owned voice communication audio policy and resource lifecycle.
//! No carrier call access, capture, telephony monitoring, or network signaling.
use super::super::{Env, Error, JValue, LocalClass, LocalInstance, OwnedRef, Vm, VmGlobalInstance};
use super::{
    audio_output_inventory::{communication_output_profiles, AudioOutputProfiles},
    calls::method_id, intent::new_key, MainThread, PermissionState,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

static OWNER: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicUsize = AtomicUsize::new(0);
struct Lease {
    generation: usize,
}
impl Lease {
    fn acquire() -> Result<Self, Error> {
        OWNER
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::CommunicationAudioBusy)?;
        match GENERATION.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1)) {
            Ok(old) => Ok(Self {
                generation: old + 1,
            }),
            Err(_) => {
                OWNER.store(false, Ordering::Release);
                Err(Error::CommunicationAudioBusy)
            }
        }
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        OWNER.store(false, Ordering::Release);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDecision {
    Granted,
    Denied,
    Delayed,
    AwaitingGain,
    Unknown(i32),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusChange {
    Gain,
    Loss,
    LossTransient,
    LossCanDuck,
    Unknown(i32),
}
impl From<i32> for FocusChange {
    fn from(value: i32) -> Self {
        match value {
            1 => Self::Gain,
            -1 => Self::Loss,
            -2 => Self::LossTransient,
            -3 => Self::LossCanDuck,
            n => Self::Unknown(n),
        }
    }
}
/// Identifies an app-owned focus listener's lease, not a hardware device
/// or platform call. The adapter records it when the session is prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusCallbackToken(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSessionState {
    pub open: bool,
    pub focus_registered: bool,
    pub focus_granted: bool,
    pub mode_requested: bool,
    pub mode_request_accepted: bool,
    pub route_requested: bool,
    pub route_listener_registered: bool,
    pub needs_cleanup: bool,
}

impl AudioSessionState {
    /// Local gate for feeding this app's own communication output. It is
    /// not a hardware route assertion and does not start or stop audio.
    pub const fn may_feed_owned_output(self) -> bool {
        self.open && !self.needs_cleanup && self.focus_registered
            && self.focus_granted && self.mode_requested && self.mode_request_accepted
    }
}

/// App communication route categories, without hardware names/addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommunicationRouteKind {
    Earpiece,
    Speaker,
    WiredHeadset,
    WiredHeadphones,
    BluetoothSco,
    BluetoothLe,
    Usb,
    HearingAid,
    Other(i32),
}
impl From<i32> for CommunicationRouteKind {
    fn from(value: i32) -> Self {
        match value {
            1 => Self::Earpiece,
            2 | 24 => Self::Speaker,
            3 => Self::WiredHeadset,
            4 => Self::WiredHeadphones,
            7 => Self::BluetoothSco,
            26 | 27 => Self::BluetoothLe,
            11 | 12 | 22 => Self::Usb,
            23 => Self::HearingAid,
            n => Self::Other(n),
        }
    }
}
/// Opaque ephemeral choice from this session's current OS route list.
/// No device name, MAC address or stable hardware identifier is exposed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CommunicationRoute {
    generation: usize,
    id: i32,
    raw_kind: i32,
}
impl CommunicationRoute {
    pub fn kind(self) -> CommunicationRouteKind {
        self.raw_kind.into()
    }
}
impl core::fmt::Debug for CommunicationRoute {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CommunicationRoute")
            .field("kind", &self.kind())
            .finish_non_exhaustive()
    }
}
/// Whether Android's current communication route matches the exact
/// ephemeral device this app asked to use. An accepted request alone
/// does not mean the device was selected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommunicationRouteConfirmation {
    NoRequest,
    Unconfirmed,
    Confirmed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommunicationRouteStatus {
    pub current: Option<CommunicationRouteKind>,
    pub requested: Option<CommunicationRouteKind>,
    pub confirmation: CommunicationRouteConfirmation,
}

/// Identifies one app-owned registered route listener's session generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteCallbackToken(usize);

/// A notification and a subsequent Android readback. A queued event is
/// not evidence that the device is still current when the callback runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommunicationRouteObservation {
    pub reported: Option<CommunicationRouteKind>,
    pub current: CommunicationRouteStatus,
    /// True only when the optional notified and freshly read devices
    /// agree on their exact live ID and type, or both are absent.
    pub notification_matches_current: bool,
}

/// Sole Rust lease of the app's own communication audio policy. Prepared
/// without requesting focus or setting mode; explicit start changes them.
/// Callback loss must be forwarded by the app's generated listener. This
/// controls the app's VoIP audio only, not system telephone calls.
pub struct CommunicationAudioSession<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    manager: VmGlobalInstance<'owner, 'vm>,
    request: VmGlobalInstance<'owner, 'vm>,
    focus_listener: VmGlobalInstance<'owner, 'vm>,
    lease: Option<Lease>,
    focus_registered: bool,
    focus_granted: bool,
    mode_requested: bool,
    mode_request_accepted: bool,
    route_requested: bool,
    requested_route: Option<CommunicationRoute>,
    route_listener: Option<VmGlobalInstance<'owner, 'vm>>,
    needs_cleanup: bool,
    #[cfg(target_os = "android")]
    render_output: crate::audio::SessionRenderGate,
}

pub(super) unsafe fn object<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    id: NonNull<c_void>,
    args: &[JValue],
    op: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let p = if args.is_empty() {
        core::ptr::null()
    } else {
        args.as_ptr()
    };
    // SAFETY: private caller supplies exact method and live objects.
    env.owned_ref(
        unsafe { call(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr(), p) },
        delete,
        op,
    )
}
pub(super) unsafe fn make<'env, 'thread>(
    env: &'env Env<'thread>,
    class: &LocalClass<'_, 'thread>,
    sig: &CStr,
    args: &[JValue],
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let id = method_id(env, class, c"<init>", sig, "audio constructor")?;
    let table = env.ready_table()?;
    let (new, delete) = unsafe {
        (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let p = if args.is_empty() {
        core::ptr::null()
    } else {
        args.as_ptr()
    };
    env.owned_ref(
        unsafe { new(env.ptr.as_ptr(), class.0.ptr.as_ptr(), id.as_ptr(), p) },
        delete,
        "audio constructor",
    )
}
pub(super) unsafe fn mutate<'env, 'thread>(
    env: &'env Env<'thread>,
    value: OwnedRef<'env, 'thread>,
    class: &LocalClass<'_, 'thread>,
    name: &CStr,
    sig: &CStr,
    args: &[JValue],
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let id = method_id(env, class, name, sig, "audio builder setter")?;
    // SAFETY: private callers select exact builder declarations.
    unsafe { object(env, value.ptr, id, args, "audio builder setter") }
}
impl MainThread<'_, '_> {
    /// Prepare a single app-owned foreground communication session and
    /// exact AudioFocusRequest identity. The user must have initiated the
    /// app's own call. No telephony action, capture or focus request occurs yet.
    /// # Safety
    /// context is a live app Context obeying Android service contracts;
    /// listener is a live app-owned AudioManager.OnAudioFocusChangeListener
    /// that forwards its own callbacks and has no constructor invariants
    /// violated. Caller must stop media on loss and close at call end.
    pub unsafe fn prepare_communication_audio<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        context: NonNull<c_void>,
        listener: &LocalInstance<'_, '_>,
    ) -> Result<CommunicationAudioSession<'owner, 'vm>, Error> {
        let env = self.env();
        vm.check_env(env)?;
        if listener.0.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        if unsafe { env.self_permission(context, "android.permission.MODIFY_AUDIO_SETTINGS") }?
            != PermissionState::Granted
        {
            return Err(Error::CommunicationPermissionUnavailable);
        }
        let lease = Lease::acquire()?;
        let context_class = env.find_class(c"android/content/Context")?;
        let service = method_id(
            env,
            &context_class,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            "Context.getSystemService",
        )?;
        let name = new_key(env, "audio")?;
        let manager = unsafe {
            object(
                env,
                context,
                service,
                &[JValue {
                    object: name.ptr.as_ptr(),
                }],
                "AudioManager service",
            )
        }?;

        let attrs_class = env.find_class(c"android/media/AudioAttributes$Builder")?;
        let attrs = unsafe { make(env, &attrs_class, c"()V", &[]) }?;
        let attrs = unsafe {
            mutate(
                env,
                attrs,
                &attrs_class,
                c"setUsage",
                c"(I)Landroid/media/AudioAttributes$Builder;",
                &[JValue { int: 2 }],
            )
        }?; // VOICE_COMMUNICATION
        let attrs = unsafe {
            mutate(
                env,
                attrs,
                &attrs_class,
                c"setContentType",
                c"(I)Landroid/media/AudioAttributes$Builder;",
                &[JValue { int: 1 }],
            )
        }?; // SPEECH
        let build = method_id(
            env,
            &attrs_class,
            c"build",
            c"()Landroid/media/AudioAttributes;",
            "AudioAttributes.Builder.build",
        )?;
        let attrs = unsafe { object(env, attrs.ptr, build, &[], "AudioAttributes") }?;

        let request_class = env.find_class(c"android/media/AudioFocusRequest$Builder")?;
        let request = unsafe { make(env, &request_class, c"(I)V", &[JValue { int: 2 }]) }?; // AUDIOFOCUS_GAIN_TRANSIENT
        let request = unsafe {
            mutate(
                env,
                request,
                &request_class,
                c"setAudioAttributes",
                c"(Landroid/media/AudioAttributes;)Landroid/media/AudioFocusRequest$Builder;",
                &[JValue {
                    object: attrs.ptr.as_ptr(),
                }],
            )
        }?;
        let request = unsafe {
            mutate(
                env,
                request,
                &request_class,
                c"setWillPauseWhenDucked",
                c"(Z)Landroid/media/AudioFocusRequest$Builder;",
                &[JValue { boolean: 1 }],
            )
        }?;
        let handler = env.app_main_handler()?;
        // Explicit app main Looper handler: focus callbacks are not delivered
        // on an arbitrary native thread. Java retains listener and handler.
        let request = unsafe {
            mutate(env,request,&request_class,c"setOnAudioFocusChangeListener",c"(Landroid/media/AudioManager$OnAudioFocusChangeListener;Landroid/os/Handler;)Landroid/media/AudioFocusRequest$Builder;",&[JValue{object:listener.as_raw()},JValue{object:handler.as_raw()}])
        }?;
        let build = method_id(
            env,
            &request_class,
            c"build",
            c"()Landroid/media/AudioFocusRequest;",
            "AudioFocusRequest.Builder.build",
        )?;
        let request = unsafe { object(env, request.ptr, build, &[], "AudioFocusRequest") }?;

        // Global refs acquired before any OS focus/mode change. On
        // failure here there is no platform resource acquisition to roll back.
        let manager = vm.keep_instance(&LocalInstance(manager))?;
        let request = vm.keep_instance(&LocalInstance(request))?;
        let focus_listener = vm.keep_instance(listener)?;
        Ok(CommunicationAudioSession {
            vm,
            manager,
            request,
            focus_listener,
            lease: Some(lease),
            focus_registered: false,
            focus_granted: false,
            mode_requested: false,
            mode_request_accepted: false,
            route_requested: false,
            requested_route: None,
            route_listener: None,
            needs_cleanup: false,
            #[cfg(target_os = "android")]
            render_output: crate::audio::SessionRenderGate::default(),
        })
    }
}
impl CommunicationAudioSession<'_, '_> {
    pub fn state(&self) -> AudioSessionState {
        AudioSessionState {
            open: self.lease.is_some(),
            focus_registered: self.focus_registered,
            focus_granted: self.focus_granted,
            mode_requested: self.mode_requested,
            mode_request_accepted: self.mode_request_accepted,
            route_requested: self.route_requested,
            route_listener_registered: self.route_listener.is_some(),
            needs_cleanup: self.needs_cleanup,
        }
    }
    /// Move this app's own AAudio render control under the communication
    /// lease. The callback starts suspended. No stream or call is started.
    /// If rejected, the consumed control is retired by its destructor.
    #[cfg(target_os = "android")]
    pub fn attach_owned_output(
        &mut self,
        main: &MainThread<'_, '_>,
        control: crate::audio::AudioRenderControl,
    ) -> Result<(), Error> {
        self.check(main.env())?;
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        if !self.render_output.attach(control) {
            return Err(Error::CommunicationOutputUnavailable);
        }
        Ok(())
    }

    /// Explicitly permit fresh PCM after this same app has obtained focus
    /// and communication mode. Focus gain never implicitly opens output.
    #[cfg(target_os = "android")]
    pub fn arm_owned_output(
        &mut self,
        main: &MainThread<'_, '_>,
    ) -> Result<crate::audio::AppOutputPermit, Error> {
        self.check(main.env())?;
        let eligible = self.state().may_feed_owned_output();
        Ok(self.render_output.arm(eligible))
    }

    /// Feed PCM only when this lease is eligible and its callback has
    /// acknowledged the exact new era, discarding stale queued samples.
    #[cfg(target_os = "android")]
    pub fn owned_output_ready(&self) -> bool {
        self.state().may_feed_owned_output() && self.render_output.ready()
    }

    /// Stop feeding the attached callback without closing the stream.
    #[cfg(target_os = "android")]
    pub fn disarm_owned_output(&mut self, main: &MainThread<'_, '_>) -> Result<(), Error> {
        self.check(main.env())?;
        self.render_output.suspend();
        Ok(())
    }

    /// Retire and remove this lease's current render control so the app
    /// can close a failed AAudio stream and attach a fresh one explicitly.
    /// This never closes an AAudio stream or starts another one.
    #[cfg(target_os = "android")]
    pub fn detach_owned_output(&mut self, main: &MainThread<'_, '_>) -> Result<(), Error> {
        self.check(main.env())?;
        self.render_output.retire();
        Ok(())
    }

    fn check(&self, env: &Env<'_>) -> Result<(), Error> {
        if self.lease.is_none() {
            return Err(Error::CommunicationAudioClosed);
        }
        self.vm.check_env(env)
    }
    fn focus_call(&self, env: &Env<'_>, name: &CStr) -> Result<i32, Error> {
        let manager = self.manager.local(env)?;
        let request = self.request.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let id = method_id(
            env,
            &class,
            name,
            c"(Landroid/media/AudioFocusRequest;)I",
            "AudioManager focus request",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let args = [JValue {
            object: request.as_raw(),
        }];
        // SAFETY: fixed matching request/abandon method and exact retained identity.
        let code = unsafe {
            call(
                env.ptr.as_ptr(),
                manager.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(code)
        }
    }
    fn set_mode(&self, env: &Env<'_>, mode: i32) -> Result<(), Error> {
        let manager = self.manager.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let id = method_id(env, &class, c"setMode", c"(I)V", "AudioManager.setMode")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue { int: mode }];
        // SAFETY: only internal MODE_IN_COMMUNICATION and MODE_NORMAL calls.
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
    /// Request focus first. Only granted focus allows communication mode.
    /// A denied request cannot modify mode. State remains owned for explicit
    /// cleanup even when a JNI call fails midway. No automatic retry or call.
    pub fn start(&mut self, main: &MainThread<'_, '_>) -> Result<FocusDecision, Error> {
        let env = main.env();
        self.check(env)?;
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        if self.focus_registered {
            if self.focus_granted {
                self.enter_mode(env)?;
                return Ok(FocusDecision::Granted);
            }
            return Ok(FocusDecision::AwaitingGain);
        }
        // If Java raises during request, conservative ownership means
        // caller must close/retry after handling that exception.
        self.focus_registered = true;
        self.needs_cleanup = true;
        let code = self.focus_call(env, c"requestAudioFocus")?;
        self.needs_cleanup = false;
        let decision = match code {
            0 => {
                self.focus_registered = false;
                FocusDecision::Denied
            }
            1 => {
                self.focus_granted = true;
                FocusDecision::Granted
            }
            2 => FocusDecision::Delayed,
            n => FocusDecision::Unknown(n),
        };
        if self.focus_granted {
            self.enter_mode(env)?;
        }
        Ok(decision)
    }
    fn enter_mode(&mut self, env: &Env<'_>) -> Result<(), Error> {
        if !self.mode_requested {
            // The app owns precisely this mode request; on an exception
            // retain cleanup responsibility instead of pretending no effect.
            self.mode_requested = true;
            self.needs_cleanup = true;
            self.set_mode(env, 3)?;
            self.mode_request_accepted = true;
            self.needs_cleanup = false;
        }
        Ok(())
    }
    /// Capture the listener lease token to accompany app-dispatched callbacks.
    pub fn focus_callback_token(&self) -> Option<FocusCallbackToken> {
        self.lease.as_ref().map(|lease| FocusCallbackToken(lease.generation))
    }

    /// Apply an Android focus event only for the active request, exact
    /// retained listener object and correct app lease generation.
    ///
    /// # Safety
    /// receiver is a live listener reference in this JNI frame. Forward
    /// the actual framework code with the token the app captured for this
    /// callback's lease, not a token looked up after a later session starts.
    pub unsafe fn observe_focus_notification(
        &mut self,
        main: &MainThread<'_, '_>,
        token: FocusCallbackToken,
        receiver: NonNull<c_void>,
        code: i32,
    ) -> Result<(), Error> {
        let env = main.env();
        self.check(env)?;
        if self.focus_callback_token() != Some(token) || !self.focus_registered {
            return Err(Error::CommunicationFocusCallbackUnavailable);
        }
        let listener = self.focus_listener.local(env)?;
        let expected = NonNull::new(listener.as_raw()).ok_or(Error::NullResult("focus listener"))?;
        if !unsafe { env.is_same_object(expected, receiver) }? {
            return Err(Error::CommunicationFocusCallbackUnavailable);
        }
        self.on_focus_change(main, code.into())
    }

    /// Forward the app listener's focus callback for this exact session.
    /// Loss marks media ineligible, allowing the app to pause/stop its own
    /// AAudio data plane. Gain does not automatically initiate any call.
    /// JNI adapters should use observe_focus_notification to verify ownership.
    pub fn on_focus_change(
        &mut self,
        main: &MainThread<'_, '_>,
        change: FocusChange,
    ) -> Result<(), Error> {
        let env = main.env();
        self.check(env)?;
        if !self.focus_registered {
            return Ok(());
        }
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        #[cfg(target_os = "android")]
        self.render_output.on_focus_notice(change);
        match change {
            FocusChange::Gain => {
                self.focus_granted = true;
                self.enter_mode(env)?;
            }
            FocusChange::Loss => {
                // Permanent loss is terminal for this focus request. Keep
                // exact owned JNI resources for explicit retryable cleanup.
                self.focus_granted = false;
                self.needs_cleanup = true;
            }
            FocusChange::LossTransient
            | FocusChange::LossCanDuck
            | FocusChange::Unknown(_) => {
                self.focus_granted = false;
            }
        }
        Ok(())
    }
    // Read only the bounded current available communication list. A
    // route choice must match the same session and a fresh list; no device
    // address, name, Bluetooth scan, or external input is accessed.
    fn route_objects<'env, 'thread>(
        &self,
        env: &'env Env<'thread>,
    ) -> Result<Vec<(CommunicationRoute, OwnedRef<'env, 'thread>)>, Error> {
        let generation = self
            .lease
            .as_ref()
            .ok_or(Error::CommunicationAudioClosed)?
            .generation;
        let manager = self.manager.local(env)?;
        let manager_class = env.find_class(c"android/media/AudioManager")?;
        let get = method_id(
            env,
            &manager_class,
            c"getAvailableCommunicationDevices",
            c"()Ljava/util/List;",
            "AudioManager.getAvailableCommunicationDevices",
        )?;
        // SAFETY: exact app communication route getter.
        let list = unsafe { object(env, manager.0.ptr, get, &[], "communication routes") }?;
        let list_class = env.find_class(c"java/util/List")?;
        let size = method_id(env, &list_class, c"size", c"()I", "route list size")?;
        let get = method_id(
            env,
            &list_class,
            c"get",
            c"(I)Ljava/lang/Object;",
            "route list item",
        )?;
        let device_class = env.find_class(c"android/media/AudioDeviceInfo")?;
        let id_method = method_id(
            env,
            &device_class,
            c"getId",
            c"()I",
            "communication route id",
        )?;
        let kind_method = method_id(
            env,
            &device_class,
            c"getType",
            c"()I",
            "communication route kind",
        )?;
        let table = env.ready_table()?;
        let int = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: live list, exact zero-arg int size.
        let count = unsafe {
            int(
                env.ptr.as_ptr(),
                list.ptr.as_ptr(),
                size.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        if !(0..=128).contains(&count) {
            return Err(Error::ArrayTooLarge);
        }
        let mut out = Vec::new();
        out.try_reserve_exact(count as usize)
            .map_err(|_| Error::ArrayAllocationFailed)?;
        for index in 0..count {
            // SAFETY: framework returned List<AudioDeviceInfo>; exact List.get index.
            let device = unsafe {
                object(
                    env,
                    list.ptr,
                    get,
                    &[JValue { int: index }],
                    "communication route",
                )
            }?;
            let id = unsafe {
                int(
                    env.ptr.as_ptr(),
                    device.ptr.as_ptr(),
                    id_method.as_ptr(),
                    core::ptr::null(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            let raw_kind = unsafe {
                int(
                    env.ptr.as_ptr(),
                    device.ptr.as_ptr(),
                    kind_method.as_ptr(),
                    core::ptr::null(),
                )
            };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            out.push((
                CommunicationRoute {
                    generation,
                    id,
                    raw_kind,
                },
                device,
            ));
        }
        Ok(out)
    }
    /// List ephemeral choices for this app's own voice communication session.
    /// None below API31. The app presents an ordinary user-controlled choice.
    pub fn available_routes(
        &self,
        main: &MainThread<'_, '_>,
    ) -> Result<Option<Vec<CommunicationRoute>>, Error> {
        let env = main.env();
        self.check(env)?;
        if env.android_api_level()? < 31 {
            return Ok(None);
        }
        Ok(Some(
            self.route_objects(env)?
                .into_iter()
                .map(|(route, _)| route)
                .collect(),
        ))
    }
    /// Read the profiles of one route from this same app audio session's
    /// current communication list. It matches the generation, ephemeral
    /// Android ID and category, not merely another device of the same kind.
    /// None means unavailable or below API 31. This neither selects the
    /// route nor requests focus, changes audio mode, or starts a call.
    pub fn route_output_profiles(
        &self,
        main: &MainThread<'_, '_>,
        route: CommunicationRoute,
    ) -> Result<Option<AudioOutputProfiles>, Error> {
        let env = main.env();
        self.check(env)?;
        if self.lease.as_ref().map(|lease| lease.generation) != Some(route.generation) {
            return Err(Error::CommunicationRouteUnavailable);
        }
        if env.android_api_level()? < 31 {
            return Ok(None);
        }
        let Some((_, device)) = self.route_objects(env)?.into_iter().find(|(choice, _)| *choice == route) else {
            return Ok(None);
        };
        // SAFETY: exact fresh route object retained in this JNI frame.
        unsafe { communication_output_profiles(env, device.ptr, route.raw_kind) }
    }

    /// Select only a fresh route token obtained by this same live session,
    /// after granted focus and successfully requested communication mode.
    /// Android decides routing; no direct hardware access or system bypass.
    pub fn select_route(
        &mut self,
        main: &MainThread<'_, '_>,
        route: CommunicationRoute,
    ) -> Result<bool, Error> {
        let env = main.env();
        self.check(env)?;
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        if !self.focus_granted || !self.mode_request_accepted {
            return Err(Error::CommunicationRouteUnavailable);
        }
        if env.android_api_level()? < 31 {
            return Ok(false);
        }
        if self.lease.as_ref().map(|l| l.generation) != Some(route.generation) {
            return Err(Error::CommunicationRouteUnavailable);
        }
        let Some((_, device)) = self
            .route_objects(env)?
            .into_iter()
            .find(|(candidate, _)| *candidate == route)
        else {
            return Ok(false);
        };
        let manager = self.manager.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let id = method_id(
            env,
            &class,
            c"setCommunicationDevice",
            c"(Landroid/media/AudioDeviceInfo;)Z",
            "AudioManager.setCommunicationDevice",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue {
            object: device.ptr.as_ptr(),
        }];
        let previous = self.route_requested;
        self.route_requested = true;
        self.needs_cleanup = true;
        // SAFETY: exact current framework route object from this session.
        let selected = unsafe {
            call(
                env.ptr.as_ptr(),
                manager.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        } != 0;
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        self.needs_cleanup = false;
        self.route_requested = previous || selected;
        if selected {
            self.requested_route = Some(route);
        }
        Ok(selected)
    }
    /// Observe Android's selected communication route after this app's
    /// session has gained focus and requested communication mode. None
    /// means the public API is not available below 31. No device names,
    /// addresses, IDs or unrelated device enumeration are returned.
    ///
    /// Confirmation is an instantaneous route match, not a guarantee that
    /// a PCM stream is audible or that Android cannot change the route.
    pub fn current_route_status(
        &self,
        main: &MainThread<'_, '_>,
    ) -> Result<Option<CommunicationRouteStatus>, Error> {
        let env = main.env();
        self.check(env)?;
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        if !self.focus_granted || !self.mode_request_accepted {
            return Err(Error::CommunicationRouteUnavailable);
        }
        if env.android_api_level()? < 31 {
            return Ok(None);
        }
        Ok(Some(self.route_status(self.read_current_route(env)?)))
    }

    fn read_current_route(&self, env: &Env<'_>) -> Result<Option<(i32, i32)>, Error> {
        let manager = self.manager.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let get = method_id(
            env,
            &class,
            c"getCommunicationDevice",
            c"()Landroid/media/AudioDeviceInfo;",
            "AudioManager.getCommunicationDevice",
        )?;
        let manager = NonNull::new(manager.as_raw()).ok_or(Error::NullResult("AudioManager"))?;
        match unsafe { object(env, manager, get, &[], "current communication device") } {
            Ok(device) => unsafe { Self::route_identity(env, device.ptr) }.map(Some),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    unsafe fn route_identity(env: &Env<'_>, device: NonNull<c_void>) -> Result<(i32, i32), Error> {
        let class = env.find_class(c"android/media/AudioDeviceInfo")?;
        if !unsafe { class.is_instance(device) }? {
            return Err(Error::UnexpectedJavaType("AudioDeviceInfo"));
        }
        let get_id = method_id(env, &class, c"getId", c"()I", "communication device identity")?;
        let get_type = method_id(env, &class, c"getType", c"()I", "communication category")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let read = |method: NonNull<c_void>| {
            let value = unsafe {
                call(env.ptr.as_ptr(), device.as_ptr(), method.as_ptr(), core::ptr::null())
            };
            if env.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
        };
        Ok((read(get_id)?, read(get_type)?))
    }

    fn route_status(&self, current: Option<(i32, i32)>) -> CommunicationRouteStatus {
        let confirmation = match self.requested_route {
            None => CommunicationRouteConfirmation::NoRequest,
            Some(requested) if current == Some((requested.id, requested.raw_kind)) => {
                CommunicationRouteConfirmation::Confirmed
            }
            Some(_) => CommunicationRouteConfirmation::Unconfirmed,
        };
        CommunicationRouteStatus {
            current: current.map(|(_, raw)| raw.into()),
            requested: self.requested_route.map(CommunicationRoute::kind),
            confirmation,
        }
    }

    /// Capture only after registration succeeds. The app binds this token
    /// to deliveries from that registration, not to a later active session.
    pub fn route_callback_token(&self) -> Option<RouteCallbackToken> {
        if self.route_listener.is_none() || self.needs_cleanup {
            return None;
        }
        self.lease.as_ref().map(|lease| RouteCallbackToken(lease.generation))
    }

    /// Compare an own-session route notification against a fresh native
    /// framework read; a stale, same-category event cannot attest a route.
    /// Never requests a route or exposes its underlying ephemeral identifier.
    ///
    /// # Safety
    /// receiver is the actual registered listener from this callback frame.
    /// token was captured for that exact app registration at creation.
    /// device, if present, is the live framework argument for that listener.
    /// Only forward events from this app's own listener, on its main executor.
    pub unsafe fn observe_route_notification(
        &self,
        main: &MainThread<'_, '_>,
        token: RouteCallbackToken,
        receiver: NonNull<c_void>,
        device: Option<NonNull<c_void>>,
    ) -> Result<CommunicationRouteObservation, Error> {
        let env = main.env();
        self.check(env)?;
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        if !self.focus_granted || !self.mode_request_accepted || self.route_callback_token() != Some(token) {
            return Err(Error::CommunicationRouteUnavailable);
        }
        let listener = self.route_listener.as_ref().ok_or(Error::CommunicationRouteUnavailable)?;
        let listener = listener.local(env)?;
        let expected = NonNull::new(listener.as_raw()).ok_or(Error::NullResult("route listener"))?;
        if !unsafe { env.is_same_object(expected, receiver) }? {
            return Err(Error::CommunicationRouteUnavailable);
        }
        let reported = device.map(|device| unsafe { Self::route_identity(env, device) }).transpose()?;
        let actual = self.read_current_route(env)?;
        Ok(CommunicationRouteObservation {
            reported: reported.map(|(_, kind)| kind.into()),
            current: self.route_status(actual),
            notification_matches_current: reported == actual,
        })
    }

    fn release_route(&mut self, env: &Env<'_>) -> Result<(), Error> {
        if !self.route_requested {
            return Ok(());
        }
        let manager = self.manager.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let id = method_id(
            env,
            &class,
            c"clearCommunicationDevice",
            c"()V",
            "AudioManager.clearCommunicationDevice",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: clear only a route previously requested by this sole session.
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.as_raw(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        self.route_requested = false;
        self.requested_route = None;
        Ok(())
    }
    /// Release only this session's explicit route choice; Android chooses default.
    pub fn clear_route(&mut self, main: &MainThread<'_, '_>) -> Result<(), Error> {
        let env = main.env();
        self.check(env)?;
        let previous = self.needs_cleanup;
        self.needs_cleanup = true;
        self.release_route(env)?;
        self.needs_cleanup = previous;
        Ok(())
    }
    /// Register exactly one app-owned route change listener on Android's
    /// normal main executor. It is explicitly removed on session close.
    /// Returns false below API31. No device addresses or identifiers are
    /// emitted by the bridge; app may decode the notified route category.
    /// # Safety
    /// context is a live app-owned Context, listener is a live matching
    /// AudioManager.OnCommunicationDeviceChangedListener implementation,
    /// and caller forwards only this session's own callbacks.
    pub unsafe fn register_route_listener(
        &mut self,
        main: &MainThread<'_, '_>,
        context: NonNull<c_void>,
        listener: &LocalInstance<'_, '_>,
    ) -> Result<bool, Error> {
        let env = main.env();
        self.check(env)?;
        if self.needs_cleanup {
            return Err(Error::CommunicationCleanupRequired);
        }
        if listener.0.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        if env.android_api_level()? < 31 {
            return Ok(false);
        }
        if self.route_listener.is_some() {
            return Err(Error::CommunicationAudioBusy);
        }
        let context_class = env.find_class(c"android/content/Context")?;
        let get = method_id(
            env,
            &context_class,
            c"getMainExecutor",
            c"()Ljava/util/concurrent/Executor;",
            "Context.getMainExecutor",
        )?;
        let executor = unsafe { object(env, context, get, &[], "main executor") }?;
        let manager = self.manager.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let id=method_id(env,&class,c"addOnCommunicationDeviceChangedListener",c"(Ljava/util/concurrent/Executor;Landroid/media/AudioManager$OnCommunicationDeviceChangedListener;)V","AudioManager add route listener")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [
            JValue {
                object: executor.ptr.as_ptr(),
            },
            JValue {
                object: listener.as_raw(),
            },
        ];
        // Retain exact listener before registration; even on an exception
        // caller owns cleanup responsibility instead of losing its identity.
        self.route_listener = Some(self.vm.keep_instance(listener)?);
        self.needs_cleanup = true;
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        self.needs_cleanup = false;
        Ok(true)
    }
    /// Decode the optional route passed to this app's listener, exposing
    /// only its type. No name/address/device history or tracking.
    /// # Safety
    /// device, if present, is a live AudioDeviceInfo passed by the
    /// application's own registered route listener in this frame.
    pub unsafe fn route_change_kind(
        &self,
        main: &MainThread<'_, '_>,
        device: Option<NonNull<c_void>>,
    ) -> Result<Option<CommunicationRouteKind>, Error> {
        let env = main.env();
        self.check(env)?;
        let Some(device) = device else {
            return Ok(None);
        };
        let class = env.find_class(c"android/media/AudioDeviceInfo")?;
        if !unsafe { class.is_instance(device) }? {
            return Err(Error::UnexpectedJavaType("AudioDeviceInfo"));
        }
        let id = method_id(env, &class, c"getType", c"()I", "route change category")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                device.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(Some(result.into()))
        }
    }
    fn remove_route_listener(&mut self, env: &Env<'_>) -> Result<(), Error> {
        let Some(listener) = &self.route_listener else {
            return Ok(());
        };
        let local = listener.local(env)?;
        let manager = self.manager.local(env)?;
        let class = env.find_class(c"android/media/AudioManager")?;
        let id = method_id(
            env,
            &class,
            c"removeOnCommunicationDeviceChangedListener",
            c"(Landroid/media/AudioManager$OnCommunicationDeviceChangedListener;)V",
            "AudioManager remove route listener",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            object: local.as_raw(),
        }];
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        self.route_listener.take();
        Ok(())
    }
    /// Explicit close is retryable: if Android raises or refuses cleanup,
    /// the resource state and single-process lease remain owned.
    /// Stop the app's PCM stream first. This does not end a carrier call.
    pub fn close(&mut self, main: &MainThread<'_, '_>) -> Result<(), Error> {
        self.release(main.env())
    }
    fn release(&mut self, env: &Env<'_>) -> Result<(), Error> {
        if self.lease.is_none() {
            return Ok(());
        }
        self.vm.check_env(env)?;
        #[cfg(target_os = "android")]
        self.render_output.retire();
        self.needs_cleanup = true;
        // Revocation is immediate, even if Android later refuses a cleanup
        // step and we must keep ownership for an explicit retry.
        self.focus_granted = false;
        self.remove_route_listener(env)?;
        self.release_route(env)?;
        if self.mode_requested {
            self.set_mode(env, 0)?; // release this app's MODE_IN_COMMUNICATION request
            self.mode_requested = false;
            self.mode_request_accepted = false;
        }
        if self.focus_registered {
            let code = self.focus_call(env, c"abandonAudioFocusRequest")?;
            if code != 1 {
                return Err(Error::CommunicationCleanupFailed(code));
            }
            self.focus_registered = false;
        }
        self.focus_granted = false;
        self.needs_cleanup = false;
        self.lease.take();
        Ok(())
    }
}
impl Drop for CommunicationAudioSession<'_, '_> {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        self.render_output.retire();
        if self.lease.is_none() {
            return;
        }
        let vm = self.vm;
        let result = vm.with_attached_env(|env| self.release(env));
        if !matches!(result, Ok(Ok(()))) {
            // Fail closed if explicit cleanup wasn't possible: do not let
            // another Rust session overwrite an unresolved mode/focus lease.
            if let Some(lease) = self.lease.take() {
                core::mem::forget(lease);
            }
        }
    }
}
