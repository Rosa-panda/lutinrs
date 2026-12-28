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
#[derive(Debug, Clone, Copy)]
pub struct DocumentImport {
    limit: u64,
    idle: Duration,
    total: Duration,
}
impl DocumentImport {
    /// Defaults to 45 s without progress and 10 minutes overall.
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            idle: Duration::from_secs(45),
            total: Duration::from_secs(600),
        }
    }
    pub fn timeouts(mut self, idle: Duration, total: Duration) -> Self {
        self.idle = idle;
        self.total = total;
        self
    }
    fn check(&self, start: Instant, last: Instant, cancel: &impl Fn() -> bool) -> io::Result<()> {
        if cancel() {
            return Err(Error::new(
                ErrorKind::Interrupted,
                "document import cancelled",
            ));
        }
        if start.elapsed() >= self.total || last.elapsed() >= self.idle {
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
        self.copy(input, start, &cancel, progress, |b| {
            if data.capacity() - data.len() < b.len() {
                let headroom = self.limit.saturating_sub(data.len() as u64).min(1 << 20) as usize;
                data.try_reserve_exact(headroom)
                    .map_err(|_| ErrorKind::OutOfMemory)?;
            }
            data.extend_from_slice(b);
            Ok(())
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
        let (_, last) = self.copy(input, start, &cancel, progress, |b| out.write_all(b))?;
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
        let (done, last) = self.copy(input, start, &cancel, progress, |b| out.write_all(b))?;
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
    fn copy(
        self,
        input: File,
        start: Instant,
        cancel: &impl Fn() -> bool,
        mut progress: impl FnMut(u64, Option<u64>),
        mut write: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(u64, Instant)> {
        self.check(start, start, cancel)?;
        let (tx, rx) = mpsc::sync_channel(1);
        let stop = Stop::new()?;
        let signal = stop.0.clone();
        std::thread::Builder::new().spawn(move || {
            if let Err(error) = provider(input, self.limit, &signal, &tx) {
                let _ = tx.send(Err(error));
            }
        })?;
        let mut done = 0;
        let mut last = start;
        let mut reported_total = None;
        loop {
            self.check(start, last, cancel)?;
            let wait = CHECK
                .min(self.idle.saturating_sub(last.elapsed()))
                .min(self.total.saturating_sub(start.elapsed()));
            let (block, total) = match rx.recv_timeout(wait) {
                Ok(msg) => msg?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(Error::other("document reader exited")),
            };
            self.check(start, last, cancel)?;
            if block.is_empty() {
                // EOF can invalidate an exaggerated provider length even when
                // the last nonempty block still fit the estimate.
                if done == 0 || total != reported_total {
                    progress(done, total)
                }
                self.check(start, last, cancel)?;
                return Ok((done, last));
            }
            write(&block)?;
            done += block.len() as u64;
            last = Instant::now();
            reported_total = total;
            progress(done, total);
        }
    }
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
struct Signal {
    cancel: AtomicBool,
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
fn provider(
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
        let mut block = vec![0; remaining.saturating_add(1).min(BLOCK as u64) as usize];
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
