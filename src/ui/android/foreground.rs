//! Foreground services are process-scoped, never owned by an Activity. VPN
//! and ordinary work have distinct components and notification IDs but share
//! the same generation, cancellation, notification and lifetime rules.
use super::*;
use crate::ui::UiError;
use crate::{
    task::Waker,
    ui::{
        foreground::{self, Control},
        ForegroundNotification, ForegroundService, ServiceState, ServiceType, StopReason,
    },
};
#[cfg(feature = "vpn")]
use crate::ui::{
    vpn::{Network, Tunnel, TunnelNetwork, VpnNotification, VpnOptions, Worker},
    AppOwner, NOTIFICATIONS,
};
#[cfg(feature = "vpn")]
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    os::fd::{AsRawFd, BorrowedFd},
    sync::mpsc,
    time::Instant,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, MutexGuard,
};
type Stop = Box<dyn FnOnce() + Send>;
#[path = "apps.rs"]
mod apps;
#[cfg(feature = "vpn")]
#[path = "vpn_builder.rs"]
mod builder;
#[path = "foreground_notification.rs"]
mod notification;
#[cfg(feature = "vpn")]
const VPN: &CStr = c"android/net/VpnService";
const CONTEXT: &CStr = c"android/content/Context";
const INTENT: &CStr = c"android/content/Intent";
const SERVICE: &CStr = c"android/app/Service";
#[cfg(feature = "vpn")]
const CM: &CStr = c"android/net/ConnectivityManager";

struct Lane {
    class: &'static str,
    channel: &'static str,
    /// Its worker thread's name.
    thread: &'static str,
    /// The channel name given at the last start, or `default_name`. Android
    /// keeps the last name it was given, so a start with no session reuses it.
    name: Mutex<Option<String>>,
    default_name: &'static str,
    notification: i32,
    state: &'static Mutex<ServiceState>,
    active: Mutex<Option<Session>>,
}
#[cfg(feature = "vpn")]
static TUNNEL: Lane = Lane {
    class: "dev.lutinrs.ui.TunnelService",
    channel: "lutinrs.vpn",
    thread: "vpn",
    name: Mutex::new(None),
    default_name: "VPN",
    notification: 721,
    state: &crate::ui::vpn::STATE,
    active: Mutex::new(None),
};
static WORK: Lane = Lane {
    class: "dev.lutinrs.ui.WorkerService",
    channel: "lutinrs.worker",
    thread: "foreground-work",
    name: Mutex::new(None),
    default_name: "Foreground tasks",
    notification: 722,
    state: &foreground::STATE,
    active: Mutex::new(None),
};
#[derive(Clone, Copy)]
struct Ticket {
    lane: &'static Lane,
    id: u64,
}
enum Job {
    #[cfg(feature = "vpn")]
    Vpn(Box<VpnOptions>, Worker),
    Other(ServiceType, foreground::Worker),
}
#[cfg(feature = "vpn")]
enum VpnCleanup {
    Off,
    Armed,
    Closing {
        deadline: Instant,
        tun_closed: bool,
        // Dropping the session disconnects the timer immediately.
        _cancel: mpsc::Sender<()>,
    },
}
struct Session {
    ticket: Ticket,
    start_id: i32,
    pending: Option<Job>,
    note: ForegroundNotification,
    java: Option<Arc<Global>>,
    wake: Option<Stop>,
    stopping: Option<StopReason>,
    /// The VPN's status texts; `None` for ordinary work.
    #[cfg(feature = "vpn")]
    texts: Option<VpnNotification>,
    #[cfg(feature = "vpn")]
    cleanup: VpnCleanup,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn vm() -> Result<&'static Vm<'static>> {
    VM.get().ok_or(Error::NullVm)
}
fn attached<T>(run: impl FnOnce(&Jni<'_, '_>) -> Result<T>) -> Result<T> {
    vm()?.with_attached_env(|env| {
        let result = run(&Jni(env));
        if result.is_err() {
            let _ = env.discard_pending_exception();
        }
        result
    })?
}
static UI: crate::task::UiWatch = crate::task::UiWatch::new();
pub(super) fn watch(waker: &Waker) {
    UI.watch(waker);
}
#[cfg(feature = "vpn")]
impl Frame<'_, '_> {
    pub(super) fn request_consent(&self) -> std::result::Result<(), UiError> {
        let request = if self.granted(NOTIFICATIONS) {
            Request::Vpn
        } else {
            Request::Permission(vec![NOTIFICATIONS.into()], results::PermissionTarget::Vpn)
        };
        self.try_start_request(request, "", "")
    }
    fn consent(&self) -> Result<Option<OwnedRef<'_, '_>>> {
        match self.j.static_call(
            VPN,
            c"prepare",
            c"(Landroid/content/Context;)Landroid/content/Intent;",
            &[obj(self.activity)],
        ) {
            Ok(intent) => Ok(Some(intent)),
            Err(Error::NullResult(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub(super) fn prepare_vpn(&self, code: u16) -> Result<()> {
        if let Some(it) = self.consent()? {
            self.j.void(
                self.activity,
                ACTIVITY,
                c"startActivityForResult",
                c"(Landroid/content/Intent;I)V",
                &[obj(it.ptr), int(code.into())],
            )?;
        } else {
            self.screen
                .pending
                .replace(Some(Pending::Ready(Response::Vpn(true))));
        }
        Ok(())
    }
    pub(super) fn launch_vpn(&self, options: VpnOptions, worker: Worker) -> std::result::Result<(), UiError> {
        if !builder::validate(&options) {
            return Err(UiError::InvalidVpnOptions);
        }
        if self.consent().map_err(|e| UiError::from_android(self.j.0, e))?.is_some() {
            return Err(UiError::VpnNotPrepared);
        }
        let texts = options.notification.clone();
        let note = ForegroundNotification::new(&options.session, &texts.text)
            .stop_label(&texts.stop_label)
            .channel(&texts.channel);
        self.launch_service(&TUNNEL, note, Job::Vpn(Box::new(options), worker), Some(texts))
    }
}
impl Frame<'_, '_> {
    pub(super) fn launch_worker(
        &self,
        kind: ServiceType,
        note: ForegroundNotification,
        worker: foreground::Worker,
    ) -> std::result::Result<(), UiError> {
        self.launch_service(&WORK, note, Job::Other(kind, worker), None)
    }
    fn launch_service(
        &self,
        lane: &'static Lane,
        note: ForegroundNotification,
        job: Job,
        #[cfg(feature = "vpn")] texts: Option<VpnNotification>,
        #[cfg(not(feature = "vpn"))] _texts: Option<std::convert::Infallible>,
    ) -> std::result::Result<(), UiError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let env = self.j.0;
        if !self.screen.resumed.get() {
            return Err(UiError::NotResumed);
        }
        if note.title.is_empty() || note.stop_label.is_empty() || note.channel.is_empty() {
            return Err(UiError::InvalidNotification);
        }
        if lock(&lane.active).is_some() {
            return Err(UiError::ServiceRunning);
        }
        self.j
            .channel(self.activity, lane, &note.channel)
            .map_err(|e| UiError::from_android(env, e))?;
        *lock(&lane.name) = Some(note.channel.clone());
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let ticket = Ticket { lane, id };
        let intent = self
            .j
            .service_intent(self.activity, lane, &format!("start:{id}"))
            .map_err(|e| UiError::from_android(env, e))?;
        {
            let mut slot = lock(&lane.active);
            if slot.is_some() {
                return Err(UiError::ServiceRunning);
            }
            *slot = Some(Session {
                ticket,
                start_id: 0,
                pending: Some(job),
                note,
                java: None,
                wake: None,
                stopping: None,
                #[cfg(feature = "vpn")]
                texts,
                #[cfg(feature = "vpn")]
                cleanup: VpnCleanup::Off,
            });
            *lock(lane.state) = ServiceState::Starting;
        }
        if let Err(e) = self.j.call(
            self.activity,
            CONTEXT,
            c"startForegroundService",
            c"(Landroid/content/Intent;)Landroid/content/ComponentName;",
            &[obj(intent.ptr)],
        ) {
            // Clear and name the exception before any further Java call.
            let error = UiError::from_android(env, e);
            ticket.finish(Some(StopReason::StartFailed), false);
            return Err(error);
        }
        self.waker().wake();
        Ok(())
    }
}
#[cfg(feature = "vpn")]
pub(super) fn stop_current() {
    TUNNEL.stop();
}
pub(super) fn stop_worker() {
    WORK.stop();
}
impl Lane {
    fn stop(&self) {
        let ticket = lock(&self.active).as_ref().map(|s| s.ticket);
        if let Some(ticket) = ticket {
            ticket.stop();
        }
    }
    fn command(&self, j: &Jni<'_, '_>, this: Obj, intent: Option<Obj>, start: i32) -> Result<()> {
        let action = intent.and_then(|it| {
            match j.object(it, INTENT, c"getAction", c"()Ljava/lang/String;").and_then(copy_string) {
                Ok(action) => Some(action),
                Err(_) => {
                    // Never go on calling into Java with its exception pending.
                    let _ = j.0.discard_pending_exception();
                    None
                }
            }
        });
        // Only startForegroundService sends `start:`. Android ends the app if
        // such a start stops before startForeground, so acknowledge it first.
        let starting = action.as_deref().is_some_and(|a| a.starts_with("start:"));
        let acknowledge = |kind: Option<ServiceType>| {
            if let Err(e) = j.acknowledge(this, self, kind) {
                report(j.0, &e);
            }
        };
        let mut slot = lock(&self.active);
        let Some(s) = slot.as_mut() else {
            drop(slot);
            // A start delivered after its session ended, or to a new process.
            if starting {
                acknowledge(None);
            }
            return j.void(this, SERVICE, c"stopSelf", c"(I)V", &[int(start)]);
        };
        let ticket = s.ticket;
        let id = ticket.id;
        s.start_id = start;
        if action.as_deref() == Some(&format!("stop:{id}")) {
            drop(slot);
            ticket.request_stop(StopReason::NotificationStop);
            return Ok(());
        }
        if action.as_deref() == Some(&format!("action:{id}")) {
            let button = s.note.action.clone().filter(|_| s.stopping.is_none());
            drop(slot);
            if let Some((_, send)) = button {
                send();
            }
            return Ok(());
        }
        if action.as_deref() != Some(&format!("start:{id}")) {
            // A stale start while this session's own one is still on its way:
            // its real notification replaces this one moments later.
            let early = starting && s.java.is_none();
            drop(slot);
            if early {
                acknowledge(None);
            }
            return Ok(());
        }
        // startForegroundService must be acknowledged even when the UI
        // canceled before onStartCommand. Never establish a canceled tunnel.
        if s.java.is_some() {
            return Ok(());
        }
        let job = s.pending.take();
        let kind = match &job {
            Some(Job::Other(kind, _)) => Some(*kind),
            _ => None,
        };
        let mut shown = false;
        let launch = (|| {
            let java = Arc::new(j.keep(this)?);
            s.java = Some(java.clone());
            j.foreground(this, ticket, &s.note, job.as_ref())?;
            shown = true;
            Ok::<_, Error>(java)
        })();
        drop(slot);
        let result = launch.and_then(|java| {
            let Some(job) = job else {
                ticket.finish(None, false);
                return Ok(());
            };
            std::thread::Builder::new()
                .name(self.thread.into())
                .spawn(move || ticket.run(java, job))
                .map(drop)
                .map_err(|_| Error::InvalidServiceRequest)
        });
        if let Err(e) = result {
            report(j.0, &e);
            if !shown {
                acknowledge(kind);
            }
            ticket.finish(Some(StopReason::StartFailed), false);
            j.void(this, SERVICE, c"stopSelf", c"(I)V", &[int(start)])?;
        }
        Ok(())
    }
    fn disconnected(
        &self,
        j: &Jni<'_, '_>,
        this: Obj,
        reason: StopReason,
        destroyed: bool,
    ) -> Result<()> {
        let active = lock(&self.active)
            .as_ref()
            .and_then(|s| Some((s.ticket, s.java.clone()?)));
        if let Some((ticket, java)) = active {
            let owner = java.local(j.0)?;
            // SAFETY: both instances are live in this frame. A late onDestroy
            // from a previous Service must not touch its successor.
            if unsafe { j.0.is_same_object(owner.0.ptr, this)? } {
                ticket.finish(Some(reason), destroyed);
            }
        }
        Ok(())
    }
}
impl Ticket {
    fn running(self) -> bool {
        let slot = lock(&self.lane.active);
        let Some(s) = slot.as_ref().filter(|s| s.ticket.id == self.id) else {
            return false;
        };
        #[cfg(feature = "vpn")]
        if std::ptr::eq(self.lane, &TUNNEL) && s.stopping.is_some() {
            return false;
        }
        *lock(s.ticket.lane.state) = ServiceState::Running;
        drop(slot);
        UI.wake();
        true
    }
    fn request_stop(self, reason: StopReason) {
        let mut slot = lock(&self.lane.active);
        let Some(s) = slot
            .as_mut()
            .filter(|s| s.ticket.id == self.id && s.stopping.is_none())
        else {
            return;
        };
        s.stopping = Some(reason);
        // Only an already delivered tunnel can arm this path. Setup, default
        // tunnels and forced lifecycle callbacks never wait for cleanup.
        #[cfg(feature = "vpn")]
        let timer = if std::ptr::eq(self.lane, &TUNNEL) {
            if let Some(job) = s.pending.take() {
                // Retain only the ticket and notification for the outstanding
                // Android start. Release the worker (and e.g. its sender) now.
                if let Some(texts) = &s.texts {
                    s.note.text = texts.canceled.clone();
                }
                *lock(self.lane.state) = ServiceState::Stopped(reason);
                drop(slot);
                drop(job);
                UI.wake();
                return;
            }
            if !matches!(s.cleanup, VpnCleanup::Armed) {
                if s.wake.is_some() {
                    // The worker's wakeup promises to release the TUN now.
                    drop(slot);
                    self.finish(Some(reason), false);
                    return;
                }
                // Only the worker (or its setup) can close the TUN, and the VPN
                // lasts while it is open. Keep the service and its notification
                // until the worker returns, so nothing claims a stop that has
                // not happened. It sees `stopped()`; `protect` fails from now.
                let java = s.java.clone();
                let title = s.note.title.clone();
                let text = s.texts.as_ref().map(|t| t.stopping.clone()).unwrap_or_default();
                let channel = s.note.channel.clone();
                drop(slot);
                if let Some(java) = java {
                    let _ = attached(|j| {
                        let service = java.local(j.0)?;
                        let note = ForegroundNotification::new(title, text).channel(channel);
                        j.status_notification(service.0.ptr, self, note, None)
                            .inspect_err(|e| report(j.0, e))
                    });
                }
                UI.wake();
                return;
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            let (cancel, rx) = mpsc::channel();
            s.cleanup = VpnCleanup::Closing {
                deadline,
                tun_closed: false,
                _cancel: cancel,
            };
            Some((deadline, rx))
        } else {
            None // Ordinary foreground workers still stop cooperatively.
        };
        let wake = s.wake.take();
        drop(slot);
        // The watchdog owns only this ticket, not a Service or a TUN. Arm it
        // independently of the application callback; never join on the UI.
        #[cfg(feature = "vpn")]
        let failed = timer.is_some_and(|(deadline, rx)| {
            std::thread::Builder::new()
                .name("vpn-stop".into())
                .spawn(move || {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(left) {
                        self.finish(None, false);
                    }
                })
                .is_err()
        });
        if let Some(wake) = wake {
            wake();
        }
        #[cfg(feature = "vpn")]
        if failed {
            self.finish(None, false);
            return;
        }
        UI.wake();
    }
    fn finish(self, reason: Option<StopReason>, destroyed: bool) {
        let session = {
            let mut slot = lock(&self.lane.active);
            let Some(s) = slot.as_ref().filter(|s| s.ticket.id == self.id) else {
                // onDestroy/onTimeout can remove the service before its worker
                // sends the result. Wake the current UI without touching a successor.
                drop(slot);
                UI.wake();
                return;
            };
            // Serialize stopForeground against re-start on the same Service.
            // stopSelf(startId) must never stop a newer Android start request.
            if !destroyed {
                if let Some(java) = &s.java {
                    let _ = attached(|j| {
                        let object = java.local(j.0)?;
                        let p = object.0.ptr;
                        if let Err(e) =
                            j.void(p, SERVICE, c"stopForeground", c"(Z)V", &[flag(true)])
                        {
                            report(j.0, &e);
                        }
                        j.void(p, SERVICE, c"stopSelf", c"(I)V", &[int(s.start_id)])
                    });
                }
            }
            let reason = reason.or(s.stopping).unwrap_or(StopReason::Finished);
            *lock(self.lane.state) = ServiceState::Stopped(reason);
            slot.take()
        };
        // Never invoke application code or drop closures under the session lock.
        if let Some(s) = session {
            drop(s.pending);
            if let Some(wake) = s.wake {
                wake();
            }
            UI.wake();
        }
    }
    fn run(self, _java: Arc<Global>, job: Job) {
        let reason = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match job {
            Job::Other(_, worker) => {
                if self.running() {
                    worker(ForegroundService(Arc::new(self)));
                }
                None
            }
            // Stay attached across the callback to avoid attaching per flow.
            #[cfg(feature = "vpn")]
            Job::Vpn(options, worker) => attached(|j| {
                self.tunnel(j, _java, *options, worker)
                    .inspect_err(|e| report(j.0, e))
            }).err().map(|_| StopReason::TunnelFailed),
        }));
        self.finish(reason.unwrap_or(Some(StopReason::Panicked)), false);
    }
    #[cfg(feature = "vpn")]
    fn tunnel(
        self,
        j: &Jni<'_, '_>,
        java: Arc<Global>,
        options: VpnOptions,
        worker: Worker,
    ) -> Result<()> {
        // A canceled setup must not establish *after* a newer generation.
        static SETUP: Mutex<()> = Mutex::new(());
        let setup = lock(&SETUP);
        if self.stopped() {
            return Ok(());
        }
        let service = java.local(j.0)?;
        let key = new_key(j.0, "connectivity")?;
        let cm = j.call(
            service.0.ptr,
            CONTEXT,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            &[obj(key.ptr)],
        )?;
        let network = Service {
            ticket: self,
            java,
            connectivity: j.keep(cm.ptr)?,
            owners: Mutex::new(HashMap::new()),
        };
        let mtu = options.mtu;
        let fd = j.establish(&network, options)?;
        if !self.running() {
            return Ok(());
        }
        drop(setup);
        let network = Arc::new(TunnelNetwork(Box::new(network)));
        *crate::ui::vpn::CURRENT
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(&network));
        worker(Tunnel { fd, mtu, network });
        Ok(())
    }
}
impl Control for Ticket {
    fn stop(&self) {
        self.request_stop(StopReason::Stopped);
    }
    fn stopped(&self) -> bool {
        lock(&self.lane.active)
            .as_ref()
            .is_none_or(|s| s.ticket.id != self.id || s.stopping.is_some())
    }
    fn on_stop(&self, wake: Stop) {
        self.register_stop(wake, false);
    }
}
impl Ticket {
    fn register_stop(self, wake: Stop, _cleanup: bool) {
        let mut slot = lock(&self.lane.active);
        if let Some(s) = slot
            .as_mut()
            .filter(|s| s.ticket.id == self.id && s.stopping.is_none())
        {
            #[cfg(feature = "vpn")]
            {
                s.cleanup = if _cleanup { VpnCleanup::Armed } else { VpnCleanup::Off };
            }
            let old = s.wake.replace(wake);
            drop(slot);
            drop(old);
        } else {
            // A tunnel whose stop was requested before this wakeup existed
            // waited for its worker (see `request_stop`). This wakeup now
            // promises the TUN, so end it as if it had been registered first;
            // a running cleanup window keeps its own deadline.
            #[cfg(feature = "vpn")]
            let late = std::ptr::eq(self.lane, &TUNNEL)
                && slot.as_ref().is_some_and(|s| {
                    s.ticket.id == self.id
                        && s.stopping.is_some()
                        && s.java.is_some()
                        && !matches!(s.cleanup, VpnCleanup::Closing { .. })
                });
            drop(slot);
            wake();
            #[cfg(feature = "vpn")]
            if late {
                self.finish(None, false);
            }
        }
    }
}
#[cfg(feature = "vpn")]
struct Service {
    ticket: Ticket,
    java: Arc<Global>,
    connectivity: Global,
    owners: Mutex<HashMap<u32, AppOwner>>,
}
#[cfg(feature = "vpn")]
impl Network for Service {
    fn protect(&self, fd: BorrowedFd<'_>) -> bool {
        !self.ticket.stopped()
            && attached(|j| {
                let service = self.java.local(j.0)?;
                j.number(
                    service.0.ptr,
                    VPN,
                    c"protect",
                    c"(I)Z",
                    &[int(fd.as_raw_fd())],
                )
            })
            .is_ok_and(|v| v != 0)
    }
    fn owner(&self, protocol: u8, local: SocketAddr, remote: SocketAddr) -> Option<AppOwner> {
        if !matches!(protocol, 6 | 17) || self.ticket.stopped() {
            return None;
        }
        attached(|j| self.lookup(j, protocol, local, remote))
            .ok()
            .flatten()
    }
    fn stopped(&self) -> bool {
        Control::stopped(&self.ticket)
    }
    fn stop(&self) {
        // A worker-initiated abort isn't a user request for a cleanup window.
        self.ticket.finish(Some(StopReason::Stopped), false);
    }
    fn on_stop(&self, wake: Stop, cleanup: bool) {
        self.ticket.register_stop(wake, cleanup);
    }
    fn upstream_dns(&self) -> Vec<IpAddr> {
        if self.ticket.stopped() {
            return Vec::new();
        }
        // The app is excluded from its own VPN: its default is the physical network.
        attached(|j| {
            let cm = self.connectivity.local(j.0)?;
            match j.network_dns(cm.0.ptr) {
                Err(Error::NullResult(_)) => Ok(Vec::new()), // offline
                other => other,
            }
        })
        .unwrap_or_default()
    }
    fn tun_closed(&self) -> Option<Duration> {
        let (deadline, note) = {
            let mut slot = lock(&TUNNEL.active);
            let s = slot.as_mut().filter(|s| s.ticket.id == self.ticket.id)?;
            let VpnCleanup::Closing {
                deadline,
                tun_closed,
                ..
            } = &mut s.cleanup
            else {
                return None;
            };
            if *tun_closed || Instant::now() >= *deadline {
                return deadline.checked_duration_since(Instant::now());
            }
            *tun_closed = true;
            let text = s.texts.as_ref().map(|t| t.closing.clone()).unwrap_or_default();
            let note = ForegroundNotification::new(s.note.title.clone(), text)
                .channel(s.note.channel.clone());
            (*deadline, note)
        };
        // The descriptor belongs to the worker: only its explicit confirmation
        // allows us to tell the user forwarding has ended. Never re-start FGS.
        let _ = attached(|j| {
            let service = self.java.local(j.0)?;
            j.status_notification(service.0.ptr, self.ticket, note, Some(deadline))
                .inspect_err(|e| report(j.0, e))
        });
        let slot = lock(&TUNNEL.active);
        slot.as_ref().filter(|s| s.ticket.id == self.ticket.id)?;
        deadline.checked_duration_since(Instant::now())
    }
}
fn callback(
    raw: *mut c_void,
    this: *mut c_void,
    body: impl FnOnce(&Jni<'_, '_>, Obj) -> Result<()>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: invoked only via the generated service JNI overrides.
        if let (Ok(env), Some(this)) = (unsafe { Env::from_raw(raw) }, NonNull::new(this)) {
            if let Err(e) = body(&Jni(&env), this) {
                report(&env, &e);
            }
        }
    }));
}
#[cfg(feature = "vpn")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_TunnelService_onStartCommand(
    raw: *mut c_void,
    this: *mut c_void,
    intent: *mut c_void,
    _flags: i32,
    start: i32,
) -> i32 {
    callback(raw, this, |j, p| {
        TUNNEL.command(j, p, NonNull::new(intent), start)
    });
    2 // START_NOT_STICKY: a new process has no worker or consent request.
}
#[cfg(feature = "vpn")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_TunnelService_onRevoke(raw: *mut c_void, this: *mut c_void) {
    callback(raw, this, |j, p| {
        TUNNEL.disconnected(j, p, StopReason::Revoked, false)
    });
}
#[cfg(feature = "vpn")]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_TunnelService_onDestroy(
    raw: *mut c_void,
    this: *mut c_void,
) {
    callback(raw, this, |j, p| {
        TUNNEL.disconnected(j, p, StopReason::Destroyed, true)
    });
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_WorkerService_onStartCommand(
    raw: *mut c_void,
    this: *mut c_void,
    intent: *mut c_void,
    _flags: i32,
    start: i32,
) -> i32 {
    callback(raw, this, |j, p| {
        WORK.command(j, p, NonNull::new(intent), start)
    });
    2
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_WorkerService_onBind(
    _: *mut c_void,
    _: *mut c_void,
    _: *mut c_void,
) -> *mut c_void {
    ptr::null_mut()
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_WorkerService_onTimeout(
    raw: *mut c_void,
    this: *mut c_void,
    _start: i32,
    _kind: i32,
) {
    callback(raw, this, |j, p| {
        WORK.disconnected(j, p, StopReason::TimedOut, false)
    });
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_lutinrs_ui_WorkerService_onDestroy(
    raw: *mut c_void,
    this: *mut c_void,
) {
    callback(raw, this, |j, p| {
        WORK.disconnected(j, p, StopReason::Destroyed, true)
    });
}
