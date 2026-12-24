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
    /// Library-side ceiling, not a guarantee of Android transaction capacity.
    /// Keep instance state small; use app storage for durable data.
    pub const MAX_BYTES: usize = 1 << 20;

    fn allocate(len: usize) -> Option<Self> {
        if len == 0 || len > Self::MAX_BYTES {
            return None;
        }
        // SAFETY: positive checked length and the platform C allocator.
        let allocation = NonNull::new(unsafe { malloc(len) }.cast::<u8>())?;
        Some(Self { allocation, len })
    }

    /// Copy existing bytes into the C allocation Android expects. Legacy
    /// Vec callbacks use this compatibility path.
    pub fn copy_from(bytes: &[u8]) -> Option<Self> {
        let owned = Self::allocate(bytes.len())?;
        // SAFETY: fresh nonoverlapping allocation of the exact slice size.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), owned.allocation.as_ptr(), owned.len) };
        Some(owned)
    }

    /// Serialize directly into an initialized, zero-filled C allocation.
    /// Return true to publish all len bytes, or false to discard them.
    /// Empty/oversized requests and allocation failure never call write.
    /// A panic unwinds through the owner (the Activity callback contains it).
    pub fn encode(len: usize, write: impl FnOnce(&mut [u8]) -> bool) -> Option<Self> {
        let owned = Self::allocate(len)?;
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
    fn bounds_reject_before_writer_and_rejected_state_is_not_published() {
        for size in [0, NativeSavedState::MAX_BYTES + 1, usize::MAX] {
            assert!(NativeSavedState::encode(size, |_| panic!("writer must not run")).is_none());
        }
        assert!(NativeSavedState::copy_from(&[]).is_none());
        assert!(NativeSavedState::encode(8, |out| { out[0] = 1; false }).is_none());
        assert!(catch_unwind(|| NativeSavedState::encode(8, |_| panic!("writer failure"))).is_err());
    }
}
