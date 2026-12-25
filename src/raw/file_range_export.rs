//! Bounded positioned transfer from an app-owned regular file.
use std::{fs::File, io::{self, Write}, os::unix::fs::FileExt};

pub(super) enum FileRangePreflight { InvalidRange, Source(io::Error) }

pub(super) fn check_regular_file_range(file: &File, offset: u64, length: u64) -> Result<(), FileRangePreflight> {
    let end = offset.checked_add(length).filter(|&end| end <= i64::MAX as u64)
        .ok_or(FileRangePreflight::InvalidRange)?;
    let metadata = file.metadata().map_err(FileRangePreflight::Source)?;
    if !metadata.is_file() || end > metadata.len() { return Err(FileRangePreflight::InvalidRange); }
    Ok(())
}

pub(super) enum FileRangeCopyError { Source(io::Error), Target(io::Error) }

impl FileRangeCopyError {
    pub(super) fn into_io(self) -> io::Error {
        match self { Self::Source(error) | Self::Target(error) => error }
    }
}

/// Caller preflights source and keeps its own file contents stable if an
/// exact-generation snapshot is required. EOF during transfer is an error.
pub(super) fn copy_regular_file_range(
    file: &File, mut offset: u64, mut remaining: u64, scratch: &mut [u8], output: &mut impl Write,
) -> Result<(), FileRangeCopyError> {
    if remaining != 0 && scratch.is_empty() {
        return Err(FileRangeCopyError::Source(io::ErrorKind::InvalidInput.into()));
    }
    while remaining != 0 {
        let chunk = remaining.min(scratch.len().min(256 * 1024) as u64) as usize;
        let count = match file.read_at(&mut scratch[..chunk], offset) {
            Ok(0) => return Err(FileRangeCopyError::Source(io::ErrorKind::UnexpectedEof.into())),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(FileRangeCopyError::Source(error)),
        };
        output.write_all(&scratch[..count]).map_err(FileRangeCopyError::Target)?;
        offset += count as u64;
        remaining -= count as u64;
    }
    Ok(())
}
