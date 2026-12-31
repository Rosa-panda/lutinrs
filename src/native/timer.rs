//! App-owned native deadlines. No waking a suspended device, global clock
//! changes, Java callbacks, or background thread owned by this library.
use core::{ffi::c_long, num::NonZeroU64, ptr};
use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    time::Duration,
};

const TFD_TIMER_ABSTIME: i32 = 1;
const TIMER_ABSTIME: i32 = 1;
const EINTR: i32 = 4;
const TFD_TIMER_CANCEL_ON_SET: i32 = 2;
const CLOCK_REALTIME: i32 = 0;
const ECANCELED: i32 = 125;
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
    fn clock_nanosleep(clock: i32, flags: i32, request: *const Timespec, remainder: *mut Timespec) -> i32;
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

pub(crate) fn current_thread_cpu_time() -> io::Result<Duration> {
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    clock_now(CLOCK_THREAD_CPUTIME_ID)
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
    let start = TimerClock::Monotonic
        .now()
        .and_then(|elapsed| current_thread_cpu_time().map(|cpu| (elapsed, cpu)));
    let result = work();
    let measurement = start.and_then(|(elapsed_start, cpu_start)| {
        let cpu_end = current_thread_cpu_time()?;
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

/// One process CPU timestamp bracketed by the Android monotonic clock.
/// Summary CPU includes all threads in this process, not the whole system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessCpuSample {
    monotonic_before: Duration,
    process_cpu: Duration,
    monotonic_after: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessCpuInterval {
    /// Exact difference of the two aggregate process CPU reads.
    pub process_cpu: Duration,
    /// Conservative wall-time bracket for those reads (excludes suspend).
    pub elapsed_min: Duration,
    pub elapsed_max: Duration,
}

impl ProcessCpuSample {
    /// Bound the interval in which the process clock was sampled. A
    /// preempted or delayed observation fails instead of implying precision.
    /// Does not create work, observe another process, or modify scheduling.
    pub fn now(max_probe_window: Duration) -> io::Result<Self> {
        const CLOCK_PROCESS_CPUTIME_ID: i32 = 2;
        let before = TimerClock::Monotonic.now()?;
        let cpu = clock_now(CLOCK_PROCESS_CPUTIME_ID)?;
        let after = TimerClock::Monotonic.now()?;
        Self::checked(before, cpu, after, max_probe_window)
    }

    fn checked(
        monotonic_before: Duration,
        process_cpu: Duration,
        monotonic_after: Duration,
        max_probe_window: Duration,
    ) -> io::Result<Self> {
        let spread = monotonic_after
            .checked_sub(monotonic_before)
            .ok_or_else(regressed_clock)?;
        if spread > max_probe_window {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "process CPU sample exceeded the probe window",
            ));
        }
        Ok(Self {
            monotonic_before,
            process_cpu,
            monotonic_after,
        })
    }

    pub fn since(self, earlier: Self) -> io::Result<ProcessCpuInterval> {
        let elapsed_min = self
            .monotonic_before
            .checked_sub(earlier.monotonic_after)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "process CPU samples overlap or are reversed",
                )
            })?;
        let elapsed_max = self
            .monotonic_after
            .checked_sub(earlier.monotonic_before)
            .ok_or_else(regressed_clock)?;
        let process_cpu = self
            .process_cpu
            .checked_sub(earlier.process_cpu)
            .ok_or_else(regressed_clock)?;
        Ok(ProcessCpuInterval {
            process_cpu,
            elapsed_min,
            elapsed_max,
        })
    }
}

impl ProcessCpuInterval {
    /// CPU time divided by elapsed time in equivalent fully used cores.
    /// Can exceed one. No utilization estimate when the lower elapsed
    /// bound is zero. This is not Android ADPF work timing for one thread.
    pub fn core_equivalents(self) -> Option<(f64, f64)> {
        if self.elapsed_min.is_zero() || self.elapsed_min > self.elapsed_max {
            return None;
        }
        Some((
            self.process_cpu.as_secs_f64() / self.elapsed_max.as_secs_f64(),
            self.process_cpu.as_secs_f64() / self.elapsed_min.as_secs_f64(),
        ))
    }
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

    /// Block the calling worker until this absolute native deadline.
    /// Restarts interrupted waits against the same timestamp instead
    /// of adding relative retries. Already-passed deadlines return
    /// immediately. This allocates no timerfd, does not wake a suspended
    /// device, and makes no scheduler precision guarantee.
    /// For interruptible app work or UI/event loops use `NativeTimer`.
    pub fn sleep_on_current_thread(self) -> io::Result<()> {
        let absolute = encode(self.when)?;
        retry_absolute_sleep(&absolute, |request| {
            // SAFETY: exact Bionic/POSIX ABI and initialized absolute
            // native timespec. The absolute form does not use a remainder.
            unsafe { clock_nanosleep(self.clock.raw(), TIMER_ABSTIME, request, ptr::null_mut()) }
        })
    }
}

fn retry_absolute_sleep(absolute: &Timespec, mut sleep: impl FnMut(&Timespec) -> i32) -> io::Result<()> {
    loop {
        // Bionic and POSIX put the positive error in the return value,
        // not in the caller's errno.
        match sleep(absolute) {
            0 => return Ok(()),
            EINTR => continue,
            code => return Err(io::Error::from_raw_os_error(code)),
        }
    }
}

/// A periodic worker's absolute schedule. It does not own a kernel timer
/// or use the last actual wake as the next period's origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerCadence {
    next: TimerDeadline,
    period: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerCadenceAdvance {
    pub next: TimerDeadline,
    /// Number of scheduled deadlines at or before the observation, starting
    /// from the prior `next`. This is arithmetic, not a kernel tick count.
    pub elapsed_deadlines: u128,
}
impl TimerCadence {
    pub fn new(first: TimerDeadline, period: Duration) -> io::Result<Self> {
        if period.is_zero() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "zero native cadence period"));
        }
        Ok(Self { next: first, period })
    }

    pub fn next_deadline(self) -> TimerDeadline { self.next }

    /// Select the first scheduled deadline strictly after the observation in
    /// constant time. Preserves the original phase even when many periods
    /// were missed; mismatched clocks and overflow leave the cursor unchanged.
    pub fn advance_after(&mut self, observed: TimerDeadline) -> io::Result<TimerCadenceAdvance> {
        if observed.clock != self.next.clock {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "native cadence clock mismatch"));
        }
        let Some(elapsed) = observed.when.checked_sub(self.next.when) else {
            return Ok(TimerCadenceAdvance { next: self.next, elapsed_deadlines: 0 });
        };
        let overflow = || io::Error::new(io::ErrorKind::InvalidInput, "native cadence deadline overflow");
        let period_nanos = self.period.as_nanos();
        let elapsed_nanos = elapsed.as_nanos();
        // The next deadline is also observed + (period - elapsed % period).
        // Retain the original phase without multiplying a possibly large
        // elapsed-deadline count back into nanoseconds.
        let (elapsed_deadlines, until_next) = match (u64::try_from(elapsed_nanos), u64::try_from(period_nanos)) {
            (Ok(elapsed), Ok(period)) => (
                u128::from(elapsed / period) + 1,
                Duration::from_nanos(period - elapsed % period),
            ),
            _ => {
                let remaining = period_nanos - elapsed_nanos % period_nanos;
                (
                    elapsed_nanos / period_nanos + 1,
                    Duration::new((remaining / 1_000_000_000) as u64, (remaining % 1_000_000_000) as u32),
                )
            }
        };
        let next = TimerDeadline::at(self.next.clock, observed.when.checked_add(until_next).ok_or_else(overflow)?)?;
        self.next = next;
        Ok(TimerCadenceAdvance { next, elapsed_deadlines })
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

fn decode_schedule(spec: Itimerspec) -> io::Result<TimerSchedule> {
    Ok(TimerSchedule {
        remaining: decode(spec.value)?,
        interval: decode(spec.interval)?,
    })
}

fn arm_spec(first: Duration, interval: Option<Duration>) -> io::Result<Itimerspec> {
    if first.is_zero() || interval.is_some_and(|duration| duration.is_zero()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "zero timer duration",
        ));
    }
    Ok(Itimerspec {
        interval: encode(interval.unwrap_or_default())?,
        value: encode(first)?,
    })
}

/// Result of waiting for an app-owned timerfd or a separate cancellation counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTimerWait {
    Expired(NonZeroU64),
    Cancelled,
    TimedOut,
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
        self.check_deadline(deadline)?;
        self.arm(deadline.when, interval, TFD_TIMER_ABSTIME)
    }

    /// Replace an absolute schedule and capture the outgoing schedule in
    /// one timerfd_settime call, without a separate gettime observation.
    ///
    /// The returned remaining delay is relative to the swap, even for an
    /// old absolute deadline. It is not an expiration count or a way to
    /// recover the old absolute phase. Unread counts are cleared. Existing
    /// poll duplicates still refer to this timer; a previously returned
    /// readiness event may be stale. Invalid input leaves it untouched.
    pub fn replace_at(
        &mut self,
        deadline: TimerDeadline,
        interval: Option<Duration>,
    ) -> io::Result<TimerSchedule> {
        self.check_deadline(deadline)?;
        self.set_with_previous(arm_spec(deadline.when, interval)?, TFD_TIMER_ABSTIME)
    }

    fn check_deadline(&self, deadline: TimerDeadline) -> io::Result<()> {
        if deadline.clock != self.clock {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "timer deadline clock mismatch",
            ));
        }
        Ok(())
    }

    fn arm(&mut self, first: Duration, interval: Option<Duration>, flags: i32) -> io::Result<()> {
        self.set(arm_spec(first, interval)?, flags)
    }

    /// Disarm and clear unread expirations from the old schedule.
    pub fn disarm(&mut self) -> io::Result<()> {
        self.set(Itimerspec::default(), 0)
    }

    /// Disarm and return the outgoing schedule from the same kernel call.
    /// Like disarm, this clears unread counts; the snapshot is not a drain.
    pub fn disarm_with_previous(&mut self) -> io::Result<TimerSchedule> {
        self.set_with_previous(Itimerspec::default(), 0)
    }

    fn set_with_previous(&mut self, spec: Itimerspec, flags: i32) -> io::Result<TimerSchedule> {
        let mut previous = Itimerspec::default();
        self.set_raw(spec, flags, &mut previous)?;
        // A malformed native snapshot is reported after the change; no
        // rollback is attempted on that defensive error path.
        decode_schedule(previous)
    }

    fn set(&mut self, spec: Itimerspec, flags: i32) -> io::Result<()> {
        self.set_raw(spec, flags, ptr::null_mut())
    }

    fn set_raw(
        &mut self,
        spec: Itimerspec,
        flags: i32,
        previous: *mut Itimerspec,
    ) -> io::Result<()> {
        // SAFETY: app-owned descriptor, exact native layout and flags;
        // callers pass null or an exclusive live output slot.
        if unsafe { timerfd_settime(self.file.as_raw_fd(), flags, &spec, previous) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn schedule(&self) -> io::Result<TimerSchedule> {
        let mut spec = Itimerspec::default();
        if unsafe { timerfd_gettime(self.file.as_raw_fd(), &mut spec) } != 0 {
            return Err(io::Error::last_os_error());
        }
        decode_schedule(spec)
    }

    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.file.try_clone().map(Into::into)
    }

    /// Wait for one kernel expiration count or a separate app eventfd.
    /// Cancellation wins if both descriptors are ready in the same poll;
    /// neither is consumed in that case. Drain cancellation separately and
    /// retry to consume the pending count. A zero timeout checks readiness
    /// once. No timer is armed, stopped, or rearmed by the wait.
    /// Use positive timeouts only on workers, not the UI or audio callback.
    pub fn wait_expirations_cancellable(
        &mut self,
        timeout: Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<NativeTimerWait> {
        use super::fence_wait::{read_or_cancel_once, wait_until_ready, CancellableReadiness};
        use std::time::Instant;
        let cancel = cancellation.borrowed_poll_fd();
        let mut outcome = None;
        wait_until_ready(timeout, Instant::now, |millis| {
            outcome = match read_or_cancel_once(self.as_fd(), cancel, millis)? {
                CancellableReadiness::Pending => None,
                CancellableReadiness::Ready => self.read_expirations()?.map(NativeTimerWait::Expired),
                CancellableReadiness::Cancelled => Some(NativeTimerWait::Cancelled),
            };
            Ok(outcome.is_some())
        })?;
        Ok(outcome.unwrap_or(NativeTimerWait::TimedOut))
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

/// One nonblocking observation of an app-owned wall-clock timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallClockTimerEvent {
    Pending,
    Expired,
    /// Linux reported ECANCELED after a discontinuous CLOCK_REALTIME change.
    /// Recompute the application deadline before creating a new timer.
    ClockChanged,
    /// A previous call already delivered the one terminal event.
    Retired,
}

/// Pollable, one-shot CLOCK_REALTIME deadline. It is deliberately distinct
/// from elapsed-clock timers. It neither wakes a suspended device nor
/// survives process exit, and does not change the system clock.
pub struct WallClockTimer {
    file: File,
    retired: bool,
}

impl WallClockTimer {
    /// Arm an absolute, positive instant after Unix epoch in a fresh timerfd.
    /// The kernel tracks gradual clock changes normally but cancels this
    /// timer for applicable discontinuous changes while it is armed.
    /// Past nonzero deadlines are immediately due. Unrepresentable time
    /// values are rejected rather than clamped by the kernel.
    pub fn at(when: std::time::SystemTime) -> io::Result<Self> {
        let absolute = when.duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "wall deadline predates Unix epoch"))?;
        if absolute.as_nanos() > i64::MAX as u128 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "wall deadline exceeds Linux ktime"));
        }
        let spec = arm_spec(absolute, None)?;
        // SAFETY: fixed public CLOCK_REALTIME and fd flags.
        let fd = unsafe { timerfd_create(CLOCK_REALTIME, TFD_CLOEXEC | TFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation returned a new, owned descriptor.
        let file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        // SAFETY: fresh timer with no old cancellation state, exact layout
        // and public flags (Linux v6.6 fs/timerfd.c, timerfd_setup_cancel).
        if unsafe {
            timerfd_settime(fd, TFD_TIMER_ABSTIME | TFD_TIMER_CANCEL_ON_SET, &spec, ptr::null_mut())
        } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { file, retired: false })
    }

    /// Duplicate for readiness registration only, not a second reader.
    /// Drop disarms the underlying timer even if this duplicate lives on.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.file.try_clone().map(Into::into)
    }

    /// Consume at most one terminal event. A readiness wake may be stale;
    /// lack of data returns Pending rather than claiming an expiration.
    pub fn try_read(&mut self) -> io::Result<WallClockTimerEvent> {
        if self.retired {
            return Ok(WallClockTimerEvent::Retired);
        }
        let mut bytes = [0u8; 8];
        let result = self.file.read(&mut bytes);
        let event = decode_wall_clock_read(result, bytes)?;
        if matches!(event, WallClockTimerEvent::Expired | WallClockTimerEvent::ClockChanged) {
            self.retired = true;
            self.disarm();
        }
        Ok(event)
    }

    fn disarm(&self) {
        // SAFETY: live owned descriptor; an explicitly zero spec disarms
        // and flags=0 removes this timer's realtime cancellation tracking.
        unsafe {
            timerfd_settime(self.file.as_raw_fd(), 0, &Itimerspec::default(), ptr::null_mut())
        };
    }
}

impl Drop for WallClockTimer {
    fn drop(&mut self) {
        self.disarm();
    }
}

fn decode_wall_clock_read(
    result: io::Result<usize>,
    bytes: [u8; 8],
) -> io::Result<WallClockTimerEvent> {
    use WallClockTimerEvent::*;
    match result {
        Ok(8) if u64::from_ne_bytes(bytes) == 1 => Ok(Expired),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "invalid one-shot timer result")),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(Pending),
        Err(error) if error.raw_os_error() == Some(ECANCELED) => Ok(ClockChanged),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod wall_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn wall_clock_change_is_not_an_expiration() {
        use WallClockTimerEvent::*;
        assert_eq!(decode_wall_clock_read(Err(io::Error::from_raw_os_error(ECANCELED)),
            1u64.to_ne_bytes()).unwrap(), ClockChanged);
        assert_eq!(decode_wall_clock_read(Ok(8), 1u64.to_ne_bytes()).unwrap(), Expired);
        assert_eq!(decode_wall_clock_read(Ok(0), [0; 8]).unwrap_err().kind(),
            io::ErrorKind::InvalidData);
        assert_eq!(decode_wall_clock_read(Ok(8), 2u64.to_ne_bytes()).unwrap_err().kind(),
            io::ErrorKind::InvalidData);
        assert_eq!(decode_wall_clock_read(Err(io::ErrorKind::Interrupted.into()),
            [0; 8]).unwrap_err().kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn native_wall_clock_one_shot_validates_and_delivers_only_once() {
        assert!(matches!(WallClockTimer::at(UNIX_EPOCH), Err(e) if e.kind() == io::ErrorKind::InvalidInput));
        let mut future = WallClockTimer::at(SystemTime::now() + Duration::from_secs(60)).unwrap();
        assert_eq!(future.try_read().unwrap(), WallClockTimerEvent::Pending);
        let registration = future.try_clone_poll_fd().unwrap();
        drop(future);
        let mut state = Itimerspec::default();
        // SAFETY: live duplicate and writable native timing record.
        assert_eq!(unsafe { timerfd_gettime(registration.as_raw_fd(), &mut state) }, 0);
        assert!(decode(state.value).unwrap().is_none());

        let mut past = WallClockTimer::at(UNIX_EPOCH + Duration::from_secs(1)).unwrap();
        let limit = std::time::Instant::now() + Duration::from_secs(1);
        loop {
            match past.try_read().unwrap() {
                WallClockTimerEvent::Expired => break,
                WallClockTimerEvent::Pending if std::time::Instant::now() < limit => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                event => panic!("unexpected one-shot result: {event:?}"),
            }
        }
        assert_eq!(past.try_read().unwrap(), WallClockTimerEvent::Retired);
    }
}

/// One delivery of a fixed-phase timer. Work can run once using the
/// latest due tick instead of replaying every expiration in the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodicTimerBatch {
    pub expirations: NonZeroU64,
    pub latest_due: TimerDeadline,
    pub next_due: TimerDeadline,
}

/// Outcome of one explicitly cancellable worker wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodicTimerWait {
    Batch(PeriodicTimerBatch),
    TimedOut,
    Cancelled,
    Stopped,
}

/// An app-owned fixed-phase timerfd. The initial absolute timestamp and
/// interval never change; a new owner is used for a different cadence.
pub struct PhaseAlignedTimer {
    timer: NativeTimer,
    interval: Duration,
    first_unread: Option<TimerDeadline>,
}

impl PhaseAlignedTimer {
    /// Start a periodic timer at an explicit native-clock phase. The
    /// interval must be positive. Past ticks are coalesced by the kernel.
    pub fn new(first: TimerDeadline, interval: Duration) -> io::Result<Self> {
        // Verify that at least the first and following tick fit this clock.
        period_batch(first, interval, NonZeroU64::MIN)?;
        let mut timer = NativeTimer::new(first.clock())?;
        timer.arm_at(first, Some(interval))?;
        Ok(Self { timer, interval, first_unread: Some(first) })
    }

    /// Duplicate only for readiness registration. Consuming the counter
    /// through an alias would break phase accounting.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.timer.try_clone_poll_fd()
    }

    /// Read a single kernel counter and advance in constant work, without
    /// resampling a clock, allocating, or rearming from the handler time.
    /// The next phase may elapse before the app acts; it is not a guarantee
    /// that the next deadline is in the future at the caller.
    pub fn read_due(&mut self) -> io::Result<Option<PeriodicTimerBatch>> {
        let Some(first) = self.first_unread else { return Ok(None) };
        let Some(count) = self.timer.read_expirations()? else { return Ok(None) };
        self.advance_after_read(first, count).map(Some)
    }

    fn advance_after_read(
        &mut self,
        first: TimerDeadline,
        count: NonZeroU64,
    ) -> io::Result<PeriodicTimerBatch> {
        match period_batch(first, self.interval, count) {
            Ok(batch) => {
                self.first_unread = Some(batch.next_due);
                Ok(batch)
            }
            Err(error) => {
                // The count was consumed; never continue from the old phase.
                let _ = self.stop();
                Err(error)
            }
        }
    }

    /// Wait for one batch or for this app's event counter. Positive
    /// timeouts are for workers, not the UI or real-time callbacks.
    /// Cancellation wins if both are ready in the same poll; it
    /// consumes neither the timer count nor the cancellation count.
    /// Resuming after an explicit drain keeps the original phase.
    pub fn wait_due_cancellable(
        &mut self,
        timeout: Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<PeriodicTimerWait> {
        let Some(first) = self.first_unread else { return Ok(PeriodicTimerWait::Stopped); };
        match self.timer.wait_expirations_cancellable(timeout, cancellation)? {
            NativeTimerWait::Expired(count) => self.advance_after_read(first, count).map(PeriodicTimerWait::Batch),
            NativeTimerWait::Cancelled => Ok(PeriodicTimerWait::Cancelled),
            NativeTimerWait::TimedOut => Ok(PeriodicTimerWait::TimedOut),
        }
    }

    /// Stop and clear old readiness. A stopped owner cannot be restarted.
    pub fn stop(&mut self) -> io::Result<()> {
        self.first_unread = None;
        self.timer.disarm()
    }
}

fn period_batch(
    first: TimerDeadline,
    interval: Duration,
    count: NonZeroU64,
) -> io::Result<PeriodicTimerBatch> {
    if interval.is_zero() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "zero periodic timer interval"));
    }
    let out_of_range = || io::Error::new(
        io::ErrorKind::InvalidInput, "periodic timer phase exceeds native deadline range",
    );
    // Linux hrtimer uses a signed 64-bit nanosecond ktime_t. Reject
    // unrepresentable components before multiplying; count is nonzero,
    // so neither can exceed the final deadline bound in a valid batch.
    let interval_ns = u64::try_from(interval.as_nanos()).map_err(|_| out_of_range())?;
    let first_ns = u64::try_from(first.elapsed_timestamp().as_nanos()).map_err(|_| out_of_range())?;
    let next_ns = interval_ns.checked_mul(count.get())
        .and_then(|delta| first_ns.checked_add(delta))
        .filter(|value| *value <= i64::MAX as u64)
        .ok_or_else(out_of_range)?;
    let deadline = |ns: u64| TimerDeadline::at(first.clock(), Duration::from_nanos(ns));
    Ok(PeriodicTimerBatch {
        expirations: count,
        latest_due: deadline(next_ns - interval_ns)?,
        next_due: deadline(next_ns)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_shot_wait_preserves_an_expired_count_across_cancellation() {
        use crate::native::{EventNotify, NativeEventCounter};
        let mut cancellation = NativeEventCounter::new().unwrap();
        let mut timer = NativeTimer::new(TimerClock::Monotonic).unwrap();
        assert_eq!(timer.wait_expirations_cancellable(Duration::ZERO, &cancellation).unwrap(), NativeTimerWait::TimedOut);
        timer.arm_at(TimerDeadline::at(TimerClock::Monotonic, Duration::from_nanos(1)).unwrap(), None).unwrap();
        assert_eq!(cancellation.sender().unwrap().notify(NonZeroU64::MIN).unwrap(), EventNotify::Added);
        for _ in 0..2 {
            assert_eq!(timer.wait_expirations_cancellable(Duration::ZERO, &cancellation).unwrap(), NativeTimerWait::Cancelled);
        }
        assert_eq!(cancellation.try_take().unwrap(), Some(NonZeroU64::MIN));
        assert_eq!(timer.wait_expirations_cancellable(Duration::from_millis(200), &cancellation).unwrap(), NativeTimerWait::Expired(NonZeroU64::MIN));
        assert_eq!(timer.wait_expirations_cancellable(Duration::ZERO, &cancellation).unwrap(), NativeTimerWait::TimedOut);
    }

    #[test]
    fn periodic_cancelled_wait_preserves_pending_count_and_original_phase() {
        use crate::native::NativeEventCounter;
        let clock = TimerClock::Monotonic;
        let interval = Duration::from_millis(10);
        let first = TimerDeadline::at(clock, clock.now().unwrap() - Duration::from_millis(55)).unwrap();
        let mut timer = PhaseAlignedTimer::new(first, interval).unwrap();
        let timeout = Duration::from_millis(200);
        assert!(super::super::fence_wait::wait_until_ready(
            timeout, std::time::Instant::now,
            |ms| super::super::fence_wait::read_or_terminal_once(timer.timer.as_fd(), ms),
        ).unwrap());
        let mut cancel = NativeEventCounter::new().unwrap();
        let signal = cancel.sender().unwrap();
        signal.notify(NonZeroU64::MIN).unwrap();
        for _ in 0..2 {
            assert_eq!(timer.wait_due_cancellable(Duration::ZERO, &cancel).unwrap(), PeriodicTimerWait::Cancelled);
        }
        assert_eq!(cancel.try_take().unwrap(), Some(NonZeroU64::MIN));
        let PeriodicTimerWait::Batch(after) = timer.wait_due_cancellable(timeout, &cancel).unwrap() else {
            panic!("pending timer count lost");
        };
        let count = u32::try_from(after.expirations.get()).unwrap();
        assert!(count >= 5);
        assert_eq!(after.latest_due.elapsed_timestamp(), first.elapsed_timestamp() + interval * (count - 1));
        assert_eq!(after.next_due.elapsed_timestamp(), first.elapsed_timestamp() + interval * count);
        timer.stop().unwrap();
        signal.notify(NonZeroU64::MIN).unwrap();
        assert_eq!(timer.wait_due_cancellable(Duration::ZERO, &cancel).unwrap(), PeriodicTimerWait::Stopped);
    }

    #[test]
    fn periodic_live_timer_can_time_out_without_moving_the_phase() {
        let clock = TimerClock::Monotonic;
        let first = TimerDeadline::after(clock, Duration::from_secs(60)).unwrap();
        let mut timer = PhaseAlignedTimer::new(first, Duration::from_secs(1)).unwrap();
        let cancel = super::super::event_counter::NativeEventCounter::new().unwrap();
        assert_eq!(timer.wait_due_cancellable(Duration::ZERO, &cancel).unwrap(), PeriodicTimerWait::TimedOut);
        assert_eq!(timer.first_unread, Some(first));
    }

    #[test]
    fn periodic_phase_jumps_to_last_due_without_replaying_or_drifting() {
        let n = Duration::from_nanos;
        let first = TimerDeadline::at(TimerClock::BootTime, n(100)).unwrap();
        let batch = period_batch(first, n(17), NonZeroU64::new(4).unwrap()).unwrap();
        assert_eq!(batch.latest_due.elapsed_timestamp(), n(151));
        assert_eq!(batch.next_due.elapsed_timestamp(), n(168));
        assert_eq!(batch.next_due.clock(), TimerClock::BootTime);
        let next = period_batch(batch.next_due, n(17), NonZeroU64::MIN).unwrap();
        assert_eq!(next.latest_due, batch.next_due);
        assert_eq!(next.next_due.elapsed_timestamp(), n(185));
        assert!(period_batch(first, Duration::ZERO, NonZeroU64::MIN).is_err());
        assert!(period_batch(first, n(1), NonZeroU64::MAX).is_err());
        assert!(period_batch(first, Duration::from_secs(i64::MAX as u64), NonZeroU64::MAX).is_err());
    }

    #[test]
    fn native_width_phase_arithmetic_matches_wide_reference() {
        fn reference_cadence(first: TimerDeadline, observed: TimerDeadline, period: Duration) -> io::Result<TimerCadenceAdvance> {
            let Some(elapsed) = observed.when.checked_sub(first.when) else {
                return Ok(TimerCadenceAdvance { next: first, elapsed_deadlines: 0 });
            };
            let overflow = || io::Error::new(io::ErrorKind::InvalidInput, "native cadence deadline overflow");
            let period = period.as_nanos();
            let count = elapsed.as_nanos() / period + 1;
            let ns = first.when.as_nanos().checked_add(count.checked_mul(period).ok_or_else(overflow)?).ok_or_else(overflow)?;
            let seconds = u64::try_from(ns / 1_000_000_000).map_err(|_| overflow())?;
            let next = TimerDeadline::at(first.clock, Duration::new(seconds, (ns % 1_000_000_000) as u32))?;
            Ok(TimerCadenceAdvance { next, elapsed_deadlines: count })
        }
        fn reference_batch(first: TimerDeadline, interval: Duration, count: NonZeroU64) -> io::Result<PeriodicTimerBatch> {
            let overflow = || io::Error::new(io::ErrorKind::InvalidInput, "periodic timer phase exceeds native deadline range");
            let step = interval.as_nanos();
            let ns = step.checked_mul(u128::from(count.get()))
                .and_then(|delta| first.when.as_nanos().checked_add(delta))
                .filter(|&value| value <= i64::MAX as u128).ok_or_else(overflow)?;
            let deadline = |n: u128| TimerDeadline::at(first.clock, Duration::new((n / 1_000_000_000) as u64, (n % 1_000_000_000) as u32));
            Ok(PeriodicTimerBatch { expirations: count, latest_due: deadline(ns - step)?, next_due: deadline(ns)? })
        }
        let check = |first: Duration, observed: Duration, period: Duration, count: NonZeroU64| {
            let (Ok(first), Ok(observed)) = (TimerDeadline::at(TimerClock::Monotonic, first), TimerDeadline::at(TimerClock::Monotonic, observed)) else { return; };
            let mut cadence = TimerCadence::new(first, period).unwrap();
            let expected = reference_cadence(first, observed, period);
            let actual = cadence.advance_after(observed);
            assert_eq!(actual.as_ref().map_err(|e| e.to_string()), expected.as_ref().map_err(|e| e.to_string()));
            assert_eq!(cadence.next_deadline(), actual.map_or(first, |result| result.next));
            assert_eq!(period_batch(first, period, count).map_err(|e| e.to_string()), reference_batch(first, period, count).map_err(|e| e.to_string()));
        };
        let durations = [Duration::from_nanos(1), Duration::from_nanos(3), Duration::from_nanos(i64::MAX as u64),
            Duration::from_nanos(u64::MAX), Duration::from_nanos(u64::MAX) + Duration::from_nanos(1),
            Duration::new(c_long::MAX as u64, 999_999_998), Duration::new(c_long::MAX as u64, 999_999_999)];
        for first in durations {
            for observed in durations {
                for period in durations.into_iter().chain([Duration::MAX]) {
                    for count in [NonZeroU64::MIN, NonZeroU64::new(3).unwrap(), NonZeroU64::MAX] {
                        check(first, observed, period, count);
                    }
                }
            }
        }
        let mut seed = 0x1720_u64;
        for _ in 0..10_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let first = Duration::from_nanos((seed >> 32).max(1));
            let observed = Duration::from_nanos(seed.max(1));
            let period = Duration::from_nanos((seed % 1_000_000_000).max(1));
            check(first, observed, period, NonZeroU64::new((seed >> 16).max(1)).unwrap());
        }
    }

    #[test]
    fn kernel_coalesced_expirations_retain_the_absolute_earmark() {
        let clock = TimerClock::Monotonic;
        let interval = Duration::from_millis(10);
        let first = TimerDeadline::at(clock, clock.now().unwrap() - Duration::from_millis(55)).unwrap();
        let mut timer = PhaseAlignedTimer::new(first, interval).unwrap();
        let ready = crate::native::fence_wait::wait_until_ready(
            Duration::from_millis(200),
            std::time::Instant::now,
            |ms| crate::native::fence_wait::read_or_terminal_once(timer.timer.as_fd(), ms),
        ).unwrap();
        assert!(ready);
        let batch = timer.read_due().unwrap().unwrap();
        assert!(batch.expirations.get() >= 5);
        let count = u32::try_from(batch.expirations.get()).unwrap();
        assert_eq!(batch.latest_due.elapsed_timestamp(), first.elapsed_timestamp() + interval * (count - 1));
        assert_eq!(batch.next_due.elapsed_timestamp(), first.elapsed_timestamp() + interval * count);
        timer.stop().unwrap();
        assert!(timer.read_due().unwrap().is_none());
        assert!(timer.timer.read_expirations().unwrap().is_none());
    }

    #[test]
    fn brackets_process_cpu_without_assuming_one_core_or_point_samples() {
        let n = Duration::from_nanos;
        let before = ProcessCpuSample::checked(n(100), n(250), n(103), n(3)).unwrap();
        let after = ProcessCpuSample::checked(n(110), n(270), n(111), n(3)).unwrap();
        let interval = after.since(before).unwrap();
        assert_eq!(interval.process_cpu, n(20));
        assert_eq!((interval.elapsed_min, interval.elapsed_max), (n(7), n(11)));
        let (low, high) = interval.core_equivalents().unwrap();
        assert!(low > 1.0 && high >= low);
        assert!(before.since(after).is_err());
        let touching = ProcessCpuSample::checked(n(103), n(251), n(104), n(3)).unwrap();
        assert!(touching.since(before).unwrap().core_equivalents().is_none());
        assert_eq!(
            ProcessCpuSample::checked(n(100), n(3), n(104), n(3))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(ProcessCpuSample::checked(n(103), n(250), n(102), n(3)).is_err());
    }

    #[test]
    fn replacement_returns_previous_kernel_schedule_and_clears_old_ticks() {
        let clock = TimerClock::Monotonic;
        let mut timer = NativeTimer::new(clock).unwrap();
        let past = TimerDeadline::at(clock, Duration::from_nanos(1)).unwrap();
        let period = Duration::from_secs(5);
        timer.arm_at(past, Some(period)).unwrap();
        let later = TimerDeadline::after(clock, Duration::from_secs(60)).unwrap();
        let wrong = TimerDeadline::after(TimerClock::BootTime, period).unwrap();
        assert_eq!(
            timer.replace_at(wrong, None).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            timer.replace_at(later, Some(Duration::ZERO)).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let old = timer.replace_at(later, None).unwrap();
        assert_eq!(old.interval, Some(period));
        assert!(old.remaining.is_some_and(|remaining| remaining <= period));
        assert_eq!(timer.read_expirations().unwrap(), None);
        let old = timer.disarm_with_previous().unwrap();
        assert!(old.remaining.is_some());
        assert_eq!(old.interval, None);
        assert_eq!(
            timer.disarm_with_previous().unwrap(),
            TimerSchedule { remaining: None, interval: None }
        );
    }

    #[test]
    fn absolute_sleep_reuses_the_timestamp_and_uses_returned_errno() {
        let at = encode(Duration::new(18, 23)).unwrap();
        let mut returns = [EINTR, EINTR, 0].into_iter();
        retry_absolute_sleep(&at, |request| {
            assert_eq!((request.seconds, request.nanos), (18, 23));
            returns.next().unwrap()
        }).unwrap();
        assert!(returns.next().is_none());
        assert_eq!(retry_absolute_sleep(&at, |_| 22).unwrap_err().raw_os_error(), Some(22));
    }

    #[test]
    fn constant_time_cadence_preserves_phase_and_rejects_clock_or_range_mismatch() {
        let at = |n| TimerDeadline::at(TimerClock::Monotonic, Duration::from_nanos(n)).unwrap();
        let first = at(10);
        let mut cadence = TimerCadence::new(first, Duration::from_nanos(3)).unwrap();
        assert!(TimerCadence::new(first, Duration::ZERO).is_err());
        assert_eq!(cadence.advance_after(at(9)).unwrap(), TimerCadenceAdvance {
            next: first, elapsed_deadlines: 0,
        });
        let thousand = cadence.advance_after(at(3009)).unwrap();
        assert_eq!(thousand, TimerCadenceAdvance { next: at(3010), elapsed_deadlines: 1000 });
        assert_eq!(cadence.advance_after(at(3010)).unwrap().next, at(3013));
        let foreign = TimerDeadline::at(TimerClock::BootTime, Duration::from_nanos(9000)).unwrap();
        assert!(cadence.advance_after(foreign).is_err());
        assert_eq!(cadence.next_deadline(), at(3013));
        let edge = TimerDeadline::at(TimerClock::Monotonic,
            Duration::new(c_long::MAX as u64, 999_999_999)).unwrap();
        let mut limit = TimerCadence::new(edge, Duration::from_nanos(1)).unwrap();
        assert!(limit.advance_after(edge).is_err());
        assert_eq!(limit.next_deadline(), edge);

        let mut wide = TimerCadence::new(at(1), Duration::from_nanos(3)).unwrap();
        let far = TimerDeadline::at(TimerClock::Monotonic, Duration::from_secs(1_000_000)).unwrap();
        let advanced = wide.advance_after(far).unwrap();
        assert_eq!(advanced.elapsed_deadlines, 333_333_333_333_334);
        assert_eq!(advanced.next.elapsed_timestamp(), Duration::new(1_000_000, 3));
    }

    #[test]
    fn native_worker_sleep_observes_both_elapsed_clock_deadlines() {
        for clock in [TimerClock::Monotonic, TimerClock::BootTime] {
            let deadline = TimerDeadline::after(clock, Duration::from_millis(2)).unwrap();
            deadline.sleep_on_current_thread().unwrap();
            assert!(clock.now().unwrap() >= deadline.elapsed_timestamp());
            deadline.sleep_on_current_thread().unwrap();
        }
    }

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
