#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameError {
    NoLooper,
    Unavailable,
    Busy,
    TokenExhausted,
    Stale,
    InvalidTimestamp,
}
impl core::fmt::Display for FrameError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for FrameError {}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Waiting,
    Cancelled,
    Ready(i64),
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameSlot {
    next: usize,
    current: Option<(usize, Phase)>,
}
impl FrameSlot {
    pub const fn new() -> Self {
        Self {
            next: 1,
            current: None,
        }
    }
    pub fn reserve(&mut self) -> Result<usize, FrameError> {
        if self.current.is_some() {
            return Err(FrameError::Busy);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(FrameError::TokenExhausted)?;
        self.current = Some((id, Phase::Waiting));
        Ok(id)
    }
    pub fn deliver(&mut self, id: usize, nanos: i64) {
        match self.current {
            Some((current, Phase::Waiting)) if current == id => {
                self.current = Some((id, Phase::Ready(nanos)))
            }
            Some((current, Phase::Cancelled)) if current == id => self.current = None,
            _ => {}
        }
    }
    pub fn cancel(&mut self, id: usize) {
        match self.current {
            Some((current, Phase::Waiting)) if current == id => {
                self.current = Some((id, Phase::Cancelled))
            }
            Some((current, Phase::Ready(_))) if current == id => self.current = None,
            _ => {}
        }
    }
    pub fn take(&mut self, id: usize) -> Result<Option<u64>, FrameError> {
        match self.current {
            Some((current, Phase::Waiting)) if current == id => Ok(None),
            Some((current, Phase::Ready(value))) if current == id => {
                self.current = None;
                u64::try_from(value)
                    .map(Some)
                    .map_err(|_| FrameError::InvalidTimestamp)
            }
            _ => Err(FrameError::Stale),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_is_single_and_generation_scoped() {
        let mut slot = FrameSlot::new();
        let first = slot.reserve().unwrap();
        assert_eq!(slot.take(first), Ok(None));
        assert_eq!(slot.reserve(), Err(FrameError::Busy));
        slot.deliver(first, 9_000_000_000);
        slot.deliver(first, 1);
        assert_eq!(slot.take(first), Ok(Some(9_000_000_000)));
        let second = slot.reserve().unwrap();
        slot.deliver(first, 10);
        assert_eq!(slot.take(second), Ok(None));
        slot.deliver(second, -1);
        assert_eq!(slot.take(second), Err(FrameError::InvalidTimestamp));
        assert_eq!(slot.take(second), Err(FrameError::Stale));
    }
    #[test]
    fn cancelled_ticket_waits_for_native_delivery_before_reuse() {
        let mut slot = FrameSlot::new();
        let id = slot.reserve().unwrap();
        slot.cancel(id);
        assert_eq!(slot.reserve(), Err(FrameError::Busy));
        assert_eq!(slot.take(id), Err(FrameError::Stale));
        slot.deliver(id, 42);
        let next = slot.reserve().unwrap();
        assert_ne!(next, id);
        slot.cancel(id);
        slot.deliver(next, 43);
        assert_eq!(slot.take(next), Ok(Some(43)));
    }
}
