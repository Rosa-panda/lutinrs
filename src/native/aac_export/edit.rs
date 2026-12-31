//! A single audio edit on a freshly finalized, exclusively owned NDK output.
//! Keep all decoder preroll. Never parse or modify a caller's source file here.

use std::io::{self, Read, Seek, SeekFrom, Write};

const EDIT_BYTES: u64 = 36;

fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "unexpected MP4 audio edit layout",
    )
}

#[derive(Clone, Copy)]
struct Atom {
    start: u64,
    end: u64,
}

impl Atom {
    fn read<const N: usize>(
        self,
        file: &mut (impl Read + Seek),
        offset: u64,
    ) -> io::Result<[u8; N]> {
        if offset + N as u64 > self.end - self.start {
            return Err(unsupported());
        }
        file.seek(SeekFrom::Start(self.start + offset))?;
        let mut data = [0; N];
        file.read_exact(&mut data)?;
        Ok(data)
    }

    fn word(self, file: &mut (impl Read + Seek), offset: u64) -> io::Result<u32> {
        self.read(file, offset).map(u32::from_be_bytes)
    }

    // Only 32-bit headers are edited. Skip extended-size mdat without reading payloads.
    fn find(mut self, file: &mut (impl Read + Seek), name: &[u8; 4]) -> io::Result<Option<Self>> {
        while self.start < self.end {
            let size = self.word(file, 0)?;
            let kind = self.read::<4>(file, 4)?;
            let len = if size == 1 && &kind == b"mdat" {
                let extended = u64::from_be_bytes(self.read(file, 8)?);
                if extended < 16 {
                    return Err(unsupported());
                }
                extended
            } else {
                u64::from(size)
            };
            if len < 8 || len > self.end - self.start {
                return Err(unsupported());
            }
            if &kind == name {
                return Ok(Some(Self {
                    start: self.start,
                    end: self.start + len,
                }));
            }
            self.start += len;
        }
        Ok(None)
    }

    fn contents(self) -> Self {
        Self {
            start: self.start + 8,
            ..self
        }
    }

    fn child(self, file: &mut (impl Read + Seek), name: &[u8; 4]) -> io::Result<Self> {
        self.contents().find(file, name)?.ok_or_else(unsupported)
    }
}

// The NDK may put moov either before mdat (with a free reservation) or at EOF.
// Copy backwards for overlapping regions. Never move mdat or change chunk offsets.
fn move_right(file: &mut (impl Read + Write + Seek), mut area: Atom, by: u64) -> io::Result<()> {
    let mut scratch = [0; 8192];
    while by != 0 && area.end > area.start {
        let len = (area.end - area.start).min(scratch.len() as u64);
        area.end -= len;
        file.seek(SeekFrom::Start(area.end))?;
        file.read_exact(&mut scratch[..len as usize])?;
        file.seek(SeekFrom::Start(area.end + by))?;
        file.write_all(&scratch[..len as usize])?;
    }
    Ok(())
}

/// False means an unfamiliar writer layout: nothing was changed. Once the
/// first write is attempted every error is fatal to the unpublished output.
pub(in crate::native) fn apply(
    file: &mut (impl Read + Write + Seek),
    delay_us: u64,
    duration_us: u64,
) -> io::Result<bool> {
    if delay_us == 0 {
        return Ok(true);
    }
    let end = file.seek(SeekFrom::End(0))?;
    let mut inspect = || {
        let root = Atom { start: 0, end };
        let moov = root.find(file, b"moov")?.ok_or_else(unsupported)?;
        let mvhd = moov.child(file, b"mvhd")?;
        let mut tracks = moov.contents();
        let (trak, mdia) = loop {
            let trak = tracks.find(file, b"trak")?.ok_or_else(unsupported)?;
            let mdia = trak.child(file, b"mdia")?;
            if &mdia.child(file, b"hdlr")?.read::<4>(file, 16)? == b"soun" {
                break (trak, mdia);
            }
            tracks.start = trak.end;
        };
        let tkhd = trak.child(file, b"tkhd")?;
        let mdhd = mdia.child(file, b"mdhd")?;
        if mvhd.end > trak.start
            || tkhd.end > mdia.start
            || mvhd.end - mvhd.start < 28
            || tkhd.end - tkhd.start < 32
            || mvhd.read::<1>(file, 8)? != [0]
            || tkhd.read::<1>(file, 8)? != [0]
            || trak.contents().find(file, b"edts")?.is_some()
            || moov.end - moov.start + EDIT_BYTES > u64::from(u32::MAX)
        {
            return Err(unsupported());
        }
        let media_scale = match mdhd.read::<1>(file, 8)? {
            [0] => mdhd.word(file, 20)?,
            [1] => mdhd.word(file, 28)?,
            _ => return Err(unsupported()),
        };
        let ticks =
            |us: u64, scale: u32| (u128::from(us) * u128::from(scale) + 500_000) / 1_000_000;
        let skip = i32::try_from(ticks(delay_us, media_scale)).map_err(|_| unsupported())?;
        let movie_scale = mvhd.word(file, 20)?;
        let span = u32::try_from(ticks(duration_us, movie_scale))
            .map_err(|_| unsupported())?
            .max(1);
        if skip == 0 || movie_scale == 0 {
            return Err(unsupported());
        }
        let after = Atom {
            start: moov.end,
            end,
        };
        let free = after
            .find(file, b"free")?
            .filter(|a| a.start == moov.end)
            .map_or(0, |a| a.end - a.start);
        let relocate = moov.end != end && free < EDIT_BYTES + 8;
        let by = if relocate { end - moov.start } else { 0 };
        moov.end
            .checked_add(by)
            .and_then(|n| n.checked_add(EDIT_BYTES))
            .ok_or_else(unsupported)?;
        Ok((moov, mvhd, trak, tkhd, mdia.start, skip, span, free, by))
    };
    let (moov, mvhd, trak, tkhd, insert, skip, span, free, by) = match inspect() {
        Err(e) if e.kind() == io::ErrorKind::Unsupported => return Ok(false),
        other => other?,
    };
    move_right(
        file,
        Atom {
            start: insert,
            end: moov.end,
        },
        by + EDIT_BYTES,
    )?;
    move_right(
        file,
        Atom {
            start: moov.start,
            end: insert,
        },
        by,
    )?;
    let mut put = |at, bytes: &[u8]| {
        file.seek(SeekFrom::Start(at))?;
        file.write_all(bytes)
    };
    if by != 0 {
        put(moov.start + 4, b"free")?;
    } else if free != 0 {
        put(
            moov.end + EDIT_BYTES,
            &((free - EDIT_BYTES) as u32).to_be_bytes(),
        )?;
        put(moov.end + EDIT_BYTES + 4, b"free")?;
    }
    for atom in [moov, trak] {
        let len = (atom.end - atom.start + EDIT_BYTES) as u32;
        put(atom.start + by, &len.to_be_bytes())?;
    }
    // mvhd, tkhd and segment_duration use the movie clock. Only media_time
    // uses the audio clock. Leave mdhd and stts inclusive of the preroll.
    put(mvhd.start + by + 24, &span.to_be_bytes())?;
    put(tkhd.start + by + 28, &span.to_be_bytes())?;
    let mut edit = [0; EDIT_BYTES as usize];
    edit[..16].copy_from_slice(b"\0\0\0\x24edts\0\0\0\x1celst");
    edit[20..24].copy_from_slice(&1u32.to_be_bytes()); // one v0 entry
    edit[24..28].copy_from_slice(&span.to_be_bytes());
    edit[28..32].copy_from_slice(&skip.to_be_bytes());
    edit[32..34].copy_from_slice(&1u16.to_be_bytes()); // media rate 1.0
    put(insert + by, &edit)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn atom(kind: &[u8; 4], contents: &[u8]) -> Vec<u8> {
        let size = (contents.len() as u32 + 8).to_be_bytes();
        [size.as_slice(), kind, contents].concat()
    }

    #[test]
    fn edits_only_movie_timing_and_never_moves_media() {
        let movie = |edited: bool| {
            let duration = if edited { 27_000u32 } else { 27_427 };
            let mut mvhd = [0; 20];
            mvhd[12..16].copy_from_slice(&10_000u32.to_be_bytes());
            mvhd[16..].copy_from_slice(&duration.to_be_bytes());
            let mut tkhd = [0; 24];
            tkhd[20..].copy_from_slice(&duration.to_be_bytes());
            let mut mdhd = [0; 20];
            mdhd[12..16].copy_from_slice(&48_000u32.to_be_bytes());
            mdhd[16..].copy_from_slice(&131_648u32.to_be_bytes());
            let hdlr = atom(b"hdlr", b"\0\0\0\0\0\0\0\0soun");
            let mdia = atom(b"mdia", &[atom(b"mdhd", &mdhd), hdlr].concat());
            let edit = if edited {
                let entry = [0u32, 1, duration, 2048, 1 << 16]
                    .map(u32::to_be_bytes)
                    .concat();
                atom(b"edts", &atom(b"elst", &entry))
            } else {
                Vec::new()
            };
            let trak = atom(b"trak", &[atom(b"tkhd", &tkhd), edit, mdia].concat());
            atom(b"moov", &[atom(b"mvhd", &mvhd), trak].concat())
        };
        let data = atom(b"mdat", b"audio payload");
        for reserve in [0, 12, 100] {
            let free = atom(b"free", &vec![0; reserve]);
            let original = if reserve == 0 {
                [data.clone(), movie(false)].concat()
            } else {
                [movie(false), free, data.clone()].concat()
            };
            let payload = original
                .windows(data.len())
                .position(|b| b == data)
                .unwrap();
            let mut file = Cursor::new(original);
            assert!(apply(&mut file, 42_666, 2_700_000).unwrap());
            let output = file.get_ref().clone();
            assert_eq!(output[payload..payload + data.len()], data);
            let expected = movie(true);
            assert!(output.windows(expected.len()).any(|b| b == expected));
            assert!(!apply(&mut file, 42_666, 2_700_000).unwrap());
            assert_eq!(file.into_inner(), output);
        }
    }
}
