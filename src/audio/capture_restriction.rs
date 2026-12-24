//! Stream-local opt-outs; no capture access or app-global policy changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputCaptureRestriction {
    SystemOnly,
    Disallow,
}
impl OutputCaptureRestriction {
    pub(super) const fn raw(self) -> i32 {
        match self {
            Self::SystemOnly => 2,
            Self::Disallow => 3,
        }
    }

    pub(super) fn confirmed(self, actual: i32) -> Option<Self> {
        match actual {
            3 => Some(Self::Disallow),
            2 if self == Self::SystemOnly => Some(Self::SystemOnly),
            _ => None,
        }
    }
}

#[cfg(test)]
#[test]
fn no_unknown_or_weaker_policy_is_accepted() {
    use OutputCaptureRestriction::*;
    assert_eq!((SystemOnly.raw(), Disallow.raw()), (2, 3));
    assert_eq!(SystemOnly.confirmed(2), Some(SystemOnly));
    assert_eq!(SystemOnly.confirmed(3), Some(Disallow));
    assert_eq!(Disallow.confirmed(3), Some(Disallow));
    for code in [-1, 0, 1, 2, 4, i32::MAX] {
        assert_eq!(Disallow.confirmed(code), None);
    }
    assert_eq!(SystemOnly.confirmed(1), None);
}
