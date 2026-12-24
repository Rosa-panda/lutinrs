//! Pre-claim validation for NativeActivity. No platform side effects here.
use super::saved_state::NativeSavedState;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BootstrapDisposition {
    Install,
    AlreadyOwned,
    RejectSavedState,
    RejectCallbacks,
}

pub(super) const fn disposition(
    has_owner: bool,
    has_callbacks: bool,
    saved_len: usize,
    has_saved_buffer: bool,
) -> BootstrapDisposition {
    if has_owner {
        BootstrapDisposition::AlreadyOwned
    } else if saved_len > NativeSavedState::MAX_RESTORE_BYTES
        || (saved_len != 0 && !has_saved_buffer)
    {
        BootstrapDisposition::RejectSavedState
    } else if !has_callbacks {
        BootstrapDisposition::RejectCallbacks
    } else {
        BootstrapDisposition::Install
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_orders_retirement_for_an_already_owned_activity() {
        assert_eq!(
            disposition(true, false, NativeSavedState::MAX_RESTORE_BYTES + 1, false),
            BootstrapDisposition::AlreadyOwned,
        );
        assert_eq!(disposition(true, true, 0, false), BootstrapDisposition::AlreadyOwned);
    }

    #[test]
    fn validates_saved_state_and_callbacks_before_claiming() {
        assert_eq!(disposition(false, true, 0, false), BootstrapDisposition::Install);
        assert_eq!(disposition(false, true, 1, false), BootstrapDisposition::RejectSavedState);
        assert_eq!(disposition(false, false, 0, false), BootstrapDisposition::RejectCallbacks);
        assert_eq!(
            disposition(false, true, NativeSavedState::MAX_BYTES + 1, true),
            BootstrapDisposition::Install,
        );
        assert_eq!(
            disposition(false, true, NativeSavedState::MAX_RESTORE_BYTES, true),
            BootstrapDisposition::Install,
        );
        assert_eq!(
            disposition(false, true, NativeSavedState::MAX_RESTORE_BYTES + 1, true),
            BootstrapDisposition::RejectSavedState,
        );
    }
}
