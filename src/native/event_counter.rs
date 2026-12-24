//! App-owned Linux/Android eventfd counter. No Java or replacement Looper.
use core::num::NonZeroU64;
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

const EFD_SEMAPHORE: i32 = 1;
const EFD_NONBLOCK: i32 = 0x800;
const EFD_CLOEXEC: i32 = 0x80000;
#[link(name = "c")]
unsafe extern "C" {
    fn eventfd(initial_value: u32, flags: i32) -> i32;
    fn eventfd_read(fd: i32, value: *mut u64) -> i32;
    fn eventfd_write(fd: i32, value: u64) -> i32;
}

/// Result of one nonblocking addition to the app's native counter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventNotify {
    Added,
    /// This addition would exceed the kernel counter's limit. Nothing was added.
    CounterFull,
}

/// One app-owned consumer for a coalescing kernel counter.
/// No worker thread or callback is created by opening it.
pub struct NativeEventCounter(OwnedFd);

/// One app-owned permit reader for a pollable eventfd semaphore.
/// Successful reads claim one permit; other permits remain ready.
pub struct NativeEventSemaphore(OwnedFd);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativePermitWait {
    Acquired,
    Cancelled,
    TimedOut,
}

/// Result of waiting on a coalescing app-owned eventfd.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCounterWait {
    Count(NonZeroU64),
    Cancelled,
    TimedOut,
}

/// Readiness from one observation of independent coalescing eventfds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCounterGroupWait {
    /// Bit n is set when input n was observed ready. Nothing was drained.
    Ready(core::num::NonZeroU8),
    Cancelled,
    TimedOut,
}

/// An independently owned producer for the same counter. Can move to a
/// different Rust thread and never blocks on a full counter.
pub struct NativeEventSender(OwnedFd);

fn open_eventfd(initial: u32, mode: i32) -> io::Result<OwnedFd> {
    // SAFETY: exact Bionic/Linux prototype and private fixed public flags.
    let fd = unsafe { eventfd(initial, EFD_NONBLOCK | EFD_CLOEXEC | mode) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful eventfd transfers a new owned descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

impl NativeEventCounter {
    /// Create an empty, nonblocking counter with close-on-exec set atomically.
    pub fn new() -> io::Result<Self> {
        open_eventfd(0, 0).map(Self)
    }

    /// Wait for any of one to eight distinct app counters. A ready result
    /// reports every input ready in the same native poll observation.
    /// Cancellation takes priority and does not consume work or itself.
    /// Neither successful readiness nor timeout consumes any counter.
    /// Call `try_take` on the counters you wish to drain, in your own order.
    pub fn wait_any_cancellable(
        inputs: &[&NativeEventCounter],
        timeout: std::time::Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<NativeCounterGroupWait> {
        use super::fence_wait::{
            read_many_or_cancel_once, wait_until_ready, CancellableGroupReadiness, MAX_POLL_READ_GROUP,
        };
        use std::time::Instant;
        const _: () = assert!(MAX_POLL_READ_GROUP <= u8::BITS as usize);
        if !(1..=MAX_POLL_READ_GROUP).contains(&inputs.len()) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "eventfd group size out of bounds"));
        }
        let mut descriptors = [None; MAX_POLL_READ_GROUP];
        for (index, &counter) in inputs.iter().enumerate() {
            if core::ptr::eq(counter, cancellation)
                || inputs[..index].iter().any(|&other| core::ptr::eq(counter, other))
            {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "eventfd group aliases an input"));
            }
            descriptors[index] = Some(counter.borrowed_poll_fd());
        }
        let mut outcome = NativeCounterGroupWait::TimedOut;
        wait_until_ready(timeout, Instant::now, |millis| {
            outcome = match read_many_or_cancel_once(
                &descriptors[..inputs.len()], cancellation.borrowed_poll_fd(), millis,
            )? {
                CancellableGroupReadiness::Cancelled => NativeCounterGroupWait::Cancelled,
                CancellableGroupReadiness::Ready(0) => return Ok(false),
                CancellableGroupReadiness::Ready(bits) => {
                    let ready = u8::try_from(bits).ok().and_then(core::num::NonZeroU8::new)
                        .ok_or_else(|| io::Error::other("eventfd group returned an invalid mask"))?;
                    NativeCounterGroupWait::Ready(ready)
                }
            };
            Ok(true)
        })?;
        Ok(outcome)
    }

    /// Check readiness once without waiting or draining the counter.
    /// An independent producer can notify immediately after this observation.
    pub fn is_pending(&self) -> io::Result<bool> {
        loop {
            match super::fence_wait::counter_pending_once(self.borrowed_poll_fd()) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => return result,
            }
        }
    }

    /// Duplicate only for poll registration; consume via the owning counter.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.0.try_clone()
    }

    pub(super) fn borrowed_poll_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }

    pub fn sender(&self) -> io::Result<NativeEventSender> {
        self.0.try_clone().map(NativeEventSender)
    }

    /// Drain the accumulated count in one native read. None means empty.
    /// Dropping all senders does not generate EOF; use a separate shutdown signal.
    pub fn try_take(&mut self) -> io::Result<Option<NonZeroU64>> {
        read_count(&self.0)
    }

    /// Wait on a worker, then drain the accumulated count in one read.
    /// If cancellation and work are both ready in the same observation,
    /// neither is consumed. Drain the separate cancellation counter before
    /// resuming. A cancellation arriving after work was observed may affect
    /// the next wait instead. Zero timeout checks readiness without blocking.
    pub fn wait_take_cancellable(
        &mut self,
        timeout: std::time::Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<NativeCounterWait> {
        wait_eventfd(&self.0, timeout, cancellation)
    }
}

impl NativeEventSemaphore {
    /// Create a nonblocking native semaphore with an initial permit count.
    /// Process shutdown and worker payload ownership are separate concerns;
    /// use ordinary Rust synchronization for the data associated with permits.
    pub fn new(initial_permits: u32) -> io::Result<Self> {
        open_eventfd(initial_permits, EFD_SEMAPHORE).map(Self)
    }

    /// Duplicate only for poll registration; acquire via the owning reader.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.0.try_clone()
    }

    /// A producer can release one or more permits with `notify`.
    pub fn sender(&self) -> io::Result<NativeEventSender> {
        self.0.try_clone().map(NativeEventSender)
    }

    /// Claim exactly one permit without blocking. False means none remain.
    /// Dropping all producers is not an EOF signal.
    pub fn try_acquire(&mut self) -> io::Result<bool> {
        match read_count(&self.0)? {
            None => Ok(false),
            Some(count) if count.get() == 1 => Ok(true),
            Some(_) => Err(io::Error::other("eventfd semaphore returned more than one permit")),
        }
    }

    /// Wait for and claim one permit on an app worker. If both descriptors
    /// are ready in the same observation, cancellation wins and consumes
    /// neither signal. The caller explicitly drains the cancellation counter
    /// before resuming. Cancellation arriving after a permit was observed
    /// ready may instead affect the next wait.
    pub fn wait_acquire_cancellable(
        &mut self,
        timeout: std::time::Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<NativePermitWait> {
        match wait_eventfd(&self.0, timeout, cancellation)? {
            NativeCounterWait::Count(count) if count == NonZeroU64::MIN => Ok(NativePermitWait::Acquired),
            NativeCounterWait::Count(_) => Err(io::Error::other("eventfd semaphore returned more than one permit")),
            NativeCounterWait::Cancelled => Ok(NativePermitWait::Cancelled),
            NativeCounterWait::TimedOut => Ok(NativePermitWait::TimedOut),
        }
    }
}

fn wait_eventfd(
    descriptor: &OwnedFd,
    timeout: std::time::Duration,
    cancellation: &NativeEventCounter,
) -> io::Result<NativeCounterWait> {
    use super::fence_wait::{read_or_cancel_once, wait_until_ready, CancellableReadiness};
    use std::time::Instant;

    let mut outcome = NativeCounterWait::TimedOut;
    let cancel_fd = cancellation.borrowed_poll_fd();
    wait_until_ready(timeout, Instant::now, |millis| {
        outcome = match read_or_cancel_once(descriptor.as_fd(), cancel_fd, millis)? {
            CancellableReadiness::Cancelled => NativeCounterWait::Cancelled,
            CancellableReadiness::Ready => match read_count(descriptor)? {
                Some(count) => NativeCounterWait::Count(count),
                None => return Ok(false),
            },
            _ => return Ok(false),
        };
        Ok(true)
    })?;
    Ok(outcome)
}

fn read_count(fd: &OwnedFd) -> io::Result<Option<NonZeroU64>> {
    let mut value = 0;
    // SAFETY: owned live fd, initialized writable eventfd_t slot.
    if unsafe { eventfd_read(fd.as_raw_fd(), &mut value) } == 0 {
        return NonZeroU64::new(value)
            .map(Some)
            .ok_or_else(|| io::Error::other("eventfd returned an empty count"));
    }
    let err = io::Error::last_os_error();
    if err.kind() == io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(err)
    }
}

impl NativeEventSender {
    pub fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }

    /// Add an exact positive count. One nonblocking native operation: an
    /// interrupted write is returned as an error, not silently retried.
    pub fn notify(&self, count: NonZeroU64) -> io::Result<EventNotify> {
        if count.get() == u64::MAX {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "reserved eventfd value",
            ));
        }
        // SAFETY: the owned descriptor is a live counter and the value is valid.
        if unsafe { eventfd_write(self.0.as_raw_fd(), count.get()) } == 0 {
            return Ok(EventNotify::Added);
        }
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::WouldBlock {
            Ok(EventNotify::CounterFull)
        } else {
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(n: u64) -> NonZeroU64 {
        NonZeroU64::new(n).unwrap()
    }

    #[test]
    fn actual_kernel_counter_batches_two_workers_and_drains_once() {
        let mut counter = NativeEventCounter::new().unwrap();
        assert!(counter.try_take().unwrap().is_none());
        let tx = counter.sender().unwrap();
        let tx2 = tx.try_clone().unwrap();
        let workers = [(tx, 3), (tx2, 4)].map(|(tx, n)| {
            std::thread::spawn(move || {
                for _ in 0..100 {
                    assert_eq!(tx.notify(count(n)).unwrap(), EventNotify::Added);
                }
            })
        });
        for worker in workers {
            worker.join().unwrap();
        }
        assert_eq!(counter.try_take().unwrap(), Some(count(700)));
        assert_eq!(counter.try_take().unwrap(), None);
    }

    #[test]
    fn semaphore_claims_one_permit_at_a_time_and_does_not_affect_another_counter() {
        let mut semaphore = NativeEventSemaphore::new(2).unwrap();
        let mut independent = NativeEventCounter::new().unwrap();
        let sender = semaphore.sender().unwrap();
        assert!(semaphore.try_acquire().unwrap());
        assert_eq!(sender.notify(count(2)).unwrap(), EventNotify::Added);
        assert_eq!(independent.try_take().unwrap(), None);
        drop(sender);
        for _ in 0..3 {
            assert!(semaphore.try_acquire().unwrap());
        }
        assert!(!semaphore.try_acquire().unwrap());
        assert!(!semaphore.try_acquire().unwrap());
    }

    #[test]
    fn pending_snapshot_does_not_drain_eventfd() {
        let mut counter = NativeEventCounter::new().unwrap();
        assert!(!counter.is_pending().unwrap());
        let count = NonZeroU64::new(7).unwrap();
        counter.sender().unwrap().notify(count).unwrap();
        assert!(counter.is_pending().unwrap());
        assert!(counter.is_pending().unwrap());
        assert_eq!(counter.try_take().unwrap(), Some(count));
        assert!(!counter.is_pending().unwrap());
    }

    #[test]
    fn cancellation_wins_without_claiming_any_waiting_permits() {
        use std::time::Duration;
        let mut semaphore = NativeEventSemaphore::new(2).unwrap();
        let mut cancel = NativeEventCounter::new().unwrap();
        assert_eq!(cancel.sender().unwrap().notify(count(1)).unwrap(), EventNotify::Added);
        assert_eq!(semaphore.wait_acquire_cancellable(Duration::ZERO, &cancel).unwrap(), NativePermitWait::Cancelled);
        assert_eq!(semaphore.wait_acquire_cancellable(Duration::ZERO, &cancel).unwrap(), NativePermitWait::Cancelled);
        assert_eq!(cancel.try_take().unwrap(), Some(count(1)));
        for _ in 0..2 {
            assert_eq!(semaphore.wait_acquire_cancellable(Duration::ZERO, &cancel).unwrap(), NativePermitWait::Acquired);
        }
        assert_eq!(semaphore.wait_acquire_cancellable(Duration::ZERO, &cancel).unwrap(), NativePermitWait::TimedOut);
    }

    #[test]
    fn cancelled_coalesced_wait_preserves_later_batches_and_times_out() {
        use std::time::Duration;
        let mut work = NativeEventCounter::new().unwrap();
        let tx = work.sender().unwrap();
        let mut cancel = NativeEventCounter::new().unwrap();
        assert_eq!(tx.notify(count(7)).unwrap(), EventNotify::Added);
        assert_eq!(cancel.sender().unwrap().notify(count(3)).unwrap(), EventNotify::Added);
        for _ in 0..2 {
            assert_eq!(work.wait_take_cancellable(Duration::ZERO, &cancel).unwrap(), NativeCounterWait::Cancelled);
        }
        assert_eq!(tx.notify(count(2)).unwrap(), EventNotify::Added);
        assert_eq!(cancel.try_take().unwrap(), Some(count(3)));
        assert_eq!(work.wait_take_cancellable(Duration::ZERO, &cancel).unwrap(), NativeCounterWait::Count(count(9)));
        assert_eq!(work.wait_take_cancellable(Duration::ZERO, &cancel).unwrap(), NativeCounterWait::TimedOut);

        let producer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            tx.notify(count(21)).unwrap()
        });
        assert_eq!(work.wait_take_cancellable(Duration::from_secs(1), &cancel).unwrap(), NativeCounterWait::Count(count(21)));
        assert_eq!(producer.join().unwrap(), EventNotify::Added);
        assert_eq!(work.try_take().unwrap(), None);
    }

    #[test]
    fn cancellable_group_preserves_distinct_counts_and_rejects_aliases() {
        use std::time::Duration;
        let mut left = NativeEventCounter::new().unwrap();
        let mut right = NativeEventCounter::new().unwrap();
        let mut cancel = NativeEventCounter::new().unwrap();
        let inputs = [&left, &right];
        let ready = |bits| NativeCounterGroupWait::Ready(core::num::NonZeroU8::new(bits).unwrap());
        assert_eq!(NativeEventCounter::wait_any_cancellable(&inputs, Duration::ZERO, &cancel).unwrap(), NativeCounterGroupWait::TimedOut);
        for invalid in [&[][..], &[&left, &left][..], &[&left, &cancel][..], &[&left; 9][..]] {
            assert_eq!(NativeEventCounter::wait_any_cancellable(invalid, Duration::ZERO, &cancel).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(right.sender().unwrap().notify(count(11)).unwrap(), EventNotify::Added);
        assert_eq!(NativeEventCounter::wait_any_cancellable(&inputs, Duration::ZERO, &cancel).unwrap(), ready(0b10));
        assert_eq!(left.sender().unwrap().notify(count(5)).unwrap(), EventNotify::Added);
        assert_eq!(cancel.sender().unwrap().notify(count(2)).unwrap(), EventNotify::Added);
        assert_eq!(NativeEventCounter::wait_any_cancellable(&inputs, Duration::ZERO, &cancel).unwrap(), NativeCounterGroupWait::Cancelled);
        assert_eq!(cancel.try_take().unwrap(), Some(count(2)));
        for _ in 0..2 {
            assert_eq!(NativeEventCounter::wait_any_cancellable(&inputs, Duration::ZERO, &cancel).unwrap(), ready(0b11));
        }
        assert_eq!(left.try_take().unwrap(), Some(count(5)));
        assert_eq!(NativeEventCounter::wait_any_cancellable(&[&left, &right], Duration::ZERO, &cancel).unwrap(), ready(0b10));
        assert_eq!(right.try_take().unwrap(), Some(count(11)));
    }

    #[test]
    fn event_group_reports_eighth_slot_without_lower_bits() {
        use std::time::Duration;
        let owned: [NativeEventCounter; 8] = core::array::from_fn(|_| NativeEventCounter::new().unwrap());
        let refs: [&NativeEventCounter; 8] = core::array::from_fn(|i| &owned[i]);
        let cancel = NativeEventCounter::new().unwrap();
        assert_eq!(owned[7].sender().unwrap().notify(count(3)).unwrap(), EventNotify::Added);
        assert!(matches!(
            NativeEventCounter::wait_any_cancellable(&refs, Duration::ZERO, &cancel).unwrap(),
            NativeCounterGroupWait::Ready(bits) if bits.get() == 0x80
        ));
    }

    #[test]
    fn reserved_input_and_counter_backpressure_have_no_side_effect() {
        let mut counter = NativeEventCounter::new().unwrap();
        let tx = counter.sender().unwrap();
        assert_eq!(
            tx.notify(count(u64::MAX)).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(counter.try_take().unwrap(), None);
        assert_eq!(tx.notify(count(u64::MAX - 1)).unwrap(), EventNotify::Added);
        assert_eq!(tx.notify(count(1)).unwrap(), EventNotify::CounterFull);
        assert_eq!(counter.try_take().unwrap(), Some(count(u64::MAX - 1)));
        assert_eq!(tx.notify(count(1)).unwrap(), EventNotify::Added);
        assert_eq!(counter.try_take().unwrap(), Some(count(1)));
    }
}
