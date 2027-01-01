//! Bounded metadata for the immediate children of an explicitly selected root.
use super::super::{Env, Error, JValue};
use super::{calls::{BoundedJavaString, copy_string_under_budget_with_scratch, method_id, object_no_args},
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
pub struct DocumentTreeChildren<'tree> {
    tree: &'tree SelectedDocumentTree,
    entries: Vec<DocumentTreeChild>,
    /// One extra cursor row existed. No metadata was read from that row.
    pub has_more: bool,
    /// Rows the provider returned with unusable metadata (missing or
    /// non-String values, empty document ID, MIME type without '/'). They
    /// are left out of `entries` but still count toward `max_entries`, so
    /// one call does bounded work however many bad rows a provider sends.
    pub skipped_rows: usize,
    /// The listing was read completely but `Cursor.close()` then threw.
    /// That Java exception was cleared; the entries are still valid.
    pub close_failed: bool,
}

impl DocumentTreeChildren<'_> {
    pub fn entries(&self) -> &[DocumentTreeChild] { &self.entries }

    /// Borrow a verified row from this listing, not a caller-supplied ID.
    /// A directory is never returned as a readable file.
    pub fn file(&self, index: usize) -> Option<ListedDocumentTreeFile<'_>> {
        let row = self.entries.get(index)?;
        if row.is_directory() { return None; }
        Some(ListedDocumentTreeFile { tree: self.tree, row })
    }
}

/// A file row tied to the exact tree and metadata snapshot that listed it.
/// This token does not retain a provider, descriptor, or permission.
pub struct ListedDocumentTreeFile<'listing> {
    tree: &'listing SelectedDocumentTree,
    row: &'listing DocumentTreeChild,
}

impl ListedDocumentTreeFile<'_> {
    pub fn metadata(&self) -> &DocumentTreeChild { self.row }

    pub fn tree(&self) -> &SelectedDocumentTree { self.tree }

    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    pub(super) fn resolver_uri<'env, 'thread>(
        &self, env: &'env Env<'thread>,
    ) -> Result<super::super::OwnedRef<'env, 'thread>, Error> {
        let root = parse_share_uri(env, self.tree.as_uri())?;
        let id = new_key(env, &self.row.document_id)?;
        let contract = env.find_class(c"android/provider/DocumentsContract")?;
        let table = env.ready_table()?;
        // SAFETY: JNI slots and SDK static method signature match.
        let (lookup, call, delete) = unsafe {
            (addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read())
        };
        let lookup = lookup.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let class = contract.0.ptr.as_ptr();
        let thread = env.ptr.as_ptr();
        // SAFETY: literal class method/signature, two live local references.
        let method = env.checked_pointer(unsafe {
            lookup(thread, class, c"buildDocumentUriUsingTree".as_ptr(),
                c"(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;".as_ptr())
        }, "buildDocumentUriUsingTree")?;
        let args = [JValue { object: root.ptr.as_ptr() }, JValue { object: id.ptr.as_ptr() }];
        let value = unsafe { call(thread, class, method.as_ptr(), args.as_ptr()) };
        env.owned_ref(value, delete, "listed tree child URI")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentTreeChildrenError {
    Bridge(Error),
    InvalidLimits,
    NoCursor,
    QuerySignalAlreadyUsed,
    InvalidProviderRow,
    MetadataBudgetExceeded,
}

impl From<Error> for DocumentTreeChildrenError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for DocumentTreeChildrenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => core::fmt::Display::fmt(error, f),
            Self::InvalidLimits => f.write_str("Pass a child count limit and metadata byte limit greater than zero"),
            Self::NoCursor => f.write_str("The document provider returned no cursor; check the tree URI is still granted and retry"),
            Self::QuerySignalAlreadyUsed => f.write_str("This cancellation signal was already used by another query; pass a new one"),
            Self::InvalidProviderRow => f.write_str("The document provider returned a row without the required columns; skip this provider"),
            Self::MetadataBudgetExceeded => f.write_str("The children's names and MIME types exceed the metadata byte limit; raise the limit or list fewer children"),
        }
    }
}
impl std::error::Error for DocumentTreeChildrenError {}

/// Result of requesting cancellation of the resolver query, not of cursor reads.
#[cfg(target_os = "android")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentTreeQueryCancelRequest { Requested, QueryFinished }

/// One app-owned signal for a single resolver query. A control thread may
/// request cancellation; Android providers decide whether to cooperate.
#[cfg(target_os = "android")]
pub struct DocumentTreeQueryCancellation<'owner, 'vm>(
    super::DocumentOpenCancellation<'owner, 'vm>,
);

#[cfg(target_os = "android")]
impl<'owner, 'vm> DocumentTreeQueryCancellation<'owner, 'vm> {
    pub fn new(env: &Env<'_>, vm: &'owner super::super::Vm<'vm>) -> Result<Self, Error> {
        Ok(Self(super::DocumentOpenCancellation::new(env, vm)?))
    }

    /// May make a blocking Binder call. Do not call on the UI thread.
    /// A requested cancellation can lose the race to query completion.
    pub fn request_cancel(&self) -> Result<DocumentTreeQueryCancelRequest, Error> {
        use super::DocumentOpenCancelRequest;
        Ok(match self.0.request_cancel()? {
            DocumentOpenCancelRequest::Requested => DocumentTreeQueryCancelRequest::Requested,
            DocumentOpenCancelRequest::OpenFinished => DocumentTreeQueryCancelRequest::QueryFinished,
        })
    }
}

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
    /// consumes. A row with unusable metadata is skipped and counted in
    /// `skipped_rows`; a missing column or an over-budget row returns no
    /// partial result.
    ///
    /// # Safety
    /// Context must be the app's live Context in this attached JNI frame.
    /// The tree comes from this app's own explicit user picker.
    pub unsafe fn list_selected_document_tree_children<'tree>(
        &self, context: NonNull<c_void>, tree: &'tree SelectedDocumentTree, limits: DocumentTreeChildrenLimits,
    ) -> Result<DocumentTreeChildren<'tree>, DocumentTreeChildrenError> {
        // SAFETY: forwarded Context and tree contract.
        unsafe {
            self.list_tree_children_impl(context, tree, limits, |query| Ok(query(ptr::null_mut())))
        }
    }

    /// Like list_selected_document_tree_children, with a fresh single-use
    /// cancellation signal for ContentResolver.query. Android's Java
    /// exception remains pending. This does not cancel reads of a cursor
    /// after the resolver returns it.
    ///
    /// # Safety
    /// Same live app Context and explicit picker selection as the ordinary query.
    #[cfg(target_os = "android")]
    pub unsafe fn list_selected_document_tree_children_cancellable<'tree>(
        &self, context: NonNull<c_void>, tree: &'tree SelectedDocumentTree, limits: DocumentTreeChildrenLimits,
        cancellation: &DocumentTreeQueryCancellation<'_, '_>,
    ) -> Result<DocumentTreeChildren<'tree>, DocumentTreeChildrenError> {
        // SAFETY: forwarded Context/tree contract; signal is local to this VM.
        unsafe {
            self.list_tree_children_impl(context, tree, limits, |query| {
                cancellation.0.with_open_signal(self, DocumentTreeChildrenError::QuerySignalAlreadyUsed,
                    |signal| Ok(query(signal.as_raw())))
            })
        }
    }

    unsafe fn list_tree_children_impl<'tree>(
        &self, context: NonNull<c_void>, tree: &'tree SelectedDocumentTree, limits: DocumentTreeChildrenLimits,
        launch: impl FnOnce(&mut dyn FnMut(*mut c_void) -> *mut c_void) -> Result<*mut c_void, DocumentTreeChildrenError>,
    ) -> Result<DocumentTreeChildren<'tree>, DocumentTreeChildrenError> {
        if !valid_limits(limits) { return Err(DocumentTreeChildrenError::InvalidLimits); }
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
            c"(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;Landroid/os/CancellationSignal;)Landroid/database/Cursor;",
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
        let raw_rows = launch(&mut |signal| {
            let args = [obj(children.ptr.as_ptr()), obj(projection.ptr.as_ptr()), null(), null(), null(), obj(signal)];
            // SAFETY: the SDK-generated immediate-child URI, projection,
            // null selection/sort, and nullable app-owned signal match the overload.
            unsafe { call(env, resolver.ptr.as_ptr(), query.as_ptr(), args.as_ptr()) }
        })?;
        let rows = self.owned_ref(raw_rows, delete, "selected document tree cursor").map_err(|error| match error {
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
            let mut skipped = 0;
            let mut remaining = limits.max_total_utf16_units;
            // One bounded temporary region for all strings in this cursor.
            let mut scratch = Vec::new();
            loop {
                let has_next = unsafe { boolean(env, rows.ptr.as_ptr(), next.as_ptr(), ptr::null()) } != 0;
                pending()?;
                let done = |entries, skipped_rows, has_more| Ok(DocumentTreeChildren {
                    tree, entries, has_more, skipped_rows, close_failed: false,
                });
                if !has_next { return done(entries, skipped, false); }
                if entries.len() + skipped == limits.max_entries {
                    return done(entries, skipped, true);
                }
                // Refund this row's budget if it turns out to be unusable.
                let row_budget = remaining;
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
                    match copy_string_under_budget_with_scratch(value, remaining, Some(&mut scratch))? {
                        BoundedJavaString::Copied(value, units) => { remaining -= units; Ok(value) }
                        BoundedJavaString::OverBudget(_) => Err(DocumentTreeChildrenError::MetadataBudgetExceeded),
                    }
                };
                let [id, name, mime] = indices;
                let entry = (|| Ok::<_, DocumentTreeChildrenError>(DocumentTreeChild {
                    document_id: read(id)?,
                    display_name: read(name)?,
                    mime_type: read(mime)?,
                }))();
                match entry {
                    Ok(entry) if !entry.document_id.is_empty() && entry.mime_type.contains('/') => {
                        entries.push(entry);
                    }
                    // One provider's bad row must not hide its other children.
                    Ok(_) | Err(DocumentTreeChildrenError::InvalidProviderRow) => {
                        remaining = row_budget;
                        skipped += 1;
                    }
                    Err(error) => return Err(error),
                }
            }
        })();
        // SAFETY: same live cursor; preserve any primary Java throwable.
        let cleanup = unsafe { self.finish_void_preserving_exception(rows.ptr, close) };
        match (outcome, cleanup) {
            (outcome, Ok(())) => outcome,
            // The rows were fully read with no exception pending, so this
            // exception came from close() alone: keep the finished listing.
            (Ok(mut listing), Err(Error::PendingException)) => {
                self.discard_pending_exception()?;
                listing.close_failed = true;
                Ok(listing)
            }
            (_, Err(error)) => Err(error.into()),
        }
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
