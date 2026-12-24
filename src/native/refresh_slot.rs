//! Bounded mailbox for callbacks from the owning Android Choreographer.
use super::FrameError;
use core::num::NonZeroU64;

/// Current native vsync period. This is not the app's measured FPS.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeRefreshPeriod(NonZeroU64);

impl NativeRefreshPeriod {
    pub fn as_nanos(self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone, Copy)]
pub(super) struct RefreshSlot {
    next: usize,
    id: Option<usize>,
    latest: Option<NativeRefreshPeriod>,
    changed: bool,
}
impl RefreshSlot {
    pub const fn new() -> Self {
        Self {
            next: 1,
            id: None,
            latest: None,
            changed: false,
        }
    }

    pub fn reserve(&mut self) -> Result<usize, FrameError> {
        if self.id.is_some() {
            return Err(FrameError::Busy);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(FrameError::TokenExhausted)?;
        self.id = Some(id);
        Ok(id)
    }

    pub fn deliver(&mut self, id: usize, nanos: i64) {
        if self.id != Some(id) || nanos <= 0 {
            return;
        }
        let incoming = NonZeroU64::new(nanos as u64).map(NativeRefreshPeriod);
        if self.latest != incoming {
            self.latest = incoming;
            self.changed = true;
        }
    }

    pub fn latest(self, id: usize) -> Result<Option<NativeRefreshPeriod>, FrameError> {
        if self.id != Some(id) {
            return Err(FrameError::Stale);
        }
        Ok(self.latest)
    }

    pub fn take(&mut self, id: usize) -> Result<Option<NativeRefreshPeriod>, FrameError> {
        let latest = self.latest(id)?;
        if core::mem::take(&mut self.changed) {
            Ok(latest)
        } else {
            Ok(None)
        }
    }

    pub fn cancel(&mut self, id: usize) {
        if self.id == Some(id) {
            self.id = None;
            self.latest = None;
            self.changed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_slot_bounds_coalesces_and_rejects_late_events() {
        let mut slot = RefreshSlot::new();
        let old = slot.reserve().unwrap();
        assert_eq!(slot.reserve(), Err(FrameError::Busy));
        slot.deliver(old, -30);
        slot.deliver(old, 0);
        assert_eq!(slot.take(old), Ok(None));
        slot.deliver(old, 16666667);
        slot.deliver(old, 8333333);
        assert_eq!(slot.take(old).unwrap().unwrap().as_nanos(), 8333333);
        slot.deliver(old, 8333333);
        assert_eq!(slot.take(old), Ok(None));
        assert_eq!(slot.latest(old).unwrap().unwrap().as_nanos(), 8333333);
        slot.cancel(old);
        let new = slot.reserve().unwrap();
        assert_ne!(old, new);
        slot.deliver(old, 1);
        slot.cancel(old);
        assert_eq!(slot.take(new), Ok(None));
        assert_eq!(slot.take(old), Err(FrameError::Stale));
        slot.deliver(new, 11111111);
        assert_eq!(slot.take(new).unwrap().unwrap().as_nanos(), 11111111);
    }

    #[test]
    fn refresh_id_never_wraps() {
        let mut slot = RefreshSlot {
            next: usize::MAX,
            ..RefreshSlot::new()
        };
        assert_eq!(slot.reserve(), Err(FrameError::TokenExhausted));
    }
}
