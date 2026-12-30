//! Checked UTF-16 text for the native system-font fallback boundary.

const MAX_UTF16_UNITS: usize = 16_384;

/// A no-copy, bounded, well-formed UTF-16 input or remainder slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontText<'text>(&'text [u16]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontTextError {
    Empty,
    TooLong,
    InvalidUtf16,
    InvalidNativeRun,
    OutputTooSmall { required_units: usize },
}

impl<'text> FontText<'text> {
    pub fn new(units: &'text [u16]) -> Result<Self, FontTextError> {
        if units.is_empty() {
            return Err(FontTextError::Empty);
        }
        if units.len() > MAX_UTF16_UNITS {
            return Err(FontTextError::TooLong);
        }
        if char::decode_utf16(units.iter().copied()).any(|c| c.is_err()) {
            return Err(FontTextError::InvalidUtf16);
        }
        Ok(Self(units))
    }

    /// Encode Rust text into caller-owned scratch. A short buffer or
    /// invalid input length leaves every destination unit unchanged.
    pub fn encode_utf8(text: &str, buffer: &'text mut [u16]) -> Result<Self, FontTextError> {
        if text.is_empty() {
            return Err(FontTextError::Empty);
        }
        // An input longer than the allowed extension can be rejected
        // without walking arbitrarily large strings: UTF-8 uses at most
        // three bytes per UTF-16 unit for valid Unicode scalar values.
        if text.len() > MAX_UTF16_UNITS * 3 {
            return Err(FontTextError::TooLong);
        }
        let ascii = text.is_ascii();
        let required = if ascii {
            text.len()
        } else {
            text.chars().map(char::len_utf16).sum::<usize>()
        };
        if required > MAX_UTF16_UNITS {
            return Err(FontTextError::TooLong);
        }
        let active = buffer.get_mut(..required).ok_or(FontTextError::OutputTooSmall { required_units: required })?;
        if ascii {
            for (target, byte) in active.iter_mut().zip(text.bytes()) {
                *target = u16::from(byte);
            }
        } else {
            for (target, unit) in active.iter_mut().zip(text.encode_utf16()) {
                *target = unit;
            }
        }
        Ok(Self(active))
    }

    pub fn as_utf16(self) -> &'text [u16] {
        self.0
    }

    #[cfg(any(target_os = "android", test))]
    pub(super) fn after(self, count: u32) -> Result<Option<Self>, FontTextError> {
        let count = usize::try_from(count).map_err(|_| FontTextError::InvalidNativeRun)?;
        if count == 0 || count > self.0.len() {
            return Err(FontTextError::InvalidNativeRun);
        }
        let tail = &self.0[count..];
        if tail
            .first()
            .is_some_and(|first| (0xdc00..=0xdfff).contains(first))
        {
            return Err(FontTextError::InvalidNativeRun);
        }
        Ok((!tail.is_empty()).then_some(Self(tail)))
    }
}

impl core::fmt::Display for FontTextError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for FontTextError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_input_checks_size_before_writing_caller_scratch() {
        let mut scratch = [0xabcd; 5];
        assert_eq!(FontText::encode_utf8("中😀", &mut scratch[..2]),
            Err(FontTextError::OutputTooSmall { required_units: 3 }));
        assert_eq!(scratch, [0xabcd; 5]);
        let encoded = FontText::encode_utf8("中😀", &mut scratch).unwrap();
        assert_eq!(encoded.as_utf16(), [0x4e2d, 0xd83d, 0xde00]);
        assert_eq!(scratch[3..], [0xabcd; 2]);
        assert_eq!(FontText::encode_utf8("", &mut scratch), Err(FontTextError::Empty));
    }

    #[test]
    fn utf8_conversion_matches_std_at_all_widths_and_limits() {
        let ascii = "A".repeat(MAX_UTF16_UNITS);
        let bmp = "中".repeat(MAX_UTF16_UNITS);
        let supplementary = "😀".repeat(MAX_UTF16_UNITS / 2);
        for text in [
            "\0A\u{007f}\u{0080}\u{07ff}\u{0800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}",
            "Rust: 中文、日本語、😀",
            ascii.as_str(),
            bmp.as_str(),
            supplementary.as_str(),
        ] {
            let expected: Vec<_> = text.encode_utf16().collect();
            let mut buffer = vec![0xabcd; expected.len() + 3];
            let short = expected.len() - 1;
            assert_eq!(
                FontText::encode_utf8(text, &mut buffer[..short]),
                Err(FontTextError::OutputTooSmall { required_units: expected.len() })
            );
            assert!(buffer.iter().all(|&unit| unit == 0xabcd));
            assert_eq!(FontText::encode_utf8(text, &mut buffer).unwrap().as_utf16(), expected);
            assert_eq!(buffer[expected.len()..], [0xabcd; 3]);
        }
        for text in [format!("{ascii}x"), format!("{bmp}x"), format!("{supplementary}x")] {
            let mut buffer = [0xabcd; 2];
            assert_eq!(FontText::encode_utf8(&text, &mut buffer), Err(FontTextError::TooLong));
            assert_eq!(buffer, [0xabcd; 2]);
        }
    }

    #[test]
    fn validated_remainders_never_split_surrogate_pairs() {
        let units = [u16::from(b'A'), 0xd83d, 0xde00, u16::from(b'B')];
        let text = FontText::new(&units).unwrap();
        assert_eq!(text.after(0), Err(FontTextError::InvalidNativeRun));
        assert_eq!(text.after(2), Err(FontTextError::InvalidNativeRun));
        assert_eq!(text.after(5), Err(FontTextError::InvalidNativeRun));
        assert_eq!(text.after(1).unwrap().unwrap().as_utf16(), &units[1..]);
        assert_eq!(text.after(3).unwrap().unwrap().as_utf16(), &units[3..]);
        assert_eq!(text.after(4), Ok(None));
        assert_eq!(FontText::new(&[0xd83d]), Err(FontTextError::InvalidUtf16));
        assert_eq!(FontText::new(&[]), Err(FontTextError::Empty));
        assert_eq!(
            FontText::new(&[0; MAX_UTF16_UNITS + 1]),
            Err(FontTextError::TooLong)
        );
    }
}
