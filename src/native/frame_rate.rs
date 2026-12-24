//! Typed Android window frame-rate preference. A hint is not a display mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum FrameRateCompatibility {
    Adaptive = 0,
    FixedSource = 1,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum FrameRateSwitch {
    SeamlessOnly = 0,
    AllowDisruption = 1,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameRateHint {
    hz: f32,
    compatibility: FrameRateCompatibility,
    switching: FrameRateSwitch,
}
impl FrameRateHint {
    /// Set an intended positive rate. Zero is reserved for explicitly
    /// clearing a window hint; NaN and infinities are never sent to Android.
    pub fn new(
        hz: f32,
        compatibility: FrameRateCompatibility,
        switching: FrameRateSwitch,
    ) -> Option<Self> {
        (hz.is_finite() && hz > 0.0).then_some(Self {
            hz,
            compatibility,
            switching,
        })
    }

    pub fn hz(self) -> f32 {
        self.hz
    }

    pub fn compatibility(self) -> FrameRateCompatibility {
        self.compatibility
    }

    pub fn switching(self) -> FrameRateSwitch {
        self.switching
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_uses_nonpositive_or_nonfinite_android_rate() {
        let make = |hz| {
            FrameRateHint::new(
                hz,
                FrameRateCompatibility::FixedSource,
                FrameRateSwitch::SeamlessOnly,
            )
        };
        for bad in [0.0, -0.0, -24.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(make(bad).is_none());
        }
        let rate = make(24000.0 / 1001.0).unwrap();
        assert_eq!(rate.hz(), 24000.0 / 1001.0);
        assert_eq!(rate.compatibility(), FrameRateCompatibility::FixedSource);
        assert_eq!(rate.switching(), FrameRateSwitch::SeamlessOnly);
    }
}
