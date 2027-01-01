//! Checked Android work timing in the monotonic clock domain.
use super::{NativeWorkTiming, TimerClock, TimerDeadline};
use core::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WorkBreakdownError {
    WrongClock,
    InvalidElapsed,
    InvalidComponent,
    MissingMeasurement,
    TimestampOverflow,
}
impl core::fmt::Display for WorkBreakdownError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongClock => f.write_str("Measure the work start with the monotonic clock (TimerClock::Monotonic)"),
            Self::InvalidElapsed => f.write_str("Pass an elapsed time greater than zero that fits in i64 nanoseconds"),
            Self::InvalidComponent => f.write_str("Pass CPU and GPU durations that are nonzero when present and fit in i64 nanoseconds"),
            Self::MissingMeasurement => f.write_str("Report at least one of CPU or GPU duration"),
            Self::TimestampOverflow => f.write_str("The work start plus elapsed time does not fit in i64 nanoseconds; report a shorter span"),
        }
    }
}
impl std::error::Error for WorkBreakdownError {}

/// Monotonic start, wall duration and independently measured CPU/GPU cost.
/// This representation never chooses synthetic timings to influence Android.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeWorkBreakdown {
    pub(super) start_ns: i64,
    pub(super) elapsed_ns: i64,
    pub(super) cpu_ns: i64,
    pub(super) gpu_ns: i64,
}

impl NativeWorkBreakdown {
    /// Construct from app-measured work. An absent component is encoded as
    /// not measured rather than assumed equal to total time.
    pub fn new(
        start: TimerDeadline,
        elapsed: Duration,
        cpu: Option<Duration>,
        gpu: Option<Duration>,
    ) -> Result<Self, WorkBreakdownError> {
        if start.clock() != TimerClock::Monotonic {
            return Err(WorkBreakdownError::WrongClock);
        }
        Self::checked(start.elapsed_timestamp(), elapsed, cpu, gpu)
    }

    /// Build a CPU-only report from the actual calling-thread measurement.
    pub fn from_cpu_measurement(timing: NativeWorkTiming) -> Result<Self, WorkBreakdownError> {
        Self::checked(
            timing.monotonic_start,
            timing.elapsed,
            Some(timing.thread_cpu),
            None,
        )
    }

    fn checked(
        start: Duration,
        elapsed: Duration,
        cpu: Option<Duration>,
        gpu: Option<Duration>,
    ) -> Result<Self, WorkBreakdownError> {
        let start_ns =
            i64::try_from(start.as_nanos()).map_err(|_| WorkBreakdownError::TimestampOverflow)?;
        if start_ns == 0 {
            return Err(WorkBreakdownError::TimestampOverflow);
        }
        let elapsed_ns =
            i64::try_from(elapsed.as_nanos()).map_err(|_| WorkBreakdownError::InvalidElapsed)?;
        if elapsed_ns == 0 {
            return Err(WorkBreakdownError::InvalidElapsed);
        }
        start_ns
            .checked_add(elapsed_ns)
            .ok_or(WorkBreakdownError::TimestampOverflow)?;
        let component = |value: Option<Duration>| -> Result<i64, WorkBreakdownError> {
            match value {
                None => Ok(0),
                Some(value) if value.is_zero() => Err(WorkBreakdownError::InvalidComponent),
                Some(value) => i64::try_from(value.as_nanos())
                    .map_err(|_| WorkBreakdownError::InvalidComponent),
            }
        };
        let (cpu_ns, gpu_ns) = (component(cpu)?, component(gpu)?);
        // AOSP checks whether the signed sum is positive; keep it in the
        // native domain before dispatch even when both fields individually fit.
        if cpu_ns
            .checked_add(gpu_ns)
            .ok_or(WorkBreakdownError::InvalidComponent)?
            == 0
        {
            return Err(WorkBreakdownError::MissingMeasurement);
        }
        Ok(Self {
            start_ns,
            elapsed_ns,
            cpu_ns,
            gpu_ns,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_clock_and_measured_component_semantics() {
        let start = TimerDeadline::at(TimerClock::Monotonic, Duration::from_nanos(123)).unwrap();
        let other = TimerDeadline::at(TimerClock::BootTime, Duration::from_nanos(123)).unwrap();
        let elapsed = Duration::from_nanos(20);
        let cpu = Duration::from_nanos(13);
        assert_eq!(
            NativeWorkBreakdown::new(start, elapsed, Some(cpu), None).unwrap(),
            NativeWorkBreakdown {
                start_ns: 123,
                elapsed_ns: 20,
                cpu_ns: 13,
                gpu_ns: 0
            }
        );
        assert_eq!(
            NativeWorkBreakdown::new(other, elapsed, Some(cpu), None),
            Err(WorkBreakdownError::WrongClock)
        );
        assert_eq!(
            NativeWorkBreakdown::new(start, elapsed, None, None),
            Err(WorkBreakdownError::MissingMeasurement)
        );
        assert_eq!(
            NativeWorkBreakdown::new(start, elapsed, Some(Duration::ZERO), None),
            Err(WorkBreakdownError::InvalidComponent)
        );
        assert_eq!(
            NativeWorkBreakdown::new(
                start,
                elapsed,
                Some(Duration::from_nanos(i64::MAX as u64)),
                Some(Duration::from_nanos(1)),
            ),
            Err(WorkBreakdownError::InvalidComponent),
        );
    }
}
