//! Owned read-only view of one uncompressed asset, not its containing APK.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
};

#[cfg(any(
    target_os = "android",
    all(test, target_os = "linux", target_env = "gnu")
))]
use {
    core::{ffi::c_void, marker::PhantomData, ptr::NonNull},
    std::{io::IoSliceMut, os::fd::{AsFd, AsRawFd}},
};

#[cfg(any(
    target_os = "android",
    all(test, target_os = "linux", target_env = "gnu")
))]
#[link(name = "c")]
unsafe extern "C" {
    fn mmap64(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

/// Scoped read-only mapping exposing exactly one stored APK asset extent.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub struct AssetReadMapping<'region> {
    base: Option<NonNull<u8>>,
    mapped_len: usize,
    prefix: usize,
    length: usize,
    _region: PhantomData<&'region AssetRegion>,
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
impl AssetReadMapping<'_> {
    /// Prefault the pages covering this read-only APK window. The kernel
    /// may bring in alignment padding, but Rust still exposes only this
    /// asset's bytes. Use on a worker: it can perform filesystem I/O.
    /// Empty mappings are a no-op; native errors and partial prefault
    /// behavior are preserved. Pages are not locked or guaranteed resident.
    pub fn prefault_readable(&self) -> io::Result<()> {
        use crate::native::mapped_read_advice::{advise_read_mapping, ReadMappingAdvice};
        let Some(base) = self.base else { return Ok(()); };
        // SAFETY: self owns the still-live private read-only mmap at its
        // exact aligned origin. The mapping length includes its prefix.
        unsafe { advise_read_mapping(base, self.mapped_len, ReadMappingAdvice::PopulateReadable) }
    }

    pub fn as_bytes(&self) -> &[u8] {
        let Some(base) = self.base else { return &[]; };
        // SAFETY: the checked slice excludes alignment padding and stays
        // in an immutable backing file for the lifetime of this mapping.
        unsafe { core::slice::from_raw_parts(base.as_ptr().add(self.prefix), self.length) }
    }
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
impl Drop for AssetReadMapping<'_> {
    fn drop(&mut self) {
        if let Some(base) = self.base {
            // SAFETY: exact mmap origin and length, exclusively owned.
            unsafe { munmap(base.as_ptr().cast(), self.mapped_len) };
        }
    }
}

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
    #[cfg(feature = "media-codec")]
    pub(crate) fn into_file_extent(self) -> (File, u64, u64) {
        (self.file, self.start, self.length)
    }

    /// Keep the actual APK descriptor private to in-crate native staging.
    #[cfg(target_os = "android")]
    pub(crate) fn borrow_file_extent(&self) -> (&File, u64, u64) {
        (&self.file, self.start, self.length)
    }

    pub fn len(&self) -> u64 {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Ask the kernel to read ahead within this stored asset window without
    /// mapping bytes or moving the cursor. The operating system may align
    /// or ignore the hint; this does not prove the pages are resident.
    /// A zero-length range is a no-op, not a request for the rest of the APK.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    pub fn hint_read_ahead(&self, offset: u64, length: u64) -> io::Result<()> {
        if offset > self.length || length > self.length - offset {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "read-ahead outside APK asset extent"));
        }
        super::positioned_io::hint_read_ahead(self.file.as_fd(), self.start + offset, length)
    }

    /// Open an independently owned, bounded window of this stored asset.
    /// Offsets are relative to this view; nested windows can never expand
    /// into the parent prefix, suffix or adjacent APK entries.
    /// No payload is copied and the parent's logical cursor does not move.
    pub fn subregion(&self, offset: u64, length: u64) -> io::Result<Self> {
        if offset > self.length || length > self.length - offset {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "subregion outside APK asset extent"));
        }
        // The parent established start + length <= i64::MAX. The child
        // stays within that checked window. Both use positional I/O even
        // though the duplicated descriptor shares an open description.
        Ok(Self {
            file: self.file.try_clone()?,
            start: self.start + offset,
            length,
            position: 0,
        })
    }

    /// Map only this stored window as a read-only slice without moving
    /// the cursor. Kernel page alignment can include padding, but the
    /// slice exposes only the checked extent. Empty windows map nothing.
    ///
    /// # Safety
    /// The backing file must remain immutable, including through other
    /// handles or processes, for the lifetime of the mapping. It must not
    /// be truncated or hole-punched. If this is uncertain, use reads instead.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    pub unsafe fn map_read(&self, max_bytes: usize) -> io::Result<AssetReadMapping<'_>> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "asset mapping exceeds bound");
        let length = usize::try_from(self.length).map_err(|_| invalid())?;
        if length > max_bytes {
            return Err(invalid());
        }
        if length == 0 {
            return Ok(AssetReadMapping {
                base: None, mapped_len: 0, prefix: 0, length: 0, _region: PhantomData,
            });
        }
        if self.file.metadata()?.len() < self.start + self.length {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "APK asset backing file became shorter"));
        }
        let page = crate::native::NativePageSize::current()?.bytes() as u64;
        let prefix = (self.start % page) as usize;
        let mapped_len = length.checked_add(prefix)
            .filter(|&len| len <= isize::MAX as usize)
            .ok_or_else(invalid)?;
        let aligned = (self.start - prefix as u64) as i64;
        const PROT_READ: i32 = 1;
        const MAP_PRIVATE: i32 = 2;
        // SAFETY: bounded aligned file offset, private non-executable
        // mapping, and the caller guarantees backing file immutability.
        let raw = unsafe {
            mmap64(core::ptr::null_mut(), mapped_len, PROT_READ, MAP_PRIVATE, self.file.as_raw_fd(), aligned)
        };
        if raw as usize == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        let Some(base) = NonNull::new(raw.cast::<u8>()) else {
            // SAFETY: successful mapping at zero cannot back a Rust slice.
            unsafe { munmap(raw, mapped_len) };
            return Err(io::Error::other("asset mmap returned address zero"));
        };
        Ok(AssetReadMapping { base: Some(base), mapped_len, prefix, length, _region: PhantomData })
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

    /// Scatter a positional read into up to sixteen nonempty slices.
    /// Reads at most this asset's remaining bytes and leaves suffix
    /// destination bytes untouched, even if another ZIP entry follows.
    /// This shares the usual blocking file-I/O semantics of `read_at`.
    #[cfg(any(
        target_os = "android",
        all(test, target_os = "linux", target_env = "gnu")
    ))]
    pub fn read_vectored_at(
        &self,
        offset: u64,
        output: &mut [IoSliceMut<'_>],
    ) -> io::Result<usize> {
        let remaining = self.length.saturating_sub(offset);
        if remaining == 0 {
            return Ok(0);
        }
        let result = super::positioned_io::read_bounded_at(self.file.as_fd(), self.start + offset, remaining, output)?;
        Ok(result.bytes)
    }
}

impl Read for AssetRegion {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.read_at(self.position, buffer)?;
        self.position += count as u64;
        Ok(count)
    }

    #[cfg(any(
        target_os = "android",
        all(test, target_os = "linux", target_env = "gnu")
    ))]
    fn read_vectored(&mut self, output: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        let count = self.read_vectored_at(self.position, output)?;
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

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn scatter_stops_at_asset_boundary_and_preserves_positional_cursor() {
        let mut region = AssetRegion::new(fixture(), 6, 5).unwrap();
        let mut first = [0x55; 2];
        let mut tail = [0x55; 4];
        let mut extra = [0x77; 2];
        let mut empty = [0; 0];
        region.seek(SeekFrom::Start(1)).unwrap();
        assert_eq!(
            region
                .read_vectored_at(
                    2,
                    &mut [
                        IoSliceMut::new(&mut empty),
                        IoSliceMut::new(&mut first),
                        IoSliceMut::new(&mut tail),
                        IoSliceMut::new(&mut extra),
                    ]
                )
                .unwrap(),
            3
        );
        assert_eq!(&first, b"SE");
        assert_eq!(tail, [b'T', 0x55, 0x55, 0x55]);
        assert_eq!(extra, [0x77; 2]);
        assert_eq!(region.stream_position().unwrap(), 1);
        assert_eq!(
            region
                .read_vectored(&mut [IoSliceMut::new(&mut first), IoSliceMut::new(&mut tail)])
                .unwrap(),
            4
        );
        assert_eq!(region.stream_position().unwrap(), 5);
        assert_eq!(
            region
                .read_vectored_at(u64::MAX, &mut [IoSliceMut::new(&mut extra)])
                .unwrap(),
            0
        );
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn scatter_retains_full_64_bit_asset_offset() {
        let file = fixture();
        let start = 0x1_0000_0010_u64;
        file.write_all_at(b"extent-tail", start).unwrap();
        let region = AssetRegion::new(file, start as i64 + 1, 4).unwrap();
        let mut first = [0x55; 1];
        let mut rest = [0x55; 4];
        assert_eq!(
            region
                .read_vectored_at(
                    0,
                    &mut [IoSliceMut::new(&mut first), IoSliceMut::new(&mut rest)]
                )
                .unwrap(),
            4
        );
        assert_eq!(&first, b"x");
        assert_eq!(rest, [b't', b'e', b'n', 0x55]);
        let child = region.subregion(1, 2).unwrap();
        drop(region);
        assert_eq!(child.read_at(0, &mut rest).unwrap(), 2);
        assert_eq!(rest, [b't', b'e', b'n', 0x55]);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn maps_an_unaligned_nested_window_across_pages_above_four_gib() {
        let file = fixture();
        let page = crate::native::NativePageSize::current().unwrap().bytes() as u64;
        let boundary = (0x1_0000_0000_u64 / page + 1) * page;
        let start = boundary - 3;
        file.write_all_at(b"XabcdeY", start).unwrap();
        let parent = AssetRegion::new(file, start as i64, 7).unwrap();
        let mut child = parent.subregion(1, 5).unwrap();
        child.seek(SeekFrom::Start(1)).unwrap();
        child.hint_read_ahead(1, 4).unwrap();
        child.hint_read_ahead(5, 0).unwrap();
        assert_eq!(child.hint_read_ahead(5, 1).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(child.hint_read_ahead(1, u64::MAX).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(child.stream_position().unwrap(), 1);
        // SAFETY: unlinked test file; no writer is used after setup.
        assert_eq!(unsafe { child.map_read(4) }.err().unwrap().kind(), io::ErrorKind::InvalidInput);
        let mapping = unsafe { child.map_read(5) }.unwrap();
        if let Err(error) = mapping.prefault_readable() {
            // Scope remains usable when Linux lacks MADV_POPULATE_READ.
            assert_eq!(error.raw_os_error(), Some(22));
        }
        assert_eq!(mapping.as_bytes(), b"abcde");
        drop(mapping);
        assert_eq!(child.stream_position().unwrap(), 1);
        let empty = child.subregion(5, 0).unwrap();
        let empty_mapping = unsafe { empty.map_read(0) }.unwrap();
        empty_mapping.prefault_readable().unwrap();
        assert!(empty_mapping.as_bytes().is_empty());
    }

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
    fn nested_asset_windows_cannot_expand_and_outlive_the_parent() {
        let mut parent = AssetRegion::new(fixture(), 6, 5).unwrap();
        parent.seek(SeekFrom::Start(1)).unwrap();
        let child = parent.subregion(1, 3).unwrap();
        let mut nested = child.subregion(1, 2).unwrap();
        assert_eq!(parent.stream_position().unwrap(), 1);
        assert_eq!(child.subregion(3, 0).unwrap().read_at(0, &mut [0; 4]).unwrap(), 0);
        assert!(child.subregion(3, 1).is_err());
        assert!(child.subregion(4, 0).is_err());
        assert!(child.subregion(1, u64::MAX).is_err());
        assert!(child.subregion(u64::MAX, 0).is_err());
        drop(parent);
        drop(child);
        let mut bytes = [0x55; 4];
        assert_eq!(nested.read(&mut bytes).unwrap(), 2);
        assert_eq!(bytes, [b'S', b'E', 0x55, 0x55]);
        assert_eq!(nested.read(&mut bytes).unwrap(), 0);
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
