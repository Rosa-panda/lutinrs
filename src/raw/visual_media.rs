//! Bounded ID pages for the app's ordinary MediaStore visibility.
use super::super::{Env, Error, JValue};
use super::{
    calls::{copy_string_bounded, method_id, object_no_args},
    intent::new_key,
    share_provider::parse_share_uri,
    PrimaryMediaStoreChange, PrimaryMediaStoreRevision,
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

    pub(super) fn primary_item_uri(&self) -> String {
        format!("{}/{}", self.collection.primary_uri(), self.id)
    }
}

/// Primary-volume generation bounds captured within the same MediaStore epoch.
/// Results cover visible rows whose latest recorded modification is in
/// `(lower, upper]`, not deleted rows or changes in app permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrimaryVisualMediaChangeWindow<'revision> {
    lower: u64,
    upper: &'revision PrimaryMediaStoreRevision,
}

impl<'revision> PrimaryVisualMediaChangeWindow<'revision> {
    /// Supply revisions from the same device, app user profile and volume.
    /// A version reset or generation regression requires a full refresh.
    pub fn new(
        previous: &PrimaryMediaStoreRevision,
        upper: &'revision PrimaryMediaStoreRevision,
    ) -> Result<Self, VisibleVisualMediaError> {
        if upper.change_since(previous) == PrimaryMediaStoreChange::Reset {
            return Err(VisibleVisualMediaError::ChangeWindowReset);
        }
        Ok(Self {
            lower: previous.generation(),
            upper,
        })
    }

    fn contains(self, generation: i64) -> bool {
        u64::try_from(generation).is_ok_and(|g| g > self.lower && g <= self.upper.generation())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrimaryVisualMediaChangeContinuation<'revision> {
    window: PrimaryVisualMediaChangeWindow<'revision>,
    cursor: VisualMediaContinuation,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PrimaryVisualMediaChangePage<'revision> {
    window: PrimaryVisualMediaChangeWindow<'revision>,
    page: VisibleVisualMediaPage,
}

impl<'revision> PrimaryVisualMediaChangePage<'revision> {
    pub fn ids(&self) -> &[i64] {
        self.page.ids()
    }

    pub fn entry(&self, index: usize) -> Option<ListedVisualMedia<'_>> {
        self.page.entry(index)
    }

    pub fn continuation(&self) -> Option<PrimaryVisualMediaChangeContinuation<'revision>> {
        self.page
            .continuation()
            .map(|cursor| PrimaryVisualMediaChangeContinuation {
                window: self.window,
                cursor,
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VisibleVisualMediaError {
    Bridge(Error),
    InvalidPageSize,
    WrongCollection,
    NoCursor,
    InvalidIdColumn,
    InvalidIdOrder,
    ChangeWindowReset,
    WrongChangeWindow,
    InvalidGenerationColumn,
    GenerationOutsideWindow,
}

impl From<Error> for VisibleVisualMediaError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl core::fmt::Display for VisibleVisualMediaError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => write!(formatter, "Check the app Context, current media access and any pending Java exception: {error}"),
            Self::InvalidPageSize => formatter.write_str("Request 1–64 media IDs per page"),
            Self::WrongCollection => formatter.write_str("Use a continuation from the same image or video collection"),
            Self::NoCursor => formatter.write_str("Check MediaStore availability and retry the query; a missing cursor is not an empty page"),
            Self::InvalidIdColumn => formatter.write_str("Discard the page; require a non-null integer _id for every MediaStore row"),
            Self::InvalidIdOrder => formatter.write_str("Restart paging; MediaStore IDs must be positive and strictly descending"),
            Self::ChangeWindowReset => formatter.write_str("Refresh the full catalogue and capture a new MediaStore revision"),
            Self::WrongChangeWindow => formatter.write_str("Use a continuation from the same change window or start with None"),
            Self::InvalidGenerationColumn => formatter.write_str("Discard the change page; require integer generation_modified values"),
            Self::GenerationOutsideWindow => formatter.write_str("Refresh the catalogue; a row fell outside the requested generation window"),
        }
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

// At most three decimal bind parameters. The ordinary one-parameter page
// keeps its existing allocation/JNI profile; no String array is built if unfiltered.
fn media_selection(
    before: Option<i64>,
    generations: Option<(u64, u64)>,
) -> Option<(&'static str, [u64; 3], usize)> {
    match (before, generations) {
        (None, None) => None,
        (Some(id), None) => Some(("_id < ?", [id as u64, 0, 0], 1)),
        (None, Some((lower, upper))) => Some((
            "generation_modified > ? AND generation_modified <= ?",
            [lower, upper, 0],
            2,
        )),
        (Some(id), Some((lower, upper))) => Some((
            "generation_modified > ? AND generation_modified <= ? AND _id < ?",
            [lower, upper, id as u64],
            3,
        )),
    }
}

impl Env<'_> {
    /// Read 1–64 IDs in descending order from one primary external MediaStore
    /// collection. Each call makes a fresh query, using the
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
        // SAFETY: same live Context; the cursor is bound to the collection.
        unsafe { self.query_live_media_ids(context, collection, continuation, page_size, None) }
    }

    /// Query one primary MediaStore collection for rows with
    /// a latest modification in a fixed generation window. Does not report
    /// deletions or additions/removals of permission; refresh the full visible
    /// listing after permission changes. An item updated beyond the upper
    /// bound while paging is observed in a later window, not this one.
    /// Check the database epoch around each page; this is not a transaction
    /// or a guarantee of one stable view across pages. Call on a worker.
    ///
    /// # Safety
    /// Context is live in this JNI frame and belongs to the same app and user
    /// profile as the supplied MediaStore observations.
    pub unsafe fn primary_visual_media_change_page<'revision>(
        &self,
        context: NonNull<c_void>,
        collection: VisualMediaCollection,
        window: PrimaryVisualMediaChangeWindow<'revision>,
        continuation: Option<PrimaryVisualMediaChangeContinuation<'revision>>,
        page_size: u8,
    ) -> Result<PrimaryVisualMediaChangePage<'revision>, VisibleVisualMediaError> {
        if !(1..=64).contains(&page_size) {
            return Err(VisibleVisualMediaError::InvalidPageSize);
        }
        if let Some(cursor) = continuation {
            if cursor.window != window {
                return Err(VisibleVisualMediaError::WrongChangeWindow);
            }
            if cursor.cursor.collection != collection {
                return Err(VisibleVisualMediaError::WrongCollection);
            }
        }
        // SAFETY: the caller supplied a live reference; the helper checks its type.
        let check = unsafe { self.primary_media_epoch_reader(context)? };
        let epoch = window.upper.version();
        if check()? != epoch {
            return Err(VisibleVisualMediaError::ChangeWindowReset);
        }
        if window.lower == window.upper.generation() {
            return Ok(PrimaryVisualMediaChangePage {
                window,
                page: VisibleVisualMediaPage {
                    collection,
                    ids: Vec::new(),
                    continuation: None,
                },
            });
        }
        // SAFETY: same valid Context, validated window and matching continuation.
        let page = unsafe {
            self.query_live_media_ids(
                context,
                collection,
                continuation.map(|c| c.cursor),
                page_size,
                Some(window),
            )?
        };
        if check()? != epoch {
            return Err(VisibleVisualMediaError::ChangeWindowReset);
        }
        Ok(PrimaryVisualMediaChangePage { window, page })
    }

    unsafe fn primary_media_epoch_reader<'capture>(
        &'capture self,
        context: NonNull<c_void>,
    ) -> Result<
        impl Fn() -> Result<String, VisibleVisualMediaError> + 'capture,
        VisibleVisualMediaError,
    > {
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller provides a valid reference on this JNI thread.
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        let store = self.find_class(c"android/provider/MediaStore")?;
        let table = self.ready_table()?;
        // SAFETY: typed JNI static method, object call and local deletion slots.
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
        let thread = self.ptr.as_ptr();
        // SAFETY: the one-argument SDK overload always refers to primary storage.
        let method = self.checked_pointer(
            unsafe {
                get(
                    thread,
                    store.0.ptr.as_ptr(),
                    c"getVersion".as_ptr(),
                    c"(Landroid/content/Context;)Ljava/lang/String;".as_ptr(),
                )
            },
            "MediaStore primary version",
        )?;
        Ok(move || {
            // SAFETY: the closure retains the class reference; caller's Context stays live.
            let raw = unsafe {
                call(
                    thread,
                    store.0.ptr.as_ptr(),
                    method.as_ptr(),
                    [JValue {
                        object: context.as_ptr(),
                    }]
                    .as_ptr(),
                )
            };
            let version = self.owned_ref(raw, delete, "MediaStore primary version")?;
            let (version, _) = copy_string_bounded(version, 1024)?;
            Ok(version)
        })
    }

    unsafe fn query_live_media_ids(
        &self,
        context: NonNull<c_void>,
        collection: VisualMediaCollection,
        continuation: Option<VisualMediaContinuation>,
        page_size: u8,
        window: Option<PrimaryVisualMediaChangeWindow<'_>>,
    ) -> Result<VisibleVisualMediaPage, VisibleVisualMediaError> {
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
        let changed_projection = if window.is_some() {
            let generation = new_key(self, "generation_modified")?;
            let set = slot!(set_object_array_element, "SetObjectArrayElement");
            // SAFETY: two Strings; initialize ID at both slots, then replace slot 1.
            let columns = self.owned_ref(
                unsafe { array(thread, 2, strings.0.ptr.as_ptr(), id_key.ptr.as_ptr()) },
                delete,
                "media generation projection",
            )?;
            unsafe { set(thread, columns.ptr.as_ptr(), 1, generation.ptr.as_ptr()) };
            pending()?;
            Some((generation, columns))
        } else {
            None
        };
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
        if let Some((selection, parameters, count)) =
            media_selection(before, window.map(|w| (w.lower, w.upper.generation())))
        {
            let selection = new_key(self, selection)?;
            put(
                "android:query-arg-sql-selection",
                put_string,
                obj(selection.ptr.as_ptr()),
            )?;
            let first = new_key(self, &parameters[0].to_string())?;
            // SAFETY: positive bounded count and one correctly typed initial String.
            let values = self.owned_ref(
                unsafe {
                    array(
                        thread,
                        count as i32,
                        strings.0.ptr.as_ptr(),
                        first.ptr.as_ptr(),
                    )
                },
                delete,
                "media ID selection arguments",
            )?;
            if count > 1 {
                let set = slot!(set_object_array_element, "SetObjectArrayElement");
                for (index, value) in parameters[..count].iter().enumerate().skip(1) {
                    let key = new_key(self, &value.to_string())?;
                    // SAFETY: indices match array size and each reference is a String.
                    unsafe { set(thread, values.ptr.as_ptr(), index as i32, key.ptr.as_ptr()) };
                    pending()?;
                }
            }
            put(
                "android:query-arg-sql-selection-args",
                put_array,
                obj(values.ptr.as_ptr()),
            )?;
        }
        let query_projection = changed_projection
            .as_ref()
            .map(|(_, columns)| columns)
            .unwrap_or(&projection);

        // SAFETY: SDK query overload with exact URI, String[], Bundle and null signal.
        let query_args = [
            obj(uri.ptr.as_ptr()),
            obj(query_projection.ptr.as_ptr()),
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
            let generation_at = match (&changed_projection, window) {
                (Some((key, _)), Some(window)) => {
                    let generation = unsafe {
                        call_int(
                            thread,
                            row,
                            column.as_ptr(),
                            [obj(key.ptr.as_ptr())].as_ptr(),
                        )
                    };
                    pending()?;
                    if generation < 0 || generation == index {
                        return Err(VisibleVisualMediaError::InvalidGenerationColumn);
                    }
                    Some(([JValue { int: generation }], window))
                }
                _ => None,
            };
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
                if let Some((arg, window)) = &generation_at {
                    let field = unsafe { call_int(thread, row, kind.as_ptr(), arg.as_ptr()) };
                    pending()?;
                    if field != 1 {
                        return Err(VisibleVisualMediaError::InvalidGenerationColumn);
                    }
                    let generation = unsafe { call_long(thread, row, long.as_ptr(), arg.as_ptr()) };
                    pending()?;
                    if !window.contains(generation) {
                        return Err(VisibleVisualMediaError::GenerationOutsideWindow);
                    }
                }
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
    fn change_window_binds_exclusive_lower_inclusive_upper_and_exclusive_id() {
        let (sql, args, count) = media_selection(Some(19), Some((5, 11))).unwrap();
        assert_eq!(
            sql,
            "generation_modified > ? AND generation_modified <= ? AND _id < ?"
        );
        assert_eq!(&args[..count], &[5, 11, 19]);
        let (_, args, count) = media_selection(None, Some((5, 11))).unwrap();
        assert_eq!(&args[..count], &[5, 11]);
        let (_, args, count) = media_selection(Some(19), None).unwrap();
        assert_eq!(&args[..count], &[19]);
        assert!(media_selection(None, None).is_none());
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
