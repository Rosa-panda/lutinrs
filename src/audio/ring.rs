//! Bounded, preallocated, single-producer/single-consumer interleaved PCM.
//! Transfer exactly whole frames; no lock, allocation or system call during
//! push/render. One endpoint on each thread, not a multi-producer queue.
use core::{
    cell::UnsafeCell,
    ptr,
    sync::atomic::{AtomicUsize, Ordering},
};
use std::sync::Arc;

mod sealed {
    pub trait Sealed {}
    impl Sealed for i16 {}
    impl Sealed for f32 {}
}
/// Only the two ordinary NDK PCM sample representations are accepted.
pub trait PcmSample: sealed::Sealed + Copy + Send + Sync + 'static {
    const ZERO: Self;
    const FORMAT: i32;
}
impl PcmSample for i16 {
    const ZERO: Self = 0;
    const FORMAT: i32 = 1;
}
impl PcmSample for f32 {
    const ZERO: Self = 0.0;
    const FORMAT: i32 = 2;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmRingError {
    InvalidCapacity,
    Allocation,
    PartialFrame,
}
impl core::fmt::Display for PcmRingError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidCapacity => {
                "expected a bounded power-of-two frame capacity and 1..=8 channels"
            }
            Self::Allocation => "PCM ring allocation failed",
            Self::PartialFrame => "PCM sample count does not contain complete interleaved frames",
        })
    }
}
impl std::error::Error for PcmRingError {}

#[repr(align(64))]
struct Cursor(AtomicUsize);
struct Ring<T: PcmSample> {
    data: Box<[UnsafeCell<T>]>,
    frames: usize,
    channels: usize,
    head: Cursor,
    tail: Cursor,
}
// SAFETY: only one Producer writes slots and one Consumer reads them. Head
// is published after writes (Release), Consumer acquires it before reading.
// Tail is released after reads; Producer acquires it before reusing slots.
// The occupancy never exceeds capacity, so the live readable and writable
// regions do not overlap. Endpoints are non-cloneable and require &mut.
unsafe impl<T: PcmSample> Sync for Ring<T> {}

pub struct PcmProducer<T: PcmSample>(Arc<Ring<T>>);
pub struct PcmConsumer<T: PcmSample>(Arc<Ring<T>>);

/// Allocate all PCM storage before audio playback. Capacity is in frames,
/// not samples. Maximum capacity is 2^20 frames and at most 8 channels.
pub fn pcm_ring<T: PcmSample>(
    frames: usize,
    channels: usize,
) -> Result<(PcmProducer<T>, PcmConsumer<T>), PcmRingError> {
    if !frames.is_power_of_two() || frames > 1 << 20 || !(1..=8).contains(&channels) {
        return Err(PcmRingError::InvalidCapacity);
    }
    let samples = frames
        .checked_mul(channels)
        .ok_or(PcmRingError::InvalidCapacity)?;
    let mut storage = Vec::new();
    storage
        .try_reserve_exact(samples)
        .map_err(|_| PcmRingError::Allocation)?;
    storage.resize_with(samples, || UnsafeCell::new(T::ZERO));
    let inner = Arc::new(Ring {
        data: storage.into_boxed_slice(),
        frames,
        channels,
        head: Cursor(AtomicUsize::new(0)),
        tail: Cursor(AtomicUsize::new(0)),
    });
    Ok((PcmProducer(Arc::clone(&inner)), PcmConsumer(inner)))
}
impl<T: PcmSample> PcmProducer<T> {
    pub fn channels(&self) -> usize {
        self.0.channels
    }
    pub fn capacity_frames(&self) -> usize {
        self.0.frames
    }
    /// Conservative free frames at this instant. Never blocks.
    pub fn free_frames(&self) -> usize {
        let head = self.0.head.0.load(Ordering::Relaxed);
        let tail = self.0.tail.0.load(Ordering::Acquire);
        self.0.frames.saturating_sub(head.wrapping_sub(tail))
    }
    /// Accept a prefix of whole frames, up to available capacity. The
    /// unwritten suffix stays with the caller (no silent overwrite).
    pub fn push(&mut self, data: &[T]) -> Result<usize, PcmRingError> {
        let ring = &self.0;
        if !data.len().is_multiple_of(ring.channels) {
            return Err(PcmRingError::PartialFrame);
        }
        let head = ring.head.0.load(Ordering::Relaxed);
        let tail = ring.tail.0.load(Ordering::Acquire);
        let count =
            (data.len() / ring.channels).min(ring.frames.saturating_sub(head.wrapping_sub(tail)));
        let index = head & (ring.frames - 1);
        let first = count.min(ring.frames - index);
        let second = count - first;
        // SAFETY: each contiguous range is in the initialized UnsafeCell
        // allocation. Acquiring tail ensures these slots are no longer read
        // by the consumer. Source slice cannot alias the private allocation.
        unsafe {
            let base = ring.data.as_ptr().cast::<T>().cast_mut();
            ptr::copy_nonoverlapping(
                data.as_ptr(),
                base.add(index * ring.channels),
                first * ring.channels,
            );
            ptr::copy_nonoverlapping(
                data.as_ptr().add(first * ring.channels),
                base,
                second * ring.channels,
            );
        }
        // Publish completed whole frames after data writes.
        ring.head
            .0
            .store(head.wrapping_add(count), Ordering::Release);
        Ok(count)
    }
}
impl<T: PcmSample> PcmConsumer<T> {
    pub fn channels(&self) -> usize {
        self.0.channels
    }
    /// Fill the entire output slice, padding underruns with zero samples.
    /// Return real PCM frames consumed. Never block the audio callback.
    pub fn render(&mut self, output: &mut [T]) -> Result<usize, PcmRingError> {
        let ring = &self.0;
        if !output.len().is_multiple_of(ring.channels) {
            return Err(PcmRingError::PartialFrame);
        }
        let tail = ring.tail.0.load(Ordering::Relaxed);
        let head = ring.head.0.load(Ordering::Acquire);
        let count = (output.len() / ring.channels).min(head.wrapping_sub(tail).min(ring.frames));
        let index = tail & (ring.frames - 1);
        let first = count.min(ring.frames - index);
        let second = count - first;
        // SAFETY: head Acquire observes fully published initialized frames.
        // Producer cannot reuse these slots until tail Release below.
        unsafe {
            let base = ring.data.as_ptr().cast::<T>();
            ptr::copy_nonoverlapping(
                base.add(index * ring.channels),
                output.as_mut_ptr(),
                first * ring.channels,
            );
            ptr::copy_nonoverlapping(
                base,
                output.as_mut_ptr().add(first * ring.channels),
                second * ring.channels,
            );
        }
        ring.tail
            .0
            .store(tail.wrapping_add(count), Ordering::Release);
        output[count * ring.channels..].fill(T::ZERO);
        Ok(count)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_wrap_partial_and_silence() {
        let (mut p, mut c) = pcm_ring::<i16>(4, 2).unwrap();
        assert_eq!(p.push(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), Ok(4));
        assert_eq!(p.free_frames(), 0);
        assert_eq!(p.push(&[11, 12]), Ok(0));
        let mut first = [0; 4];
        assert_eq!(c.render(&mut first), Ok(2));
        assert_eq!(first, [1, 2, 3, 4]);
        assert_eq!(p.push(&[9, 10, 11, 12]), Ok(2));
        let mut last = [99; 10];
        assert_eq!(c.render(&mut last), Ok(4));
        assert_eq!(last, [5, 6, 7, 8, 9, 10, 11, 12, 0, 0]);
        assert_eq!(p.push(&[1]), Err(PcmRingError::PartialFrame));
        assert_eq!(c.render(&mut [0; 1]), Err(PcmRingError::PartialFrame));
    }
    #[test]
    fn cursor_wrap_at_usize_max() {
        let (mut p, mut c) = pcm_ring::<i16>(4, 1).unwrap();
        p.0.head.0.store(usize::MAX - 1, Ordering::Relaxed);
        p.0.tail.0.store(usize::MAX - 1, Ordering::Relaxed);
        assert_eq!(p.push(&[1, 2, 3, 4]), Ok(4));
        let mut out = [0; 5];
        assert_eq!(c.render(&mut out), Ok(4));
        assert_eq!(out, [1, 2, 3, 4, 0]);
        assert_eq!(p.free_frames(), 4);
    }
    #[test]
    fn independent_threads_preserve_every_frame_in_order() {
        let (mut p, mut c) = pcm_ring::<i16>(64, 2).unwrap();
        let total = 100_000usize;
        let producer = std::thread::spawn(move || {
            let mut n = 0usize;
            while n < total {
                let a = n as i16;
                if p.push(&[a, !a]).unwrap() == 1 {
                    n += 1;
                } else {
                    std::thread::yield_now();
                }
            }
        });
        let mut n = 0usize;
        let mut frame = [0; 32];
        while n < total {
            let count = c.render(&mut frame).unwrap();
            if count == 0 {
                std::thread::yield_now();
                continue;
            }
            for i in 0..count {
                let expected = (n + i) as i16;
                assert_eq!([frame[i * 2], frame[i * 2 + 1]], [expected, !expected]);
            }
            assert!(frame[count * 2..].iter().all(|x| *x == 0));
            n += count;
        }
        producer.join().unwrap();
        assert_eq!(n, total);
    }
    #[test]
    fn float_pcm_and_invalid_sizes() {
        assert!(matches!(
            pcm_ring::<f32>(3, 1),
            Err(PcmRingError::InvalidCapacity)
        ));
        assert!(matches!(
            pcm_ring::<i16>(4, 0),
            Err(PcmRingError::InvalidCapacity)
        ));
        let (mut p, mut c) = pcm_ring::<f32>(2, 1).unwrap();
        assert_eq!(p.push(&[0.25, -0.5]), Ok(2));
        let mut output = [99.; 3];
        assert_eq!(c.render(&mut output), Ok(2));
        assert_eq!(output, [0.25, -0.5, 0.]);
    }
}
