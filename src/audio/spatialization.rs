//! Explicit spatialization behavior for an app-owned output, not a device setting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum OutputSpatialization {
    /// Follow normal device policy where a spatializer is available.
    Auto = 1,
    /// Do not spatialize this stream, for example when PCM is already binaural.
    Never = 2,
}

impl OutputSpatialization {
    pub(super) const fn confirms(self, actual: i32) -> bool {
        self as i32 == actual
    }
}

#[cfg(test)]
#[test]
fn exact_policy_readback_rejects_unknown_and_opposite_codes() {
    use OutputSpatialization::{Auto, Never};
    assert_eq!((Auto as i32, Never as i32), (1, 2));
    assert!(Auto.confirms(1));
    assert!(Never.confirms(2));
    assert!(!Never.confirms(1));
    assert!(!Auto.confirms(2));
    assert!(!Never.confirms(0));
    assert!(!Auto.confirms(-1));
}
