//! Foreground work independent of the Activity. Opt in with e.g.
//! `foreground_services = ["dataSync", "mediaPlayback", "microphone", "specialUse"]` under
//! `[package.metadata.android]`. Only declare types the application actually uses.
//! Android still enforces type-specific permissions and time limits.
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceType {
    DataSync,
    MediaPlayback,
    Microphone,
    /// Long-running work of no other type, such as keeping a firewall active.
    /// `dataSync` is limited to six hours a day from Android 15; this is not. App
    /// stores ask for a justification. Declare `foreground_services = ["specialUse"]`.
    SpecialUse,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Idle,
    Starting,
    Running,
    /// `match` the reason to tell the user in the app's own words.
    Stopped(StopReason),
}
/// Why a foreground worker or the VPN stopped. `Display` is a short English
/// sentence for logs; show the user the app's own text for each reason.
///
/// ```
/// use lutin_android_bridge::ui::StopReason;
/// fn label(reason: StopReason) -> &'static str {
///     match reason {
///         StopReason::Finished | StopReason::Stopped => "Done",
///         StopReason::NotificationStop => "Stopped from the notification",
///         StopReason::Revoked => "Another VPN took over",
///         StopReason::TimedOut => "Android's time limit was reached",
///         _ => "Stopped unexpectedly",
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StopReason {
    /// The worker returned by itself.
    Finished,
    /// The app called `stop` (`ForegroundService::stop`, `vpn::stop`, or the
    /// VPN worker's own `TunnelNetwork::stop`).
    Stopped,
    /// The user pressed Stop in the notification.
    NotificationStop,
    /// Android refused to start the service, or its notification failed.
    StartFailed,
    /// Android refused to establish the VPN tunnel.
    TunnelFailed,
    /// The worker panicked.
    Panicked,
    /// The system took the VPN away: the user turned it off in Settings or
    /// another app started its own VPN (`VpnService.onRevoke`).
    Revoked,
    /// Android's time limit for the service type ran out (`onTimeout`, e.g.
    /// `dataSync`'s six hours a day).
    TimedOut,
    /// Android destroyed the service before the worker returned.
    Destroyed,
}
impl std::fmt::Display for StopReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Finished => "the task finished",
            Self::Stopped => "stopped",
            Self::NotificationStop => "stopped from the notification",
            Self::StartFailed => "the foreground service could not start",
            Self::TunnelFailed => "the VPN tunnel could not be established",
            Self::Panicked => "the worker panicked",
            Self::Revoked => "the system disconnected the VPN",
            Self::TimedOut => "the foreground service reached Android's time limit",
            Self::Destroyed => "Android destroyed the foreground service",
        })
    }
}
pub(crate) static STATE: Mutex<ServiceState> = Mutex::new(ServiceState::Idle);
/// State of the ordinary worker, independent of `vpn::state()`. Changes wake
/// the UI. A process restart never silently restarts a worker.
pub fn state() -> ServiceState {
    *STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) type Action = Arc<dyn Fn() + Send + Sync>;
/// Tapping the notification returns to the app. Stop is always present.
/// Every text here is shown to the user: the defaults are English, so set
/// `stop_label` and `channel` in the app's language too.
///
/// ```
/// use lutin_android_bridge::ui::ForegroundNotification;
/// let note = ForegroundNotification::new("Backup", "Uploading photos")
///     .stop_label("Cancel")
///     .channel("Backups");
/// assert_eq!(note.stop_label, "Cancel");
/// ```
#[derive(Clone)]
pub struct ForegroundNotification {
    pub title: String,
    pub text: String,
    /// The Stop button. Default "Stop". Must not be empty.
    pub stop_label: String,
    /// The name of this kind of notification in the app's system settings
    /// (its notification channel). Default "Foreground tasks". Must not be
    /// empty. Android keeps the last name given.
    pub channel: String,
    pub(crate) action: Option<(String, Action)>,
}
impl ForegroundNotification {
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            stop_label: "Stop".into(),
            channel: "Foreground tasks".into(),
            action: None,
        }
    }
    /// Sets [`ForegroundNotification::stop_label`].
    pub fn stop_label(mut self, label: impl Into<String>) -> Self {
        self.stop_label = label.into();
        self
    }
    /// Sets [`ForegroundNotification::channel`].
    pub fn channel(mut self, name: impl Into<String>) -> Self {
        self.channel = name.into();
        self
    }
    /// Optional additional button (e.g. play/pause). This callback runs on
    /// Android's main thread; just signal the worker, never block here.
    pub fn action(
        mut self,
        label: impl Into<String>,
        send: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        self.action = Some((label.into(), Arc::new(send)));
        self
    }
}
pub(crate) type Worker = Box<dyn FnOnce(ForegroundService) + Send>;
pub(crate) trait Control: Send + Sync {
    fn stop(&self);
    fn stopped(&self) -> bool;
    fn on_stop(&self, wake: Box<dyn FnOnce() + Send>);
}
/// Valid only for the invocation that created it. Returning from the worker
/// automatically stops the service, even if a clone of this handle survives.
#[derive(Clone)]
pub struct ForegroundService(pub(crate) Arc<dyn Control>);
impl ForegroundService {
    /// Stop is cooperative: signal promptly and return after flushing durable
    /// work. The notification stays visible until then. Android may still
    /// revoke permissions, time out a service, or kill the process.
    pub fn stop(&self) {
        self.0.stop()
    }
    pub fn stopped(&self) -> bool {
        self.0.stopped()
    }
    /// Register one nonblocking wakeup. Fires immediately if already stopped.
    pub fn on_stop(&self, wake: impl FnOnce() + Send + 'static) {
        self.0.on_stop(Box::new(wake))
    }
}

struct Run<S, T> {
    shared: Arc<S>,
    result: std::sync::mpsc::Receiver<T>,
}

/// One process-local foreground task, typically declared as a `static`. Never
/// put Activity/UI references in its state, closure or result. The
/// service owns the worker, not the UI. Call `attach` at Activity creation,
/// then `poll` on resume and `App::wake`. Consume the result before starting
/// another task. Process death still requires application-specific recovery.
pub struct Session<S, T>(Mutex<Option<Run<S, T>>>);
impl<S, T> Default for Session<S, T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<S, T> Session<S, T> {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }
    /// Shared progress/control object, including during shutdown and until
    /// the result is consumed. Dropping it never stops the worker.
    pub fn attach(&self) -> Option<Arc<S>> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|r| r.shared.clone())
    }
    /// Never let an obsolete Activity take a new invocation's result.
    pub fn poll(&self, shared: &Arc<S>) -> Option<Result<T, crate::task::TaskLost>> {
        use std::sync::mpsc::TryRecvError;
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(run) = slot.as_ref().filter(|r| Arc::ptr_eq(&r.shared, shared)) else {
            return Some(Err(crate::task::TaskLost));
        };
        let result = match run.result.try_recv() {
            Ok(t) => Ok(t),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(crate::task::TaskLost),
        };
        let old = slot.take();
        drop(slot);
        drop(old);
        Some(result)
    }
}
impl<S: Send + Sync + 'static, T: Send + 'static> Session<S, T> {
    /// Dispatches to the service's existing worker thread. No extra thread
    /// or Activity reference. [`UiError::ServiceRunning`](super::UiError::ServiceRunning)
    /// while an earlier run's result is still unread; other errors are those of
    /// [`Ui::start_foreground_service`](super::Ui::start_foreground_service).
    pub fn start(
        &self,
        ui: &super::Ui<'_>,
        kind: ServiceType,
        note: ForegroundNotification,
        state: S,
        run: impl FnOnce(ForegroundService, Arc<S>) -> T + Send + 'static,
    ) -> Result<Arc<S>, super::UiError> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err(super::UiError::ServiceRunning);
        }
        let shared = Arc::new(state);
        let worker = shared.clone();
        let (tx, result) = std::sync::mpsc::sync_channel(1);
        *slot = Some(Run {
            shared: shared.clone(),
            result,
        });
        drop(slot);
        match ui.start_foreground_service(kind, note, move |service| {
            let _ = tx.send(run(service, worker));
        }) {
            Ok(()) => Ok(shared),
            Err(error) => {
                let _ = self.poll(&shared);
                Err(error)
            }
        }
    }
}
