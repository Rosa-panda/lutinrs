//! Checked range reported by the EGL config, kept independent of the native driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EglSwapIntervalBounds {
    min: u32,
    max: u32,
}

impl EglSwapIntervalBounds {
    pub(super) fn from_config(min: i32, max: i32) -> Option<Self> {
        let min = u32::try_from(min).ok()?;
        let max = u32::try_from(max).ok()?;
        (min <= max).then_some(Self { min, max })
    }

    /// Lowest nonnegative count accepted by the config.
    pub fn minimum(self) -> u32 {
        self.min
    }

    /// Highest count accepted by the config.
    pub fn maximum(self) -> u32 {
        self.max
    }

    /// Validate without silently substituting a different interval.
    pub fn contains(self, interval: u32) -> bool {
        (self.min..=self.max).contains(&interval)
    }

    pub(super) fn exact_value(self, interval: u32) -> Option<i32> {
        if !self.contains(interval) {
            return None;
        }
        i32::try_from(interval).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::EglSwapIntervalBounds;

    #[test]
    fn never_passes_a_clamped_or_out_of_range_interval_to_egl() {
        let bounds = EglSwapIntervalBounds::from_config(1, 3).unwrap();
        assert_eq!((bounds.minimum(), bounds.maximum()), (1, 3));
        assert_eq!(bounds.exact_value(0), None);
        assert_eq!(bounds.exact_value(1), Some(1));
        assert!(bounds.contains(2));
        assert_eq!(bounds.exact_value(3), Some(3));
        assert_eq!(bounds.exact_value(4), None);
        assert_eq!(bounds.exact_value(u32::MAX), None);
        assert_eq!(EglSwapIntervalBounds::from_config(0, 0).unwrap().exact_value(0), Some(0));
    }

    #[test]
    fn rejects_malformed_config_ranges() {
        assert!(EglSwapIntervalBounds::from_config(-1, 1).is_none());
        assert!(EglSwapIntervalBounds::from_config(0, -1).is_none());
        assert!(EglSwapIntervalBounds::from_config(3, 1).is_none());
    }
}
