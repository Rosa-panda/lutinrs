//! Bounded metadata for the immediate children of an explicitly selected root.
use super::super::{Env, Error, JValue};
use super::{calls::{BoundedJavaString, copy_string_under_budget, method_id, object_no_args},
    intent::new_key, share_provider::parse_share_uri, SelectedDocumentTree};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

/// Both bounds apply to Rust output, not allocations inside Android's provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentTreeChildrenLimits {
    pub max_entries: usize,
    pub max_total_utf16_units: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DocumentTreeChild {
    pub document_id: String,
    pub display_name: String,
    pub mime_type: String,
}

impl DocumentTreeChild {
    pub fn is_directory(&self) -> bool { self.mime_type == "vnd.android.document/directory" }
}

#[derive(Debug, PartialEq, Eq)]
pub struct DocumentTreeChildren {
    pub entries: Vec<DocumentTreeChild>,
    /// One extra cursor row existed. No metadata was read from that row.
    pub has_more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentTreeChildrenError {
    Bridge(Error),
    InvalidLimits,
    UnsupportedApi,
    NoCursor,
    InvalidProviderRow,
    MetadataBudgetExceeded,
}

impl From<Error> for DocumentTreeChildrenError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for DocumentTreeChildrenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { write!(f, "{self:?}") }
}
impl std::error::Error for DocumentTreeChildrenError {}

const COLUMNS: [&str; 3] = ["document_id", "_display_name", "mime_type"];

fn valid_limits(limits: DocumentTreeChildrenLimits) -> bool {
    (1..=64).contains(&limits.max_entries) && (1..=16_384).contains(&limits.max_total_utf16_units)
}

impl Env<'_> {
    /// Query only direct children of the selected directory using Android's
    /// DocumentsContract tree-child URI. Read at most 64 entries and 16,384
    /// total UTF-16 units as requested; preserve provider order. No file
    /// opens, recursion, row-ID interpretation or persistent grant changes.
    /// Use a worker: Android's provider may block or do more work than Rust
    /// consumes. A malformed or over-budget row returns no partial result.
    ///
    /// # Safety
    /// Context must be the app's live Context in this attached JNI frame.
    /// The tree comes from this app's own explicit user picker.
    pub unsafe fn list_selected_document_tree_children(
        &self, context: NonNull<c_void>, tree: &SelectedDocumentTree, limits: DocumentTreeChildrenLimits,
    ) -> Result<DocumentTreeChildren, DocumentTreeChildrenError> {
        if !valid_limits(limits) { return Err(DocumentTreeChildrenError::InvalidLimits); }
        if self.android_api_level()? < 21 { return Err(DocumentTreeChildrenError::UnsupportedApi); }
        let context_class = self.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        // SAFETY: exact checked app Context and SDK resolver getter.
        let resolver = unsafe { object_no_args(self, context, &context_class, c"getContentResolver",
            c"()Landroid/content/ContentResolver;", "Context.getContentResolver") }?;
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let contract = self.find_class(c"android/provider/DocumentsContract")?;
        let strings = self.find_class(c"java/lang/String")?;
        let cursor = self.find_class(c"android/database/Cursor")?;
        let uri = parse_share_uri(self, tree.as_uri())?;
        let query = method_id(self, &resolver_class, c"query",
            c"(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            "ContentResolver.query tree children")?;
        let close = method_id(self, &cursor, c"close", c"()V", "Cursor.close tree children")?;
        let next = method_id(self, &cursor, c"moveToNext", c"()Z", "Cursor.moveToNext tree children")?;
        let index = method_id(self, &cursor, c"getColumnIndex", c"(Ljava/lang/String;)I", "Cursor child column")?;
        let kind = method_id(self, &cursor, c"getType", c"(I)I", "Cursor child field type")?;
        let get = method_id(self, &cursor, c"getString", c"(I)Ljava/lang/String;", "Cursor child field value")?;
        let table = self.ready_table()?;
        // SAFETY: typed JNI method table slots, all receiver/method signatures fixed.
        let (get_static, static_call, call, boolean, int, array, set, delete) = unsafe { (
            addr_of!((*table).get_static_method_id).read(), addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).call_object_method_a).read(), addr_of!((*table).call_boolean_method_a).read(),
            addr_of!((*table).call_int_method_a).read(), addr_of!((*table).new_object_array).read(),
            addr_of!((*table).set_object_array_element).read(), addr_of!((*table).delete_local_ref).read(),
        ) };
        let get_static = get_static.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let static_call = static_call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let array = array.ok_or(Error::MissingFunction("NewObjectArray"))?;
        let set = set.ok_or(Error::MissingFunction("SetObjectArrayElement"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let env = self.ptr.as_ptr();
        let obj = |object| JValue { object };
        let pending = || if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) };
        let platform = contract.0.ptr.as_ptr();
        // SAFETY: exact public static DocumentsContract methods and a
        // root URI validated when accepting the user picker response.
        let children = unsafe {
            let root_id = self.checked_pointer(get_static(env, platform,
                c"getTreeDocumentId".as_ptr(), c"(Landroid/net/Uri;)Ljava/lang/String;".as_ptr()), "getTreeDocumentId")?;
            let child_uri = self.checked_pointer(get_static(env, platform, c"buildChildDocumentsUriUsingTree".as_ptr(),
                c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;".as_ptr()), "buildChildDocumentsUriUsingTree")?;
            let id = self.owned_ref(static_call(env, platform, root_id.as_ptr(),
                [obj(uri.ptr.as_ptr())].as_ptr()), delete, "selected tree root ID")?;
            self.owned_ref(static_call(env, platform, child_uri.as_ptr(),
                [obj(uri.ptr.as_ptr()), obj(id.ptr.as_ptr())].as_ptr()), delete, "selected tree child URI")?
        };
        let keys = [new_key(self, COLUMNS[0])?, new_key(self, COLUMNS[1])?, new_key(self, COLUMNS[2])?];
        // SAFETY: three entries of the exact Java String type.
        let projection = self.owned_ref(unsafe {
            array(env, 3, strings.0.ptr.as_ptr(), ptr::null_mut())
        }, delete, "tree child projection")?;
        for (i, key) in keys.iter().enumerate() {
            unsafe { set(env, projection.ptr.as_ptr(), i as i32, key.ptr.as_ptr()) };
            pending()?;
        }
        let null = || obj(ptr::null_mut());
        let args = [obj(children.ptr.as_ptr()), obj(projection.ptr.as_ptr()), null(), null(), null()];
        // SAFETY: the resolver arguments are the exact SDK-generated
        // immediate-child URI, projection, and no selection/sort clause.
        let rows = self.owned_ref(unsafe { call(env, resolver.ptr.as_ptr(), query.as_ptr(), args.as_ptr()) },
            delete, "selected document tree cursor").map_err(|error| match error {
                Error::NullResult(_) => DocumentTreeChildrenError::NoCursor,
                error => error.into(),
            })?;
        let outcome = (|| {
            let mut indices = [-1; 3];
            for (slot, key) in indices.iter_mut().zip(&keys) {
                *slot = unsafe { int(env, rows.ptr.as_ptr(), index.as_ptr(), [obj(key.ptr.as_ptr())].as_ptr()) };
                pending()?;
                if *slot < 0 { return Err(DocumentTreeChildrenError::InvalidProviderRow); }
            }
            let mut entries = Vec::new();
            let mut remaining = limits.max_total_utf16_units;
            loop {
                let has_next = unsafe { boolean(env, rows.ptr.as_ptr(), next.as_ptr(), ptr::null()) } != 0;
                pending()?;
                if !has_next { return Ok(DocumentTreeChildren { entries, has_more: false }); }
                if entries.len() == limits.max_entries {
                    return Ok(DocumentTreeChildren { entries, has_more: true });
                }
                let mut read = |column: i32| -> Result<String, DocumentTreeChildrenError> {
                    let args = [JValue { int: column }];
                    let field = unsafe { int(env, rows.ptr.as_ptr(), kind.as_ptr(), args.as_ptr()) };
                    pending()?;
                    if field != 3 { return Err(DocumentTreeChildrenError::InvalidProviderRow); }
                    let value = self.owned_ref(unsafe { call(env, rows.ptr.as_ptr(), get.as_ptr(), args.as_ptr()) },
                        delete, "tree child String value").map_err(|error| match error {
                            Error::NullResult(_) => DocumentTreeChildrenError::InvalidProviderRow,
                            error => error.into(),
                        })?;
                    match copy_string_under_budget(value, remaining)? {
                        BoundedJavaString::Copied(value, units) => { remaining -= units; Ok(value) }
                        BoundedJavaString::OverBudget(_) => Err(DocumentTreeChildrenError::MetadataBudgetExceeded),
                    }
                };
                let [id, name, mime] = indices;
                let entry = DocumentTreeChild {
                    document_id: read(id)?,
                    display_name: read(name)?,
                    mime_type: read(mime)?,
                };
                if entry.document_id.is_empty() || !entry.mime_type.contains('/') {
                    return Err(DocumentTreeChildrenError::InvalidProviderRow);
                }
                entries.push(entry);
            }
        })();
        // SAFETY: same live cursor; preserve any primary Java throwable.
        let cleanup = unsafe { self.finish_void_preserving_exception(rows.ptr, close) };
        cleanup?;
        outcome
    }
}

#[cfg(test)]
#[test]
fn document_tree_listing_limits_are_explicit_and_bounded() {
    assert!(valid_limits(DocumentTreeChildrenLimits { max_entries: 64, max_total_utf16_units: 16_384 }));
    for (max_entries, max_total_utf16_units) in [(0, 8), (65, 8), (1, 0), (1, 16_385)] {
        assert!(!valid_limits(DocumentTreeChildrenLimits { max_entries, max_total_utf16_units }));
    }
}
