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
#[non_exhaustive]
pub enum CameraTimestampProjectionError {
    MissingSource,
    UnsupportedSource(CameraTimestampSource),
    OutOfRange,
}
impl core::fmt::Display for CameraTimestampProjectionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::MissingSource => f.write_str("The camera did not report its timestamp source; read SENSOR_INFO_TIMESTAMP_SOURCE first"),
            Self::UnsupportedSource(source) => write!(f, "This camera stamps frames with {source:?}, which has no monotonic mapping; compare those timestamps only with each other"),
            Self::OutOfRange => f.write_str("The timestamp is outside the measured boot-time offset; take a fresh clock sample"),
        }
    }
}
impl std::error::Error for CameraTimestampProjectionError {}

/// What two bracketed observations establish about the boot-time offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockOffsetChange {
    /// The ranges share a possible offset. This does not prove no suspend.
    Overlapping { at_most: Duration },
    /// Nonoverlapping ranges bound a definite positive offset increase.
    Advanced { at_least: Duration, at_most: Duration },
    /// The later range is wholly below the earlier one. Do not use the pair
    /// as chronologically ordered observations from one boot.
    IncompatibleOrder,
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

    /// Compare a freshly sampled offset with an earlier observation from
    /// the same boot. A confirmed increase invalidates old projections for
    /// the later clock epoch. Overlap is inconclusive, not a freshness proof.
    /// This neither forces nor identifies a suspend event.
    pub fn offset_change_since(self, earlier: Self) -> ClockOffsetChange {
        if self.highest_offset_ns < earlier.lowest_offset_ns {
            return ClockOffsetChange::IncompatibleOrder;
        }
        // All endpoints are nonnegative and derived from actual Duration
        // endpoints. Their nonnegative differences fit in Duration.
        let at_most = offset_duration(self.highest_offset_ns - earlier.lowest_offset_ns);
        if self.lowest_offset_ns > earlier.highest_offset_ns {
            ClockOffsetChange::Advanced {
                at_least: offset_duration(self.lowest_offset_ns - earlier.highest_offset_ns),
                at_most,
            }
        } else {
            ClockOffsetChange::Overlapping { at_most }
        }
    }

    pub fn uncertainty(self) -> Duration {
        // Offset bounds are nonnegative and bounded by an actual Duration;
        // their difference is representable as a Duration.
        offset_duration(self.highest_offset_ns - self.lowest_offset_ns)
    }
}

/// One short wall-clock read bracketed by monotonic observations.
/// This is not an estimate of elapsed time or a persistent clock offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealtimeClockSample {
    before: Duration,
    wall_ns: i128,
    after: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RealtimeProjectionError {
    InvalidTimestamp,
    UnorderedSamples,
    WindowTooWide,
    OutsideBracket,
    InconsistentClock,
}
impl core::fmt::Display for RealtimeProjectionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidTimestamp => f.write_str("Pass a wall-clock time with nanoseconds below 1,000,000,000"),
            Self::UnorderedSamples => f.write_str("Pass the earlier clock sample first"),
            Self::WindowTooWide => f.write_str("The two clock samples are farther apart than the allowed window; take them closer together or allow a wider window"),
            Self::OutsideBracket => f.write_str("The wall-clock time is not between the two samples; take samples that bracket it"),
            Self::InconsistentClock => f.write_str("The wall clock moved differently from the monotonic clock between the samples, so it was adjusted; take new samples"),
        }
    }
}
impl std::error::Error for RealtimeProjectionError {}

impl RealtimeClockSample {
    /// Read CLOCK_REALTIME through SystemTime between two CLOCK_MONOTONIC
    /// reads. Refuse an unexpectedly slow sampling window.
    pub fn sample(max_probe: Duration) -> io::Result<Self> {
        let before = TimerClock::Monotonic.now()?;
        let wall_ns = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            Ok(value) => ns(value),
            Err(before_epoch) => -ns(before_epoch.duration()),
        };
        let after = TimerClock::Monotonic.now()?;
        let span = after.checked_sub(before)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "wall probe monotonic clock regressed"))?;
        if span > max_probe {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "wall probe exceeded its bracket"));
        }
        Ok(Self { before, wall_ns, after })
    }

    /// Project a kernel software receive timestamp captured between these
    /// two short observations. Samples must not overlap. Refuse an older
    /// queued datagram, a too-wide interval or disagreement about the
    /// clock offset; agreeing offsets do not prove no clock adjustment.
    /// Keep the bracket local to the operation and discard it after any
    /// clock change or suspend. The result is conditional, not latency.
    #[cfg(any(target_os = "android", all(target_os = "linux",
        any(target_arch = "x86_64", target_arch = "x86", target_arch = "arm", target_arch = "aarch64"))))]
    #[cfg(feature = "net-tools")]
    pub fn datagram_to_monotonic(
        self, later: Self, received: super::DatagramRealtime, maximum_window: Duration,
    ) -> Result<MonotonicTimestampRange, RealtimeProjectionError> {
        if received.nanoseconds >= 1_000_000_000 {
            return Err(RealtimeProjectionError::InvalidTimestamp);
        }
        let wall = i128::from(received.seconds) * 1_000_000_000 + i128::from(received.nanoseconds);
        self.project_wall_ns(later, wall, maximum_window)
    }

    #[cfg(any(target_os = "android", test))]
    #[cfg(any(test, feature = "net-tools"))]
    fn project_wall_ns(
        self, later: Self, wall_ns: i128, maximum_window: Duration,
    ) -> Result<MonotonicTimestampRange, RealtimeProjectionError> {
        use RealtimeProjectionError::*;
        if self.after > later.before || self.wall_ns > later.wall_ns {
            return Err(UnorderedSamples);
        }
        if later.after - self.before > maximum_window {
            return Err(WindowTooWide);
        }
        if !(self.wall_ns..=later.wall_ns).contains(&wall_ns) {
            return Err(OutsideBracket);
        }
        let smallest = (self.wall_ns - ns(self.after)).max(later.wall_ns - ns(later.after));
        let largest = (self.wall_ns - ns(self.before)).min(later.wall_ns - ns(later.before));
        if smallest > largest {
            return Err(InconsistentClock);
        }
        let earliest = to_duration(wall_ns - largest).ok_or(InconsistentClock)?.max(self.before);
        let latest = to_duration(wall_ns - smallest).ok_or(InconsistentClock)?.min(later.after);
        if earliest > latest {
            return Err(InconsistentClock);
        }
        Ok(MonotonicTimestampRange { earliest, latest })
    }
}

#[cfg(test)]
mod realtime_tests {
    use super::*;

    #[test]
    fn realtime_bracket_keeps_uncertainty_and_rejects_stale_packets_or_clock_steps() {
        let d = Duration::from_nanos;
        let start = RealtimeClockSample { before: d(100), wall_ns: 1_100, after: d(102) };
        let end = RealtimeClockSample { before: d(110), wall_ns: 1_110, after: d(113) };
        assert_eq!(start.project_wall_ns(end, 1_105, d(20)),
            Ok(MonotonicTimestampRange { earliest: d(105), latest: d(107) }));
        assert_eq!(start.project_wall_ns(end, 1_099, d(20)), Err(RealtimeProjectionError::OutsideBracket));
        assert_eq!(start.project_wall_ns(end, 1_105, d(10)), Err(RealtimeProjectionError::WindowTooWide));
        let jumped = RealtimeClockSample { wall_ns: 1_250, ..end };
        assert_eq!(start.project_wall_ns(jumped, 1_120, d(20)), Err(RealtimeProjectionError::InconsistentClock));
    }
}

fn offset_duration(nonnegative: i128) -> Duration {
    if let Ok(nanos) = u64::try_from(nonnegative) {
        return Duration::from_nanos(nanos);
    }
    let nanos = nonnegative as u128;
    Duration::new(
        (nanos / 1_000_000_000) as u64,
        (nanos % 1_000_000_000) as u32,
    )
}

fn ns(value: Duration) -> i128 {
    // Largest Duration (u64 seconds plus nanoseconds) fits i128 nanoseconds.
    value.as_nanos() as i128
}

fn to_duration(value: i128) -> Option<Duration> {
    // Ordinary elapsed clock readings fit the native nanosecond width.
    // Keep the wide path for all larger Duration endpoints, and reject
    // negative or unrepresentable values exactly as before.
    if let Ok(nanos) = u64::try_from(value) {
        return Some(Duration::from_nanos(nanos));
    }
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
    fn compared_clock_ranges_bound_only_definite_advances() {
        let sample = |lowest_offset_ns, highest_offset_ns| NativeClockCorrelation {
            lowest_offset_ns, highest_offset_ns,
        };
        let before = sample(10, 13);
        assert_eq!(sample(17, 20).offset_change_since(before), ClockOffsetChange::Advanced {
            at_least: n(4), at_most: n(10),
        });
        assert_eq!(sample(13, 16).offset_change_since(before), ClockOffsetChange::Overlapping { at_most: n(6) });
        assert_eq!(sample(7, 10).offset_change_since(before), ClockOffsetChange::Overlapping { at_most: Duration::ZERO });
        assert_eq!(sample(5, 9).offset_change_since(before), ClockOffsetChange::IncompatibleOrder);
        assert_eq!(before.offset_change_since(before), ClockOffsetChange::Overlapping { at_most: n(3) });
    }

    #[test]
    fn fresh_native_samples_are_chronological_without_forcing_suspend() {
        let first = NativeClockCorrelation::sample(Duration::from_millis(250)).unwrap();
        let second = NativeClockCorrelation::sample(Duration::from_millis(250)).unwrap();
        assert_eq!(first.offset_change_since(first), ClockOffsetChange::Overlapping { at_most: first.uncertainty() });
        match second.offset_change_since(first) {
            ClockOffsetChange::Overlapping { .. } => {}
            ClockOffsetChange::Advanced { at_least, at_most } => assert!(!at_least.is_zero() && at_least <= at_most),
            ClockOffsetChange::IncompatibleOrder => panic!("native offset unexpectedly regressed"),
        }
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

#[cfg(test)]
#[test]
fn clock_duration_conversion_keeps_native_and_wide_boundaries() {
    fn reference(value: i128) -> Option<Duration> {
        let ns = u128::try_from(value).ok()?;
        let seconds = u64::try_from(ns / 1_000_000_000).ok()?;
        Some(Duration::new(seconds, (ns % 1_000_000_000) as u32))
    }
    let max = Duration::MAX.as_nanos() as i128;
    let check = |n| {
        let expected = reference(n);
        assert_eq!(to_duration(n), expected);
        if let Some(duration) = expected {
            // offset_duration is only called for finite, nonnegative
            // differences between correlation bounds.
            assert_eq!(offset_duration(n), duration);
        }
    };
    for n in [i128::MIN, -1, 0, 1, 999_999_999, 1_000_000_000, i64::MAX as i128,
        u64::MAX as i128 - 1, u64::MAX as i128, u64::MAX as i128 + 1,
        max - 1, max, max + 1, i128::MAX] {
        check(n);
    }
    let mut seed = 0x7844_1515_u128;
    for _ in 0..10_000 {
        seed = seed.wrapping_mul(0xda942042e4dd58b5).wrapping_add(1);
        check(seed as u64 as i128);
        check((seed % (max as u128 + 1)) as i128);
        check(seed as i128);
    }
}
