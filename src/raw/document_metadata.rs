//! Read one provider-reported size for an app's selected document.
use super::{document_grants::document_resolver_uri, SelectedDocument};
use super::super::{calls::method_id, intent::new_key};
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

impl Env<'_> {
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
        let (resolver, uri) = unsafe { document_resolver_uri(self, context, selection.as_uri())? };
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let string_class = self.find_class(c"java/lang/String")?;
        let cursor = self.find_class(c"android/database/Cursor")?;
        let query = method_id(
            self, &resolver_class, c"query",
            c"(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            "ContentResolver.query size",
        )?;
        // Prepare closing and all reads before acquiring the cursor.
        let close = method_id(self, &cursor, c"close", c"()V", "Cursor.close")?;
        let first = method_id(self, &cursor, c"moveToFirst", c"()Z", "Cursor.moveToFirst")?;
        let next = method_id(self, &cursor, c"moveToNext", c"()Z", "Cursor.moveToNext")?;
        let column = method_id(self, &cursor, c"getColumnIndex", c"(Ljava/lang/String;)I", "Cursor size column")?;
        let field_type = method_id(self, &cursor, c"getType", c"(I)I", "Cursor field type")?;
        let long = method_id(self, &cursor, c"getLong", c"(I)J", "Cursor 64-bit size")?;
        let size = new_key(self, "_size")?;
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
            unsafe { array(self.ptr.as_ptr(), 1, string_class.0.ptr.as_ptr(), size.ptr.as_ptr()) },
            delete, "size projection",
        )?;
        let args = [
            JValue { object: uri.ptr.as_ptr() },
            JValue { object: projection.ptr.as_ptr() },
            JValue { object: ptr::null_mut() },
            JValue { object: ptr::null_mut() },
            JValue { object: ptr::null_mut() },
        ];
        let rows = match self.owned_ref(
            unsafe { call(self.ptr.as_ptr(), resolver.ptr.as_ptr(), query.as_ptr(), args.as_ptr()) },
            delete, "document size cursor",
        ) {
            Ok(value) => value,
            Err(Error::NullResult(_)) => return Ok(SelectedDocumentSize::Unavailable),
            Err(error) => return Err(error),
        };

        let outcome = (|| {
            let pending = || -> Result<(), Error> {
                if self.exception_pending()? { Err(Error::PendingException) } else { Ok(()) }
            };
            let has_row = unsafe { boolean(self.ptr.as_ptr(), rows.ptr.as_ptr(), first.as_ptr(), ptr::null()) };
            pending()?;
            if has_row == 0 {
                return Ok(SelectedDocumentSize::Unavailable);
            }
            let by_name = [JValue { object: size.ptr.as_ptr() }];
            let index = unsafe { int(self.ptr.as_ptr(), rows.ptr.as_ptr(), column.as_ptr(), by_name.as_ptr()) };
            pending()?;
            let value = if index < 0 {
                SelectedDocumentSize::Unknown
            } else {
                let at = [JValue { int: index }];
                let kind = unsafe { int(self.ptr.as_ptr(), rows.ptr.as_ptr(), field_type.as_ptr(), at.as_ptr()) };
                pending()?;
                match kind {
                    0 => SelectedDocumentSize::Unknown, // Cursor.FIELD_TYPE_NULL
                    1 => {
                        let length = unsafe { wide(self.ptr.as_ptr(), rows.ptr.as_ptr(), long.as_ptr(), at.as_ptr()) };
                        pending()?;
                        SelectedDocumentSize::Known(u64::try_from(length)
                            .map_err(|_| Error::InvalidDocumentDescriptor)?)
                    }
                    _ => return Err(Error::InvalidDocumentDescriptor),
                }
            };
            let another = unsafe { boolean(self.ptr.as_ptr(), rows.ptr.as_ptr(), next.as_ptr(), ptr::null()) };
            pending()?;
            if another != 0 {
                return Err(Error::InvalidDocumentDescriptor);
            }
            Ok(value)
        })();
        // Never perform an ordinary JNI call while an exception is pending.
        // Close with the original throwable restored if both read and close fail.
        let cleanup = unsafe { self.finish_void_preserving_exception(rows.ptr, close) };
        cleanup?;
        outcome
    }
}
