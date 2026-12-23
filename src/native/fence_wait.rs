//! Monotonic bounded poll loop, including interruption without extending wait.
use std::{
    io,
    time::{Duration, Instant},
};

fn poll_millis(remaining: Duration) -> i32 {
    remaining
        .as_nanos()
        .div_ceil(1_000_000)
        .min(i32::MAX as u128) as i32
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
    const POLLERR: i16 = 8;
    const POLLHUP: i16 = 16;
    const POLLNVAL: i16 = 32;

    pub(in crate::native) fn read_or_terminal_once(
        fd: BorrowedFd<'_>,
        timeout_ms: i32,
    ) -> io::Result<bool> {
        let mut descriptor = PollFd {
            fd: fd.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        };
        // SAFETY: one live borrowed descriptor and one writable pollfd.
        let result = unsafe { poll(&mut descriptor, 1, timeout_ms) };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        if result == 0 {
            return Ok(false);
        }
        if descriptor.revents & POLLNVAL != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid native descriptor"));
        }
        if descriptor.revents & (POLLIN | POLLERR | POLLHUP) != 0 {
            return Ok(true);
        }
        Err(io::Error::other("unexpected native descriptor readiness"))
    }
}

#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub(super) use owned_read_poll::read_or_terminal_once;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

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
