//! App-driven video adaptation. One observation per second; no network or codec I/O.
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoMode {
    P360x15,
    P540x24,
    P720x30,
    P1080x30,
    P1080x60,
    P1440x30,
}
impl VideoMode {
    /// Starting points, not guarantees of quality or device support.
    pub const fn settings(self) -> (u32, u32, u32, u32) {
        match self {
            Self::P360x15 => (640, 360, 15, 360_000),
            Self::P540x24 => (960, 540, 24, 850_000),
            Self::P720x30 => (1280, 720, 30, 1_600_000),
            Self::P1080x30 => (1920, 1080, 30, 3_000_000),
            Self::P1080x60 => (1920, 1080, 60, 5_500_000),
            Self::P1440x30 => (2560, 1440, 30, 6_000_000),
        }
    }
    pub fn frame_budget(self) -> Duration {
        Duration::from_nanos(1_000_000_000 / self.settings().2 as u64)
    }
    #[cfg(target_os = "android")]
    pub fn encoder(self, bitrate: u32) -> super::AvcSurfaceEncodeConfig {
        let (width, height, frames_per_second, _) = self.settings();
        super::AvcSurfaceEncodeConfig {
            width,
            height,
            frames_per_second,
            bitrate,
            keyframe_seconds: 2,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VideoFeedback {
    /// Estimated available VIDEO bandwidth after audio and transport overhead.
    pub available_bps: u32,
    /// Media loss, not the loss rate of a separate echo endpoint.
    pub lost_per_mille: u16,
    /// Per-frame encode work, not end-to-end or pipelined output delay.
    pub encode_time: Duration,
    pub thermal_limited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoAction {
    Keep,
    /// No viable video budget. Keep audio running independently.
    Pause,
    SetBitrate(u32),
    /// Recreate the capture/encoder pair; resume at a sync frame.
    Configure {
        mode: VideoMode,
        bitrate: u32,
    },
}

/// The app supplies a low-to-high ladder filtered by the negotiated codec,
/// camera and device. Prefer either 1080p60 or 1440p30 at the top.
pub struct VideoAdaptation {
    modes: Vec<VideoMode>,
    healthy: u8,
    overloaded: u8,
    last: Option<VideoMode>,
}
impl VideoAdaptation {
    pub fn new(modes: &[VideoMode]) -> Option<Self> {
        if modes.is_empty()
            || modes
                .windows(2)
                .any(|m| m[0].settings().3 >= m[1].settings().3)
        {
            return None;
        }
        Some(Self {
            modes: modes.to_vec(),
            healthy: 0,
            overloaded: 0,
            last: None,
        })
    }

    /// Pass the actual applied state, not the previous recommendation. A
    /// failed reconfiguration therefore never silently advances the ladder.
    pub fn update(
        &mut self,
        current: Option<(VideoMode, u32)>,
        sample: VideoFeedback,
    ) -> VideoAction {
        if current.map(|(mode, _)| mode) != self.last {
            self.last = current.map(|(mode, _)| mode);
            self.healthy = 0;
            self.overloaded = 0;
        }
        let budget = sample.available_bps / 10 * 8;
        let fit = self.modes.iter().rposition(|m| m.settings().3 <= budget);
        let Some(fit) = fit else {
            self.healthy = 0;
            return if current.is_some() {
                VideoAction::Pause
            } else {
                VideoAction::Keep
            };
        };
        let index = current.and_then(|(mode, _)| self.modes.iter().position(|&m| m == mode));
        let Some(index) = index else {
            let mode = self.modes[0];
            return VideoAction::Configure {
                mode,
                bitrate: mode.settings().3,
            };
        };
        let mode = self.modes[index];
        let busy = sample.encode_time > mode.frame_budget() || sample.lost_per_mille >= 50;
        self.overloaded = if busy {
            self.overloaded.saturating_add(1)
        } else {
            0
        };
        let healthy = !sample.thermal_limited
            && sample.lost_per_mille <= 10
            && sample.encode_time <= mode.frame_budget() * 3 / 4
            && fit > index;
        self.healthy = if healthy {
            self.healthy.saturating_add(1)
        } else {
            0
        };
        let next = if fit < index || sample.thermal_limited || self.overloaded >= 2 {
            fit.min(index.saturating_sub(1))
        } else if self.healthy >= 5 {
            index + 1
        } else {
            index
        };
        if next != index {
            self.healthy = 0;
            self.overloaded = 0;
            let mode = self.modes[next];
            return VideoAction::Configure {
                mode,
                bitrate: mode.settings().3,
            };
        }
        let nominal = mode.settings().3;
        let target = if busy || sample.thermal_limited {
            nominal * 3 / 4
        } else {
            budget.min(nominal * 5 / 4)
        };
        if current.is_some_and(|(_, applied)| applied.abs_diff(target) > applied / 10) {
            VideoAction::SetBitrate(target)
        } else {
            VideoAction::Keep
        }
    }
}
