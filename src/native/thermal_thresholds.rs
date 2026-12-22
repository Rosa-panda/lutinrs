//! Validated snapshots of public Android thermal headroom thresholds.
use super::NativeThermalStatus;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeThermalThresholds {
    values: [Option<f32>; 7],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalThresholdError {
    InvalidStatus,
    InvalidHeadroom,
    DuplicateStatus,
    UnorderedHeadroom,
}

impl NativeThermalThresholds {
    /// Validate sparse thresholds without inferring defaults for omitted states.
    pub fn from_values(
        rows: impl IntoIterator<Item = (NativeThermalStatus, f32)>,
    ) -> Result<Self, ThermalThresholdError> {
        let mut values = [None; 7];
        for (status, value) in rows {
            let index = status_index(status).ok_or(ThermalThresholdError::InvalidStatus)?;
            if !value.is_finite()
                || value < 0.0
                || (index < 3 && value > 1.0)
                || (index == 3 && value != 1.0)
                || (index > 3 && value < 1.0)
            {
                return Err(ThermalThresholdError::InvalidHeadroom);
            }
            if values[index].replace(value).is_some() {
                return Err(ThermalThresholdError::DuplicateStatus);
            }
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
