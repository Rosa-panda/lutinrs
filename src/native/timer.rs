//! App-owned timerfd deadlines. No waking a suspended device, global clock
//! changes, Java callbacks, or background thread owned by this library.
use core::{ffi::c_long, num::NonZeroU64, ptr};
use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    time::Duration,
};

const TFD_TIMER_ABSTIME: i32 = 1;
const TFD_NONBLOCK: i32 = 0x800;
const TFD_CLOEXEC: i32 = 0x80000;
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Timespec {
    seconds: c_long,
    nanos: c_long,
}
#[repr(C)]
#[derive(Default)]
struct Itimerspec {
    interval: Timespec,
    value: Timespec,
}

#[link(name = "c")]
unsafe extern "C" {
    fn timerfd_create(clock: i32, flags: i32) -> i32;
    fn timerfd_settime(
        fd: i32,
        flags: i32,
        new_value: *const Itimerspec,
        old_value: *mut Itimerspec,
    ) -> i32;
    fn timerfd_gettime(fd: i32, value: *mut Itimerspec) -> i32;
    fn clock_gettime(clock: i32, result: *mut Timespec) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerClock {
    /// Does not advance while the system is suspended.
    Monotonic,
    /// Tracks elapsed boot time including suspend. Does not wake the device.
    BootTime,
}
impl TimerClock {
    fn raw(self) -> i32 {
        match self {
            Self::Monotonic => 1,
            Self::BootTime => 7,
        }
    }

    /// Read the native elapsed clock, not real time or wall-clock date.
    pub fn now(self) -> io::Result<Duration> {
        clock_now(self.raw())
    }
}

fn clock_now(clock: i32) -> io::Result<Duration> {
    let mut value = Timespec::default();
    // SAFETY: fixed supported clock IDs and a live writable Bionic timespec.
    if unsafe { clock_gettime(clock, &mut value) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(decode(value)?.unwrap_or_default())
}

/// Paired clocks for one synchronous scope on the calling native thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeWorkTiming {
    /// Work-start timestamp in the same monotonic domain as Android ADPF.
    pub monotonic_start: Duration,
    /// Outer CLOCK_MONOTONIC scope, including blocking but not system suspend.
    pub elapsed: Duration,
    /// Inner CLOCK_THREAD_CPUTIME_ID scope, excluding other threads and waits.
    pub thread_cpu: Duration,
}

/// Run a synchronous operation exactly once and measure it using Bionic
/// nanosecond clocks. A measurement error never prevents the operation or
/// loses its result. Does not start a recorder, adjust thread scheduling, or
/// measure work on any other thread. If the result is a future, its polling
/// is not measured. The before/after probes have a small nonzero cost.
pub fn measure_native_work<T>(work: impl FnOnce() -> T) -> (T, io::Result<NativeWorkTiming>) {
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    let start = TimerClock::Monotonic
        .now()
        .and_then(|elapsed| clock_now(CLOCK_THREAD_CPUTIME_ID).map(|cpu| (elapsed, cpu)));
    let result = work();
    let measurement = start.and_then(|(elapsed_start, cpu_start)| {
        let cpu_end = clock_now(CLOCK_THREAD_CPUTIME_ID)?;
        let elapsed_end = TimerClock::Monotonic.now()?;
        Ok(NativeWorkTiming {
            monotonic_start: elapsed_start,
            elapsed: elapsed_end
                .checked_sub(elapsed_start)
                .ok_or_else(regressed_clock)?,
            thread_cpu: cpu_end.checked_sub(cpu_start).ok_or_else(regressed_clock)?,
        })
    });
    (result, measurement)
}

fn regressed_clock() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "native measurement clock regressed",
    )
}

/// An absolute deadline explicitly tagged with the Android clock that
/// produced it. BootTime and Monotonic timestamps are not interchangeable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerDeadline {
    clock: TimerClock,
    when: Duration,
}
impl TimerDeadline {
    /// Create from an elapsed timestamp in the named native clock.
    /// Zero is reserved by timerfd to mean disarm.
    pub fn at(clock: TimerClock, when: Duration) -> io::Result<Self> {
        if when.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero absolute timer deadline",
            ));
        }
        encode(when)?;
        Ok(Self { clock, when })
    }

    pub fn after(clock: TimerClock, delay: Duration) -> io::Result<Self> {
        let when = clock.now()?.checked_add(delay).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "timer deadline overflow")
        })?;
        Self::at(clock, when)
    }

    pub fn clock(self) -> TimerClock {
        self.clock
    }
    pub fn elapsed_timestamp(self) -> Duration {
        self.when
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerSchedule {
    pub remaining: Option<Duration>,
    pub interval: Option<Duration>,
}

fn encode(duration: Duration) -> io::Result<Timespec> {
    let seconds = c_long::try_from(duration.as_secs())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "duration exceeds timer ABI"))?;
    // Normalized by Duration, fits even in signed 32-bit time ABI.
    Ok(Timespec {
        seconds,
        nanos: duration.subsec_nanos() as c_long,
    })
}
fn decode(time: Timespec) -> io::Result<Option<Duration>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid native timer duration");
    let duration_seconds = u64::try_from(time.seconds).map_err(|_| invalid())?;
    let nanos = u32::try_from(time.nanos)
        .ok()
        .filter(|n| *n < 1_000_000_000)
        .ok_or_else(invalid)?;
    let duration = Duration::new(duration_seconds, nanos);
    Ok((!duration.is_zero()).then_some(duration))
}

/// Nonblocking, close-on-exec kernel timer owned by the app. No implicit
/// timer is armed until the app chooses a delay or deadline. A duplicate used by a
/// Looper observes the same readiness but should not consume expirations.
pub struct NativeTimer {
    file: File,
    clock: TimerClock,
}
impl NativeTimer {
    pub fn new(clock: TimerClock) -> io::Result<Self> {
        let fd = unsafe { timerfd_create(clock.raw(), TFD_CLOEXEC | TFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: native success transfers an individually owned fd.
        Ok(Self {
            file: File::from(unsafe { OwnedFd::from_raw_fd(fd) }),
            clock,
        })
    }

    pub fn clock(&self) -> TimerClock {
        self.clock
    }

    /// Arm or replace a relative timer. None is one-shot, while Some sets
    /// a kernel interval. Zero durations are rejected; use disarm.
    pub fn arm_after(&mut self, delay: Duration, interval: Option<Duration>) -> io::Result<()> {
        self.arm(delay, interval, 0)
    }

    /// Set a kernel absolute deadline, rejecting a different clock domain
    /// before altering any existing schedule. Past nonzero times expire
    /// immediately, as defined by timerfd.
    pub fn arm_at(
        &mut self,
        deadline: TimerDeadline,
        interval: Option<Duration>,
    ) -> io::Result<()> {
        if deadline.clock != self.clock {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "timer deadline clock mismatch",
            ));
        }
        self.arm(deadline.when, interval, TFD_TIMER_ABSTIME)
    }

    fn arm(&mut self, first: Duration, interval: Option<Duration>, flags: i32) -> io::Result<()> {
        if first.is_zero() || interval.is_some_and(|duration| duration.is_zero()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero timer duration",
            ));
        }
        self.set(
            Itimerspec {
                interval: encode(interval.unwrap_or_default())?,
                value: encode(first)?,
            },
            flags,
        )
    }

    /// Disarm and clear unread expirations from the old schedule.
    pub fn disarm(&mut self) -> io::Result<()> {
        self.set(Itimerspec::default(), 0)
    }

    fn set(&mut self, spec: Itimerspec, flags: i32) -> io::Result<()> {
        // SAFETY: app-owned descriptor, known flag and native time layout.
        if unsafe { timerfd_settime(self.file.as_raw_fd(), flags, &spec, ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn schedule(&self) -> io::Result<TimerSchedule> {
        let mut spec = Itimerspec::default();
        if unsafe { timerfd_gettime(self.file.as_raw_fd(), &mut spec) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(TimerSchedule {
            remaining: decode(spec.value)?,
            interval: decode(spec.interval)?,
        })
    }

    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.file.try_clone().map(Into::into)
    }

    /// Read one kernel expiration count. Counts can coalesce when the
    /// application was busy; no Rust per-tick allocations or polling loop.
    pub fn read_expirations(&mut self) -> io::Result<Option<NonZeroU64>> {
        let mut bytes = [0u8; 8];
        match self.file.read(&mut bytes) {
            Ok(8) => NonZeroU64::new(u64::from_ne_bytes(bytes))
                .map(Some)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "zero native timer count")
                }),
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "short native timer read",
            )),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }
}
impl AsFd for NativeTimer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
impl Drop for NativeTimer {
    fn drop(&mut self) {
        // A registered duplicate can outlive this owner. Don't leave an
        // armed repeat timer or unread readiness on that registration.
        let _ = self.disarm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_deadlines_are_typed_and_expire() {
        let mut timer = NativeTimer::new(TimerClock::Monotonic).unwrap();
        let wrong = TimerDeadline::after(TimerClock::BootTime, Duration::from_secs(30)).unwrap();
        assert!(timer.arm_at(wrong, None).is_err());
        assert!(timer.schedule().unwrap().remaining.is_none());
        assert!(TimerDeadline::at(TimerClock::Monotonic, Duration::ZERO).is_err());
        assert!(TimerDeadline::at(TimerClock::Monotonic, Duration::MAX).is_err());
        let right = TimerDeadline::after(timer.clock(), Duration::from_millis(2)).unwrap();
        timer.arm_at(right, None).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(count) = timer.read_expirations().unwrap() {
                assert_eq!(count.get(), 1);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn exact_duration_boundaries() {
        let duration = Duration::new(17, 999_999_999);
        assert_eq!(decode(encode(duration).unwrap()).unwrap(), Some(duration));
        assert_eq!(decode(Timespec::default()).unwrap(), None);
        assert!(encode(Duration::MAX).is_err());
        assert!(decode(Timespec {
            seconds: -1,
            nanos: 0
        })
        .is_err());
        assert!(decode(Timespec {
            seconds: 0,
            nanos: 1_000_000_000
        })
        .is_err());
    }

    #[test]
    fn dropping_owner_disarms_still_registered_duplicate() {
        let mut timer = NativeTimer::new(TimerClock::BootTime).unwrap();
        let observer = timer.try_clone_poll_fd().unwrap();
        timer
            .arm_after(Duration::from_secs(30), Some(Duration::from_secs(30)))
            .unwrap();
        drop(timer);
        let mut native = Itimerspec::default();
        // The duplicate retains the kernel object, so observe its actual state.
        assert_eq!(
            unsafe { timerfd_gettime(observer.as_raw_fd(), &mut native) },
            0
        );
        assert_eq!(decode(native.value).unwrap(), None);
        assert_eq!(decode(native.interval).unwrap(), None);
    }

    #[test]
    fn own_timer_expires_and_can_be_disarmed() {
        let mut timer = NativeTimer::new(TimerClock::Monotonic).unwrap();
        assert_eq!(timer.read_expirations().unwrap(), None);
        assert!(timer.arm_after(Duration::ZERO, None).is_err());
        timer.arm_after(Duration::from_millis(2), None).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(count) = timer.read_expirations().unwrap() {
                assert_eq!(count.get(), 1);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        timer
            .arm_after(Duration::from_secs(30), Some(Duration::from_secs(30)))
            .unwrap();
        assert_eq!(
            timer.schedule().unwrap().interval,
            Some(Duration::from_secs(30))
        );
        timer.disarm().unwrap();
        assert_eq!(
            timer.schedule().unwrap(),
            TimerSchedule {
                remaining: None,
                interval: None
            }
        );
        assert_eq!(timer.read_expirations().unwrap(), None);
    }
    #[test]
    fn synchronous_scope_preserves_return_and_measures_a_real_wait() {
        let mut calls = 0;
        let interval = Duration::from_millis(12);
        let (value, measurement) = measure_native_work(|| {
            calls += 1;
            std::thread::sleep(interval);
            "completed"
        });
        assert_eq!((value, calls), ("completed", 1));
        let result = measurement.unwrap();
        assert!(result.elapsed >= interval);
        assert!(result.elapsed.saturating_sub(result.thread_cpu) >= interval / 2);
    }
}
