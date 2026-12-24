//! Data extents for an immutable generation of an app-private regular file.
use std::{
    ffi::OsStr,
    fs::File,
    io,
    ops::Range,
    os::{fd::AsRawFd, unix::fs::FileExt},
};

const SEEK_DATA: i32 = 3;
const SEEK_HOLE: i32 = 4;
const NO_SUCH_ADDRESS: i32 = 6;
const INVALID_ARGUMENT: i32 = 22;
const NOT_SUPPORTED: i32 = 95;

#[link(name = "c")]
unsafe extern "C" {
    fn lseek64(fd: i32, offset: i64, whence: i32) -> i64;
}

/// One bounded data-range query against the current filesystem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppFileDataRange {
    /// Half-open logical data range. A filesystem may conservatively
    /// classify holes as data; this is not physical block accounting.
    Data(Range<u64>),
    /// No remaining data at or after the requested offset.
    End,
    /// Extent seeking is unavailable. Callers must not skip any bytes.
    Unsupported,
}

/// Seek data in a separately opened generation, without moving a consumer's
/// read cursor. Publish replacements atomically and do not write in place:
/// an open descriptor does not freeze file content or allocation.
pub struct PublishedSparseFile {
    file: File,
    length: u64,
}

impl PublishedSparseFile {
    /// Open one named regular file in an app-owned directory. The descriptor
    /// stays attached to the original inode across an atomic replacement.
    pub fn open(directory: &File, name: &OsStr) -> io::Result<Self> {
        let file = super::open_published_app_file(directory, name)?;
        let length = file.metadata()?.len();
        i64::try_from(length).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        Ok(Self { file, length })
    }

    pub(super) fn source_file(&self) -> &File {
        &self.file
    }

    /// File length observed when opening this generation.
    pub fn len(&self) -> u64 {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Read at an absolute offset on the same inode as the extent queries.
    /// A short read may occur; this never scans or changes a read cursor.
    pub fn read_at(&self, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
        let available = self.length.saturating_sub(offset);
        let length = buffer
            .len()
            .min(usize::try_from(available).unwrap_or(usize::MAX));
        if length == 0 {
            return Ok(0);
        }
        self.file.read_at(&mut buffer[..length], offset)
    }

    /// Return at most one data range, starting at or after `offset`. Continue
    /// at the returned range's end. No payload bytes are read or copied.
    /// Only call on a worker if the filesystem can block.
    pub fn next_data_range(&mut self, offset: u64) -> io::Result<AppFileDataRange> {
        if offset >= self.length {
            return Ok(AppFileDataRange::End);
        }
        let start = match seek(&self.file, offset, SEEK_DATA) {
            Ok(start) if offset <= start && start < self.length => start,
            Ok(_) => return Err(io::Error::from(io::ErrorKind::InvalidData)),
            Err(err) if err.raw_os_error() == Some(NO_SUCH_ADDRESS) => {
                return Ok(AppFileDataRange::End);
            }
            Err(err) if unsupported(&err) => return Ok(AppFileDataRange::Unsupported),
            Err(err) => return Err(err),
        };
        match seek(&self.file, start, SEEK_HOLE) {
            Ok(end) if start < end && end <= self.length => Ok(AppFileDataRange::Data(start..end)),
            Ok(_) => Err(io::Error::from(io::ErrorKind::InvalidData)),
            Err(err) if unsupported(&err) => Ok(AppFileDataRange::Unsupported),
            Err(err) => Err(err),
        }
    }
}

fn unsupported(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(INVALID_ARGUMENT | NOT_SUPPORTED))
}

fn seek(file: &File, offset: u64, whence: i32) -> io::Result<u64> {
    let offset = i64::try_from(offset).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: live private descriptor, checked signed 64-bit offset, and
    // whence is one of the Linux/Bionic extent-seeking constants above.
    let result = unsafe { lseek64(file.as_raw_fd(), offset, whence) };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::AtomicAppFile;
    use std::{
        fs::{self, OpenOptions},
        io::{Seek, Write},
        os::unix::fs::FileExt,
        path::PathBuf,
    };

    #[test]
    fn app_sparse_extents_keep_old_inode_and_separate_reader_position() -> io::Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!("lutinrs-sparse-file-{}", std::process::id()));
        fs::create_dir(&path)?;
        let _cleanup = Cleanup(path.clone());
        let dir = File::open(&path)?;
        let name = OsStr::new("published");
        let file_path = path.join(name);
        let source = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&file_path)?;
        const DATA: u64 = (1_u64 << 32) + 65536;
        const LENGTH: u64 = DATA + 16 * 1024 * 1024;
        source.set_len(LENGTH)?;
        source.write_all_at(b"sparse", DATA)?;
        source.sync_data()?;
        drop(source);

        let mut old_data = PublishedSparseFile::open(&dir, name)?;
        let mut other_reader = File::open(&file_path)?;
        other_reader.seek(io::SeekFrom::Start(7))?;
        assert_eq!(old_data.len(), LENGTH);
        assert!(!old_data.is_empty());
        assert_eq!(old_data.next_data_range(LENGTH)?, AppFileDataRange::End);
        assert_eq!(old_data.next_data_range(u64::MAX)?, AppFileDataRange::End);
        let first = old_data.next_data_range(0)?;
        match &first {
            AppFileDataRange::Data(span) => {
                assert!(span.contains(&DATA));
                assert!(span.start == 0 || span.start > u64::from(u32::MAX));
                if span.end != LENGTH {
                    assert_eq!(old_data.next_data_range(span.end)?, AppFileDataRange::End);
                }
            }
            AppFileDataRange::Unsupported => {}
            AppFileDataRange::End => panic!("lost the written range"),
        }
        let mut stage = AtomicAppFile::begin(&dir, name)?;
        stage.write_all(b"new")?;
        stage.commit().map_err(io::Error::other)?;
        assert_eq!(PublishedSparseFile::open(&dir, name)?.len(), 3);
        assert_eq!(old_data.next_data_range(0)?, first);
        let mut contents = [0; 6];
        assert_eq!(old_data.read_at(DATA, &mut contents)?, 6);
        assert_eq!(&contents, b"sparse");
        assert_eq!(old_data.read_at(LENGTH - 1, &mut contents)?, 1);
        assert_eq!(contents[0], 0);
        assert_eq!(old_data.read_at(u64::MAX, &mut contents)?, 0);
        assert_eq!(other_reader.stream_position()?, 7);
        std::os::unix::fs::symlink(&file_path, path.join("alias"))?;
        assert!(PublishedSparseFile::open(&dir, OsStr::new("alias")).is_err());
        Ok(())
    }

    #[test]
    fn sparse_stage_preserves_two_extents_and_abort_keeps_old_target() -> io::Result<()> {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!("lutinrs-sparse-copy-{}", std::process::id()));
        fs::create_dir(&path)?;
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path)?;
        let in_name = OsStr::new("source");
        let out_name = OsStr::new("published");
        let source = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path.join(in_name))?;
        const FIRST: u64 = 1024 * 1024;
        const SECOND: u64 = 4 * FIRST;
        const LENGTH: u64 = 8 * FIRST;
        source.set_len(LENGTH)?;
        source.write_all_at(b"first", FIRST)?;
        source.write_all_at(b"second", SECOND)?;
        source.sync_data()?;
        drop(source);
        fs::write(path.join(out_name), b"old")?;
        let mut source = PublishedSparseFile::open(&directory, in_name)?;
        let first = source.next_data_range(0)?;
        if matches!(first, AppFileDataRange::Unsupported) {
            assert_eq!(
                AtomicAppFile::begin_from_sparse_generation(
                    &directory,
                    out_name,
                    &mut source,
                    LENGTH,
                    2
                )
                .err()
                .map(|e| e.kind()),
                Some(io::ErrorKind::Unsupported)
            );
            assert_eq!(fs::read(path.join(out_name))?, b"old");
            assert_eq!(fs::read_dir(&path)?.count(), 2);
            return Ok(());
        }
        assert_eq!(
            AtomicAppFile::begin_from_sparse_generation(
                &directory,
                out_name,
                &mut source,
                LENGTH - 1,
                2
            )
            .err()
            .map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        if matches!(&first, AppFileDataRange::Data(range) if range.end < SECOND) {
            assert_eq!(
                AtomicAppFile::begin_from_sparse_generation(
                    &directory,
                    out_name,
                    &mut source,
                    LENGTH,
                    1
                )
                .err()
                .map(|e| e.kind()),
                Some(io::ErrorKind::InvalidInput)
            );
        }
        assert_eq!(fs::read(path.join(out_name))?, b"old");
        assert_eq!(fs::read_dir(&path)?.count(), 2);
        let old = File::open(path.join(out_name))?;
        let mut stage = AtomicAppFile::begin_from_sparse_generation(
            &directory,
            out_name,
            &mut source,
            LENGTH,
            2,
        )?;
        stage.write_all(b"!")?;
        stage.commit().map_err(io::Error::other)?;
        let output = File::open(path.join(out_name))?;
        assert_eq!(output.metadata()?.len(), LENGTH + 1);
        let mut text = [0; 6];
        output.read_exact_at(&mut text, FIRST)?;
        assert_eq!(&text, b"first\0");
        output.read_exact_at(&mut text, SECOND)?;
        assert_eq!(&text, b"second");
        output.read_exact_at(&mut text, SECOND + FIRST)?;
        assert_eq!(text, [0; 6]);
        let mut tail = [0; 2];
        output.read_exact_at(&mut tail, LENGTH - 1)?;
        assert_eq!(tail, [0, b'!']);
        let mut old_text = [0; 3];
        old.read_exact_at(&mut old_text, 0)?;
        assert_eq!(&old_text, b"old");
        assert_eq!(fs::read_dir(&path)?.count(), 2);
        Ok(())
    }

    #[test]
    fn unsupported_seek_is_not_a_no_data_result() {
        assert!(unsupported(&io::Error::from_raw_os_error(INVALID_ARGUMENT)));
        assert!(unsupported(&io::Error::from_raw_os_error(NOT_SUPPORTED)));
        assert!(!unsupported(&io::Error::from_raw_os_error(NO_SUCH_ADDRESS)));
    }
}
