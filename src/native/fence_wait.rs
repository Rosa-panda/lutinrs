//! Monotonic bounded poll loop, including interruption without extending wait.
use std::{
    io,
    time::{Duration, Instant},
};

#[cfg(any(target_os = "android", test))]
pub(super) fn first_ready_in_mask(mask: u16) -> Option<usize> {
    (mask != 0).then_some(mask.trailing_zeros() as usize)
}

pub(super) fn poll_millis(remaining: Duration) -> i32 {
    // poll's signed millisecond ceiling can be checked in seconds
    // first. The remaining whole seconds and ceil fractional millisecond
    // fit u32, including at the exact i32 boundary.
    const MAX: u32 = i32::MAX as u32;
    let seconds = remaining.as_secs();
    if seconds > u64::from(MAX / 1_000) {
        return i32::MAX;
    }
    let millis = seconds as u32 * 1_000 + remaining.subsec_nanos().div_ceil(1_000_000);
    millis.min(MAX) as i32
}

pub(super) fn wait_until_ready(
    timeout: Duration,
    now: impl Fn() -> Instant,
    mut poll: impl FnMut(i32) -> io::Result<bool>,
) -> io::Result<bool> {
    let start = now();
    let deadline = start.checked_add(timeout).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "native descriptor wait deadline out of range",
        )
    })?;
    let mut current = start;
    loop {
        match poll(poll_millis(deadline.saturating_duration_since(current))) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        current = now();
        if current >= deadline {
            return Ok(false);
        }
    }
}

#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod owned_read_poll {
    use std::{
        io,
        os::fd::{AsRawFd, BorrowedFd},
    };

    // Bionic uses unsigned int for nfds_t. glibc on the Linux host
    // uses unsigned long, including when this fixture runs on LP64.
    #[cfg(target_os = "android")]
    type Nfds = u32;
    #[cfg(target_os = "linux")]
    type Nfds = core::ffi::c_ulong;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    #[link(name = "c")]
    unsafe extern "C" {
        fn poll(descriptors: *mut PollFd, count: Nfds, timeout_ms: i32) -> i32;
    }

    const POLLIN: i16 = 1;
    const POLLOUT: i16 = 4;
    const POLLERR: i16 = 8;
    const POLLHUP: i16 = 16;
    const POLLNVAL: i16 = 32;

    fn readable(fd: BorrowedFd<'_>) -> PollFd {
        PollFd {
            fd: fd.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        }
    }

    fn poll_live(descriptors: &mut [PollFd], timeout_ms: i32) -> io::Result<()> {
        // SAFETY: private callers supply fixed bounded writable arrays.
        // Each entry is a borrowed live FD or poll's ignored negative fd.
        let result = unsafe {
            poll(
                descriptors.as_mut_ptr(),
                descriptors.len() as Nfds,
                timeout_ms,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        if descriptors.iter().any(|fd| fd.revents & POLLNVAL != 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid native descriptor",
            ));
        }
        Ok(())
    }

    fn read_or_terminal(events: i16) -> io::Result<bool> {
        if events == 0 {
            Ok(false)
        } else if events & (POLLIN | POLLERR | POLLHUP) != 0 {
            Ok(true)
        } else {
            Err(io::Error::other("unexpected native descriptor readiness"))
        }
    }

    pub(in crate::native) fn read_or_terminal_once(
        fd: BorrowedFd<'_>,
        timeout_ms: i32,
    ) -> io::Result<bool> {
        let mut descriptor = [readable(fd)];
        poll_live(&mut descriptor, timeout_ms)?;
        read_or_terminal(descriptor[0].revents)
    }

    pub(in crate::native) fn counter_pending_once(fd: BorrowedFd<'_>) -> io::Result<bool> {
        let mut descriptor = [readable(fd)];
        poll_live(&mut descriptor, 0)?;
        match descriptor[0].revents {
            0 => Ok(false),
            POLLIN => Ok(true),
            _ => Err(io::Error::other("unexpected eventfd readiness")),
        }
    }

    pub(in crate::native) enum CancellableReadiness {
        Pending,
        Ready,
        Cancelled,
    }

    pub(in crate::native) fn read_or_cancel_once(
        fd: BorrowedFd<'_>, cancellation: BorrowedFd<'_>, timeout_ms: i32,
    ) -> io::Result<CancellableReadiness> {
        ready_or_cancel_once(fd, POLLIN, cancellation, timeout_ms).map(|(ready, _)| ready)
    }

    /// Like `read_or_cancel_once`, but also reports whether a ready
    /// descriptor carried POLLERR or POLLHUP. A socket whose extended-error
    /// queue is non-empty keeps reporting POLLERR while ordinary receives
    /// return EAGAIN, so callers that loop on readiness must not treat that
    /// state as "keep waiting".
    #[cfg(feature = "socket-io")]
    pub(in crate::native) fn read_or_cancel_flagged_once(
        fd: BorrowedFd<'_>, cancellation: BorrowedFd<'_>, timeout_ms: i32,
    ) -> io::Result<(CancellableReadiness, bool)> {
        ready_or_cancel_once(fd, POLLIN, cancellation, timeout_ms)
    }

    pub(in crate::native) fn write_or_cancel_once(
        fd: BorrowedFd<'_>, cancellation: BorrowedFd<'_>, timeout_ms: i32,
    ) -> io::Result<(CancellableReadiness, bool)> {
        ready_or_cancel_once(fd, POLLOUT, cancellation, timeout_ms)
    }

    fn ready_or_cancel_once(
        fd: BorrowedFd<'_>, interest: i16, cancellation: BorrowedFd<'_>, timeout_ms: i32,
    ) -> io::Result<(CancellableReadiness, bool)> {
        let input = PollFd { fd: fd.as_raw_fd(), events: interest, revents: 0 };
        let mut descriptors = [input, readable(cancellation)];
        poll_live(&mut descriptors, timeout_ms)?;
        match descriptors[1].revents {
            events if events & POLLIN != 0 => Ok((CancellableReadiness::Cancelled, false)),
            0 => match descriptors[0].revents {
                0 => Ok((CancellableReadiness::Pending, false)),
                e if e & (interest | POLLERR | POLLHUP) != 0 =>
                    Ok((CancellableReadiness::Ready, e & (POLLERR | POLLHUP) != 0)),
                _ => Err(io::Error::other("unexpected native descriptor readiness")),
            },
            _ => Err(io::Error::other(
                "unexpected cancellation eventfd readiness",
            )),
        }
    }
    pub(in crate::native) const MAX_POLL_READ_GROUP: usize = 8;

    /// Wait up to `timeout_ms` for any live slot to become readable or
    /// report an error/hang-up. Returns the ready mask (bit per slot); an
    /// empty mask is a timeout. `None` slots are ignored.
    #[cfg(feature = "socket-io")]
    pub(in crate::native) fn read_many_once(
        inputs: &[Option<BorrowedFd<'_>>],
        timeout_ms: i32,
    ) -> io::Result<u16> {
        if !(1..=MAX_POLL_READ_GROUP).contains(&inputs.len()) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "native poll group size out of bounds"));
        }
        let ignore = PollFd { fd: -1, events: 0, revents: 0 };
        let mut descriptors = [ignore; MAX_POLL_READ_GROUP];
        for (entry, fd) in descriptors.iter_mut().zip(inputs) {
            if let Some(fd) = fd {
                *entry = readable(*fd);
            }
        }
        poll_live(&mut descriptors[..inputs.len()], timeout_ms)?;
        let mut mask = 0_u16;
        for (index, descriptor) in descriptors[..inputs.len()].iter().enumerate() {
            if read_or_terminal(descriptor.revents)? {
                mask |= 1 << index;
            }
        }
        Ok(mask)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::native) enum CancellableGroupReadiness {
        Ready(u16),
        Cancelled,
    }

    pub(in crate::native) fn read_many_or_cancel_once(
        inputs: &[Option<BorrowedFd<'_>>],
        cancellation: BorrowedFd<'_>,
        timeout_ms: i32,
    ) -> io::Result<CancellableGroupReadiness> {
        if !(1..=MAX_POLL_READ_GROUP).contains(&inputs.len()) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "native poll group size out of bounds"));
        }
        let ignore = PollFd { fd: -1, events: 0, revents: 0 };
        let mut descriptors = [ignore; MAX_POLL_READ_GROUP + 1];
        descriptors[0] = readable(cancellation);
        for (entry, fd) in descriptors[1..].iter_mut().zip(inputs) {
            if let Some(fd) = fd {
                *entry = readable(*fd);
            }
        }
        poll_live(&mut descriptors[..=inputs.len()], timeout_ms)?;
        match descriptors[0].revents {
            events if events & POLLIN != 0 => return Ok(CancellableGroupReadiness::Cancelled),
            0 => {}
            _ => return Err(io::Error::other("unexpected cancellation eventfd readiness")),
        }
        let mut mask = 0_u16;
        for (index, descriptor) in descriptors[1..=inputs.len()].iter().enumerate() {
            if read_or_terminal(descriptor.revents)? {
                mask |= 1 << index;
            }
        }
        Ok(CancellableGroupReadiness::Ready(mask))
    }

}

#[cfg(all(feature = "socket-io", any(target_os = "android", all(test, target_os = "linux"))))]
pub(super) use owned_read_poll::{read_many_once, read_or_cancel_flagged_once};
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub(super) use owned_read_poll::{
    counter_pending_once, read_many_or_cancel_once, read_or_cancel_once,
    read_or_terminal_once, CancellableGroupReadiness,
    write_or_cancel_once, CancellableReadiness,
};
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub(super) use owned_read_poll::MAX_POLL_READ_GROUP;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[cfg(target_os = "linux")]
    #[test]
    fn group_poll_observes_only_live_slots_and_cancellation_wins() {
        use crate::native::NativeEventCounter;
        use std::num::NonZeroU64;
        let mut a = NativeEventCounter::new().unwrap();
        let b = NativeEventCounter::new().unwrap();
        let mut cancel = NativeEventCounter::new().unwrap();
        a.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
        b.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
        cancel.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
        assert_eq!(read_many_or_cancel_once(
            &[Some(a.borrowed_poll_fd()), None, Some(b.borrowed_poll_fd())], cancel.borrowed_poll_fd(), 0,
        ).unwrap(), CancellableGroupReadiness::Cancelled);
        assert_eq!(cancel.try_take().unwrap(), Some(NonZeroU64::MIN));
        assert_eq!(read_many_or_cancel_once(
            &[Some(a.borrowed_poll_fd()), None, Some(b.borrowed_poll_fd())], cancel.borrowed_poll_fd(), 0,
        ).unwrap(), CancellableGroupReadiness::Ready(0b101));
        assert_eq!(a.try_take().unwrap(), Some(NonZeroU64::MIN));
        assert_eq!(read_many_or_cancel_once(
            &[Some(a.borrowed_poll_fd()), None, Some(b.borrowed_poll_fd())], cancel.borrowed_poll_fd(), 0,
        ).unwrap(), CancellableGroupReadiness::Ready(0b100));
    }

    #[test]
    fn first_ready_index_comes_from_the_observed_bits() {
        assert_eq!(first_ready_in_mask(0), None);
        assert_eq!(first_ready_in_mask(0b1000_0000), Some(7));
        assert_eq!(first_ready_in_mask(0b1010_1000), Some(3));
        assert_eq!(first_ready_in_mask(0b1000_0001), Some(0));
    }

    #[test]
    fn bounded_poll_wait_recomputes_time_left_after_interruption() {
        let start = Instant::now();
        let now = Cell::new(start);
        let requested = RefCell::new(Vec::new());
        let got = wait_until_ready(
            Duration::from_millis(10),
            || now.get(),
            |timeout| {
                requested.borrow_mut().push(timeout);
                if timeout == 10 {
                    now.set(start + Duration::from_millis(4));
                    Err(io::ErrorKind::Interrupted.into())
                } else {
                    now.set(start + Duration::from_millis(10));
                    Ok(false)
                }
            },
        )
        .unwrap();
        assert!(!got);
        assert_eq!(requested.into_inner(), [10, 6]);
    }

    #[test]
    fn zero_wait_still_polls_once_and_submillisecond_sleeps_round_up() {
        let start = Instant::now();
        let checked = Cell::new(0);
        assert!(wait_until_ready(
            Duration::ZERO,
            || start,
            |millis| {
                assert_eq!(millis, 0);
                checked.set(checked.get() + 1);
                Ok(true)
            }
        )
        .unwrap());
        assert_eq!(checked.get(), 1);
        assert_eq!(poll_millis(Duration::from_nanos(1)), 1);
        assert_eq!(poll_millis(Duration::from_secs(u64::MAX)), i32::MAX);
    }
}

#[cfg(test)]
#[test]
fn poll_millis_native_width_preserves_ceil_and_saturation() {
    let check = |d: Duration| {
        let reference = d.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32;
        assert_eq!(poll_millis(d), reference);
    };
    for seconds in [0, 1, 2_147_482, 2_147_483, 2_147_484, u64::MAX] {
        for nanos in [0, 1, 999_999, 1_000_000, 646_000_000, 647_000_000, 647_000_001, 999_999_999] {
            check(Duration::new(seconds, nanos));
        }
    }
    let mut seed = 1_u64;
    for _ in 0..100_000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let nanos = (seed % 1_000_000_000) as u32;
        check(Duration::new(seed % 2_147_484, nanos));
        check(Duration::new(seed, nanos));
    }
}
