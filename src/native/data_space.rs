//! Native Android dataspace classification without default color conversion.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AndroidDataSpace(i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataSpaceDescription {
    Unknown,
    /// Legacy, special, or extended encoding with bits outside public fields.
    Opaque,
    Color {
        standard: ColorStandard,
        transfer: ColorTransfer,
        range: ColorRange,
    },
}

macro_rules! field {
    ($name:ident { $($number:literal => $variant:ident),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant,)* Other(u8) }
        impl $name {
            const fn decode(code: u8) -> Self {
                match code { $($number => Self::$variant,)* other => Self::Other(other) }
            }
        }
    };
}
field!(ColorStandard {
    0 => Unspecified, 1 => Bt709, 2 => Bt601_625, 3 => Bt601_625Unadjusted,
    4 => Bt601_525, 5 => Bt601_525Unadjusted, 6 => Bt2020, 7 => Bt2020ConstantLuminance,
    8 => Bt470M, 9 => Film, 10 => DciP3, 11 => AdobeRgb,
});
field!(ColorTransfer {
    0 => Unspecified, 1 => Linear, 2 => Srgb, 3 => Smpte170M, 4 => Gamma22, 5 => Gamma26,
    6 => Gamma28, 7 => St2084, 8 => Hlg,
});
field!(ColorRange { 0 => Unspecified, 1 => Full, 2 => Limited, 3 => Extended });

impl AndroidDataSpace {
    pub const fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    /// Preserve the exact tag, including future/opaque values.
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// Classify reported metadata. Never infer a matrix, transfer or range
    /// from image dimensions or assume that UNKNOWN is a particular color.
    pub const fn describe(self) -> DataSpaceDescription {
        const STANDARD_MASK: u32 = 63 << 16;
        const TRANSFER_MASK: u32 = 31 << 22;
        const RANGE_MASK: u32 = 7 << 27;
        let bits = self.0 as u32;
        if bits == 0 {
            DataSpaceDescription::Unknown
        } else if bits & !(STANDARD_MASK | TRANSFER_MASK | RANGE_MASK) != 0 {
            DataSpaceDescription::Opaque
        } else {
            DataSpaceDescription::Color {
                standard: ColorStandard::decode(((bits & STANDARD_MASK) >> 16) as u8),
                transfer: ColorTransfer::decode(((bits & TRANSFER_MASK) >> 22) as u8),
                range: ColorRange::decode(((bits & RANGE_MASK) >> 27) as u8),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interprets_public_yuv_combinations_without_imputing_components() {
        assert_eq!(
            AndroidDataSpace::from_raw(146_931_712).describe(),
            DataSpaceDescription::Color {
                standard: ColorStandard::Bt601_625,
                transfer: ColorTransfer::Smpte170M,
                range: ColorRange::Full,
            }
        );
        assert_eq!(
            AndroidDataSpace::from_raw(302_383_104).describe(),
            DataSpaceDescription::Color {
                standard: ColorStandard::Bt2020,
                transfer: ColorTransfer::Hlg,
                range: ColorRange::Limited,
            }
        );
        assert_eq!(
            AndroidDataSpace::from_raw(1 << 22).describe(),
            DataSpaceDescription::Color {
                standard: ColorStandard::Unspecified,
                transfer: ColorTransfer::Linear,
                range: ColorRange::Unspecified,
            }
        );
    }

    #[test]
    fn distinguishes_unset_special_and_new_fields() {
        assert_eq!(
            AndroidDataSpace::from_raw(0).describe(),
            DataSpaceDescription::Unknown
        );
        let special = AndroidDataSpace::from_raw(0x101);
        assert_eq!(special.describe(), DataSpaceDescription::Opaque);
        assert_eq!(special.raw(), 0x101);
        let future = AndroidDataSpace::from_raw((63 << 16) | (12 << 22) | (6 << 27));
        assert_eq!(
            future.describe(),
            DataSpaceDescription::Color {
                standard: ColorStandard::Other(63),
                transfer: ColorTransfer::Other(12),
                range: ColorRange::Other(6),
            }
        );
        assert_eq!(
            AndroidDataSpace::from_raw(-1).describe(),
            DataSpaceDescription::Opaque
        );
    }
}

/// Standard color tags an app may attach to future buffers on a native
/// producer. Existing pixel contents are not transformed by this selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum ProducerDataSpace {
    /// Remove the app override and allow the consumer's default.
    Unspecified = 0,
    Srgb = 142_671_872,
    LinearSrgb = 138_477_568,
    DisplayP3 = 143_261_696,
    Bt709Limited = 281_083_904,
    Bt2020PqFull = 163_971_072,
}
impl ProducerDataSpace {
    pub const fn as_android(self) -> AndroidDataSpace {
        AndroidDataSpace::from_raw(self as i32)
    }
}
