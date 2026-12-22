//! Checked media-to-monotonic projections anchored to app-owned audio time.
use core::num::NonZeroU32;
use std::time::Duration;

/// One audio device timeline anchor in Android's monotonic clock domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackTimestamp {
    /// Stream frame index, not an interleaved sample count.
    pub frame_position: u64,
    /// Native CLOCK_MONOTONIC elapsed time, not wall time or callback arrival.
    pub monotonic_nanos: u64,
}

/// The clock requested from AAudio, not a guessed timestamp origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackClock {
    Monotonic,
    BootTime,
}

/// Native audio frame-position sample with an explicit elapsed clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockedPlaybackTimestamp {
    pub frame_position: u64,
    pub elapsed_nanos: u64,
    pub clock: PlaybackClock,
}
impl ClockedPlaybackTimestamp {
    pub const fn as_monotonic(self) -> Option<PlaybackTimestamp> {
        match self.clock {
            PlaybackClock::Monotonic => Some(PlaybackTimestamp {
                frame_position: self.frame_position,
                monotonic_nanos: self.elapsed_nanos,
            }),
            PlaybackClock::BootTime => None,
        }
    }
}

#[cfg(test)]
#[test]
fn native_playback_domains_require_explicit_conversion() {
    let boot = ClockedPlaybackTimestamp {
        frame_position: 9,
        elapsed_nanos: 72,
        clock: PlaybackClock::BootTime,
    };
    assert!(boot.as_monotonic().is_none());
    assert_eq!(
        ClockedPlaybackTimestamp {
            clock: PlaybackClock::Monotonic,
            ..boot
        }
        .as_monotonic(),
        Some(PlaybackTimestamp {
            frame_position: 9,
            monotonic_nanos: 72
        })
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaClockError {
    BeforeMediaOrigin,
    OutsideProjectionWindow,
    OutOfRange,
}
impl core::fmt::Display for MediaClockError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for MediaClockError {}

/// A nominal 1× audio-to-monotonic anchor. Not a playback rate estimator:
/// callers refresh it from the active stream, and rebuild it after seek,
/// route/codec replacement, discontinuity or rate change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioMediaClock {
    media_at_sample: Duration,
    monotonic_at_sample: Duration,
}
impl AudioMediaClock {
    /// Tie a native playback sample to an explicitly known stream frame
    /// and its media PTS. Account for initial silence/seek separately; frame
    /// zero is not implicitly assigned media time zero.
    pub fn new(
        sample: PlaybackTimestamp,
        media_origin_frame: u64,
        media_origin_pts: Duration,
        rate: NonZeroU32,
    ) -> Result<Self, MediaClockError> {
        let frames = sample
            .frame_position
            .checked_sub(media_origin_frame)
            .ok_or(MediaClockError::BeforeMediaOrigin)?;
        let ns = u128::from(frames) * 1_000_000_000 / u128::from(rate.get());
        let elapsed = Duration::new(
            u64::try_from(ns / 1_000_000_000).map_err(|_| MediaClockError::OutOfRange)?,
            (ns % 1_000_000_000) as u32,
        );
        Ok(Self {
            media_at_sample: media_origin_pts
                .checked_add(elapsed)
                .ok_or(MediaClockError::OutOfRange)?,
            monotonic_at_sample: Duration::from_nanos(sample.monotonic_nanos),
        })
    }

    /// Project a video PTS to elapsed CLOCK_MONOTONIC at nominal 1× rate.
    /// Refuses PTSs farther than the caller's window on either side. This
    /// bounds extrapolation, not sample age or accuracy; reacquire samples
    /// on the active stream. The result can precede now; late frame policy
    /// remains with the application.
    pub fn target_monotonic(
        self,
        media_pts: Duration,
        max_projection: Duration,
    ) -> Result<Duration, MediaClockError> {
        let distance = self.media_at_sample.abs_diff(media_pts);
        if distance > max_projection {
            return Err(MediaClockError::OutsideProjectionWindow);
        }
        let target = if media_pts >= self.media_at_sample {
            self.monotonic_at_sample.checked_add(distance)
        } else {
            self.monotonic_at_sample.checked_sub(distance)
        };
        target.ok_or(MediaClockError::OutOfRange)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_actual_played_frame_from_nonzero_origin_in_both_directions() {
        let m = Duration::from_millis;
        let clock = AudioMediaClock::new(
            PlaybackTimestamp {
                frame_position: 4_900,
                monotonic_nanos: 900_000_000,
            },
            100,
            m(400),
            NonZeroU32::new(48_000).unwrap(),
        )
        .unwrap();
        assert_eq!(clock.target_monotonic(m(500), Duration::ZERO), Ok(m(900)));
        assert_eq!(clock.target_monotonic(m(550), m(50)), Ok(m(950)));
        assert_eq!(clock.target_monotonic(m(450), m(50)), Ok(m(850)));
        assert_eq!(
            clock.target_monotonic(m(449), m(50)),
            Err(MediaClockError::OutsideProjectionWindow)
        );
    }

    #[test]
    fn rejects_samples_before_origin_and_limits_arithmetic() {
        let sample = PlaybackTimestamp {
            frame_position: 1,
            monotonic_nanos: 20,
        };
        let rate = NonZeroU32::new(1).unwrap();
        assert_eq!(
            AudioMediaClock::new(sample, 2, Duration::ZERO, rate),
            Err(MediaClockError::BeforeMediaOrigin)
        );
        assert_eq!(
            AudioMediaClock::new(sample, 0, Duration::MAX, rate),
            Err(MediaClockError::OutOfRange)
        );
        let clock = AudioMediaClock::new(sample, 0, Duration::ZERO, rate).unwrap();
        assert_eq!(
            clock.target_monotonic(Duration::ZERO, Duration::MAX),
            Err(MediaClockError::OutOfRange)
        );
    }

    #[test]
    fn fractional_frame_period_rounds_once_not_per_frame() {
        let rate = NonZeroU32::new(44_100).unwrap();
        let clock = AudioMediaClock::new(
            PlaybackTimestamp {
                frame_position: 44_099,
                monotonic_nanos: 1_000_000_000,
            },
            0,
            Duration::ZERO,
            rate,
        )
        .unwrap();
        let media_anchor = Duration::from_nanos(999_977_324);
        assert_eq!(
            clock.target_monotonic(media_anchor, Duration::ZERO),
            Ok(Duration::from_secs(1))
        );
    }
}
