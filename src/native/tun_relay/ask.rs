//! One-shot consent for a new flow, before socket creation. No packet data or
//! socket handles cross into the prompt. The relay owns each registration.
use super::{FlowInfo, RelayHost, Route, Shaper, StopSignal};
use std::{
    cell::RefCell,
    io::{self, ErrorKind},
    os::unix::net::UnixDatagram,
    sync::{
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
        Arc, OnceLock, Weak,
    },
    time::{Duration, Instant},
};

// Long-lived questions must leave room in the ordinary admission queue.
const MAX_QUESTIONS: usize = 64;
pub(super) struct Pool {
    limit: usize,
    count: AtomicUsize,
    changed: AtomicBool,
    stop: Weak<StopSignal>,
    poke: Weak<UnixDatagram>,
}
impl Pool {
    pub fn new(capacity: usize, stop: &Arc<StopSignal>, poke: &Arc<UnixDatagram>) -> Arc<Self> {
        Arc::new(Self {
            limit: MAX_QUESTIONS.min(capacity / 2),
            count: AtomicUsize::new(0),
            changed: AtomicBool::new(false),
            stop: Arc::downgrade(stop),
            poke: Arc::downgrade(poke),
        })
    }
    fn notify(&self) {
        // A full nonblocking wake socket already has an event queued. The flag
        // survives coalescing and is checked before going back to sleep.
        if !self.changed.swap(true, Ordering::AcqRel) {
            if let Some(poke) = self.poke.upgrade() {
                let _ = poke.send(&[1]);
            }
        }
    }
    pub fn changed(&self) -> bool {
        self.changed.load(Ordering::Acquire) && self.changed.swap(false, Ordering::AcqRel)
    }
}

// Keep Route's existing variants and RelayHost's callback signature. A successful
// ask installs a prerequisite for Forward on *this invocation*, not a reusable
// permission on a route value. Only dedicated policy workers enter this scope.
thread_local! {
    static CURRENT: RefCell<Weak<Link>> = const { RefCell::new(Weak::new()) };
}

pub(super) struct Link {
    pool: Arc<Pool>,
    protocol: u8,
    policy_until: Instant,
    closed: AtomicBool,
    question: OnceLock<Box<Question>>,
}
impl Link {
    fn check_shaper(&self) -> io::Result<()> {
        if !matches!(self.protocol, 6 | 17) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "only TCP or UDP can take network shaping",
            ));
        }
        Ok(())
    }
    fn check(&self, returned: bool) -> io::Result<()> {
        if self.closed.load(Ordering::Acquire)
            || self.pool.stop.upgrade().is_none_or(|s| s.stopped())
        {
            return Err(closed());
        }
        if !returned && Instant::now() >= self.policy_until {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        if self.question.get().is_some() {
            self.pool.count.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Owned only by the pending flow, never by the UI or the worker queue.
pub(super) struct Registration(Arc<Link>);
impl Registration {
    pub fn new(pool: &Arc<Pool>, protocol: u8, policy_until: Instant) -> Self {
        Self(Arc::new(Link {
            pool: pool.clone(),
            protocol,
            policy_until,
            closed: AtomicBool::new(false),
            question: OnceLock::new(),
        }))
    }
    pub fn callback(&self) -> Weak<Link> {
        Arc::downgrade(&self.0)
    }
    pub fn question(&self) -> Option<&Question> {
        self.0.question.get().map(Box::as_ref)
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        // A reset, timeout, or stop can race a callback or a UI thread which
        // momentarily upgraded its Weak. Do not wait for that upgrade to end.
        self.0.closed.store(true, Ordering::Release);
        if let Some(q) = self.0.question.get() {
            // Race the same CAS as commit, even if the writer passed its last
            // liveness check just before this registration was withdrawn.
            let _ = q.state.compare_exchange(WAITING, CLOSED, Ordering::AcqRel, Ordering::Acquire);
        }
    }
}

pub(super) fn policy(
    host: &dyn RelayHost,
    info: FlowInfo,
    link: Weak<Link>,
) -> io::Result<Option<Route>> {
    if link.strong_count() == 0 {
        return Ok(None);
    }
    CURRENT.set(link);
    let route = super::guarded("route", || host.route(info));
    let Some(link) = CURRENT.take().upgrade() else {
        return Ok(None);
    };
    let route = match route {
        Ok(route) => route,
        Err(e) => {
            // A panic refuses the flow, also if it had already asked the user.
            link.closed.store(true, Ordering::Release);
            return Err(e);
        }
    };
    if let Some(q) = link.question.get() {
        // Asking cannot turn a refusal into a forward or a content callback.
        if !matches!(route, Route::Forward) {
            link.closed.store(true, Ordering::Release);
            return Err(io::Error::from_raw_os_error(13));
        }
        link.check(false)?;
        q.returned.store(true, Ordering::Release);
        // The registration already belongs to the relay. Never enqueue a
        // provisional Forward or tie up a policy worker waiting for the user.
        link.pool.notify();
        return Ok(None);
    }
    match route {
        Route::Reject => Err(io::Error::from_raw_os_error(13)),
        route => Ok(Some(route)),
    }
}

fn closed() -> io::Error {
    io::Error::new(ErrorKind::NotConnected, "the connection question was withdrawn or forwarding stopped")
}
fn answered() -> io::Error {
    io::Error::new(ErrorKind::AlreadyExists, "the connection question was already answered")
}

const WAITING: u8 = 0;
const ANSWERED: u8 = 1;
const DEFAULT: u8 = 2;
const CLOSED: u8 = 3;

enum Choice {
    Allow,
    Route(Route),
    Reject,
}

pub(super) struct Question {
    pub until: Instant,
    allow_on_timeout: bool,
    /// What approval means unless the answer says otherwise.
    allowed: Route,
    returned: AtomicBool,
    state: AtomicU8,
    choice: OnceLock<Choice>,
}
impl Question {
    pub fn returned(&self) -> bool {
        self.returned.load(Ordering::Acquire)
    }
    // Only the relay consumes a decision. Never wait on an in-progress writer:
    // the final CAS, not reserving the choice slot, commits an answer.
    pub fn poll(&self, now: Instant) -> Option<Route> {
        // Not armed at policy expiry, or the callback returned another route.
        // Ordinary fail-open policy must never bypass an installed consent check.
        if !self.returned() {
            return Some(Route::Reject);
        }
        if now >= self.until {
            let _ = self.state.compare_exchange(WAITING, DEFAULT, Ordering::AcqRel, Ordering::Acquire);
        }
        match self.state.load(Ordering::Acquire) {
            WAITING => None,
            ANSWERED => Some(match self.choice.get()? {
                Choice::Allow => self.allowed.clone(),
                Choice::Route(route) => route.clone(),
                Choice::Reject => Route::Reject,
            }),
            DEFAULT if self.allow_on_timeout => Some(self.allowed.clone()),
            _ => Some(Route::Reject),
        }
    }
}

impl Route {
    /// Ask the user whether to admit this flow **before** opening an upstream socket.
    /// Call once inside [`RelayHost::route`], send the [`PendingRoute`] and desired
    /// [`FlowInfo`] metadata to the UI without blocking, and return the paired route
    /// immediately. This registers a condition on this callback's `Forward`; returning
    /// a different route after asking rejects the flow. No content is offered.
    ///
    /// `wait` is 1 ms through 60 s from this call on the monotonic clock. A callback
    /// that asks but fails to return in the relay's policy time is rejected, even if
    /// ordinary policy timeouts allow. After a timely return only the question's own
    /// deadline applies. Timeout or dropping the handle selects plain forwarding if
    /// `allow_on_timeout` is true, rejection otherwise. Socket protection is still
    /// mandatory. At most 64 questions per relay, capped at half its descriptor
    /// budget. `WouldBlock` means the caller must choose a route now.
    pub fn ask(wait: Duration, allow_on_timeout: bool) -> io::Result<(Self, PendingRoute)> {
        Self::ask_with(wait, allow_on_timeout, Self::Forward)
    }

    /// Ask as in [`Route::ask`]; every approval, including the default one on
    /// expiry or drop, then takes the route `allowed`: shape, intercept or
    /// [serve](Route::serve) the connection. With `Serve`, wait for
    /// [`ServedConnection::admitted`](super::ServedConnection::admitted) before
    /// contacting the server.
    pub fn ask_with(
        wait: Duration,
        allow_on_timeout: bool,
        allowed: Self,
    ) -> io::Result<(Self, PendingRoute)> {
        Self::prompt(wait, allow_on_timeout, allowed)
    }

    /// Ask as in [`Route::ask`], retaining a live TCP or UDP [`Shaper`] for all
    /// approvals, including default approval on expiry or drop. The UI may
    /// override it with [`PendingRoute::allow_with_shaper`]. Other protocols
    /// return `InvalidInput` without installing a question.
    pub fn ask_with_shaper(
        wait: Duration,
        allow_on_timeout: bool,
        shaper: Shaper,
    ) -> io::Result<(Self, PendingRoute)> {
        Self::prompt(wait, allow_on_timeout, Self::Shape(shaper))
    }

    fn prompt(
        wait: Duration,
        allow_on_timeout: bool,
        allowed: Self,
    ) -> io::Result<(Self, PendingRoute)> {
        if !(Duration::from_millis(1)..=Duration::from_secs(60)).contains(&wait) {
            return Err(io::Error::new(ErrorKind::InvalidInput, "the connection question timeout must be 1 ms..=60 s"));
        }
        let deadline = Instant::now() + wait;
        let link = CURRENT.with_borrow(Weak::upgrade).ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "ask about a connection only inside its RelayHost::route callback")
        })?;
        link.check(false)?;
        if matches!(allowed, Self::Reject) {
            return Err(io::Error::new(ErrorKind::InvalidInput, "the route for an allowed connection cannot be a rejection"));
        }
        if !matches!(allowed, Self::Forward) {
            link.check_shaper()?;
        }
        if link.question.get().is_some() {
            return Err(io::Error::new(ErrorKind::AlreadyExists, "each connection can be asked about only once"));
        }
        let pool = &link.pool;
        pool.count.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < pool.limit).then_some(n + 1)
        }).map_err(|_| io::Error::new(ErrorKind::WouldBlock, "too many open connection questions; forward or reject directly"))?;
        let q = Question {
            until: deadline,
            allow_on_timeout,
            allowed,
            returned: AtomicBool::new(false),
            state: AtomicU8::new(WAITING),
            choice: OnceLock::new(),
        };
        if link.question.set(Box::new(q)).is_err() {
            pool.count.fetch_sub(1, Ordering::Relaxed);
            return Err(answered());
        }
        Ok((Self::Forward, PendingRoute { link: Arc::downgrade(&link), deadline }))
    }
}

/// A sendable one-shot answer to [`Route::ask`]. It does not keep a flow or relay
/// alive. A successful answer is accepted for admission, not a connection guarantee.
/// Losing the flow or stopping the relay invalidates outstanding handles immediately.
pub struct PendingRoute {
    link: Weak<Link>,
    deadline: Instant,
}
impl PendingRoute {
    /// Fixed monotonic deadline, including any time spent queued in the UI.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }
    /// Whether the deadline has passed, independent of earlier cancellation or reply.
    pub fn is_expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
    /// Snapshot only. The flow may end before the subsequent answer.
    pub fn is_valid(&self) -> bool {
        self.open().is_ok()
    }
    /// Authorize forwarding with the original optional shaper and no inspection.
    pub fn allow(&self) -> io::Result<()> {
        self.commit(Some(Choice::Allow))
    }
    /// Authorize TCP or UDP with an existing live [`Shaper`]. An unsupported
    /// protocol leaves the question open for a plain allow or reject.
    pub fn allow_with_shaper(&self, shaper: Shaper) -> io::Result<()> {
        self.commit(Some(Choice::Route(Route::Shape(shaper))))
    }
    /// Refuse this flow without creating an upstream socket.
    pub fn reject(&self) -> io::Result<()> {
        self.commit(Some(Choice::Reject))
    }
    fn open(&self) -> io::Result<Arc<Link>> {
        if self.is_expired() {
            return Err(ErrorKind::TimedOut.into());
        }
        let link = self.link.upgrade().ok_or_else(closed)?;
        let q = link.question.get().ok_or_else(closed)?;
        link.check(q.returned())?;
        if q.state.load(Ordering::Acquire) != WAITING {
            return Err(answered());
        }
        Ok(link)
    }
    fn commit(&self, choice: Option<Choice>) -> io::Result<()> {
        let link = self.open()?;
        let q = link.question.get().ok_or_else(closed)?;
        let state = if let Some(choice) = choice {
            if matches!(choice, Choice::Route(_)) {
                link.check_shaper()?;
            }
            q.choice.set(choice).map_err(|_| answered())?;
            ANSWERED
        } else {
            DEFAULT
        };
        link.check(q.returned())?;
        if self.is_expired() {
            return Err(ErrorKind::TimedOut.into());
        }
        q.state.compare_exchange(WAITING, state, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| answered())?;
        link.pool.notify();
        Ok(())
    }
}
impl Drop for PendingRoute {
    fn drop(&mut self) {
        let _ = self.commit(None);
    }
}
