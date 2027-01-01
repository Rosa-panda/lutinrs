//! Background work that reports back to the UI without polling.
//!
//! `Ui::waker` returns a [`Waker`] any thread can use to schedule `App::wake`
//! on the UI thread. [`Task`] runs one closure on its own thread, with a
//! cancellation flag and latest-value progress, and wakes the UI for both
//! progress and completion.
use std::{
    fmt,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Wakes are merged so a busy worker cannot flood the UI thread.
const SPACING: Duration = Duration::from_millis(16);

/// Schedule one delivery on the UI thread. False means it cannot be delivered,
/// for example because the Activity is gone.
pub(crate) type Post = Box<dyn Fn(Duration) -> bool + Send + Sync>;

struct Shared {
    post: Post,
    pending: AtomicBool,
    delivered: Mutex<Option<Instant>>,
}

/// Cheap to clone and safe to keep on any thread. It does not keep the
/// Activity alive; waking a destroyed one does nothing.
#[derive(Clone)]
pub struct Waker(Arc<Shared>);

/// Process-scoped work may finish after its service or original UI has gone.
/// Keep only a weak reference to the most recently resumed UI's dispatcher.
#[cfg(any(all(feature = "ui", target_os = "android"), test))]
pub(crate) struct UiWatch(Mutex<std::sync::Weak<Shared>>);

#[cfg(any(all(feature = "ui", target_os = "android"), test))]
impl UiWatch {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(std::sync::Weak::new()))
    }
    pub(crate) fn watch(&self, waker: &Waker) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(&waker.0);
    }
    pub(crate) fn wake(&self) {
        let target = self.0.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
        if let Some(target) = target {
            Waker(target).wake();
        }
    }
}

impl fmt::Debug for Waker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Waker")
    }
}

impl Waker {
    pub(crate) fn new(post: Post) -> Self {
        Self(Arc::new(Shared {
            post,
            pending: AtomicBool::new(false),
            delivered: Mutex::new(None),
        }))
    }
    /// A waker that delivers nothing, for running application logic off-device.
    pub fn disconnected() -> Self {
        Self::new(Box::new(|_| false))
    }
    /// Ask for one `App::wake`. Publish the data first, then call this. Calls
    /// made before that delivery starts are merged into it.
    pub fn wake(&self) {
        if self.0.pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let delay = self
            .0
            .delivered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map_or(Duration::ZERO, |at| SPACING.saturating_sub(at.elapsed()));
        if !(self.0.post)(delay) {
            self.0.pending.store(false, Ordering::Release);
        }
    }
    /// Called on the UI thread before `App::wake`, so that anything published
    /// from here on schedules another delivery.
    #[cfg(any(all(feature = "ui", target_os = "android"), test))]
    pub(crate) fn begin_delivery(&self) {
        *self.0.delivered.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        // Acquire publications from workers whose wakes were merged.
        self.0.pending.swap(false, Ordering::AcqRel);
    }
}

/// The worker ended without a result, i.e. its closure panicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskLost;
impl fmt::Display for TaskLost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the background task ended without a result")
    }
}
impl std::error::Error for TaskLost {}

#[derive(Default)]
struct Control {
    canceled: AtomicBool,
    detached: AtomicBool,
}

/// The worker's side of a [`Task`].
pub struct TaskContext<P> {
    control: Arc<Control>,
    progress: Arc<Mutex<Option<P>>>,
    waker: Waker,
}
impl<P> TaskContext<P> {
    pub fn canceled(&self) -> bool {
        self.control.canceled.load(Ordering::Acquire)
    }
    /// The same flag, for functions that take `&AtomicBool`.
    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.control.canceled
    }
    /// Replace the latest progress value. The UI may skip intermediate values.
    pub fn progress(&self, value: P) {
        // Replacing a caller-defined type can run arbitrary Drop work.
        // Release the mailbox lock before disposing of the old value.
        let previous = self
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(value);
        drop(previous);
        if !self.canceled() {
            self.waker.wake();
        }
    }
}

/// One background closure. Dropping the task requests cancellation and
/// discards its result; the closure decides when to look at the flag.
pub struct Task<T, P = ()> {
    control: Arc<Control>,
    progress: Arc<Mutex<Option<P>>>,
    result: mpsc::Receiver<T>,
    terminal_delivered: AtomicBool,
}
impl<T: Send + 'static, P: Send + 'static> Task<T, P> {
    /// Fails only when the system cannot start another thread.
    pub fn spawn(
        waker: Waker,
        run: impl FnOnce(&TaskContext<P>) -> T + Send + 'static,
    ) -> std::io::Result<Self> {
        // Declared first so it drops last: the result channel is closed before
        // the UI is told to look, including while unwinding.
        struct Finish(Waker, Arc<Control>);
        impl Drop for Finish {
            fn drop(&mut self) {
                if !self.1.detached.load(Ordering::Acquire) {
                    self.0.wake();
                }
            }
        }
        let control = Arc::new(Control::default());
        let progress = Arc::new(Mutex::new(None));
        let (send, result) = mpsc::sync_channel(1);
        let context = TaskContext {
            control: control.clone(),
            progress: progress.clone(),
            waker: waker.clone(),
        };
        let finish = Finish(waker, control.clone());
        std::thread::Builder::new()
            .name("lutin-task".into())
            .spawn(move || {
                let _finish = finish;
                let send = send;
                let _ = send.send(run(&context));
                drop(send);
            })?;
        Ok(Self {
            control,
            progress,
            result,
            terminal_delivered: AtomicBool::new(false),
        })
    }
    /// Deliver the terminal result once. Never blocks. None means the
    /// worker is still pending or its terminal result was already taken.
    pub fn poll(&self) -> Option<Result<T, TaskLost>> {
        // Receiver is !Sync, so calls on this Task cannot race. Remember
        // consumption separately from channel state: disconnected after
        // a successful receive is not a lost worker.
        if self.terminal_delivered.load(Ordering::Relaxed) {
            return None;
        }
        let outcome = match self.result.try_recv() {
            Ok(value) => Some(Ok(value)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(TaskLost)),
        };
        if outcome.is_some() {
            self.terminal_delivered.store(true, Ordering::Relaxed);
        }
        outcome
    }
    /// Clear a finished task from `slot`. Return its terminal result if
    /// not already polled; a pending task remains in the slot.
    pub fn take(slot: &mut Option<Self>) -> Option<Result<T, TaskLost>> {
        let task = slot.as_ref()?;
        if task.terminal_delivered.load(Ordering::Relaxed) {
            *slot = None;
            return None;
        }
        let result = task.poll()?;
        *slot = None;
        Some(result)
    }
    /// Take the newest unread progress value. Intermediate updates can be skipped.
    /// In `App::wake`, check [`Task::take`] first. A cancellation request does
    /// not invalidate a result the worker has already committed.
    ///
    /// ```no_run
    /// use lutin_android_bridge::task::Task;
    /// struct Model { job: Option<Task<String, u8>>, status: String }
    /// impl Model {
    ///     fn update(&mut self) {
    ///         if let Some(result) = Task::take(&mut self.job) {
    ///             self.status = result.unwrap_or_else(|lost| lost.to_string());
    ///         } else if let Some(percent) = self.job.as_ref()
    ///             .filter(|job| !job.cancel_requested()).and_then(Task::progress)
    ///         {
    ///             self.status = format!("{percent}%");
    ///         }
    ///     }
    /// }
    /// ```
    pub fn progress(&self) -> Option<P> {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}
impl<T, P> Task<T, P> {
    /// Request cancellation. Progress stops waking the UI, but completion
    /// still wakes it: an operation may already have committed successfully.
    /// Drop the task instead if the result is no longer needed.
    pub fn cancel(&self) {
        self.control.canceled.store(true, Ordering::Release);
    }
    /// Whether cancellation was requested, not whether it succeeded.
    pub fn cancel_requested(&self) -> bool {
        self.control.canceled.load(Ordering::Acquire)
    }
}
impl<T, P> Drop for Task<T, P> {
    fn drop(&mut self) {
        self.control.detached.store(true, Ordering::Release);
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn counting() -> (Waker, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let waker = Waker::new(Box::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            true
        }));
        (waker, count)
    }
    fn until<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(value) = ready() {
                return value;
            }
            assert!(Instant::now() < end, "timed out");
            std::thread::yield_now();
        }
    }

    #[test]
    fn late_completion_notifies_the_current_ui_without_retaining_it() {
        let watch = UiWatch::new();
        let (old, stopped) = counting();
        watch.watch(&old);
        watch.wake();
        old.begin_delivery();
        let (current, finished) = counting();
        watch.watch(&current);
        watch.wake();
        assert_eq!(stopped.load(Ordering::SeqCst), 1);
        assert_eq!(finished.load(Ordering::SeqCst), 1);
        current.begin_delivery();
        drop(current);
        watch.wake();
        assert_eq!(finished.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn wakes_merge_until_delivery_and_none_is_lost() {
        let (waker, count) = counting();
        waker.wake();
        waker.wake();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        waker.begin_delivery();
        waker.wake();
        assert_eq!(count.load(Ordering::SeqCst), 2);
        // A failed post must not leave the waker stuck.
        let dead = Waker::disconnected();
        dead.wake();
        assert!(!dead.0.pending.load(Ordering::SeqCst));
    }

    #[test]
    fn result_or_panic_is_visible_when_the_ui_is_woken() {
        let (waker, count) = counting();
        let mut slot = Some(Task::<_, u8>::spawn(waker.clone(), |_| 7).unwrap());
        until(|| (count.load(Ordering::SeqCst) == 1).then_some(()));
        assert_eq!(Task::take(&mut slot), Some(Ok(7)));
        assert!(slot.is_none());

        waker.begin_delivery();
        let task = Task::<u8>::spawn(waker, |_| panic!("expected by this test")).unwrap();
        until(|| (count.load(Ordering::SeqCst) == 2).then_some(()));
        assert_eq!(task.poll(), Some(Err(TaskLost)));
    }

    #[test]
    fn terminal_poll_never_confuses_consumed_success_with_lost_worker() {
        fn mailbox() -> (mpsc::SyncSender<u8>, Task<u8>) {
            let (send, result) = mpsc::sync_channel(1);
            (send, Task {
                control: Arc::new(Control::default()),
                progress: Arc::new(Mutex::new(None)),
                result,
                terminal_delivered: AtomicBool::new(false),
            })
        }
        let (send, task) = mailbox();
        assert_eq!(task.poll(), None);
        send.send(7).unwrap();
        drop(send);
        assert_eq!(task.poll(), Some(Ok(7)));
        assert_eq!(task.poll(), None);
        assert_eq!(task.poll(), None);
        let mut consumed = Some(task);
        assert_eq!(Task::take(&mut consumed), None);
        assert!(consumed.is_none());

        let (send, lost) = mailbox();
        assert_eq!(lost.poll(), None);
        drop(send);
        assert_eq!(lost.poll(), Some(Err(TaskLost)));
        assert_eq!(lost.poll(), None);
        assert_eq!(lost.poll(), None);

        let (send, task) = mailbox();
        send.send(9).unwrap();
        drop(send);
        let mut slot = Some(task);
        assert_eq!(Task::take(&mut slot), Some(Ok(9)));
        assert!(slot.is_none());
    }

    #[test]
    fn replaced_progress_drops_after_unlock_without_changing_cancellation() {
        struct Progress(Option<Box<dyn FnOnce() + Send>>);
        impl Drop for Progress {
            fn drop(&mut self) {
                if let Some(check) = self.0.take() {
                    check();
                }
            }
        }

        for cancel_during_drop in [false, true] {
            let (waker, posts) = counting();
            let progress = Arc::new(Mutex::new(None::<Progress>));
            let control = Arc::new(Control::default());
            let context = TaskContext {
                control: control.clone(),
                progress: progress.clone(),
                waker: waker.clone(),
            };
            let weak = Arc::downgrade(&progress);
            let seen = Arc::new(Mutex::new(None));
            let during_drop = seen.clone();
            let drop_posts = posts.clone();
            context.progress(Progress(Some(Box::new(move || {
                let unlocked = weak.upgrade().unwrap().try_lock().is_ok();
                *during_drop.lock().unwrap() =
                    Some((unlocked, drop_posts.load(Ordering::SeqCst)));
                if cancel_during_drop {
                    control.canceled.store(true, Ordering::Release);
                }
            }))));
            waker.begin_delivery();
            context.progress(Progress(None));
            assert_eq!(*seen.lock().unwrap(), Some((true, 1)));
            assert_eq!(posts.load(Ordering::SeqCst), if cancel_during_drop { 1 } else { 2 });
            assert!(progress.lock().unwrap().is_some());
        }
    }

    #[test]
    fn explicit_cancel_still_reports_the_final_result() {
        let (waker, count) = counting();
        let (finish, wait) = mpsc::channel();
        let task = Task::<_, u8>::spawn(waker, move |ctx| {
            wait.recv().unwrap();
            assert!(ctx.canceled());
            ctx.progress(1);
            "already saved"
        })
        .unwrap();
        task.cancel();
        assert!(task.cancel_requested());
        finish.send(()).unwrap();
        until(|| (count.load(Ordering::SeqCst) == 1).then_some(()));
        assert_eq!(task.poll(), Some(Ok("already saved")));
    }

    #[test]
    fn dropping_cancels_without_waking() {
        let (waker, count) = counting();
        let (left, stopped) = mpsc::channel();
        let task = Task::<(), ()>::spawn(waker, move |ctx| {
            while !ctx.canceled() {
                std::thread::yield_now();
            }
            left.send(()).unwrap();
        })
        .unwrap();
        drop(task);
        stopped.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(count.load(Ordering::SeqCst), 0);
    }
}
