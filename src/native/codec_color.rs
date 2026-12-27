//! Color metadata from AMediaFormat, not ANativeWindow/ADataSpace values.
use super::YuvRgbaMatrix;

macro_rules! code_enum {
    ($name:ident { $( $raw:literal => $variant:ident ),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $( $variant, )+
            Other(i32),
        }
        #[cfg(any(test, feature = "media-codec"))]
        impl $name {
            const fn from_native(value: i32) -> Self {
                match value {
                    $( $raw => Self::$variant, )+
                    value => Self::Other(value),
                }
            }
        }
    };
}

code_enum!(CodecColorStandard {
    1 => Bt709, 2 => Bt601Pal, 4 => Bt601Ntsc, 6 => Bt2020,
});
code_enum!(CodecColorTransfer {
    1 => Linear, 3 => SdrVideo, 6 => Pq, 7 => Hlg,
});
code_enum!(CodecColorRange {
    1 => Full, 2 => Limited,
});

/// Independently reported video color metadata; a missing field is not
/// replaced with a default inferred from format, frame size or another field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecVideoColor {
    pub standard: Option<CodecColorStandard>,
    pub transfer: Option<CodecColorTransfer>,
    pub range: Option<CodecColorRange>,
}

impl CodecVideoColor {
    #[cfg(any(test, feature = "media-codec"))]
    pub(super) fn from_android(
        standard: Option<i32>,
        transfer: Option<i32>,
        range: Option<i32>,
    ) -> Self {
        Self {
            standard: standard.map(CodecColorStandard::from_native),
            transfer: transfer.map(CodecColorTransfer::from_native),
            range: range.map(CodecColorRange::from_native),
        }
    }

    /// Return a matrix only for explicit BT.601/BT.709 SDR and range.
    /// This selects Y′CbCr coefficients only; no buffer layout, transfer
    /// transform or tone mapping is implied.
    pub const fn explicit_sdr_matrix(self) -> Option<YuvRgbaMatrix> {
        use {CodecColorRange as R, CodecColorStandard as S, CodecColorTransfer as T};
        match (self.standard, self.transfer, self.range) {
            (Some(S::Bt709), Some(T::SdrVideo), Some(R::Full)) => Some(YuvRgbaMatrix::Bt709Full),
            (Some(S::Bt601Pal | S::Bt601Ntsc), Some(T::SdrVideo), Some(R::Full)) => Some(YuvRgbaMatrix::Bt601Full),
            _ => self.limited_sdr_matrix(),
        }
    }

    /// This crate's available YUV conversion matrix, only for explicitly
    /// reported limited-range BT.601/BT.709 SDR video. This does not perform
    /// transfer or HDR conversion and must not be read as codec buffer layout.
    pub const fn limited_sdr_matrix(self) -> Option<YuvRgbaMatrix> {
        use {CodecColorRange as R, CodecColorStandard as S, CodecColorTransfer as T};
        match (self.standard, self.transfer, self.range) {
            (Some(S::Bt709), Some(T::SdrVideo), Some(R::Limited)) => {
                Some(YuvRgbaMatrix::Bt709Limited)
            }
            (Some(S::Bt601Pal | S::Bt601Ntsc), Some(T::SdrVideo), Some(R::Limited)) => {
                Some(YuvRgbaMatrix::Bt601Limited)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_only_yuv_matrix_selection_keeps_missing_and_unrecognized_separate() {
        let map = CodecVideoColor::from_android;
        assert_eq!(
            map(Some(1), Some(3), Some(2)).limited_sdr_matrix(),
            Some(YuvRgbaMatrix::Bt709Limited)
        );
        assert_eq!(
            map(Some(2), Some(3), Some(2)).limited_sdr_matrix(),
            Some(YuvRgbaMatrix::Bt601Limited)
        );
        assert_eq!(
            map(Some(4), Some(3), Some(2)).limited_sdr_matrix(),
            Some(YuvRgbaMatrix::Bt601Limited)
        );
        for value in [
            map(None, Some(3), Some(2)),
            map(Some(1), None, Some(2)),
            map(Some(1), Some(3), None),
            map(Some(1), Some(6), Some(2)),
            map(Some(1), Some(7), Some(2)),
            map(Some(1), Some(3), Some(1)),
            map(Some(6), Some(3), Some(2)),
            map(Some(42), Some(3), Some(2)),
        ] {
            assert_eq!(value.limited_sdr_matrix(), None);
        }
        assert_eq!(map(Some(1), Some(3), Some(1)).explicit_sdr_matrix(), Some(YuvRgbaMatrix::Bt709Full));
        assert_eq!(map(Some(2), Some(3), Some(1)).explicit_sdr_matrix(), Some(YuvRgbaMatrix::Bt601Full));
        assert_eq!(map(Some(4), Some(3), Some(1)).explicit_sdr_matrix(), Some(YuvRgbaMatrix::Bt601Full));
        assert_eq!(map(Some(1), Some(3), Some(2)).explicit_sdr_matrix(), Some(YuvRgbaMatrix::Bt709Limited));
        assert_eq!(map(Some(1), Some(6), Some(1)).explicit_sdr_matrix(), None);
        assert_eq!(map(Some(1), Some(3), None).explicit_sdr_matrix(), None);
        assert_eq!(
            map(Some(0), Some(-1), None),
            CodecVideoColor {
                standard: Some(CodecColorStandard::Other(0)),
                transfer: Some(CodecColorTransfer::Other(-1)),
                range: None,
            }
        );
    }
}
