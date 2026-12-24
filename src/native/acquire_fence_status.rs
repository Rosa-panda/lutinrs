//! Interpret errno only if a successful image acquire returned its documented
//! no-fence sentinel. The live AOSP fence is held throughout the duplication.
pub(super) fn failed_fence_duplicate(errno: i32) -> bool {
    // AOSP can implement no fence as dup(-1), legitimately setting EBADF.
    // EINTR, ENOMEM, ENFILE and EMFILE imply a resource/duplication failure.
    matches!(errno, 4 | 12 | 23 | 24)
}

#[cfg(test)]
#[test]
fn documented_no_fence_does_not_mask_native_capacity_failures() {
    assert!(!failed_fence_duplicate(0));
    assert!(!failed_fence_duplicate(9)); // AOSP dup(-1), seen on API 35.
    for error in [4, 12, 23, 24] {
        assert!(failed_fence_duplicate(error));
    }
}
