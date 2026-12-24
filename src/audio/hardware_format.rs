/// Hardware format as reported by AAudio, not the stream callback's PCM
/// format. In particular, AAudio can map padded 24-bit PCM to `PcmI24Packed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HardwareSampleFormat {
    /// Android could not represent the underlying format in AAudio.
    Unrepresentable,
    Unspecified,
    PcmI16,
    PcmFloat,
    PcmI24Packed,
    PcmI32,
    Iec61937,
    Unknown(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareOutputFormat {
    pub sample_rate_hz: u32,
    pub channels: u32,
    pub sample_format: HardwareSampleFormat,
}

impl HardwareOutputFormat {
    pub(super) fn from_native(rate: i32, channels: i32, format: i32) -> Option<Self> {
        if rate <= 0 || channels <= 0 {
            return None;
        }
        Some(Self {
            sample_rate_hz: rate as u32,
            channels: channels as u32,
            sample_format: match format {
                -1 => HardwareSampleFormat::Unrepresentable,
                0 => HardwareSampleFormat::Unspecified,
                1 => HardwareSampleFormat::PcmI16,
                2 => HardwareSampleFormat::PcmFloat,
                3 => HardwareSampleFormat::PcmI24Packed,
                4 => HardwareSampleFormat::PcmI32,
                5 => HardwareSampleFormat::Iec61937,
                raw => HardwareSampleFormat::Unknown(raw),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_does_not_fabricate_format_or_signed_dimensions() {
        for (raw, expected) in [
            (-1, HardwareSampleFormat::Unrepresentable),
            (0, HardwareSampleFormat::Unspecified),
            (1, HardwareSampleFormat::PcmI16),
            (2, HardwareSampleFormat::PcmFloat),
            (3, HardwareSampleFormat::PcmI24Packed),
            (4, HardwareSampleFormat::PcmI32),
            (5, HardwareSampleFormat::Iec61937),
            (-999, HardwareSampleFormat::Unknown(-999)),
            (6, HardwareSampleFormat::Unknown(6)),
        ] {
            let result = HardwareOutputFormat::from_native(44100, 2, raw).unwrap();
            assert_eq!((result.sample_rate_hz, result.channels), (44100, 2));
            assert_eq!(result.sample_format, expected);
        }
        for (rate, channels) in [(0, 2), (48000, 0), (-1, 1), (48000, -1)] {
            assert!(HardwareOutputFormat::from_native(rate, channels, 1).is_none());
        }
    }
}
