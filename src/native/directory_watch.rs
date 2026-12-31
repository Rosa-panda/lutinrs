//! App-owned directory notifications via Linux/Android inotify.
use std::{
    ffi::{c_char, CString, OsStr},
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
};

const NONBLOCK: i32 = 0x800;
const CLOEXEC: i32 = 0x80000;
const ONLYDIR: u32 = 0x0100_0000;
const OVERFLOW: u32 = 0x0000_4000;
const IGNORED: u32 = 0x0000_8000;
const UNMOUNT: u32 = 0x0000_2000;
const DELETE_SELF: u32 = 0x0000_0400;
const MOVE_SELF: u32 = 0x0000_0800;
const IS_DIR: u32 = 0x4000_0000;
const HEADER: usize = 16;
/// Headroom for a complete event carrying a maximum-length Linux entry name.
pub const MIN_DIRECTORY_EVENT_BYTES: usize = HEADER + 256;

#[link(name = "c")]
unsafe extern "C" {
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_add_watch(fd: i32, path: *const c_char, mask: u32) -> i32;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryChangeFlags(u32);
impl DirectoryChangeFlags {
    pub fn raw(self) -> u32 {
        self.0
    }
    pub fn is_directory(self) -> bool {
        self.0 & IS_DIR != 0
    }

    pub const CREATED: u32 = 0x100;
    pub const REMOVED: u32 = 0x200;
    pub const MOVED_FROM: u32 = 0x40;
    pub const MOVED_TO: u32 = 0x80;
    pub const CLOSED_AFTER_WRITE: u32 = 0x08;
    pub const ATTRIBUTE_CHANGED: u32 = 0x04;
    /// The set of child entry interests accepted by this watch.
    pub const ALL_ENTRY_CHANGES: u32 = Self::CREATED | Self::REMOVED | Self::MOVED_FROM
        | Self::MOVED_TO | Self::CLOSED_AFTER_WRITE | Self::ATTRIBUTE_CHANGED;
}

#[derive(Debug, Eq, PartialEq)]
pub enum DirectoryChange<'buffer> {
    /// Byte-preserving entry name relative to the watched directory. Move
    /// cookies can correlate a pair, but events may be missing after overflow.
    Entry {
        name: &'buffer OsStr,
        flags: DirectoryChangeFlags,
        move_cookie: u32,
    },
    /// Kernel watch queue overflowed. Cached directory state must be rebuilt.
    RescanRequired,
    /// The watched directory moved, disappeared, unmounted, changed its
    /// own metadata, or stopped being watched. Its cached state may be stale.
    DirectoryChanged,
}

/// Summarized invalidation for one app-directory entry. Flags may have
/// been coalesced in the kernel and are not proof of the current file state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryTargetBatch {
    /// Bitwise union of flags on the selected name in this batch.
    pub flags: Option<DirectoryChangeFlags>,
    /// Number of matching records, not number of kernel operations.
    pub observed_events: usize,
    pub rescan_required: bool,
    pub directory_changed: bool,
}
impl DirectoryTargetBatch {
    pub const fn needs_refresh(self) -> bool {
        self.observed_events != 0 || self.rescan_required || self.directory_changed
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectoryTargetWait {
    Refresh(DirectoryTargetBatch),
    Cancelled,
    TimedOut,
}

/// Match a child name and any of its selected entry change flags. The mask
/// uses the DirectoryChangeFlags constants; overflow and moved/removed
/// watch notices ignore this filter and still request a rescan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryTargetFilter<'name> {
    pub name: &'name OsStr,
    pub events: u32,
}

impl<'name> DirectoryTargetFilter<'name> {
    const fn all(name: &'name OsStr) -> Self {
        Self { name, events: DirectoryChangeFlags::ALL_ENTRY_CHANGES }
    }
}

/// One batch of refresh notices in the caller's target order. A
/// directory-wide barrier applies to every selected name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectoryTargetsWait<const N: usize> {
    Refresh([DirectoryTargetBatch; N]),
    Cancelled,
    TimedOut,
}

/// One watch over a caller-owned directory. Nonrecursive, and only watches
/// the inode already opened by the caller; no scan or background thread.
pub struct NativeDirectoryWatch {
    fd: File,
    watch: i32,
    entry_interests: u32,
}

impl NativeDirectoryWatch {
    pub fn new(app_directory: &File) -> io::Result<Self> {
        Self::with_entry_interests(app_directory, DirectoryChangeFlags::ALL_ENTRY_CHANGES)
    }

    /// Subscribe in the kernel to a nonempty subset of child entry kinds.
    /// For example, close-only avoids queueing a create while its writer is
    /// open. Include MOVED_TO separately if writers use atomic rename.
    /// All names with a subscribed kind can still reach the queue. Watches
    /// remain nonrecursive, and lifecycle and overflow notices are unchanged.
    pub fn with_entry_interests(app_directory: &File, entry_interests: u32) -> io::Result<Self> {
        validate_entry_interests(entry_interests)?;
        if !app_directory.metadata()?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected app directory",
            ));
        }
        // Resolve a live caller-owned descriptor instead of reopening a
        // pathname whose directory or symlink could have changed.
        let path = CString::new(format!("/proc/self/fd/{}", app_directory.as_raw_fd()))
            .map_err(|_| io::Error::other("invalid app directory descriptor"))?;
        // SAFETY: exact Linux/Bionic ABI, public nonblocking/close-on-exec flags.
        let raw = unsafe { inotify_init1(NONBLOCK | CLOEXEC) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation transfers an independent descriptor.
        let fd = unsafe { File::from_raw_fd(raw) };
        let mask = ONLYDIR | DELETE_SELF | MOVE_SELF | entry_interests;
        // SAFETY: both caller directory and inotify descriptor are live, and
        // path is a NUL-terminated procfd reference for that exact directory.
        let watch = unsafe { inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) };
        if watch < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd, watch, entry_interests })
    }

    /// Duplicate only for native poll registration.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.fd.try_clone().map(OwnedFd::from)
    }

    /// Read one available kernel batch into caller-owned reusable storage.
    /// Names borrow this buffer. WouldBlock yields an empty iterator.
    pub fn read_batch<'buffer>(
        &mut self,
        buffer: &'buffer mut [u8],
    ) -> io::Result<DirectoryChanges<'buffer>> {
        validate_scratch(buffer)?;
        let n = match self.fd.read(buffer) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => 0,
            Err(e) => return Err(e),
        };
        Ok(DirectoryChanges {
            remaining: &buffer[..n],
            watch: self.watch,
        })
    }

    /// Consume one available batch for an exact, byte-preserved child
    /// name. The watcher is dedicated to this check: unrelated entry
    /// notices in this batch are consumed, but overflow and directory
    /// watch changes always survive filtering. No rescan is performed.
    pub fn read_target_batch(
        &mut self,
        target: &OsStr,
        buffer: &mut [u8],
    ) -> io::Result<DirectoryTargetBatch> {
        Ok(self.read_targets_batch(&[target], buffer)?[0])
    }

    /// Consume one batch for one to eight distinct child names. Results
    /// follow caller order, even for names with no notice. Other names are
    /// consumed; overflow and lifecycle notices affect every slot.
    /// Invalid selections are rejected before reading the watch.
    pub fn read_targets_batch<const N: usize>(
        &mut self,
        targets: &[&OsStr; N],
        buffer: &mut [u8],
    ) -> io::Result<[DirectoryTargetBatch; N]> {
        self.read_filtered_targets_batch(&targets.map(DirectoryTargetFilter::all), buffer)
    }

    /// Like read_targets_batch, but only selected change kinds count for
    /// each name. The result retains full flags for each matching record.
    /// A zero, unknown, or wholly unsubscribed mask fails before reading.
    /// A partial overlap matches only the subscribed kinds.
    pub fn read_filtered_targets_batch<const N: usize>(
        &mut self,
        targets: &[DirectoryTargetFilter<'_>; N],
        buffer: &mut [u8],
    ) -> io::Result<[DirectoryTargetBatch; N]> {
        validate_targets(targets, self.entry_interests)?;
        summarize_targets(targets, self.read_batch(buffer)?)
    }

    /// Wait for the named entry or a directory lifecycle/overflow notice.
    /// Unrelated records are consumed, so dedicate the watch to this target.
    /// Cancellation wins if both descriptors are ready in the same poll
    /// and consumes neither descriptor then. Past batches may already have
    /// been read. Drain cancellation explicitly before trying again.
    /// A zero timeout performs one poll and at most one batch read. No
    /// reopening or rescan happens automatically.
    pub fn wait_target_cancellable(
        &mut self,
        target: &OsStr,
        buffer: &mut [u8],
        timeout: std::time::Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<DirectoryTargetWait> {
        Ok(match self.wait_targets_cancellable(&[target], buffer, timeout, cancellation)? {
            DirectoryTargetsWait::Refresh([batch]) => DirectoryTargetWait::Refresh(batch),
            DirectoryTargetsWait::Cancelled => DirectoryTargetWait::Cancelled,
            DirectoryTargetsWait::TimedOut => DirectoryTargetWait::TimedOut,
        })
    }

    /// Wait until a single batch reports at least one selected name or a
    /// directory barrier. Cancellation observed in the same poll wins
    /// without consuming either descriptor. Does not wait for every name.
    pub fn wait_targets_cancellable<const N: usize>(
        &mut self,
        targets: &[&OsStr; N],
        buffer: &mut [u8],
        timeout: std::time::Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<DirectoryTargetsWait<N>> {
        self.wait_filtered_targets_cancellable(
            &targets.map(DirectoryTargetFilter::all), buffer, timeout, cancellation,
        )
    }

    /// Wait for selected change kinds, without reporting other entry
    /// records consumed from the watch. Each mask must overlap this watch's
    /// kernel subscription. Lifecycle barriers and cancellation are unchanged.
    pub fn wait_filtered_targets_cancellable<const N: usize>(
        &mut self,
        targets: &[DirectoryTargetFilter<'_>; N],
        buffer: &mut [u8],
        timeout: std::time::Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<DirectoryTargetsWait<N>> {
        use super::fence_wait::{read_or_cancel_once, wait_until_ready, CancellableReadiness};
        use std::time::Instant;

        validate_targets(targets, self.entry_interests)?;
        validate_scratch(buffer)?;
        let mut result = DirectoryTargetsWait::TimedOut;
        let cancel = cancellation.borrowed_poll_fd();
        wait_until_ready(timeout, Instant::now, |millis| {
            result = match read_or_cancel_once(self.fd.as_fd(), cancel, millis)? {
                CancellableReadiness::Pending => return Ok(false),
                CancellableReadiness::Cancelled => DirectoryTargetsWait::Cancelled,
                CancellableReadiness::Ready => {
                    let batch = summarize_targets(targets, self.read_batch(buffer)?)?;
                    if !batch.iter().any(|target| target.needs_refresh()) {
                        return Ok(false);
                    }
                    DirectoryTargetsWait::Refresh(batch)
                }
            };
            Ok(true)
        })?;
        Ok(result)
    }
}

fn validate_entry_interests(events: u32) -> io::Result<()> {
    if events == 0 || events & !DirectoryChangeFlags::ALL_ENTRY_CHANGES != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid directory entry interests"));
    }
    Ok(())
}

fn validate_targets(targets: &[DirectoryTargetFilter<'_>], subscribed: u32) -> io::Result<()> {
    if !(1..=8).contains(&targets.len()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected one to eight directory targets"));
    }
    for (index, &target) in targets.iter().enumerate() {
        validate_target(target.name)?;
        validate_entry_interests(target.events)?;
        if target.events & subscribed == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "directory target mask is not subscribed"));
        }
        if targets[..index].iter().any(|prior| prior.name == target.name) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "duplicate directory target"));
        }
    }
    Ok(())
}

fn validate_scratch(buffer: &[u8]) -> io::Result<()> {
    if buffer.len() < MIN_DIRECTORY_EVENT_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "inotify scratch too small"));
    }
    Ok(())
}

fn validate_target(target: &OsStr) -> io::Result<()> {
    let bytes = target.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 255
        || matches!(bytes, b"." | b"..")
        || bytes.contains(&b'/')
        || bytes.contains(&0)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected one app directory entry name",
        ));
    }
    Ok(())
}

// inotify names are byte-preserving and NUL-terminated, with optional
// alignment padding. Scan long names in native words, then find the
// exact first zero within the matching word. No unaligned loads or
// reads past the event's declared name extent.
#[inline]
fn name_end(name: &[u8]) -> Option<usize> {
    if name.len() < 24 {
        return name.iter().position(|&byte| byte == 0);
    }
    const ONE: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (words, tail) = name.as_chunks::<8>();
    for (index, &bytes) in words.iter().enumerate() {
        let word = u64::from_ne_bytes(bytes);
        if (word.wrapping_sub(ONE) & !word & HIGH) != 0 {
            return bytes.iter().position(|&byte| byte == 0).map(|at| index * 8 + at);
        }
    }
    tail.iter().position(|&byte| byte == 0).map(|at| words.len() * 8 + at)
}

pub struct DirectoryChanges<'buffer> {
    remaining: &'buffer [u8],
    watch: i32,
}
impl<'buffer> Iterator for DirectoryChanges<'buffer> {
    type Item = io::Result<DirectoryChange<'buffer>>;

    fn next(&mut self) -> Option<Self::Item> {
        let remaining = self.remaining;
        if remaining.is_empty() {
            return None;
        }
        let invalid =
            || io::Error::new(io::ErrorKind::InvalidData, "invalid native directory event");
        let parsed = (|| {
            let (header, tail) = remaining.split_at_checked(HEADER).ok_or_else(invalid)?;
            let word =
                |at| u32::from_ne_bytes(header[at..at + 4].try_into().expect("checked header"));
            let wd = word(0) as i32;
            let flags = word(4);
            let cookie = word(8);
            let len = word(12) as usize;
            let (name, rest) = tail.split_at_checked(len).ok_or_else(invalid)?;
            let event = if flags & OVERFLOW != 0 && wd == -1 {
                DirectoryChange::RescanRequired
            } else if wd != self.watch {
                return Err(invalid());
            } else if flags & (IGNORED | UNMOUNT | DELETE_SELF | MOVE_SELF) != 0
                || (len == 0 && cookie == 0 && flags & DirectoryChangeFlags::ATTRIBUTE_CHANGED != 0)
            {
                // A directory's own metadata notification has no child name.
                // It is an invalidation barrier, not a malformed record.
                DirectoryChange::DirectoryChanged
            } else {
                let end = name_end(name)
                    .filter(|n| *n > 0)
                    .ok_or_else(invalid)?;
                DirectoryChange::Entry {
                    name: OsStr::from_bytes(&name[..end]),
                    flags: DirectoryChangeFlags(flags),
                    move_cookie: cookie,
                }
            };
            Ok((event, rest))
        })();
        match parsed {
            Ok((event, rest)) => {
                self.remaining = rest;
                Some(Ok(event))
            }
            Err(error) => {
                self.remaining = &[];
                Some(Err(error))
            }
        }
    }
}

fn summarize_targets<const N: usize>(
    targets: &[DirectoryTargetFilter<'_>; N],
    events: DirectoryChanges<'_>,
) -> io::Result<[DirectoryTargetBatch; N]> {
    let mut result = [DirectoryTargetBatch {
        flags: None,
        observed_events: 0,
        rescan_required: false,
        directory_changed: false,
    }; N];
    let mut overflow = false;
    let mut changed = false;
    for event in events {
        match event? {
            DirectoryChange::Entry { name, flags, .. } => {
                if let Some(index) = targets.iter().position(|target|
                    name == target.name && flags.raw() & target.events != 0
                ) {
                    let slot = &mut result[index];
                    let combined = slot.flags.map_or(0, DirectoryChangeFlags::raw) | flags.raw();
                    slot.flags = Some(DirectoryChangeFlags(combined));
                    slot.observed_events = slot.observed_events.saturating_add(1);
                }
            }
            DirectoryChange::RescanRequired => overflow = true,
            DirectoryChange::DirectoryChanged => changed = true,
        }
    }
    for slot in &mut result {
        slot.rescan_required = overflow;
        slot.directory_changed = changed;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(wd: i32, mask: u32, cookie: u32, name: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for word in [wd as u32, mask, cookie, name.len() as u32] {
            out.extend_from_slice(&word.to_ne_bytes());
        }
        out.extend_from_slice(name);
        out
    }

    #[test]
    fn target_filter_preserves_barriers_even_with_no_matching_names() {
        let mut bytes = record(1, DirectoryChangeFlags::MOVED_TO, 31, b"other\0");
        bytes.extend(record(-1, OVERFLOW, 0, &[]));
        bytes.extend(record(1, IGNORED, 0, &[]));
        let [changes, missed] = summarize_targets(
            &[
                DirectoryTargetFilter { name: OsStr::new("target"), events: DirectoryChangeFlags::MOVED_TO },
                DirectoryTargetFilter { name: OsStr::new("also-missing"), events: DirectoryChangeFlags::REMOVED },
            ],
            DirectoryChanges {
                remaining: &bytes,
                watch: 1,
            },
        )
        .unwrap();
        assert!(changes.needs_refresh() && changes.rescan_required && changes.directory_changed);
        assert_eq!((changes.flags, changes.observed_events), (None, 0));
        assert_eq!(missed, changes);
        let bytes = [
            record(9, DirectoryChangeFlags::CREATED, 0, &[0xef, 0]),
            record(9, DirectoryChangeFlags::CLOSED_AFTER_WRITE, 0, &[0xef, 0]),
        ]
        .concat();
        let [changes] = summarize_targets(
            &[DirectoryTargetFilter::all(OsStr::from_bytes(&[0xef]))],
            DirectoryChanges {
                remaining: &bytes,
                watch: 9,
            },
        )
        .unwrap();
        assert!(changes.needs_refresh());
        assert_eq!(changes.observed_events, 2);
        assert_eq!(
            changes.flags.unwrap().raw(),
            DirectoryChangeFlags::CREATED | DirectoryChangeFlags::CLOSED_AFTER_WRITE
        );
    }

    #[test]
    fn parser_distinguishes_overflow_lifecycle_and_byte_preserving_names() {
        let mut bytes = record(1, DirectoryChangeFlags::MOVED_TO, 9, &[0xe2, 0x00, 0, 0]);
        bytes.extend(record(-1, OVERFLOW, 0, &[]));
        bytes.extend(record(1, IGNORED, 0, &[]));
        let mut batch = DirectoryChanges {
            remaining: &bytes,
            watch: 1,
        };
        let event = batch.next().unwrap().unwrap();
        assert_eq!(
            event,
            DirectoryChange::Entry {
                name: OsStr::from_bytes(&[0xe2]),
                flags: DirectoryChangeFlags(DirectoryChangeFlags::MOVED_TO),
                move_cookie: 9,
            }
        );
        assert_eq!(
            batch.next().unwrap().unwrap(),
            DirectoryChange::RescanRequired
        );
        assert_eq!(
            batch.next().unwrap().unwrap(),
            DirectoryChange::DirectoryChanged
        );
        assert!(batch.next().is_none());
    }

    #[test]
    fn unnamed_directory_attribute_event_preserves_following_child_notice() {
        let mut bytes = record(1, DirectoryChangeFlags::ATTRIBUTE_CHANGED, 0, &[]);
        bytes.extend(record(1, DirectoryChangeFlags::CLOSED_AFTER_WRITE, 0, b"later\0"));
        let target = OsStr::new("later");
        let [batch] = summarize_targets(
            &[DirectoryTargetFilter::all(target)],
            DirectoryChanges { remaining: &bytes, watch: 1 },
        ).unwrap();
        assert!(batch.directory_changed);
        assert_eq!(batch.observed_events, 1);
        assert_eq!(batch.flags.unwrap().raw(), DirectoryChangeFlags::CLOSED_AFTER_WRITE);
    }

    #[test]
    fn parser_rejects_wrong_watch_and_truncated_records() {
        let mut truncated = record(1, DirectoryChangeFlags::CREATED, 0, b"xyz\0");
        truncated.pop();
        for bad in [
            vec![0; 15],
            record(2, DirectoryChangeFlags::CREATED, 0, b"x\0"),
            truncated,
        ] {
            let mut batch = DirectoryChanges {
                remaining: &bad,
                watch: 1,
            };
            assert_eq!(
                batch.next().unwrap().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert!(batch.next().is_none());
        }
    }

    #[test]
    fn linux_watch_reads_real_filesystem_event_and_drains() {
        use std::{
            path::PathBuf,
            sync::atomic::{AtomicUsize, Ordering},
        };
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "lutinrs-watch-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("only-fixture"));
                let _ = std::fs::remove_file(self.0.join("unrelated"));
                let _ = std::fs::remove_file(self.0.join("second-fixture"));
                let _ = std::fs::remove_file(self.0.join("filtered-fixture"));
                let _ = std::fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let root = File::open(&path).unwrap();
        let mut watcher = NativeDirectoryWatch::new(&root).unwrap();
        let mut scratch = [0; 4096];
        assert!(watcher.read_batch(&mut scratch).unwrap().next().is_none());
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(path.join("only-fixture"), b"data").unwrap();
        let entries: Vec<_> = watcher
            .read_batch(&mut scratch)
            .unwrap()
            .collect::<io::Result<_>>()
            .unwrap();
        assert_eq!(entries.first(), Some(&DirectoryChange::DirectoryChanged));
        assert!(entries.iter().any(|event| matches!(event, DirectoryChange::Entry { name, flags, .. }
            if *name == "only-fixture" && flags.raw() & DirectoryChangeFlags::CLOSED_AFTER_WRITE != 0)));
        assert!(watcher.read_batch(&mut scratch).unwrap().next().is_none());

        use crate::native::NativeEventCounter;
        use std::{num::NonZeroU64, time::Duration};
        let mut cancel = NativeEventCounter::new().unwrap();
        let name = OsStr::new("only-fixture");
        std::fs::write(path.join("unrelated"), b"noise").unwrap();
        assert_eq!(
            watcher.wait_target_cancellable(name, &mut scratch, Duration::from_millis(5), &cancel).unwrap(),
            DirectoryTargetWait::TimedOut,
        );
        std::fs::write(path.join(name), b"update").unwrap();
        cancel.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
        assert_eq!(
            watcher.wait_target_cancellable(name, &mut scratch, Duration::ZERO, &cancel).unwrap(),
            DirectoryTargetWait::Cancelled,
        );
        assert_eq!(cancel.try_take().unwrap(), Some(NonZeroU64::MIN));
        assert!(matches!(
            watcher.wait_target_cancellable(name, &mut scratch, Duration::ZERO, &cancel).unwrap(),
            DirectoryTargetWait::Refresh(batch)
                if batch.flags.is_some_and(|flags| flags.raw() & DirectoryChangeFlags::CLOSED_AFTER_WRITE != 0)
        ));

        let second = OsStr::new("second-fixture");
        std::fs::write(path.join(name), b"one").unwrap();
        std::fs::write(path.join(second), b"two").unwrap();
        assert_eq!(watcher.read_targets_batch(&[name, name], &mut scratch).unwrap_err().kind(),
            io::ErrorKind::InvalidInput);
        assert_eq!(watcher.read_targets_batch(&[], &mut scratch).unwrap_err().kind(),
            io::ErrorKind::InvalidInput);
        cancel.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
        assert_eq!(watcher.wait_targets_cancellable(&[second, name], &mut scratch, Duration::ZERO, &cancel).unwrap(),
            DirectoryTargetsWait::Cancelled);
        assert_eq!(cancel.try_take().unwrap(), Some(NonZeroU64::MIN));
        let DirectoryTargetsWait::Refresh([right, left]) =
            watcher.wait_targets_cancellable(&[second, name], &mut scratch, Duration::ZERO, &cancel).unwrap()
        else { panic!("both app-private notifications were not retained"); };
        assert!(right.flags.is_some_and(|flags| flags.raw() & DirectoryChangeFlags::CREATED != 0));
        assert!(left.flags.is_some_and(|flags| flags.raw() & DirectoryChangeFlags::CLOSED_AFTER_WRITE != 0
            && flags.raw() & DirectoryChangeFlags::CREATED == 0));
        assert!(watcher.read_targets_batch(&[second, name], &mut scratch).unwrap().iter().all(|batch| !batch.needs_refresh()));

        use std::io::Write;
        let filtered = OsStr::new("filtered-fixture");
        let mut close_only = NativeDirectoryWatch::with_entry_interests(&root, DirectoryChangeFlags::CLOSED_AFTER_WRITE).unwrap();
        for bad in [0, DirectoryChangeFlags::CLOSED_AFTER_WRITE | MOVE_SELF] {
            assert_eq!(NativeDirectoryWatch::with_entry_interests(&root, bad).err().unwrap().kind(), io::ErrorKind::InvalidInput);
        }
        let mut writer = File::create(path.join(filtered)).unwrap();
        writer.write_all(b"unfinished").unwrap();
        assert!(close_only.read_batch(&mut scratch).unwrap().next().is_none());
        let closed = DirectoryTargetFilter { name: filtered, events: DirectoryChangeFlags::CLOSED_AFTER_WRITE };
        assert_eq!(watcher.read_filtered_targets_batch(&[DirectoryTargetFilter { events: 0, ..closed }], &mut scratch)
            .unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(watcher.wait_filtered_targets_cancellable(&[closed], &mut scratch, Duration::ZERO, &cancel)
            .unwrap(), DirectoryTargetsWait::TimedOut);
        drop(writer);
        let DirectoryTargetsWait::Refresh([finished]) =
            watcher.wait_filtered_targets_cancellable(&[closed], &mut scratch, Duration::ZERO, &cancel).unwrap()
        else { panic!("ignored close of an app-owned file"); };
        assert_eq!(finished.observed_events, 1);
        assert!(finished.flags.is_some_and(|flags| flags.raw() == DirectoryChangeFlags::CLOSED_AFTER_WRITE));
        assert_eq!(close_only.read_filtered_targets_batch(
            &[DirectoryTargetFilter { events: DirectoryChangeFlags::CREATED, ..closed }], &mut scratch,
        ).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let [closed_event] = close_only.read_filtered_targets_batch(
            &[DirectoryTargetFilter { events: DirectoryChangeFlags::CREATED | closed.events, ..closed }],
            &mut scratch,
        ).unwrap();
        assert_eq!(closed_event.observed_events, 1);
        assert_eq!(closed_event.flags.unwrap().raw(), DirectoryChangeFlags::CLOSED_AFTER_WRITE);
    }
}

#[cfg(test)]
#[test]
fn directory_name_terminator_keeps_exact_first_zero_at_every_word_boundary() {
    for length in [0, 1, 7, 8, 15, 16, 23, 24, 25, 31, 32, 63, 64, 127, 255, 256, 1025] {
        for offset in 0..8 {
            for byte in [1, 0x7f, 0x80, 0xff] {
                let mut storage = vec![byte; length + offset];
                let name = &mut storage[offset..];
                assert_eq!(name_end(name), None);
                for at in 0..length {
                    name[at] = 0;
                    assert_eq!(name_end(name), name.iter().position(|&b| b == 0));
                    if at + 1 < length {
                        name[at + 1] = 0;
                        assert_eq!(name_end(name), Some(at));
                        name[at + 1] = byte;
                    }
                    name[at] = byte;
                }
            }
        }
    }
    let mut state = 0x5f3a2178u32;
    for len in 0..=512 {
        let mut bytes = vec![0; len];
        for byte in &mut bytes {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (state >> 24) as u8;
        }
        assert_eq!(name_end(&bytes), bytes.iter().position(|&b| b == 0));
        for byte in &mut bytes { *byte = (*byte).max(1); }
        assert_eq!(name_end(&bytes), None);
    }

}
