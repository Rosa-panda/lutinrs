//! Read provider-reported metadata for an app's selected document.
use super::{document_grants::document_resolver_uri, SelectedDocument};
use super::super::{calls::{copy_string_bounded, copy_string_under_budget, method_id, BoundedJavaString}, intent::new_key};
use super::super::super::{Env, Error, JValue};
use core::{ffi::c_void, ptr::{self, addr_of, NonNull}};

/// Advisory metadata, not a limit and not proof that the provider is seekable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectedDocumentSize {
    /// No provider cursor or no row was returned.
    Unavailable,
    /// The row omitted the size or reported a SQL NULL.
    Unknown,
    Known(u64),
}

/// Advisory metadata from one selected provider row. Names are display
/// text, not safe path components. Missing/null fields remain None.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedDocumentMetadata {
    pub display_name: Option<String>,
    pub size_bytes: Option<u64>,
}

/// One field from a selected provider row, without truncation or fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectedDocumentName {
    NotReported,
    DisplayText(String),
    OverBudget { utf16_units: usize },
}

/// One selected row. An oversized display name does not discard its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedDocumentMetadataFields {
    pub display_name: SelectedDocumentName,
    pub size_bytes: Option<u64>,
}

impl Env<'_> {
    /// Read the provider's advisory concrete MIME type without a cursor,
    /// content open, URI-derived guess, or grant change. Null is unknown.
    /// Malformed or wildcard replies are rejected. Call off the UI thread:
    /// the provider can block and its answer is not proof of the format.
    ///
    /// # Safety
    /// Context is live and app-owned. Selection came from the app's own
    /// picker result or its verified persisted READ records.
    pub unsafe fn selected_document_mime_type(
        &self,
        context: NonNull<c_void>,
        selection: &SelectedDocument,
    ) -> Result<Option<String>, Error> {
        let (resolver, uri) = unsafe { document_resolver_uri(self, context, selection.as_uri())? };
        let class = self.find_class(c"android/content/ContentResolver")?;
        let get = method_id(
            self, &class, c"getType", c"(Landroid/net/Uri;)Ljava/lang/String;",
            "ContentResolver.getType selected document",
        )?;
        let table = self.ready_table()?;
        // SAFETY: exact JNI object-return and local-ref deletion slots.
        let (call, delete) = unsafe {
            (addr_of!((*table).call_object_method_a).read(), addr_of!((*table).delete_local_ref).read())
        };
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let args = [JValue { object: uri.ptr.as_ptr() }];
        // SAFETY: live resolver, its exact getter and the app's selected URI.
        let raw = unsafe { call(self.ptr.as_ptr(), resolver.ptr.as_ptr(), get.as_ptr(), args.as_ptr()) };
        let text = match self.owned_ref(raw, delete, "selected document MIME type") {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let (mime, _) = copy_string_bounded(text, 256)?;
        if !super::mime_filter(&mime) || mime.contains('*') {
            return Err(Error::InvalidDocumentDescriptor);
        }
        Ok(Some(mime))
    }

    /// Query only OpenableColumns.SIZE for one selected URI, without opening
    /// document contents. The provider may block or change; call off the UI
    /// thread. Zero is a real size and null is not converted to zero.
    ///
    /// # Safety
    /// Context is live and app-owned. Selection came from the app's own
    /// outstanding picker result or its verified persisted READ records.
    pub unsafe fn selected_document_size(
        &self,
        context: NonNull<c_void>,
        selection: &SelectedDocument,
    ) -> Result<SelectedDocumentSize, Error> {
        Ok(match unsafe { self.selected_document_metadata_impl(context, selection, None, false) }? {
            None => SelectedDocumentSize::Unavailable,
            Some(row) => row.size_bytes.map_or(SelectedDocumentSize::Unknown, SelectedDocumentSize::Known),
        })
    }

    /// Query OpenableColumns.DISPLAY_NAME and SIZE for one selected URI.
    /// None means no cursor or row. No URI-derived name, descriptor open
    /// or permission persistence. A name is bounded before copying by the
    /// smaller of the caller's UTF-16 budget and 4096 units. Wrong field
    /// types, malformed Unicode or multiple rows are errors.
    ///
    /// # Safety
    /// Same app Context and picker selection as selected_document_size.
    pub unsafe fn selected_document_metadata(
        &self, context: NonNull<c_void>, selection: &SelectedDocument, max_name_utf16_units: usize,
    ) -> Result<Option<SelectedDocumentMetadata>, Error> {
        let row = unsafe {
            self.selected_document_metadata_impl(
                context, selection, Some(max_name_utf16_units.min(4096)), false,
            )
        }?;
        row.map(|fields| {
            let display_name = match fields.display_name {
                SelectedDocumentName::NotReported => None,
                SelectedDocumentName::DisplayText(value) => Some(value),
                SelectedDocumentName::OverBudget { .. } => return Err(Error::StringTooLong),
            };
            Ok(SelectedDocumentMetadata { display_name, size_bytes: fields.size_bytes })
        }).transpose()
    }

    /// Read the same two metadata columns in one provider query, but retain
    /// the independent size if the display name exceeds the copy budget.
    /// The name is neither copied nor truncated in Rust in that case.
    /// Missing/NULL is distinct from an omitted oversized name. Wrong
    /// types, in-budget invalid UTF-16 and multiple rows still fail.
    /// No content open or permission mutation. Call off the UI thread.
    ///
    /// # Safety
    /// Same live app Context and user-selected URI as selected_document_size.
    pub unsafe fn selected_document_metadata_fields(
        &self, context: NonNull<c_void>, selection: &SelectedDocument, max_name_utf16_units: usize,
    ) -> Result<Option<SelectedDocumentMetadataFields>, Error> {
        unsafe {
            self.selected_document_metadata_impl(
                context, selection, Some(max_name_utf16_units.min(4096)), true,
            )
        }
    }

    unsafe fn selected_document_metadata_impl(
        &self, context: NonNull<c_void>, selection: &SelectedDocument, name_budget: Option<usize>,
        retain_size_on_oversize: bool,
    ) -> Result<Option<SelectedDocumentMetadataFields>, Error> {
        let (resolver, uri) = unsafe { document_resolver_uri(self, context, selection.as_uri())? };
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let string_class = self.find_class(c"java/lang/String")?;
        let cursor = self.find_class(c"android/database/Cursor")?;
        let query = method_id(
            self, &resolver_class, c"query",
            c"(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            "ContentResolver.query selected metadata",
        )?;
        // Prepare closing and all reads before acquiring the cursor.
        let close = method_id(self, &cursor, c"close", c"()V", "Cursor.close")?;
        let first = method_id(self, &cursor, c"moveToFirst", c"()Z", "Cursor.moveToFirst")?;
        let next = method_id(self, &cursor, c"moveToNext", c"()Z", "Cursor.moveToNext")?;
        let column = method_id(self, &cursor, c"getColumnIndex", c"(Ljava/lang/String;)I", "Cursor metadata column")?;
        let field_type = method_id(self, &cursor, c"getType", c"(I)I", "Cursor field type")?;
        let long = method_id(self, &cursor, c"getLong", c"(I)J", "Cursor 64-bit size")?;
        let size = new_key(self, "_size")?;
        let name = name_budget.map(|budget| {
            let key = new_key(self, "_display_name")?;
            let getter = method_id(self, &cursor, c"getString", c"(I)Ljava/lang/String;", "Cursor display name")?;
            let table = self.ready_table()?;
            // SAFETY: exact JNI SetObjectArrayElement slot.
            let set = unsafe { addr_of!((*table).set_object_array_element).read() }
                .ok_or(Error::MissingFunction("SetObjectArrayElement"))?;
            Ok::<_, Error>((budget, key, getter, set))
        }).transpose()?;
        let table = self.ready_table()?;
        let (array, call, boolean, int, wide, delete) = unsafe {
            (
                addr_of!((*table).new_object_array).read(),
                addr_of!((*table).call_object_method_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).call_int_method_a).read(),
                addr_of!((*table).call_long_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let array = array.ok_or(Error::MissingFunction("NewObjectArray"))?;
        let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
        let boolean = boolean.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let int = int.ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let wide = wide.ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let projection = self.owned_ref(
            unsafe { array(self.ptr.as_ptr(), if name.is_some() { 2 } else { 1 },
                string_class.0.ptr.as_ptr(), size.ptr.as_ptr()) },
            delete, "selected metadata projection",
        )?;
        if let Some((_, key, _, set)) = name.as_ref() {
            // SAFETY: slot 1 exists in the two-element String array.
            unsafe { set(self.ptr.as_ptr(), projection.ptr.as_ptr(), 1, key.ptr.as_ptr()) };
            if self.exception_pending()? { return Err(Error::PendingException); }
        }
        let args = [
            JValue { object: uri.ptr.as_ptr() },
            JValue { object: projection.ptr.as_ptr() },
            JValue { object: ptr::null_mut() },
            JValue { object: ptr::null_mut() },
            JValue { object: ptr::null_mut() },
        ];
        let rows = match self.owned_ref(
            unsafe { call(self.ptr.as_ptr(), resolver.ptr.as_ptr(), query.as_ptr(), args.as_ptr()) },
            delete, "selected metadata cursor",
        ) {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };

        let outcome = (|| {
            let pending = || -> Result<(), Error> {
                if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) }
            };
            let has_row = unsafe { boolean(self.ptr.as_ptr(), rows.ptr.as_ptr(), first.as_ptr(), ptr::null()) };
            pending()?;
            if has_row == 0 {
                return Ok(None);
            }
            let by_name = [JValue { object: size.ptr.as_ptr() }];
            let index = unsafe { int(self.ptr.as_ptr(), rows.ptr.as_ptr(), column.as_ptr(), by_name.as_ptr()) };
            pending()?;
            let value = if index < 0 {
                None
            } else {
                let at = [JValue { int: index }];
                let kind = unsafe { int(self.ptr.as_ptr(), rows.ptr.as_ptr(), field_type.as_ptr(), at.as_ptr()) };
                pending()?;
                match kind {
                    0 => None, // Cursor.FIELD_TYPE_NULL
                    1 => {
                        let length = unsafe { wide(self.ptr.as_ptr(), rows.ptr.as_ptr(), long.as_ptr(), at.as_ptr()) };
                        pending()?;
                        Some(u64::try_from(length)
                            .map_err(|_| Error::InvalidDocumentDescriptor)?)
                    }
                    _ => return Err(Error::InvalidDocumentDescriptor),
                }
            };
            let display_name = match name.as_ref() {
                Some((budget, key, getter, _)) => {
                    let column_arg = [JValue { object: key.ptr.as_ptr() }];
                    let index = unsafe { int(self.ptr.as_ptr(), rows.ptr.as_ptr(), column.as_ptr(), column_arg.as_ptr()) };
                    pending()?;
                    if index < 0 {
                        SelectedDocumentName::NotReported
                    } else {
                        let at = [JValue { int: index }];
                        let kind = unsafe { int(self.ptr.as_ptr(), rows.ptr.as_ptr(), field_type.as_ptr(), at.as_ptr()) };
                        pending()?;
                        match kind {
                            0 => SelectedDocumentName::NotReported,
                            3 => { // Cursor.FIELD_TYPE_STRING
                                let raw = unsafe { call(self.ptr.as_ptr(), rows.ptr.as_ptr(), getter.as_ptr(), at.as_ptr()) };
                                let text = self.owned_ref(raw, delete, "Cursor display name").map_err(|error| {
                                    if matches!(error, Error::NullResult(_)) { Error::InvalidDocumentDescriptor } else { error }
                                })?;
                                match copy_string_under_budget(text, *budget)? {
                                    BoundedJavaString::Copied(value, _) => SelectedDocumentName::DisplayText(value),
                                    BoundedJavaString::OverBudget(utf16_units) if retain_size_on_oversize =>
                                        SelectedDocumentName::OverBudget { utf16_units },
                                    BoundedJavaString::OverBudget(_) => return Err(Error::StringTooLong),
                                }
                            }
                            _ => return Err(Error::InvalidDocumentDescriptor),
                        }
                    }
                }
                None => SelectedDocumentName::NotReported,
            };
            let another = unsafe { boolean(self.ptr.as_ptr(), rows.ptr.as_ptr(), next.as_ptr(), ptr::null()) };
            pending()?;
            if another != 0 {
                return Err(Error::InvalidDocumentDescriptor);
            }
            Ok(Some(SelectedDocumentMetadataFields { display_name, size_bytes: value }))
        })();
        // Never perform an ordinary JNI call while an exception is pending.
        // Close with the original throwable restored if both read and close fail.
        let cleanup = unsafe { self.finish_void_preserving_exception(rows.ptr, close) };
        cleanup?;
        outcome
    }
}
