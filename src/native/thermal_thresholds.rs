//! Validated snapshots of public Android thermal headroom thresholds.
use super::NativeThermalStatus;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeThermalThresholds {
    values: [Option<f32>; 7],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ThermalThresholdError {
    InvalidStatus,
    InvalidHeadroom,
    DuplicateStatus,
    UnorderedHeadroom,
}
impl core::fmt::Display for ThermalThresholdError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidStatus => f.write_str("Android reported a thermal status outside NONE..SHUTDOWN; treat thresholds as unreported"),
            Self::InvalidHeadroom => f.write_str("Android reported a negative or non-finite headroom threshold; treat thresholds as unreported"),
            Self::DuplicateStatus => f.write_str("Android reported the same thermal status twice; treat thresholds as unreported"),
            Self::UnorderedHeadroom => f.write_str("Android reported headroom thresholds that do not rise with status; treat thresholds as unreported"),
        }
    }
}
impl std::error::Error for ThermalThresholdError {}

impl NativeThermalThresholds {
    /// Validate sparse thresholds without inferring defaults for omitted states.
    pub fn from_values(
        rows: impl IntoIterator<Item = (NativeThermalStatus, f32)>,
    ) -> Result<Self, ThermalThresholdError> {
        Self::decode(rows, false)
    }

    /// Android 15's framework stores absent levels as NaN; its NDK
    /// implementation copies those slots as-is into the borrowed table.
    #[cfg(any(target_os = "android", test))]
    pub(super) fn from_android_15_rows(
        rows: impl IntoIterator<Item = (NativeThermalStatus, f32)>,
    ) -> Result<Option<Self>, ThermalThresholdError> {
        let table = Self::decode(rows, true)?;
        Ok(table.values.iter().any(Option::is_some).then_some(table))
    }

    fn decode(
        rows: impl IntoIterator<Item = (NativeThermalStatus, f32)>,
        nan_is_absent: bool,
    ) -> Result<Self, ThermalThresholdError> {
        let mut values = [None; 7];
        let mut seen = 0_u8;
        for (status, value) in rows {
            let index = status_index(status).ok_or(ThermalThresholdError::InvalidStatus)?;
            let bit = 1 << index;
            if seen & bit != 0 {
                return Err(ThermalThresholdError::DuplicateStatus);
            }
            seen |= bit;
            if nan_is_absent && value.is_nan() {
                continue;
            }
            if !value.is_finite()
                || value < 0.0
                || (index < 3 && value > 1.0)
                || (index == 3 && value != 1.0)
                || (index > 3 && value < 1.0)
            {
                return Err(ThermalThresholdError::InvalidHeadroom);
            }
            values[index] = Some(value);
        }
        let mut previous = 0.0;
        for value in values.iter().copied().flatten() {
            if value < previous {
                return Err(ThermalThresholdError::UnorderedHeadroom);
            }
            previous = value;
        }
        Ok(Self { values })
    }

    pub fn value(self, status: NativeThermalStatus) -> Option<f32> {
        self.values[status_index(status)?]
    }

    /// Report the largest **known** threshold reached by an estimate at
    /// the given time. This is not a current status or a throttling guarantee.
    pub fn highest_reached(self, estimated_headroom: f32) -> Option<NativeThermalStatus> {
        if !estimated_headroom.is_finite() || estimated_headroom < 0.0 {
            return None;
        }
        self.values
            .iter()
            .rposition(|value| value.is_some_and(|threshold| estimated_headroom >= threshold))
            .map(|index| NativeThermalStatus::from(index as i32))
    }
}

const fn status_index(status: NativeThermalStatus) -> Option<usize> {
    match status {
        NativeThermalStatus::None => Some(0),
        NativeThermalStatus::Light => Some(1),
        NativeThermalStatus::Moderate => Some(2),
        NativeThermalStatus::Severe => Some(3),
        NativeThermalStatus::Critical => Some(4),
        NativeThermalStatus::Emergency => Some(5),
        NativeThermalStatus::Shutdown => Some(6),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::NativeThermalStatus as S;
    use super::*;
    #[test]
    fn sparse_thresholds_never_infer_missing_levels_or_rank_unavailable_values() {
        let got = NativeThermalThresholds::from_values([
            (S::Critical, 1.4),
            (S::Light, 0.7),
            (S::Severe, 1.),
        ])
        .unwrap();
        assert_eq!(got.value(S::Moderate), None);
        assert_eq!(got.highest_reached(0.69), None);
        assert_eq!(got.highest_reached(0.86), Some(S::Light));
        assert_eq!(got.highest_reached(1.2), Some(S::Severe));
        assert_eq!(got.highest_reached(10.), Some(S::Critical));
        assert_eq!(got.highest_reached(f32::NAN), None);
    }

    #[test]
    fn android_15_marks_nan_slots_as_absent_without_accepting_corruption() {
        let rows = [(S::None, f32::NAN), (S::Light, 0.7), (S::Severe, 1.0)];
        assert_eq!(
            NativeThermalThresholds::from_values(rows),
            Err(ThermalThresholdError::InvalidHeadroom)
        );
        let report = NativeThermalThresholds::from_android_15_rows(rows)
            .unwrap()
            .unwrap();
        assert_eq!(report.value(S::None), None);
        assert_eq!(report.value(S::Light), Some(0.7));
        assert_eq!(
            NativeThermalThresholds::from_android_15_rows([(S::None, f32::NAN)]),
            Ok(None)
        );
        assert_eq!(
            NativeThermalThresholds::from_android_15_rows([(S::Light, f32::NAN), (S::Light, 0.7)]),
            Err(ThermalThresholdError::DuplicateStatus)
        );
        assert_eq!(
            NativeThermalThresholds::from_android_15_rows([(S::Light, f32::INFINITY)]),
            Err(ThermalThresholdError::InvalidHeadroom)
        );
        assert_eq!(
            NativeThermalThresholds::from_android_15_rows([(S::Unknown(7), f32::NAN)]),
            Err(ThermalThresholdError::InvalidStatus)
        );
    }

    #[test]
    fn rejects_duplicates_bad_scaling_and_nonmonotonic_native_data() {
        for (rows, expected) in [
            (
                [(S::Light, 0.7), (S::Light, 0.71)],
                ThermalThresholdError::DuplicateStatus,
            ),
            (
                [(S::Light, 0.7), (S::Severe, 1.3)],
                ThermalThresholdError::InvalidHeadroom,
            ),
            (
                [(S::Light, 0.7), (S::Moderate, 0.6)],
                ThermalThresholdError::UnorderedHeadroom,
            ),
            (
                [(S::Unknown(11), 0.1), (S::Light, 0.7)],
                ThermalThresholdError::InvalidStatus,
            ),
        ] {
            assert_eq!(NativeThermalThresholds::from_values(rows), Err(expected));
        }
    }
}
