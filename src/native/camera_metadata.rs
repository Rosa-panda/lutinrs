//! Typed read-only access to caller-owned NDK camera metadata.
//! This module cannot open a camera, start capture, or access images.

use core::{
    ffi::c_void,
    mem::{align_of, size_of},
    ptr::NonNull,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraRational {
    pub numerator: i32,
    pub denominator: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EntryAbi {
    tag: u32,
    kind: u8,
    count: u32,
    // Every C union member is a data pointer with the same layout. The
    // documented discriminator chooses the pointee type, not its representation.
    data: *const c_void,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<CameraRational>() == 8);
    assert!(align_of::<CameraRational>() == align_of::<i32>());
    assert!(offset_of!(CameraRational, denominator) == 4);
    assert!(offset_of!(EntryAbi, tag) == 0);
    assert!(offset_of!(EntryAbi, kind) == 4);
    assert!(offset_of!(EntryAbi, count) == 8);
    if size_of::<usize>() == 8 {
        assert!(offset_of!(EntryAbi, data) == 16);
        assert!(size_of::<EntryAbi>() == 24);
    } else {
        assert!(offset_of!(EntryAbi, data) == 12);
        assert!(size_of::<EntryAbi>() == 16);
    }
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraMetadataError {
    Platform(i32),
    CopyFailed,
    InconsistentTag,
    UnknownType(u8),
    InvalidStorage,
}

#[derive(Debug, PartialEq)]
pub enum CameraMetadataValues<'a> {
    Bytes(&'a [u8]),
    Int32(&'a [i32]),
    Float(&'a [f32]),
    Int64(&'a [i64]),
    Double(&'a [f64]),
    Rational(&'a [CameraRational]),
}

// Safety: actual allocation bounds, initialization and immutability across
// the returned borrow are supplied by the enclosing NDK API contract.
unsafe fn borrowed_values<'a, T>(
    pointer: *const T,
    len: usize,
) -> Result<&'a [T], CameraMetadataError> {
    if len == 0 {
        return Ok(&[]);
    }
    if pointer.is_null() || !pointer.is_aligned() || len > isize::MAX as usize / size_of::<T>() {
        return Err(CameraMetadataError::InvalidStorage);
    }
    // SAFETY: caller supplies the platform's reserved readable allocation;
    // null, alignment and Rust's object-size limit have also been checked.
    Ok(unsafe { core::slice::from_raw_parts(pointer, len) })
}

impl EntryAbi {
    // Safety: a successful NDK lookup provided storage for the result and
    // keeps those bytes alive and unchanged for 'a.
    unsafe fn decode<'a>(&self) -> Result<CameraMetadataValues<'a>, CameraMetadataError> {
        use CameraMetadataValues as V;
        let count = self.count as usize;
        macro_rules! values {
            ($tag:ident) => {{
                // SAFETY: the validated discriminator selects the exact type.
                unsafe { borrowed_values(self.data.cast(), count) }.map(V::$tag)
            }};
        }
        match self.kind {
            0 => values!(Bytes),
            1 => values!(Int32),
            2 => values!(Float),
            3 => values!(Int64),
            4 => values!(Double),
            5 => values!(Rational),
            kind => Err(CameraMetadataError::UnknownType(kind)),
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use core::{marker::PhantomData, mem::MaybeUninit};

    const METADATA_NOT_FOUND: i32 = -10004;

    #[allow(non_snake_case)]
    #[link(name = "camera2ndk")]
    extern "C" {
        fn ACameraMetadata_getConstEntry(
            metadata: *const c_void,
            tag: u32,
            out: *mut EntryAbi,
        ) -> i32;
        fn ACameraMetadata_getAllTags(
            metadata: *const c_void,
            count: *mut i32,
            tags: *mut *const u32,
        ) -> i32;
        fn ACameraMetadata_copy(metadata: *const c_void) -> *mut c_void;
        fn ACameraMetadata_free(metadata: *mut c_void);
    }

    /// Live app-owned metadata or callback-borrowed metadata. Use only the
    /// NDK callback lifetime unless you explicitly make a snapshot.
    pub struct CameraMetadataRef<'a> {
        raw: NonNull<c_void>,
        _borrow: PhantomData<&'a c_void>,
    }

    /// Independent copy; frees only its own Android metadata on drop.
    pub struct CameraMetadataSnapshot(NonNull<c_void>);

    impl<'a> CameraMetadataRef<'a> {
        /// Borrow metadata provided by a public Android NDK API. This does
        /// not transfer ownership and never frees the supplied object.
        ///
        /// # Safety
        /// Non-null `raw` must refer to valid `ACameraMetadata`, remain live
        /// and readable for `'a`, and not be freed concurrently. The caller
        /// must serialize access to this metadata, including through other
        /// aliases, and respect the producing NDK callback's thread/lifetime.
        pub unsafe fn from_raw(raw: *const c_void) -> Option<Self> {
            NonNull::new(raw.cast_mut()).map(|raw| Self {
                raw,
                _borrow: PhantomData,
            })
        }

        /// Read a value array without copying. Its storage belongs to the
        /// metadata. Unknown tags are not platform failures.
        pub fn entry(
            &mut self,
            tag: u32,
        ) -> Result<Option<CameraMetadataValues<'_>>, CameraMetadataError> {
            let mut out = MaybeUninit::<EntryAbi>::uninit();
            // SAFETY: live metadata and an aligned writable output struct.
            let status =
                unsafe { ACameraMetadata_getConstEntry(self.raw.as_ptr(), tag, out.as_mut_ptr()) };
            match status {
                METADATA_NOT_FOUND => Ok(None),
                0 => {
                    // SAFETY: only success initializes the complete entry.
                    let entry = unsafe { out.assume_init() };
                    if entry.tag != tag {
                        return Err(CameraMetadataError::InconsistentTag);
                    }
                    // SAFETY: the NDK owns the entry storage through this borrow.
                    unsafe { entry.decode() }.map(Some)
                }
                code => Err(CameraMetadataError::Platform(code)),
            }
        }

        /// Borrow the public tag list. Android retains ownership of its storage.
        pub fn tags(&mut self) -> Result<&[u32], CameraMetadataError> {
            let mut count = 0i32;
            let mut tags = core::ptr::null();
            // SAFETY: NDK receives live metadata and exact writable outputs.
            let status =
                unsafe { ACameraMetadata_getAllTags(self.raw.as_ptr(), &mut count, &mut tags) };
            if status != 0 {
                return Err(CameraMetadataError::Platform(status));
            }
            let count = usize::try_from(count).map_err(|_| CameraMetadataError::InvalidStorage)?;
            // SAFETY: Android guarantees valid storage until metadata is freed.
            unsafe { borrowed_values(tags, count) }
        }

        /// Copy metadata when it must outlive this callback; the result owns
        /// its independent allocation and does not retain the source pointer.
        pub fn try_snapshot(&mut self) -> Result<CameraMetadataSnapshot, CameraMetadataError> {
            // SAFETY: the input stays alive throughout this synchronous copy.
            let copied = unsafe { ACameraMetadata_copy(self.raw.as_ptr()) };
            NonNull::new(copied)
                .map(CameraMetadataSnapshot)
                .ok_or(CameraMetadataError::CopyFailed)
        }
    }

    impl CameraMetadataSnapshot {
        pub fn view(&mut self) -> CameraMetadataRef<'_> {
            CameraMetadataRef {
                raw: self.0,
                _borrow: PhantomData,
            }
        }
    }

    impl Drop for CameraMetadataSnapshot {
        fn drop(&mut self) {
            // SAFETY: this is the unique owner of an NDK-allocated copy.
            unsafe { ACameraMetadata_free(self.0.as_ptr()) };
        }
    }
}

#[cfg(target_os = "android")]
pub use android::{CameraMetadataRef, CameraMetadataSnapshot};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_type_and_borrows_exact_element_count() {
        let rationals = [
            CameraRational {
                numerator: 1,
                denominator: 3,
            },
            CameraRational {
                numerator: 9,
                denominator: 7,
            },
        ];
        let fixture = EntryAbi {
            tag: 10,
            kind: 5,
            count: 1,
            data: rationals.as_ptr().cast(),
        };
        // SAFETY: the valid initialized test array outlives all reads.
        assert_eq!(
            unsafe { fixture.decode() },
            Ok(CameraMetadataValues::Rational(&rationals[..1]))
        );
        let bad = EntryAbi {
            kind: 255,
            ..fixture
        };
        // SAFETY: unknown discriminators never cause a pointer read.
        assert_eq!(
            unsafe { bad.decode() },
            Err(CameraMetadataError::UnknownType(255))
        );
    }

    #[test]
    fn rejects_invalid_native_slice_before_constructing_one() {
        // SAFETY: all nonempty pointers below are rejected before use.
        unsafe {
            assert!(borrowed_values::<u32>(core::ptr::null(), 0)
                .unwrap()
                .is_empty());
            assert_eq!(
                borrowed_values::<u32>(core::ptr::null(), 1),
                Err(CameraMetadataError::InvalidStorage)
            );
            assert_eq!(
                borrowed_values::<u64>(core::ptr::without_provenance(1), 1),
                Err(CameraMetadataError::InvalidStorage)
            );
            assert_eq!(
                borrowed_values::<u64>(NonNull::dangling().as_ptr(), usize::MAX),
                Err(CameraMetadataError::InvalidStorage)
            );
        }
    }
}
