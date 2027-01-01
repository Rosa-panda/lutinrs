//! Bounded imports from document providers. Run on a worker, not the UI thread.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Error, ErrorKind, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
const BLOCK: usize = 64 << 10;
const CHECK: Duration = Duration::from_millis(50);

/// Limits for a single import. Cancellation is reported as `Interrupted`, timeouts
/// as `TimedOut`, and exceeding the byte budget as `FileTooLarge`. The progress
/// callback gets bytes actually copied and an optional estimate of the bytes
/// remaining at the initial cursor. Only data read counts against the limit.
///
/// All calls block the calling thread, so run them on a worker. `cancel` and
/// the time limits are checked before anything starts, at least every 50 ms
/// while waiting for the provider, and before and after each write of a
/// block of up to 64 KiB. `progress` runs on the calling thread after each
/// block is written, so at most once per 64 KiB, and once more at the end
/// when nothing was copied or the size estimate proved wrong.
///
/// The provider is read on a thread of its own, which stops once its current
/// read returns after the call ends; a pipe is polled so cancellation wakes
/// it. At most two provider reads run at once in a process; another import
/// then fails with `WouldBlock` ("document providers still busy").
///
/// On any error, cancellation included, nothing is left on disk:
/// [`read`](Self::read) writes no file; [`temporary`](Self::temporary)
/// unlinks its file as soon as it is opened (delete-on-close on Windows);
/// [`save_new`](Self::save_new) and [`save_staged`](Self::save_staged)
/// remove the stage they created and never create or touch `dst`. Once
/// `dst` is published the call succeeds even if `cancel` turns true.
#[derive(Debug, Clone, Copy)]
pub struct DocumentImport {
    limit: u64,
    idle: Duration,
    total: Duration,
}
impl DocumentImport {
    /// Reads at most `limit` bytes. Defaults to 45 s without progress and 10
    /// minutes overall; change them with [`Self::timeouts`].
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            idle: Duration::from_secs(45),
            total: Duration::from_secs(600),
        }
    }
    /// `idle`: longest wait for the next block; `total`: longest whole import.
    pub fn timeouts(mut self, idle: Duration, total: Duration) -> Self {
        self.idle = idle;
        self.total = total;
        self
    }
    fn check(&self, start: Instant, last: Instant, cancel: &impl Fn() -> bool) -> io::Result<()> {
        self.check_at(start, last, Instant::now(), cancel)
    }
    fn check_at(
        &self,
        start: Instant,
        last: Instant,
        now: Instant,
        cancel: &impl Fn() -> bool,
    ) -> io::Result<()> {
        if cancel() {
            return Err(Error::new(
                ErrorKind::Interrupted,
                "document import cancelled",
            ));
        }
        if now.saturating_duration_since(start) >= self.total
            || now.saturating_duration_since(last) >= self.idle
        {
            return Err(Error::new(ErrorKind::TimedOut, "document import timed out"));
        }
        Ok(())
    }
    /// For small documents such as images. Never allocates by provider-reported size.
    pub fn read(
        self,
        input: File,
        cancel: impl Fn() -> bool,
        progress: impl FnMut(u64, Option<u64>),
    ) -> io::Result<Vec<u8>> {
        let mut data = Vec::new();
        let start = Instant::now();
        // The Vec collector retains the original per-read allocation path.
        self.copy::<false>(input, start, &cancel, progress, |b| {
            append_document_block(&mut data, b, self.limit)
        })?;
        Ok(data)
    }
    /// Rewound seekable copy, unlinked on Unix or delete-on-close on Windows.
    /// `dir` must be an application-private directory, not a provider path.
    pub fn temporary(
        self,
        input: File,
        dir: &Path,
        cancel: impl Fn() -> bool,
        progress: impl FnMut(u64, Option<u64>),
    ) -> io::Result<File> {
        let start = Instant::now();
        self.check(start, start, &cancel)?;
        fs::create_dir_all(dir)?;
        let path = temporary_path(dir);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x0400_0000);
        }
        let mut out = options.open(&path)?;
        #[cfg(not(windows))]
        fs::remove_file(&path)?;
        let (_, last) = self.copy::<true>(input, start, &cancel, progress, |b| out.write_all(b))?;
        out.sync_all()?;
        out.rewind()?;
        self.check(start, last, &cancel)?;
        Ok(out)
    }
    /// Publish a complete file, never replacing an existing one. Use trusted paths
    /// in private storage, not names or paths supplied by the document provider.
    pub fn save_new(
        self,
        input: File,
        dst: &Path,
        cancel: impl Fn() -> bool,
        progress: impl FnMut(u64, Option<u64>),
    ) -> io::Result<u64> {
        let parent = dst.parent().ok_or(ErrorKind::InvalidInput)?;
        self.save_staged(input, &temporary_path(parent), dst, cancel, progress)
    }
    /// Like `save_new` with an explicit private staging path on the same volume.
    /// Only a stage created by this call is cleaned up. Its directory must be
    /// controlled exclusively by the caller for the duration of the import.
    pub fn save_staged(
        self,
        input: File,
        stage: &Path,
        dst: &Path,
        cancel: impl Fn() -> bool,
        progress: impl FnMut(u64, Option<u64>),
    ) -> io::Result<u64> {
        let start = Instant::now();
        self.check(start, start, &cancel)?;
        if stage == dst {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut out = File::create_new(stage)?;
        let guard = Stage(Some(stage));
        let (done, last) = self.copy::<true>(input, start, &cancel, progress, |b| out.write_all(b))?;
        out.sync_all()?;
        drop(out);
        self.check(start, last, &cancel)?;
        // The atomic publish decides the outcome, even if cancellation races it.
        #[cfg(target_os = "android")]
        {
            super::rename_noreplace(stage, dst)?;
            let mut guard = guard;
            guard.0 = None;
        }
        #[cfg(not(target_os = "android"))]
        {
            fs::hard_link(stage, dst)?;
            drop(guard);
        }
        Ok(done)
    }
    fn copy<const RECYCLE: bool>(
        self,
        input: File,
        start: Instant,
        cancel: &impl Fn() -> bool,
        progress: impl FnMut(u64, Option<u64>),
        write: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(u64, Instant)> {
        self.check(start, start, cancel)?;
        let (tx, rx) = mpsc::sync_channel(1);
        let stop = Stop::new()?;
        let signal = stop.0.clone();
        std::thread::Builder::new().spawn(move || {
            if let Err(error) = provider::<RECYCLE>(input, self.limit, &signal, &tx) {
                let _ = tx.send(Err(error));
            }
        })?;
        self.copy_blocks::<RECYCLE>((rx, &stop.0.blocks), start, cancel, progress, Instant::now, write)
    }
    fn copy_blocks<const RECYCLE: bool>(
        self,
        mailbox: (mpsc::Receiver<Message>, &BlockPool),
        start: Instant,
        cancel: &impl Fn() -> bool,
        mut progress: impl FnMut(u64, Option<u64>),
        now: impl Fn() -> Instant,
        mut write: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(u64, Instant)> {
        let (rx, blocks) = mailbox;
        let mut done = 0;
        let mut last = start;
        let mut reported_total = None;
        let mut seen_full = false;
        loop {
            let at = now();
            self.check_at(start, last, at, cancel)?;
            let wait = CHECK
                .min(self.idle.saturating_sub(at.saturating_duration_since(last)))
                .min(self.total.saturating_sub(at.saturating_duration_since(start)));
            let (block, total) = match rx.recv_timeout(wait) {
                Ok(msg) => msg?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(Error::other("document reader exited")),
            };
            self.check_at(start, last, now(), cancel)?;
            if block.is_empty() {
                // EOF can invalidate an exaggerated provider length even when
                // the last nonempty block still fit the estimate.
                if done == 0 || total != reported_total {
                    progress(done, total)
                }
                self.check_at(start, last, now(), cancel)?;
                return Ok((done, last));
            }
            write(&block)?;
            let written = now();
            // A blocking write can return success after the idle deadline.
            // Test the old progress timestamp before crediting this block.
            self.check_at(start, last, written, cancel)?;
            done += block.len() as u64;
            last = written;
            reported_total = total;
            progress(done, total);
            // Activate recycling only after two actually completed full
            // blocks. Small imports and short tails never touch the pool.
            if RECYCLE && block.len() == BLOCK {
                if seen_full {
                    blocks.recycle(block);
                }
                seen_full = true;
            }
        }
    }
}
// Provider validation has already charged this block against the byte budget.
fn append_document_block(data: &mut Vec<u8>, block: &[u8], limit: u64) -> io::Result<()> {
    const STEP: usize = 1 << 20;
    if data.capacity() - data.len() < block.len() {
        let room = if data.is_empty() && block.len() < BLOCK {
            // A short initial block may be the entire document.
            block.len()
        } else if (1..STEP).contains(&data.capacity()) {
            // If a short first block was followed by more input, return
            // to the original first growth target, not STEP beyond it.
            (STEP - data.len()).max(block.len())
        } else {
            STEP
        };
        let headroom = limit.saturating_sub(data.len() as u64).min(room as u64) as usize;
        // Large images may outgrow many fixed steps. Keep the small
        // collector path unchanged, then grow by at most one eighth of
        // its observed capacity, bounded by the caller's byte limit.
        // If the extra reservation fails, retry the original bounded step.
        let larger = data.capacity() >= 8 * STEP && {
            let preferred = limit.saturating_sub(data.len() as u64)
                .min(room.max(data.capacity() / 8) as u64) as usize;
            preferred > headroom && data.try_reserve_exact(preferred).is_ok()
        };
        if !larger {
            data.try_reserve_exact(headroom)
                .map_err(|_| ErrorKind::OutOfMemory)?;
        }
    }
    data.extend_from_slice(block);
    Ok(())
}

fn temporary_path(dir: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    dir.join(format!(
        ".import-{}-{}-{}.part",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}
struct Stage<'a>(Option<&'a Path>);
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if let Some(p) = self.0 {
            let _ = fs::remove_file(p);
        }
    }
}
// At most one reusable input allocation per import, independent of the
// cancellation flag/notification and ready-block channel. Neither endpoint
// waits for the other or holds this lock while doing any I/O or zeroing.
#[derive(Default)]
struct BlockPool {
    enabled: AtomicBool,
    spare: Mutex<Option<Vec<u8>>>,
}
impl BlockPool {
    fn take(&self, offered: usize) -> Vec<u8> {
        // The consumer enables this independently of any provider size
        // estimate. The mutex publishes the actual allocation, not this
        // advisory flag: a missed or contended spare is just a fresh block.
        if offered != BLOCK || !self.enabled.load(Ordering::Relaxed) {
            return vec![0; offered];
        }
        let spare = self.spare.try_lock().ok().and_then(|mut slot| slot.take());
        if let Some(block) = spare {
            // Only full initialized blocks enter this pool. File::read
            // overwrites the returned byte prefix; provider truncates to
            // that length before sending it. No need to clear the unused
            // suffix or zero the bytes about to be overwritten.
            debug_assert_eq!(block.len(), offered);
            block
        } else {
            vec![0; offered]
        }
    }
    fn recycle(&self, block: Vec<u8>) {
        // Only exact full blocks are retained, and an occupied pool is not
        // replaced. Any rejected block drops after the guard.
        if block.len() != BLOCK || block.capacity() != BLOCK {
            return;
        }
        if let Ok(mut slot) = self.spare.try_lock() {
            if slot.is_none() {
                *slot = Some(block);
                self.enabled.store(true, Ordering::Relaxed);
            }
        }
    }
}
struct Signal {
    cancel: AtomicBool,
    blocks: BlockPool,
    #[cfg(target_os = "android")]
    event: super::NativeEventCounter,
}
struct Stop(
    Arc<Signal>,
    #[cfg(target_os = "android")] super::NativeEventSender,
);
impl Stop {
    fn new() -> io::Result<Self> {
        #[cfg(target_os = "android")]
        let event = super::NativeEventCounter::new()?;
        #[cfg(target_os = "android")]
        let sender = event.sender()?;
        Ok(Self(
            Arc::new(Signal {
                cancel: AtomicBool::new(false),
                blocks: BlockPool::default(),
                #[cfg(target_os = "android")]
                event,
            }),
            #[cfg(target_os = "android")]
            sender,
        ))
    }
}
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.cancel.store(true, Ordering::Release);
        #[cfg(target_os = "android")]
        let _ = self.1.notify(std::num::NonZeroU64::MIN);
    }
}
type Message = io::Result<(Vec<u8>, Option<u64>)>;
// Even fstat or a regular read can block inside a remote provider. Keep its
// descriptor off the caller's worker; the reader never owns the output or UI.
fn provider<const RECYCLE: bool>(
    mut input: File,
    mut remaining: u64,
    stop: &Signal,
    tx: &mpsc::SyncSender<Message>,
) -> io::Result<()> {
    static SLOTS: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];
    let _slot = SLOTS
        .iter()
        .find_map(|m| m.try_lock().ok())
        .ok_or_else(|| Error::new(ErrorKind::WouldBlock, "document providers still busy"))?;
    // Query the current position only; seeking to EOF and back would move
    // the cursor of other descriptors sharing this open file description.
    let regular = input.metadata().ok().filter(|meta| meta.is_file());
    let mut total = regular
        .as_ref()
        .and_then(|meta| meta.len().checked_sub(input.stream_position().ok()?));
    let limit = remaining;
    while !stop.cancel.load(Ordering::Acquire) {
        #[cfg(target_os = "android")]
        if regular.is_none() {
            use super::fence_wait::{read_or_cancel_once, CancellableReadiness};
            use std::os::fd::AsFd;
            match read_or_cancel_once(input.as_fd(), stop.event.borrowed_poll_fd(), 500) {
                Ok(CancellableReadiness::Ready) => (),
                Ok(CancellableReadiness::Cancelled) => break,
                Ok(CancellableReadiness::Pending) => continue,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        let offered = remaining.saturating_add(1).min(BLOCK as u64) as usize;
        let mut block = if RECYCLE { stop.blocks.take(offered) } else { vec![0; offered] };
        let n = match input.read(&mut block) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(CHECK);
                continue;
            }
            Err(e) => return Err(e),
        };
        if n as u64 > remaining {
            return Err(ErrorKind::FileTooLarge.into());
        }
        remaining -= n as u64;
        let done = limit - remaining;
        total = total.filter(|&estimate| done <= estimate && (n != 0 || done == estimate));
        block.truncate(n);
        if tx.send(Ok((block, total))).is_err() || n == 0 {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod write_budget_tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn block_pool_reuses_only_one_initialized_bounded_buffer_and_never_waits() {
        let pool = BlockPool::default();
        let mut initial = pool.take(BLOCK);
        initial.fill(0xa5);
        let pointer = initial.as_ptr();
        pool.recycle(initial);
        assert!(pool.enabled.load(Ordering::Relaxed));
        // A short request bypasses the pool entirely.
        let short = pool.take(17);
        assert_eq!(short, [0; 17]);
        let reused = pool.take(BLOCK);
        assert_eq!(reused.as_ptr(), pointer);
        assert!(reused.iter().all(|&byte| byte == 0xa5));
        pool.recycle(reused);

        // Contention falls back immediately to an independently initialized
        // block, and returning it cannot wait or overwrite the held spare.
        let held = pool.spare.lock().unwrap();
        let fresh = pool.take(BLOCK);
        assert_ne!(fresh.as_ptr(), pointer);
        assert!(fresh.iter().all(|&byte| byte == 0));
        pool.recycle(fresh);
        assert_eq!(held.as_ref().unwrap().as_ptr(), pointer);
        drop(held);

        // An occupied pool retains the first spare, and oversized or short
        // allocations provided by any future caller are never retained.
        pool.recycle(vec![0; BLOCK]);
        let again = pool.take(BLOCK);
        assert_eq!(again.as_ptr(), pointer);
        pool.recycle(vec![0; BLOCK + 1]);
        pool.recycle(vec![0; 9]);
        assert!(pool.spare.lock().unwrap().is_none());
        assert!(pool.take(0).is_empty());
    }

    #[test]
    fn reused_provider_block_exposes_only_the_bytes_read() -> io::Result<()> {
        let path = temporary_path(&std::env::temp_dir());
        let mut file = OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        let _stage = Stage(Some(&path));
        file.write_all(b"new short block")?;
        file.rewind()?;
        let stop = Stop::new()?;
        let original = vec![0xa5; BLOCK];
        let ptr = original.as_ptr();
        stop.0.blocks.recycle(original);
        let (tx, rx) = mpsc::sync_channel(2);
        provider::<true>(file, BLOCK as u64 * 2, &stop.0, &tx)?;
        let (block, total) = rx.recv().unwrap()?;
        assert_eq!(block.as_ptr(), ptr);
        assert_eq!(block, b"new short block");
        assert_eq!(total, Some(15));
        let (eof, total) = rx.recv().unwrap()?;
        assert!(eof.is_empty());
        assert_eq!(total, Some(15));
        Ok(())
    }

    #[test]
    fn pool_activates_only_after_two_completed_full_blocks() {
        for late in [false, true] {
            let (tx, rx) = mpsc::sync_channel(4);
            let first = vec![1; BLOCK];
            let second = vec![2; BLOCK];
            let pointer = second.as_ptr();
            tx.send(Ok((first, None))).unwrap();
            tx.send(Ok((second, None))).unwrap();
            tx.send(Ok((vec![3; 17], None))).unwrap();
            tx.send(Ok((Vec::new(), None))).unwrap();
            let pool = BlockPool::default();
            let start = Instant::now();
            let clock = Cell::new(start);
            let writes = Cell::new(0);
            let result = DocumentImport::new((2 * BLOCK + 17) as u64).timeouts(
                Duration::from_secs(1), Duration::from_secs(5),
            ).copy_blocks::<true>(
                (rx, &pool), start, &|| false, |_, _| {},
                || clock.get(),
                |block| {
                    let n = writes.get();
                    writes.set(n + 1);
                    if n < 2 {
                        assert!(!pool.enabled.load(Ordering::Relaxed));
                        assert!(pool.spare.lock().unwrap().is_none());
                        assert_eq!(block.len(), BLOCK);
                        if late && n == 1 {
                            clock.set(start + Duration::from_secs(1));
                        }
                    } else {
                        assert_eq!(block, [3; 17]);
                        assert!(pool.enabled.load(Ordering::Relaxed));
                    }
                    Ok(())
                },
            );
            if late {
                assert_eq!(result.unwrap_err().kind(), ErrorKind::TimedOut);
                assert!(!pool.enabled.load(Ordering::Relaxed));
                assert!(pool.spare.lock().unwrap().is_none());
            } else {
                assert_eq!(result.unwrap().0, (2 * BLOCK + 17) as u64);
                assert_eq!(writes.get(), 3);
                assert!(pool.enabled.load(Ordering::Relaxed));
                let spare = pool.take(BLOCK);
                assert_eq!(spare.as_ptr(), pointer);
                assert!(spare.iter().all(|&byte| byte == 2));
            }
        }
    }

    #[test]
    fn collecting_document_does_not_enable_streaming_pool() {
        let (tx, rx) = mpsc::sync_channel(4);
        for marker in [1, 2, 3] {
            tx.send(Ok((vec![marker; BLOCK], None))).unwrap();
        }
        tx.send(Ok((Vec::new(), None))).unwrap();
        let pool = BlockPool::default();
        let start = Instant::now();
        let writes = Cell::new(0);
        let result = DocumentImport::new((3 * BLOCK) as u64).copy_blocks::<false>(
            (rx, &pool), start, &|| false, |_, _| {}, || start,
            |block| {
                let n = writes.get() + 1;
                writes.set(n);
                assert_eq!(block.len(), BLOCK);
                assert_eq!(block[0], n);
                Ok(())
            },
        );
        assert_eq!(result.unwrap().0, (3 * BLOCK) as u64);
        assert_eq!(writes.get(), 3);
        assert!(!pool.enabled.load(Ordering::Relaxed));
        assert!(pool.spare.lock().unwrap().is_none());
    }

    #[test]
    fn successful_write_must_finish_within_previous_progress_budget() {
        let idle = Duration::from_secs(1);
        let total = Duration::from_secs(5);
        for (delay, stop, expected) in [
            (Duration::from_millis(999), false, None),
            (idle, false, Some(ErrorKind::TimedOut)),
            (total, false, Some(ErrorKind::TimedOut)),
            (Duration::ZERO, true, Some(ErrorKind::Interrupted)),
        ] {
            let (tx, rx) = mpsc::sync_channel(2);
            tx.send(Ok((b"abc".to_vec(), Some(3)))).unwrap();
            tx.send(Ok((Vec::new(), Some(3)))).unwrap();
            let start = Instant::now();
            let clock = Cell::new(start);
            let cancelled = Cell::new(false);
            let writes = Cell::new(0);
            let reports = RefCell::new(Vec::new());
            let pool = BlockPool::default();
            let result = DocumentImport::new(3).timeouts(idle, total).copy_blocks::<true>(
                (rx, &pool),
                start,
                &|| cancelled.get(),
                |done, estimate| reports.borrow_mut().push((done, estimate)),
                || clock.get(),
                |block| {
                    assert_eq!(block, b"abc");
                    writes.set(writes.get() + 1);
                    clock.set(start + delay);
                    cancelled.set(stop);
                    Ok(())
                },
            );
            assert_eq!(writes.get(), 1);
            match expected {
                None => {
                    assert_eq!(result.unwrap(), (3, start + delay));
                    assert_eq!(*reports.borrow(), [(3, Some(3))]);
                    assert!(pool.spare.lock().unwrap().is_none());
                    assert!(!pool.enabled.load(Ordering::Relaxed));
                }
                Some(kind) => {
                    assert_eq!(result.unwrap_err().kind(), kind);
                    assert!(reports.borrow().is_empty());
                    assert!(pool.spare.lock().unwrap().is_none());
                    assert!(!pool.enabled.load(Ordering::Relaxed));
                }
            }
        }
    }
}

#[cfg(test)]
mod read_buffer_tests {
    use super::*;

    #[test]
    fn a_short_document_reserves_only_its_received_bytes() {
        let mut data = Vec::new();
        append_document_block(&mut data, b"", 0).unwrap();
        assert_eq!(data.capacity(), 0);
        append_document_block(&mut data, b"abc", 64 << 20).unwrap();
        assert_eq!(data, b"abc");
        assert_eq!(data.capacity(), 3);
        append_document_block(&mut data, b"def", 64 << 20).unwrap();
        assert_eq!(data, b"abcdef");
        assert_eq!(data.capacity(), 1 << 20);
    }

    #[test]
    fn short_prefix_then_full_chunks_keeps_capacity_within_budget() {
        let limit = 2 * (1 << 20) + 19;
        let mut data = Vec::new();
        let mut expected = Vec::new();
        let chunk = [0xaa; BLOCK];
        for block in [b"hello".as_slice()].into_iter().chain(std::iter::repeat_n(chunk.as_slice(), 33)) {
            let block = &block[..block.len().min(limit - data.len())];
            append_document_block(&mut data, block, limit as u64).unwrap();
            expected.extend_from_slice(block);
            assert!(data.capacity() <= limit);
        }
        assert_eq!(data.len(), limit);
        assert_eq!(data, expected);
        let mut full_first = Vec::new();
        append_document_block(&mut full_first, &chunk, limit as u64).unwrap();
        assert_eq!(full_first.capacity(), 1 << 20);
    }
}

// Large collections use bounded growth based only on bytes actually read.
// Ordinary short-document capacity and the caller's ceiling stay exact.
#[cfg(test)]
#[test]
fn large_document_growth_reduces_reservations_without_exceeding_limit() {
    const MIB: usize = 1 << 20;
    let limit = 16 * MIB + 19;
    let chunk = [0x5a; BLOCK];
    let mut data = Vec::new();
    let mut reservations = 0;
    while data.len() < limit {
        let n = (limit - data.len()).min(BLOCK);
        let before = data.capacity();
        let used = data.len();
        append_document_block(&mut data, &chunk[..n], limit as u64).unwrap();
        if data.capacity() != before {
            reservations += 1;
            let step = if before >= 8 * MIB { MIB.max(before / 8) } else { MIB };
            assert!(data.capacity() <= used + step);
        }
        assert!(data.capacity() <= limit);
    }
    assert_eq!(data.len(), limit);
    assert!(data.iter().all(|&byte| byte == 0x5a));
    assert!(reservations < limit.div_ceil(MIB));
}
