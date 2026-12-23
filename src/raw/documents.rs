//! Explicit, user-visible Android Storage Access Framework picker requests.
//! Descriptors are opened only after a matching picker result is accepted.
use super::super::{Error, JValue};
use super::{calls::method_id, intent::new_key, MainThread, ReceivedActivityResult};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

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
            Self::Bridge(error) => core::fmt::Display::fmt(error, f),
            Self::DescriptorUnavailable { .. } => f.write_str("provider did not return a usable write descriptor"),
            Self::CallbackJavaException { .. } => f.write_str("document writer left a pending Java exception"),
            Self::Write(error) => write!(f, "document write failed: {error}"),
            Self::WriteAndClose { write, close } => write!(f, "document write failed: {write}; provider close failed: {close}"),
        }
    }
}

#[cfg(unix)]
impl std::error::Error for CreatedDocumentWriteError {}

impl ReceivedActivityResult<'_, '_> {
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
impl MainThread<'_, '_> {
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
        // SAFETY: caller owns foreground Activity; fixed OS picker action.
        unsafe { self.request_document(activity, mime, request_code, None) }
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
        if suggested_name.is_empty()
            || suggested_name.contains(['/', '\\', '\0'])
            || matches!(suggested_name, "." | "..")
            || mime.contains('*')
        {
            return Err(Error::InvalidDocumentRequest);
        }
        // SAFETY: fixed user-visible picker, not automatic file creation.
        unsafe { self.request_document(activity, mime, request_code, Some(suggested_name)) }
    }

    unsafe fn request_document(
        &self,
        activity: NonNull<c_void>,
        mime: &str,
        request_code: u16,
        name: Option<&str>,
    ) -> Result<(), Error> {
        if !mime_filter(mime) {
            return Err(Error::InvalidDocumentRequest);
        }
        let env = self.env();
        let class = env.find_class(c"android/content/Intent")?;
        let ctor = method_id(
            env,
            &class,
            c"<init>",
            c"(Ljava/lang/String;)V",
            "Intent action constructor",
        )?;
        let category = method_id(
            env,
            &class,
            c"addCategory",
            c"(Ljava/lang/String;)Landroid/content/Intent;",
            "Intent.addCategory",
        )?;
        let set_type = method_id(
            env,
            &class,
            c"setType",
            c"(Ljava/lang/String;)Landroid/content/Intent;",
            "Intent.setType",
        )?;
        let action = new_key(
            env,
            if name.is_some() {
                "android.intent.action.CREATE_DOCUMENT"
            } else {
                "android.intent.action.OPEN_DOCUMENT"
            },
        )?;
        let openable = new_key(env, "android.intent.category.OPENABLE")?;
        let mime = new_key(env, mime)?;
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
        // SAFETY: fixed Android SAF action constructor.
        let intent = env.owned_ref(
            unsafe {
                new(
                    env.ptr.as_ptr(),
                    class.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "SAF Intent",
        )?;
        let args = [JValue {
            object: openable.ptr.as_ptr(),
        }];
        let intent = env.owned_ref(
            unsafe {
                call(
                    env.ptr.as_ptr(),
                    intent.ptr.as_ptr(),
                    category.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "Intent.addCategory",
        )?;
        let args = [JValue {
            object: mime.ptr.as_ptr(),
        }];
        let mut intent = env.owned_ref(
            unsafe {
                call(
                    env.ptr.as_ptr(),
                    intent.ptr.as_ptr(),
                    set_type.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "Intent.setType",
        )?;
        if let Some(name) = name {
            let id = method_id(
                env,
                &class,
                c"putExtra",
                c"(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                "Intent.putExtra title",
            )?;
            let title = new_key(env, "android.intent.extra.TITLE")?;
            let value = new_key(env, name)?;
            let args = [
                JValue {
                    object: title.ptr.as_ptr(),
                },
                JValue {
                    object: value.ptr.as_ptr(),
                },
            ];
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
                "Intent.putExtra title",
            )?;
        }
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &class,
            c"startActivityForResult",
            c"(Landroid/content/Intent;I)V",
            "Activity SAF result",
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
        // SAF action, no target package, no silent access or persist flags.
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
        let Some(fd) = (unsafe { self.open_picker_descriptor(context, selection.as_uri(), "r") })? else {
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
        let Some(fd) = (unsafe { self.open_picker_descriptor(context, document.0.as_uri(), "wt") })? else {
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
        let open = method_id(self, &resolver_class, c"openFileDescriptor",
            c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;",
            "ContentResolver.openFileDescriptor")?;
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
        let args = [JValue { object: uri.ptr.as_ptr() }, JValue { object: mode.ptr.as_ptr() }];
        // SAFETY: exact resolver signature; platform checks live URI access.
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

#[cfg(test)]
mod tests {
    use super::mime_filter;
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
