//! Wake an app control loop on significant AAudio stream changes only.
use crate::native::{NativeEventCounter, NativeEventSender};
use core::{
    num::NonZeroU64,
    sync::atomic::{AtomicBool, AtomicI32, Ordering},
};
use std::{io, os::fd::OwnedFd, sync::Arc};

/// Sticky fault reported by this app's stream callback. It is not an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCallbackFault {
    InvalidDataBuffer,
    Native(i32),
}

/// State latched for this one output stream. Eventfd readiness is advisory;
/// the fault and retirement values remain available after the wake is drained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioNoticeSnapshot {
    pub wake: bool,
    pub fault: Option<AudioCallbackFault>,
    /// The Rust controller has stopped accepting playback operations.
    /// Does not assert that native device resources were closed successfully.
    pub retired: bool,
}

#[derive(Default)]
struct Shared {
    code: AtomicI32,
    invalid: AtomicBool,
    retired: AtomicBool,
}
/// Receive-only control stream for an optional app-owned AAudio notification.
/// This does not execute application code on the audio callback thread.
pub struct AudioOutputNotices {
    source: NativeEventCounter,
    shared: Arc<Shared>,
}
pub(super) struct Publisher {
    sender: NativeEventSender,
    shared: Arc<Shared>,
}
pub(super) fn channel() -> io::Result<(Publisher, AudioOutputNotices)> {
    let source = NativeEventCounter::new()?;
    let sender = source.sender()?;
    let shared = Arc::new(Shared::default());
    Ok((
        Publisher {
            sender,
            shared: shared.clone(),
        },
        AudioOutputNotices { source, shared },
    ))
}
impl AudioOutputNotices {
    /// The app can register this duplicate on its own Looper. Drain the
    /// notification through this type; dropping the sender doesn't produce EOF.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.source.try_clone_poll_fd()
    }

    pub fn drain(&mut self) -> io::Result<AudioNoticeSnapshot> {
        let wake = self.source.try_take()?.is_some();
        let retired = self.shared.retired.load(Ordering::Acquire);
        let fault = if self.shared.invalid.load(Ordering::Acquire) {
            Some(AudioCallbackFault::InvalidDataBuffer)
        } else {
            let code = self.shared.code.load(Ordering::Acquire);
            (code != 0).then_some(AudioCallbackFault::Native(code))
        };
        Ok(AudioNoticeSnapshot {
            wake,
            fault,
            retired,
        })
    }
}
impl Publisher {
    #[inline]
    fn wake(&self) {
        // No callback allocation, lock, blocking writes or user code. The
        // atomic state persists even if this rare advisory syscall fails.
        let _ = self.sender.notify(NonZeroU64::MIN);
    }

    pub(super) fn fault(&self, fault: AudioCallbackFault) {
        if self.shared.retired.load(Ordering::Acquire) {
            return;
        }
        match fault {
            AudioCallbackFault::InvalidDataBuffer => {
                self.shared.invalid.store(true, Ordering::Release);
            }
            AudioCallbackFault::Native(code) if code != 0 => {
                self.shared.code.store(code, Ordering::Release);
            }
            AudioCallbackFault::Native(_) => return,
        }
        self.wake();
    }

    pub(super) fn retire(&self) {
        if !self.shared.retired.swap(true, Ordering::AcqRel) {
            self.wake();
        }
    }
}
impl Drop for Publisher {
    fn drop(&mut self) {
        self.retire();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_eventfd_wakes_for_fault_and_retirement_with_sticky_state() {
        let (publish, mut notices) = channel().unwrap();
        assert!(notices.try_clone_poll_fd().is_ok());
        assert_eq!(
            notices.drain().unwrap(),
            AudioNoticeSnapshot {
                wake: false,
                fault: None,
                retired: false
            }
        );
        std::thread::spawn(move || {
            publish.fault(AudioCallbackFault::Native(-899));
            publish.fault(AudioCallbackFault::InvalidDataBuffer);
            publish.retire();
            publish.fault(AudioCallbackFault::Native(-896));
        })
        .join()
        .unwrap();
        let event = notices.drain().unwrap();
        assert!(event.wake && event.retired);
        assert_eq!(event.fault, Some(AudioCallbackFault::InvalidDataBuffer));
        assert_eq!(
            notices.drain().unwrap(),
            AudioNoticeSnapshot {
                wake: false,
                ..event
            }
        );
    }

    #[test]
    fn no_fault_is_invented_on_clean_close() {
        let (publish, mut notices) = channel().unwrap();
        publish.fault(AudioCallbackFault::Native(0));
        assert!(!notices.drain().unwrap().wake);
        drop(publish);
        assert_eq!(
            notices.drain().unwrap(),
            AudioNoticeSnapshot {
                wake: true,
                fault: None,
                retired: true
            }
        );
    }
}
