//! Explicit, read-only persistence of an Android Storage Access Framework grant.
use super::{SelectedDocument, DocumentSelection};
use super::super::{calls::{method_id, object_no_args}, intent::new_key, ReceivedActivityResult};
use super::super::super::{Env, Error, JValue, OwnedRef};
use core::{ffi::{c_void, CStr}, ptr::{self, addr_of, NonNull}};

const READ: i32 = 1;
const PERSISTABLE: i32 = 1 << 6;
const PREFIX: i32 = 1 << 7;
const MAX_URI_BYTES: usize = 8 * 1024;
const MAX_GRANTS: i32 = 512;

fn offered_read(flags: i32) -> bool {
    flags & (READ | PERSISTABLE | PREFIX) == (READ | PERSISTABLE)
}

fn valid_recorded_uri(uri: &str) -> bool {
    uri.len() <= MAX_URI_BYTES && uri.strip_prefix("content://").is_some_and(|rest| {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        !authority.is_empty() && !authority.contains('@')
            && !authority.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    })
}

/// Result of inspecting the app's outstanding user-initiated OPEN_DOCUMENT picker.
#[derive(Debug)]
pub enum PersistableDocumentSelection {
    Unrelated,
    Canceled,
    MissingOrUnsupportedUri,
    NoPersistableReadGrant,
    Offered(PersistableDocumentRead),
}

/// One exact URI with an advertised persistable READ grant. The platform
/// still decides whether the application is allowed to persist it.
#[derive(Debug)]
pub struct PersistableDocumentRead(SelectedDocument);

/// App-owned persisted READ capability observed from the platform. Android
/// still decides on subsequent reads (for example after a provider deletes
/// the document). Dropping this object never releases permission.
#[derive(Debug)]
pub struct PersistedDocumentRead(SelectedDocument);

impl PersistedDocumentRead {
    /// Store only in app-owned storage. On restart recheck the grant with
    /// `Env::find_persisted_document_read` before attempting to open it.
    pub fn as_uri(&self) -> &str {
        self.0.as_uri()
    }

    /// Use the existing picker read/import methods; no write is authorized.
    pub fn selection(&self) -> &SelectedDocument {
        &self.0
    }
}

impl ReceivedActivityResult<'_, '_> {
    /// Inspect only the grant offered by Android; does not take it.
    ///
    /// # Safety
    /// This must be the unmodified result of the app's own outstanding
    /// user-initiated OPEN_DOCUMENT request, not an unsolicited Intent.
    pub unsafe fn persistable_document_read(
        &self,
        expected_request_code: u16,
    ) -> Result<PersistableDocumentSelection, Error> {
        use PersistableDocumentSelection::*;
        Ok(match self.document_selection(expected_request_code)? {
            DocumentSelection::Unrelated => Unrelated,
            DocumentSelection::Canceled => Canceled,
            DocumentSelection::MissingOrUnsupportedUri => MissingOrUnsupportedUri,
            DocumentSelection::SelectedContentUri(selected) => {
                if !valid_recorded_uri(selected.as_uri()) {
                    MissingOrUnsupportedUri
                } else if self.data.as_ref().map(|intent| intent.flags()).transpose()?.is_some_and(offered_read) {
                    Offered(PersistableDocumentRead(selected))
                } else {
                    NoPersistableReadGrant
                }
            }
        })
    }
}

impl Env<'_> {
    /// Explicitly accept only READ for the offered single-document URI.
    /// A pending platform exception is not cleared. Android accounts for
    /// grants per app/user, not per Rust token; taking a grant can affect
    /// that app's persisted-grant quota.
    ///
    /// # Safety
    /// Context must be live and app-owned in this frame. The app must have
    /// decided to keep access for the selected document with the user's knowledge.
    /// Do not use with URIs for which the app also solicits tree/prefix grants:
    /// Android's persistence API can apply to both forms of the same URI.
    pub unsafe fn take_persistable_document_read(
        &self,
        context: NonNull<c_void>,
        offer: PersistableDocumentRead,
    ) -> Result<PersistedDocumentRead, Error> {
        unsafe {
            document_grant_change(self, context, offer.0.as_uri(), c"takePersistableUriPermission")?
        };
        Ok(PersistedDocumentRead(offer.0))
    }

    /// Check one URI saved by this app, without returning or inspecting the
    /// strings of other grants. An absent URI or WRITE-only grant is not a
    /// persisted READ. This does not open the document or take a grant.
    ///
    /// # Safety
    /// Context must be live and app-owned in this frame; recorded_uri comes
    /// from that app's saved single-document records, not a tree/prefix grant.
    pub unsafe fn find_persisted_document_read(
        &self,
        context: NonNull<c_void>,
        recorded_uri: &str,
    ) -> Result<Option<PersistedDocumentRead>, Error> {
        if !valid_recorded_uri(recorded_uri) {
            return Err(Error::InvalidDocumentRequest);
        }
        let (resolver, expected) = unsafe { document_resolver_uri(self, context, recorded_uri)? };
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let grants = unsafe {
            object_no_args(self, resolver.ptr, &resolver_class, c"getPersistedUriPermissions",
                c"()Ljava/util/List;", "ContentResolver.getPersistedUriPermissions")?
        };
        let list = self.find_class(c"java/util/List")?;
        let perm = self.find_class(c"android/content/UriPermission")?;
        let uri = self.find_class(c"android/net/Uri")?;
        let size = method_id(self, &list, c"size", c"()I", "persisted grants size")?;
        let get = method_id(self, &list, c"get", c"(I)Ljava/lang/Object;", "persisted grant row")?;
        let read = method_id(self, &perm, c"isReadPermission", c"()Z", "persisted grant read")?;
        let equals = method_id(self, &uri, c"equals", c"(Ljava/lang/Object;)Z", "persisted URI equality")?;
        let table = self.ready_table()?;
        let (int, object, boolean, delete) = unsafe {
            (
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let object = object.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: SDK returns a live List<UriPermission> in this JNI frame.
        let count = unsafe { int(self.ptr.as_ptr(), grants.ptr.as_ptr(), size.as_ptr(), ptr::null()) };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        if !(0..=MAX_GRANTS).contains(&count) {
            return Err(Error::InvalidDocumentRequest);
        }
        for i in 0..count {
            let args = [JValue { int: i }];
            let row = self.owned_ref(
                unsafe { object(self.ptr.as_ptr(), grants.ptr.as_ptr(), get.as_ptr(), args.as_ptr()) },
                delete, "persisted grant",
            )?;
            let is_read = unsafe { boolean(self.ptr.as_ptr(), row.ptr.as_ptr(), read.as_ptr(), ptr::null()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            if is_read == 0 {
                continue;
            }
            let candidate = unsafe {
                object_no_args(self, row.ptr, &perm, c"getUri", c"()Landroid/net/Uri;", "persisted grant URI")?
            };
            let args = [JValue { object: candidate.ptr.as_ptr() }];
            let equal = unsafe { boolean(self.ptr.as_ptr(), expected.ptr.as_ptr(), equals.as_ptr(), args.as_ptr()) };
            if self.exception_pending()? {
                return Err(Error::PendingException);
            }
            if equal != 0 {
                return Ok(Some(PersistedDocumentRead(SelectedDocument { uri: recorded_uri.to_owned() })));
            }
        }
        Ok(None)
    }

    /// Relinquish persisted READ only. Existing transient grants or open
    /// file descriptors may remain usable; this does not revoke them.
    ///
    /// # Safety
    /// Context is live and belongs to the same app/user as the grant. Call
    /// only for an explicit app action relinquishing this URI's persisted READ.
    /// Android cannot isolate coexisting exact and prefix grants for the same
    /// URI; the app must not independently use the same URI as a tree root.
    pub unsafe fn release_persisted_document_read(
        &self,
        context: NonNull<c_void>,
        grant: &PersistedDocumentRead,
    ) -> Result<(), Error> {
        unsafe { document_grant_change(self, context, grant.as_uri(), c"releasePersistableUriPermission") }
    }
}

// Build local references only, before invoking the documented OS grant API.
pub(super) unsafe fn document_resolver<'a, 'thread>(
    env: &'a Env<'thread>,
    context: NonNull<c_void>,
) -> Result<OwnedRef<'a, 'thread>, Error> {
    let context_class = env.find_class(c"android/content/Context")?;
    unsafe {
        object_no_args(env, context, &context_class, c"getContentResolver",
            c"()Landroid/content/ContentResolver;", "Context.getContentResolver")
    }
}

pub(super) unsafe fn document_resolver_uri<'a, 'thread>(
    env: &'a Env<'thread>,
    context: NonNull<c_void>,
    uri_text: &str,
) -> Result<(OwnedRef<'a, 'thread>, OwnedRef<'a, 'thread>), Error> {
    let resolver = unsafe { document_resolver(env, context)? };
    let uri_class = env.find_class(c"android/net/Uri")?;
    let text = new_key(env, uri_text)?;
    let table = env.ready_table()?;
    let (get, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let parse = unsafe { get(env.ptr.as_ptr(), uri_class.0.ptr.as_ptr(), c"parse".as_ptr(),
        c"(Ljava/lang/String;)Landroid/net/Uri;".as_ptr()) };
    let parse = env.checked_pointer(parse, "Uri.parse")?;
    let args = [JValue { object: text.ptr.as_ptr() }];
    let uri = env.owned_ref(
        unsafe { call(env.ptr.as_ptr(), uri_class.0.ptr.as_ptr(), parse.as_ptr(), args.as_ptr()) },
        delete, "Uri.parse",
    )?;
    Ok((resolver, uri))
}

unsafe fn document_grant_change(
    env: &Env<'_>,
    context: NonNull<c_void>,
    uri_text: &str,
    method: &CStr,
) -> Result<(), Error> {
    let (resolver, uri) = unsafe { document_resolver_uri(env, context, uri_text)? };
    let resolver_class = env.find_class(c"android/content/ContentResolver")?;
    let method = method_id(env, &resolver_class, method, c"(Landroid/net/Uri;I)V", "persisted document READ")?;
    let table = env.ready_table()?;
    let call = unsafe { addr_of!((*table).call_void_method_a).read() }
        .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    let args = [JValue { object: uri.ptr.as_ptr() }, JValue { int: READ }];
    // SAFETY: the resolver and exact URI are live; only the read mode bit
    // is passed. The Android service enforces existing grant eligibility.
    unsafe { call(env.ptr.as_ptr(), resolver.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
    if env.exception_pending()? { Err(Error::PendingException) } else { Ok(()) }
}

#[cfg(test)]
#[test]
fn accepts_only_bounded_content_uris_and_explicit_read_offers() {
    assert!(offered_read(0x43));
    assert!(offered_read(0x41));
    for flags in [0, 1, 2, 3, 0x40, 0x42, 0x80, 0x81, 0xc1, 0xc3] {
        assert!(!offered_read(flags));
    }
    assert!(valid_recorded_uri("content://example.test/document/17"));
    assert!(!valid_recorded_uri("file:///example"));
    assert!(!valid_recorded_uri("content:///no-authority"));
    assert!(!valid_recorded_uri("content://10@example.test/document/17"));
    assert!(!valid_recorded_uri("content://example\u{0000}/file"));
    assert!(!valid_recorded_uri(&format!("content://example/{}", "x".repeat(MAX_URI_BYTES))));
}
