//! Primary MediaStore catalogue revision, independent of app permissions.
use super::super::{Env, Error, JValue};
use super::{calls::copy_string_bounded, intent::new_key};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimaryMediaStoreRevision {
    version: String,
    generation: u64,
}

impl PrimaryMediaStoreRevision {
    /// Platform-issued opaque epoch identifier. Do not parse it or compare it
    /// across volumes, user profiles, or devices.
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Compare observations from the same Android device and user profile.
    /// Even Unchanged says nothing about whether app access was revoked.
    pub fn change_since(&self, previous: &Self) -> PrimaryMediaStoreChange {
        use core::cmp::Ordering;
        if self.version != previous.version {
            return PrimaryMediaStoreChange::Reset;
        }
        match self.generation.cmp(&previous.generation) {
            Ordering::Equal => PrimaryMediaStoreChange::Unchanged,
            Ordering::Greater => PrimaryMediaStoreChange::Advanced,
            Ordering::Less => PrimaryMediaStoreChange::Reset,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryMediaStoreChange {
    Unchanged,
    Advanced,
    /// Changed provider epoch or unexpected generation regression.
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrimaryMediaStoreRevisionError {
    Bridge(Error),
    InvalidVersion,
    InvalidGeneration,
    VersionChangedDuringRead,
}

impl From<Error> for PrimaryMediaStoreRevisionError {
    fn from(error: Error) -> Self {
        Self::Bridge(error)
    }
}

impl core::fmt::Display for PrimaryMediaStoreRevisionError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => write!(formatter, "Check the app Context and handle any pending MediaStore exception: {error}"),
            Self::InvalidVersion => formatter.write_str("Do not cache this revision; retry when MediaStore returns a nonempty version"),
            Self::InvalidGeneration => formatter.write_str("Discard the negative MediaStore generation and refresh the catalogue"),
            Self::VersionChangedDuringRead => formatter.write_str("Read the revision again; MediaStore changed versions during the query"),
        }
    }
}

impl std::error::Error for PrimaryMediaStoreRevisionError {}

impl Env<'_> {
    /// Observe the primary external MediaStore epoch and generation.
    /// Uses version, generation, version; if the versions differ,
    /// no generation is returned. The calls are not a transaction and carry
    /// no permission or row-visibility information. Restart paging after
    /// selection, a permission change, or foreground return regardless of
    /// this result. Use an attached worker; these Binder calls may block.
    ///
    /// # Safety
    /// The Context must belong to the calling app and be live in this JNI frame.
    pub unsafe fn primary_media_store_revision(
        &self,
        context: NonNull<c_void>,
    ) -> Result<PrimaryMediaStoreRevision, PrimaryMediaStoreRevisionError> {
        let context_class = self.find_class(c"android/content/Context")?;
        // SAFETY: caller provides a valid reference on this JNI thread.
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        let store = self.find_class(c"android/provider/MediaStore")?;
        let volume = new_key(self, "external_primary")?;
        let table = self.ready_table()?;
        macro_rules! slot {
            ($name:ident, $jni:literal) => {
                // SAFETY: read the exact typed slot from the live JNI table.
                unsafe { addr_of!((*table).$name).read() }.ok_or(Error::MissingFunction($jni))?
            };
        }
        let get = slot!(get_static_method_id, "GetStaticMethodID");
        let call_string = slot!(call_static_object_method_a, "CallStaticObjectMethodA");
        let call_long = slot!(call_static_long_method_a, "CallStaticLongMethodA");
        let delete = slot!(delete_local_ref, "DeleteLocalRef");
        let raw = self.ptr.as_ptr();
        let class = store.0.ptr.as_ptr();
        // SAFETY: the two static method descriptors are exact public SDK signatures.
        let version = self.checked_pointer(
            unsafe {
                get(
                    raw,
                    class,
                    c"getVersion".as_ptr(),
                    c"(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;".as_ptr(),
                )
            },
            "MediaStore.getVersion",
        )?;
        let generation = self.checked_pointer(
            unsafe {
                get(
                    raw,
                    class,
                    c"getGeneration".as_ptr(),
                    c"(Landroid/content/Context;Ljava/lang/String;)J".as_ptr(),
                )
            },
            "MediaStore.getGeneration",
        )?;
        let args = [
            JValue {
                object: context.as_ptr(),
            },
            JValue {
                object: volume.ptr.as_ptr(),
            },
        ];
        let read_version = || {
            // SAFETY: exact static method and two live arguments from this Env.
            let result = unsafe { call_string(raw, class, version.as_ptr(), args.as_ptr()) };
            let string = self
                .owned_ref(result, delete, "MediaStore version string")
                .map_err(|error| match error {
                    Error::NullResult(_) => PrimaryMediaStoreRevisionError::InvalidVersion,
                    other => other.into(),
                })?;
            // Provider text is opaque but bounded on the native side.
            let (value, _) = copy_string_bounded(string, 1024)?;
            if value.is_empty() {
                return Err(PrimaryMediaStoreRevisionError::InvalidVersion);
            }
            Ok(value)
        };
        let before = read_version()?;
        // SAFETY: exact jlong return and the same two live JNI references.
        let value = unsafe { call_long(raw, class, generation.as_ptr(), args.as_ptr()) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let generation =
            u64::try_from(value).map_err(|_| PrimaryMediaStoreRevisionError::InvalidGeneration)?;
        let after = read_version()?;
        if before != after {
            return Err(PrimaryMediaStoreRevisionError::VersionChangedDuringRead);
        }
        Ok(PrimaryMediaStoreRevision {
            version: before,
            generation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generations_are_compared_only_within_the_same_epoch() {
        let revision = |version: &str, generation| PrimaryMediaStoreRevision {
            version: version.into(),
            generation,
        };
        let baseline = revision("opaque", 9);
        for (next, change) in [
            (revision("opaque", 9), PrimaryMediaStoreChange::Unchanged),
            (revision("opaque", 10), PrimaryMediaStoreChange::Advanced),
            (revision("opaque", 8), PrimaryMediaStoreChange::Reset),
            (revision("opaque-new", 10), PrimaryMediaStoreChange::Reset),
        ] {
            assert_eq!(next.change_since(&baseline), change);
        }
    }
}
