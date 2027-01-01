//! App-private nonblocking readiness channel. Bytes are hints, never a frame count.
use std::{
    io::{self, Read},
    net::Shutdown,
    sync::{Arc, atomic::{AtomicUsize, Ordering}},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageReadinessEvent {
    Idle,
    Ready,
    Closed,
}
const MODE_MASK: usize = 3;
const IDLE: usize = 0;
const PUBLISHING: usize = 1;
const ARMED: usize = 2;
const DRAINING: usize = 3;
const DISABLED: usize = usize::MAX;

// The image callback thread writes after the app may have dropped the
// receiver. Never let that raise SIGPIPE, whatever the thread's signal mask.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn send_wake(stream: &UnixStream) -> io::Result<usize> {
    use std::os::fd::AsRawFd;
    const MSG_DONTWAIT: i32 = 0x40;
    const MSG_NOSIGNAL: i32 = 0x4000;
    unsafe extern "C" {
        // Same signature as the other declarations in this crate.
        fn send(fd: i32, data: *const core::ffi::c_void, size: usize, flags: i32) -> isize;
    }
    let byte = 1u8;
    // SAFETY: the descriptor is owned by `stream` for the whole call and the
    // buffer is one readable byte.
    let sent = unsafe { send(stream.as_raw_fd(), (&raw const byte).cast(), 1, MSG_NOSIGNAL | MSG_DONTWAIT) };
    if sent < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(sent as usize)
    }
}

// Host unit tests on other Unix systems only (the module is Android-only
// otherwise); Rust test binaries already ignore SIGPIPE.
#[cfg(not(any(target_os = "android", target_os = "linux")))]
fn send_wake(mut stream: &UnixStream) -> io::Result<usize> {
    use std::io::Write;
    stream.write(&[1])
}

/// Read side of the app-owned image-reader readiness channel. A ready event
/// advises the app to try acquiring; it is not a transfer of image ownership.
pub struct ImageReadiness {
    stream: UnixStream,
    pending: Arc<AtomicUsize>,
}
pub(super) struct ImageReadyPublisher {
    stream: UnixStream,
    pending: Arc<AtomicUsize>,
}

pub(super) fn channel() -> io::Result<(ImageReadyPublisher, ImageReadiness)> {
    let (sender, receiver) = UnixStream::pair()?;
    sender.set_nonblocking(true)?;
    receiver.set_nonblocking(true)?;
    let pending = Arc::new(AtomicUsize::new(IDLE));
    Ok((ImageReadyPublisher { stream: sender, pending: Arc::clone(&pending) },
        ImageReadiness { stream: receiver, pending }))
}
impl ImageReadyPublisher {
    pub(super) fn notify(&self) {
        self.notify_with(|| send_wake(&self.stream));
    }

    fn notify_with(&self, mut send: impl FnMut() -> io::Result<usize>) {
        // Only a successfully armed wake of the current drain generation
        // can suppress another write. A concurrent publisher or drain
        // always writes; neither can borrow an unconfirmed notification.
        let state = self.pending.load(Ordering::Acquire);
        let claim = match state & MODE_MASK {
            ARMED => {
                if self.pending.compare_exchange(state, state, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    return;
                }
                None
            },
            IDLE => self.pending.compare_exchange(state, state | PUBLISHING, Ordering::AcqRel, Ordering::Acquire)
                .ok().map(|_| state | PUBLISHING),
            _ => None,
        };
        let mut sent = false;
        for _ in 0..2 {
            match send() {
                Ok(1) => { sent = true; break; }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => { sent = true; break; }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                _ => break,
            }
        }
        if let Some(claim) = claim {
            let next = (claim & !MODE_MASK) | if sent { ARMED } else { IDLE };
            // The consumer may have drained our byte before the syscall
            // returned. Never arm a different generation with that byte.
            let _ = self.pending.compare_exchange(claim, next, Ordering::AcqRel, Ordering::Relaxed);
        }
    }
    pub(super) fn close(&self) {
        let _ = self.stream.shutdown(Shutdown::Write);
    }
}
impl ImageReadiness {
    /// Duplicate the receive FD for a Looper. Keep this typed owner to
    /// drain readiness; the duplicate has the same queue of wake bytes.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.stream.try_clone().map(Into::into)
    }

    /// Consume one bounded group of wake bytes; callbacks may coalesce.
    /// Keep acquiring as needed until the native queue reports no buffer:
    /// a Ready event is just a hint, not one image or one callback.
    pub fn drain(&mut self) -> io::Result<ImageReadinessEvent> {
        self.drain_with(|stream| stream.read(&mut [0u8; 64]))
    }

    fn drain_with(&mut self, read: impl FnOnce(&mut UnixStream) -> io::Result<usize>) -> io::Result<ImageReadinessEvent> {
        // Start a new generation before the read. A producer's delayed
        // syscall completion cannot arm a generation that consumed its byte.
        // Retire coalescing permanently if the generation ever exhausts.
        let advance = |state: usize| (state & !MODE_MASK).checked_add(MODE_MASK + 1)
            .map_or(DISABLED, |generation| generation | DRAINING);
        let previous = self.pending.try_update(Ordering::AcqRel, Ordering::Acquire, |state| Some(advance(state)))
            .expect("drain generation update cannot reject");
        let draining = advance(previous);
        let result = read(&mut self.stream);
        if draining != DISABLED {
            self.pending.store(draining & !MODE_MASK, Ordering::Release);
        }
        match result {
            Ok(0) => Ok(ImageReadinessEvent::Closed),
            Ok(_) => Ok(ImageReadinessEvent::Ready),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                Ok(ImageReadinessEvent::Idle)
            }
            Err(error) => Err(error),
        }
    }
}
impl AsFd for ImageReadiness {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn wake_bytes_coalesce_and_shutdown_remains_closed() {
        let (sender, mut ready) = channel().unwrap();
        let _duplicated = ready.try_clone_poll_fd().unwrap();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        sender.notify();
        sender.notify();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        sender.close();
        sender.notify();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Closed);
    }

    #[test]
    fn notifications_coalesce_until_drained_and_rearm_after_failed_write() {
        use std::cell::Cell;
        let (sender, mut ready) = channel().unwrap();
        let calls = Cell::new(0);
        let write = || {
            calls.set(calls.get() + 1);
            (&sender.stream).write(&[1])
        };
        for _ in 0..10_000 { sender.notify_with(write); }
        assert_eq!(calls.get(), 1);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        sender.notify_with(|| Err(io::ErrorKind::Interrupted.into()));
        sender.notify_with(write);
        assert_eq!(calls.get(), 2);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        sender.notify_with(|| Ok(0));
        sender.notify_with(write);
        assert_eq!(calls.get(), 3);
        sender.close();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Closed);
    }

    #[test]
    fn wake_claim_before_drain_does_not_lose_delayed_write() {
        use std::sync::Barrier;
        let (sender, mut ready) = channel().unwrap();
        let claimed = Barrier::new(2);
        let resume = Barrier::new(2);
        std::thread::scope(|scope| {
            let work = scope.spawn(|| sender.notify_with(|| {
                claimed.wait();
                resume.wait();
                (&sender.stream).write(&[1])
            }));
            claimed.wait();
            // A claimed wake is still in flight. The receiver may poll
            // Idle, but the write must arrive after this read returns.
            let first = ready.drain();
            sender.notify();
            resume.wait();
            work.join().unwrap();
            assert_eq!(first.unwrap(), ImageReadinessEvent::Idle);
            assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
            assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        });
    }

    #[test]
    fn callbacks_on_both_sides_of_the_read_remain_wakeable() {
        let (sender, mut ready) = channel().unwrap();
        sender.notify();
        // Callback before the actual read: its byte may be consumed now.
        assert_eq!(ready.drain_with(|stream| {
            sender.notify();
            stream.read(&mut [0; 64])
        }).unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        sender.notify();
        // Callback after the actual read but before returning: it must
        // leave a second wake even though the reader was still draining.
        assert_eq!(ready.drain_with(|stream| {
            let result = stream.read(&mut [0; 64]);
            sender.notify();
            result
        }).unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        sender.notify();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
    }

    #[test]
    fn delayed_completion_never_arms_a_consumed_or_exhausted_generation() {
        let (sender, mut ready) = channel().unwrap();
        // Simulate the write succeeding and then the consumer reading
        // before the writer publishes its successful return.
        sender.notify_with(|| {
            let result = (&sender.stream).write(&[1]);
            assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
            result
        });
        sender.notify();
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        ready.pending.store(usize::MAX & !MODE_MASK, Ordering::Relaxed);
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Idle);
        assert_eq!(ready.pending.load(Ordering::Relaxed), DISABLED);
        for _ in 0..2 {
            sender.notify();
            assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
            assert_eq!(ready.pending.load(Ordering::Relaxed), DISABLED);
        }
    }

    #[test]
    fn wake_after_receiver_drop_reports_broken_pipe_without_a_signal() {
        let (sender, ready) = channel().unwrap();
        drop(ready);
        let error = send_wake(&sender.stream).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        // A failed wake leaves the publisher usable and idle.
        sender.notify();
        assert_eq!(sender.pending.load(Ordering::Acquire) & MODE_MASK, IDLE);
    }

    #[test]
    fn publishing_is_bounded_with_no_consumer() {
        let (sender, mut ready) = channel().unwrap();
        for _ in 0..10_000 {
            sender.notify();
        }
        assert_eq!(ready.drain().unwrap(), ImageReadinessEvent::Ready);
        drop(ready);
        sender.notify();
        sender.close();
    }
}

#[cfg(test)]
mod interleaving_tests {
    use super::*;
    use std::io::Write;
    use std::{sync::mpsc, time::Duration};
    #[test]
    fn concurrent_publisher_is_not_suppressed_before_first_send_succeeds() {
        let (sender, mut ready) = channel().unwrap();
        let mut attempts=0;
        sender.notify_with(|| {
            attempts+=1;
            if attempts==1 { sender.notify(); }
            Err(io::ErrorKind::Interrupted.into())
        });
        assert_eq!(attempts,2);
        assert_eq!(ready.drain().unwrap(),ImageReadinessEvent::Ready);
        sender.notify();
        assert_eq!(ready.drain().unwrap(),ImageReadinessEvent::Ready);
    }
    #[test]
    fn older_publisher_cannot_complete_new_inflight_generation() {
        let (sender, mut ready) = channel().unwrap();
        let (a_written, a_observed) = mpsc::channel();
        let (a_resume, a_wait) = mpsc::channel();
        let (b_claimed, b_observed) = mpsc::channel();
        let (b_resume, b_wait) = mpsc::channel();
        let timeout = Duration::from_secs(5);
        std::thread::scope(|scope| {
            let sender = &sender;
            let a = scope.spawn(move || sender.notify_with(|| {
                let result = (&sender.stream).write(&[1]);
                a_written.send(()).unwrap();
                a_wait.recv_timeout(timeout).unwrap();
                result
            }));
            a_observed.recv_timeout(timeout).unwrap();
            let first = ready.drain();
            let b = scope.spawn(move || sender.notify_with(|| {
                b_claimed.send(()).unwrap();
                b_wait.recv_timeout(timeout).unwrap();
                Err(io::ErrorKind::BrokenPipe.into())
            }));
            b_observed.recv_timeout(timeout).unwrap();
            a_resume.send(()).unwrap();
            a.join().unwrap();
            let before = sender.pending.load(Ordering::Acquire) & MODE_MASK;
            // B is still in flight and will fail. C must not suppress.
            sender.notify();
            b_resume.send(()).unwrap();
            b.join().unwrap();
            assert_eq!(first.unwrap(),ImageReadinessEvent::Ready);
            assert_eq!(before,PUBLISHING);
            assert_eq!(ready.drain().unwrap(),ImageReadinessEvent::Ready);
            assert_eq!(ready.drain().unwrap(),ImageReadinessEvent::Idle);
        });
    }
    #[test]
    fn actual_socket_backpressure_never_suppresses_after_drain() {
        let (sender,mut ready)=channel().unwrap();
        let mut count=0;
        // Fill the real private socket without affecting wake state.
        loop {
            match (&sender.stream).write(&[1]) {
               Ok(1)=>{count+=1;assert!(count<1000000);},
               Err(e) if e.kind()==io::ErrorKind::WouldBlock=>break,
               other=>panic!("unexpected write {other:?}")
            }
        }
        sender.notify();
        assert_eq!(sender.pending.load(Ordering::Acquire)&MODE_MASK,ARMED);
        let mut drains=0;
        while ready.drain().unwrap()==ImageReadinessEvent::Ready {
            drains+=1;assert!(drains<1000000);
        }
        sender.notify();
        assert_eq!(ready.drain().unwrap(),ImageReadinessEvent::Ready);
        sender.close();
        assert_eq!(ready.drain().unwrap(),ImageReadinessEvent::Closed);
    }
}
