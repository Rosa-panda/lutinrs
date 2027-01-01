//! Read-only APK asset access; direct Android NDK, no third-party bridge.
fn valid_path(path: &str, directory: bool) -> bool {
    if path.is_empty() {
        return directory;
    }
    !path.contains(['\\', '\0'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && !matches!(part, "." | ".."))
}

#[cfg(any(target_os = "android", test))]
fn buffer_length(length: u64, max_bytes: u64) -> Option<usize> {
    if length > max_bytes {
        return None;
    }
    usize::try_from(length)
        .ok()
        .filter(|&n| n <= isize::MAX as usize)
}

#[cfg(any(target_os = "android", test))]
fn asset_extent_fits(total: u64, offset: u64, length: u64) -> bool {
    offset.checked_add(length).is_some_and(|end| end <= total && end <= i64::MAX as u64)
}

#[cfg(any(target_os = "android", test))]
fn asset_extent_capacity(total: u64, offset: u64, length: u64, maximum: u64) -> Option<usize> {
    if !asset_extent_fits(total, offset, length) {
        return None;
    }
    buffer_length(length, maximum)
}

#[cfg(any(target_os = "android", test))]
fn at_asset_position<S: std::io::Seek, R>(
    stream: &mut S,
    offset: u64,
    read: impl FnOnce(&mut S) -> std::io::Result<R>,
) -> std::io::Result<R> {
    use std::io::{self, SeekFrom};

    let saved = stream.stream_position()?;
    let operation = (|| {
        if stream.seek(SeekFrom::Start(offset))? != offset {
            return Err(io::Error::other("APK asset did not reach requested extent"));
        }
        read(stream)
    })();
    if stream.seek(SeekFrom::Start(saved))? != saved {
        return Err(io::Error::other("APK asset cursor could not be restored"));
    }
    operation
}

#[cfg(any(target_os = "android", test))]
fn read_exact_preserving_position(
    stream: &mut (impl std::io::Read + std::io::Seek),
    offset: u64,
    output: &mut [u8],
) -> std::io::Result<()> {
    at_asset_position(stream, offset, |source| source.read_exact(output))
}

#[cfg(any(target_os = "android", test))]
fn read_vectored_preserving_position(
    stream: &mut (impl std::io::Read + std::io::Seek),
    total: u64,
    offset: u64,
    output: &mut [std::io::IoSliceMut<'_>],
) -> std::io::Result<()> {
    use std::io;
    const MAX_OUTPUTS: usize = 8;
    if output.len() > MAX_OUTPUTS {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "APK asset output count"));
    }
    let length = output.iter().try_fold(0_u64, |sum, slice| {
        sum.checked_add(u64::try_from(slice.len()).ok()?)
    }).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "APK asset output length"))?;
    if !asset_extent_fits(total, offset, length) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "APK asset vectored range"));
    }
    if length == 0 {
        return Ok(());
    }
    at_asset_position(stream, offset, |source| {
        for slice in output {
            if !slice.is_empty() {
                source.read_exact(slice)?;
            }
        }
        Ok(())
    })
}

#[cfg(any(target_os = "android", test))]
// Deliberate fallible reservation: vec![0; N] would lose the small-copy fallback.
#[allow(clippy::slow_vector_initialization)]
fn copy_exact_preserving_position(
    stream: &mut (impl std::io::Read + std::io::Seek),
    offset: u64,
    length: u64,
    output: &mut impl std::io::Write,
) -> std::io::Result<()> {
    if length == 0 {
        return Ok(());
    }
    at_asset_position(stream, offset, |source| {
        let mut bounded = std::io::Read::take(source, length);
        let copied = if length >= 1024 * 1024 {
            // A compressed AAsset is a custom native Read, not a file
            // descriptor eligible for a kernel copy. Batch its read calls.
            // Allocation failure can keep the original small-buffer path.
            let mut buffer = Vec::new();
            if buffer.try_reserve_exact(64 * 1024).is_ok() {
                buffer.resize(64 * 1024, 0);
                copy_asset_chunks(&mut bounded, output, &mut buffer)?
            } else {
                std::io::copy(&mut bounded, output)?
            }
        } else {
            std::io::copy(&mut bounded, output)?
        };
        if copied != length {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "short APK asset range"));
        }
        Ok(())
    })
}

#[cfg(any(target_os = "android", test))]
fn copy_asset_chunks(
    source: &mut impl std::io::Read,
    output: &mut impl std::io::Write,
    buffer: &mut [u8],
) -> std::io::Result<u64> {
    use std::io;
    let mut copied = 0;
    loop {
        match source.read(buffer) {
            Ok(0) => return Ok(copied),
            Ok(count) => {
                // Like io::copy, publish the returned prefix before asking
                // for more data, including when the next read reaches EOF.
                output.write_all(&buffer[..count])?;
                copied += count as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(any(target_os = "android", test))]
fn copy_cancellable_preserving_position(
    stream: &mut (impl std::io::Read + std::io::Seek),
    offset: u64,
    length: u64,
    output: &mut impl std::io::Write,
    mut cancelled: impl FnMut() -> std::io::Result<bool>,
) -> std::io::Result<bool> {
    if cancelled()? {
        return Ok(false);
    }
    if length == 0 {
        return Ok(true);
    }
    at_asset_position(stream, offset, |source| {
        let mut left = length;
        let mut buffer = [0; 16 * 1024];
        while left != 0 {
            if cancelled()? {
                return Ok(false);
            }
            let size = left.min(buffer.len() as u64) as usize;
            source.read_exact(&mut buffer[..size])?;
            if cancelled()? {
                return Ok(false);
            }
            output.write_all(&buffer[..size])?;
            left -= size as u64;
        }
        Ok(!cancelled()?)
    })
}

#[cfg(test)]
#[test]
fn long_asset_copy_batches_reads_restores_cursor_and_preserves_short_prefix() {
    use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
    struct Source { inner: Cursor<Vec<u8>>, reads: usize, interrupt: bool }
    impl Read for Source {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            if self.interrupt {
                self.interrupt = false;
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.inner.read(output)
        }
    }
    impl Seek for Source {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> { self.inner.seek(to) }
    }
    struct Writer { data: Vec<u8>, interrupt: bool, max: usize }
    impl Write for Writer {
        fn write(&mut self, input: &[u8]) -> io::Result<usize> {
            if self.interrupt {
                self.interrupt = false;
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = input.len().min(self.max.saturating_sub(self.data.len())).min(32768);
            if n == 0 { return Err(io::Error::other("synthetic output failure")); }
            self.data.extend_from_slice(&input[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    let length = 1024 * 1024 + 3;
    let bytes: Vec<u8> = (0..length + 13).map(|i| (i * 37) as u8).collect();
    let mut source = Source { inner: Cursor::new(bytes.clone()), reads: 0, interrupt: true };
    source.seek(SeekFrom::Start(7)).unwrap();
    let mut out = Writer { data: Vec::new(), interrupt: true, max: usize::MAX };
    copy_exact_preserving_position(&mut source, 11, length as u64, &mut out).unwrap();
    assert_eq!(out.data, bytes[11..11+length]);
    assert_eq!(source.stream_position().unwrap(), 7);
    assert_eq!(source.reads, 18); // 17 data reads and one interruption.
    let mut out = Vec::new();
    let err = copy_exact_preserving_position(&mut source, 11, (length + 5) as u64, &mut out).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(out, bytes[11..]);
    assert_eq!(source.stream_position().unwrap(), 7);
    let mut out = Writer { data: Vec::new(), interrupt: false, max: 70_001 };
    assert!(copy_exact_preserving_position(&mut source, 11, length as u64, &mut out).is_err());
    assert_eq!(out.data, bytes[11..11+70_001]);
    assert_eq!(source.stream_position().unwrap(), 7);
}

#[cfg(target_os = "android")]
mod platform {
    use super::super::super::{Env, Error, OwnedRef, RawEnv};
    use super::super::asset_region::AssetRegion;
    use super::super::calls::object_no_args;
    use super::super::native_configuration::{
        ConfigurationChanges, Configuration, NativeConfigurationTracker,
    };
    use super::{
        asset_extent_capacity, asset_extent_fits, buffer_length, copy_cancellable_preserving_position,
        copy_exact_preserving_position,
        read_exact_preserving_position, read_vectored_preserving_position, valid_path,
    };
    use crate::native::{SealedAppMemory, SealedMemoryGenerationError};
    use core::{
        ffi::{c_char, c_void, CStr},
        marker::PhantomData,
        ptr::NonNull,
    };
    use std::{
        ffi::CString,
        fs::File,
        io::{self, Read, Seek, SeekFrom},
        os::fd::{FromRawFd, OwnedFd},
        rc::Rc,
    };

    // Public Android NDK <android/asset_manager.h> and asset_manager_jni.h.
    #[link(name = "android")]
    extern "C" {
        fn AAssetManager_fromJava(env: *mut RawEnv, asset_manager: *mut c_void) -> *mut c_void;
        fn AAssetManager_open(
            manager: *mut c_void,
            filename: *const c_char,
            mode: i32,
        ) -> *mut c_void;
        fn AAssetManager_openDir(manager: *mut c_void, dirname: *const c_char) -> *mut c_void;
        fn AAssetDir_getNextFileName(dir: *mut c_void) -> *const c_char;
        fn AAssetDir_rewind(dir: *mut c_void);
        fn AAssetDir_close(dir: *mut c_void);
        fn AAsset_read(asset: *mut c_void, buffer: *mut c_void, count: usize) -> i32;
        fn AAsset_seek64(asset: *mut c_void, offset: i64, whence: i32) -> i64;
        fn AAsset_getBuffer(asset: *mut c_void) -> *const c_void;
        fn AAsset_isAllocated(asset: *mut c_void) -> i32;
        fn AAsset_getLength64(asset: *mut c_void) -> i64;
        fn AAsset_openFileDescriptor64(
            asset: *mut c_void,
            start: *mut i64,
            length: *mut i64,
        ) -> i32;
        fn AAsset_close(asset: *mut c_void);
    }

    /// Android access-pattern hints; Stream is the normal default.
    #[repr(i32)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum AssetMode {
        Unknown = 0,
        Random = 1,
        Streaming = 2,
        Buffer = 3,
    }

    /// Old name of [`AssetManager`].
    #[deprecated(note = "renamed to AssetManager")]
    pub type AppAssets<'env, 'thread> = AssetManager<'env, 'thread>;

    /// AssetManager whose Java owner is held in this exact JNI frame.
    /// An opened asset/dir borrows this guard, so it must close first.
    #[doc(alias = "AAssetManager")]
    #[doc(alias = "AppAssets")]
    pub struct AssetManager<'env, 'thread> {
        _java: OwnedRef<'env, 'thread>,
        native: NonNull<c_void>,
    }

    /// Borrowed native manager of this application's current Activity.
    /// Unlike AssetManager, this path needs no Java object lookup or JNI frame.
    /// The Activity callback owns the native manager; open children cannot
    /// outlive the borrowed context.
    pub struct NativeAssets<'activity> {
        native: NonNull<c_void>,
        _context: PhantomData<&'activity ()>,
        _thread: PhantomData<Rc<()>>,
    }

    impl NativeAssets<'_> {
        /// Only the native Activity implementation constructs this guard.
        /// SAFETY: the raw manager is live for the returned borrow and belongs
        /// to the app's current callback scope.
        pub(crate) unsafe fn from_activity(native: NonNull<c_void>) -> Self {
            Self {
                native,
                _context: PhantomData,
                _thread: PhantomData,
            }
        }
    }

    /// Old name of [`Asset`].
    #[deprecated(note = "renamed to Asset")]
    pub type AppAsset<'manager> = Asset<'manager>;

    /// Open read-only APK asset. Not shared across threads; close on Drop.
    #[doc(alias = "AAsset")]
    #[doc(alias = "AppAsset")]
    pub struct Asset<'manager> {
        native: NonNull<c_void>,
        _manager: PhantomData<&'manager ()>,
        _thread: PhantomData<Rc<()>>,
    }

    /// A read-only view of Android's asset backing, tied to the open asset.
    pub struct AppAssetBuffer<'asset> {
        bytes: &'asset [u8],
        allocated: bool,
    }

    impl<'asset> AppAssetBuffer<'asset> {
        /// All bytes of the asset, including any preceding stream position.
        pub fn as_bytes(&self) -> &'asset [u8] {
            self.bytes
        }

        /// Whether Android reports a buffer allocated in RAM rather than a
        /// file mapping. False also represents an empty asset.
        pub fn is_allocated(&self) -> bool {
            self.allocated
        }
    }

    /// Old name of [`AssetDir`].
    #[deprecated(note = "renamed to AssetDir")]
    pub type AppAssetDir<'manager> = AssetDir<'manager>;

    /// Exclusive native APK asset directory iterator. Borrow native names
    /// for one step, or use Iterator for owned UTF-8 names.
    #[doc(alias = "AAssetDir")]
    #[doc(alias = "AppAssetDir")]
    pub struct AssetDir<'manager> {
        native: NonNull<c_void>,
        _manager: PhantomData<&'manager ()>,
        _thread: PhantomData<Rc<()>>,
    }

    impl<'thread> Env<'thread> {
        /// Obtain the app's packaged asset manager, retaining its Java owner
        /// locally for all uses of the native manager and its children.
        /// # Safety
        /// Context is a live app-owned Android Context in this VM, usable
        /// on the current JNI thread through this call.
        pub unsafe fn app_assets(
            &self,
            context: NonNull<c_void>,
        ) -> Result<AssetManager<'_, 'thread>, Error> {
            let class = self.find_class(c"android/content/Context")?;
            // SAFETY: caller supplies a live Context and exact AssetManager getter.
            let java = unsafe {
                object_no_args(
                    self,
                    context,
                    &class,
                    c"getAssets",
                    c"()Landroid/content/res/AssetManager;",
                    "Context.getAssets",
                )
            }?;
            // SAFETY: NDK receives a live JNIEnv and a Java AssetManager.
            // The local ref is kept by AssetManager, per NDK's lifetime contract.
            let native = unsafe { AAssetManager_fromJava(self.ptr.as_ptr(), java.ptr.as_ptr()) };
            let native = self.checked_pointer(native, "AAssetManager_fromJava")?;
            Ok(AssetManager {
                _java: java,
                native,
            })
        }
    }

    fn name(path: &str, directory: bool) -> io::Result<CString> {
        if !valid_path(path, directory) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a relative APK asset path",
            ));
        }
        CString::new(path)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid asset name"))
    }

    fn open_asset<'manager>(
        manager: &'manager NonNull<c_void>,
        path: &str,
        mode: AssetMode,
    ) -> io::Result<Asset<'manager>> {
        let path = name(path, false)?;
        // SAFETY: callers borrow a live platform manager and valid path.
        let native = unsafe { AAssetManager_open(manager.as_ptr(), path.as_ptr(), mode as i32) };
        let native = NonNull::new(native).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "APK asset could not be opened")
        })?;
        Ok(Asset {
            native,
            _manager: PhantomData,
            _thread: PhantomData,
        })
    }

    fn open_asset_dir<'manager>(
        manager: &'manager NonNull<c_void>,
        path: &str,
    ) -> io::Result<AssetDir<'manager>> {
        let path = name(path, true)?;
        // SAFETY: callers borrow a live platform manager and valid path.
        let native = unsafe { AAssetManager_openDir(manager.as_ptr(), path.as_ptr()) };
        let native = NonNull::new(native).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "APK asset directory could not be opened",
            )
        })?;
        Ok(AssetDir {
            native,
            _manager: PhantomData,
            _thread: PhantomData,
        })
    }

    macro_rules! asset_access {
        () => {
            pub fn open(&self, path: &str) -> io::Result<Asset<'_>> {
                self.open_with_mode(path, AssetMode::Streaming)
            }

            pub fn open_with_mode(&self, path: &str, mode: AssetMode) -> io::Result<Asset<'_>> {
                open_asset(&self.native, path, mode)
            }

            /// Copy the current app resource configuration using the public NDK.
            pub fn configuration(&self) -> io::Result<Configuration> {
                // SAFETY: borrowed guard preserves its manager's lifetime.
                unsafe { Configuration::from_manager(self.native) }
            }

            /// Refresh a preallocated snapshot; no native heap allocation by
            /// this wrapper. Keep the previous snapshot separately for diff.
            pub fn refresh_configuration(&self, snapshot: &mut Configuration) {
                // SAFETY: borrowed manager, unique mutable snapshot.
                unsafe {
                    snapshot.refresh_from_manager(self.native);
                }
            }

            /// Capture the initial configuration and allocate a reusable comparison slot.
            pub fn configuration_tracker(&self) -> io::Result<NativeConfigurationTracker> {
                // SAFETY: the guard preserves the manager throughout the native copy.
                unsafe { NativeConfigurationTracker::from_manager(self.native) }
            }

            /// Replace the current snapshot and report the full NDK diff without
            /// allocating a new snapshot. Use the same resource scope as at construction.
            pub fn refresh_configuration_tracker(
                &self,
                tracker: &mut NativeConfigurationTracker,
            ) -> ConfigurationChanges {
                // SAFETY: the guard preserves the manager; the tracker is borrowed uniquely.
                unsafe { tracker.refresh_from_manager(self.native) }
            }

            /// Iterate filenames directly in an asset directory (empty string = root).
            pub fn open_dir(&self, path: &str) -> io::Result<AssetDir<'_>> {
                open_asset_dir(&self.native, path)
            }
        };
    }

    impl AssetManager<'_, '_> {
        asset_access!();
    }

    impl NativeAssets<'_> {
        asset_access!();
    }

    impl Asset<'_> {
        /// For crate-owned native decoders that exclusively borrow this guard.
        pub(crate) fn native_input_ptr(&mut self) -> NonNull<c_void> {
            self.native
        }

        pub fn len(&self) -> io::Result<u64> {
            // SAFETY: this guard owns the live asset.
            u64::try_from(unsafe { AAsset_getLength64(self.native.as_ptr()) })
                .map_err(|_| io::Error::other("invalid APK asset length"))
        }

        /// Fill an exact range of this APK asset, including compressed assets,
        /// into caller-owned memory without a descriptor or whole-asset buffer.
        /// The sequential cursor is restored. Android may still decompress
        /// internally; prefer [`Self::try_region`] for repeated positional
        /// reads of uncompressed assets.
        ///
        /// An invalid range is rejected before modifying the destination.
        /// A native read may overwrite part of it before failing, as with
        /// `Read::read_exact`. A restore failure takes precedence.
        pub fn read_exact_at(&mut self, offset: u64, destination: &mut [u8]) -> io::Result<()> {
            let length = u64::try_from(destination.len()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "APK asset destination length")
            })?;
            asset_extent_capacity(self.len()?, offset, length, length)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "APK asset range"))?;
            if destination.is_empty() {
                return Ok(());
            }
            read_exact_preserving_position(self, offset, destination)
        }

        /// Fill up to eight caller-owned slices from one contiguous APK
        /// extent, treating them as a single ordered destination. Empty
        /// slices are skipped. Validates the full range before any writes;
        /// short/native failures can leave a partial prefix written.
        ///
        /// Reuses one stream position for the entire read and restores the
        /// original cursor afterward (restore errors take precedence).
        /// No whole-asset buffer or caller-side join buffer is requested.
        /// Android can still decompress internally.
        pub fn read_exact_vectored_at(
            &mut self, offset: u64, output: &mut [io::IoSliceMut<'_>],
        ) -> io::Result<()> {
            let total = self.len()?;
            read_vectored_preserving_position(self, total, offset, output)
        }

        pub(crate) fn validate_stream_extent(&self, offset: u64, length: u64) -> io::Result<()> {
            if asset_extent_fits(self.len()?, offset, length) {
                Ok(())
            } else {
                Err(io::Error::new(io::ErrorKind::InvalidInput, "APK asset stream extent"))
            }
        }

        pub(crate) fn copy_validated_extent(
            &mut self,
            offset: u64,
            length: u64,
            output: &mut impl std::io::Write,
        ) -> io::Result<()> {
            copy_exact_preserving_position(self, offset, length, output)
        }

        pub(crate) fn copy_validated_extent_cancellable(
            &mut self, offset: u64, length: u64, output: &mut impl std::io::Write,
            cancelled: impl FnMut() -> io::Result<bool>,
        ) -> io::Result<bool> {
            copy_cancellable_preserving_position(self, offset, length, output, cancelled)
        }

        /// Stream only this APK asset range into newly sealed anonymous
        /// memory, without requesting a whole-asset buffer. This also works
        /// for a compressed asset without a file descriptor extent. Android
        /// may still decompress internally; this avoids an intermediate
        /// full-size app buffer, not the act of decompression or copying.
        ///
        /// The current cursor is restored before a result is exposed. If
        /// Android cannot restore it, return the seek error and discard any
        /// new descriptor. Needs Linux 6.3+ (`MFD_NOEXEC_SEAL`); on older
        /// kernels it fails with `io::ErrorKind::Unsupported`, detectable with
        /// [`StrictMemfdUnavailable::find`](crate::native::StrictMemfdUnavailable::find).
        pub fn seal_range(
            &mut self, name: &CStr, offset: u64, length: u64, max_bytes: u64,
        ) -> io::Result<SealedAppMemory> {
            let capacity = asset_extent_capacity(self.len()?, offset, length, max_bytes)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "APK asset extent or byte limit"))?;
            let sealed = SealedAppMemory::try_generate(name, capacity, |target| {
                read_exact_preserving_position(self, offset, target)?;
                Ok(target.len())
            });
            sealed.map_err(|failure| match failure {
                SealedMemoryGenerationError::Generate(error)
                | SealedMemoryGenerationError::Native(error) => error,
                SealedMemoryGenerationError::LengthOutOfBounds =>
                    io::Error::new(io::ErrorKind::InvalidInput, "APK asset sealed extent is too large"),
            })
        }

        /// Borrow Android's whole asset buffer without copying into Rust.
        ///
        /// Android can allocate and decompress into RAM on the first call.
        /// A size beyond `max_bytes` or Rust's slice limit is rejected before
        /// requesting the buffer. For larger assets prefer streaming or
        /// [the independent descriptor reader](Self::try_region).
        /// The exclusive borrow prevents Read, Seek or close while any view
        /// or slice is live. No pointer escapes the asset's lifetime.
        pub fn borrow_buffer(&mut self, max_bytes: u64) -> io::Result<AppAssetBuffer<'_>> {
            let length = buffer_length(self.len()?, max_bytes).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "APK asset exceeds buffer limit",
                )
            })?;
            if length == 0 {
                return Ok(AppAssetBuffer {
                    bytes: &[],
                    allocated: false,
                });
            }
            // SAFETY: exclusive live AAsset. The NDK returns a read-only
            // buffer of its total length, or null on failure.
            let ptr = unsafe { AAsset_getBuffer(self.native.as_ptr()) }.cast::<u8>();
            if ptr.is_null() {
                return Err(io::Error::other("APK asset buffer unavailable"));
            }
            // SAFETY: non-null initialized NDK buffer, len <= isize::MAX,
            // alignment 1; Android retains backing until this asset closes.
            // The status query does not modify or release the backing.
            let allocated = unsafe { AAsset_isAllocated(self.native.as_ptr()) != 0 };
            let bytes = unsafe { core::slice::from_raw_parts(ptr, length) };
            Ok(AppAssetBuffer { bytes, allocated })
        }

        /// Obtain an independent bounded positional reader for an uncompressed
        /// asset. Compressed assets have no direct descriptor; keep using Read.
        pub fn try_region(&self) -> io::Result<Option<AssetRegion>> {
            let (mut start, mut length) = (-1i64, -1i64);
            // SAFETY: live asset; both output slots match off64_t. Android
            // returns a newly owned descriptor on success.
            let fd = unsafe {
                AAsset_openFileDescriptor64(self.native.as_ptr(), &mut start, &mut length)
            };
            if fd < 0 {
                return Ok(None);
            }
            // SAFETY: successful native return transfers a fresh descriptor.
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            let region = AssetRegion::new(File::from(fd), start, length)?;
            if region.len() != self.len()? {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "APK asset extent length mismatch",
                ));
            }
            Ok(Some(region))
        }

        pub fn is_empty(&self) -> io::Result<bool> {
            self.len().map(|length| length == 0)
        }
    }

    impl Read for Asset<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if buffer.is_empty() {
                return Ok(0);
            }
            let count = buffer.len().min(i32::MAX as usize);
            // SAFETY: exclusive access to the native asset, writable buffer
            // of at least count bytes, count within the NDK int return range.
            let result =
                unsafe { AAsset_read(self.native.as_ptr(), buffer.as_mut_ptr().cast(), count) };
            if result < 0 || result as usize > count {
                Err(io::Error::other("APK asset read failed"))
            } else {
                Ok(result as usize)
            }
        }
    }

    impl Seek for Asset<'_> {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            let (offset, whence) = match position {
                SeekFrom::Start(n) => (
                    i64::try_from(n).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidInput, "asset offset exceeds i64")
                    })?,
                    0,
                ),
                SeekFrom::Current(n) => (n, 1),
                SeekFrom::End(n) => (n, 2),
            };
            // SAFETY: exclusive live asset, whence as specified by NDK stdio.
            let result = unsafe { AAsset_seek64(self.native.as_ptr(), offset, whence) };
            u64::try_from(result).map_err(|_| io::Error::other("APK asset seek failed"))
        }
    }

    impl Drop for Asset<'_> {
        fn drop(&mut self) {
            // SAFETY: sole owner closes asset before the borrowed manager drops.
            unsafe { AAsset_close(self.native.as_ptr()) };
        }
    }

    impl AssetDir<'_> {
        /// Borrow the next regular-file name as native bytes without a copy.
        /// The exclusive borrow prevents advancing, rewinding or dropping
        /// this iterator while the native filename scratch slot is live.
        pub fn next_name(&mut self) -> Option<&CStr> {
            // SAFETY: exclusive native iterator, and the NDK result remains
            // a valid C string until the next operation on this same owner.
            let ptr = unsafe { AAssetDir_getNextFileName(self.native.as_ptr()) };
            if ptr.is_null() {
                None
            } else {
                Some(unsafe { CStr::from_ptr(ptr) })
            }
        }

        /// Reset the native position. Asset-directory enumeration is
        /// packaged APK data, not filesystem traversal or recursive listing.
        pub fn rewind(&mut self) {
            // SAFETY: unique borrow keeps all returned names out of scope.
            unsafe { AAssetDir_rewind(self.native.as_ptr()) };
        }
    }

    impl Iterator for AssetDir<'_> {
        type Item = io::Result<String>;
        fn next(&mut self) -> Option<Self::Item> {
            self.next_name().map(|name| {
                name.to_str().map(str::to_owned).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 APK asset name")
                })
            })
        }
    }

    impl Drop for AssetDir<'_> {
        fn drop(&mut self) {
            // SAFETY: sole owner closes iterator before manager drops.
            unsafe { AAssetDir_close(self.native.as_ptr()) };
        }
    }
}

#[cfg(target_os = "android")]
pub use platform::{Asset, AppAssetBuffer, AssetDir, AssetManager, AssetMode, NativeAssets};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use platform::AppAsset;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use platform::AppAssetDir;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use platform::AppAssets;

#[cfg(test)]
mod tests {
    use super::{
        buffer_length, copy_cancellable_preserving_position, copy_exact_preserving_position,
        read_exact_preserving_position, read_vectored_preserving_position, valid_path,
    };
    use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};

    #[test]
    fn compressed_style_vectored_read_validates_all_outputs_and_restores_once() {
        use std::io::IoSliceMut;
        struct Tracked {
            stream: Cursor<&'static [u8]>,
            seeks: Vec<u64>,
        }
        impl Seek for Tracked {
            fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
                if let SeekFrom::Start(start) = position { self.seeks.push(start); }
                self.stream.seek(position)
            }
        }
        impl Read for Tracked {
            fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
                let chunk = output.len().min(2);
                self.stream.read(&mut output[..chunk])
            }
        }
        let mut stream = Tracked { stream: Cursor::new(b"0123456789"), seeks: Vec::new() };
        stream.stream.set_position(8);
        let mut first = [0xa5_u8; 3];
        let mut last = [0x5a_u8; 2];
        let mut empty = [];
        let mut output = [IoSliceMut::new(&mut first), IoSliceMut::new(&mut empty), IoSliceMut::new(&mut last)];
        let invalid = read_vectored_preserving_position(&mut stream, 10, 6, &mut output).unwrap_err();
        assert_eq!(invalid.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(&*output[0], &[0xa5; 3]);
        assert_eq!(&*output[2], &[0x5a; 2]);
        let mut bytes = [[0_u8; 1]; 9];
        let mut too_many = bytes.each_mut().map(|item| IoSliceMut::new(&mut item[..]));
        assert_eq!(read_vectored_preserving_position(&mut stream, 10, 0, &mut too_many)
            .unwrap_err().kind(), io::ErrorKind::InvalidInput);
        read_vectored_preserving_position(&mut stream, 10, 10, &mut []).unwrap();
        assert!(stream.seeks.is_empty());
        read_vectored_preserving_position(&mut stream, 10, 1, &mut output).unwrap();
        assert_eq!(&*output[0], b"123");
        assert_eq!(&*output[2], b"45");
        assert_eq!(stream.seeks, [1, 8]);
        assert_eq!(stream.stream.position(), 8);
        // A native source can fail after a validated request began.
        assert_eq!(read_vectored_preserving_position(&mut stream, 20, 7, &mut output)
            .unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(&*output[0], b"789");
        assert_eq!(&*output[2], b"45");
        assert_eq!(stream.seeks, [1, 8, 7, 8]);
        assert_eq!(stream.stream.position(), 8);
    }

    #[test]
    fn cooperative_cancel_after_a_chunk_restores_asset_cursor() {
        let mut stream = Cursor::new(vec![0x5a_u8; 48 * 1024]);
        stream.set_position(7);
        let mut copied = Vec::new();
        let mut checks = 0;
        let finished = copy_cancellable_preserving_position(
            &mut stream, 3, 32 * 1024, &mut copied,
            || { checks += 1; Ok(checks == 5) },
        ).unwrap();
        assert!(!finished);
        assert_eq!(copied.len(), 16 * 1024);
        assert!(copied.iter().all(|&byte| byte == 0x5a));
        assert_eq!(stream.position(), 7);
    }

    #[test]
    fn stream_copy_preserves_source_cursor_after_output_error_or_short_input() {
        struct Reject;
        impl Write for Reject {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        let mut stream = Cursor::new(b"abcdef");
        stream.set_position(3);
        let mut output = Vec::new();
        copy_exact_preserving_position(&mut stream, 1, 4, &mut output).unwrap();
        assert_eq!(output, b"bcde");
        assert_eq!(stream.position(), 3);
        assert_eq!(
            copy_exact_preserving_position(&mut stream, 1, 2, &mut Reject).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe,
        );
        assert_eq!(stream.position(), 3);
        assert_eq!(
            copy_exact_preserving_position(&mut stream, 5, 2, &mut Vec::new()).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof,
        );
        assert_eq!(stream.position(), 3);
    }

    #[test]
    fn positional_stream_read_restores_cursor_on_success_and_short_read() {
        let mut stream = Cursor::new(b"abcdef");
        stream.seek(SeekFrom::Start(3)).unwrap();
        let mut pair = [0; 2];
        read_exact_preserving_position(&mut stream, 1, &mut pair).unwrap();
        assert_eq!(&pair, b"bc");
        assert_eq!(stream.position(), 3);
        assert_eq!(
            read_exact_preserving_position(&mut stream, 5, &mut pair).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof,
        );
        assert_eq!(stream.position(), 3);
    }

    #[test]
    fn failed_cursor_restore_is_not_reported_as_a_successful_read() {
        struct NoRestore(Cursor<&'static [u8]>);
        impl Read for NoRestore {
            fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
                self.0.read(dst)
            }
        }
        impl Seek for NoRestore {
            fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
                if position == SeekFrom::Start(3) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                self.0.seek(position)
            }
        }
        let mut inner = Cursor::new(&b"abcdef"[..]);
        inner.set_position(3);
        let mut stream = NoRestore(inner);
        assert_eq!(
            read_exact_preserving_position(&mut stream, 0, &mut [0; 2]).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied,
        );
    }

    #[test]
    fn buffer_cap_is_inclusive_and_checks_rust_slice_limit() {
        assert_eq!(buffer_length(0, 0), Some(0));
        assert_eq!(buffer_length(7, 7), Some(7));
        assert_eq!(buffer_length(8, 7), None);
        let slice_max = isize::MAX as u64;
        assert_eq!(
            buffer_length(slice_max, u64::MAX),
            Some(isize::MAX as usize)
        );
        assert_eq!(buffer_length(slice_max + 1, u64::MAX), None);
    }

    #[test]
    fn asset_names_stay_relative() {
        assert!(valid_path("", true));
        for good in ["file.txt", "nested/文件", "a/b/c"] {
            assert!(valid_path(good, false));
        }
        for bad in [
            "", "/a", "../a", "a/../b", "./a", "a//b", "a/", "a\\b", "a\0b",
        ] {
            assert!(!valid_path(bad, false));
        }
    }
}


#[cfg(test)]
#[test]
fn sealed_asset_extent_checks_source_and_size_before_allocation() {
    assert_eq!(asset_extent_capacity(30, 7, 14, 14), Some(14));
    assert_eq!(asset_extent_capacity(30, 30, 0, 1), Some(0));
    assert_eq!(asset_extent_capacity(30, 30, 1, 5), None);
    assert_eq!(asset_extent_capacity(30, 7, 14, 13), None);
    assert_eq!(asset_extent_capacity(u64::MAX, u64::MAX, 1, u64::MAX), None);
    assert_eq!(asset_extent_capacity(u64::MAX, i64::MAX as u64, 1, u64::MAX), None);
}
