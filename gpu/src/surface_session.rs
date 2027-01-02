//! Safe presentation lifecycle around a platform-provided Surface.
//!
//! This is an adapter contract helper, not a native swapchain implementation.
//! A concrete platform surface must own its validated window lease.

use crate::api::{Surface, SurfaceConfiguration, SurfaceError, SurfaceSupport};
use crate::GpuError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceStatus { Unconfigured, Ready, Outdated, Lost, Unavailable }

/// Owns a concrete backend surface, preventing reconfiguration while a frame
/// is borrowed. Unpresented frames are discarded exactly once on drop.
pub struct SurfaceSession<S: Surface> {
    surface: S,
    configuration: Option<SurfaceConfiguration>,
    generation: u64,
    status: SurfaceStatus,
}

impl<S: Surface> SurfaceSession<S> {
    pub fn new(surface: S) -> Self {
        Self { surface, configuration: None, generation: 0, status: SurfaceStatus::Unconfigured }
    }

    pub fn support(&self) -> Result<SurfaceSupport, SurfaceError> { self.surface.support() }

    pub const fn status(&self) -> SurfaceStatus { self.status }
    pub const fn generation(&self) -> u64 { self.generation }
    pub const fn configuration(&self) -> Option<SurfaceConfiguration> { self.configuration }

    fn note_error(&mut self, error: SurfaceError) {
        self.status = match error {
            SurfaceError::Lost | SurfaceError::Device(_) => SurfaceStatus::Lost,
            SurfaceError::Outdated => SurfaceStatus::Outdated,
            SurfaceError::Unavailable => SurfaceStatus::Unavailable,
            SurfaceError::Timeout => self.status,
        };
    }

    /// Configure or resize through the concrete surface. A successful change
    /// advances the generation and permits acquisition. Invalid parameters do
    /// not mutate the backend.
    pub fn configure(&mut self, configuration: SurfaceConfiguration) -> Result<(), SurfaceError> {
        configuration.validate().map_err(SurfaceError::Device)?;
        let next = self.generation.checked_add(1).ok_or(SurfaceError::Device(GpuError::SizeOverflow))?;
        if let Err(error) = self.surface.configure(configuration) {
            self.note_error(error);
            if error == SurfaceError::Timeout { self.status = SurfaceStatus::Unavailable; }
            self.configuration = None;
            return Err(error);
        }
        self.configuration = Some(configuration);
        self.generation = next;
        self.status = SurfaceStatus::Ready;
        Ok(())
    }

    /// Mark a window unavailable (e.g. minimized). The concrete backend's
    /// resource-release policy remains its responsibility; no new frame will
    /// be acquired until configuration succeeds again.
    pub fn suspend(&mut self) {
        self.surface.suspend();
        self.status = SurfaceStatus::Unavailable;
        self.configuration = None;
    }

    pub fn acquire(&mut self) -> Result<FrameLease<'_, S>, SurfaceError> {
        match self.status {
            SurfaceStatus::Ready => {}
            SurfaceStatus::Outdated => return Err(SurfaceError::Outdated),
            SurfaceStatus::Lost => return Err(SurfaceError::Lost),
            SurfaceStatus::Unconfigured | SurfaceStatus::Unavailable => return Err(SurfaceError::Unavailable),
        }
        let frame = match self.surface.acquire() {
            Ok(frame) => frame,
            Err(error) => { self.note_error(error); return Err(error); }
        };
        Ok(FrameLease { session: self, frame: Some(frame) })
    }

    pub fn into_surface(self) -> S { self.surface }
}

/// Single outstanding frame. The mutable borrow prevents resize/present races
/// within the safe session; native implementations must also handle external
/// window loss independently.
pub struct FrameLease<'a, S: Surface> {
    session: &'a mut SurfaceSession<S>,
    frame: Option<S::Frame>,
}

impl<S: Surface> FrameLease<'_, S> {
    pub fn view(&self) -> Option<&S::View> {
        self.frame.as_ref().map(|frame| self.session.surface.view(frame))
    }

    pub fn generation(&self) -> u64 { self.session.generation }

    pub fn present(mut self) -> Result<(), SurfaceError> {
        let frame = self.frame.take().ok_or(SurfaceError::Outdated)?;
        match self.session.surface.present(frame) {
            Ok(()) => Ok(()),
            Err(error) => { self.session.note_error(error); Err(error) }
        }
    }

    pub fn discard(mut self) {
        if let Some(frame) = self.frame.take() { self.session.surface.discard(frame); }
    }
}

impl<S: Surface> Drop for FrameLease<'_, S> {
    fn drop(&mut self) {
        if let Some(frame) = self.frame.take() { self.session.surface.discard(frame); }
    }
}
