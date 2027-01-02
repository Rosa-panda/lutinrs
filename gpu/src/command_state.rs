//! Shared validation and retirement helpers for native command implementations.
//! No completion is inferred from CPU time, submission order or a handle drop.
use crate::{BufferDescriptor, BufferUsage, GpuError};
use crate::api::DrawRange;
use std::collections::VecDeque;

fn invalid(text: &'static str) -> GpuError { GpuError::InvalidDescriptor(text) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncoderPhase { Idle, Render, Compute, Finished }

/// Reusable pass/command transition validation. It does not create native
/// commands or replace the backend's resource identity/feature checks.
#[derive(Clone, Copy, Debug)]
pub struct CommandState {
    phase: EncoderPhase,
    pipeline: bool,
    index: bool,
}

impl Default for CommandState {
    fn default() -> Self { Self { phase: EncoderPhase::Idle, pipeline: false, index: false } }
}

impl CommandState {
    pub const fn phase(self) -> EncoderPhase { self.phase }

    fn require(self, phase: EncoderPhase) -> Result<(), GpuError> {
        if self.phase != phase { return Err(invalid("command issued outside required encoder phase")); }
        Ok(())
    }

    fn begin(&mut self, phase: EncoderPhase) -> Result<(), GpuError> {
        self.require(EncoderPhase::Idle)?;
        self.phase = phase;
        self.pipeline = false;
        self.index = false;
        Ok(())
    }

    pub fn begin_render(&mut self) -> Result<(), GpuError> { self.begin(EncoderPhase::Render) }
    pub fn begin_compute(&mut self) -> Result<(), GpuError> { self.begin(EncoderPhase::Compute) }

    pub fn bind_render_pipeline(&mut self) -> Result<(), GpuError> {
        self.require(EncoderPhase::Render)?;
        self.pipeline = true;
        Ok(())
    }

    pub fn bind_compute_pipeline(&mut self) -> Result<(), GpuError> {
        self.require(EncoderPhase::Compute)?;
        self.pipeline = true;
        Ok(())
    }

    pub fn bind_index(&mut self) -> Result<(), GpuError> {
        self.require(EncoderPhase::Render)?;
        self.index = true;
        Ok(())
    }

    pub fn draw(self, vertices: DrawRange, instances: DrawRange) -> Result<(), GpuError> {
        self.require(EncoderPhase::Render)?;
        if !self.pipeline { return Err(invalid("draw requires render pipeline")); }
        vertices.validate()?;
        instances.validate()
    }

    pub fn draw_indexed(self, indices: DrawRange, instances: DrawRange) -> Result<(), GpuError> {
        if !self.index { return Err(invalid("indexed draw requires index buffer")); }
        self.draw(indices, instances)
    }

    pub fn dispatch(self, groups: [u32; 3], limits: [u32; 3]) -> Result<(), GpuError> {
        self.require(EncoderPhase::Compute)?;
        if !self.pipeline || groups.into_iter().zip(limits).any(|(count, limit)| count == 0 || count > limit) {
            return Err(invalid("compute dispatch missing pipeline or outside group limits"));
        }
        Ok(())
    }

    pub fn copy(self) -> Result<(), GpuError> { self.require(EncoderPhase::Idle) }

    fn end(&mut self, phase: EncoderPhase) -> Result<(), GpuError> {
        self.require(phase)?;
        self.phase = EncoderPhase::Idle;
        self.pipeline = false;
        self.index = false;
        Ok(())
    }

    pub fn end_render(&mut self) -> Result<(), GpuError> { self.end(EncoderPhase::Render) }
    pub fn end_compute(&mut self) -> Result<(), GpuError> { self.end(EncoderPhase::Compute) }

    pub fn finish(&mut self) -> Result<(), GpuError> {
        self.require(EncoderPhase::Idle)?;
        self.phase = EncoderPhase::Finished;
        Ok(())
    }
}

/// Shared checked buffer copy plan. The backend must supply whether both
/// resources refer to the same allocation and must still check native usage,
/// transfer alignment and any device-specific requirements.
pub fn validate_buffer_copy(
    source: BufferDescriptor, source_offset: u64,
    destination: BufferDescriptor, destination_offset: u64,
    size: u64, same_buffer: bool,
) -> Result<(), GpuError> {
    if !source.usage().contains(BufferUsage::COPY_SOURCE)
        || !destination.usage().contains(BufferUsage::COPY_DESTINATION) {
        return Err(invalid("buffer copy usage mismatch"));
    }
    source.validate_range(source_offset, size)?;
    destination.validate_range(destination_offset, size)?;
    if same_buffer {
        let a_end = source_offset.checked_add(size).ok_or(GpuError::SizeOverflow)?;
        let b_end = destination_offset.checked_add(size).ok_or(GpuError::SizeOverflow)?;
        if source_offset < b_end && destination_offset < a_end {
            return Err(invalid("overlapping same-buffer copy"));
        }
    }
    Ok(())
}

/// Monotonic retirement queue for a single ordered native submission stream.
/// The caller owns the native synchronization and must only advance completion
/// after the corresponding GPU work is known complete. On ambiguous waits,
/// retain this queue instead of releasing any pending resources.
pub struct RetirementQueue<T> {
    completed: u64,
    pending: VecDeque<(u64, T)>,
}

impl<T> Default for RetirementQueue<T> {
    fn default() -> Self { Self { completed: 0, pending: VecDeque::new() } }
}

impl<T> RetirementQueue<T> {
    pub const fn completed(&self) -> u64 { self.completed }
    pub fn pending_count(&self) -> usize { self.pending.len() }

    /// Hold an opaque native owner through its final (ordered) submission.
    /// On validation error ownership is returned to the caller rather than
    /// dropping a resource that may still be referenced by native work.
    pub fn retain(&mut self, serial: u64, resource: T) -> Result<(), (GpuError, T)> {
        if serial <= self.completed || self.pending.back().is_some_and(|(last, _)| serial < *last) {
            return Err((invalid("retirement serial is completed or out of order"), resource));
        }
        self.pending.push_back((serial, resource));
        Ok(())
    }

    /// Return owners eligible for release after a native completion receipt.
    /// This method does not wait for or query the GPU itself.
    pub fn retire_through(&mut self, completed: u64) -> Result<Vec<T>, GpuError> {
        if completed < self.completed { return Err(invalid("completion serial moved backwards")); }
        self.completed = completed;
        let mut retired = Vec::new();
        while self.pending.front().is_some_and(|(serial, _)| *serial <= completed) {
            if let Some((_, resource)) = self.pending.pop_front() { retired.push(resource); }
        }
        Ok(retired)
    }
}

// A lost completion contract cannot safely release potentially in-use native
// owners. Normal adapters drain with a confirmed completion receipt before
// dropping the queue; dropping an undrained queue deliberately quarantines.
impl<T> Drop for RetirementQueue<T> {
    fn drop(&mut self) {
        while let Some((_, owner)) = self.pending.pop_front() { std::mem::forget(owner); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_state_and_draw_validation() {
        let mut state = CommandState::default();
        assert!(state.begin_render().is_ok());
        let one = DrawRange { first: 0, count: 1 };
        assert!(state.draw(one, one).is_err());
        assert!(state.bind_render_pipeline().is_ok());
        assert!(state.draw(one, one).is_ok());
        assert!(state.draw_indexed(one, one).is_err());
        state.bind_index().unwrap();
        assert!(state.draw_indexed(one, one).is_ok());
        assert!(state.copy().is_err());
        state.end_render().unwrap();
        state.begin_compute().unwrap();
        state.bind_compute_pipeline().unwrap();
        assert!(state.dispatch([1, 2, 3], [4, 4, 4]).is_ok());
        assert!(state.dispatch([1, 5, 1], [4, 4, 4]).is_err());
        state.end_compute().unwrap();
        state.finish().unwrap();
        assert!(state.begin_render().is_err());
    }

    #[test]
    fn completion_retains_pending_owners() {
        let mut queue = RetirementQueue::default();
        queue.retain(1, "a").unwrap();
        queue.retain(3, "b").unwrap();
        queue.retain(3, "c").unwrap();
        assert_eq!(queue.retire_through(1).unwrap(), ["a"]);
        assert_eq!(queue.pending_count(), 2);
        assert_eq!(queue.retain(1, "returned").unwrap_err().1, "returned");
        assert!(queue.retire_through(0).is_err());
        assert_eq!(queue.retire_through(3).unwrap(), ["b", "c"]);
    }

    #[test]
    fn copy_ranges_and_overlap() {
        let usage = BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION;
        let buffer = BufferDescriptor::new(64, usage).unwrap();
        assert!(validate_buffer_copy(buffer, 0, buffer, 32, 32, true).is_ok());
        assert!(validate_buffer_copy(buffer, 0, buffer, 16, 32, true).is_err());
        assert!(validate_buffer_copy(buffer, 0, buffer, 33, 32, false).is_err());
    }
}
