//! Read only a provider-declared window or bounded whole regular file selected by the app.
use super::{document_grants::{document_resolver, document_resolver_uri}, SelectedDocument};
use super::super::{ListedDocumentTreeFile, ListedVisualMedia};
#[cfg(target_os = "android")]
use super::DocumentOpenCancellation;
use super::super::{calls::method_id, intent::new_key};
use super::super::super::{Env, Error, JValue, OwnedRef};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};
use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
};

#[link(name = "c")]
unsafe extern "C" {
    fn pread64(fd: i32, buffer: *mut c_void, count: usize, offset: i64) -> isize;
}

#[derive(Debug)]
#[non_exhaustive]
pub enum DocumentSliceError {
    Bridge(Error),
    UnknownLength,
    InvalidExtent,
    ByteLimit,
    OpenSignalAlreadyUsed,
    Read { error: io::Error, close: Option<Error> },
    Close(Error),
}
impl From<Error> for DocumentSliceError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for DocumentSliceError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) | Self::Close(error) => error.fmt(f),
            Self::UnknownLength => f.write_str("selected provider did not supply a finite byte window or whole regular file"),
            Self::InvalidExtent => f.write_str("selected provider returned an invalid byte window"),
            Self::ByteLimit => f.write_str("selected document window exceeds caller byte budget"),
            Self::OpenSignalAlreadyUsed => f.write_str("document open signal has already been used"),
            Self::Read { error, close } => {
                error.fmt(f)?;
                if let Some(close) = close {
                    write!(f, "; provider close also failed: {close}")?;
                }
                Ok(())
            }
        }
    }
}
impl std::error::Error for DocumentSliceError {}

/// One borrowed read-only provider window. Offsets are relative to the
/// selected subsection. No method exposes the enclosing file descriptor.
pub struct SelectedDocumentSlice<'fd> {
    fd: BorrowedFd<'fd>,
    start: u64,
    length: u64,
}
impl<'fd> SelectedDocumentSlice<'fd> {
    pub const fn len(&self) -> u64 { self.length }
    pub const fn is_empty(&self) -> bool { self.length == 0 }

    /// Borrow a narrower window over the same selected descriptor. The
    /// byte offset is relative to this view, never the backing file.
    /// This does not reopen or duplicate the descriptor, move its cursor,
    /// or extend the provider callback's borrow. Empty end views are valid.
    pub fn subslice(&self, offset: u64, length: u64) -> io::Result<SelectedDocumentSlice<'fd>> {
        if offset > self.length || length > self.length - offset {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "subslice outside selected document window"));
        }
        // The original start plus length fits in the signed native offset.
        Ok(SelectedDocumentSlice { fd: self.fd, start: self.start + offset, length })
    }

    /// Ask the kernel to read ahead inside this exact selected file window.
    /// No provider reopen, cursor move or permission change occurs. The
    /// operating system may align or ignore the hint; even success does not
    /// prove that data exists at the requested offsets or is resident.
    /// A zero-length range does not request the remainder of the file.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    pub fn hint_read_ahead(&self, position: u64, length: u64) -> io::Result<()> {
        if position > self.length || length > self.length - position {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "read-ahead outside selected document window"));
        }
        super::super::positioned_io::hint_read_ahead(self.fd, self.start + position, length)
    }

    /// Fill at most sixteen nonempty output slices with one positional
    /// scatter read. Nothing is read past the declared window or into
    /// unused output. The provider's shared descriptor cursor is unchanged.
    /// At the window end or with all empty slices, returns zero. If the
    /// provider reaches EOF before the window end on a nonempty read,
    /// reports UnexpectedEof.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    pub fn read_vectored_at(
        &self, position: u64, output: &mut [io::IoSliceMut<'_>],
    ) -> io::Result<usize> {
        let left = self.length.checked_sub(position)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "document offset past window"))?;
        let start = self.start + position;
        loop {
            match super::super::positioned_io::read_bounded_at(self.fd, start, left, output) {
                Ok(read) if read.bytes == 0 && read.requested != 0 => {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "provider shortened declared window"));
                }
                Ok(read) => return Ok(read.bytes),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }


    /// Read at most the remaining window bytes without moving the provider
    /// descriptor offset or touching unused destination bytes. A short
    /// positive read is possible; zero before the declared boundary is
    /// reported as UnexpectedEof rather than a completed document.
    pub fn read_at(&self, position: u64, destination: &mut [u8]) -> io::Result<usize> {
        let left = self.length.checked_sub(position)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "document offset past window"))?;
        let size = usize::try_from(left).unwrap_or(usize::MAX).min(destination.len());
        if size == 0 {
            return Ok(0);
        }
        let offset = self.start + position; // Checked on construction, then bounded above.
        // Restrict the native read to the selected range; the file
        // description remains owned by the live Android asset wrapper.
        loop {
            let result = unsafe {
                pread64(self.fd.as_raw_fd(), destination.as_mut_ptr().cast(), size, offset as i64)
            };
            if result > 0 && (result as usize) <= size {
                return Ok(result as usize);
            }
            if result == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "provider shortened declared window"));
            }
            if result > 0 {
                return Err(io::Error::other("provider read exceeded requested byte count"));
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

fn validate_window(start: i64, length: i64, max_bytes: u64) -> Result<(u64, u64), DocumentSliceError> {
    if start < 0 {
        return Err(DocumentSliceError::InvalidExtent);
    }
    if length == -1 {
        return Err(DocumentSliceError::UnknownLength);
    }
    if length < 0 || start.checked_add(length).is_none() {
        return Err(DocumentSliceError::InvalidExtent);
    }
    if length as u64 > max_bytes {
        return Err(DocumentSliceError::ByteLimit);
    }
    Ok((start as u64, length as u64))
}

fn whole_regular_window(
    descriptor: BorrowedFd<'_>,
    max_bytes: u64,
) -> Result<(u64, u64), DocumentSliceError> {
    let io_error = |error| DocumentSliceError::Read { error, close: None };
    // Read only fstat metadata on this exact provider descriptor. The
    // temporary duplicate owns no position changes and never escapes.
    let file = std::fs::File::from(descriptor.try_clone_to_owned().map_err(io_error)?);
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file() {
        return Err(DocumentSliceError::UnknownLength);
    }
    let size = i64::try_from(metadata.len()).map_err(|_| DocumentSliceError::InvalidExtent)?;
    validate_window(0, size, max_bytes)
}

impl Env<'_> {
    /// Stage an app-selected finite document subsection into one app-private
    /// destination without a Rust payload buffer. The provider must supply
    /// a regular file. The provider descriptor is closed before returning
    /// and nothing is published until the caller explicitly commits.
    ///
    /// # Safety
    /// The supplied context and selection must satisfy the same conditions
    /// as `read_selected_document_slice`. Use an app-owned destination.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use stage_selected_document with DocumentStage::Slice")]
    pub unsafe fn stage_selected_document_slice<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
    ) -> Result<Option<crate::native::AtomicFile<'directory>>, DocumentSliceError> {
        unsafe { self.stage_selected_slice(context, document, max_bytes, directory, target, None) }
    }

    /// Stage a finite subsection with cancellation of the provider open.
    /// This does not cancel the bounded copy once the descriptor is open.
    /// Nothing can be published until the caller commits the returned stage.
    ///
    /// # Safety
    /// Same app Context, explicit selection and private destination as
    /// stage_selected_document_slice. Run on an app worker.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use stage_selected_document with DocumentStage::Slice")]
    pub unsafe fn stage_selected_document_slice_with_open_cancel<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        cancellation: &DocumentOpenCancellation<'_, '_>,
    ) -> Result<Option<crate::native::AtomicFile<'directory>>, DocumentSliceError> {
        unsafe { self.stage_selected_slice(context, document, max_bytes, directory, target, Some(cancellation)) }
    }

    #[cfg(target_os = "android")]
    pub(super) unsafe fn stage_selected_slice<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        cancellation: Option<&DocumentOpenCancellation<'_, '_>>,
    ) -> Result<Option<crate::native::AtomicFile<'directory>>, DocumentSliceError> {
        // SAFETY: forwarded live Context and selection; only the bounded window is staged.
        unsafe {
            match cancellation {
                Some(signal) => self.read_selected_document_slice_with_open_cancel(
                    context, document, max_bytes, signal, |window| stage_window(directory, target, window),
                ),
                None => self.read_selected_document_slice(context, document, max_bytes,
                    |window| stage_window(directory, target, window)),
            }
        }
    }

    /// Read a provider-declared subsection for the app's explicitly selected
    /// document. Android still checks the current READ grant. This does not
    /// persist a permission or detach the backing file. For Android's
    /// whole-file descriptor form (start zero, UNKNOWN_LENGTH), only an
    /// actual regular file may supply its current bounded stat size.
    /// Unknown nonzero offsets and streams are not treated as finite.
    /// Call off the Android main thread.
    ///
    /// # Safety
    /// Context belongs to this app and JNI frame. The token is from the
    /// app's outstanding picker or its verified persisted READ grant.
    pub unsafe fn read_selected_document_slice<T>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        unsafe {
            self.read_selected_document_slice_impl(context, document, max_bytes, false,
                |open| Ok(open(ptr::null_mut())), read)
        }
    }

    /// Read a finite subsection with a fresh, single-use cancellation
    /// signal for the Android resolver open. Provider exceptions remain
    /// pending. Cancellation does not interrupt reads after open.
    ///
    /// # Safety
    /// Same app Context and explicit selection as read_selected_document_slice.
    #[cfg(target_os = "android")]
    pub unsafe fn read_selected_document_slice_with_open_cancel<T>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        cancellation: &DocumentOpenCancellation<'_, '_>,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        unsafe {
            self.read_selected_document_slice_impl(context, document, max_bytes, true, |open| {
                cancellation.with_open_signal(self, DocumentSliceError::OpenSignalAlreadyUsed,
                    |signal| Ok(open(signal.as_raw())))
            }, read)
        }
    }

    /// Read a bounded finite window of a file chosen from the original
    /// directory listing. No persistence, directory recursion, writes or
    /// path lookups occur. Android checks access at each resolver open.
    /// Must run on an attached worker, since provider I/O may block.
    ///
    /// # Safety
    /// Context is the app's live Context in this JNI frame. The app must
    /// choose the file from its own explicit tree-picker result.
    pub unsafe fn read_listed_document_tree_file_slice<T>(
        &self, context: NonNull<c_void>, file: &ListedDocumentTreeFile<'_>, max_bytes: u64,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        let resolver = unsafe { document_resolver(self, context)? };
        let uri = file.resolver_uri(self)?;
        self.read_document_uri_slice((resolver, uri), max_bytes, false,
            |open| Ok(open(ptr::null_mut())), read)
    }

    /// Use a fresh one-shot CancellationSignal for opening a listed file.
    /// Use a worker for the resolver call and a separate control thread to
    /// request cancellation. Provider exceptions, including cancellation,
    /// stay pending. The signal cannot interrupt reads after the open.
    ///
    /// # Safety
    /// Same live app Context and explicit picker provenance as the
    /// non-cancellable read of a listed file.
    #[cfg(target_os = "android")]
    pub unsafe fn read_listed_document_tree_file_slice_cancellable<T>(
        &self, context: NonNull<c_void>, file: &ListedDocumentTreeFile<'_>, max_bytes: u64,
        cancellation: &DocumentOpenCancellation<'_, '_>,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        let resolver = unsafe { document_resolver(self, context)? };
        let uri = file.resolver_uri(self)?;
        self.read_document_uri_slice((resolver, uri), max_bytes, true, |open| {
            cancellation.with_open_signal(self, DocumentSliceError::OpenSignalAlreadyUsed,
                |signal| Ok(open(signal.as_raw())))
        }, read)
    }

    /// Read a finite window for an emitted primary MediaStore row. Android
    /// runs a fresh read-only resolver open and may deny access if the
    /// catalogue or grant changed. A listing token never grants access.
    /// Provider transformations or redaction can affect returned bytes.
    /// The underlying descriptor stays private and closes after the callback.
    /// Non-seekable/unknown-length streams are not a fallback. Use a worker.
    ///
    /// # Safety
    /// Context must be the live Context of the same app and Android user
    /// that queried the row, valid on this attached JNI thread.
    pub unsafe fn read_listed_visual_media_slice<T>(
        &self,
        context: NonNull<c_void>,
        row: &ListedVisualMedia<'_>,
        max_bytes: u64,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        // SAFETY: caller supplies the original app context; only the fixed
        // primary collection and the positive ID carried by this row are used.
        let refs = unsafe { document_resolver_uri(self, context, &row.primary_item_uri())? };
        self.read_document_uri_slice(refs, max_bytes, false,
            |open| Ok(open(ptr::null_mut())), read)
    }

    /// As for read_listed_visual_media_slice, using a fresh one-shot Android
    /// CancellationSignal for the resolver open. The platform may finish
    /// before cancellation takes effect. Any Java exception stays pending;
    /// the signal does not interrupt positional reads after open.
    ///
    /// # Safety
    /// Same live app Context and row provenance as the ordinary read.
    #[cfg(target_os = "android")]
    pub unsafe fn read_listed_visual_media_slice_cancellable<T>(
        &self,
        context: NonNull<c_void>,
        row: &ListedVisualMedia<'_>,
        max_bytes: u64,
        cancellation: &DocumentOpenCancellation<'_, '_>,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        // SAFETY: caller supplies the app context and a row from its own listing.
        let refs = unsafe { document_resolver_uri(self, context, &row.primary_item_uri())? };
        self.read_document_uri_slice(refs, max_bytes, true, |open| {
            cancellation.with_open_signal(self, DocumentSliceError::OpenSignalAlreadyUsed,
                |signal| Ok(open(signal.as_raw())))
        }, read)
    }

    unsafe fn read_selected_document_slice_impl<T>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        cancellable: bool,
        launch: impl FnOnce(&mut dyn FnMut(*mut c_void) -> *mut c_void) -> Result<*mut c_void, DocumentSliceError>,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        let refs = unsafe { document_resolver_uri(self, context, document.as_uri())? };
        self.read_document_uri_slice(refs, max_bytes, cancellable, launch, read)
    }

    fn read_document_uri_slice<T>(
        &self, (resolver, uri): (OwnedRef<'_, '_>, OwnedRef<'_, '_>), max_bytes: u64,
        cancellable: bool,
        launch: impl FnOnce(&mut dyn FnMut(*mut c_void) -> *mut c_void) -> Result<*mut c_void, DocumentSliceError>,
        read: impl for<'fd> FnOnce(SelectedDocumentSlice<'fd>) -> io::Result<T>,
    ) -> Result<Option<T>, DocumentSliceError> {
        let class = self.find_class(c"android/content/ContentResolver")?;
        let signature = if cancellable {
            c"(Landroid/net/Uri;Ljava/lang/String;Landroid/os/CancellationSignal;)Landroid/content/res/AssetFileDescriptor;"
        } else {
            c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;"
        };
        let open = method_id(self, &class, c"openAssetFileDescriptor", signature,
            "ContentResolver.openAssetFileDescriptor read")?;
        let asset = self.find_class(c"android/content/res/AssetFileDescriptor")?;
        let close = method_id(self, &asset, c"close", c"()V", "AssetFileDescriptor.close")?;
        let start = method_id(self, &asset, c"getStartOffset", c"()J", "AssetFileDescriptor start")?;
        let length = method_id(self, &asset, c"getDeclaredLength", c"()J", "AssetFileDescriptor length")?;
        let fd_ref = method_id(self, &asset, c"getParcelFileDescriptor",
            c"()Landroid/os/ParcelFileDescriptor;", "AssetFileDescriptor.getParcelFileDescriptor")?;
        let parcel = self.find_class(c"android/os/ParcelFileDescriptor")?;
        let fd_int = method_id(self, &parcel, c"getFd", c"()I", "ParcelFileDescriptor.getFd")?;
        let read_mode = new_key(self, "r")?;
        let table = self.ready_table()?;
        let (object, wide, int, delete) = unsafe {
            (
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_long_method_a).read(),
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let object = object.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let wide = wide.ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let jni = self.ptr.as_ptr();
        let raw_afd = launch(&mut |signal| {
            let args = [JValue { object: uri.ptr.as_ptr() }, JValue { object: read_mode.ptr.as_ptr() },
                JValue { object: signal }];
            // SAFETY: valid app Context/selection, constant read mode and
            // correct overload; cancellable caller keeps the signal alive.
            unsafe { object(jni, resolver.ptr.as_ptr(), open.as_ptr(), args.as_ptr()) }
        })?;
        let afd = match self.owned_ref(raw_afd, delete, "selected document window") {
            Ok(afd) => afd,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };

        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<io::Result<T>, DocumentSliceError> {
            let read_wide = |getter: NonNull<c_void>| {
                let value = unsafe { wide(jni, afd.ptr.as_ptr(), getter.as_ptr(), ptr::null()) };
                if self.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
            };
            let start = read_wide(start)?;
            let declared = read_wide(length)?;
            let explicit = match validate_window(start, declared, max_bytes) {
                Ok(bounds) => Some(bounds),
                Err(DocumentSliceError::UnknownLength) if start == 0 => None,
                Err(error) => return Err(error),
            };
            let wrapper = self.owned_ref(
                unsafe { object(jni, afd.ptr.as_ptr(), fd_ref.as_ptr(), ptr::null()) },
                delete, "document window descriptor",
            )?;
            let raw = unsafe { int(jni, wrapper.ptr.as_ptr(), fd_int.as_ptr(), ptr::null()) };
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            if raw < 0 {
                return Err(DocumentSliceError::InvalidExtent);
            }
            // The HRTB bounds the borrow to this call; close occurs only
            // after it returns, and the callback cannot access the raw fd.
            let fd = unsafe { BorrowedFd::borrow_raw(raw) };
            let bounds = match explicit {
                Some(bounds) => bounds,
                None => match whole_regular_window(fd, max_bytes) {
                    Ok(bounds) => bounds,
                    Err(DocumentSliceError::Read { error, .. }) => return Ok(Err(error)),
                    Err(error) => return Err(error),
                },
            };
            let window = SelectedDocumentSlice { fd, start: bounds.0, length: bounds.1 };
            Ok(read(window))
        }));
        // Close the AssetFileDescriptor, not its borrowed subobject. If
        // JNI already raised, restore the primary throwable after close.
        let cleanup = unsafe { self.finish_void_preserving_exception(afd.ptr, close) };
        match outcome {
            Err(payload) => resume_unwind(payload),
            Ok(Err(error)) => {
                if !matches!(&error, DocumentSliceError::Bridge(Error::PendingException)) {
                    cleanup.map_err(DocumentSliceError::Close)?;
                }
                Err(error)
            }
            Ok(Ok(Err(error))) => Err(DocumentSliceError::Read { error, close: cleanup.err() }),
            Ok(Ok(Ok(value))) => {
                cleanup.map_err(DocumentSliceError::Close)?;
                Ok(Some(value))
            }
        }
    }
}

#[cfg(target_os = "android")]
fn stage_window<'directory>(
    directory: &'directory std::fs::File,
    target: &std::ffi::OsStr,
    window: SelectedDocumentSlice<'_>,
) -> io::Result<crate::native::AtomicFile<'directory>> {
    // Duplicate only for the bounded transfer; the provider fd never escapes.
    let source = std::fs::File::from(window.fd.try_clone_to_owned()?);
    crate::native::AtomicFile::stage_range(directory, target, &source, window.start, window.length)
}

#[cfg(test)]
#[test]
fn declared_extent_budget_keeps_unknown_zero_and_overflow_distinct() {
    assert!(matches!(validate_window(10, -1, 100), Err(DocumentSliceError::UnknownLength)));
    assert!(matches!(validate_window(-1, 0, 100), Err(DocumentSliceError::InvalidExtent)));
    assert!(matches!(validate_window(i64::MAX, 1, 100), Err(DocumentSliceError::InvalidExtent)));
    assert!(matches!(validate_window(10, 9, 8), Err(DocumentSliceError::ByteLimit)));
    assert!(matches!(validate_window(10, 0, 0), Ok((10, 0))));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn unknown_whole_extent_uses_only_regular_file_metadata_and_retains_budget() {
    use std::{fs, io::{Seek, SeekFrom}, os::{fd::AsFd, unix::net::UnixStream}};
    let path = std::env::temp_dir().join(format!("lutinrs-whole-window-{}", std::process::id()));
    fs::write(&path, b"eight123").unwrap();
    let mut file = fs::File::open(&path).unwrap();
    fs::remove_file(path).unwrap();
    file.seek(SeekFrom::Start(3)).unwrap();
    assert!(matches!(whole_regular_window(file.as_fd(), 8), Ok((0, 8))));
    assert!(matches!(whole_regular_window(file.as_fd(), 7), Err(DocumentSliceError::ByteLimit)));
    assert_eq!(file.stream_position().unwrap(), 3);
    let (socket, _peer) = UnixStream::pair().unwrap();
    assert!(matches!(whole_regular_window(socket.as_fd(), 8), Err(DocumentSliceError::UnknownLength)));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn selected_document_subslice_keeps_64_bit_offset_and_cursor() {
    use std::{fs, io::{Seek, SeekFrom, Write}, os::fd::AsFd};
    let path = std::env::temp_dir().join(format!("lutinrs-document-subslice-{}", std::process::id()));
    let mut backing = fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
    fs::remove_file(&path).unwrap();
    let base = (1_u64 << 32) + 11;
    backing.seek(SeekFrom::Start(base)).unwrap();
    backing.write_all(b"#abcdef!").unwrap();
    backing.seek(SeekFrom::Start(1)).unwrap();
    let window = SelectedDocumentSlice { fd: backing.as_fd(), start: base + 1, length: 6 };
    let sub = window.subslice(1, 4).unwrap().subslice(1, 2).unwrap();
    let mut bytes = [0x71_u8; 4];
    assert_eq!(sub.read_at(0, &mut bytes).unwrap(), 2);
    assert_eq!(&bytes, b"cdqq");
    assert!(window.subslice(6, 0).unwrap().is_empty());
    assert!(matches!(window.subslice(7, 0), Err(error) if error.kind() == io::ErrorKind::InvalidInput));
    assert!(matches!(window.subslice(1, u64::MAX), Err(error) if error.kind() == io::ErrorKind::InvalidInput));
    assert!(matches!(sub.subslice(1, 2), Err(error) if error.kind() == io::ErrorKind::InvalidInput));
    assert_eq!(backing.stream_position().unwrap(), 1);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn pread_keeps_both_backing_boundaries_and_the_shared_cursor() {
    use std::{fs, io::{Seek, SeekFrom}, os::fd::AsFd};
    let path = std::env::temp_dir().join(format!("lutinrs-document-slice-{}", std::process::id()));
    fs::write(&path, b"leftPAYLOADright").unwrap();
    let mut backing = fs::File::open(&path).unwrap();
    fs::remove_file(path).unwrap();
    backing.seek(SeekFrom::Start(2)).unwrap();
    {
        let window = SelectedDocumentSlice { fd: backing.as_fd(), start: 4, length: 7 };
        let mut output = [0x6d; 12];
        assert_eq!(window.read_at(0, &mut output).unwrap(), 7);
        assert_eq!(&output[..7], b"PAYLOAD");
        assert_eq!(&output[7..], &[0x6d; 5]);
        assert_eq!(window.read_at(7, &mut output).unwrap(), 0);
        assert_eq!(window.read_at(8, &mut output).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let short = SelectedDocumentSlice { fd: backing.as_fd(), start: 20, length: 4 };
        assert_eq!(short.read_at(0, &mut output).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        #[cfg(target_env = "gnu")]
        {
            window.hint_read_ahead(1, 6).unwrap();
            window.hint_read_ahead(7, 0).unwrap();
            assert_eq!(window.hint_read_ahead(6, 2).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert_eq!(window.hint_read_ahead(1, u64::MAX).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            use std::io::IoSliceMut;
            let mut lead = [0xa5_u8; 3];
            let mut tail = [0x5a_u8; 7];
            let mut slots = [IoSliceMut::new(&mut lead), IoSliceMut::new(&mut []), IoSliceMut::new(&mut tail)];
            assert_eq!(window.read_vectored_at(1, &mut slots).unwrap(), 6);
            assert_eq!(&slots[0][..], b"AYL");
            assert_eq!(&slots[2][..3], b"OAD");
            assert_eq!(&slots[2][3..], &[0x5a; 4]);
            assert_eq!(window.read_vectored_at(7, &mut slots).unwrap(), 0);
            assert_eq!(window.read_vectored_at(8, &mut slots).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert_eq!(short.read_vectored_at(0, &mut slots).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
            assert_eq!(short.read_vectored_at(0, &mut []).unwrap(), 0);
        }
    }
    assert_eq!(backing.stream_position().unwrap(), 2);
}
