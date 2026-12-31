use super::Pcm16Source;
use std::io::{self, ErrorKind, Read, Write};

// KSDATAFORMAT_SUBTYPE_PCM, in the byte order used by WAVEFORMATEXTENSIBLE.
const PCM_GUID: [u8; 16] = [
    1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
];

/// Signed 16-bit PCM audio imported from a RIFF/WAVE stream.
#[doc(alias = "wav")]
#[derive(Debug, PartialEq, Eq)]
pub struct WavPcm16 {
    /// Frames per second.
    pub sample_rate: u32,
    /// Samples per frame (one for mono, two for stereo).
    pub channels: u16,
    /// Complete frames in file order, with channels interleaved.
    pub samples: Vec<i16>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

fn layout(sample_rate: u32, channels: u16) -> Option<(u16, u32)> {
    let align = channels.checked_mul(2)?;
    let byte_rate = sample_rate.checked_mul(u32::from(align))?;
    (byte_rate != 0).then_some((align, byte_rate))
}

impl WavPcm16 {
    /// Reads one little-endian RIFF/WAVE file without seeking, including from a pipe.
    ///
    /// `max_bytes` bounds the entire RIFF form, including headers, metadata and
    /// padding. Bytes beyond that form are left unread. The file must contain
    /// one PCM16 `fmt ` chunk (classic or extensible) followed by one `data`
    /// chunk. Other chunks and speaker assignments are not retained.
    ///
    /// Returns an error for truncated, malformed, unsupported or over-budget input.
    /// Run blocking reads off the UI thread.
    #[doc(alias = "import")]
    pub fn read(mut reader: impl Read, max_bytes: usize) -> io::Result<Self> {
        let mut header = [0; 12];
        if max_bytes < header.len() {
            return Err(invalid("WAV header exceeds max_bytes"));
        }
        reader.read_exact(&mut header)?;
        let size = u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap()));
        if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" || size < 4 {
            return Err(invalid("expected a RIFF/WAVE header"));
        }
        if size + 8 > max_bytes as u64 {
            return Err(invalid("WAV file exceeds max_bytes"));
        }

        let mut chunks = reader.take(size - 4);
        let mut wav = None;
        let mut has_data = false;
        while chunks.limit() != 0 {
            let mut header = [0; 8];
            chunks.read_exact(&mut header)?;
            let len = u64::from(u32::from_le_bytes(header[4..].try_into().unwrap()));
            let padded = len + (len & 1);
            if padded > chunks.limit() {
                return Err(invalid("WAV chunk extends past the RIFF boundary"));
            }
            let mut chunk = chunks.by_ref().take(padded);
            match &header[..4] {
                b"fmt " => {
                    if wav.is_some() {
                        return Err(invalid("duplicate WAV format chunk"));
                    }
                    wav = Some(Self::read_format(&mut chunk, len)?);
                }
                b"data" => {
                    let audio = wav
                        .as_mut()
                        .ok_or_else(|| invalid("WAV format must precede data"))?;
                    if has_data {
                        return Err(invalid("duplicate WAV data chunk"));
                    }
                    audio.read_samples(&mut chunk, len)?;
                    has_data = true;
                }
                _ => {}
            }
            // Drain even metadata after the audio, including any odd-size pad byte.
            let rest = chunk.limit();
            if rest != 0 && io::copy(&mut chunk, &mut io::sink())? != rest {
                return Err(io::Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated WAV chunk",
                ));
            }
        }
        let audio = wav.ok_or_else(|| invalid("missing WAV format chunk"))?;
        if !has_data {
            return Err(invalid("missing WAV data chunk"));
        }
        Ok(audio)
    }

    fn read_format(reader: &mut impl Read, len: u64) -> io::Result<Self> {
        if len < 16 || len == 17 {
            return Err(invalid("incomplete WAV format chunk"));
        }
        let mut fmt = [0; 16];
        reader.read_exact(&mut fmt)?;
        let tag = u16::from_le_bytes([fmt[0], fmt[1]]);
        let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
        let sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        let byte_rate = u32::from_le_bytes(fmt[8..12].try_into().unwrap());
        let align = u16::from_le_bytes([fmt[12], fmt[13]]);
        let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
        if bits != 16 || !matches!(tag, 1 | 0xfffe) {
            return Err(invalid("expected 16-bit integer PCM WAV audio"));
        }
        if tag == 0xfffe {
            let mut ext = [0; 24];
            reader.read_exact(&mut ext)?;
            let extra = u16::from_le_bytes([ext[0], ext[1]]);
            let valid_bits = u16::from_le_bytes([ext[2], ext[3]]);
            if extra < 22 || 18 + u64::from(extra) > len || valid_bits != 16 || ext[8..] != PCM_GUID
            {
                return Err(invalid("expected a valid extensible PCM16 WAV format"));
            }
        }
        if layout(sample_rate, channels) != Some((align, byte_rate)) {
            return Err(invalid("invalid WAV channel count, rate or alignment"));
        }
        Ok(Self {
            sample_rate,
            channels,
            samples: Vec::new(),
        })
    }

    fn read_samples(&mut self, reader: &mut impl Read, mut len: u64) -> io::Result<()> {
        if !len.is_multiple_of(2 * u64::from(self.channels)) {
            return Err(invalid("WAV data ends in a partial PCM16 frame"));
        }
        let mut buf = [0; 8192];
        while len != 0 {
            let n = len.min(buf.len() as u64) as usize;
            reader.read_exact(&mut buf[..n])?;
            // Grow only for bytes actually received, not an untrusted declared size.
            self.samples.try_reserve(n / 2).map_err(io::Error::other)?;
            let (pairs, _) = buf[..n].as_chunks::<2>();
            self.samples
                .extend(pairs.iter().copied().map(i16::from_le_bytes));
            len -= n as u64;
        }
        Ok(())
    }
}

/// Writes interleaved signed 16-bit samples as a little-endian RIFF/WAVE file.
///
/// Supply a positive frame rate in Hz and complete frames of `channels` samples.
/// Mono and stereo use the classic PCM header. More channels use extensible PCM
/// with no speaker mapping specified. Invalid parameters and sizes that do not
/// fit RIFF are rejected before writing. Output is streamed without seeking or
/// copying the entire recording. Flush buffered writers before publishing the file.
/// To generate the samples as you write, use [`write_wav_pcm16_stream`].
#[doc(alias = "export")]
pub fn write_wav_pcm16(
    writer: impl Write,
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
) -> io::Result<()> {
    write_wav(writer, sample_rate, channels, Pcm16Source::Slice(samples))
}

/// Renders and writes a PCM16 WAV file in blocks without buffering the full recording.
///
/// Supply the exact number of output `frames` and the sample rate in Hz. On the
/// calling thread, `render` receives the first output frame (starting at zero)
/// and a zeroed slice of whole interleaved frames. Each call advances by
/// `block.len() / channels` frames. No blocks are requested for an empty file.
///
/// Uses the same header and channel layout as [`write_wav_pcm16`]. Invalid
/// parameters or lengths that exceed RIFF limits fail before writing or rendering.
/// No seeking, Android API, permissions or Cargo features are required. Run on a
/// worker and flush buffered writers on success. A render or write error can
/// leave a partial file; discard it rather than publishing it.
///
/// ```
/// use lutin_android_bridge::audio::{mix_stereo_pcm16, write_wav_pcm16_stream, PcmLayer};
/// use std::io::{self, Write};
///
/// // Export 1.0–2.0 s of a 48 kHz mix without resetting resampler phase.
/// fn export(writer: impl Write, layers: &[PcmLayer<'_>]) -> io::Result<()> {
///     write_wav_pcm16_stream(writer, 48_000, 2, 48_000, |start, pcm| {
///         mix_stereo_pcm16(layers, 48_000, 48_000 + start, pcm)
///     })
/// }
/// ```
#[doc(alias = "export")]
#[doc(alias = "streaming")]
pub fn write_wav_pcm16_stream(
    writer: impl Write,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    mut render: impl FnMut(u64, &mut [i16]) -> io::Result<()>,
) -> io::Result<()> {
    write_wav(
        writer,
        sample_rate,
        channels,
        Pcm16Source::stream(frames, &mut render),
    )
}

fn write_wav(
    mut writer: impl Write,
    sample_rate: u32,
    channels: u16,
    mut source: Pcm16Source<'_>,
) -> io::Result<()> {
    let input_error = |message: &'static str| io::Error::new(ErrorKind::InvalidInput, message);
    let (align, byte_rate) = layout(sample_rate, channels)
        .ok_or_else(|| input_error("WAV channels and rate must be positive and fit the header"))?;
    let frames = source.frames(usize::from(channels))?;
    let (tag, fmt_size) = if channels > 2 {
        (0xfffe_u16, 40_u32)
    } else {
        (1, 16)
    };
    let too_large = || input_error("PCM16 recording exceeds RIFF size limit");
    let data_size = u32::try_from(frames)
        .ok()
        .and_then(|n| n.checked_mul(u32::from(align)))
        .ok_or_else(too_large)?;
    let riff_size = data_size.checked_add(20 + fmt_size).ok_or_else(too_large)?;

    writer.write_all(b"RIFF")?;
    writer.write_all(&riff_size.to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&fmt_size.to_le_bytes())?;
    writer.write_all(&tag.to_le_bytes())?;
    writer.write_all(&channels.to_le_bytes())?;
    writer.write_all(&sample_rate.to_le_bytes())?;
    writer.write_all(&byte_rate.to_le_bytes())?;
    writer.write_all(&align.to_le_bytes())?;
    writer.write_all(&16_u16.to_le_bytes())?;
    if channels > 2 {
        writer.write_all(&22_u16.to_le_bytes())?;
        writer.write_all(&16_u16.to_le_bytes())?;
        writer.write_all(&0_u32.to_le_bytes())?;
        writer.write_all(&PCM_GUID)?;
    }
    writer.write_all(b"data")?;
    writer.write_all(&data_size.to_le_bytes())?;
    let mut buf = [0; 8192];
    let channels = usize::from(channels);
    let mut start = 0;
    while start < frames {
        let samples = source.block(start, channels)?;
        for block in samples.chunks(buf.len() / 2) {
            for (pair, sample) in buf.as_chunks_mut::<2>().0.iter_mut().zip(block) {
                *pair = sample.to_le_bytes();
            }
            writer.write_all(&buf[..block.len() * 2])?;
        }
        start += (samples.len() / channels) as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_padded_metadata_but_counts_and_checks_every_byte() {
        let file = b"RIFF\x3e\0\0\0WAVEJUNK\x01\0\0\0x\0\
                     fmt \x12\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0\0\0\
                     data\x04\0\0\0\0\x80\xff\x7fid3 \x01\0\0\0y\0";
        let mut stream = file.as_slice().chain(&b"next"[..]);
        let wav = WavPcm16::read(&mut stream, file.len()).unwrap();
        assert_eq!((wav.sample_rate, wav.channels), (8000, 1));
        assert_eq!(wav.samples, [i16::MIN, i16::MAX]);
        let mut next = [0; 4];
        stream.read_exact(&mut next).unwrap();
        assert_eq!(&next, b"next");

        for n in 0..file.len() {
            let mut reader = file.as_slice();
            assert!(WavPcm16::read(&mut reader, n).is_err());
            assert!(file.len() - reader.len() <= n);
            assert!(WavPcm16::read(&file[..n], file.len()).is_err());
        }
    }

    #[test]
    fn writes_classic_stereo_and_streams_interleaved_blocks() {
        let mut file = Vec::new();
        write_wav_pcm16(&mut file, 8000, 2, &[-2, 0x1234]).unwrap();
        assert_eq!(
            file,
            b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\
              \x40\x1f\0\0\0\x7d\0\0\x04\0\x10\0data\x04\0\0\0\xfe\xff\x34\x12"
        );
        let samples: Vec<i16> = (-3000..3000).collect();
        for channels in [1, 2, 3] {
            file.clear();
            write_wav_pcm16(&mut file, 44100, channels, &samples).unwrap();
            let wav = WavPcm16::read(file.as_slice(), file.len()).unwrap();
            assert_eq!((wav.sample_rate, wav.channels), (44100, channels));
            assert_eq!(wav.samples, samples);
        }
        file[44] = 3; // Extensible IEEE float, not PCM.
        assert!(WavPcm16::read(file.as_slice(), file.len()).is_err());
    }

    #[test]
    fn streamed_multichannel_blocks_match_slice_output_even_with_short_writes() {
        struct Short(Vec<u8>);
        impl Write for Short {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.write(&bytes[..bytes.len().min(7)])
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let mut file = Short(Vec::new());
        let mut next = 0;
        let mut calls = 0;
        write_wav_pcm16_stream(&mut file, 48000, 3, 5003, |start, block| {
            assert_eq!(start, next);
            assert!(!block.is_empty() && block.len().is_multiple_of(3));
            assert!(block.iter().all(|&s| s == 0));
            for frame in block.as_chunks_mut::<3>().0 {
                next += 1;
                frame[0] = next as i16;
                frame[2] = -frame[0];
            }
            calls += 1;
            Ok(())
        })
        .unwrap();
        assert!(calls > 1);
        assert_eq!(next, 5003);
        let samples: Vec<i16> = (1..=5003).flat_map(|i| [i, 0, -i]).collect();
        let mut expected = Vec::new();
        write_wav_pcm16(&mut expected, 48000, 3, &samples).unwrap();
        assert_eq!(file.0, expected);
    }

    #[test]
    fn stream_validates_before_output_and_stops_at_render_errors() {
        let mut file = Vec::new();
        for frames in [u64::MAX, u64::from(u32::MAX) / 4] {
            let err =
                write_wav_pcm16_stream(&mut file, 48000, 2, frames, |_, _| panic!()).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::InvalidInput);
        }
        assert!(file.is_empty());
        write_wav_pcm16_stream(&mut file, 48000, 2, 0, |_, _| panic!()).unwrap();
        assert_eq!(file.len(), 44);

        file.clear();
        let mut first_bytes = 0;
        let err = write_wav_pcm16_stream(&mut file, 48000, 2, 5003, |start, block| {
            if start != 0 {
                return Err(ErrorKind::Interrupted.into());
            }
            first_bytes = std::mem::size_of_val(block);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Interrupted);
        assert_eq!(file.len(), 44 + first_bytes);
    }

    #[test]
    fn rejects_invalid_formats_partial_frames_and_size_overflows() {
        let mut file = Vec::new();
        for (rate, channels) in [(0, 1), (1, 0), (u32::MAX, 2), (1, u16::MAX)] {
            assert!(write_wav_pcm16(&mut file, rate, channels, &[]).is_err());
        }
        assert!(write_wav_pcm16(&mut file, 8000, 2, &[0]).is_err());
        assert!(file.is_empty());
        write_wav_pcm16(&mut file, 8000, 2, &[1, 2]).unwrap();
        for (offset, value) in [(20, 3), (22, 0), (28, 1), (32, 2), (34, 8)] {
            let mut bad = file.clone();
            bad[offset] = value;
            assert!(WavPcm16::read(bad.as_slice(), bad.len()).is_err());
        }
        file[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(WavPcm16::read(file.as_slice(), file.len()).is_err());
        file[40..44].copy_from_slice(&2_u32.to_le_bytes());
        file[4] -= 2;
        assert!(WavPcm16::read(file.as_slice(), file.len()).is_err());
    }
}
