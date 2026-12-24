//! Read only the explicit byte window returned for one selected document.
use super::{document_grants::document_resolver_uri, SelectedDocument};
use super::super::{calls::method_id, intent::new_key};
use super::super::super::{Env, Error, JValue};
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
pub enum DocumentSliceError {
    Bridge(Error),
    UnknownLength,
    InvalidExtent,
    ByteLimit,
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
            Self::UnknownLength => f.write_str("selected provider did not declare a finite byte window"),
            Self::InvalidExtent => f.write_str("selected provider returned an invalid byte window"),
            Self::ByteLimit => f.write_str("selected document window exceeds caller byte budget"),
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
impl SelectedDocumentSlice<'_> {
    pub const fn len(&self) -> u64 { self.length }
    pub const fn is_empty(&self) -> bool { self.length == 0 }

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
    pub unsafe fn stage_selected_document_slice<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        max_bytes: u64,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
    ) -> Result<Option<crate::native::AtomicAppFile<'directory>>, DocumentSliceError> {
        unsafe {
            self.read_selected_document_slice(context, document, max_bytes, |window| {
                // Duplicate the borrowed provider fd only for bounded
                // transfer; no owned fd escapes this closure.
                let source = std::fs::File::from(window.fd.try_clone_to_owned()?);
                crate::native::AtomicAppFile::begin_from_range(
                    directory, target, &source, window.start, window.length,
                )
            })
        }
    }

    /// Read a provider-declared subsection for the app's explicitly selected
    /// document. Android still checks the current READ grant. This does not
    /// persist a permission, detach the backing file or treat unknown length
    /// as the rest of that file. Call off the Android main thread.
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
        let (resolver, uri) = unsafe { document_resolver_uri(self, context, document.as_uri())? };
        let class = self.find_class(c"android/content/ContentResolver")?;
        let open = method_id(self, &class, c"openAssetFileDescriptor",
            c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;",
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
        let args = [JValue { object: uri.ptr.as_ptr() }, JValue { object: read_mode.ptr.as_ptr() }];
        // SAFETY: the app selection and Context are valid, read mode is
        // constant, and this exact SDK method returns AssetFileDescriptor.
        let afd = match self.owned_ref(
            unsafe { object(jni, resolver.ptr.as_ptr(), open.as_ptr(), args.as_ptr()) },
            delete, "selected document window",
        ) {
            Ok(afd) => afd,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };

        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<io::Result<T>, DocumentSliceError> {
            let read_wide = |getter: NonNull<c_void>| {
                let value = unsafe { wide(jni, afd.ptr.as_ptr(), getter.as_ptr(), ptr::null()) };
                if self.exception_pending()? { Err(Error::PendingException) } else { Ok(value) }
            };
            let (start, length) = validate_window(read_wide(start)?, read_wide(length)?, max_bytes)?;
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
            let window = SelectedDocumentSlice { fd: unsafe { BorrowedFd::borrow_raw(raw) }, start, length };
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
    }
    assert_eq!(backing.stream_position().unwrap(), 2);
}
