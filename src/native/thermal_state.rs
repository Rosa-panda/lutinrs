use std::sync::atomic::{AtomicU64, Ordering};
const CLOSED: u64 = 1 << 63;
const SEQUENCE_MAX: u32 = 0x7fff_ffff;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeThermalStatus {
    None,
    Light,
    Moderate,
    Severe,
    Critical,
    Emergency,
    Shutdown,
    Error,
    Unknown(i32),
}
impl From<i32> for NativeThermalStatus {
    fn from(value: i32) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Light,
            2 => Self::Moderate,
            3 => Self::Severe,
            4 => Self::Critical,
            5 => Self::Emergency,
            6 => Self::Shutdown,
            -1 => Self::Error,
            n => Self::Unknown(n),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeThermalSnapshot {
    /// Saturating change generation; never wraps to an older value.
    pub sequence: u32,
    pub status: Option<NativeThermalStatus>,
    pub closed: bool,
}
pub(crate) struct ThermalState {
    snapshot: AtomicU64,
    #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
    notifier: Option<super::NativeEventSender>,
    #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
    notify_errno: std::sync::atomic::AtomicI32,
}
impl ThermalState {
    pub fn new() -> Self {
        Self {
            snapshot: AtomicU64::new(0),
            #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
            notifier: None,
            #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
            notify_errno: std::sync::atomic::AtomicI32::new(0),
        }
    }
    #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
    pub fn new_notifying() -> std::io::Result<(Self, super::NativeEventCounter)> {
        let counter = super::NativeEventCounter::new()?;
        let mut state = Self::new();
        state.notifier = Some(counter.sender()?);
        Ok((state, counter))
    }
    #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
    pub fn notification_error(&self) -> Option<std::io::Error> {
        let errno = self.notify_errno.load(Ordering::Acquire);
        (errno != 0).then(|| std::io::Error::from_raw_os_error(errno))
    }
    fn notify(&self) {
        #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
        if let Some(sender) = &self.notifier {
            let mut result = sender.notify(core::num::NonZeroU64::MIN);
            if result.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::Interrupted) {
                result = sender.notify(core::num::NonZeroU64::MIN);
            }
            if let Err(error) = result {
                // Latch the first write failure; the read-only snapshot is still usable.
                let _ = self.notify_errno.compare_exchange(
                    0, error.raw_os_error().unwrap_or(5), Ordering::AcqRel, Ordering::Acquire,
                );
            }
        }
    }
    pub fn update(&self, raw: i32) {
        let changed = self
            .snapshot
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                if old & CLOSED != 0 {
                    return None;
                }
                let seq = (old >> 32) as u32;
                if seq != 0 && old as u32 as i32 == raw {
                    return None;
                }
                let next = seq.saturating_add(1).min(SEQUENCE_MAX);
                Some((u64::from(next) << 32) | u64::from(raw as u32))
            })
            .is_ok();
        if changed {
            self.notify();
        }
    }
    pub fn close(&self) {
        if self.snapshot.fetch_or(CLOSED, Ordering::AcqRel) & CLOSED == 0 {
            self.notify();
        }
    }
    pub fn snapshot(&self) -> NativeThermalSnapshot {
        let value = self.snapshot.load(Ordering::Acquire);
        let sequence = ((value & !CLOSED) >> 32) as u32;
        NativeThermalSnapshot {
            sequence,
            status: (sequence != 0).then(|| NativeThermalStatus::from(value as u32 as i32)),
            closed: value & CLOSED != 0,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_and_late_events_do_not_change_closed_state() {
        let state = ThermalState::new();
        assert_eq!(state.snapshot().status, None);
        state.update(0);
        state.update(0);
        assert_eq!(state.snapshot().sequence, 1);
        state.update(3);
        assert_eq!(state.snapshot().status, Some(NativeThermalStatus::Severe));
        state.close();
        let closed = state.snapshot();
        state.update(6);
        assert_eq!(state.snapshot(), closed);
        assert!(closed.closed);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn thermal_notifications_coalesce_only_updates_and_first_close() {
        let (state, mut counter) = ThermalState::new_notifying().unwrap();
        assert_eq!(counter.try_take().unwrap(), None);
        state.update(0);
        state.update(0);
        state.update(3);
        assert_eq!(counter.try_take().unwrap().unwrap().get(), 2);
        assert_eq!(state.snapshot().status, Some(NativeThermalStatus::Severe));
        assert_eq!(counter.try_take().unwrap(), None);
        state.close();
        state.close();
        state.update(6);
        assert_eq!(counter.try_take().unwrap().unwrap().get(), 1);
        assert!(state.snapshot().closed);
        assert_eq!(counter.try_take().unwrap(), None);
        assert!(state.notification_error().is_none());
    }

    #[test]
    fn concurrent_close_prevents_all_later_publication() {
        use std::sync::Arc;
        let state = Arc::new(ThermalState::new());
        let worker = Arc::clone(&state);
        let run = std::thread::spawn(move || {
            for i in 0..10_000 {
                worker.update(i % 7);
            }
        });
        state.close();
        let snapshot = state.snapshot();
        run.join().unwrap();
        assert_eq!(state.snapshot(), snapshot);
        assert!(snapshot.closed);
    }
}
