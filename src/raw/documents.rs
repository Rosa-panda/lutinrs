//! Explicit, user-visible Android Storage Access Framework and Photo Picker requests.
//! Descriptors are opened only after a matching picker result is accepted.
#[path = "document_grants.rs"]
mod document_grants;
#[cfg(unix)]
#[path = "created_document_range.rs"]
mod created_document_range;
#[cfg(unix)]
pub use created_document_range::{CreatedDocumentRangeError, DocumentFileExportRange};
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
#[path = "document_slice.rs"]
mod document_slice;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub use document_slice::{DocumentSliceError, SelectedDocumentSlice};

#[path = "document_metadata.rs"]
mod document_metadata;
pub use document_metadata::{
    SelectedDocumentMetadata, SelectedDocumentMetadataFields, SelectedDocumentName, SelectedDocumentSize,
};
pub use document_grants::{
    PersistableDocumentRead, PersistableDocumentSelection, PersistedDocumentRead,
};

use super::super::{Error, JValue};
use super::{calls::method_id, intent::new_key, MainThread, ReceivedActivityResult};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

/// Media shown in the Android Photo Picker (API 33+ single, API 35+ ordered multiple).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisualMediaType {
    ImageOnly,
    VideoOnly,
    ImageAndVideo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentSelection {
    /// Not the outstanding request code supplied by the app.
    Unrelated,
    /// The Activity did not return RESULT_OK.
    Canceled,
    /// Android returned a content URI. Treat it as untrusted metadata;
    /// this is not proof of ongoing access or authorization to persist it.
    SelectedContentUri(SelectedDocument),
    /// RESULT_OK without a usable content URI.
    MissingOrUnsupportedUri,
}
/// A content URI obtained from a matching app-owned user picker result.
/// No constructor from arbitrary strings is provided. Android still checks
/// the actual current URI grant on every open; this does not persist one.
#[derive(Clone, PartialEq, Eq)]
pub struct SelectedDocument {
    uri: String,
}
impl core::fmt::Debug for SelectedDocument {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SelectedDocument").finish_non_exhaustive()
    }
}
impl SelectedDocument {
    pub fn as_uri(&self) -> &str {
        &self.uri
    }
}

fn picked_documents(
    data: Option<String>,
    clip: Vec<String>,
    max_items: usize,
) -> Result<Vec<SelectedDocument>, Error> {
    let mut selected = Vec::new();
    for uri in data.into_iter().chain(clip) {
        if !super::clipboard::content_uri_shape(&uri) {
            return Err(Error::InvalidDocumentRequest);
        }
        let document = SelectedDocument { uri };
        if !selected.contains(&document) {
            if selected.len() == max_items {
                return Err(Error::InvalidDocumentRequest);
            }
            selected.push(document);
        }
    }
    if selected.is_empty() {
        return Err(Error::InvalidDocumentRequest);
    }
    Ok(selected)
}

#[test]
fn picked_media_keeps_data_then_first_occurrences_in_clip_order() {
    let a = "content://media/a";
    let b = "content://media/b";
    let c = "content://media/c";
    let clip = vec![c.into(), a.into(), b.into(), c.into()];
    let picked = picked_documents(Some(a.into()), clip, 4).unwrap();
    let uris: Vec<_> = picked.iter().map(SelectedDocument::as_uri).collect();
    assert_eq!(uris, [a, c, b]);
    for (data, clip) in [
        (Some(a.into()), vec![]),
        (None, vec![a.into()]),
        (Some(a.into()), vec![a.into()]),
    ] {
        let single = picked_documents(data, clip, 1).unwrap();
        assert_eq!(single, [SelectedDocument { uri: a.into() }]);
    }
}

#[test]
fn picked_media_rejects_invalid_results_without_returning_partial_selections() {
    let mut result = ReceivedActivityResult { request_code: 7, result_code: 0, data: None };
    assert_eq!(result.picked_media(7, 2), Ok(None));
    result.result_code = -1;
    assert_eq!(result.picked_media(8, 2), Ok(None));
    let invalid = Err(Error::InvalidDocumentRequest);
    assert_eq!(result.picked_media(7, 2), Err(Error::InvalidDocumentRequest));
    assert_eq!(picked_documents(None, vec![], 2), invalid);
    let a = "content://media/a";
    assert_eq!(picked_documents(Some(a.into()), vec!["content://media/b".into()], 1), invalid);
    assert_eq!(picked_documents(Some(a.into()), vec!["file:///bad".into()], 2), invalid);
    assert_eq!(picked_documents(Some("content:///bad".into()), vec![a.into()], 2), invalid);
}

/// Result of the app's outstanding explicit Create Document request.
#[derive(Debug, PartialEq, Eq)]
pub enum DocumentCreation {
    Unrelated,
    Canceled,
    Created(CreatedDocument),
    MissingOrUnsupportedUri,
}

/// A one-shot save selection; an Open Document token cannot substitute for it.
#[derive(PartialEq, Eq)]
pub struct CreatedDocument(SelectedDocument);

impl core::fmt::Debug for CreatedDocument {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CreatedDocument").finish_non_exhaustive()
    }
}

#[cfg(unix)]
#[derive(Debug)]
#[non_exhaustive]
pub enum CreatedDocumentWriteError {
    Bridge(Error),
    /// The provider returned a descriptor wrapper, but getFd did not provide
    /// a usable fd. Any Java exception from getFd is consumed for cleanup.
    DescriptorUnavailable { close: Option<Error> },
    /// A caller's write closure left a pending Java exception. It was consumed
    /// so the provider can be notified that the write had not finished.
    CallbackJavaException { close: Option<Error> },
    Write(std::io::Error),
    WriteAndClose { write: std::io::Error, close: Error },
}

#[cfg(unix)]
impl From<Error> for CreatedDocumentWriteError {
    fn from(value: Error) -> Self {
        Self::Bridge(value)
    }
}

#[cfg(unix)]
impl core::fmt::Display for CreatedDocumentWriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => write!(f, "check the JNI exception and write grant before choosing a new destination: {error}"),
            Self::DescriptorUnavailable { .. } => f.write_str("choose a provider that supplies a writable document descriptor"),
            Self::CallbackJavaException { .. } => f.write_str("handle Java exceptions inside the writer and return an I/O error on failure"),
            Self::Write(error) => write!(f, "check the writer and available space before saving again: {error}"),
            Self::WriteAndClose { write, close } => write!(f, "check the partial document before retrying; write failed: {write}; provider close failed: {close}"),
        }
    }
}

#[cfg(unix)]
impl std::error::Error for CreatedDocumentWriteError {}

impl ReceivedActivityResult<'_, '_> {
    /// Read the content URIs returned by the Android Photo Picker (API 33+).
    /// Pass the limit from the original request. An unrelated request code or
    /// non-OK result returns `None`. The Intent data URI comes first, then
    /// ClipData in returned order, keeping the first occurrence of each URI.
    ///
    /// An empty or malformed selection, a URI over 4096 UTF-16 units, or more
    /// than `max_items` clip entries or distinct URIs rejects the whole result
    /// with [`Error::InvalidDocumentRequest`]. No provider is opened or grant
    /// persisted. The owned tokens can be moved to a worker.
    #[doc(alias = "ClipData")]
    pub fn picked_media(
        &self,
        expected_request_code: u16,
        max_items: u32,
    ) -> Result<Option<Vec<SelectedDocument>>, Error> {
        use super::{calls::BoundedJavaString, incoming_share::MAX_URI_UNITS};

        if self.request_code != expected_request_code || !self.is_ok() {
            return Ok(None);
        }
        let intent = self.data.as_ref().ok_or(Error::InvalidDocumentRequest)?;
        let limit = i32::try_from(max_items).map_err(|_| Error::InvalidDocumentRequest)?;
        if limit == 0 {
            return Err(Error::InvalidDocumentRequest);
        }
        let data = match intent.data_string_under_budget(MAX_URI_UNITS) {
            Ok(None) => None,
            Ok(Some(BoundedJavaString::Copied(uri, _))) => Some(uri),
            Ok(Some(BoundedJavaString::OverBudget(_))) | Err(Error::InvalidUtf16 | Error::StringTooLong) => {
                return Err(Error::InvalidDocumentRequest);
            }
            Err(error) => return Err(error),
        };
        let clip = intent.picker_clip_uris(limit)?;
        picked_documents(data, clip, max_items as usize).map(Some)
    }

    /// Extract a one-shot token for a matching explicit Create Document result.
    /// # Safety
    /// This must be the result of the app's own outstanding user-initiated
    /// Create Document picker, not an OPEN_DOCUMENT/unsolicited result.
    pub unsafe fn document_creation(
        &self,
        expected_request_code: u16,
    ) -> Result<DocumentCreation, Error> {
        Ok(match self.document_selection(expected_request_code)? {
            DocumentSelection::Unrelated => DocumentCreation::Unrelated,
            DocumentSelection::Canceled => DocumentCreation::Canceled,
            DocumentSelection::SelectedContentUri(selected) => {
                DocumentCreation::Created(CreatedDocument(selected))
            }
            DocumentSelection::MissingOrUnsupportedUri => DocumentCreation::MissingOrUnsupportedUri,
        })
    }

    /// Extract only the URI string for a matching user picker request.
    /// Does not resolve, open, grant, persist or transfer data.
    pub fn document_selection(
        &self,
        expected_request_code: u16,
    ) -> Result<DocumentSelection, Error> {
        if self.request_code != expected_request_code {
            return Ok(DocumentSelection::Unrelated);
        }
        if !self.is_ok() {
            return Ok(DocumentSelection::Canceled);
        }
        let uri = self
            .data
            .as_ref()
            .map(|intent| intent.data_string())
            .transpose()?
            .flatten();
        Ok(match uri {
            Some(uri)
                if uri.strip_prefix("content://").is_some_and(|rest| {
                    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
                    !authority.is_empty() && !authority.chars().any(char::is_whitespace)
                }) =>
            {
                DocumentSelection::SelectedContentUri(SelectedDocument { uri })
            }
            _ => DocumentSelection::MissingOrUnsupportedUri,
        })
    }
}
fn mime_filter(mime: &str) -> bool {
    let Some((ty, sub)) = mime.split_once('/') else {
        return false;
    };
    fn token(value: &str) -> bool {
        !value.is_empty()
            && value.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b'!' | b'#' | b'$' | b'&' | b'^' | b'_' | b'.' | b'+' | b'-'
                    )
            })
    }
    (ty == "*" && sub == "*") || (token(ty) && (sub == "*" || token(sub)))
}

pub(crate) fn valid_create_document_mime(mime: &str) -> bool {
    !mime.contains('*') && mime_filter(mime)
}

pub(crate) fn valid_document_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

struct PickerIntent<'a> {
    action: &'static str,
    category: Option<&'static str>,
    mime: Option<&'a str>,
    title: Option<&'a str>,
    ordered_max: Option<i32>,
}

impl<'a> PickerIntent<'a> {
    fn document(mime: &'a str, title: Option<&'a str>) -> Result<Self, Error> {
        let valid = match title {
            Some(name) => valid_create_document_mime(mime) && valid_document_name(name),
            None => mime_filter(mime),
        };
        if !valid {
            return Err(Error::InvalidDocumentRequest);
        }
        Ok(Self {
            action: if title.is_some() {
                "android.intent.action.CREATE_DOCUMENT"
            } else {
                "android.intent.action.OPEN_DOCUMENT"
            },
            category: Some("android.intent.category.OPENABLE"),
            mime: Some(mime),
            title,
            ordered_max: None,
        })
    }

    fn pick_images(media: VisualMediaType) -> Self {
        Self {
            action: "android.provider.action.PICK_IMAGES",
            category: None,
            mime: match media {
                VisualMediaType::ImageOnly => Some("image/*"),
                VisualMediaType::VideoOnly => Some("video/*"),
                VisualMediaType::ImageAndVideo => None,
            },
            title: None,
            ordered_max: None,
        }
    }

    fn pick_multiple_images(
        media: VisualMediaType,
        max_items: u32,
        device_limit: impl FnOnce() -> Result<u32, Error>,
    ) -> Result<Self, Error> {
        let max = i32::try_from(max_items).map_err(|_| Error::InvalidDocumentRequest)?;
        if max_items < 2 || max_items > device_limit()? {
            return Err(Error::InvalidDocumentRequest);
        }
        Ok(Self {
            ordered_max: Some(max),
            ..Self::pick_images(media)
        })
    }
}

impl MainThread<'_, '_> {
    /// Launch the Android Photo Picker for one image or video (API 33+).
    /// No storage permission is required. The caller checks the API level;
    /// this sends `MediaStore.ACTION_PICK_IMAGES` without a fallback.
    /// Pass `request_code` to [`ReceivedActivityResult::document_selection`]
    /// in the Activity result callback to get the read-only URI or cancellation.
    ///
    /// # Safety
    /// Call on Android's main thread after an explicit user action. `activity`
    /// must be a live app-owned foreground Activity in this JNI frame.
    #[doc(alias = "ACTION_PICK_IMAGES")]
    pub unsafe fn request_pick_images(
        &self,
        activity: NonNull<c_void>,
        media: VisualMediaType,
        request_code: u16,
    ) -> Result<(), Error> {
        // SAFETY: caller supplies the live foreground Activity for a fixed picker action.
        unsafe { self.request_picker(activity, PickerIntent::pick_images(media), request_code) }
    }

    /// Query `MediaStore.getPickImagesMaxLimit()` (API 33+). Ordered selection
    /// itself requires API 35+. No storage permission is required. The caller
    /// checks the API level before querying.
    #[doc(alias = "getPickImagesMaxLimit")]
    pub fn pick_images_max_limit(&self) -> Result<u32, Error> {
        let env = self.env();
        let class = env.find_class(c"android/provider/MediaStore")?;
        let table = env.ready_table()?;
        // SAFETY: exact JNI slots for static method lookup and int calls.
        let (get, call) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_int_method_a).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticIntMethodA"))?;
        let jni = env.ptr.as_ptr();
        let store = class.0.ptr.as_ptr();
        // SAFETY: MediaStore.getPickImagesMaxLimit() is a public static int getter.
        let limit = unsafe {
            let id = env.checked_pointer(
                get(jni, store, c"getPickImagesMaxLimit".as_ptr(), c"()I".as_ptr()),
                "MediaStore.getPickImagesMaxLimit",
            )?;
            call(jni, store, id.as_ptr(), core::ptr::null())
        };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        u32::try_from(limit).map_err(|_| Error::InvalidDocumentRequest)
    }

    /// Launch the Android Photo Picker for multiple photos or videos in the
    /// user's selection order (API 35+). No storage permission is required.
    /// The caller checks the API level. There is no fallback to another picker.
    /// `max_items` must be at least 2 and at most [`Self::pick_images_max_limit`];
    /// otherwise this returns [`Error::InvalidDocumentRequest`] without launching.
    /// Match `request_code` using [`ReceivedActivityResult::picked_media`].
    ///
    /// # Safety
    /// Call on Android's main thread after an explicit user action. `activity`
    /// must be a live app-owned foreground Activity in this JNI frame.
    #[doc(alias = "EXTRA_PICK_IMAGES_IN_ORDER")]
    #[doc(alias = "EXTRA_PICK_IMAGES_MAX")]
    pub unsafe fn request_pick_multiple_images(
        &self,
        activity: NonNull<c_void>,
        media: VisualMediaType,
        max_items: u32,
        request_code: u16,
    ) -> Result<(), Error> {
        let picker =
            PickerIntent::pick_multiple_images(media, max_items, || self.pick_images_max_limit())?;
        // SAFETY: caller supplies the live foreground Activity for a fixed picker action.
        unsafe { self.request_picker(activity, picker, request_code) }
    }

    /// Open the ordinary system document picker following an explicit
    /// user action. The user chooses a single document or cancels. No broad
    /// storage permission, persisted grants or automatic reads are requested.
    /// App must forward the Activity result callback with the request code.
    /// # Safety
    /// activity is a live app-owned foreground Activity in this JNI frame.
    pub unsafe fn request_open_document(
        &self,
        activity: NonNull<c_void>,
        mime: &str,
        request_code: u16,
    ) -> Result<(), Error> {
        let picker = PickerIntent::document(mime, None)?;
        // SAFETY: caller owns foreground Activity; fixed OS picker action.
        unsafe { self.request_picker(activity, picker, request_code) }
    }

    /// Open the ordinary system Create Document UI; the proposed filename
    /// is only a suggestion and the user chooses destination. No file is
    /// created/written by the bridge. Result is delivered by Android.
    /// # Safety
    /// activity is a live app-owned foreground Activity in this JNI frame.
    pub unsafe fn request_create_document(
        &self,
        activity: NonNull<c_void>,
        mime: &str,
        suggested_name: &str,
        request_code: u16,
    ) -> Result<(), Error> {
        let picker = PickerIntent::document(mime, Some(suggested_name))?;
        // SAFETY: fixed user-visible picker, not automatic file creation.
        unsafe { self.request_picker(activity, picker, request_code) }
    }

    unsafe fn request_picker(
        &self,
        activity: NonNull<c_void>,
        picker: PickerIntent<'_>,
        request_code: u16,
    ) -> Result<(), Error> {
        let env = self.env();
        let class = env.find_class(c"android/content/Intent")?;
        let ctor = method_id(
            env,
            &class,
            c"<init>",
            c"(Ljava/lang/String;)V",
            "Intent action constructor",
        )?;
        let action = new_key(env, picker.action)?;
        let table = env.ready_table()?;
        // SAFETY: exact object construction, method and local deletion slots.
        let (new, call, void, delete) = unsafe {
            (
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_void_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue {
            object: action.ptr.as_ptr(),
        }];
        // SAFETY: fixed Android picker action passed to Intent(String).
        let mut intent = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "picker Intent",
        )?;
        for (method, label, value) in [
            (c"addCategory", "Intent.addCategory", picker.category),
            (c"setType", "Intent.setType", picker.mime),
        ] {
            let Some(value) = value else { continue };
            let id = method_id(
                env,
                &class,
                method,
                c"(Ljava/lang/String;)Landroid/content/Intent;",
                label,
            )?;
            let value = new_key(env, value)?;
            let args = [JValue {
                object: value.ptr.as_ptr(),
            }];
            // SAFETY: both Intent methods take one String and return the Intent.
            intent = env.owned_ref(
                unsafe {
                    call(
                        env.ptr.as_ptr(),
                        intent.ptr.as_ptr(),
                        id.as_ptr(),
                        args.as_ptr(),
                    )
                },
                delete,
                label,
            )?;
        }
        let mut put_extra = |key: &str, signature, value: JValue, label| -> Result<(), Error> {
            let id = method_id(env, &class, c"putExtra", signature, label)?;
            let key = new_key(env, key)?;
            let args = [
                JValue {
                    object: key.ptr.as_ptr(),
                },
                value,
            ];
            // SAFETY: each putExtra overload below pairs its descriptor with
            // the matching JNI value and keeps any String alive for the call.
            intent = env.owned_ref(
                unsafe {
                    call(
                        env.ptr.as_ptr(),
                        intent.ptr.as_ptr(),
                        id.as_ptr(),
                        args.as_ptr(),
                    )
                },
                delete,
                label,
            )?;
            Ok(())
        };
        if let Some(name) = picker.title {
            let value = new_key(env, name)?;
            put_extra(
                "android.intent.extra.TITLE",
                c"(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                JValue {
                    object: value.ptr.as_ptr(),
                },
                "Intent.putExtra title",
            )?;
        }
        if let Some(max) = picker.ordered_max {
            put_extra(
                "android.provider.extra.PICK_IMAGES_MAX",
                c"(Ljava/lang/String;I)Landroid/content/Intent;",
                JValue { int: max },
                "Intent.putExtra PICK_IMAGES_MAX",
            )?;
            put_extra(
                "android.provider.extra.PICK_IMAGES_IN_ORDER",
                c"(Ljava/lang/String;Z)Landroid/content/Intent;",
                JValue { boolean: 1 },
                "Intent.putExtra PICK_IMAGES_IN_ORDER",
            )?;
        }
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &class,
            c"startActivityForResult",
            c"(Landroid/content/Intent;I)V",
            "Activity.startActivityForResult",
        )?;
        let args = [
            JValue {
                object: intent.ptr.as_ptr(),
            },
            JValue {
                int: i32::from(request_code),
            },
        ];
        // SAFETY: caller supplied foreground Activity. Fixed user-visible
        // picker action, no target package, no silent access or persist flags.
        unsafe {
            void(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}
#[cfg(unix)]
impl<'thread> super::super::Env<'thread> {
    /// Open a user-selected document for read only, handing ownership of the
    /// descriptor to Rust. Only the opaque result of a matching user picker
    /// is accepted; Android enforces its current URI permission. No write,
    /// grant persistence, arbitrary URI input or path resolution. The
    /// descriptor may be a pipe, so callers must not assume seekability.
    /// # Safety
    /// Context must be a live app-owned Context in this frame; app must
    /// ensure selection came from its outstanding explicit user picker
    /// request, not an arbitrary or unsolicited Activity result.
    pub unsafe fn open_selected_document_read(
        &self,
        context: NonNull<c_void>,
        selection: &SelectedDocument,
    ) -> Result<Option<std::os::fd::OwnedFd>, Error> {
        use std::os::fd::{FromRawFd, OwnedFd};
        let fd_class = self.find_class(c"android/os/ParcelFileDescriptor")?;
        let detach = method_id(self, &fd_class, c"detachFd", c"()I", "ParcelFileDescriptor.detachFd")?;
        let table = self.ready_table()?;
        // SAFETY: exact CallIntMethodA slot, resolved before opening.
        let int = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: caller's live Context, explicit user selection and fixed read-only mode.
        let Some(fd) = (unsafe { self.open_picker_descriptor(context, selection.as_uri(), "r", None) })? else {
            return Ok(None);
        };
        // SAFETY: successful detachFd transfers sole Unix descriptor ownership.
        let value = unsafe { int(self.ptr.as_ptr(), fd.ptr.as_ptr(), detach.as_ptr(), core::ptr::null()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        if value < 0 {
            return Err(Error::InvalidDocumentDescriptor);
        }
        // SAFETY: detachFd returned a newly owned valid Unix fd.
        Ok(Some(unsafe { OwnedFd::from_raw_fd(value) }))
    }

    /// Write to a newly user-selected save target, requesting "wt" mode
    /// (write/truncate). Do blocking I/O off the Android main thread.
    /// Android checks the current URI grant. No grant is broadened or
    /// persisted. The provider may return a pipe or implement its own storage
    /// semantics; close success is not a durable or atomic commit promise.
    ///
    /// The fd is borrowed while Java retains its reliable close channel.
    /// The provider is notified using close/closeWithError, never detachFd.
    /// The closure cannot retain the borrowed fd after it returns. Don't
    /// duplicate or retain a file beyond the closure. A panic using unwinding
    /// attempts closeWithError before the unwind continues.
    /// # Safety
    /// Context is a live app-owned Context in this JNI frame. The token must
    /// still correspond to the user's explicit outstanding Create Document
    /// result and may not be synthesized from arbitrary Activity data.
    pub unsafe fn write_created_document<T>(
        &self,
        context: NonNull<c_void>,
        document: CreatedDocument,
        write: impl for<'fd> FnOnce(std::os::fd::BorrowedFd<'fd>) -> std::io::Result<T>,
    ) -> Result<Option<T>, CreatedDocumentWriteError> {
        use std::{os::fd::BorrowedFd, panic::{catch_unwind, resume_unwind, AssertUnwindSafe}};
        let fd_class = self.find_class(c"android/os/ParcelFileDescriptor")?;
        let get_fd = method_id(self, &fd_class, c"getFd", c"()I", "ParcelFileDescriptor.getFd")?;
        let close = method_id(self, &fd_class, c"close", c"()V", "ParcelFileDescriptor.close")?;
        let close_error = method_id(
            self, &fd_class, c"closeWithError", c"(Ljava/lang/String;)V", "ParcelFileDescriptor.closeWithError",
        )?;
        let reason = new_key(self, "Rust document write did not complete")?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI call slots, all methods/arguments prepared before opening.
        let (int, void) = unsafe { (
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).call_void_method_a).read(),
        ) };
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: caller supplies its live Context; fixed write mode, only the
        // consumed Create Document token, and Android still checks the grant.
        let Some(fd) = (unsafe { self.open_picker_descriptor(context, document.0.as_uri(), "wt", None) })? else {
            return Ok(None);
        };
        let finish = |failed| -> Result<(), Error> {
            // Cleanup intentionally consumes a prior exception from the
            // scoped getFd/writer operation before calling into Java again.
            self.discard_pending_exception()?;
            let error_args = [JValue { object: reason.ptr.as_ptr() }];
            let (method, args) = if failed { (close_error, error_args.as_ptr()) } else { (close, core::ptr::null()) };
            // SAFETY: live provider-owned wrapper and exact close signature.
            unsafe { void(self.ptr.as_ptr(), fd.ptr.as_ptr(), method.as_ptr(), args) };
            if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) }
        };
        // SAFETY: Java has not closed/detached this live descriptor wrapper.
        let raw = unsafe { int(self.ptr.as_ptr(), fd.ptr.as_ptr(), get_fd.as_ptr(), core::ptr::null()) };
        if self.exception_pending()? || raw < 0 {
            return Err(CreatedDocumentWriteError::DescriptorUnavailable { close: finish(true).err() });
        }
        let written = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: Java owns an open descriptor through this call; finish
            // below runs only after the HRTB-scoped borrow is gone.
            write(unsafe { BorrowedFd::borrow_raw(raw) })
        }));
        match written {
            Err(panic) => {
                let _ = finish(true);
                let _ = self.discard_pending_exception();
                resume_unwind(panic)
            }
            Ok(result) => {
                if self.exception_pending()? {
                    return Err(CreatedDocumentWriteError::CallbackJavaException { close: finish(true).err() });
                }
                match result {
                    Ok(value) => {
                        finish(false)?;
                        Ok(Some(value))
                    }
                    Err(write) => match finish(true) {
                        Ok(()) => Err(CreatedDocumentWriteError::Write(write)),
                        Err(close) => Err(CreatedDocumentWriteError::WriteAndClose { write, close }),
                    },
                }
            }
        }
    }

    // SAFETY: caller supplies a live Context and a verified picker result.
    // The only callers use the fixed documented "r" and "wt" modes.
    unsafe fn open_picker_descriptor(
        &self,
        context: NonNull<c_void>,
        uri_text: &str,
        mode: &str,
        signal: Option<&super::super::LocalInstance<'_, '_>>,
    ) -> Result<Option<super::super::OwnedRef<'_, 'thread>>, Error> {
        use super::calls::object_no_args;
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller supplies app Context; exact public getter.
        let resolver = unsafe {
            object_no_args(self, context, &context_class, c"getContentResolver",
                c"()Landroid/content/ContentResolver;", "Context.getContentResolver")
        }?;
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let uri_class = self.find_class(c"android/net/Uri")?;
        let descriptor = if signal.is_some() {
            c"(Landroid/net/Uri;Ljava/lang/String;Landroid/os/CancellationSignal;)Landroid/os/ParcelFileDescriptor;"
        } else {
            c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"
        };
        let open = method_id(self, &resolver_class, c"openFileDescriptor",
            descriptor, "ContentResolver.openFileDescriptor")?;
        let text = new_key(self, uri_text)?;
        let mode = new_key(self, mode)?;
        let table = self.ready_table()?;
        // SAFETY: exact typed JNI method table entries.
        let (get, static_call, call, delete) = unsafe { (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let static_call = static_call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact Uri.parse(String) method; parse itself contacts no provider.
        let parse = unsafe { get(self.ptr.as_ptr(), uri_class.0.ptr.as_ptr(), c"parse".as_ptr(),
            c"(Ljava/lang/String;)Landroid/net/Uri;".as_ptr()) };
        let parse = self.checked_pointer(parse, "Uri.parse")?;
        let args = [JValue { object: text.ptr.as_ptr() }];
        let uri = self.owned_ref(
            unsafe { static_call(self.ptr.as_ptr(), uri_class.0.ptr.as_ptr(), parse.as_ptr(), args.as_ptr()) },
            delete, "Uri.parse",
        )?;
        let args = [
            JValue { object: uri.ptr.as_ptr() },
            JValue { object: mode.ptr.as_ptr() },
            JValue { object: signal.map_or(core::ptr::null_mut(), super::super::LocalInstance::as_raw) },
        ];
        let args = if signal.is_some() { &args[..] } else { &args[..2] };
        // SAFETY: exact resolver overload and arguments, with a live local
        // CancellationSignal when present. Android checks live URI access.
        match self.owned_ref(
            unsafe { call(self.ptr.as_ptr(), resolver.ptr.as_ptr(), open.as_ptr(), args.as_ptr()) },
            delete, "ContentResolver.openFileDescriptor",
        ) {
            Ok(fd) => Ok(Some(fd)),
            Err(Error::NullResult(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// Bounds are enforced before exposing the staged generation to callers.
#[cfg(any(target_os = "android", test))]
fn copy_document_bytes(
    source: &mut impl std::io::Read,
    target: &mut impl std::io::Write,
    limit: u64,
) -> Result<Option<u64>, std::io::Error> {
    let copied = {
        let mut bounded = std::io::Read::take(&mut *source, limit);
        std::io::copy(&mut bounded, target)?
    };
    if copied == limit {
        let mut extra = [0; 1];
        loop {
            match source.read(&mut extra) {
                Ok(0) => break,
                Ok(_) => return Ok(None), // limit exceeded; don't copy the extra byte
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }
    Ok(Some(copied))
}

#[cfg(any(target_os = "android", test))]
mod open_claim {
    use core::sync::atomic::{AtomicU8, Ordering};

    pub(super) struct Phase(AtomicU8);

    impl Phase {
        pub(super) const fn new() -> Self { Self(AtomicU8::new(0)) }

        pub(super) fn claim(&self) -> Option<Claim<'_>> {
            self.0.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).ok()?;
            Some(Claim(self))
        }

        pub(super) fn finished(&self) -> bool { self.0.load(Ordering::Acquire) == 2 }
    }

    pub(super) struct Claim<'signal>(&'signal Phase);
    impl Drop for Claim<'_> {
        fn drop(&mut self) { self.0.0.store(2, Ordering::Release); }
    }

    #[cfg(test)]
    #[test]
    fn one_open_is_claimed_and_never_rearmed() {
        let phase = Phase::new();
        assert!(!phase.finished());
        let lease = phase.claim().unwrap();
        assert!(phase.claim().is_none());
        assert!(!phase.finished());
        drop(lease);
        assert!(phase.finished());
        assert!(phase.claim().is_none());
    }
}

/// Result of asking Android to cancel a single resolver open. Requested
/// is not proof of cancellation: provider completion can win the race.
#[cfg(target_os = "android")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentOpenCancelRequest { Requested, OpenFinished }

/// A new app-owned Java CancellationSignal, reusable by multiple threads
/// only to request cancellation of one Android resolver open.
#[cfg(target_os = "android")]
pub struct DocumentOpenCancellation<'owner, 'vm> {
    vm: &'owner super::super::Vm<'vm>,
    signal: super::super::VmGlobalInstance<'owner, 'vm>,
    phase: open_claim::Phase,
}

#[cfg(target_os = "android")]
impl<'owner, 'vm> DocumentOpenCancellation<'owner, 'vm> {
    pub fn new(env: &super::super::Env<'_>, vm: &'owner super::super::Vm<'vm>) -> Result<Self, Error> {
        vm.check_env(env)?;
        let class = env.find_class(c"android/os/CancellationSignal")?;
        let ctor = method_id(env, &class, c"<init>", c"()V", "CancellationSignal constructor")?;
        let table = env.ready_table()?;
        // SAFETY: exact constructor and local deletion slots.
        let (new, delete) = unsafe { (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        ) };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact public no-argument constructor of the resolved class.
        let ptr = unsafe { new(env.ptr.as_ptr(), class.0.ptr.as_ptr(), ctor.as_ptr(), core::ptr::null()) };
        let local = super::super::LocalInstance(env.owned_ref(ptr, delete, "CancellationSignal constructor")?);
        Ok(Self { vm, signal: vm.keep_instance(&local)?, phase: open_claim::Phase::new() })
    }

    pub(super) fn with_open_signal<T, E: From<Error>>(
        &self,
        env: &super::super::Env<'_>,
        already_used: E,
        open: impl FnOnce(&super::super::LocalInstance<'_, '_>) -> Result<T, E>,
    ) -> Result<T, E> {
        // Match the VM before consuming the one-shot claim.
        let signal = self.signal.local(env)?;
        let _claim = self.phase.claim().ok_or(already_used)?;
        open(&signal)
    }

    /// Request cancellation from an app-owned control thread. Calling this
    /// before the open is supported. It may call the provider's Binder remote;
    /// it is not advertised as nonblocking or suitable for the UI thread.
    /// It does not interrupt I/O on an already-returned file descriptor.
    pub fn request_cancel(&self) -> Result<DocumentOpenCancelRequest, Error> {
        if self.phase.finished() {
            return Ok(DocumentOpenCancelRequest::OpenFinished);
        }
        self.vm.with_attached_env(|env| {
            let signal = self.signal.local(env)?;
            let class = env.find_class(c"android/os/CancellationSignal")?;
            let id = method_id(env, &class, c"cancel", c"()V", "CancellationSignal.cancel")?;
            let table = env.ready_table()?;
            // SAFETY: exact JNI CallVoidMethodA slot.
            let call = unsafe { addr_of!((*table).call_void_method_a).read() }
                .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
            // SAFETY: this local reference belongs to the exact global
            // CancellationSignal retained for the one app-owned operation.
            unsafe { call(env.ptr.as_ptr(), signal.as_raw(), id.as_ptr(), core::ptr::null()) };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            Ok(DocumentOpenCancelRequest::Requested)
        })?
    }
}

#[cfg(target_os = "android")]
#[derive(Debug)]
#[non_exhaustive]
pub enum DocumentImportError {
    /// The provider's finite window could not be opened, staged or closed.
    Slice(DocumentSliceError),
    Bridge(Error),
    LocalIo(std::io::Error),
    ByteLimitExceeded,
    OpenSignalAlreadyUsed,
    UnreliableNonRegularSource,
    ExpectedReliablePipe,
    PipeReadCancelled,
    PipeReadTimedOut,
    ProviderDescriptorFailure,
    ProviderReportedReadError,
}

#[cfg(target_os = "android")]
impl From<Error> for DocumentImportError {
    fn from(value: Error) -> Self { Self::Bridge(value) }
}

#[cfg(target_os = "android")]
impl From<std::io::Error> for DocumentImportError {
    fn from(value: std::io::Error) -> Self { Self::LocalIo(value) }
}

#[cfg(target_os = "android")]
impl core::fmt::Display for DocumentImportError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Slice(error) => write!(f, "check the provider's regular file window and byte limit: {error}"),
            Self::Bridge(error) => write!(f, "check the JNI exception and the selected document's read grant: {error}"),
            Self::LocalIo(error) => write!(f, "check the input descriptor, private destination and free space: {error}"),
            Self::ByteLimitExceeded => f.write_str("choose a smaller document or raise the import byte limit"),
            Self::OpenSignalAlreadyUsed => f.write_str("create a fresh DocumentOpenCancellation or DocumentPipeImportSession for each open"),
            Self::UnreliableNonRegularSource => f.write_str("choose a regular file or a stream with reliable provider error reporting"),
            Self::ExpectedReliablePipe => f.write_str("choose a reliable Android FIFO for cancellable reads; use Import for a regular file"),
            Self::PipeReadCancelled => f.write_str("pipe read cancelled; start a new import to retry"),
            Self::PipeReadTimedOut => f.write_str("increase the pipe readiness budget or choose a faster source"),
            Self::ProviderDescriptorFailure => f.write_str("choose a document whose provider supplies a readable file descriptor"),
            Self::ProviderReportedReadError => f.write_str("retry the import or choose another source; the provider reported an error at EOF"),
        }
    }
}

#[cfg(target_os = "android")]
impl std::error::Error for DocumentImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Slice(error) => Some(error),
            Self::Bridge(error) => Some(error),
            Self::LocalIo(error) => Some(error),
            _ => None,
        }
    }
}

/// Separate admission from underlying document staging errors.
#[cfg(target_os = "android")]
#[derive(Debug)]
#[non_exhaustive]
pub enum SharedImageStageError {
    InvalidMetadata,
    WorkerRequired,
    /// The URI resolves to a content provider running under this app's own
    /// UID. Another app cannot hand this app one of its own URIs to read
    /// on the sender's behalf (confused deputy).
    ///
    /// Refuse the share without retrying it.
    OwnAppProvider,
    Import(DocumentImportError),
}
#[cfg(target_os = "android")]
impl core::fmt::Display for SharedImageStageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidMetadata => f.write_str("select a shared image with valid, bounded content URI metadata"),
            Self::WorkerRequired => f.write_str("stage the received image on an app-owned worker"),
            Self::OwnAppProvider => f.write_str("reject the share without retrying: the URI points to this app's own provider"),
            Self::Import(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
#[cfg(target_os = "android")]
impl std::error::Error for SharedImageStageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Import(error) => Some(error),
            _ => None,
        }
    }
}

/// Unpublished app-local bytes from a completed, checked read. Dropping it
/// discards the staging inode. Publication never replaces an existing entry.
#[cfg(target_os = "android")]
#[derive(Debug)]
#[must_use]
pub struct StagedDocumentImport<'directory> {
    file: crate::native::AtomicFile<'directory>,
    bytes: u64,
    reliable_status: bool,
}

#[cfg(target_os = "android")]
impl StagedDocumentImport<'_> {
    pub fn bytes(&self) -> u64 { self.bytes }

    /// Inspect up to 4096 bytes at offset zero before publication.
    /// The caller owns the output. Rejected lengths leave it unchanged;
    /// after a filesystem error it may be partially filled. This does not
    /// move the staging cursor, reopen the provider, or validate a format.
    pub fn read_header_exact(&self, output: &mut [u8]) -> std::io::Result<()> {
        self.read_probe_exact_at(0, output)
    }

    /// Inspect an exact window of at most 4096 staged bytes without changing
    /// the file cursor or publishing. An empty window at EOF is accepted;
    /// offsets beyond EOF are refused even for an empty buffer.
    /// An invalid window does not touch output. A filesystem read failure
    /// may partially fill it, as with Unix FileExt::read_exact_at.
    pub fn read_probe_exact_at(&self, offset: u64, output: &mut [u8]) -> std::io::Result<()> {
        let within_stage = self.bytes.checked_sub(offset)
            .is_some_and(|remaining| output.len() as u64 <= remaining);
        if output.len() > 4096 || !within_stage {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "probe exceeds the staged window or 4096-byte limit",
            ));
        }
        self.file.read_exact_stage_at(offset, output)
    }

    /// Probe the codec header of this completed private stage (API 30+).
    /// Run on the app worker. No provider, path lookup, pixel decode or
    /// publication occurs. The stage retains its exact byte budget and
    /// remains owned by the caller even if probing fails.
    pub fn probe_image_header(
        &mut self, max_source_pixels: u64,
    ) -> Result<crate::native::NativeImageSourceHeader, crate::native::ImageDecodeError> {
        self.file.probe_staged_image_header(self.bytes, max_source_pixels)
    }

    /// Whether the Android wrapper reported a reliable peer-status channel.
    pub fn reliable_provider_status(&self) -> bool { self.reliable_status }

    /// Publish only to a previously absent name. On a directory sync error
    /// after rename, AtomicFileCommitError distinguishes prior publication.
    pub fn commit_if_absent(self) -> Result<(), crate::native::AtomicFileCommitError> {
        self.file.commit_if_absent()
    }
}

/// Limits for the pipe transport after a selected document has opened.
#[cfg(target_os = "android")]
pub struct DocumentPipeReadControl<'counter> {
    pub byte_limit: u64,
    pub readiness_budget: std::time::Duration,
    pub cancellation: &'counter crate::native::NativeEventCounter,
}

/// Byte and readiness limits for a combined open-and-read session.
#[cfg(target_os = "android")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocumentPipeImportLimits {
    pub byte_limit: u64,
    pub readiness_budget: std::time::Duration,
}

/// Outcomes of sending a cancellation request through both mechanisms.
/// Provider completion can race either request; neither promises undo.
#[cfg(target_os = "android")]
#[derive(Debug)]
#[must_use]
pub struct DocumentPipeCancelReceipt {
    pub pipe: std::io::Result<crate::native::EventNotify>,
    pub open: Result<DocumentOpenCancelRequest, Error>,
}

/// One explicit document operation, with cancellation covering the
/// boundary between Android resolver open and Rust's reliable FIFO read.
#[cfg(target_os = "android")]
pub struct DocumentPipeImportSession<'owner, 'vm> {
    open: DocumentOpenCancellation<'owner, 'vm>,
    counter: crate::native::NativeEventCounter,
    sender: crate::native::NativeEventSender,
}

#[cfg(target_os = "android")]
impl<'owner, 'vm> DocumentPipeImportSession<'owner, 'vm> {
    pub fn new(
        env: &super::super::Env<'_>,
        vm: &'owner super::super::Vm<'vm>,
    ) -> Result<Self, DocumentImportError> {
        let counter = crate::native::NativeEventCounter::new()?;
        let sender = counter.sender()?;
        let open = DocumentOpenCancellation::new(env, vm)?;
        Ok(Self { open, counter, sender })
    }

    fn read_plan(&self, limits: DocumentPipeImportLimits) -> DocumentReadPlan<'_> {
        DocumentReadPlan::CancellablePipe(DocumentPipeReadControl {
            byte_limit: limits.byte_limit,
            readiness_budget: limits.readiness_budget,
            cancellation: &self.counter,
        })
    }

    /// Whether the one attempted resolver open returned. This is a
    /// monotonic status for progress/cancellation orchestration, not
    /// evidence that opening succeeded or that the FIFO is ready.
    pub fn resolver_open_finished(&self) -> bool {
        self.open.phase.finished()
    }

    /// Latch the native read cancellation first, then ask Android to stop
    /// the resolver open. If opening completes between requests, the
    /// already-latched counter is still observed by the reader.
    /// Android may call the provider here; use an app control thread.
    pub fn request_cancel(&self) -> DocumentPipeCancelReceipt {
        let mut pipe = self.sender.notify(core::num::NonZeroU64::MIN);
        if pipe.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::Interrupted) {
            pipe = self.sender.notify(core::num::NonZeroU64::MIN);
        }
        let open = self.open.request_cancel();
        DocumentPipeCancelReceipt { pipe, open }
    }
}

#[cfg(target_os = "android")]
enum DocumentReadPlan<'counter> {
    Blocking(u64),
    CancellablePipe(DocumentPipeReadControl<'counter>),
}

/// Choose how [`crate::raw::Env::stage_selected_document`] reads a picker result.
#[cfg(target_os = "android")]
#[non_exhaustive]
pub enum DocumentStage<'a, 'owner, 'vm> {
    /// Read to EOF, including unknown-length input. Non-regular streams must
    /// report reliable status. A fresh signal cancels resolver open only.
    Import {
        byte_limit: u64,
        open_cancel: Option<&'a DocumentOpenCancellation<'owner, 'vm>>,
    },
    /// Read a reliable FIFO with a readiness budget and cancellation after open.
    Pipe(DocumentPipeReadControl<'a>),
    /// Cover both resolver open and FIFO readiness with one fresh session.
    PipeSession {
        limits: DocumentPipeImportLimits,
        session: &'a DocumentPipeImportSession<'owner, 'vm>,
    },
    /// Copy only the provider's finite regular-file window, not the enclosing
    /// file. A fresh signal cancels resolver open only, not the range copy.
    Slice {
        max_bytes: u64,
        open_cancel: Option<&'a DocumentOpenCancellation<'owner, 'vm>>,
    },
}

/// A private stage. Drop to discard it; publication is always explicit.
#[cfg(target_os = "android")]
#[derive(Debug)]
#[must_use]
pub enum StagedDocument<'directory> {
    /// `Import`, `Pipe` and `PipeSession` never permit replacing an existing file.
    Import(StagedDocumentImport<'directory>),
    /// `Slice` returns a writable stage positioned just after the copied window.
    Slice(crate::native::AtomicFile<'directory>),
}

#[cfg(target_os = "android")]
impl super::super::Env<'_> {
    /// Stage a selected document or its finite window on a worker thread.
    /// `Ok(None)` means the provider returned no descriptor. A pipe budget
    /// covers readiness after open, not an in-progress filesystem write.
    /// Cancellation and provider errors return no stage. Check whether to
    /// publish even after success: cancellation may race completion.
    /// For a borrowed window without staging, use `read_selected_document_slice`.
    ///
    /// # Safety
    /// Supply this app's live Context in this JNI frame, an explicit picker
    /// selection, and an app-private directory. Read a FIFO exclusively.
    #[doc(alias = "stage_selected_document_import")]
    #[doc(alias = "stage_selected_document_import_with_open_cancel")]
    #[doc(alias = "stage_selected_document_pipe_import")]
    #[doc(alias = "stage_selected_document_pipe_import_with_session")]
    #[doc(alias = "stage_selected_document_slice")]
    #[doc(alias = "stage_selected_document_slice_with_open_cancel")]
    pub unsafe fn stage_selected_document<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        directory: &'directory std::fs::File,
        target: impl AsRef<std::ffi::OsStr>,
        options: DocumentStage<'_, '_, '_>,
    ) -> Result<Option<StagedDocument<'directory>>, DocumentImportError> {
        let target = target.as_ref();
        let (plan, cancel) = match options {
            DocumentStage::Import { byte_limit, open_cancel } => (DocumentReadPlan::Blocking(byte_limit), open_cancel),
            DocumentStage::Pipe(control) => (DocumentReadPlan::CancellablePipe(control), None),
            DocumentStage::PipeSession { limits, session } => (session.read_plan(limits), Some(&session.open)),
            DocumentStage::Slice { max_bytes, open_cancel } => {
                // SAFETY: the caller supplies the same context, picker token and private directory.
                return unsafe { self.stage_selected_slice(context, document, max_bytes, directory, target, open_cancel) }
                    .map(|stage| stage.map(StagedDocument::Slice)).map_err(DocumentImportError::Slice);
            }
        };
        // SAFETY: the caller owns the context and directory and reads exclusively.
        unsafe { self.stage_document_uri_import_impl(context, document.as_uri(), directory, target, plan, cancel) }
            .map(|stage| stage.map(StagedDocument::Import))
    }

    /// Stage a user-selected document in the application's private directory.
    /// Performs blocking I/O; use a worker. Never assume the document is
    /// seekable or sized. This keeps the provider wrapper alive to read EOF
    /// and check a reliable status, instead of detaching the descriptor.
    /// Non-regular streams without reliable status are refused. An ordinary
    /// regular file without a status channel is accepted as byte data, not
    /// evidence of an application-level provider completion event.
    ///
    /// No path is published by this method. Only an explicit subsequent
    /// commit can publish, and even that never replaces an existing entry.
    /// # Safety
    /// The Context is live and app-owned in this JNI frame; the document is
    /// from this app's explicit picker, and directory is the app's own
    /// private destination. Callers should not pass a shared directory.
    #[deprecated(note = "use stage_selected_document with DocumentStage::Import")]
    pub unsafe fn stage_selected_document_import<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        byte_limit: u64,
    ) -> Result<Option<StagedDocumentImport<'directory>>, DocumentImportError> {
        // SAFETY: forwards the same app-owned context, selected document and directory.
        unsafe { self.stage_document_uri_import_impl(context, document.as_uri(), directory, target, DocumentReadPlan::Blocking(byte_limit), None) }
    }

    /// As above, but route one resolver open through a caller-owned
    /// CancellationSignal. This does not cancel subsequent fd reads. A
    /// cancellation reported as a Java exception follows the normal JNI
    /// exception boundary. No bytes are staged if the resolver open fails.
    /// # Safety
    /// Provide this app's live Context, explicit picker selection and
    /// private destination directory, as for stage_selected_document_import.
    #[deprecated(note = "use stage_selected_document with DocumentStage::Import")]
    pub unsafe fn stage_selected_document_import_with_open_cancel<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        byte_limit: u64,
        cancellation: &DocumentOpenCancellation<'_, '_>,
    ) -> Result<Option<StagedDocumentImport<'directory>>, DocumentImportError> {
        // SAFETY: identical app ownership, plus the one app-owned signal.
        unsafe { self.stage_document_uri_import_impl(context, document.as_uri(), directory, target, DocumentReadPlan::Blocking(byte_limit), Some(cancellation)) }
    }

    /// Stage one reliable FIFO using bounded native pipe transfers.
    /// This does not interrupt resolver open; no stage is returned on
    /// cancellation, overflow, expiry or a reported provider error.
    /// Cancellation wins if both input and cancel FDs are ready together.
    /// The budget starts after open and bounds pipe readiness waits; an
    /// admitted filesystem write can still block. Use a worker. A cancel
    /// after successful EOF still requires the app to decide whether to
    /// publish the returned stage.
    /// # Safety
    /// Supply this app's live Context, explicit picker result and private
    /// destination directory. App must not concurrently read the same FIFO.
    #[deprecated(note = "use stage_selected_document with DocumentStage::Pipe")]
    pub unsafe fn stage_selected_document_pipe_import<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        control: DocumentPipeReadControl<'_>,
    ) -> Result<Option<StagedDocumentImport<'directory>>, DocumentImportError> {
        // SAFETY: forwards all app ownership constraints. Only the typed
        // private pipe path observes the caller-owned cancellation counter.
        unsafe { self.stage_document_uri_import_impl(context, document.as_uri(), directory, target, DocumentReadPlan::CancellablePipe(control), None) }
    }

    /// Stage the selected reliable FIFO using a single-use app session
    /// that covers both resolver-open cancellation and pipe readiness.
    /// The resulting stage still needs explicit no-replace publication.
    /// A filesystem write already admitted by the kernel may block.
    /// # Safety
    /// Supply the app's live Context, an explicit picker result, a private
    /// destination directory, and exclusive read access to this FIFO.
    #[deprecated(note = "use stage_selected_document with DocumentStage::PipeSession")]
    pub unsafe fn stage_selected_document_pipe_import_with_session<'directory>(
        &self,
        context: NonNull<c_void>,
        document: &SelectedDocument,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        limits: DocumentPipeImportLimits,
        session: &DocumentPipeImportSession<'_, '_>,
    ) -> Result<Option<StagedDocumentImport<'directory>>, DocumentImportError> {
        let plan = session.read_plan(limits);
        // SAFETY: same private directory and explicit picker ownership; the
        // signal then remains associated with this single resolver call.
        unsafe { self.stage_document_uri_import_impl(context, document.as_uri(), directory, target, plan, Some(&session.open)) }
    }

    /// Stage one explicitly selected incoming image's bytes into a private
    /// file via Android's temporary URI access. This rejects the Android
    /// main thread. It honors a bounded byte limit and an app-owned
    /// single-use resolver-open cancellation signal.
    ///
    /// No data is published automatically and no permission is taken or
    /// persisted. A URI whose provider runs under this app's own UID is
    /// rejected with `OwnAppProvider` before it is opened, so a sender
    /// cannot make this app import its own private data.
    /// Cancellation covers the provider open only; a provider
    /// read or local write can still block on the worker. Data remains
    /// untrusted: this API does not decode or verify an image.
    ///
    /// # Safety
    /// Supply this app's live Context in an attached worker JNI frame,
    /// metadata for the attachment the person selected, and the app's own
    /// private destination directory. Keep the receiving Activity/grant
    /// valid for the duration. Do not share the provider stream with
    /// another reader.
    pub unsafe fn stage_received_image_import_with_open_cancel<'directory>(
        &self,
        context: NonNull<c_void>,
        selected: &super::incoming_share::IncomingImageShare,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        byte_limit: u64,
        cancellation: &DocumentOpenCancellation<'_, '_>,
    ) -> Result<Option<StagedDocumentImport<'directory>>, SharedImageStageError> {
        // SAFETY: caller supplies this app's live Context in this frame.
        unsafe { self.admit_received_image_worker(context, selected) }?;
        // SAFETY: caller supplies current temporary access and authorizes
        // bounded staging into its private directory. Android decides access.
        unsafe {
            self.stage_document_uri_import_impl(context, &selected.content_uri, directory, target,
                DocumentReadPlan::Blocking(byte_limit), Some(cancellation))
        }.map_err(SharedImageStageError::Import)
    }

    /// Stage an explicitly selected incoming image from a reliable FIFO
    /// on an app worker. The one session covers resolver open cancellation
    /// and bounded pipe readiness after open; it does not interrupt a
    /// filesystem write already in progress. Cancellation, exhaustion,
    /// non-FIFO input or provider-reported errors return no stage. URIs
    /// served by this app's own UID are rejected with `OwnAppProvider`.
    ///
    /// # Safety
    /// Supply the current app Context owned by this worker JNI frame,
    /// an explicit selection, a private destination directory and exclusive
    /// read access to this stream. Keep the temporary grant alive while
    /// the worker runs. The app still decides if it wants to publish.
    pub unsafe fn stage_received_image_pipe_with_session<'directory>(
        &self,
        context: NonNull<c_void>,
        selected: &super::incoming_share::IncomingImageShare,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        limits: DocumentPipeImportLimits,
        session: &DocumentPipeImportSession<'_, '_>,
    ) -> Result<Option<StagedDocumentImport<'directory>>, SharedImageStageError> {
        // SAFETY: caller supplies this app's live Context in this frame.
        unsafe { self.admit_received_image_worker(context, selected) }?;
        let plan = session.read_plan(limits);
        // SAFETY: selected URI has valid syntax, the caller owns the worker
        // and target scope, and the Android resolver checks actual access.
        unsafe {
            self.stage_document_uri_import_impl(context, &selected.content_uri, directory, target,
                plan, Some(&session.open))
        }.map_err(SharedImageStageError::Import)
    }

    unsafe fn admit_received_image_worker(
        &self, context: NonNull<c_void>, selected: &super::incoming_share::IncomingImageShare,
    ) -> Result<(), SharedImageStageError> {
        if !super::incoming_share::valid_import_metadata(selected) {
            return Err(SharedImageStageError::InvalidMetadata);
        }
        if self.android_main_thread().map_err(|error| {
            SharedImageStageError::Import(DocumentImportError::Bridge(error))
        })?.is_some() {
            return Err(SharedImageStageError::WorkerRequired);
        }
        // SAFETY: caller supplies this app's live Context. Only metadata
        // lookups run here; the provider itself is not contacted.
        if unsafe { received_uri_targets_own_uid(self, context, &selected.content_uri) }
            .map_err(|error| SharedImageStageError::Import(DocumentImportError::Bridge(error)))?
        {
            return Err(SharedImageStageError::OwnAppProvider);
        }
        Ok(())
    }

    unsafe fn stage_document_uri_import_impl<'directory>(
        &self,
        context: NonNull<c_void>,
        uri_text: &str,
        directory: &'directory std::fs::File,
        target: &std::ffi::OsStr,
        plan: DocumentReadPlan<'_>,
        cancellation: Option<&DocumentOpenCancellation<'_, '_>>,
    ) -> Result<Option<StagedDocumentImport<'directory>>, DocumentImportError> {
        use std::os::fd::BorrowedFd;
        let class = self.find_class(c"android/os/ParcelFileDescriptor")?;
        let get_fd = method_id(self, &class, c"getFd", c"()I", "ParcelFileDescriptor.getFd")?;
        let detectable = method_id(self, &class, c"canDetectErrors", c"()Z", "ParcelFileDescriptor.canDetectErrors")?;
        let check = method_id(self, &class, c"checkError", c"()V", "ParcelFileDescriptor.checkError")?;
        let close = method_id(self, &class, c"close", c"()V", "ParcelFileDescriptor.close")?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI method slots, all resolved before opening.
        let (boolean, int, void) = unsafe { (
            addr_of!((*table).call_boolean_method_a).read(),
            addr_of!((*table).call_int_method_a).read(),
            addr_of!((*table).call_void_method_a).read(),
        ) };
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let void = void.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let mut stage = crate::native::AtomicFile::begin(directory, target)?;
        // SAFETY: live app Context and selected read token. Android checks
        // the current permission; no persistent grant is requested.
        let opened = match cancellation {
            Some(value) => value.with_open_signal(self, DocumentImportError::OpenSignalAlreadyUsed, |signal| {
                Ok(unsafe { self.open_picker_descriptor(context, uri_text, "r", Some(signal)) }?)
            }),
            None => Ok(unsafe { self.open_picker_descriptor(context, uri_text, "r", None) }?),
        };
        let Some(pfd) = opened? else {
            return Ok(None);
        };
        let outcome = (|| -> Result<(u64, bool), DocumentImportError> {
            // SAFETY: live PFD, exact canDetectErrors and getFd signatures.
            let reliable = unsafe { boolean(self.ptr.as_ptr(), pfd.ptr.as_ptr(),
                detectable.as_ptr(), core::ptr::null()) } != 0;
            if self.exception_pending()? {
                return Err(DocumentImportError::ProviderDescriptorFailure);
            }
            let fd = unsafe { int(self.ptr.as_ptr(), pfd.ptr.as_ptr(), get_fd.as_ptr(), core::ptr::null()) };
            if self.exception_pending()? || fd < 0 {
                return Err(DocumentImportError::ProviderDescriptorFailure);
            }
            // SAFETY: Java owns the valid fd until close below; the clone does
            // not close or detach the provider wrapper or status channel.
            let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
            let mut source = std::fs::File::from(borrowed.try_clone_to_owned()?);
            let bytes = match plan {
                DocumentReadPlan::Blocking(byte_limit) => {
                    if !reliable && !source.metadata()?.is_file() {
                        return Err(DocumentImportError::UnreliableNonRegularSource);
                    }
                    let bytes = copy_document_bytes(&mut source, &mut stage, byte_limit)?
                        .ok_or(DocumentImportError::ByteLimitExceeded)?;
                    drop(source);
                    bytes
                }
                DocumentReadPlan::CancellablePipe(control) => {
                    use crate::native::BoundedPipeCopy;
                    use std::os::{fd::OwnedFd, unix::fs::FileTypeExt};
                    if !reliable || !source.metadata()?.file_type().is_fifo() {
                        return Err(DocumentImportError::ExpectedReliablePipe);
                    }
                    let mut pipe = std::io::PipeReader::from(OwnedFd::from(source));
                    match stage.stage_bounded_pipe(&mut pipe, control.byte_limit, control.readiness_budget, control.cancellation)? {
                        BoundedPipeCopy::Complete(bytes) => bytes,
                        BoundedPipeCopy::ByteLimitExceeded => return Err(DocumentImportError::ByteLimitExceeded),
                        BoundedPipeCopy::TimedOut => return Err(DocumentImportError::PipeReadTimedOut),
                        BoundedPipeCopy::Cancelled => return Err(DocumentImportError::PipeReadCancelled),
                    }
                }
            };
            // SAFETY: still-live wrapper; look for the provider's explicit
            // status only after reaching EOF, and before closing the channel.
            if reliable {
                unsafe { void(self.ptr.as_ptr(), pfd.ptr.as_ptr(), check.as_ptr(), core::ptr::null()) };
                if self.exception_pending()? {
                    return Err(DocumentImportError::ProviderReportedReadError);
                }
            }
            Ok((bytes, reliable))
        })();
        // Exceptions from getFd/checkError have been represented by outcome;
        // consume them so the owned Java descriptor is still closed exactly once.
        self.discard_pending_exception()?;
        // SAFETY: live provider wrapper, exact no-argument close method.
        unsafe { void(self.ptr.as_ptr(), pfd.ptr.as_ptr(), close.as_ptr(), core::ptr::null()) };
        let close_failed = self.exception_pending()?;
        let (bytes, reliable_status) = outcome?;
        if close_failed {
            return Err(DocumentImportError::Bridge(Error::PendingException));
        }
        Ok(Some(StagedDocumentImport { file: stage, bytes, reliable_status }))
    }
}

/// Whether a received content URI resolves to a provider that runs under
/// this app's own UID. Opening such a URI on behalf of another app is the
/// confused-deputy pattern Android's security guidance names for shared
/// URIs: the sender has no grant of its own, but this app can always read
/// its own (even unexported) providers, so staging it would copy this
/// app's private data into the "received" import. A URI whose authority
/// does not resolve here, or resolves to another UID, is left to Android's
/// normal grant checks when it is opened.
///
/// # Safety
/// `context` is this app's live Context in the current JNI frame.
#[cfg(target_os = "android")]
unsafe fn received_uri_targets_own_uid(
    env: &super::super::Env<'_>, context: NonNull<c_void>, uri_text: &str,
) -> Result<bool, Error> {
    use super::{
        app_info::int_field,
        calls::{copy_string_bounded, object_no_args},
        incoming_share::authority_without_user,
        jni_fields::{field, object_field},
    };
    // SAFETY: caller supplies the live app Context; Uri.parse does not
    // contact any provider.
    let (_resolver, uri) = unsafe { document_grants::document_resolver_uri(env, context, uri_text)? };
    let uri_class = env.find_class(c"android/net/Uri")?;
    // SAFETY: exact nullable no-argument getter on the parsed Uri. Use the
    // decoded authority: ContentResolver resolves providers from it.
    let authority = match unsafe {
        object_no_args(env, uri.ptr, &uri_class, c"getAuthority", c"()Ljava/lang/String;", "Uri.getAuthority")
    } {
        Ok(value) => value,
        // No provider can be acquired without an authority.
        Err(Error::NullResult(_)) => return Ok(false),
        Err(error) => return Err(error),
    };
    let (authority, _) = copy_string_bounded(authority, 4096)?;
    let authority = authority_without_user(&authority);
    if authority.is_empty() {
        return Ok(false);
    }
    let context_class = env.find_class(c"android/content/Context")?;
    // SAFETY: exact no-argument Context method on the caller's Context.
    let manager = unsafe {
        object_no_args(env, context, &context_class, c"getPackageManager",
            c"()Landroid/content/pm/PackageManager;", "Context.getPackageManager")
    }?;
    let manager_class = env.find_class(c"android/content/pm/PackageManager")?;
    let lookup = method_id(env, &manager_class, c"resolveContentProvider",
        c"(Ljava/lang/String;I)Landroid/content/pm/ProviderInfo;", "PackageManager.resolveContentProvider")?;
    let authority_value = new_key(env, authority)?;
    let table = env.ready_table()?;
    // SAFETY: exact JNI slots for object/static-int calls and local deletion.
    let (call, static_method, static_int, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_int_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let static_method = static_method.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let static_int = static_int.ok_or(Error::MissingFunction("CallStaticIntMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue { object: authority_value.ptr.as_ptr() }, JValue { int: 0 }];
    // SAFETY: live PackageManager, exact (String, int) descriptor and a
    // live local String. Flags 0 only resolves the provider record.
    let raw = unsafe { call(env.ptr.as_ptr(), manager.ptr.as_ptr(), lookup.as_ptr(), args.as_ptr()) };
    if raw.is_null() && !env.exception_pending()? {
        return Ok(false);
    }
    let info = env.owned_ref(raw, delete, "PackageManager.resolveContentProvider")?;
    let info_class = env.find_class(c"android/content/pm/ProviderInfo")?;
    let app_id = field(env, &info_class, c"applicationInfo", c"Landroid/content/pm/ApplicationInfo;")?;
    // SAFETY: the resolved object is a ProviderInfo and the field type is exact.
    let Some(app) = (unsafe { object_field(env, info.ptr, app_id) })? else {
        return Ok(false);
    };
    let app_class = env.find_class(c"android/content/pm/ApplicationInfo")?;
    // SAFETY: ApplicationInfo has a public int `uid` field.
    let provider_uid = unsafe { int_field(env, app.ptr, &app_class, c"uid") }?;
    let process = env.find_class(c"android/os/Process")?;
    let jni = env.ptr.as_ptr();
    // SAFETY: Process.myUid() is a public static ()I method with no input.
    let own_uid = unsafe {
        let id = env.checked_pointer(
            static_method(jni, process.0.ptr.as_ptr(), c"myUid".as_ptr(), c"()I".as_ptr()),
            "Process.myUid",
        )?;
        static_int(jni, process.0.ptr.as_ptr(), id.as_ptr(), core::ptr::null())
    };
    if env.exception_pending()? {
        return Err(Error::PendingException);
    }
    Ok(provider_uid == own_uid)
}

#[cfg(test)]
mod tests {
    use super::{copy_document_bytes, mime_filter, PickerIntent, VisualMediaType};

    #[test]
    fn photo_picker_filters_stay_separate_from_saf_options() {
        use super::Error;

        for (media, mime) in [
            (VisualMediaType::ImageOnly, Some("image/*")),
            (VisualMediaType::VideoOnly, Some("video/*")),
            (VisualMediaType::ImageAndVideo, None),
        ] {
            let single = PickerIntent::pick_images(media);
            let multi = PickerIntent::pick_multiple_images(media, 2, || Ok(5)).unwrap();
            assert_eq!(single.ordered_max, None);
            assert_eq!(multi.ordered_max, Some(2));
            for picker in [single, multi] {
                assert_eq!(picker.action, "android.provider.action.PICK_IMAGES");
                assert_eq!(picker.mime, mime);
                assert_eq!(picker.category, None);
                assert_eq!(picker.title, None);
            }
        }
        for filter in ["*/*", "image/*"] {
            assert!(PickerIntent::document(filter, None).is_ok());
            assert!(matches!(PickerIntent::document(filter, Some("photo.jpg")), Err(Error::InvalidDocumentRequest)));
        }
        assert!(matches!(PickerIntent::document("image/jpeg", Some("dir/photo.jpg")), Err(Error::InvalidDocumentRequest)));
        for (title, action) in [
            (None, "android.intent.action.OPEN_DOCUMENT"),
            (Some("photo.jpg"), "android.intent.action.CREATE_DOCUMENT"),
        ] {
            let picker = PickerIntent::document("image/jpeg", title).unwrap();
            assert_eq!(picker.action, action);
            assert_eq!(picker.mime, Some("image/jpeg"));
            assert_eq!(picker.category, Some("android.intent.category.OPENABLE"));
            assert_eq!(picker.title, title);
            assert_eq!(picker.ordered_max, None);
        }
    }

    #[test]
    fn ordered_photo_picker_checks_the_device_limit_before_launch() {
        use super::Error;

        let media = VisualMediaType::ImageAndVideo;
        for max in [0, 1, u32::MAX] {
            assert!(matches!(
                PickerIntent::pick_multiple_images(media, max, || panic!("no JNI query needed")),
                Err(Error::InvalidDocumentRequest)
            ));
        }
        let picker = PickerIntent::pick_multiple_images(media, 5, || Ok(5)).unwrap();
        assert_eq!(picker.ordered_max, Some(5));
        assert!(matches!(
            PickerIntent::pick_multiple_images(media, 6, || Ok(5)),
            Err(Error::InvalidDocumentRequest)
        ));
        assert!(matches!(
            PickerIntent::pick_multiple_images(media, 2, || Err(Error::PendingException)),
            Err(Error::PendingException)
        ));
    }

    #[test]
    fn document_copy_limit_requires_eof_without_staging_the_overflow_byte() {
        for (input, limit, result, staged) in [
            (&b""[..], 0, Some(0), &b""[..]),
            (&b"x"[..], 0, None, &b""[..]),
            (&b"ab"[..], 3, Some(2), &b"ab"[..]),
            (&b"abc"[..], 3, Some(3), &b"abc"[..]),
            (&b"abcd"[..], 3, None, &b"abc"[..]),
        ] {
            let mut source = input;
            let mut output = Vec::new();
            assert_eq!(copy_document_bytes(&mut source, &mut output, limit).unwrap(), result);
            assert_eq!(output.as_slice(), staged);
        }
    }
    #[test]
    fn mime_is_a_single_filter() {
        for good in [
            "*/*",
            "image/*",
            "text/plain",
            "application/vnd.example+json",
        ] {
            assert!(mime_filter(good));
        }
        for bad in [
            "",
            "image",
            "*/png",
            "image/png;foo",
            "image/png/text",
            "image/ png",
        ] {
            assert!(!mime_filter(bad));
        }
    }
}
