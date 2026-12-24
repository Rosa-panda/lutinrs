//! Single Rust owner for callback userdata borrowed by native AAudio.
use core::{ffi::c_void, ops::Deref, ptr::NonNull};

/// Keep raw allocation ownership until native can no longer call into it.
/// The AAudio controller must only drop this after successful native
/// close (or before opening); on uncertain close it retains the allocation.
pub(super) struct CallbackAllocation<T>(NonNull<T>);

impl<T> CallbackAllocation<T> {
    pub(super) fn new(state: T) -> Self {
        // SAFETY: Box::into_raw returns the exact owned non-null allocation.
        Self(unsafe { NonNull::new_unchecked(Box::into_raw(Box::new(state))) })
    }

    pub(super) fn as_user_data(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
}

impl<T> Deref for CallbackAllocation<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        // SAFETY: this owner keeps the allocation live. Only shared access
        // is exposed; callback-writable fields use their own synchronization.
        unsafe { self.0.as_ref() }
    }
}

impl<T> Drop for CallbackAllocation<T> {
    fn drop(&mut self) {
        // SAFETY: one Box::into_raw created this owner. The AAudio
        // controller has excluded further native use before dropping.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::{cell::Cell, sync::atomic::{AtomicUsize, Ordering}};

    struct TestState<'a> {
        calls: Cell<usize>,
        dropped: &'a AtomicUsize,
    }
    impl Drop for TestState<'_> {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn callback_pointer_remains_valid_across_owner_moves_and_releases_once() {
        let destroyed = AtomicUsize::new(0);
        let owner = CallbackAllocation::new(TestState { calls: Cell::new(0), dropped: &destroyed });
        let userdata = owner.as_user_data().cast::<TestState<'_>>();
        let mut holder = Some(owner);
        let moved = holder.take().unwrap();
        assert_eq!(userdata.cast::<c_void>(), moved.as_user_data());
        // SAFETY: the owner is live and this synthetic callback stays on
        // the same thread with no competing reads or writes.
        unsafe { (*userdata).calls.set(5) };
        assert_eq!(moved.calls.get(), 5);
        assert_eq!(destroyed.load(Ordering::Relaxed), 0);
        drop(moved);
        assert_eq!(destroyed.load(Ordering::Relaxed), 1);
    }
}
