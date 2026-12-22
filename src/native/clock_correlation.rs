//! Bounded correlation of app-owned Android elapsed clock readings.
use super::{CameraTimestampSource, TimerClock};
use std::{io, time::Duration};

/// Range of plausible CLOCK_MONOTONIC timestamps, not an exact instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonotonicTimestampRange {
    pub earliest: Duration,
    pub latest: Duration,
}

/// Range of plausible Android elapsed-realtime / CLOCK_BOOTTIME values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootTimestampRange {
    pub earliest: Duration,
    pub latest: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraTimestampProjectionError {
    MissingSource,
    UnsupportedSource(CameraTimestampSource),
    OutOfRange,
}

/// Short-lived observation of the offset between CLOCK_BOOTTIME and
/// CLOCK_MONOTONIC. Use only within the same no-suspend epoch as your
/// timestamps. Re-sample after suspend/resume; this is not a sync service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeClockCorrelation {
    lowest_offset_ns: i128,
    highest_offset_ns: i128,
}

impl NativeClockCorrelation {
    /// Bracket two independent boot-time reads with monotonic readings.
    /// Intersect the two plausible offsets; reject a too-wide read window
    /// or inconsistent samples rather than guessing a conversion.
    pub fn sample(max_window: Duration) -> io::Result<Self> {
        correlate(
            [
                TimerClock::Monotonic.now()?,
                TimerClock::BootTime.now()?,
                TimerClock::Monotonic.now()?,
                TimerClock::BootTime.now()?,
                TimerClock::Monotonic.now()?,
            ],
            max_window,
        )
    }

    /// Translate a boot-time value to a monotonic interval. None means the
    /// interval cannot be represented. This cannot detect a later suspend
    /// or assign a clock domain to an arbitrary platform timestamp.
    pub fn boot_to_monotonic(self, boot_time: Duration) -> Option<MonotonicTimestampRange> {
        let boot = ns(boot_time);
        Some(MonotonicTimestampRange {
            earliest: to_duration(boot.checked_sub(self.highest_offset_ns)?)?,
            latest: to_duration(boot.checked_sub(self.lowest_offset_ns)?)?,
        })
    }

    /// Translate an Android monotonic value, such as an app AAudio
    /// timestamp, into the elapsed-realtime clock bound. The same
    /// no-suspend-epoch constraint applies in both directions.
    pub fn monotonic_to_boot(self, monotonic_time: Duration) -> Option<BootTimestampRange> {
        let monotonic = ns(monotonic_time);
        Some(BootTimestampRange {
            earliest: to_duration(monotonic.checked_add(self.lowest_offset_ns)?)?,
            latest: to_duration(monotonic.checked_add(self.highest_offset_ns)?)?,
        })
    }

    /// Bridge a camera SENSOR_TIMESTAMP to the monotonic domain only when
    /// its declared source is genuinely elapsed realtime. Missing or
    /// camera-local sources cannot safely borrow this system correlation.
    pub fn camera_to_monotonic(
        self,
        source: Option<CameraTimestampSource>,
        timestamp: Duration,
    ) -> Result<MonotonicTimestampRange, CameraTimestampProjectionError> {
        match source {
            Some(CameraTimestampSource::BootTime) => self
                .boot_to_monotonic(timestamp)
                .ok_or(CameraTimestampProjectionError::OutOfRange),
            Some(other) => Err(CameraTimestampProjectionError::UnsupportedSource(other)),
            None => Err(CameraTimestampProjectionError::MissingSource),
        }
    }

    pub fn uncertainty(self) -> Duration {
        // Offset bounds are nonnegative and bounded by an actual Duration;
        // their difference is representable as a Duration.
        let nanos = (self.highest_offset_ns - self.lowest_offset_ns) as u128;
        Duration::new(
            (nanos / 1_000_000_000) as u64,
            (nanos % 1_000_000_000) as u32,
        )
    }
}

fn ns(value: Duration) -> i128 {
    // Largest Duration (u64 seconds plus nanoseconds) fits i128 nanoseconds.
    value.as_nanos() as i128
}

fn to_duration(value: i128) -> Option<Duration> {
    let nanos = u128::try_from(value).ok()?;
    let seconds = u64::try_from(nanos / 1_000_000_000).ok()?;
    Some(Duration::new(seconds, (nanos % 1_000_000_000) as u32))
}

fn correlate(
    [m0, b0, m1, b1, m2]: [Duration; 5],
    max_window: Duration,
) -> io::Result<NativeClockCorrelation> {
    if m0 > m1 || m1 > m2 || b0 > b1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "native clock sample regressed",
        ));
    }
    if m2 - m0 > max_window {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "native clock sample window exceeded",
        ));
    }
    let lowest = (ns(b0) - ns(m1)).max(ns(b1) - ns(m2)).max(0);
    let highest = (ns(b0) - ns(m0)).min(ns(b1) - ns(m1));
    if lowest > highest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "native clock offset changed during sampling",
        ));
    }
    Ok(NativeClockCorrelation {
        lowest_offset_ns: lowest,
        highest_offset_ns: highest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(value: u64) -> Duration {
        Duration::from_nanos(value)
    }

    #[test]
    fn intersection_and_inverse_preserve_uncertainty() {
        let clocks = correlate([100, 202, 104, 208, 110].map(n), n(10)).unwrap();
        assert_eq!(clocks.uncertainty(), n(4));
        assert_eq!(
            clocks.boot_to_monotonic(n(208)),
            Some(MonotonicTimestampRange {
                earliest: n(106),
                latest: n(110),
            })
        );
        assert_eq!(clocks.boot_to_monotonic(n(50)), None);
    }

    #[test]
    fn source_gate_and_reverse_projection_keep_distinct_clock_domains() {
        let clocks = correlate([100, 202, 104, 208, 110].map(n), n(10)).unwrap();
        assert_eq!(
            clocks.monotonic_to_boot(n(108)),
            Some(BootTimestampRange {
                earliest: n(206),
                latest: n(210),
            })
        );
        assert_eq!(clocks.monotonic_to_boot(Duration::MAX), None);
        assert_eq!(
            clocks
                .camera_to_monotonic(Some(CameraTimestampSource::BootTime), n(208))
                .ok(),
            clocks.boot_to_monotonic(n(208))
        );
        assert_eq!(
            clocks.camera_to_monotonic(None, n(208)),
            Err(CameraTimestampProjectionError::MissingSource)
        );
        assert_eq!(
            clocks.camera_to_monotonic(Some(CameraTimestampSource::CameraLocal), n(208)),
            Err(CameraTimestampProjectionError::UnsupportedSource(
                CameraTimestampSource::CameraLocal
            ))
        );
        assert_eq!(
            clocks.camera_to_monotonic(Some(CameraTimestampSource::BootTime), n(10)),
            Err(CameraTimestampProjectionError::OutOfRange)
        );
    }

    #[test]
    fn rejects_inconsistent_windows_not_just_regressing_clocks() {
        assert_eq!(
            correlate([100, 202, 104, 500, 110].map(n), n(10))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            correlate([100, 202, 104, 208, 110].map(n), n(9))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            correlate([100, 202, 98, 208, 110].map(n), n(12))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn native_elapsed_reads_bracket_the_translated_boot_time() {
        let before = TimerClock::Monotonic.now().unwrap();
        let boot = TimerClock::BootTime.now().unwrap();
        let after = TimerClock::Monotonic.now().unwrap();
        let sample = NativeClockCorrelation::sample(Duration::from_secs(1)).unwrap();
        let projected = sample.boot_to_monotonic(boot).unwrap();
        assert!(projected.earliest <= after && before <= projected.latest);
    }
}
