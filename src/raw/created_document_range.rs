//! Stream an app-owned regular file range to the user's one-shot save result.
use super::{CreatedDocument, CreatedDocumentWriteError};
use super::super::file_range_export::{check_regular_file_range, copy_regular_file_range,
    FileRangeCopyError, FileRangePreflight};
use super::super::super::Env;
use core::{ffi::c_void, ptr::NonNull};
use std::{fs::File, io};

#[derive(Clone, Copy, Debug)]
pub struct DocumentFileExportRange<'file> {
    pub file: &'file File,
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum CreatedDocumentRangeError {
    InvalidSourceRange,
    ByteLimitExceeded,
    EmptyScratch,
    SourceMetadata(io::Error),
    Provider(CreatedDocumentWriteError),
}

impl core::fmt::Display for CreatedDocumentRangeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidSourceRange => f.write_str("the whole range must be inside an app-owned regular file"),
            Self::ByteLimitExceeded => f.write_str("document export exceeds the caller's byte limit"),
            Self::EmptyScratch => f.write_str("nonempty document export needs caller scratch"),
            Self::SourceMetadata(error) => write!(f, "reading document source metadata: {error}"),
            Self::Provider(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for CreatedDocumentRangeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SourceMetadata(error) => Some(error),
            Self::Provider(error) => Some(error),
            _ => None,
        }
    }
}

impl Env<'_> {
    /// Stream this app's exact file range to a newly chosen CreatedDocument.
    /// Use an attached worker: both descriptor open and writing may block.
    /// The source cursor is unchanged; scratch is reused and no whole-file
    /// buffer is allocated. An empty range is a valid empty save. Invalid
    /// source or budget is refused before opening the provider.
    ///
    /// This still consumes the picker token. If a later source read or
    /// provider write fails, the writer uses the same reliable error-close
    /// path as write_created_document. A provider may retain a partial file;
    /// no rollback, durable write or atomic destination is promised.
    ///
    /// # Safety
    /// Context is live and app-owned on this JNI frame, the token is the
    /// unmodified user-approved Create Document result, and source is this
    /// app's regular file containing content the user chose to export.
    pub unsafe fn write_created_document_file_range(
        &self, context: NonNull<c_void>, document: CreatedDocument,
        source: DocumentFileExportRange<'_>, byte_limit: u64, scratch: &mut [u8],
    ) -> Result<Option<u64>, CreatedDocumentRangeError> {
        if source.length > byte_limit { return Err(CreatedDocumentRangeError::ByteLimitExceeded); }
        if source.length != 0 && scratch.is_empty() { return Err(CreatedDocumentRangeError::EmptyScratch); }
        check_regular_file_range(source.file, source.offset, source.length).map_err(|error| match error {
            FileRangePreflight::InvalidRange => CreatedDocumentRangeError::InvalidSourceRange,
            FileRangePreflight::Source(error) => CreatedDocumentRangeError::SourceMetadata(error),
        })?;
        // SAFETY: same live own Context and exact consumed picker token.
        unsafe { self.write_created_document(context, document, |fd| {
            if source.length == 0 { return Ok(0); }
            let mut destination = File::from(fd.try_clone_to_owned()?);
            copy_regular_file_range(source.file, source.offset, source.length, scratch, &mut destination)
                .map_err(FileRangeCopyError::into_io)?;
            Ok(source.length)
        }) }.map_err(CreatedDocumentRangeError::Provider)
    }
}
