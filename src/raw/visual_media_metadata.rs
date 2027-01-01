//! Indexed numeric hints for one emitted MediaStore item.
use super::super::{Env, Error, JValue};
use super::{
    calls::{method_id, object_no_args},
    intent::new_key,
    share_provider::parse_share_uri,
    ListedVisualMedia,
};
use core::{
    ffi::c_void,
    ptr::{self, addr_of, NonNull},
};

/// Provider-indexed hints, not byte budgets or guarantees about a later open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualMediaIndexedSize {
    pub byte_size: Option<u64>,
    /// Indexed dimensions, not orientation-adjusted display dimensions.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VisualMediaIndexedSizeError {
    Bridge(Error),
    NoCursor,
    InvalidColumn,
    InvalidValue,
    UnexpectedRowCount,
}

impl From<Error> for VisualMediaIndexedSizeError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl core::fmt::Display for VisualMediaIndexedSizeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => write!(formatter, "Check the row's current visibility and handle any pending Java exception: {error}"),
            Self::NoCursor => formatter.write_str("Check MediaStore availability and retry; a missing cursor does not mean the item was deleted"),
            Self::InvalidColumn => formatter.write_str("Skip indexed size hints when MediaStore omits _size, width or height"),
            Self::InvalidValue => formatter.write_str("Ignore invalid indexed values; require nonnegative integer sizes and dimensions"),
            Self::UnexpectedRowCount => formatter.write_str("Refresh the listing; the item URI returned more than one row"),
        }
    }
}

impl std::error::Error for VisualMediaIndexedSizeError {}

fn shape(raw: [Option<i64>; 3]) -> Result<VisualMediaIndexedSize, VisualMediaIndexedSizeError> {
    let dimension = |value| match value {
        None | Some(0) => Ok(None),
        Some(n) => u32::try_from(n)
            .map(Some)
            .map_err(|_| VisualMediaIndexedSizeError::InvalidValue),
    };
    let byte_size = raw[0]
        .map(u64::try_from)
        .transpose()
        .map_err(|_| VisualMediaIndexedSizeError::InvalidValue)?;
    Ok(VisualMediaIndexedSize {
        byte_size,
        width: dimension(raw[1])?,
        height: dimension(raw[2])?,
    })
}

impl Env<'_> {
    /// Query only the indexed byte size and dimensions of this emitted
    /// primary MediaStore row. Does not open or decode media,
    /// persist grants, or apply EXIF orientation. SQL NULL and zero dimensions
    /// are unknown; a zero-byte size remains known. An absent row is None.
    /// Android checks current visibility; a stale row may be absent or denied.
    /// Call on an attached worker: provider I/O may block.
    ///
    /// # Safety
    /// Context must be the live app/user Context that produced the row,
    /// valid on this JNI thread.
    pub unsafe fn listed_visual_media_indexed_size(
        &self,
        context: NonNull<c_void>,
        row: &ListedVisualMedia<'_>,
    ) -> Result<Option<VisualMediaIndexedSize>, VisualMediaIndexedSizeError> {
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller provides a live reference on this attached thread.
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        // SAFETY: exact SDK getter on the checked Context.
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
        let uri = parse_share_uri(self, &row.primary_item_uri())?;
        let strings = self.find_class(c"java/lang/String")?;
        let resolver_class = self.find_class(c"android/content/ContentResolver")?;
        let cursor = self.find_class(c"android/database/Cursor")?;
        let query = method_id(self, &resolver_class, c"query",
            c"(Landroid/net/Uri;[Ljava/lang/String;Landroid/os/Bundle;Landroid/os/CancellationSignal;)Landroid/database/Cursor;",
            "ContentResolver.query indexed media size")?;
        let close = method_id(
            self,
            &cursor,
            c"close",
            c"()V",
            "Cursor.close indexed media size",
        )?;
        let next = method_id(
            self,
            &cursor,
            c"moveToNext",
            c"()Z",
            "Cursor.moveToNext indexed media size",
        )?;
        let column = method_id(
            self,
            &cursor,
            c"getColumnIndex",
            c"(Ljava/lang/String;)I",
            "Cursor indexed media column",
        )?;
        let kind = method_id(
            self,
            &cursor,
            c"getType",
            c"(I)I",
            "Cursor indexed media type",
        )?;
        let long = method_id(
            self,
            &cursor,
            c"getLong",
            c"(I)J",
            "Cursor indexed media value",
        )?;
        let table = self.ready_table()?;
        macro_rules! slot {
            ($name:ident, $jni:literal) => {
                // SAFETY: read the exact slot from the checked JNI table.
                unsafe { addr_of!((*table).$name).read() }.ok_or(Error::MissingFunction($jni))?
            };
        }
        let array = slot!(new_object_array, "NewObjectArray");
        let set = slot!(set_object_array_element, "SetObjectArrayElement");
        let delete = slot!(delete_local_ref, "DeleteLocalRef");
        let call = slot!(call_object_method_a, "CallObjectMethodA");
        let boolean = slot!(call_boolean_method_a, "CallBooleanMethodA");
        let int = slot!(call_int_method_a, "CallIntMethodA");
        let wide = slot!(call_long_method_a, "CallLongMethodA");
        let env = self.ptr.as_ptr();
        let pending = || {
            if self.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(())
            }
        };

        let keys = [
            new_key(self, "_size")?,
            new_key(self, "width")?,
            new_key(self, "height")?,
        ];
        // SAFETY: a fixed three-element String projection.
        let projection = self.owned_ref(
            unsafe {
                array(
                    env,
                    keys.len() as i32,
                    strings.0.ptr.as_ptr(),
                    ptr::null_mut(),
                )
            },
            delete,
            "indexed media size projection",
        )?;
        for (index, key) in keys.iter().enumerate() {
            unsafe { set(env, projection.ptr.as_ptr(), index as i32, key.ptr.as_ptr()) };
            pending()?;
        }
        let obj = |object| JValue { object };
        let args = [
            obj(uri.ptr.as_ptr()),
            obj(projection.ptr.as_ptr()),
            obj(ptr::null_mut()),
            obj(ptr::null_mut()),
        ];
        // SAFETY: fixed item URI and projection, no query args or signal.
        let raw = unsafe { call(env, resolver.ptr.as_ptr(), query.as_ptr(), args.as_ptr()) };
        let result = self
            .owned_ref(raw, delete, "indexed media size cursor")
            .map_err(|error| match error {
                Error::NullResult(_) => VisualMediaIndexedSizeError::NoCursor,
                other => other.into(),
            })?;
        let outcome = (|| {
            let cursor = result.ptr.as_ptr();
            let next_row = || {
                // SAFETY: live SDK Cursor, exact boolean return, zero args.
                let more = unsafe { boolean(env, cursor, next.as_ptr(), ptr::null()) };
                pending()?;
                Ok::<bool, Error>(more != 0)
            };
            if !next_row()? {
                return Ok(None);
            }
            let mut values = [None; 3];
            let mut seen = [-1; 3];
            for (i, key) in keys.iter().enumerate() {
                // SAFETY: live Cursor and exact typed column-name argument.
                let at = unsafe {
                    int(
                        env,
                        cursor,
                        column.as_ptr(),
                        [obj(key.ptr.as_ptr())].as_ptr(),
                    )
                };
                pending()?;
                if at < 0 || seen[..i].contains(&at) {
                    return Err(VisualMediaIndexedSizeError::InvalidColumn);
                }
                seen[i] = at;
                let arg = [JValue { int: at }];
                let field = unsafe { int(env, cursor, kind.as_ptr(), arg.as_ptr()) };
                pending()?;
                match field {
                    0 => (),
                    1 => {
                        let value = unsafe { wide(env, cursor, long.as_ptr(), arg.as_ptr()) };
                        pending()?;
                        values[i] = Some(value);
                    }
                    _ => return Err(VisualMediaIndexedSizeError::InvalidValue),
                }
            }
            if next_row()? {
                return Err(VisualMediaIndexedSizeError::UnexpectedRowCount);
            }
            shape(values).map(Some)
        })();
        // SAFETY: close once; preserve the original provider exception if present.
        unsafe { self.finish_void_preserving_exception(result.ptr, close) }?;
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_zero_bytes_and_treats_zero_dimensions_as_unreported() {
        assert_eq!(
            shape([Some(0), Some(0), Some(48)]),
            Ok(VisualMediaIndexedSize {
                byte_size: Some(0),
                width: None,
                height: Some(48),
            })
        );
        assert_eq!(
            shape([None, None, None]),
            Ok(VisualMediaIndexedSize {
                byte_size: None,
                width: None,
                height: None,
            })
        );
    }

    #[test]
    fn refuses_negative_and_unrepresentable_hints() {
        for input in [
            [Some(-1), None, None],
            [None, Some(-1), None],
            [None, None, Some(i64::MAX)],
        ] {
            assert_eq!(shape(input), Err(VisualMediaIndexedSizeError::InvalidValue));
        }
    }
}
