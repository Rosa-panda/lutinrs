//! Static, allocation-free camera request checks. This never starts capture.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraDynamicRangeProfile(u64);

impl CameraDynamicRangeProfile {
    pub const STANDARD: Self = Self(1);
    pub const HLG10: Self = Self(2);
    pub const HDR10: Self = Self(4);
    pub const HDR10_PLUS: Self = Self(8);

    /// Accept a single positive profile bit, preserving future profile IDs.
    pub fn from_raw(raw: u64) -> Option<Self> {
        (raw <= i64::MAX as u64 && raw.is_power_of_two()).then_some(Self(raw))
    }

    pub fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraDynamicRangeCheck {
    FitsAdvertisedConstraints,
    UnadvertisedProfile(CameraDynamicRangeProfile),
    ConflictingProfile(CameraDynamicRangeProfile),
}

/// Validated native triples borrowed from one camera metadata object.
/// No tuple copies or allocations. STANDARD is derived, not a raw row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraDynamicRangeCatalog<'a> {
    rows: &'a [[i64; 3]],
    advertised: u64,
    standard_peers: u64,
}

impl<'a> CameraDynamicRangeCatalog<'a> {
    pub(super) fn parse(raw: &'a [i64]) -> Option<Self> {
        let (rows, remainder) = raw.as_chunks::<3>();
        if !remainder.is_empty() || rows.len() > 62 {
            return None;
        }
        let standard = CameraDynamicRangeProfile::STANDARD.raw();
        let mut advertised = standard;
        let mut standard_peers = standard;
        for &[raw_profile, raw_mask, raw_latency] in rows {
            let profile = CameraDynamicRangeProfile::from_raw(u64::try_from(raw_profile).ok()?)?;
            let bit = profile.raw();
            let peers = u64::try_from(raw_mask).ok()?;
            if advertised & bit != 0 || raw_latency < 0 {
                return None;
            }
            advertised |= bit;
            if peers == 0 || peers & standard != 0 {
                standard_peers |= bit;
            }
        }
        if rows.iter().any(|row| (row[1] as u64) & !advertised != 0) {
            return None;
        }
        Some(Self { rows, advertised, standard_peers })
    }

    pub fn supports(&self, profile: CameraDynamicRangeProfile) -> bool {
        self.advertised & profile.raw() != 0
    }

    /// `None` means the profile was not advertised. A true value is only a
    /// static indication that additional lookahead may be needed.
    pub fn has_extra_latency(&self, profile: CameraDynamicRangeProfile) -> Option<bool> {
        if profile == CameraDynamicRangeProfile::STANDARD {
            return Some(false);
        }
        self.rows.iter().find(|r| r[0] as u64 == profile.raw()).map(|r| r[2] != 0)
    }

    /// Check profile constraints for one request, not support for a whole
    /// session, target format, combination of sizes, or device performance.
    pub fn check_request(&self, profiles: &[CameraDynamicRangeProfile]) -> CameraDynamicRangeCheck {
        let mut requested = 0;
        for &profile in profiles {
            if !self.supports(profile) {
                return CameraDynamicRangeCheck::UnadvertisedProfile(profile);
            }
            requested |= profile.raw();
        }
        let standard = CameraDynamicRangeProfile::STANDARD;
        if requested & standard.raw() != 0 && requested & !self.standard_peers != 0 {
            return CameraDynamicRangeCheck::ConflictingProfile(standard);
        }
        // One bounded pass over native rows, regardless of duplicate outputs.
        for &[profile, peers, _] in self.rows {
            let (bit, peers) = (profile as u64, peers as u64);
            // A profile never conflicts with another copy of itself.
            if requested & bit != 0 && peers != 0 && (requested & !bit) & !peers != 0 {
                return CameraDynamicRangeCheck::ConflictingProfile(CameraDynamicRangeProfile(bit));
            }
        }
        CameraDynamicRangeCheck::FitsAdvertisedConstraints
    }
}

#[cfg(test)]
mod tests {
    use super::{CameraDynamicRangeCatalog as Catalog, CameraDynamicRangeCheck as Check, CameraDynamicRangeProfile as Profile};

    #[test]
    fn checks_mixed_requests_and_derived_standard_rule() {
        let catalog = Catalog::parse(&[2, 0, 0, 4, 4, 1]).unwrap();
        assert_eq!(catalog.check_request(&[Profile::STANDARD, Profile::HLG10]), Check::FitsAdvertisedConstraints);
        assert_eq!(catalog.check_request(&[Profile::HDR10, Profile::HDR10]), Check::FitsAdvertisedConstraints);
        assert_eq!(catalog.check_request(&[Profile::STANDARD, Profile::HDR10]), Check::ConflictingProfile(Profile::STANDARD));
        assert_eq!(catalog.check_request(&[Profile::HLG10, Profile::HDR10]), Check::ConflictingProfile(Profile::HDR10));
        assert_eq!(catalog.check_request(&[Profile::HDR10_PLUS]), Check::UnadvertisedProfile(Profile::HDR10_PLUS));
        assert_eq!(catalog.has_extra_latency(Profile::HDR10), Some(true));
        assert_eq!(catalog.has_extra_latency(Profile::STANDARD), Some(false));
        assert_eq!(catalog.has_extra_latency(Profile::HDR10_PLUS), None);
    }

    #[test]
    fn accepts_future_single_bit_only_when_declared_and_rejects_malformed_maps() {
        let future = Profile::from_raw(1 << 20).unwrap();
        let map = [2, future.raw() as i64, 0, future.raw() as i64, 2, 0];
        assert_eq!(Catalog::parse(&map).unwrap().check_request(&[Profile::HLG10, future]), Check::FitsAdvertisedConstraints);
        assert!(Catalog::parse(&[]).unwrap().supports(Profile::STANDARD));
        assert!(Profile::from_raw(3).is_none());
        for bad in [&[2, 0][..], &[1, 0, 0], &[3, 0, 0], &[2, 0, -1], &[2, -1, 0], &[2, 4, 0], &[2, 0, 0, 2, 0, 0]] {
            assert_eq!(Catalog::parse(bad), None, "{bad:?}");
        }
    }
}
