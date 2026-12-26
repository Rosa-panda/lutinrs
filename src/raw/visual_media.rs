//! Bounded ID pages for the app's ordinary MediaStore visibility.
use super::super::{Env, Error, JValue};
use super::{
    calls::{method_id, object_no_args},
    intent::new_key,
    share_provider::parse_share_uri,
};
use core::{
    ffi::c_void,
    ptr::{self, addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualMediaCollection {
    Images,
    Videos,
}

impl VisualMediaCollection {
    fn primary_uri(self) -> &'static str {
        match self {
            Self::Images => "content://media/external_primary/images/media",
            Self::Videos => "content://media/external_primary/video/media",
        }
    }
}

/// Continue within the same collection before the last ID of the prior page.
/// Does not carry or retain Android access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualMediaContinuation {
    collection: VisualMediaCollection,
    before: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct VisibleVisualMediaPage {
    collection: VisualMediaCollection,
    ids: Vec<i64>,
    continuation: Option<VisualMediaContinuation>,
}

impl VisibleVisualMediaPage {
    pub fn ids(&self) -> &[i64] {
        &self.ids
    }

    pub fn continuation(&self) -> Option<VisualMediaContinuation> {
        self.continuation
    }

    /// Reference an emitted row, never the lookahead or an arbitrary ID.
    pub fn entry(&self, index: usize) -> Option<ListedVisualMedia<'_>> {
        self.ids.get(index).map(|id| ListedVisualMedia {
            collection: self.collection,
            id,
        })
    }
}

/// A row from a live visibility query. It carries no Android grant and
/// does not pin the file, its contents or even its continued existence.
#[derive(Debug)]
pub struct ListedVisualMedia<'page> {
    collection: VisualMediaCollection,
    id: &'page i64,
}

impl ListedVisualMedia<'_> {
    pub fn id(&self) -> i64 {
        *self.id
    }

    pub fn collection(&self) -> VisualMediaCollection {
        self.collection
    }

    #[cfg(any(
        target_os = "android",
        all(test, target_os = "linux", target_env = "gnu")
    ))]
    pub(super) fn primary_item_uri(&self) -> String {
        format!("{}/{}", self.collection.primary_uri(), self.id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibleVisualMediaError {
    Bridge(Error),
    UnsupportedApi(i32),
    InvalidPageSize,
    WrongCollection,
    NoCursor,
    InvalidIdColumn,
    InvalidIdOrder,
}

impl From<Error> for VisibleVisualMediaError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl core::fmt::Display for VisibleVisualMediaError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for VisibleVisualMediaError {}

fn read_page(
    collection: VisualMediaCollection,
    before: Option<i64>,
    page_size: u8,
    mut next_id: impl FnMut() -> Result<Option<i64>, VisibleVisualMediaError>,
) -> Result<VisibleVisualMediaPage, VisibleVisualMediaError> {
    let mut ids = Vec::new();
    let mut previous = before;
    while let Some(id) = next_id()? {
        if id <= 0 || previous.is_some_and(|last| id >= last) {
            return Err(VisibleVisualMediaError::InvalidIdOrder);
        }
        if ids.len() == usize::from(page_size) {
            return Ok(VisibleVisualMediaPage {
                collection,
                ids,
                continuation: previous.map(|before| VisualMediaContinuation { collection, before }),
            });
        }
        ids.push(id);
        previous = Some(id);
    }
    Ok(VisibleVisualMediaPage {
        collection,
        ids,
        continuation: None,
    })
}

impl Env<'_> {
    /// Read 1–64 IDs in descending order from one primary external MediaStore
    /// collection on Android 10+. Each call makes a fresh query, using the
    /// previous page's exclusive ID bound rather than an offset, and reads at
    /// most one extra row to distinguish an exhausted page. It is not a
    /// snapshot across pages; restart after a permission or catalogue change.
    ///
    /// Call on a worker. It queries only IDs, does not request permissions,
    /// include pending/trashed rows explicitly, open files, or use the
    /// latest-selection-only option. An ID does not guarantee future access.
    ///
    /// # Safety
    /// Supply this app's live Context reference, valid in this JNI frame.
    pub unsafe fn visible_visual_media_page(
        &self,
        context: NonNull<c_void>,
        collection: VisualMediaCollection,
        continuation: Option<VisualMediaContinuation>,
        page_size: u8,
    ) -> Result<VisibleVisualMediaPage, VisibleVisualMediaError> {
        if !(1..=64).contains(&page_size) {
            return Err(VisibleVisualMediaError::InvalidPageSize);
        }
        if continuation.is_some_and(|cursor| cursor.collection != collection) {
            return Err(VisibleVisualMediaError::WrongCollection);
        }
        let api = self.android_api_level()?;
        if api < 29 {
            return Err(VisibleVisualMediaError::UnsupportedApi(api));
        }
        let before = continuation.map(|cursor| cursor.before);
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller guarantees the reference is live on this JNI thread.
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        // SAFETY: checked Context and exact SDK getter.
        let resolver = unsafe {
            object_no_args(
                self,
                context,
                &context_class,
                c"getContentResolver",
                c"()Landroid/content/ContentResolver;",
                "Context.getContentResolver",
            )?
        };
        let uri = parse_share_uri(self, collection.primary_uri())?;
        let strings = self.find_class(c"java/lang/String")?;
        let bundle = self.find_class(c"android/os/Bundle")?;
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let cursor = self.find_class(c"android/database/Cursor")?;
        let method = |class, name, sig, op| method_id(self, class, name, sig, op);
        let ctor = method(&bundle, c"<init>", c"()V", "Bundle constructor")?;
        let put_int = method(
            &bundle,
            c"putInt",
            c"(Ljava/lang/String;I)V",
            "Bundle.putInt",
        )?;
        let put_string = method(
            &bundle,
            c"putString",
            c"(Ljava/lang/String;Ljava/lang/String;)V",
            "Bundle.putString",
        )?;
        let put_array = method(
            &bundle,
            c"putStringArray",
            c"(Ljava/lang/String;[Ljava/lang/String;)V",
            "Bundle.putStringArray",
        )?;
        let query = method(&resolver_class, c"query",
            c"(Landroid/net/Uri;[Ljava/lang/String;Landroid/os/Bundle;Landroid/os/CancellationSignal;)Landroid/database/Cursor;",
            "ContentResolver.query media IDs")?;
        let close = method(&cursor, c"close", c"()V", "Cursor.close media IDs")?;
        let next = method(
            &cursor,
            c"moveToNext",
            c"()Z",
            "Cursor.moveToNext media IDs",
        )?;
        let column = method(
            &cursor,
            c"getColumnIndex",
            c"(Ljava/lang/String;)I",
            "Cursor ID column",
        )?;
        let kind = method(&cursor, c"getType", c"(I)I", "Cursor ID type")?;
        let long = method(&cursor, c"getLong", c"(I)J", "Cursor ID value")?;

        let table = self.ready_table()?;
        macro_rules! slot {
            ($name:ident, $jni:literal) => {
                // SAFETY: read the exact, typed JNI slot for this attached Env.
                unsafe { addr_of!((*table).$name).read() }.ok_or(Error::MissingFunction($jni))?
            };
        }
        let array = slot!(new_object_array, "NewObjectArray");
        let construct = slot!(new_object_a, "NewObjectA");
        let delete = slot!(delete_local_ref, "DeleteLocalRef");
        let call = slot!(call_object_method_a, "CallObjectMethodA");
        let call_void = slot!(call_void_method_a, "CallVoidMethodA");
        let call_bool = slot!(call_boolean_method_a, "CallBooleanMethodA");
        let call_int = slot!(call_int_method_a, "CallIntMethodA");
        let call_long = slot!(call_long_method_a, "CallLongMethodA");
        let thread = self.ptr.as_ptr();
        let pending = || {
            if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(())
            }
        };
        let obj = |object| JValue { object };
        let id_key = new_key(self, "_id")?;
        // SAFETY: one String for both projection and sort; Bundle's no-arg constructor.
        let projection = self.owned_ref(
            unsafe { array(thread, 1, strings.0.ptr.as_ptr(), id_key.ptr.as_ptr()) },
            delete,
            "media ID projection",
        )?;
        let args = self.owned_ref(
            unsafe { construct(thread, bundle.0.ptr.as_ptr(), ctor.as_ptr(), ptr::null()) },
            delete,
            "media ID query Bundle",
        )?;
        let put = |key, method: NonNull<c_void>, value| {
            let key = new_key(self, key)?;
            // SAFETY: live Bundle, literal key and method-specific second argument.
            unsafe {
                call_void(
                    thread,
                    args.ptr.as_ptr(),
                    method.as_ptr(),
                    [obj(key.ptr.as_ptr()), value].as_ptr(),
                )
            };
            pending()
        };
        put(
            "android:query-arg-sort-columns",
            put_array,
            obj(projection.ptr.as_ptr()),
        )?;
        put(
            "android:query-arg-sort-direction",
            put_int,
            JValue { int: 1 },
        )?; // DESCENDING
        put(
            "android:query-arg-limit",
            put_int,
            JValue {
                int: i32::from(page_size) + 1,
            },
        )?;
        if let Some(before) = before {
            let selection = new_key(self, "_id < ?")?;
            put(
                "android:query-arg-sql-selection",
                put_string,
                obj(selection.ptr.as_ptr()),
            )?;
            let bound = new_key(self, &before.to_string())?;
            // SAFETY: a one-element String array for the bound parameter.
            let values = self.owned_ref(
                unsafe { array(thread, 1, strings.0.ptr.as_ptr(), bound.ptr.as_ptr()) },
                delete,
                "media ID selection arguments",
            )?;
            put(
                "android:query-arg-sql-selection-args",
                put_array,
                obj(values.ptr.as_ptr()),
            )?;
        }

        // SAFETY: SDK query overload with exact URI, String[], Bundle and null signal.
        let query_args = [
            obj(uri.ptr.as_ptr()),
            obj(projection.ptr.as_ptr()),
            obj(args.ptr.as_ptr()),
            obj(ptr::null_mut()),
        ];
        let raw = unsafe {
            call(
                thread,
                resolver.ptr.as_ptr(),
                query.as_ptr(),
                query_args.as_ptr(),
            )
        };
        let rows = self
            .owned_ref(raw, delete, "media ID cursor")
            .map_err(|error| match error {
                Error::NullResult(_) => VisibleVisualMediaError::NoCursor,
                error => error.into(),
            })?;
        let outcome = (|| {
            let row = rows.ptr.as_ptr();
            // SAFETY: all calls below target this live Cursor with exact SDK signatures.
            let index = unsafe {
                call_int(
                    thread,
                    row,
                    column.as_ptr(),
                    [obj(id_key.ptr.as_ptr())].as_ptr(),
                )
            };
            pending()?;
            if index < 0 {
                return Err(VisibleVisualMediaError::InvalidIdColumn);
            }
            let at = [JValue { int: index }];
            read_page(collection, before, page_size, || {
                let more = unsafe { call_bool(thread, row, next.as_ptr(), ptr::null()) };
                pending()?;
                if more == 0 {
                    return Ok(None);
                }
                let field = unsafe { call_int(thread, row, kind.as_ptr(), at.as_ptr()) };
                pending()?;
                if field != 1 {
                    // Cursor.FIELD_TYPE_INTEGER, no implicit conversion
                    return Err(VisibleVisualMediaError::InvalidIdColumn);
                }
                let id = unsafe { call_long(thread, row, long.as_ptr(), at.as_ptr()) };
                pending()?;
                Ok(Some(id))
            })
        })();
        // SAFETY: close exactly once and preserve any original provider throwable.
        unsafe { self.finish_void_preserving_exception(rows.ptr, close) }?;
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_one_lookahead_and_continues_before_last_emitted_id() {
        let mut source = [9, 7, 4, 1].into_iter();
        let page = read_page(VisualMediaCollection::Images, None, 2, || Ok(source.next())).unwrap();
        assert_eq!(page.ids(), &[9, 7]);
        assert_eq!(page.entry(0).unwrap().id(), 9);
        assert_eq!(
            page.entry(1).unwrap().collection(),
            VisualMediaCollection::Images
        );
        assert!(page.entry(2).is_none(), "lookahead cannot be opened");
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        assert_eq!(
            page.entry(1).unwrap().primary_item_uri(),
            "content://media/external_primary/images/media/7",
        );
        assert_eq!(page.continuation().unwrap().before, 7);
        assert_eq!(source.next(), Some(1));
        let mut next = [4, 1].into_iter();
        let page = read_page(
            VisualMediaCollection::Images,
            Some(7),
            2,
            || Ok(next.next()),
        )
        .unwrap();
        assert_eq!(page.ids(), &[4, 1]);
        assert_eq!(page.continuation(), None);
    }

    #[test]
    fn rejects_invalid_or_non_descending_ids_even_in_lookahead() {
        for values in [[6, 6], [6, 7], [6, 0], [8, 1]] {
            let mut ids = values.into_iter();
            assert_eq!(
                read_page(VisualMediaCollection::Videos, Some(8), 1, || Ok(ids.next())),
                Err(VisibleVisualMediaError::InvalidIdOrder)
            );
        }
    }
}
