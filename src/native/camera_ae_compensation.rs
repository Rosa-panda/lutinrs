//! Static Android AE compensation limits and exact rational step selection.
use super::{CameraMetadataError, CameraMetadataValues, CameraRational};

#[cfg(target_os = "android")]
pub(super) const AE_COMPENSATION_RANGE: u32 = 0x0001_0015;
#[cfg(target_os = "android")]
pub(super) const AE_COMPENSATION_STEP: u32 = 0x0001_0016;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraAeCompensation {
    range: [i32; 2],
    step: Option<CameraRational>,
}

impl CameraAeCompensation {
    /// NDK tag for the prepared signed int32 request value.
    pub const REQUEST_TAG: u32 = 0x0001_0001;

    /// Inclusive bounds, in camera-specific compensation steps.
    pub const fn index_bounds(self) -> [i32; 2] {
        self.range
    }

    /// Exact EV per index. Android's [0, 0] unsupported range has no
    /// adjustable step even if redundant step metadata was provided.
    pub const fn ev_step(self) -> Option<CameraRational> {
        self.step
    }

    /// Convert a requested rational EV offset to the nearest advertised
    /// index, with exact midpoint ties away from zero. The denominator
    /// must be positive. Values outside the EV bounds are rejected, not
    /// silently clamped. This prepares a value; it does not set exposure.
    pub fn index_for_ev(self, ev: CameraRational) -> Option<i32> {
        if ev.denominator <= 0 {
            return None;
        }
        let Some(step) = self.step else {
            return (ev.numerator == 0).then_some(0);
        };
        // Both products fit in i64; the positive divisor is at most
        // i32::MAX², so doubling the absolute remainder also fits.
        let numerator = i64::from(ev.numerator) * i64::from(step.denominator);
        let divisor = i64::from(ev.denominator) * i64::from(step.numerator);
        let [min, max] = self.range.map(i64::from);
        let mut index = numerator / divisor;
        let remainder = numerator % divisor;
        // Compare the fractional boundary using quotient and remainder:
        // multiplying camera bounds by the divisor could overflow i64.
        if index < min || index > max
            || (index == min && remainder < 0)
            || (index == max && remainder > 0)
        {
            return None;
        }
        if 2 * remainder.abs() >= divisor {
            index += numerator.signum();
        }
        i32::try_from(index).ok()
    }

    pub(super) fn read_range(
        entry: Option<CameraMetadataValues<'_>>,
    ) -> Result<Option<[i32; 2]>, CameraMetadataError> {
        match entry {
            None => Ok(None),
            Some(CameraMetadataValues::Int32([first, last])) if first <= last => {
                Ok(Some([*first, *last]))
            }
            _ => Err(CameraMetadataError::MalformedAeCompensation),
        }
    }

    pub(super) fn from_range(
        range: [i32; 2],
        step: Option<CameraMetadataValues<'_>>,
    ) -> Result<Self, CameraMetadataError> {
        if range == [0, 0] {
            return Ok(Self { range, step: None });
        }
        let Some(CameraMetadataValues::Rational([step])) = step else {
            return Err(CameraMetadataError::MalformedAeCompensation);
        };
        if step.numerator <= 0 || step.denominator <= 0 {
            return Err(CameraMetadataError::MalformedAeCompensation);
        }
        Ok(Self { range, step: Some(*step) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rational(numerator: i32, denominator: i32) -> CameraRational {
        CameraRational { numerator, denominator }
    }

    #[test]
    fn exact_ties_endpoint_and_out_of_range_checks() {
        let range = CameraAeCompensation::from_range(
            [-3, 6],
            Some(CameraMetadataValues::Rational(&[rational(1, 3)])),
        ).unwrap();
        assert_eq!(range.ev_step(), Some(rational(1, 3)));
        assert_eq!(range.index_for_ev(rational(1, 6)), Some(1));
        assert_eq!(range.index_for_ev(rational(-1, 6)), Some(-1));
        assert_eq!(range.index_for_ev(rational(-1, 7)), Some(0));
        assert_eq!(range.index_for_ev(rational(-1, 1)), Some(-3));
        assert_eq!(range.index_for_ev(rational(2, 1)), Some(6));
        assert_eq!(range.index_for_ev(rational(21, 10)), None);
        assert_eq!(range.index_for_ev(rational(-11, 10)), None);
        assert_eq!(range.index_for_ev(rational(1, 0)), None);
        assert_eq!(range.index_for_ev(rational(i32::MAX, 1)), None);
    }

    #[test]
    fn missing_fixed_and_malformed_metadata_remain_distinct() {
        assert_eq!(CameraAeCompensation::read_range(None), Ok(None));
        assert_eq!(
            CameraAeCompensation::read_range(Some(CameraMetadataValues::Int32(&[1, 0]))),
            Err(CameraMetadataError::MalformedAeCompensation),
        );
        let fixed = CameraAeCompensation::from_range([0, 0], None).unwrap();
        assert_eq!(fixed.ev_step(), None);
        assert_eq!(fixed.index_for_ev(rational(0, 3)), Some(0));
        assert_eq!(fixed.index_for_ev(rational(1, 10)), None);
        assert_eq!(CameraAeCompensation::from_range([-1, 1], None),
            Err(CameraMetadataError::MalformedAeCompensation));
        assert_eq!(CameraAeCompensation::from_range(
            [-1, 1], Some(CameraMetadataValues::Rational(&[rational(1, 0)]))),
            Err(CameraMetadataError::MalformedAeCompensation));
    }

    #[test]
    fn handles_full_index_range_without_intermediate_overflow() {
        let limits = CameraAeCompensation::from_range(
            [i32::MIN, i32::MAX],
            Some(CameraMetadataValues::Rational(&[rational(i32::MAX, i32::MAX)])),
        ).unwrap();
        assert_eq!(limits.index_for_ev(rational(i32::MAX, 1)), Some(i32::MAX));
        assert_eq!(limits.index_for_ev(rational(i32::MIN, 1)), Some(i32::MIN));
    }
}
