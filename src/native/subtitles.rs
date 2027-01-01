use std::io::{self, ErrorKind, Write};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_CUES: usize = 10_000;
const MAX_CHARS: usize = 1024;

/// A plain-text subtitle active on the half-open interval `[start_us, end_us)`.
#[doc(alias = "caption")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleCue {
    /// First visible instant in microseconds.
    pub start_us: u64,
    /// First instant no longer visible, strictly greater than `start_us`.
    pub end_us: u64,
    /// Nonblank lines separated by LF. Markup is literal text, not styling.
    pub text: String,
}

impl SubtitleCue {
    /// Whether this cue is visible at a given presentation time, in microseconds.
    pub fn active_at(&self, time_us: u64) -> bool {
        self.start_us <= time_us && time_us < self.end_us
    }

    /// Intersect with a cut and shift its start to time zero, without rounding.
    /// Returns `None` for empty cuts or no overlap, including touching endpoints.
    #[doc(alias = "trim")]
    pub fn clipped(&self, range_us: std::ops::Range<u64>) -> Option<Self> {
        let start = self.start_us.max(range_us.start);
        let end = self.end_us.min(range_us.end);
        (start < end).then(|| Self {
            start_us: start - range_us.start,
            end_us: end - range_us.start,
            text: self.text.clone(),
        })
    }
}

fn check_size(bytes: &[u8], kind: ErrorKind) -> io::Result<()> {
    if bytes.len() > MAX_BYTES {
        let line = 1 + bytes[..MAX_BYTES].iter().filter(|&&b| b == b'\n').count();
        return Err(io::Error::new(
            kind,
            format!("SRT line {line}: file exceeds 4 MiB"),
        ));
    }
    Ok(())
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn time_us(value: &str) -> Option<u64> {
    let value = value.trim();
    // Standard SRT timestamps have fixed-width ASCII fields. Parse those
    // directly; longer hour fields and short fractions retain the general path.
    if let [
        h0 @ b'0'..=b'9', h1 @ b'0'..=b'9', b':',
        m0 @ b'0'..=b'9', m1 @ b'0'..=b'9', b':',
        s0 @ b'0'..=b'9', s1 @ b'0'..=b'9', b',' | b'.',
        f0 @ b'0'..=b'9', f1 @ b'0'..=b'9', f2 @ b'0'..=b'9'
    ] = value.as_bytes() {
        let pair = |a: u8, b: u8| u64::from(a - b'0') * 10 + u64::from(b - b'0');
        let minutes = pair(*m0, *m1);
        let seconds = pair(*s0, *s1);
        if minutes >= 60 || seconds >= 60 {
            return None;
        }
        let hours = pair(*h0, *h1);
        let millis = pair(*f0, *f1) * 10 + u64::from(*f2 - b'0');
        return Some(hours * 3_600_000_000 + (minutes * 60 + seconds) * 1_000_000 + millis * 1000);
    }
    let (clock, fraction) = value.split_once([',', '.'])?;
    let (prefix, seconds) = clock.rsplit_once(':')?;
    let (hours, minutes) = prefix.split_once(':').unwrap_or(("0", prefix));
    if minutes.len() != 2
        || seconds.len() != 2
        || fraction.len() > 3
        || ![hours, minutes, seconds, fraction].into_iter().all(digits)
    {
        return None;
    }
    let hours = hours.parse::<u64>().ok()?;
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok()?;
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    let subsecond = fraction.parse::<u64>().ok()? * 10_u64.pow(6 - fraction.len() as u32);
    hours
        .checked_mul(3_600_000_000)?
        .checked_add((minutes * 60 + seconds) * 1_000_000 + subsecond)
}

// Count normalized line breaks, not the bytes of a CRLF or a UTF-8 character.
fn count_line(chars: &mut usize, line: &str) -> Result<(), &'static str> {
    if line.contains(['\r', '\0']) {
        return Err("cue text contains a bare CR or NUL");
    }
    *chars += usize::from(*chars != 0) + line.chars().count();
    if *chars > MAX_CHARS {
        return Err("cue text exceeds 1024 characters");
    }
    Ok(())
}

fn invalid(line: usize, reason: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, format!("SRT line {line}: {reason}"))
}

/// Imports UTF-8 SubRip subtitles, preserving overlaps and sorting stably by start time.
///
/// Accepts an initial BOM, LF or CRLF, and optional decimal cue numbers. Separate
/// cues with blank lines. Times use `HH:MM:SS,mmm` with optional hours, a comma
/// or dot and one to three fractional digits. Minutes and seconds are `00..59`.
/// Cues must end after they start and contain at least one nonblank line.
/// Text keeps its spacing and literal tags; line breaks become LF. Bare CR
/// and NUL in the text are invalid.
///
/// Limits: 4 MiB including headers, 10,000 cues and 1024 Unicode scalar values
/// per cue including normalized line breaks. Empty input yields no cues. Invalid
/// data reports a one-based line number.
#[doc(alias = "import")]
pub fn parse_srt(input: &str) -> io::Result<Vec<SubtitleCue>> {
    check_size(input.as_bytes(), ErrorKind::InvalidData)?;
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut lines = input.lines().enumerate().map(|(i, line)| (i + 1, line));
    let mut cues = Vec::new();
    while let Some((mut n, mut line)) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        if cues.len() == MAX_CUES {
            return Err(invalid(n, "more than 10000 cues"));
        }
        if digits(line.trim()) {
            (n, line) = lines
                .next()
                .ok_or_else(|| invalid(n + 1, "missing timing line"))?;
        }
        let (start, end) = line
            .split_once("-->")
            .ok_or_else(|| invalid(n, "expected start --> end"))?;
        let bad_time = || invalid(n, "expected a valid HH:MM:SS,mmm timestamp");
        let start_us = time_us(start).ok_or_else(bad_time)?;
        let end_us = time_us(end).ok_or_else(bad_time)?;
        if start_us >= end_us {
            return Err(invalid(n, "end must be after start"));
        }

        let mut text = String::new();
        let mut chars = 0;
        for (number, part) in lines.by_ref() {
            if part.trim().is_empty() {
                break;
            }
            count_line(&mut chars, part).map_err(|reason| invalid(number, reason))?;
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
        }
        if text.is_empty() {
            return Err(invalid(n + 1, "missing cue text"));
        }
        cues.push(SubtitleCue {
            start_us,
            end_us,
            text,
        });
    }
    cues.sort_by_key(|cue| cue.start_us);
    Ok(cues)
}

// Write the timestamp directly into the export buffer rather than allocating
// two temporary strings for every cue.
struct Timestamp(u64);

impl core::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let ms = self.0;
        write!(
            f,
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    }
}

/// Exports SubRip subtitles in slice order, numbered from one, as UTF-8 with LF and no BOM.
///
/// Starts round down and ends round up to milliseconds to cover the entire
/// interval, even for a cue shorter than one millisecond. Rounded times must
/// fit in `u64` microseconds. Supply one or more nonblank lines per cue, joined
/// by LF or CRLF, without a trailing newline, bare CR or NUL.
///
/// The same 4 MiB, 10,000 cue and 1024 character limits as [`parse_srt`] apply.
/// The complete output is buffered before writing: invalid input leaves the
/// writer untouched, but an I/O failure can leave a partial file.
#[doc(alias = "export")]
pub fn write_srt(mut writer: impl Write, cues: &[SubtitleCue]) -> io::Result<()> {
    let mut output = Vec::new();
    let mut line = 1;
    for (index, cue) in cues.iter().enumerate() {
        let number = index + 1;
        let error = |line: usize, reason: &str| {
            io::Error::new(
                ErrorKind::InvalidInput,
                format!("SRT cue {number}, line {line}: {reason}"),
            )
        };
        if number > MAX_CUES {
            return Err(error(line, "more than 10000 cues"));
        }
        if cue.start_us >= cue.end_us {
            return Err(error(line + 1, "end must be after start"));
        }
        let end_ms = cue.end_us.div_ceil(1000);
        if end_ms > u64::MAX / 1000 {
            return Err(error(line + 1, "rounded end exceeds u64 microseconds"));
        }
        writeln!(
            output,
            "{number}\n{} --> {}",
            Timestamp(cue.start_us / 1000),
            Timestamp(end_ms)
        )?;
        line += 2;
        let mut chars = 0;
        for part in cue.text.lines() {
            if part.trim().is_empty() {
                return Err(error(line, "blank lines separate cues"));
            }
            count_line(&mut chars, part).map_err(|reason| error(line, reason))?;
            writeln!(output, "{part}")?;
            line += 1;
        }
        if chars == 0 || cue.text.ends_with('\n') {
            return Err(error(line, "expected nonblank cue text"));
        }
        output.push(b'\n');
        check_size(&output, ErrorKind::InvalidInput)?;
        line += 1;
    }
    writer.write_all(&output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_us: u64, end_us: u64, text: &str) -> SubtitleCue {
        SubtitleCue {
            start_us,
            end_us,
            text: text.into(),
        }
    }

    #[test]
    fn imports_literal_multiline_text_and_stably_sorts_overlaps() {
        let input = "\u{feff}9\r\n0:00:02.004 --> 00:00:04,5\r\n  <i>雨</i> \r\n🌧\r\n\r\n\
                     00:01,02-->00:03.0\nfirst\n\n3\n00:00:01,020 --> 00:00:02,000\nsecond";
        assert_eq!(
            parse_srt(input).unwrap(),
            [
                cue(1_020_000, 3_000_000, "first"),
                cue(1_020_000, 2_000_000, "second"),
                cue(2_004_000, 4_500_000, "  <i>雨</i> \n🌧"),
            ]
        );
    }

    #[test]
    fn fixed_width_timestamp_matches_general_fields_and_rejects_invalid_digits() {
        for h in [0, 1, 98, 99] {
            for m in [0, 1, 58, 59, 60, 99] {
                for s in [0, 1, 58, 59, 60, 99] {
                    for f in [0, 1, 9, 10, 99, 100, 999] {
                        for sep in [',', '.'] {
                            let fixed = format!("{h:02}:{m:02}:{s:02}{sep}{f:03}");
                            let general = format!("0{h:02}:{m:02}:{s:02}{sep}{f:03}");
                            assert_eq!(time_us(&fixed), time_us(&general), "{fixed}");
                            assert_eq!(time_us(&format!("　{fixed}　")), time_us(&general));
                        }
                    }
                }
            }
        }
        for i in 0..12 {
            let mut bad = *b"01:02:03,004";
            bad[i] = b'x';
            assert_eq!(time_us(std::str::from_utf8(&bad).unwrap()), None);
        }
    }

    #[test]
    fn exports_in_slice_order_with_outward_rounding() {
        let cues = [cue(3_599_999_999, 3_600_000_001, "a\r\nb"), cue(1, 2, "c")];
        let mut output = Vec::new();
        write_srt(&mut output, &cues).unwrap();
        let srt = String::from_utf8(output).unwrap();
        assert_eq!(
            srt,
            "1\n00:59:59,999 --> 01:00:00,001\na\nb\n\n2\n00:00:00,000 --> 00:00:00,001\nc\n\n"
        );
        assert_eq!(
            parse_srt(&srt).unwrap(),
            [cue(0, 1000, "c"), cue(3_599_999_000, 3_600_001_000, "a\nb")]
        );
    }

    #[test]
    fn exports_long_hours_and_largest_representable_rounded_end() {
        let max_ms = u64::MAX / 1000;
        let start = 360_000_000_001;
        let cues = [
            cue(start, start + 1, "A"),
            cue((max_ms - 1) * 1000 + 999, max_ms * 1000, "B"),
        ];
        let mut output = Vec::new();
        write_srt(&mut output, &cues).unwrap();
        let srt = String::from_utf8(output).unwrap();
        assert!(srt.starts_with("1\n100:00:00,000 --> 100:00:00,001\nA\n\n"));
        assert_eq!(
            parse_srt(&srt).unwrap(),
            [cue(start / 1000 * 1000, (start + 1).div_ceil(1000) * 1000, "A"),
             cue((max_ms - 1) * 1000, max_ms * 1000, "B")]
        );
        output = Vec::new();
        assert!(write_srt(&mut output, &[cue(0, max_ms * 1000 + 1, "A")]).is_err());
        assert!(output.is_empty());
    }

    #[test]
    fn rejects_invalid_times_and_text_at_the_source_line() {
        for (input, line) in [
            ("\n1\nno timing\nx", 3),
            ("1\n00:01,5 --> 00:01,500\nx", 2),
            ("00:02,0 --> 00:01,0\nx", 1),
            ("00:60,0 --> 01:02,0\nx", 1),
            ("00:00,0 --> 00:60:00,0\nx", 1),
            ("00:00,0 --> 99999999999:00:00,0\nx", 1),
            ("00:00,0 --> 00:01.0000\nx", 1),
            ("1\r\n00:00,0 --> 00:01,0\r\n \r\n", 3),
            ("00:00,0 --> 00:01,0\nx\ny\0", 3),
        ] {
            let err = parse_srt(input).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::InvalidData);
            assert!(err.to_string().contains(&format!("line {line}:")), "{err}");
        }
    }

    #[test]
    fn invalid_later_cue_never_reaches_the_writer() {
        let valid = cue(0, 1000, &"字".repeat(MAX_CHARS));
        let mut output = Vec::new();
        for bad in [
            cue(1, 1, "x"),
            cue(0, u64::MAX, "x"),
            cue(0, 1, ""),
            cue(0, 1, "a\n \nb"),
            cue(0, 1, "a\n"),
            cue(0, 1, "a\rb"),
            cue(0, 1, &format!("{}\nb", valid.text)),
        ] {
            let err = write_srt(&mut output, &[valid.clone(), bad]).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::InvalidInput);
            assert!(err.to_string().contains("cue 2"));
            assert!(output.is_empty());
        }
    }

    #[test]
    fn bounds_file_cue_count_and_normalized_character_count() {
        let block = "00:00,0 --> 00:01,0\nx\n\n";
        assert!(parse_srt(&block.repeat(MAX_CUES + 1)).is_err());
        assert!(parse_srt(&" ".repeat(MAX_BYTES + 1)).is_err());
        let text = "🌧".repeat(MAX_CHARS - 2);
        let srt = format!("00:00,0 --> 00:01,0\n{text}\r\ny");
        assert!(parse_srt(&srt).is_ok());
        assert!(parse_srt(&(srt + "z")).is_err());
    }
}
