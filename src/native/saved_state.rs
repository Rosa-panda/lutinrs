//! C-owned NativeActivity state bytes, before transfer to Android.
use core::{ffi::c_void, mem::ManuallyDrop, ptr::NonNull, slice};

#[link(name = "c")]
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(pointer: *mut c_void);
}

/// A bounded, initialized instance-state buffer. Android owns it only
/// after the callback returns it; otherwise Drop frees it with C free.
pub struct NativeSavedState {
    allocation: NonNull<u8>,
    len: usize,
}

impl NativeSavedState {
    /// Outgoing native state is limited to 48 KiB, below the Android guide's
    /// 50 kB recommendation for saved state. This is not a Binder guarantee:
    /// other state, parcel overhead and concurrent transactions share space.
    /// Keep durable or larger data in app-private storage.
    pub const MAX_BYTES: usize = 48 * 1024;

    /// Larger legacy state remains readable during creation. This is an
    /// inbound memory bound, never permission to submit that many bytes.
    pub const MAX_RESTORE_BYTES: usize = 1 << 20;

    fn allocate(len: usize, max_bytes: usize) -> Option<Self> {
        if len == 0 || len > max_bytes.min(Self::MAX_BYTES) {
            return None;
        }
        // SAFETY: positive checked length and the platform C allocator.
        let allocation = NonNull::new(unsafe { malloc(len) }.cast::<u8>())?;
        Some(Self { allocation, len })
    }

    /// Copy existing bytes into the C allocation Android expects. Legacy
    /// Vec callbacks use this compatibility path.
    pub fn copy_from(bytes: &[u8]) -> Option<Self> {
        Self::copy_from_with_budget(bytes, Self::MAX_BYTES)
    }

    /// Copy only if the state fits the app's budget and the library ceiling.
    /// A zero budget does not publish state. A budget never guarantees that
    /// Android can serialize the rest of the Activity's state.
    pub fn copy_from_with_budget(bytes: &[u8], max_bytes: usize) -> Option<Self> {
        let owned = Self::allocate(bytes.len(), max_bytes)?;
        // SAFETY: fresh nonoverlapping allocation of the exact slice size.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), owned.allocation.as_ptr(), owned.len) };
        Some(owned)
    }

    /// Serialize directly into an initialized, zero-filled C allocation.
    /// Return true to publish all len bytes, or false to discard them.
    /// Empty/oversized requests and allocation failure never call write.
    /// A panic unwinds through the owner (the Activity callback contains it).
    pub fn encode(len: usize, write: impl FnOnce(&mut [u8]) -> bool) -> Option<Self> {
        Self::encode_with_budget(len, Self::MAX_BYTES, write)
    }

    /// Apply an app-selected budget before allocation or writer invocation.
    /// Neither this budget nor the library ceiling promises Binder capacity.
    pub fn encode_with_budget(
        len: usize,
        max_bytes: usize,
        write: impl FnOnce(&mut [u8]) -> bool,
    ) -> Option<Self> {
        let owned = Self::allocate(len, max_bytes)?;
        // SAFETY: unique live allocation of len bytes. Initialize them before
        // exposing a safe mutable slice; the borrow cannot escape write.
        let output = unsafe {
            owned.allocation.as_ptr().write_bytes(0, len);
            slice::from_raw_parts_mut(owned.allocation.as_ptr(), len)
        };
        write(output).then_some(owned)
    }

    /// Only the NativeActivity callback may hand the allocation across.
    pub(super) fn into_platform_parts(self) -> (*mut c_void, usize) {
        let owned = ManuallyDrop::new(self);
        (owned.allocation.as_ptr().cast(), owned.len)
    }
}

impl Drop for NativeSavedState {
    fn drop(&mut self) {
        // SAFETY: until explicitly transferred we own the malloc allocation.
        unsafe { free(self.allocation.as_ptr().cast()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::catch_unwind;

    fn take_test_bytes(owner: NativeSavedState) -> Vec<u8> {
        let (pointer, len) = owner.into_platform_parts();
        // SAFETY: simulate Android consuming and freeing the exact buffer.
        unsafe {
            let bytes = slice::from_raw_parts(pointer.cast::<u8>(), len).to_vec();
            free(pointer);
            bytes
        }
    }

    #[test]
    fn owned_state_encodes_directly_and_preserves_legacy_copy() {
        let mut written = None;
        let state = NativeSavedState::encode(5, |out| {
            assert_eq!(out, &[0; 5]);
            written = Some(out.as_mut_ptr().cast::<c_void>());
            out[1..4].copy_from_slice(&[0xa5, 0, 0xff]);
            true
        }).unwrap();
        assert_eq!(written, Some(state.allocation.as_ptr().cast()));
        assert_eq!(take_test_bytes(state), [0, 0xa5, 0, 0xff, 0]);
        assert_eq!(take_test_bytes(NativeSavedState::copy_from(b"legacy").unwrap()).as_slice(), b"legacy");
    }

    #[test]
    fn app_budget_rejects_before_copy_or_writer_and_cannot_raise_ceiling() {
        assert!(NativeSavedState::encode_with_budget(4, 3, |_| panic!("no writer")).is_none());
        assert!(NativeSavedState::encode_with_budget(1, 0, |_| panic!("no writer")).is_none());
        assert!(NativeSavedState::encode_with_budget(NativeSavedState::MAX_BYTES + 1, usize::MAX,
            |_| panic!("no writer")).is_none());
        assert!(NativeSavedState::copy_from_with_budget(b"app", 2).is_none());
        let copy = NativeSavedState::copy_from_with_budget(b"app", 3).unwrap();
        assert_eq!(take_test_bytes(copy), b"app");
        let encoded = NativeSavedState::encode_with_budget(2, 2, |out| {
            out.copy_from_slice(b"ok");
            true
        }).unwrap();
        assert_eq!(take_test_bytes(encoded), b"ok");
    }

    #[test]
    fn native_state_send_budget_is_independent_of_legacy_restore_limit() {
        const LAST: usize = 48 * 1024;
        assert_eq!(NativeSavedState::MAX_BYTES, LAST);
        let boundary = NativeSavedState::encode_with_budget(LAST, usize::MAX, |out| {
            assert_eq!(out.len(), LAST);
            out[LAST - 1] = 1;
            true
        }).unwrap();
        assert_eq!(take_test_bytes(boundary)[LAST - 1], 1);
        assert!(NativeSavedState::encode_with_budget(LAST + 1, usize::MAX,
            |_| panic!("oversized writer must not run")).is_none());
        assert!(NativeSavedState::copy_from(&vec![0; LAST + 1]).is_none());
    }

    #[test]
    fn bounds_reject_before_writer_and_rejected_state_is_not_published() {
        for size in [0, NativeSavedState::MAX_BYTES + 1, usize::MAX] {
            assert!(NativeSavedState::encode(size, |_| panic!("writer must not run")).is_none());
        }
        assert!(NativeSavedState::copy_from(&[]).is_none());
        assert!(NativeSavedState::encode(8, |out| { out[0] = 1; false }).is_none());
        assert!(catch_unwind(|| NativeSavedState::encode(8, |_| panic!("writer failure"))).is_err());
    }
}
