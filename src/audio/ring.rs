//! Bounded, preallocated, single-producer/single-consumer interleaved PCM.
//! Transfer exactly whole frames; no lock, allocation or system call during
//! push/render. One endpoint on each thread, not a multi-producer queue.
use core::{
    cell::UnsafeCell,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::sync::Arc;

mod sealed {
    pub trait Sealed {
        const FRAMEWORK_ENCODING: i32;
    }
    impl Sealed for i16 {
        const FRAMEWORK_ENCODING: i32 = 2; // AudioFormat.ENCODING_PCM_16BIT
    }
    impl Sealed for f32 {
        const FRAMEWORK_ENCODING: i32 = 4; // AudioFormat.ENCODING_PCM_FLOAT
    }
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
#[non_exhaustive]
pub enum PcmRingError {
    InvalidCapacity,
    Allocation,
    PartialFrame,
    InputClosed,
}
impl core::fmt::Display for PcmRingError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::InvalidCapacity => {
                "expected a bounded power-of-two frame capacity and 1..=8 channels"
            }
            Self::Allocation => "PCM ring allocation failed",
            Self::PartialFrame => "PCM sample count does not contain complete interleaved frames",
            Self::InputClosed => "PCM input has retired; open a new stream and producer",
        })
    }
}
impl std::error::Error for PcmRingError {}

/// A direct generation batch did not become visible to the consumer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PcmGenerateError<E> {
    Ring(PcmRingError),
    Generate(E),
}
impl<E> From<PcmRingError> for PcmGenerateError<E> {
    fn from(error: PcmRingError) -> Self {
        Self::Ring(error)
    }
}
impl<E: core::fmt::Display> core::fmt::Display for PcmGenerateError<E> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Ring(error) => core::fmt::Display::fmt(error, f),
            Self::Generate(error) => write!(f, "PCM generator failed: {error}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for PcmGenerateError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Ring(error) => Some(error),
            Self::Generate(error) => Some(error),
        }
    }
}

#[repr(align(64))]
struct Cursor(AtomicUsize);

// Zero means no request. A tag and the low cursor bits fit in a single
// native word even on LP32. The live queue is far shorter than the modulus.
const DISCARD_TAG: usize = 1 << (usize::BITS - 1);
const DISCARD_TRACKED: usize = DISCARD_TAG >> 1;
const DISCARD_CURSOR_MASK: usize = DISCARD_TRACKED - 1;
const RECEIPT_IDLE: usize = 0;
const RECEIPT_WAITING: usize = 1;
const RECEIPT_DONE: usize = 2;
const RECEIPT_ABANDONED: usize = 3;
struct Ring<T: PcmSample> {
    data: Box<[UnsafeCell<T>]>,
    frames: usize,
    channels: usize,
    head: Cursor,
    tail: Cursor,
    discard: Cursor,
    software_discarded: AtomicUsize,
    receipt_state: AtomicUsize,
    receipt_frames: AtomicUsize,
    input_closed: AtomicBool,
}
// SAFETY: only one Producer writes slots and one Consumer reads them. Head
// is published after writes (Release), Consumer acquires it before reading.
// Tail is released after reads; Producer acquires it before reusing slots.
// The occupancy never exceeds capacity, so the live readable and writable
// regions do not overlap. Endpoints are non-cloneable and require &mut.
unsafe impl<T: PcmSample> Sync for Ring<T> {}

pub struct PcmProducer<T: PcmSample>(Arc<Ring<T>>);
pub struct PcmConsumer<T: PcmSample>(Arc<Ring<T>>);

/// An observed result for software discard in this exact ring generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmDiscardObservation {
    Pending,
    /// The consumer passed this request's cutoff. Count is what this
    /// render discarded, including any coalesced later untracked request.
    /// A zero result is acknowledged too.
    Applied { skipped_frames: usize },
    /// The ring closed before this receipt could observe an acknowledgement.
    /// An in-flight callback may already have rendered or discarded frames.
    Retired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PcmDiscardRequestError {
    Busy,
    InputClosed,
}

impl core::fmt::Display for PcmDiscardRequestError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Busy => "a PCM discard receipt is still outstanding",
            Self::InputClosed => "PCM input has retired",
        })
    }
}
impl std::error::Error for PcmDiscardRequestError {}

/// Nonblocking receipt for one app-owned software discard request.
/// Neither holding nor polling this changes the native device buffer.
pub struct PcmDiscardReceipt<T: PcmSample> {
    ring: Arc<Ring<T>>,
    result: Option<PcmDiscardObservation>,
}

impl<T: PcmSample> PcmDiscardReceipt<T> {
    pub fn poll(&mut self) -> PcmDiscardObservation {
        use PcmDiscardObservation::*;
        if let Some(result) = self.result {
            return result;
        }
        let ring = &self.ring;
        let done = ring.receipt_state.load(Ordering::Acquire) == RECEIPT_DONE;
        let result = if done {
            Applied { skipped_frames: ring.receipt_frames.load(Ordering::Relaxed) }
        } else if ring.input_closed.load(Ordering::Acquire) {
            if ring.receipt_state.compare_exchange(RECEIPT_WAITING, RECEIPT_ABANDONED,
                Ordering::AcqRel, Ordering::Acquire) == Err(RECEIPT_DONE)
            {
                // The callback published after the initial load.
                Applied { skipped_frames: ring.receipt_frames.load(Ordering::Relaxed) }
            } else {
                Retired
            }
        } else {
            return Pending;
        };
        if matches!(result, Applied { .. }) {
            // Finish reading count before letting the producer reuse it.
            ring.receipt_state.store(RECEIPT_IDLE, Ordering::Release);
        }
        self.result = Some(result);
        result
    }
}

impl<T: PcmSample> Drop for PcmDiscardReceipt<T> {
    fn drop(&mut self) {
        if self.result.is_none() && self.ring.receipt_state.compare_exchange(
            RECEIPT_WAITING, RECEIPT_ABANDONED, Ordering::AcqRel, Ordering::Acquire,
        ) == Err(RECEIPT_DONE) {
            self.ring.receipt_state.store(RECEIPT_IDLE, Ordering::Release);
        }
    }
}

/// Restrict future producer batches without touching consumer memory.
#[cfg(any(target_os = "android", test))]
pub(super) struct PcmInputClose<T: PcmSample>(Arc<Ring<T>>);
#[cfg(any(target_os = "android", test))]
impl<T: PcmSample> PcmInputClose<T> {
    pub(super) fn close(&self) {
        self.0.input_closed.store(true, Ordering::Release);
    }
}
impl<T: PcmSample> Drop for PcmConsumer<T> {
    fn drop(&mut self) {
        self.0.input_closed.store(true, Ordering::Release);
    }
}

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
        discard: Cursor(AtomicUsize::new(0)),
        software_discarded: AtomicUsize::new(0),
        receipt_state: AtomicUsize::new(RECEIPT_IDLE),
        receipt_frames: AtomicUsize::new(0),
        input_closed: AtomicBool::new(false),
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
    /// Whether this queue refuses future producer batches. A batch already
    /// executing may finish in this old queue; it never crosses into a new one.
    pub fn is_input_closed(&self) -> bool {
        self.0.input_closed.load(Ordering::Acquire)
    }
    #[cfg(any(target_os = "android", test))]
    pub(super) fn input_close_handle(&self) -> PcmInputClose<T> {
        PcmInputClose(Arc::clone(&self.0))
    }
    /// Conservative free frames at this instant. Never blocks.
    pub fn free_frames(&self) -> usize {
        if self.is_input_closed() {
            return 0;
        }
        let head = self.0.head.0.load(Ordering::Relaxed);
        let tail = self.0.tail.0.load(Ordering::Acquire);
        self.0.frames.saturating_sub(head.wrapping_sub(tail))
    }
    /// Cumulative frames removed from this ring by explicit software discard
    /// requests. This advances only after the consumer reclaims that space.
    /// It wraps at `usize::MAX`; sample deltas with `wrapping_sub` if the
    /// number of newly discarded frames is at most `usize::MAX` between samples.
    ///
    /// This is not a per-request acknowledgement: requests can coalesce or
    /// apply after their old frames were already consumed. Frames dropped by
    /// a playback gate, underrun padding, and Android device buffers are not
    /// included.
    pub fn software_discarded_frames(&self) -> usize {
        self.0.software_discarded.load(Ordering::Acquire)
    }

    /// Ask the consumer to drop only software frames published so far.
    /// Requests may coalesce to the newest producer cursor. Frames pushed
    /// after that cursor remain eligible for rendering. This is not a
    /// synchronous flush or a native device-buffer discard; an in-flight
    /// render may already have consumed old frames. Space is reclaimed by
    /// the consumer, not by this call. A paused consumer must render again
    /// before an outstanding request can take effect.
    pub fn request_discard_queued(&mut self) -> Result<(), PcmRingError> {
        if self.is_input_closed() {
            return Err(PcmRingError::InputClosed);
        }
        let ring = &self.0;
        let head = ring.head.0.load(Ordering::Relaxed);
        let next = DISCARD_TAG | (head & DISCARD_CURSOR_MASK);
        let previous = ring.discard.0.load(Ordering::Relaxed);
        if previous & DISCARD_TRACKED == 0
            || ring.discard.0.compare_exchange(previous, next | DISCARD_TRACKED,
                Ordering::Release, Ordering::Relaxed).is_err()
        {
            // Only the consumer can race, and it can only clear the word.
            // If it already took the receipt, this is a fresh ordinary discard.
            ring.discard.0.store(next, Ordering::Release);
        }
        Ok(())
    }

    /// Request discard of already published frames and observe its
    /// application later. Only one receipt is outstanding at a time.
    /// The consumer need not run just because this was requested. Dropping
    /// the receipt never cancels the discard, and a paused render can keep
    /// a receipt pending. This does not flush AAudio hardware.
    pub fn request_tracked_discard(&mut self) -> Result<PcmDiscardReceipt<T>, PcmDiscardRequestError> {
        if self.is_input_closed() {
            return Err(PcmDiscardRequestError::InputClosed);
        }
        let ring = &self.0;
        ring.receipt_state.compare_exchange(RECEIPT_IDLE, RECEIPT_WAITING,
            Ordering::AcqRel, Ordering::Acquire).map_err(|_| PcmDiscardRequestError::Busy)?;
        let head = ring.head.0.load(Ordering::Relaxed);
        ring.discard.0.store(DISCARD_TAG | DISCARD_TRACKED | (head & DISCARD_CURSOR_MASK), Ordering::Release);
        Ok(PcmDiscardReceipt { ring: Arc::clone(ring), result: None })
    }

    /// Accept a prefix of whole frames, up to available capacity. The
    /// unwritten suffix stays with the caller (no silent overwrite).
    pub fn push(&mut self, data: &[T]) -> Result<usize, PcmRingError> {
        let ring = &self.0;
        if !data.len().is_multiple_of(ring.channels) {
            return Err(PcmRingError::PartialFrame);
        }
        let frames = data.len() / ring.channels;
        self.push_frames(frames, |dest, start, samples| {
            // SAFETY: source length and destination slots were checked;
            // private ring storage cannot alias the input slice.
            unsafe { ptr::copy_nonoverlapping(data.as_ptr().add(start), dest, samples) };
            Ok(())
        })
    }

    /// Publish up to the available number of silent whole frames, without
    /// allocating a temporary PCM buffer or invoking a per-sample generator.
    /// The unwritten suffix remains the caller's responsibility, as in push.
    pub fn push_silence(&mut self, frames: usize) -> Result<usize, PcmRingError> {
        self.push_frames(frames, |dest, _, samples| {
            // SAFETY: push_frames exclusively owns the checked contiguous
            // range of initialized ring slots until publishing the head.
            // Use the sample type's canonical silence, including +0.0 for f32.
            unsafe { core::slice::from_raw_parts_mut(dest, samples) }.fill(T::ZERO);
            Ok(())
        })
    }

    /// Generate samples directly into the available whole-frame prefix.
    /// Indices are local to this call and visited in ascending frame, then
    /// channel order, including across the wrap. Returns committed frames;
    /// advance the caller's generator state only for accepted work.
    /// The generator is not called when full or retired. If it unwinds,
    /// none of this batch is published, but its external side effects
    /// are not rolled back. The caller controls the generator's cost.
    pub fn push_generated(
        &mut self,
        frames: usize,
        mut sample: impl FnMut(usize, usize) -> T,
    ) -> Result<usize, PcmRingError> {
        self.try_push_generated(frames, |frame, channel| {
            Ok::<_, core::convert::Infallible>(sample(frame, channel))
        }).map_err(|error| match error {
            PcmGenerateError::Ring(error) => error,
            PcmGenerateError::Generate(never) => match never {},
        })
    }

    /// Fallible direct generation. If any requested sample fails, neither
    /// part of the accepted prefix becomes visible, even after wrap.
    /// External generator state is not rolled back; resume from the
    /// appropriate caller-owned cursor after handling the error.
    pub fn try_push_generated<E>(
        &mut self,
        frames: usize,
        mut sample: impl FnMut(usize, usize) -> Result<T, E>,
    ) -> Result<usize, PcmGenerateError<E>> {
        let channels = self.0.channels;
        self.push_frames(frames, |dest, start, samples| {
            let frame_base = start / channels;
            for frame in 0..samples / channels {
                for channel in 0..channels {
                    let value = sample(frame_base + frame, channel).map_err(PcmGenerateError::Generate)?;
                    // SAFETY: push_frames owns this contiguous write range.
                    // The offset is inside it and every T is initialized.
                    unsafe { dest.add(frame * channels + channel).write(value) };
                }
            }
            Ok(())
        })
    }

    fn push_frames<E: From<PcmRingError>>(
        &mut self,
        frames: usize,
        mut write_samples: impl FnMut(*mut T, usize, usize) -> Result<(), E>,
    ) -> Result<usize, E> {
        if self.is_input_closed() {
            return Err(PcmRingError::InputClosed.into());
        }
        let ring = &self.0;
        let head = ring.head.0.load(Ordering::Relaxed);
        let tail = ring.tail.0.load(Ordering::Acquire);
        let count = frames.min(ring.frames.saturating_sub(head.wrapping_sub(tail)));
        if count == 0 {
            return Ok(0);
        }
        let index = head & (ring.frames - 1);
        let first = count.min(ring.frames - index) * ring.channels;
        let second = count * ring.channels - first;
        let base = ring.data.as_ptr().cast::<T>().cast_mut();
        // SAFETY: both slot ranges lie in the allocation, and tail Acquire
        // establishes that the consumer no longer reads them.
        write_samples(unsafe { base.add(index * ring.channels) }, 0, first)?;
        if second != 0 {
            write_samples(base, first, second)?;
        }
        ring.head
            .0
            .store(head.wrapping_add(count), Ordering::Release);
        Ok(count)
    }
}

impl PcmProducer<i16> {
    /// Push native-endian signed 16-bit interleaved PCM directly from a
    /// byte buffer, including an unaligned codec buffer. Only a prefix
    /// of whole frames can be accepted; the input remains borrowed.
    pub fn push_native_pcm16_bytes(&mut self, bytes: &[u8]) -> Result<usize, PcmRingError> {
        let size = size_of::<i16>();
        let frame_bytes = self.0.channels * size;
        if !bytes.len().is_multiple_of(frame_bytes) {
            return Err(PcmRingError::PartialFrame);
        }
        self.push_frames(bytes.len() / frame_bytes, |dest, start, samples| {
            // SAFETY: byte copies need no source alignment, all bit
            // patterns represent initialized i16, and both ranges fit.
            unsafe {
                ptr::copy_nonoverlapping(
                    bytes.as_ptr().add(start * size),
                    dest.cast::<u8>(),
                    samples * size,
                );
            }
            Ok(())
        })
    }
}

impl<T: PcmSample> PcmConsumer<T> {
    pub fn channels(&self) -> usize {
        self.0.channels
    }
    /// Drop only frames already published by the producer at this point.
    #[cfg(any(target_os = "android", test))]
    pub(super) fn discard_pending(&mut self) {
        let ring = &self.0;
        let published = ring.head.0.load(Ordering::Acquire);
        // Only this endpoint moves tail. No address or sample is read.
        ring.tail.0.store(published, Ordering::Release);
    }

    /// Fill the entire output slice, padding underruns with zero samples.
    /// Return real PCM frames consumed. Never block the audio callback.
    pub fn render(&mut self, output: &mut [T]) -> Result<usize, PcmRingError> {
        let ring = &self.0;
        if !output.len().is_multiple_of(ring.channels) {
            return Err(PcmRingError::PartialFrame);
        }
        let mut tail = ring.tail.0.load(Ordering::Relaxed);
        let discard = if ring.discard.0.load(Ordering::Relaxed) == 0 {
            0
        } else {
            // Acquire the latest request before sampling head. Only this
            // consumer clears requests. A racing later store stays pending.
            ring.discard.0.swap(0, Ordering::Acquire)
        };
        let head = ring.head.0.load(Ordering::Acquire);
        let queued = head.wrapping_sub(tail).min(ring.frames);
        let mut skipped = 0;
        if discard != 0 {
            let skip = (discard & DISCARD_CURSOR_MASK).wrapping_sub(tail) & DISCARD_CURSOR_MASK;
            // Do not move backwards if a previous render or an app gate
            // already passed the cutoff. Never advance beyond published head.
            if skip <= queued {
                tail = tail.wrapping_add(skip);
                skipped = skip;
            }
        }
        let count = (output.len() / ring.channels).min(head.wrapping_sub(tail).min(ring.frames));
        if count != 0 {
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
                if second != 0 {
                    ptr::copy_nonoverlapping(
                        base,
                        output.as_mut_ptr().add(first * ring.channels),
                        second * ring.channels,
                    );
                }
            }
        }
        // Without consumed or discarded frames, no additional slot is
        // released to the producer. Receipt publication below is independent
        // and must still acknowledge a zero-frame discard.
        if count != 0 || skipped != 0 {
            ring.tail.0.store(tail.wrapping_add(count), Ordering::Release);
        }
        if skipped != 0 {
            // Only this consumer writes the counter; publish after space.
            let previous = ring.software_discarded.load(Ordering::Relaxed);
            ring.software_discarded
                .store(previous.wrapping_add(skipped), Ordering::Release);
        }
        if discard & DISCARD_TRACKED != 0 {
            let state = &ring.receipt_state;
            ring.receipt_frames.store(skipped, Ordering::Relaxed);
            if state.compare_exchange(RECEIPT_WAITING, RECEIPT_DONE,
                Ordering::Release, Ordering::Relaxed) == Err(RECEIPT_ABANDONED)
            {
                // The sole receipt dropped before observing this render.
                state.store(RECEIPT_IDLE, Ordering::Release);
            }
        }
        output[count * ring.channels..].fill(T::ZERO);
        Ok(count)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracked_discard_reports_coalesced_cutoff_without_consuming_new_pcm() {
        let (mut producer, mut consumer) = pcm_ring::<i16>(4, 1).unwrap();
        let origin = usize::MAX - 1;
        producer.0.head.0.store(origin, Ordering::Relaxed);
        producer.0.tail.0.store(origin, Ordering::Relaxed);
        producer.push(&[1, 2]).unwrap();
        let mut receipt = producer.request_tracked_discard().unwrap();
        assert!(matches!(producer.request_tracked_discard(), Err(PcmDiscardRequestError::Busy)));
        producer.push(&[3]).unwrap();
        producer.request_discard_queued().unwrap();
        producer.push(&[4]).unwrap();
        assert_eq!(receipt.poll(), PcmDiscardObservation::Pending);

        let mut output = [9; 4];
        std::thread::scope(|scope| {
            scope.spawn(|| assert_eq!(consumer.render(&mut output).unwrap(), 1)).join().unwrap();
        });
        assert_eq!(output, [4, 0, 0, 0]);
        assert_eq!(receipt.poll(), PcmDiscardObservation::Applied { skipped_frames: 3 });
        assert_eq!(producer.software_discarded_frames(), 3);
        let mut next = producer.request_tracked_discard().unwrap();
        assert_eq!(receipt.poll(), PcmDiscardObservation::Applied { skipped_frames: 3 });
        assert_eq!(consumer.render(&mut output).unwrap(), 0);
        assert_eq!(next.poll(), PcmDiscardObservation::Applied { skipped_frames: 0 });
    }

    #[test]
    fn abandoned_receipt_still_discards_and_retired_generation_stays_closed() {
        let (mut producer, mut consumer) = pcm_ring::<i16>(2, 1).unwrap();
        producer.push(&[1]).unwrap();
        drop(producer.request_tracked_discard().unwrap());
        assert!(matches!(producer.request_tracked_discard(), Err(PcmDiscardRequestError::Busy)));
        let mut output = [9; 1];
        assert_eq!(consumer.render(&mut output).unwrap(), 0);
        assert_eq!(producer.software_discarded_frames(), 1);
        let mut receipt = producer.request_tracked_discard().unwrap();
        drop(consumer);
        assert_eq!(receipt.poll(), PcmDiscardObservation::Retired);
        assert!(matches!(producer.request_tracked_discard(), Err(PcmDiscardRequestError::InputClosed)));
    }

    #[test]
    fn concurrent_discard_handoff_keeps_each_generation_with_its_own_receipt() {
        use std::{sync::mpsc, time::Duration};
        const ROUNDS: usize = 192;
        const LIMIT: Duration = Duration::from_secs(5);
        let (mut producer, mut consumer) = pcm_ring::<i16>(4, 1).unwrap();
        // Channels are test-only. Receive deadlines prevent a failing
        // endpoint from leaving the other endpoint blocked indefinitely.
        let (go, command) = mpsc::channel();
        let (done, completed) = mpsc::channel();
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                for _ in 0..ROUNDS {
                    // The first render races either a newer cutoff or
                    // receipt abandonment. The second finishes any newer
                    // distinct cutoff before the next generation starts.
                    for _ in 0..2 {
                        command.recv_timeout(LIMIT).unwrap();
                        assert_eq!(consumer.render(&mut []).unwrap(), 0);
                        done.send(()).unwrap();
                    }
                }
                // The producer checks the live ring after the last
                // render. Do not retire the consumer until it is done.
                command.recv_timeout(LIMIT).unwrap();
            });
            let mut cached = 0;
            for round in 0..ROUNDS {
                assert_eq!(producer.push(&[11]).unwrap(), 1);
                let mut ticket = Some(producer.request_tracked_discard().unwrap());
                assert_eq!(producer.push(&[22]).unwrap(), 1);
                go.send(()).unwrap();
                if round.is_multiple_of(2) {
                    producer.request_discard_queued().unwrap();
                } else {
                    // Abandon during the consumer's handoff, then publish
                    // the later cutoff; neither erases queued work.
                    drop(ticket.take());
                    producer.request_discard_queued().unwrap();
                }
                completed.recv_timeout(LIMIT).unwrap();
                go.send(()).unwrap();
                completed.recv_timeout(LIMIT).unwrap();
                cached += 2;
                assert_eq!(producer.software_discarded_frames(), cached);
                assert_eq!(producer.free_frames(), 4);
                if let Some(mut receipt) = ticket {
                    assert!(matches!(receipt.poll(),
                        PcmDiscardObservation::Applied { skipped_frames: 1 | 2 }));
                }
            }
            go.send(()).unwrap();
            worker.join().unwrap();
        });
        assert_eq!(producer.free_frames(), 0);
    }

    #[test]
    fn software_discard_coalesces_across_cursor_wrap_without_dropping_new_pcm() {
        let (mut producer, mut consumer) = pcm_ring::<i16>(8, 2).unwrap();
        let origin = usize::MAX - 2;
        producer.0.head.0.store(origin, Ordering::Relaxed);
        producer.0.tail.0.store(origin, Ordering::Relaxed);
        assert_eq!(producer.push(&[1, -1, 2, -2]), Ok(2));
        producer.request_discard_queued().unwrap();
        assert_eq!(producer.push(&[3, -3]), Ok(1));
        producer.request_discard_queued().unwrap(); // cutoff encoded at cursor zero
        assert_eq!(producer.push(&[4, -4, 5, -5]), Ok(2));
        assert_eq!(producer.free_frames(), 3);
        assert_eq!(producer.software_discarded_frames(), 0);
        let mut output = [9_i16; 8];
        assert_eq!(consumer.render(&mut output), Ok(2));
        assert_eq!(output, [4, -4, 5, -5, 0, 0, 0, 0]);
        assert_eq!(producer.free_frames(), 8);
        assert_eq!(producer.software_discarded_frames(), 3);
        assert_eq!(consumer.render(&mut output), Ok(0));
        assert_eq!(producer.software_discarded_frames(), 3);
    }

    #[test]
    fn software_discard_count_wraps_with_no_busy_work_on_no_op() {
        let (mut producer, mut consumer) = pcm_ring::<i16>(4, 1).unwrap();
        let previous = usize::MAX - 1;
        producer.0.software_discarded.store(previous, Ordering::Relaxed);
        producer.request_discard_queued().unwrap();
        assert_eq!(consumer.render(&mut []), Ok(0));
        assert_eq!(producer.software_discarded_frames(), previous);
        assert_eq!(producer.push(&[1, 2, 3]), Ok(3));
        producer.request_discard_queued().unwrap();
        assert_eq!(consumer.render(&mut []), Ok(0));
        assert_eq!(producer.software_discarded_frames(), 1);
        assert_eq!(producer.software_discarded_frames().wrapping_sub(previous), 3);
    }

    #[test]
    fn software_discard_never_rewinds_a_consumer_that_already_passed_the_cutoff() {
        let (mut producer, mut consumer) = pcm_ring::<i16>(4, 1).unwrap();
        assert_eq!(producer.push(&[1, 2]), Ok(2));
        producer.request_discard_queued().unwrap();
        assert_eq!(producer.push(&[3]), Ok(1));
        consumer.discard_pending(); // e.g. a closed playback gate already dropped these
        assert_eq!(producer.push(&[4]), Ok(1));
        let mut output = [9_i16; 3];
        assert_eq!(consumer.render(&mut output), Ok(1));
        assert_eq!(output, [4, 0, 0]);
        assert_eq!(producer.software_discarded_frames(), 0);
        assert_eq!(producer.push(&[5, 6, 7, 8]), Ok(4));
        producer.request_discard_queued().unwrap();
        assert_eq!(consumer.render(&mut []), Ok(0));
        assert_eq!(producer.free_frames(), 4);
        assert_eq!(producer.software_discarded_frames(), 4);
        drop(consumer);
        assert_eq!(producer.request_discard_queued(), Err(PcmRingError::InputClosed));
    }

    #[test]
    fn pcm16_byte_push_handles_unaligned_stereo_wrap_and_backpressure() {
        let (mut producer, mut consumer) = pcm_ring::<i16>(4, 2).unwrap();
        assert_eq!(producer.push(&[1, -1, 2, -2, 3, -3]), Ok(3));
        let mut first = [0; 4];
        assert_eq!(consumer.render(&mut first), Ok(2));
        assert_eq!(first, [1, -1, 2, -2]);
        // Use an explicitly odd address, independent of stack layout.
        let samples = [4_i16, -4, 5, -5, 6, -6, 7, -7];
        let mut backing = [0_u8; 17];
        let offset = usize::from(backing.as_ptr().addr().is_multiple_of(2));
        for (i, sample) in samples.into_iter().enumerate() {
            backing[offset + 2 * i..offset + 2 * i + 2].copy_from_slice(&sample.to_ne_bytes());
        }
        let bytes = &backing[offset..offset + 16];
        assert_eq!(
            producer.push_native_pcm16_bytes(&bytes[..3]),
            Err(PcmRingError::PartialFrame)
        );
        assert_eq!(producer.push_native_pcm16_bytes(bytes), Ok(3));
        assert_eq!(producer.push_native_pcm16_bytes(&bytes[12..]), Ok(0));
        let mut landed = [0; 8];
        assert_eq!(consumer.render(&mut landed), Ok(4));
        assert_eq!(landed, [3, -3, 4, -4, 5, -5, 6, -6]);
        assert_eq!(producer.push_native_pcm16_bytes(&bytes[12..]), Ok(1));
        assert_eq!(consumer.render(&mut landed[..2]), Ok(1));
        assert_eq!(landed[..2], [7, -7]);
    }

    #[test]
    fn silent_frames_preserve_old_samples_wrap_and_closed_input() {
        for channels in 1..=8 {
            let (mut p, mut q) = pcm_ring::<i16>(8, channels).unwrap();
            assert_eq!(p.push(&vec![7; 6 * channels]), Ok(6));
            assert_eq!(q.render(&mut vec![0; 5 * channels]), Ok(5));
            assert_eq!(p.push_silence(usize::MAX), Ok(7));
            assert_eq!(p.push_silence(1), Ok(0));
            let mut output = vec![9; 8 * channels];
            assert_eq!(q.render(&mut output), Ok(8));
            assert!(output[..channels].iter().all(|&v| v == 7));
            assert!(output[channels..].iter().all(|&v| v == 0));
            assert_eq!(p.push_silence(0), Ok(0));
        }
        let (mut p, mut q) = pcm_ring::<f32>(4, 2).unwrap();
        assert_eq!(p.push(&[-0.0; 6]), Ok(3));
        assert_eq!(q.render(&mut [1.0; 4]), Ok(2));
        assert_eq!(p.push_silence(10), Ok(3));
        let mut output = [1.0; 8];
        assert_eq!(q.render(&mut output), Ok(4));
        assert!(output[..2].iter().all(|value| value.to_bits() == (-0.0_f32).to_bits()));
        assert!(output[2..].iter().all(|value| value.to_bits() == 0));
        p.0.input_closed.store(true, Ordering::Release);
        assert_eq!(p.push_silence(0), Err(PcmRingError::InputClosed));
        assert_eq!(p.push_silence(1), Err(PcmRingError::InputClosed));
    }

    #[test]
    fn generated_pcm_accepts_only_the_whole_prefix_across_a_wrap() {
        let (mut producer, mut read) = pcm_ring::<i16>(4, 2).unwrap();
        assert_eq!(producer.push(&[1, -1, 2, -2, 3, -3]), Ok(3));
        assert_eq!(read.render(&mut [0; 4]), Ok(2));
        let mut calls = Vec::new();
        assert_eq!(producer.push_generated(10, |f, c| {
            calls.push((f, c));
            (10 + f * 2 + c) as i16
        }), Ok(3));
        assert_eq!(calls, [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)]);
        assert_eq!(producer.push_generated(1, |_, _| panic!("full ring ran generator")), Ok(0));
        let mut output = [0; 8];
        assert_eq!(read.render(&mut output), Ok(4));
        assert_eq!(output, [3, -3, 10, 11, 12, 13, 14, 15]);
        drop(read);
        assert_eq!(
            producer.push_generated(1, |_, _| panic!("retired ring ran generator")),
            Err(PcmRingError::InputClosed)
        );
    }

    #[test]
    fn failed_second_span_does_not_publish_the_first_span() {
        let (mut producer, mut read) = pcm_ring::<i16>(4, 2).unwrap();
        assert_eq!(producer.push(&[1, -1, 2, -2, 3, -3]), Ok(3));
        assert_eq!(read.render(&mut [0; 4]), Ok(2));
        assert_eq!(producer.try_push_generated(3, |frame, ch| {
            if (frame, ch) == (1, 1) { Err("source ended") } else { Ok(99) }
        }), Err(PcmGenerateError::Generate("source ended")));
        assert_eq!(producer.free_frames(), 3);
        assert_eq!(producer.try_push_generated(3, |frame, ch| Ok::<_, &str>(10 + (frame * 2 + ch) as i16)), Ok(3));
        let mut result = [0; 8];
        assert_eq!(read.render(&mut result), Ok(4));
        assert_eq!(result, [3, -3, 10, 11, 12, 13, 14, 15]);
        drop(read);
        assert_eq!(producer.try_push_generated(1, |_, _| Ok::<_, &str>(0)), Err(PcmGenerateError::Ring(PcmRingError::InputClosed)));
    }

    #[test]
    fn generated_pcm_unwind_never_publishes_incomplete_stereo() {
        let (mut producer, mut read) = pcm_ring::<f32>(4, 2).unwrap();
        assert_eq!(producer.push(&[1.0, -1.0]), Ok(1));
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = producer.push_generated(3, |frame, channel| {
                assert!((frame, channel) != (1, 1), "synthetic generator unwind");
                0.25
            });
        }));
        assert!(failure.is_err());
        assert_eq!(producer.free_frames(), 3);
        let mut output = [9.0; 8];
        assert_eq!(read.render(&mut output), Ok(1));
        assert_eq!(output, [1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(producer.push_generated(3, |_, channel| if channel == 0 { 0.125 } else { -0.125 }), Ok(3));
        assert_eq!(read.render(&mut output), Ok(3));
        assert_eq!(output, [0.125, -0.125, 0.125, -0.125, 0.125, -0.125, 0.0, 0.0]);
    }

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

#[cfg(test)]
#[test]
fn a_retired_input_rejects_both_producer_paths_and_cannot_cross_into_a_new_ring() {
    let (mut old, consumer) = pcm_ring::<i16>(4, 2).unwrap();
    let callback = old.input_close_handle();
    assert_eq!(old.push(&[9, 10]), Ok(1));
    callback.close();
    assert!(old.is_input_closed());
    assert_eq!(old.free_frames(), 0);
    assert_eq!(old.push(&[11, 12]), Err(PcmRingError::InputClosed));
    assert_eq!(old.push_native_pcm16_bytes(&[0; 4]), Err(PcmRingError::InputClosed));
    drop(consumer);
    let (mut fresh, fresh_consumer) = pcm_ring::<i16>(4, 2).unwrap();
    assert_eq!(fresh.free_frames(), 4);
    assert_eq!(fresh.push(&[1, 2]), Ok(1));
    drop(fresh_consumer);
    assert_eq!(fresh.push(&[3, 4]), Err(PcmRingError::InputClosed));
}

#[cfg(test)]
#[test]
fn zero_frame_render_keeps_queued_samples_and_acknowledges_discard() {
    let (mut p, mut c) = pcm_ring::<i16>(4, 2).unwrap();
    let mut empty = p.request_tracked_discard().unwrap();
    assert_eq!(c.render(&mut []), Ok(0));
    assert_eq!(empty.poll(), PcmDiscardObservation::Applied { skipped_frames: 0 });
    assert_eq!(p.push(&[1, 2, 3, 4]), Ok(2));
    let tail = p.0.tail.0.load(Ordering::Relaxed);
    assert_eq!(c.render(&mut []), Ok(0));
    assert_eq!(p.0.tail.0.load(Ordering::Relaxed), tail);
    assert_eq!(p.free_frames(), 2);
    let mut discard = p.request_tracked_discard().unwrap();
    assert_eq!(c.render(&mut []), Ok(0));
    assert_eq!(discard.poll(), PcmDiscardObservation::Applied { skipped_frames: 2 });
    assert_eq!(p.software_discarded_frames(), 2);
    assert_eq!(p.free_frames(), 4);
    assert_eq!(p.push(&[5, 6]), Ok(1));
    let mut next = [9; 4];
    assert_eq!(c.render(&mut next), Ok(1));
    assert_eq!(next, [5, 6, 0, 0]);
}
