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
