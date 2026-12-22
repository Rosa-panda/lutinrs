//! Optional control-thread gate for one native callback's app PCM ring.
use super::{PcmConsumer, PcmSample};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

const MODE_MASK: usize = 3;
const SUSPENDED: usize = 0;
const RESUMED: usize = 1;
const RETIRED: usize = 2;

struct Shared {
    command: AtomicUsize,
    observed: AtomicUsize,
    attached: AtomicBool,
    silence: AtomicUsize,
}

/// Unique control for one opt-in AAudio output gate. Dropping permanently
/// blocks app PCM on that callback; it does not stop the native stream.
pub struct AudioRenderControl(Arc<Shared>);
pub(super) struct AudioRenderGate {
    shared: Arc<Shared>,
}

pub(super) fn render_gate() -> (AudioRenderControl, AudioRenderGate) {
    let shared = Arc::new(Shared {
        command: AtomicUsize::new(SUSPENDED),
        observed: AtomicUsize::new(usize::MAX),
        attached: AtomicBool::new(true),
        silence: AtomicUsize::new(0),
    });
    (
        AudioRenderControl(Arc::clone(&shared)),
        AudioRenderGate { shared },
    )
}

impl AudioRenderControl {
    /// Resume only after the app has reconciled its own focus and lifecycle
    /// and stopped old production. Wait for ready_for_new_pcm before feeding.
    pub fn resume(&mut self) -> bool {
        self.change(RESUMED)
    }

    /// New callback buffers become silent once this command is observed.
    pub fn suspend(&mut self) -> bool {
        self.change(SUSPENDED)
    }

    pub fn retire(&mut self) {
        self.0.command.store(RETIRED, Ordering::Release);
    }

    /// True only after the native callback crosses the exact current resume
    /// boundary and discards queued older PCM. Not a hardware timestamp.
    pub fn ready_for_new_pcm(&self) -> bool {
        let command = self.0.command.load(Ordering::Acquire);
        command & MODE_MASK == RESUMED
            && self.0.observed.load(Ordering::Acquire) == command
            && self.0.attached.load(Ordering::Acquire)
    }

    /// Callback frames deliberately suppressed (wrapping, not underruns).
    pub fn suppressed_frames(&self) -> usize {
        self.0.silence.load(Ordering::Relaxed)
    }

    fn change(&mut self, mode: usize) -> bool {
        let old = self.0.command.load(Ordering::Relaxed);
        if old & MODE_MASK == RETIRED || !self.0.attached.load(Ordering::Acquire) {
            return false;
        }
        if old & MODE_MASK == mode {
            return true;
        }
        let Some(epoch) = (old & !MODE_MASK).checked_add(MODE_MASK + 1) else {
            self.retire();
            return false;
        };
        self.0.command.store(epoch | mode, Ordering::Release);
        true
    }
}

impl Drop for AudioRenderControl {
    fn drop(&mut self) {
        self.retire();
    }
}

impl AudioRenderGate {
    pub(super) fn allow<T: PcmSample>(&self, consumer: &mut PcmConsumer<T>, frames: usize) -> bool {
        let command = self.shared.command.load(Ordering::Acquire);
        // Only this single native data callback updates observed.
        let observed = self.shared.observed.load(Ordering::Relaxed);
        if command == observed
            && command & MODE_MASK == RESUMED
            && self.shared.attached.load(Ordering::Acquire)
        {
            return true;
        }
        consumer.discard_pending();
        self.shared.silence.fetch_add(frames, Ordering::Relaxed);
        if command != observed {
            self.shared.observed.store(command, Ordering::Release);
        }
        false
    }

    pub(super) fn detach(&self) {
        self.shared.attached.store(false, Ordering::Release);
    }
}

/// Status of an explicitly requested app output permit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppOutputPermit {
    NotAttached,
    Ineligible,
    AwaitingCallback,
    Ready,
    Unavailable,
}

#[derive(Default)]
pub(crate) struct SessionRenderGate {
    control: Option<AudioRenderControl>,
}

impl SessionRenderGate {
    /// Takes ownership without opening the callback. On rejection the
    /// consumed new control drops, permanently silencing that stream.
    pub(crate) fn attach(&mut self, mut control: AudioRenderControl) -> bool {
        if self.control.is_some() || !control.suspend() {
            return false;
        }
        self.control = Some(control);
        true
    }

    pub(crate) fn arm(&mut self, eligible: bool) -> AppOutputPermit {
        let Some(control) = &mut self.control else { return AppOutputPermit::NotAttached; };
        if !eligible {
            control.suspend();
            return AppOutputPermit::Ineligible;
        }
        if !control.resume() {
            return AppOutputPermit::Unavailable;
        }
        if control.ready_for_new_pcm() {
            AppOutputPermit::Ready
        } else {
            AppOutputPermit::AwaitingCallback
        }
    }

    pub(crate) fn ready(&self) -> bool {
        self.control.as_ref().is_some_and(AudioRenderControl::ready_for_new_pcm)
    }

    pub(crate) fn suspend(&mut self) {
        if let Some(control) = &mut self.control {
            control.suspend();
        }
    }

    pub(crate) fn on_focus_notice(&mut self, change: crate::raw::android::FocusChange) {
        use crate::raw::android::FocusChange::*;
        match change {
            Gain => {},
            Loss => self.retire(),
            LossTransient | LossCanDuck | Unknown(_) => self.suspend(),
        }
    }

    pub(crate) fn retire(&mut self) {
        // AudioRenderControl's destructor marks its native gate terminal.
        drop(self.control.take());
    }
}

impl Drop for AudioRenderGate {
    fn drop(&mut self) {
        self.detach();
    }
}

#[cfg(test)]
#[test]
fn resume_boundary_discards_older_pcm_and_terminal_gate_never_revives() {
    let (mut control, gate) = render_gate();
    let (mut producer, mut consumer) = super::pcm_ring::<i16>(16, 2).unwrap();
    producer.push(&[1, 1, 2, 2]).unwrap();
    assert!(!gate.allow(&mut consumer, 2));
    assert_eq!(producer.free_frames(), 16);
    assert!(control.resume() && !control.ready_for_new_pcm());
    producer.push(&[3, 3]).unwrap();
    assert!(!gate.allow(&mut consumer, 2));
    assert!(control.ready_for_new_pcm());
    producer.push(&[4, 4]).unwrap();
    assert!(gate.allow(&mut consumer, 2));
    let mut output = [0; 4];
    assert_eq!(consumer.render(&mut output), Ok(1));
    assert_eq!(output, [4, 4, 0, 0]);
    assert!(control.suspend() && control.resume());
    producer.push(&[5, 5]).unwrap();
    assert!(!gate.allow(&mut consumer, 2));
    assert_eq!(producer.free_frames(), 16);
    control.retire();
    assert!(!control.resume() && !control.ready_for_new_pcm());
    assert!(!gate.allow(&mut consumer, 2));
    assert_eq!(control.suppressed_frames(), 8);
    gate.detach();
    assert!(!control.suspend());
}


#[cfg(test)]
#[test]
fn session_render_attachment_never_opens_without_an_explicit_permit() {
    use crate::raw::android::FocusChange;
    let (control, gate) = render_gate();
    let (other, other_gate) = render_gate();
    let mut session = SessionRenderGate::default();
    let (mut producer, mut consumer) = super::pcm_ring::<i16>(16, 1).unwrap();
    assert_eq!(session.arm(true), AppOutputPermit::NotAttached);
    assert!(session.attach(control));
    assert!(!session.attach(other));
    assert!(!other_gate.allow(&mut consumer, 1));
    assert_eq!(session.arm(false), AppOutputPermit::Ineligible);
    assert!(!session.ready());
    producer.push(&[9]).unwrap();
    assert!(!gate.allow(&mut consumer, 1));
    assert_eq!(producer.free_frames(), 16);
    assert_eq!(session.arm(true), AppOutputPermit::AwaitingCallback);
    assert!(!gate.allow(&mut consumer, 1));
    assert!(session.ready());
    assert_eq!(session.arm(true), AppOutputPermit::Ready);
    session.on_focus_notice(FocusChange::LossCanDuck);
    session.on_focus_notice(FocusChange::Gain);
    assert!(!session.ready());
    producer.push(&[11]).unwrap();
    assert!(!gate.allow(&mut consumer, 1));
    assert_eq!(producer.free_frames(), 16);
    assert!(!session.ready());
    assert_eq!(session.arm(true), AppOutputPermit::AwaitingCallback);
    session.on_focus_notice(FocusChange::Loss);
    session.on_focus_notice(FocusChange::Gain);
    assert_eq!(session.arm(true), AppOutputPermit::NotAttached);
    assert!(!gate.allow(&mut consumer, 1));
}

#[cfg(test)]
#[test]
fn a_detached_callback_cannot_be_bound_or_armed() {
    let (control, gate) = render_gate();
    let mut session = SessionRenderGate::default();
    gate.detach();
    assert!(!session.attach(control));
    let (control, gate) = render_gate();
    assert!(session.attach(control));
    gate.detach();
    assert_eq!(session.arm(true), AppOutputPermit::Unavailable);
    assert!(!session.ready());
    session.retire();
    let (replacement, replacement_gate) = render_gate();
    assert!(session.attach(replacement));
    assert!(!session.ready());
    assert_eq!(session.arm(true), AppOutputPermit::AwaitingCallback);
    let (_, mut consumer) = super::pcm_ring::<i16>(16, 1).unwrap();
    assert!(!gate.allow(&mut consumer, 1));
    assert!(!session.ready());
    assert!(!replacement_gate.allow(&mut consumer, 1));
    assert!(session.ready());
}
