//! Explicit Android storage tree selection, without provider traversal.
use super::super::{Error, JValue};
use super::{calls::{BoundedJavaString, method_id}, intent::new_key, MainThread, ReceivedActivityResult};
use core::{ffi::c_void, ptr::{addr_of, NonNull}};

const MAX_URI_UTF16: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum DocumentTreeSelection {
    Unrelated,
    Canceled,
    MissingOrUnsupportedUri,
    NoReadGrant,
    Selected(SelectedDocumentTree),
}

/// Opaque root of a matching user-selected tree, not an arbitrary document.
/// The grant flags are from the result, not proof of access or persistence.
#[derive(PartialEq, Eq)]
pub struct SelectedDocumentTree { uri: String, flags: i32 }

impl core::fmt::Debug for SelectedDocumentTree {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SelectedDocumentTree").finish_non_exhaustive()
    }
}

impl SelectedDocumentTree {
    pub fn as_uri(&self) -> &str { &self.uri }
    pub fn write_grant_offered(&self) -> bool { self.flags & 2 != 0 }
    pub fn persistable_grant_offered(&self) -> bool { self.flags & 64 != 0 }
    pub fn prefix_grant_offered(&self) -> bool { self.flags & 128 != 0 }
}

fn is_tree_root(uri: &str) -> bool {
    if uri.len() > 8192 { return false; }
    let Some((authority, path)) = uri.strip_prefix("content://").and_then(|rest| rest.split_once('/'))
        else { return false; };
    if authority.is_empty() || !authority.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
        return false;
    }
    let Some(id) = path.strip_prefix("tree/") else { return false; };
    if id.is_empty() || id.chars().any(|ch| ch.is_control() || ch.is_whitespace() || "/?#\\".contains(ch)) {
        return false;
    }
    let mut bytes = id.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' && !(bytes.next().is_some_and(|n| n.is_ascii_hexdigit())
            && bytes.next().is_some_and(|n| n.is_ascii_hexdigit()))
        {
            return false;
        }
    }
    true
}

impl ReceivedActivityResult<'_, '_> {
    /// Classify a selected root and the offered read permission without
    /// querying the provider, taking a persistable grant, or opening a file.
    ///
    /// # Safety
    /// This must be the unmodified result of the app's own outstanding
    /// explicit ACTION_OPEN_DOCUMENT_TREE request, not any other Intent.
    pub unsafe fn document_tree_selection(
        &self, expected_request_code: u16,
    ) -> Result<DocumentTreeSelection, Error> {
        if self.request_code != expected_request_code { return Ok(DocumentTreeSelection::Unrelated); }
        if !self.is_ok() { return Ok(DocumentTreeSelection::Canceled); }
        let Some(data) = self.data.as_ref() else { return Ok(DocumentTreeSelection::MissingOrUnsupportedUri); };
        let Some(BoundedJavaString::Copied(uri, _)) = data.data_string_under_budget(MAX_URI_UTF16)?
            else { return Ok(DocumentTreeSelection::MissingOrUnsupportedUri); };
        if !is_tree_root(&uri) { return Ok(DocumentTreeSelection::MissingOrUnsupportedUri); }
        let flags = data.flags()?;
        if flags & 1 == 0 { return Ok(DocumentTreeSelection::NoReadGrant); }
        Ok(DocumentTreeSelection::Selected(SelectedDocumentTree { uri, flags }))
    }
}

impl MainThread<'_, '_> {
    /// Launch the system directory picker after an explicit app user action.
    /// Returns false below API 21. No initial URI, arbitrary action,
    /// persistent grant, recipient class or provider scan is supplied.
    ///
    /// # Safety
    /// The Activity belongs to this app and is live and foreground in this frame.
    pub unsafe fn request_open_document_tree(
        &self, activity: NonNull<c_void>, request_code: u16,
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? < 21 { return Ok(false); }
        let owner = env.find_class(c"android/app/Activity")?;
        if !unsafe { owner.is_instance(activity) }? {
            return Err(Error::UnexpectedJavaType("Activity"));
        }
        let intent_class = env.find_class(c"android/content/Intent")?;
        let ctor = method_id(env, &intent_class, c"<init>", c"(Ljava/lang/String;)V", "Intent action constructor")?;
        let start = method_id(env, &owner, c"startActivityForResult", c"(Landroid/content/Intent;I)V",
            "Activity.startActivityForResult")?;
        let action = new_key(env, "android.intent.action.OPEN_DOCUMENT_TREE")?;
        let table = env.ready_table()?;
        // SAFETY: exact stable JNI constructor, void method and local release.
        let (new, call, delete) = unsafe {
            (addr_of!((*table).new_object_a).read(), addr_of!((*table).call_void_method_a).read(),
             addr_of!((*table).delete_local_ref).read())
        };
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let call = call.ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue { object: action.ptr.as_ptr() }];
        let intent = env.owned_ref(unsafe {
            new(env.ptr.as_ptr(), intent_class.0.ptr.as_ptr(), ctor.as_ptr(), args.as_ptr())
        }, delete, "ACTION_OPEN_DOCUMENT_TREE")?;
        let args = [JValue { object: intent.ptr.as_ptr() }, JValue { int: i32::from(request_code) }];
        // SAFETY: user-initiated system picker action, live caller Activity and fixed signature.
        unsafe { call(env.ptr.as_ptr(), activity.as_ptr(), start.as_ptr(), args.as_ptr()) };
        if env.exception_pending()? { Err(Error::PendingException) } else { Ok(true) }
    }
}

#[cfg(test)]
#[test]
fn tree_root_must_be_a_single_bounded_content_uri_with_opaque_encoded_id() {
    assert!(is_tree_root("content://fixture.storage/tree/primary%3APictures%2FApp"));
    for invalid in [
        "file://fixture.storage/tree/one", "content://fixture.storage/document/one",
        "content://fixture.storage/tree/one/document/child", "content://fixture.storage/tree/",
        "content://fixture.storage/tree/one?q=1", "content://fixture.storage/tree/one#f",
        "content://0@fixture.storage/tree/one", "content://fixture.storage/tree/%2",
        "content://fixture.storage/tree/%zz", "content://fixture.storage/tree/a b",
    ] {
        assert!(!is_tree_root(invalid), "{invalid}");
    }
    assert!(!is_tree_root(&format!("content://fixture.storage/tree/{}", "a".repeat(8192))));
}
