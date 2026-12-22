//! Owned read-only view of one uncompressed asset, not its containing APK.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
};

/// Independent positional reader for a single packaged asset. The underlying
/// descriptor may contain other entries, so it is never exposed by this API.
pub struct AssetRegion {
    file: File,
    start: u64,
    length: u64,
    position: u64,
}

impl AssetRegion {
    pub(super) fn new(file: File, start: i64, length: i64) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid APK asset extent");
        let start = u64::try_from(start).map_err(|_| invalid())?;
        let length = u64::try_from(length).map_err(|_| invalid())?;
        let end = start.checked_add(length).ok_or_else(invalid)?;
        if end > i64::MAX as u64 || end > file.metadata()?.len() {
            return Err(invalid());
        }
        Ok(Self {
            file,
            start,
            length,
            position: 0,
        })
    }

    /// Transfer the validated extent only to in-crate native consumers.
    #[cfg(target_os = "android")]
    pub(crate) fn into_file_extent(self) -> (File, u64, u64) {
        (self.file, self.start, self.length)
    }

    pub fn len(&self) -> u64 {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Read relative to this asset's beginning, independently of its
    /// sequential cursor. At or beyond EOF, return zero without a syscall.
    pub fn read_at(&self, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
        let remaining = self.length.saturating_sub(offset);
        let count = buffer
            .len()
            .min(usize::try_from(remaining).unwrap_or(usize::MAX));
        if count == 0 {
            return Ok(0);
        }
        // Validated at construction, and offset < length here.
        self.file.read_at(&mut buffer[..count], self.start + offset)
    }
}

impl Read for AssetRegion {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.read_at(self.position, buffer)?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for AssetRegion {
    fn seek(&mut self, seek: SeekFrom) -> io::Result<u64> {
        let position = match seek {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
        };
        let position = position.filter(|n| *n <= self.length).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "seek outside APK asset extent")
        })?;
        self.position = position;
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::OpenOptions,
        io::Write,
        sync::atomic::{AtomicUsize, Ordering},
    };

    fn fixture() -> File {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "lutinrs-asset-region-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut f = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(path).unwrap();
        f.write_all(b"prefixASSETsuffix").unwrap();
        f
    }

    #[test]
    fn positional_read_never_crosses_extent() {
        let mut region = AssetRegion::new(fixture(), 6, 5).unwrap();
        assert_eq!(region.len(), 5);
        let mut buffer = [0x55; 16];
        assert_eq!(region.read_at(3, &mut buffer).unwrap(), 2);
        assert_eq!(&buffer[..2], b"ET");
        assert_eq!(&buffer[2..], &[0x55; 14]);
        assert_eq!(region.read_at(u64::MAX, &mut buffer).unwrap(), 0);
        assert_eq!(region.stream_position().unwrap(), 0);
        let mut bytes = Vec::new();
        region.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"ASSET");
    }

    #[test]
    fn parallel_reads_preserve_the_sequential_cursor() {
        let mut region = AssetRegion::new(fixture(), 6, 5).unwrap();
        region.seek(SeekFrom::Start(2)).unwrap();
        std::thread::scope(|scope| {
            let reader = &region;
            let left = scope.spawn(move || {
                let mut bytes = [0u8; 2];
                assert_eq!(reader.read_at(0, &mut bytes).unwrap(), 2);
                assert_eq!(&bytes, b"AS");
            });
            let right = scope.spawn(move || {
                let mut bytes = [0u8; 3];
                assert_eq!(reader.read_at(2, &mut bytes).unwrap(), 3);
                assert_eq!(&bytes, b"SET");
            });
            left.join().unwrap();
            right.join().unwrap();
        });
        assert_eq!(region.stream_position().unwrap(), 2);
        let mut bytes = Vec::new();
        region.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"SET");
    }

    #[test]
    fn invalid_extent_and_seek_are_rejected() {
        for (start, length) in [(-1, 1), (1, -1), (i64::MAX, 1), (15, 3)] {
            assert!(AssetRegion::new(fixture(), start, length).is_err());
        }
        let mut region = AssetRegion::new(fixture(), 6, 5).unwrap();
        assert_eq!(region.seek(SeekFrom::End(-1)).unwrap(), 4);
        assert!(region.seek(SeekFrom::Current(2)).is_err());
        assert!(region.seek(SeekFrom::Start(u64::MAX)).is_err());
        assert_eq!(region.stream_position().unwrap(), 4);
        let mut empty = AssetRegion::new(fixture(), 6, 0).unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.read(&mut [0; 2]).unwrap(), 0);
    }
}
