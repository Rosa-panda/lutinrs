//! Stream a new app-local file and publish it with directory-relative rename.
//!
//! For a small document in an existing application-private directory, call on
//! a worker thread. No storage permission is required. Use a single file name,
//! never an untrusted path. Use `begin` instead for streaming large data.
//!
//! ```no_run
//! # #[cfg(target_os = "android")]
//! fn preferences(files_dir: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
//!     use lutin_android_bridge::native::AtomicFile;
//!     let dir = std::fs::File::open(files_dir)?;
//!     AtomicFile::save(&dir, "theme", b"dark")?;
//!     let theme = AtomicFile::read(&dir, "theme", 32)?;
//!     assert_eq!(theme, b"dark");
//!     Ok(())
//! }
//! ```
use core::sync::atomic::{AtomicUsize, Ordering};
use std::{
    ffi::{c_char, CString, OsStr},
    fs::{File, Metadata},
    io::{self, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
};

const READ_WRITE: i32 = 2;
const CREATE: i32 = 0x40;
const EXCLUSIVE: i32 = 0x80;
const CLOSE_ON_EXEC: i32 = 0x80000;
const PATH_ONLY: i32 = 0x20_0000;
// Bionic uses the ARM fcntl flag layout on both ARM32 and ARM64.
#[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
const NO_FOLLOW: i32 = 0x8000;
#[cfg(not(any(target_arch = "arm", target_arch = "aarch64")))]
const NO_FOLLOW: i32 = 0x2_0000;
#[cfg(target_os = "android")]
type CloneIoctlCommand = i32; // Bionic's ioctl request is an int.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
type CloneIoctlCommand = core::ffi::c_ulong;

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
const FICLONERANGE: CloneIoctlCommand = 0x4020_940d;

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[link(name = "c")]
unsafe extern "C" {
    fn ioctl(fd: i32, command: CloneIoctlCommand, ...) -> i32;
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[repr(C)]
struct CFileCloneRange {
    source_fd: i64,
    source_offset: u64,
    source_length: u64,
    destination_offset: u64,
}
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
const _: () = {
    assert!(core::mem::size_of::<CFileCloneRange>() == 32);
    assert!(core::mem::offset_of!(CFileCloneRange, source_length) == 16);
};
const PREFIX: &str = ".lutinrs-stage-";
const ATTEMPTS: usize = 16;
static NEXT: AtomicUsize = AtomicUsize::new(1);

#[link(name = "c")]
unsafe extern "C" {
    fn openat(dir: i32, path: *const c_char, flags: i32, ...) -> i32;
    fn flock(fd: i32, operation: i32) -> i32;
    fn renameat(old_dir: i32, from: *const c_char, new_dir: i32, to: *const c_char) -> i32;
    fn unlinkat(dir: i32, path: *const c_char, flags: i32) -> i32;
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[link(name = "c")]
unsafe extern "C" {
    fn sendfile64(out: i32, input: i32, offset: *mut i64, count: usize) -> isize;
    fn fallocate64(fd: i32, mode: i32, offset: i64, length: i64) -> i32;
    fn splice(
        input: i32,
        input_offset: *mut i64,
        output: i32,
        output_offset: *mut i64,
        length: usize,
        flags: u32,
    ) -> isize;
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
const RENAME_NOREPLACE: u32 = 1;

#[cfg(target_os = "android")]
fn rename_noreplace_api(
) -> Option<unsafe extern "C" fn(i32, *const c_char, i32, *const c_char, u32) -> i32> {
    use core::ffi::c_void;
    use std::sync::OnceLock;
    type Rename = unsafe extern "C" fn(i32, *const c_char, i32, *const c_char, u32) -> i32;
    static API: OnceLock<Option<Rename>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(c"libc.so", c"renameat2")
            // SAFETY: fixed API 30 public Bionic symbol with checked ABI.
            .map(|symbol| unsafe { core::mem::transmute::<*mut c_void, Rename>(symbol.as_ptr()) })
    })
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[link(name = "c")]
unsafe extern "C" {
    fn renameat2(old: i32, from: *const c_char, new: i32, to: *const c_char, flags: u32) -> i32;
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
const DIR_FLAG: i32 = if cfg!(any(target_arch = "arm", target_arch = "aarch64")) {
    0x4000
} else {
    0x10000
};

/// A verified directory handle with an Android path for std::fs operations.
/// Never retain its path after dropping the guard. Append only a validated
/// single component: this anchors the parent, not any further symlinks.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub struct AnchoredDirectory {
    directory: File,
    path: std::path::PathBuf,
}
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
impl AnchoredDirectory {
    pub fn open(root: &std::path::Path, source: &std::path::Path) -> io::Result<Self> {
        let directory = open_directory_beneath(root, source)?;
        Ok(Self::from_directory(directory))
    }
    fn from_directory(directory: File) -> Self {
        let path = format!("/proc/self/fd/{}", directory.as_raw_fd()).into();
        Self { directory, path }
    }
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

/// Recheck an entry after moving it away from its public name. A replacement
/// arriving at the original name after the claim is never unlinked. Linux has
/// no conditional unlink-by-inode: the caller still needs a cooperative volume
/// (this does not protect against a writer tampering inside the recovery dir).
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
impl AnchoredDirectory {
    /// Remove only a regular file or an empty directory. `validate` must
    /// compare the pinned metadata against the user's selected snapshot.
    /// An interrupted operation may leave `LutinRS-recovery-*/<original>`;
    /// do not auto-delete it. A failed rollback never overwrites a new file.
    pub fn remove_checked(
        &self,
        name: &OsStr,
        validate: impl FnOnce(&Metadata) -> io::Result<()>,
    ) -> io::Result<()> {
        self.claim_checked(name, validate, None)
    }

    /// Move a selected entry without replacing an existing destination.
    pub fn move_checked(
        &self,
        name: &OsStr,
        destination: &AnchoredDirectory,
        new_name: &OsStr,
        validate: impl FnOnce(&Metadata) -> io::Result<()>,
    ) -> io::Result<()> {
        entry_name(new_name)?;
        self.claim_checked(name, validate, Some(destination.path().join(new_name)))
    }

    fn claim_checked(
        &self,
        name: &OsStr,
        validate: impl FnOnce(&Metadata) -> io::Result<()>,
        destination: Option<std::path::PathBuf>,
    ) -> io::Result<()> {
        use std::{fs, io::Read};
        let component = entry_name(name)?;
        let source = self.path.join(name);
        // SAFETY: one live parent descriptor and one validated single name.
        let raw = unsafe {
            openat(
                self.directory.as_raw_fd(),
                component.as_ptr(),
                PATH_ONLY | NO_FOLLOW | CLOSE_ON_EXEC,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: this call owns the new descriptor until completion, which
        // prevents inode reuse between validation and the second check.
        let pinned = unsafe { File::from_raw_fd(raw) };
        let before = pinned.metadata()?;
        if !before.is_file() && !before.is_dir() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if destination.is_none()
            && before.is_dir()
            && fs::read_dir(format!("/proc/self/fd/{}", pinned.as_raw_fd()))?
                .next()
                .transpose()?
                .is_some()
        {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
        validate(&before)?;
        let mut token = [0u8; 16];
        File::open("/dev/urandom")?.read_exact(&mut token)?;
        let label = format!("LutinRS-recovery-{:032x}", u128::from_le_bytes(token));
        let stage = self.path.join(&label);
        fs::create_dir(&stage)?;
        let result = (|| {
            // Open the recovery directory relative to the pinned parent. Its
            // /proc alias is itself a symlink, not a trusted root to reopen.
            let c_label = CString::new(label.as_str()).map_err(|_| io::ErrorKind::InvalidInput)?;
            // SAFETY: only a generated single name, with O_NOFOLLOW and O_DIRECTORY.
            let raw = unsafe {
                openat(
                    self.directory.as_raw_fd(),
                    c_label.as_ptr(),
                    DIR_FLAG | NO_FOLLOW | CLOSE_ON_EXEC,
                )
            };
            if raw < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: verified successful openat, ownership transferred exactly once.
            let held = Self::from_directory(unsafe { File::from_raw_fd(raw) });
            let claimed = held.path.join(name);
            if before.is_dir() && !same_claimed_entry(&before, &pinned.metadata()?, true)? {
                // Directories get their full check here, before the claim,
                // because the claim itself may change their mtime (below).
                return Err(io::Error::other("entry changed during operation"));
            }
            rename_noreplace(&source, &claimed)?;
            let apply = (|| {
                let observed = claimed.symlink_metadata()?;
                // A cross-directory rename of a directory rewrites its ".."
                // entry; f2fs (f2fs_set_link, the usual Android /data
                // filesystem) then bumps the moved directory's own mtime.
                // dev+ino of the still-pinned inode prove it is the same
                // directory; its times were checked just before the claim.
                if !same_claimed_entry(&before, &observed, !before.is_dir())? {
                    return Err(io::Error::other("entry changed during operation"));
                }
                match destination {
                    Some(dst) => rename_noreplace(&claimed, &dst),
                    None if before.is_dir() => fs::remove_dir(&claimed),
                    None => fs::remove_file(&claimed),
                }
            })();
            if let Err(e) = apply {
                if rename_noreplace(&claimed, &source).is_err() {
                    return Err(io::Error::other(format!("restore failed; check {label}")));
                }
                return Err(e);
            }
            Ok(())
        })();
        let _ = fs::remove_dir(&stage); // never recursively clean a shared path
        result
    }
}

/// Whether `observed` is still the entry pinned as `before`. Identity is
/// dev+ino (the caller holds an O_PATH descriptor, so the inode cannot be
/// reused); `compare_times` also requires the same length and mtime.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
fn same_claimed_entry(before: &Metadata, observed: &Metadata, compare_times: bool) -> io::Result<bool> {
    if (observed.dev(), observed.ino()) != (before.dev(), before.ino()) {
        return Ok(false);
    }
    Ok(!compare_times || (observed.len(), observed.modified()?) == (before.len(), before.modified()?))
}

/// Open a regular file below a trusted absolute root. Reject parent
/// components, symlinks and special files, even in intermediate directories.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub fn open_regular_beneath(root: &std::path::Path, source: &std::path::Path) -> io::Result<File> {
    open_beneath(root, source, false)
}

/// Open any regular file the app can read, following symlinks as `File::open`
/// does. The path is first pinned with O_PATH, which never opens contents,
/// so a FIFO, socket or device fails at once instead of blocking the caller
/// (a FIFO with no writer would hang a plain open). The pinned inode is then
/// reopened for reading and checked to be the same regular file.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub fn open_regular(source: &std::path::Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let anchored = std::fs::OpenOptions::new().read(true).custom_flags(PATH_ONLY).open(source)?;
    let metadata = anchored.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected a regular file"));
    }
    reopen_anchored_app_file(anchored, &metadata)
}

/// Copy `input` from its start into a new file in `directory` that has no
/// name: it is created owner-only, unlinked at once, and read back from 0.
#[cfg(any(all(feature = "ui", target_os = "android"), all(test, target_os = "linux", target_env = "gnu")))]
pub(crate) fn private_snapshot(input: &File, directory: &std::path::Path) -> io::Result<File> {
    use std::{io::{Seek, SeekFrom}, os::unix::fs::{FileExt, OpenOptionsExt}, sync::atomic::{AtomicU64, Ordering}};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = directory.join(format!(
        ".lutinrs-export-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
    ));
    // The length when the copy starts bounds it: a source that keeps growing
    // does not keep the export going, and one that shrinks fails it.
    let metadata = input.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "export source is not a regular file"));
    }
    let length = metadata.len();
    let mut copy = std::fs::OpenOptions::new()
        .read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    // A copy that kept its name would leave the whole source in the cache.
    std::fs::remove_file(&path)?;
    // Positional reads: the caller's file offset is not assumed to be 0.
    let mut buffer = vec![0; 1 << 16];
    let mut offset = 0;
    while offset < length {
        let want = (length - offset).min(buffer.len() as u64) as usize;
        let read = match input.read_at(&mut buffer[..want], offset) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "export source shrank while it was copied")),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        copy.write_all_at(&buffer[..read], offset)?;
        offset += read as u64;
    }
    copy.seek(SeekFrom::Start(0))?;
    Ok(copy)
}

/// As `open_regular_beneath`, but return a directory descriptor (including root).
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub fn open_directory_beneath(
    root: &std::path::Path,
    source: &std::path::Path,
) -> io::Result<File> {
    open_beneath(root, source, true)
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
fn open_beneath(
    root: &std::path::Path,
    source: &std::path::Path,
    directory: bool,
) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Component;
    if !root.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let suffix = source
        .strip_prefix(root)
        .map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut parts = suffix.components().peekable();
    let mut file = File::options()
        .read(true)
        .custom_flags(DIR_FLAG | NO_FOLLOW)
        .open(root)?;
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let name = CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
        if parts.peek().is_none() && !directory {
            let (anchor, metadata) = anchor_regular_app_file(&file, &name)?;
            return reopen_anchored_app_file(anchor, &metadata);
        }
        // SAFETY: held parent, single component, no link following or creation.
        let fd = unsafe {
            openat(
                file.as_raw_fd(),
                name.as_ptr(),
                DIR_FLAG | NO_FOLLOW | CLOSE_ON_EXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        file = unsafe { File::from_raw_fd(fd) };
    }
    if directory {
        Ok(file)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

/// Atomically publish a file or directory without replacing an existing entry.
/// Both parent paths must already be trusted by the app. Cross-volume moves
/// and unsupported filesystems fail; never fall back to an overwriting rename.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub fn rename_noreplace(from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    const CWD: i32 = -100;
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: CString names remain live through the call.
    #[cfg(target_os = "android")]
    unsafe { rename_new_at(CWD, from.as_ptr(), to.as_ptr()) }
    // Host tests only: the glibc wrapper of the same no-replace operation.
    #[cfg(not(target_os = "android"))]
    rename_result(unsafe { renameat2(CWD, from.as_ptr(), CWD, to.as_ptr(), RENAME_NOREPLACE) })
}

// SAFETY: both names must be live, NUL-terminated strings.
#[cfg(target_os = "android")]
unsafe fn rename_new_at(dir: i32, from: *const c_char, to: *const c_char) -> io::Result<()> {
    use std::ffi::c_long;
    // SAFETY: fixed ABI, live directory and names. API 26–29 lack the libc
    // wrapper; reuse the same Linux no-replace operation, not a check-rename.
    let status = unsafe {
        if let Some(rename) = rename_noreplace_api() {
            rename(dir, from, dir, to, RENAME_NOREPLACE)
        } else {
            unsafe extern "C" {
                fn syscall(number: c_long, ...) -> c_long;
            }
            let nr = if cfg!(target_arch = "aarch64") {
                276
            } else if cfg!(target_arch = "x86_64") {
                316
            } else if cfg!(target_arch = "arm") {
                382
            } else if cfg!(target_arch = "x86") {
                353
            } else {
                return Err(io::ErrorKind::Unsupported.into());
            };
            syscall(nr as c_long, dir, from, dir, to, RENAME_NOREPLACE) as i32
        }
    };
    rename_result(status)
}

fn rename_result(status: i32) -> io::Result<()> {
    if status == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn entry_name(target: &OsStr) -> io::Result<CString> {
    let bytes = target.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 255
        || matches!(bytes, b"." | b"..")
        || bytes.contains(&b'/')
        || bytes.starts_with(PREFIX.as_bytes())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a single app file name",
        ));
    }
    CString::new(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid app file name"))
}

/// Open a read-only inode snapshot for one published regular file in
/// a caller-controlled app directory. A later atomic replacement changes
/// the name but not this open descriptor. This does not freeze in-place
/// writes; use atomically replaced entries for immutable generations.
///
/// Reject symbolic links and nonregular entries before opening content.
/// If the platform cannot reopen this process's verified path descriptor,
/// return the error rather than fall back to a second lookup of the name.
pub fn open_published_app_file(directory: &File, name: &OsStr) -> io::Result<File> {
    let name = entry_name(name)?;
    let (anchored, metadata) = anchor_regular_app_file(directory, &name)?;
    reopen_anchored_app_file(anchored, &metadata)
}

#[derive(Debug)]
pub enum PublishedAppFileUpdate {
    /// The name still points to the same device/inode as the retained file.
    Unchanged,
    /// No entry was present at the anchored lookup.
    Missing,
    /// An independently opened, read-only snapshot of the observed new inode.
    Replaced(File),
}

/// Recheck one atomically published entry against an open prior generation.
/// Same-inode checks avoid opening contents again. On replacement, retain
/// an exact path descriptor while opening the new snapshot and never look
/// the entry up again by its name. Neither operation changes the prior
/// file's offset. In-place modifications are not detected; use this only
/// for entries whose publishers replace complete immutable generations.
pub fn refresh_published_app_file(
    directory: &File,
    name: &OsStr,
    previous: &File,
) -> io::Result<PublishedAppFileUpdate> {
    let name = entry_name(name)?;
    let previous = previous.metadata()?;
    if !previous.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected a regular prior file"));
    }
    let (anchored, metadata) = match anchor_regular_app_file(directory, &name) {
        Ok(result) => result,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(PublishedAppFileUpdate::Missing),
        Err(error) => return Err(error),
    };
    if (previous.dev(), previous.ino()) == (metadata.dev(), metadata.ino()) {
        return Ok(PublishedAppFileUpdate::Unchanged);
    }
    reopen_anchored_app_file(anchored, &metadata).map(PublishedAppFileUpdate::Replaced)
}

fn anchor_regular_app_file(directory: &File, name: &std::ffi::CStr) -> io::Result<(File, Metadata)> {
    if !directory.metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an app directory",
        ));
    }
    // SAFETY: exact directory-relative ABI; the path is one validated
    // component. O_PATH does not open file contents, devices or FIFOs.
    let raw = unsafe {
        openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            PATH_ONLY | NO_FOLLOW | CLOSE_ON_EXEC,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful native call transferred an owned descriptor.
    let anchored = unsafe { File::from_raw_fd(raw) };
    let metadata = anchored.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a regular published file",
        ));
    }
    Ok((anchored, metadata))
}

fn reopen_anchored_app_file(anchored: File, metadata: &Metadata) -> io::Result<File> {
    // This fixed procfs name only describes the live descriptor we opened
    // above. Its descriptor slot cannot be reused while anchored is alive.
    // Linux still checks read access when reopening the file.
    let opened = File::open(format!("/proc/self/fd/{}", anchored.as_raw_fd()))?;
    let confirmed = opened.metadata()?;
    if !confirmed.is_file()
        || (confirmed.dev(), confirmed.ino()) != (metadata.dev(), metadata.ino())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "published inode changed while opening",
        ));
    }
    Ok(opened)
}

/// Exclusive advisory lease on a persistent application-owned lock inode.
/// Dropping this owner unlocks and closes its open file description. The lock
/// file remains in place. Rust never exposes or duplicates its descriptor.
#[must_use = "dropping this value releases the application's advisory file lease"]
pub struct AppFileLease {
    file: File,
}
impl Drop for AppFileLease {
    fn drop(&mut self) {
        const LOCK_UN: i32 = 8;
        // SAFETY: this is the exact descriptor acquired by the guard.
        // Explicit unlock also removes the lock while a concurrent child
        // temporarily inherits a close-on-exec alias before exec.
        let _ = unsafe { flock(self.file.as_raw_fd(), LOCK_UN) };
    }
}

/// Try to acquire a separate, stable lock file under an app-controlled
/// local directory. All cooperating participants must use the same entry,
/// and must never rename, replace, or unlink it while it is in use.
/// Do not use the atomically replaced data file itself as the lock anchor.
///
/// None means another independently opened description owns the lease.
/// This only arbitrates cooperating callers, not arbitrary writes or file
/// access. It never waits on another owner; filesystem operations may block.
/// Use only for app-owned local storage, not a network filesystem.
pub fn try_app_file_lease(directory: &File, name: &OsStr) -> io::Result<Option<AppFileLease>> {
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let name_c = entry_name(name)?;
    if !directory.metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an app directory",
        ));
    }
    // SAFETY: if successful this exclusively creates one ordinary 0600
    // inode, never opening a preexisting name during the creating call.
    let fd = unsafe {
        openat(
            directory.as_raw_fd(),
            name_c.as_ptr(),
            READ_WRITE | CREATE | EXCLUSIVE | CLOSE_ON_EXEC,
            0o600_i32,
        )
    };
    let file = if fd >= 0 {
        // SAFETY: successful openat transferred a unique fd.
        unsafe { File::from_raw_fd(fd) }
    } else {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
        // A separately opened and confirmed ordinary inode. The helper
        // refuses symlinks and special entries without reading content.
        open_published_app_file(directory, name)?
    };
    // SAFETY: the live local descriptor is never exposed, and each attempt
    // owns a separate open file description. No unlocking from an alias.
    if unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0 {
        return Ok(Some(AppFileLease { file }));
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error)
    }
}

/// A failure either prevented publication or occurred while syncing the
/// directory after the new name was already made visible.
#[derive(Debug)]
#[non_exhaustive]
pub enum AtomicFileCommitError {
    BeforePublish(io::Error),
    PublishedButUnsynced(io::Error),
}
impl core::fmt::Display for AtomicFileCommitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BeforePublish(error) => write!(f, "app file not published: {error}"),
            Self::PublishedButUnsynced(error) => {
                write!(f, "app file published, directory not synced: {error}")
            }
        }
    }
}
impl std::error::Error for AtomicFileCommitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let (Self::BeforePublish(error) | Self::PublishedButUnsynced(error)) = self;
        Some(error)
    }
}

/// Write one app file so readers see the old bytes or the new bytes,
/// never half of them (like `android.util.AtomicFile`).
///
/// `save` and `read` cover whole small files. For anything else, start a
/// private stage with `begin` (empty) or `begin_with` (filled from a
/// [`StageSource`]), write to it, then `commit`. Dropping without commit
/// removes only the stage, and a process crash can leave a stage file but
/// never a half-written target. The stage lives in an already-open app
/// directory whose entries the app controls; serialize competing writers if
/// last-writer-wins is not acceptable.
#[doc(alias = "AtomicAppFile")]
#[doc(alias = "android.util.AtomicFile")]
pub struct AtomicFile<'directory> {
    directory: &'directory File,
    stage: CString,
    target: CString,
    file: File,
    unpublished: bool,
}

impl core::fmt::Debug for AtomicFile<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // File's Debug can reveal private paths, including the target name.
        f.debug_struct("AtomicFile").finish_non_exhaustive()
    }
}

/// Renamed to [`AtomicFile`].
#[deprecated(note = "renamed to native::AtomicFile")]
pub type AtomicAppFile<'directory> = AtomicFile<'directory>;

/// Where [`AtomicFile::begin_with`] takes a new stage's first bytes from.
/// Every source is copied natively (no Rust payload buffer) and is checked
/// against its limits before the stage is created.
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[non_exhaustive]
pub enum StageSource<'source, 'asset> {
    /// `len` bytes of a readable regular file, starting at `offset`. The
    /// source cursor is unchanged, and the source must stay stable.
    Range { file: &'source File, offset: u64, len: u64 },
    /// Like `Range`, but first reserve the destination space, so a full disk
    /// fails before any byte moves.
    ReservedRange { file: &'source File, offset: u64, len: u64 },
    /// A whole immutable app file of at most `max_bytes`. With `reflink`,
    /// try a copy-on-write clone first and copy only when the filesystem
    /// cannot clone or the Android sandbox refuses (usual on phones); the
    /// outcome's `transfer` says which happened. Linux hosts always try the clone.
    AppGeneration { file: &'source File, max_bytes: u64, reflink: bool },
    /// A published sparse file, copying only its data extents, within
    /// both limits.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    SparseGeneration {
        file: &'source mut super::PublishedSparseFile,
        max_logical_bytes: u64,
        max_data_extents: usize,
    },
    /// One stored (uncompressed) APK asset window of at most `max_bytes`.
    #[cfg(target_os = "android")]
    AssetRegion { region: &'source crate::raw::android::AssetRegion, max_bytes: u64 },
    /// `length` bytes of an opened APK asset from `offset`, compressed or
    /// not, within `max_bytes`. The asset cursor is restored afterwards.
    #[cfg(target_os = "android")]
    AssetStream {
        asset: &'source mut crate::raw::android::Asset<'asset>,
        offset: u64,
        length: u64,
        max_bytes: u64,
    },
    #[cfg(not(target_os = "android"))]
    #[doc(hidden)]
    _Asset(core::marker::PhantomData<&'asset ()>, core::convert::Infallible),
}

/// What [`AtomicFile::begin_with`] produced.
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[derive(Debug)]
#[must_use]
pub enum Staged<'directory> {
    /// The stage holds the source bytes. Write more if needed, then commit.
    Ready { file: AtomicFile<'directory>, transfer: FileGenerationTransfer },
    /// The cancellation counter fired; the stage was discarded and the
    /// published file is untouched. The counter is not drained.
    Cancelled,
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
impl<'directory> Staged<'directory> {
    /// The stage, or None when it was cancelled.
    pub fn into_file(self) -> Option<AtomicFile<'directory>> {
        match self {
            Self::Ready { file, .. } => Some(file),
            Self::Cancelled => None,
        }
    }
}

/// How an app-file generation was staged.
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileGenerationTransfer {
    Empty,
    Reflinked,
    Copied,
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
fn try_clone_generation(source: &File, destination: &File, length: u64) -> io::Result<()> {
    // A nonzero source length is explicit: zero means "through EOF" to
    // the kernel and would defeat the byte budget if a source grows.
    let range = CFileCloneRange {
        source_fd: i64::from(source.as_raw_fd()),
        source_offset: 0,
        source_length: length,
        destination_offset: 0,
    };
    loop {
        // SAFETY: exact Linux UAPI argument layout and an exclusive new
        // staging inode, not the published file. Both file FDs are live.
        let code = unsafe { ioctl(destination.as_raw_fd(), FICLONERANGE, &raw const range) };
        if code == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Result of one bounded pipe transfer into an unpublished stage.
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagedPipeProgress {
    Bytes(core::num::NonZeroUsize),
    /// The kernel couldn't make progress without waiting. This is not EOF.
    WouldBlock,
    /// The pipe is drained and all its write handles have closed.
    EndOfStream,
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancellableStagedPipe {
    Bytes(core::num::NonZeroUsize),
    EndOfStream,
    TimedOut,
    Cancelled,
}

#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
fn validate_splice_limit(limit: usize) -> io::Result<()> {
    if !(1..=1024 * 1024).contains(&limit) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected one byte to one MiB",
        ));
    }
    Ok(())
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoundedPipeCopy {
    Complete(u64),
    ByteLimitExceeded,
    TimedOut,
    Cancelled,
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
fn probe_pipe_after_limit(
    source: &io::PipeReader,
    timeout: std::time::Duration,
    cancellation: &super::event_counter::NativeEventCounter,
) -> io::Result<CancellableStagedPipe> {
    use super::fence_wait::{read_or_cancel_once, wait_until_ready, CancellableReadiness};
    use core::{num::NonZeroUsize, ptr};
    use std::{os::fd::AsFd, time::Instant};
    const SPLICE_F_NONBLOCK: u32 = 2;
    // Keep both ends alive. The single-byte probe never touches the stage.
    let (_readback, sink) = io::pipe()?;
    let mut observed = None;
    wait_until_ready(timeout, Instant::now, |millis| {
        observed = match read_or_cancel_once(source.as_fd(), cancellation.borrowed_poll_fd(), millis)? {
            CancellableReadiness::Pending => None,
            CancellableReadiness::Cancelled => Some(CancellableStagedPipe::Cancelled),
            CancellableReadiness::Ready => {
                // SAFETY: two live pipes, live scratch read end, both implicit offsets.
                let n = unsafe { splice(source.as_raw_fd(), ptr::null_mut(),
                    sink.as_raw_fd(), ptr::null_mut(), 1, SPLICE_F_NONBLOCK) };
                match n {
                    0 => Some(CancellableStagedPipe::EndOfStream),
                    1 => Some(CancellableStagedPipe::Bytes(NonZeroUsize::MIN)),
                    -1 => {
                        let error = io::Error::last_os_error();
                        if error.kind() == io::ErrorKind::WouldBlock { None } else { return Err(error) }
                    }
                    _ => return Err(io::Error::other("invalid one-byte pipe probe result")),
                }
            }
        };
        Ok(observed.is_some())
    })?;
    Ok(observed.unwrap_or(CancellableStagedPipe::TimedOut))
}

impl<'directory> AtomicFile<'directory> {
    /// Read one regular app file, rejecting links, paths and contents over
    /// `max_bytes`. Missing files return `NotFound`, never an empty default.
    pub fn read(directory: &File, name: &str, max_bytes: usize) -> io::Result<Vec<u8>> {
        use std::io::Read;
        let file = open_published_app_file(directory, OsStr::new(name))?;
        let mut bytes = Vec::new();
        file.take((max_bytes as u64).saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() > max_bytes {
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, "app file exceeds max_bytes"));
        }
        Ok(bytes)
    }

    /// Publish complete bytes, replacing the named entry. A directory sync
    /// error after publication is reported as `PublishedButUnsynced`.
    pub fn save(directory: &'directory File, name: &str, bytes: &[u8]) -> Result<(), AtomicFileCommitError> {
        Self::stage_bytes(directory, name, bytes)?.commit()
    }

    /// Like `save`, but never replace an existing entry, even in a race.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub fn save_new(directory: &'directory File, name: &str, bytes: &[u8]) -> Result<(), AtomicFileCommitError> {
        Self::stage_bytes(directory, name, bytes)?.commit_if_absent()
    }

    fn stage_bytes(directory: &'directory File, name: &str, bytes: &[u8]) -> Result<Self, AtomicFileCommitError> {
        let mut stage = Self::begin(directory, OsStr::new(name)).map_err(AtomicFileCommitError::BeforePublish)?;
        stage.write_all(bytes).map_err(AtomicFileCommitError::BeforePublish)?;
        Ok(stage)
    }
    /// Stream to a new private file without opening the target for writing.
    /// Target is one relative entry, never a path or a followed symlink.
    pub fn begin(directory: &'directory File, target: &OsStr) -> io::Result<Self> {
        let target = entry_name(target)?;
        if !directory.metadata()?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected an app directory",
            ));
        }
        for _ in 0..ATTEMPTS {
            let sequence = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| io::Error::other("staging file IDs exhausted"))?;
            let stage = CString::new(format!("{PREFIX}{}-{sequence}", std::process::id()))
                .map_err(|_| io::Error::other("invalid staging file name"))?;
            // SAFETY: both descriptors/names are live, O_CREAT|O_EXCL refuses
            // any existing entry without following it; mode is a promoted int.
            let fd = unsafe {
                openat(
                    directory.as_raw_fd(),
                    stage.as_ptr(),
                    READ_WRITE | CREATE | EXCLUSIVE | CLOSE_ON_EXEC,
                    0o600_i32,
                )
            };
            if fd >= 0 {
                return Ok(Self {
                    directory,
                    stage,
                    target,
                    file: unsafe { File::from_raw_fd(fd) },
                    unpublished: true,
                });
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no unused app staging name",
        ))
    }

    /// Ask the filesystem to reserve space for a nonempty range on this
    /// unpublished app file. This preserves both the logical file length
    /// and the current write cursor. It can block; use an app worker.
    ///
    /// Unsupported filesystems and allocation errors are returned as-is.
    /// No zero-writing fallback or publication takes place. A failed native
    /// request is not an allocation rollback; dropping the stage discards it.
    /// Reserve only an application-bounded, intentionally sized range.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub fn reserve_range(&mut self, offset: u64, length: u64) -> io::Result<()> {
        const FALLOC_FL_KEEP_SIZE: i32 = 1;
        if length == 0
            || offset
                .checked_add(length)
                .is_none_or(|end| end > i64::MAX as u64)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid stage reservation range",
            ));
        }
        // SAFETY: exact off64_t ABI and checked extent; this fd is the
        // live privately owned stage, not a previously published inode.
        if unsafe {
            fallocate64(
                self.file.as_raw_fd(),
                FALLOC_FL_KEEP_SIZE,
                offset as i64,
                length as i64,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Zero a nonempty range wholly within this unpublished stage, allowing
    /// the filesystem to deallocate fully covered blocks. Bytes outside the
    /// range, logical length, and the write cursor are unchanged on success.
    /// Call on a worker. The filesystem may retain partially covered blocks.
    ///
    /// Unsupported operations and I/O failures are returned without a
    /// zero-writing fallback. On failure, discard the unpublished stage
    /// unless the caller can verify and safely continue.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub fn clear_staged_range(&mut self, offset: u64, length: u64) -> io::Result<()> {
        const KEEP_SIZE_AND_PUNCH_HOLE: i32 = 1 | 2;
        let end = offset
            .checked_add(length)
            .filter(|&end| length != 0 && end <= i64::MAX as u64)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "invalid stage clear range")
            })?;
        if end > self.file.metadata()?.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "stage clear range exceeds file length",
            ));
        }
        // SAFETY: exact Bionic/Linux ABI, valid signed offsets, and this fd
        // is the app's exclusive unpublished stage, never the old target.
        let status = unsafe {
            fallocate64(
                self.file.as_raw_fd(),
                KEEP_SIZE_AND_PUNCH_HOLE,
                offset as i64,
                length as i64,
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// Move up to one MiB from an application-owned anonymous pipe at
    /// the stage's current cursor. No payload passes through a Rust buffer
    /// and no publication is implied. A positive result may be short.
    ///
    /// This does not wait for pipe input, but the filesystem write itself
    /// can block. Call only on a worker and serialize readers of any pipe
    /// aliases. On error the app still owns both the stage and the pipe.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub fn try_stage_pipe(
        &mut self,
        source: &mut io::PipeReader,
        limit: usize,
    ) -> io::Result<StagedPipeProgress> {
        use core::{num::NonZeroUsize, ptr};
        const SPLICE_F_NONBLOCK: u32 = 2;
        validate_splice_limit(limit)?;
        // SAFETY: valid live pipe and stage fds; null offsets specify
        // consumption from the pipe and use the stage's current cursor.
        let moved = unsafe {
            splice(
                source.as_raw_fd(),
                ptr::null_mut(),
                self.file.as_raw_fd(),
                ptr::null_mut(),
                limit,
                SPLICE_F_NONBLOCK,
            )
        };
        if moved < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(StagedPipeProgress::WouldBlock)
            } else {
                Err(error)
            };
        }
        if moved as usize > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "splice returned more than requested",
            ));
        }
        Ok(NonZeroUsize::new(moved as usize)
            .map_or(StagedPipeProgress::EndOfStream, StagedPipeProgress::Bytes))
    }

    /// Wait for one bounded pipe splice or app cancellation on a worker.
    /// Cancellation wins if both FDs are ready in the same poll: it
    /// consumes neither pipe bytes nor the event counter. Already staged
    /// bytes remain private. The timeout bounds only readiness waiting;
    /// an admitted filesystem write cannot be recalled and may block.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub fn stage_pipe_cancellable(
        &mut self,
        source: &mut io::PipeReader,
        limit: usize,
        timeout: std::time::Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<CancellableStagedPipe> {
        use super::fence_wait::{read_or_cancel_once, wait_until_ready, CancellableReadiness};
        use std::{os::fd::AsFd, time::Instant};

        validate_splice_limit(limit)?;
        let cancel = cancellation.borrowed_poll_fd();
        let mut outcome = None;
        wait_until_ready(timeout, Instant::now, |millis| {
            outcome = match read_or_cancel_once(source.as_fd(), cancel, millis)? {
                CancellableReadiness::Pending => None,
                CancellableReadiness::Cancelled => Some(CancellableStagedPipe::Cancelled),
                CancellableReadiness::Ready => match self.try_stage_pipe(source, limit)? {
                    StagedPipeProgress::WouldBlock => None,
                    StagedPipeProgress::EndOfStream => Some(CancellableStagedPipe::EndOfStream),
                    StagedPipeProgress::Bytes(bytes) => Some(CancellableStagedPipe::Bytes(bytes)),
                },
            };
            Ok(outcome.is_some())
        })?;
        Ok(outcome.unwrap_or(CancellableStagedPipe::TimedOut))
    }

    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    pub(crate) fn stage_bounded_pipe(
        &mut self,
        source: &mut io::PipeReader,
        max_bytes: u64,
        readiness_budget: std::time::Duration,
        cancellation: &super::event_counter::NativeEventCounter,
    ) -> io::Result<BoundedPipeCopy> {
        use std::time::Instant;
        let started = Instant::now();
        let mut copied = 0;
        loop {
            let Some(remaining) = readiness_budget.checked_sub(started.elapsed()) else {
                return Ok(BoundedPipeCopy::TimedOut);
            };
            if remaining.is_zero() {
                return Ok(BoundedPipeCopy::TimedOut);
            }
            let at_limit = copied == max_bytes;
            let result = if at_limit {
                probe_pipe_after_limit(source, remaining, cancellation)?
            } else {
                let bytes = (max_bytes - copied).min(1024 * 1024) as usize;
                self.stage_pipe_cancellable(source, bytes, remaining, cancellation)?
            };
            match result {
                CancellableStagedPipe::Bytes(_) if at_limit => return Ok(BoundedPipeCopy::ByteLimitExceeded),
                CancellableStagedPipe::Bytes(n) => copied += n.get() as u64,
                CancellableStagedPipe::EndOfStream => return Ok(BoundedPipeCopy::Complete(copied)),
                CancellableStagedPipe::Cancelled => return Ok(BoundedPipeCopy::Cancelled),
                CancellableStagedPipe::TimedOut => return Ok(BoundedPipeCopy::TimedOut),
            }
        }
    }

    /// Stage a sparse published generation in a new private file, using
    /// native range copy for each filesystem-reported data extent. Holes
    /// reported by the source are not written. Unchanged logical length
    /// and an end-positioned write cursor allow normal append and commit.
    ///
    /// The app must keep the source generation immutable. Unsupported
    /// extent queries, exceeded caller budgets and partial copy errors
    /// discard the stage, never the current destination. Do not assume
    /// physical allocation savings: filesystems may report holes as data.
    /// Call on a worker; regular file I/O can block.
    #[cfg(any(
        target_os = "android",
        all(test, target_os = "linux", target_env = "gnu")
    ))]
    pub(crate) fn stage_sparse_generation(
        directory: &'directory File,
        target: &OsStr,
        source: &mut super::PublishedSparseFile,
        max_logical_bytes: u64,
        max_data_extents: usize,
    ) -> io::Result<Self> {
        Ok(Self::stage_sparse_using(directory, target, source, max_logical_bytes, max_data_extents, None)?
            .expect("no cancellation counter"))
    }

    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    fn stage_sparse_using(
        directory: &'directory File,
        target: &OsStr,
        source: &mut super::PublishedSparseFile,
        max_logical_bytes: u64,
        max_data_extents: usize,
        cancellation: Option<&super::NativeEventCounter>,
    ) -> io::Result<Option<Self>> {
        use super::AppFileDataRange;
        use std::io::{Seek, SeekFrom};

        let pending = || cancellation.map_or(Ok(false), super::NativeEventCounter::is_pending);
        let length = source.len();
        if length > max_logical_bytes || max_data_extents == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sparse stage budget exceeded",
            ));
        }
        if source.source_file().metadata()?.len() != length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "source generation length changed",
            ));
        }
        let mut stage = Self::begin(directory, target)?;
        let mut position = 0;
        let mut remaining_extents = max_data_extents;
        loop {
            if pending()? {
                return Ok(None);
            }
            match source.next_data_range(position)? {
                AppFileDataRange::End => break,
                AppFileDataRange::Unsupported => {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "source does not report sparse extents",
                    ));
                }
                AppFileDataRange::Data(range) => {
                    if remaining_extents == 0 {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "sparse stage extent budget exceeded",
                        ));
                    }
                    stage.file.seek(SeekFrom::Start(range.start))?;
                    let len = range.end - range.start;
                    if cancellation.is_some() {
                        if !stage.copy_native_range_using(source.source_file(), range.start, len, 1024 * 1024, pending)? {
                            return Ok(None);
                        }
                    } else {
                        stage.copy_exact_native_range(source.source_file(), range.start, len)?;
                    }
                    position = range.end;
                    remaining_extents -= 1;
                }
            }
        }
        if source.source_file().metadata()?.len() != length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "source generation length changed",
            ));
        }
        stage.file.set_len(length)?;
        stage.file.seek(SeekFrom::Start(length))?;
        Ok((!pending()?).then_some(stage))
    }

    /// Stage exactly a byte range from a stable app-owned regular file via
    /// the kernel, without a userspace payload buffer. The source cursor is
    /// unchanged. The caller must prevent writes to the range during the call
    /// and should use a worker thread (regular file I/O may block).
    ///
    /// On failure any partial staging file is discarded. On success the
    /// caller can append more bytes, then explicitly commit as usual.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub(crate) fn stage_range(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        offset: u64,
        len: u64,
    ) -> io::Result<Self> {
        Self::begin_range_inner(directory, target, source, offset, len, false)
    }

    /// Stage the same native range transfer with cooperative cancellation.
    /// Checks between sendfile calls of at most 1 MiB, never drains the
    /// signal, and discards private partial output on cancel. One blocking
    /// call may finish before cancellation is observed. The source position
    /// and existing destination are unchanged; publication is explicit.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub(crate) fn stage_range_cancellable(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        offset: u64,
        len: u64,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<Option<Self>> {
        Self::begin_cancellable_range_using(directory, target, source, offset, len, false,
            || cancellation.is_pending())
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn begin_cancellable_range_using(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        offset: u64,
        len: u64,
        preallocate: bool,
        mut cancelled: impl FnMut() -> io::Result<bool>,
    ) -> io::Result<Option<Self>> {
        Self::validate_native_range(source, offset, len)?;
        if cancelled()? {
            return Ok(None);
        }
        let mut stage = Self::begin(directory, target)?;
        if preallocate && len != 0 {
            stage.reserve_range(0, len)?;
        }
        let copied = stage.copy_native_range_using(source, offset, len,
            1024 * 1024, cancelled)?;
        Ok(copied.then_some(stage))
    }

    /// Stage a bounded immutable regular file without moving its cursor or
    /// publishing the destination. The returned staging cursor is at EOF.
    /// The caller must keep the source stable throughout; the byte copy is
    /// not a concurrent snapshot.
    ///
    /// Linux/GNU always tries a native reflink. On Android the caller must
    /// opt in, and gets a copy when the app sandbox refuses the ioctl, as
    /// phones do. Other errors are reported, not ignored.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn stage_app_generation(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        max_bytes: u64,
        reflink: bool,
    ) -> io::Result<(Self, FileGenerationTransfer)> {
        let source = StageSource::AppGeneration { file: source, max_bytes, reflink };
        match Self::begin_with(directory, target, source, None)? {
            Staged::Ready { file, transfer } => Ok((file, transfer)),
            Staged::Cancelled => unreachable!("no cancellation counter"),
        }
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn validate_app_generation(source: &File, max_bytes: u64) -> io::Result<u64> {
        let info = source.metadata()?;
        let length = info.len();
        if !info.is_file() || length > max_bytes || length > i64::MAX as u64 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "app file generation or byte budget"));
        }
        Ok(length)
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn check_app_generation_length(source: &File, stage: &File, length: u64) -> io::Result<()> {
        if source.metadata()?.len() != length || stage.metadata()?.len() != length {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "file generation changed length"));
        }
        Ok(())
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn begin_app_generation_using(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        max_bytes: u64,
        reflink: bool,
        cancellation: Option<&super::NativeEventCounter>,
        clone: impl FnOnce(&File, &File, u64) -> io::Result<()>,
    ) -> io::Result<Staged<'directory>> {
        use std::io::{Seek, SeekFrom};
        let pending = || cancellation.map_or(Ok(false), super::NativeEventCounter::is_pending);
        let length = Self::validate_app_generation(source, max_bytes)?;
        if reflink && length != 0 {
            let mut stage = Self::begin(directory, target)?;
            if pending()? { return Ok(Staged::Cancelled); }
            match clone(source, &stage.file, length) {
                Ok(()) => {
                    Self::check_app_generation_length(source, &stage.file, length)?;
                    stage.file.seek(SeekFrom::Start(length))?;
                    if pending()? { return Ok(Staged::Cancelled); }
                    return Ok(Staged::Ready { file: stage, transfer: FileGenerationTransfer::Reflinked });
                }
                // Only EACCES, EXDEV, ENOTTY and EOPNOTSUPP permit a copy. Both
                // files are already open, so EACCES is the Android sandbox
                // refusing the ioctl itself. Discard the possibly changed
                // clone inode before creating a fresh one.
                Err(error) if matches!(error.raw_os_error(), Some(13 | 18 | 25 | 95)) => {}
                Err(error) => return Err(error),
            }
        }
        let file = match cancellation {
            None => Self::stage_range(directory, target, source, 0, length)?,
            Some(counter) => {
                let Some(file) = Self::stage_range_cancellable(directory, target, source, 0, length, counter)?
                else { return Ok(Staged::Cancelled) };
                file
            }
        };
        Self::check_app_generation_length(source, &file.file, length)?;
        if pending()? { return Ok(Staged::Cancelled); }
        let transfer = if length == 0 { FileGenerationTransfer::Empty } else { FileGenerationTransfer::Copied };
        Ok(Staged::Ready { file, transfer })
    }

    /// Copy one exact stored APK asset window into a private app file
    /// using a native file-to-file transfer, without a Rust payload buffer.
    /// The caller supplies the byte budget before any stage is created.
    /// The asset's cursor is unchanged, and publication is still explicit.
    /// No compressed asset stream or raw APK descriptor is exposed.
    #[cfg(target_os = "android")]
    pub(crate) fn stage_asset_region(
        directory: &'directory File,
        target: &OsStr,
        source: &crate::raw::android::AssetRegion,
        max_bytes: u64,
    ) -> io::Result<Self> {
        let (file, start, length) = source.borrow_file_extent();
        if length > max_bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "stored APK window exceeds stage byte budget"));
        }
        Self::stage_range(directory, target, file, start, length)
    }

    /// Stage a stored APK window with the same zero-user-buffer transfer
    /// and bounded cancellation checks as a regular file range.
    /// The APK descriptor remains private, and the caller controls commit.
    #[cfg(target_os = "android")]
    pub(crate) fn stage_asset_region_cancellable(
        directory: &'directory File,
        target: &OsStr,
        source: &crate::raw::android::AssetRegion,
        max_bytes: u64,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<Option<Self>> {
        let (file, start, length) = source.borrow_file_extent();
        if length > max_bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "stored APK window exceeds stage byte budget"));
        }
        Self::stage_range_cancellable(directory, target, file, start, length, cancellation)
    }

    /// Stage an exact stream range from this app's APK, even if compressed.
    /// Check the source offset, length, and byte budget before creating a
    /// private stage. Restore the asset's cursor, and leave publication to
    /// the caller. On a read, write or restore error the stage is discarded
    /// and an existing target is untouched. No memfd or whole-asset buffer
    /// request is needed; Android may still decompress internally.
    #[cfg(target_os = "android")]
    pub(crate) fn stage_asset_stream(
        directory: &'directory File,
        target: &OsStr,
        asset: &mut crate::raw::android::Asset<'_>,
        offset: u64,
        length: u64,
        max_bytes: u64,
    ) -> io::Result<Self> {
        Self::validate_asset_stage(asset, offset, length, max_bytes)?;
        let mut stage = Self::begin(directory, target)?;
        asset.copy_validated_extent(offset, length, &mut stage)?;
        Ok(stage)
    }

    /// Cooperative cancellation for an app worker. Returns None if the
    /// counter is ready, without draining it or publishing any bytes.
    /// The asset cursor is restored and the private stage is discarded.
    /// Sampling occurs between bounded reads and writes; it cannot
    /// interrupt a native decompression or file syscall already started.
    #[cfg(target_os = "android")]
    pub(crate) fn stage_asset_stream_cancellable(
        directory: &'directory File,
        target: &OsStr,
        asset: &mut crate::raw::android::Asset<'_>,
        offset: u64,
        length: u64,
        max_bytes: u64,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<Option<Self>> {
        Self::validate_asset_stage(asset, offset, length, max_bytes)?;
        if cancellation.is_pending()? {
            return Ok(None);
        }
        let mut stage = Self::begin(directory, target)?;
        let finished = asset.copy_validated_extent_cancellable(
            offset, length, &mut stage, || cancellation.is_pending(),
        )?;
        Ok(finished.then_some(stage))
    }

    #[cfg(target_os = "android")]
    fn validate_asset_stage(
        asset: &crate::raw::android::Asset<'_>,
        offset: u64,
        length: u64,
        max_bytes: u64,
    ) -> io::Result<()> {
        if length > max_bytes {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "APK stream exceeds stage byte budget"));
        }
        asset.validate_stream_extent(offset, length)
    }

    /// Like `stage_range`, but reserve the nonempty destination
    /// range before any source bytes move. A failed reservation drops the
    /// private stage and never changes the published name.
    ///
    /// This does not guarantee other allocations or make the source
    /// immutable. Source cursor and explicit commit semantics are unchanged.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub(crate) fn stage_reserved_range(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        offset: u64,
        len: u64,
    ) -> io::Result<Self> {
        Self::begin_range_inner(directory, target, source, offset, len, true)
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn begin_range_inner(
        directory: &'directory File,
        target: &OsStr,
        source: &File,
        offset: u64,
        len: u64,
        preallocate: bool,
    ) -> io::Result<Self> {
        Self::validate_native_range(source, offset, len)?;
        let mut stage = Self::begin(directory, target)?;
        if preallocate && len != 0 {
            stage.reserve_range(0, len)?;
        }
        stage.copy_exact_native_range(source, offset, len)?;
        Ok(stage)
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn validate_native_range(source: &File, offset: u64, len: u64) -> io::Result<()> {
        let metadata = source.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected an app regular file",
            ));
        }
        let end = offset
            .checked_add(len)
            .filter(|end| *end <= i64::MAX as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file range overflow"))?;
        if end > metadata.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "source range past EOF",
            ));
        }
        Ok(())
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn copy_exact_native_range(&mut self, source: &File, offset: u64, len: u64) -> io::Result<()> {
        self.copy_native_range_using(source, offset, len, 0x7fff_f000, || Ok(false))?;
        Ok(())
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn copy_native_range_using(
        &mut self, source: &File, offset: u64, len: u64,
        max_transfer: u64, mut cancelled: impl FnMut() -> io::Result<bool>,
    ) -> io::Result<bool> {
        let mut cursor = offset as i64;
        let mut left = len;
        while left != 0 {
            if cancelled()? {
                return Ok(false);
            }
            let count = left.min(max_transfer) as usize;
            // SAFETY: both descriptors are live for the call, the output is a
            // newly opened private staging file, and cursor is a live off64_t.
            let copied = unsafe {
                sendfile64(
                    self.file.as_raw_fd(),
                    source.as_raw_fd(),
                    &mut cursor,
                    count,
                )
            };
            match copied {
                0 => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "source shortened during copy",
                    ))
                }
                n if n < 0 => {
                    let err = io::Error::last_os_error();
                    if err.kind() != io::ErrorKind::Interrupted {
                        return Err(err);
                    }
                }
                n if n as usize <= count => left -= n as u64,
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "sendfile returned too many bytes",
                    ))
                }
            }
        }
        Ok(!cancelled()?)
    }

    #[cfg(any(target_os = "android", test))]
    pub(crate) fn read_exact_stage_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        self.file.read_exact_at(output, offset)
    }

    #[cfg(target_os = "android")]
    pub(crate) fn probe_staged_image_header(
        &mut self, max_encoded_bytes: u64, max_source_pixels: u64,
    ) -> Result<super::ImageDecoderHeaderInfo, super::ImageDecodeError> {
        super::probe_native_image_source_header_from_file(
            &mut self.file, max_encoded_bytes, max_source_pixels,
        )
    }

    /// In-crate native writers hold this private staging inode, never the
    /// published destination. They must finish before the stage is committed.
    #[cfg(target_os = "android")]
    #[cfg(feature = "media-codec")]
    pub(super) fn try_clone_staging_file(&self) -> io::Result<File> {
        self.file.try_clone()
    }

    /// Sync the staged bytes, atomically publish the directory entry, then
    /// sync the directory. A post-publication error must not be treated as
    /// a rollback. This uses the local filesystem's guarantees.
    pub fn commit(self) -> Result<(), AtomicFileCommitError> {
        self.commit_using_checked(|_| Ok(()), |directory, from, to| {
            // SAFETY: relative names in a live caller-owned directory.
            rename_result(unsafe { renameat(directory, from, directory, to) })
        })
    }

    /// Publish only when the destination does not exist, enforced by the
    /// single kernel rename. An existing entry (including a symlink) is
    /// left untouched. Android API or filesystem refusal fails closed;
    /// a separate existence check and replacing rename are never used.
    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    pub fn commit_if_absent(self) -> Result<(), AtomicFileCommitError> {
        self.commit_if_absent_using(|_| Ok(()))
    }

    /// Sync the private stage, separately check its reported allocated
    /// bytes, then publish without replacing an existing name. A budget
    /// rejection is `BeforePublish` with an
    /// `AppFileAllocationLimitExceeded` cause; Drop clears the stage.
    /// This does not bound earlier space use, reserve space, or report
    /// unique/reclaimable blocks. A post-publication directory sync error
    /// is still `PublishedButUnsynced`.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_arch = "x86_64", target_pointer_width = "64", target_env = "gnu")))]
    pub fn commit_if_absent_with_allocated_limit(
        self, max_allocated_bytes: u64,
    ) -> Result<super::AppFileAllocation, AtomicFileCommitError> {
        self.commit_if_absent_using(|file| {
            let allocation = super::AppFileAllocation::for_file(file)?;
            if allocation.allocated_bytes > max_allocated_bytes {
                return Err(io::Error::other(super::AppFileAllocationLimitExceeded {
                    limit_bytes: max_allocated_bytes, observed_bytes: allocation.allocated_bytes,
                }));
            }
            Ok(allocation)
        })
    }

    #[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
    fn commit_if_absent_using<T>(
        self, check: impl FnOnce(&File) -> io::Result<T>,
    ) -> Result<T, AtomicFileCommitError> {
        self.commit_using_checked(check, |directory, from, to| {
            // SAFETY: same-directory validated entries, held alive by the stage.
            #[cfg(target_os = "android")]
            unsafe { rename_new_at(directory, from, to) }
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            rename_result(unsafe { renameat2(directory, from, directory, to, RENAME_NOREPLACE) })
        })
    }

    fn commit_using_checked<T>(
        mut self,
        check: impl FnOnce(&File) -> io::Result<T>,
        rename: impl FnOnce(i32, *const c_char, *const c_char) -> io::Result<()>,
    ) -> Result<T, AtomicFileCommitError> {
        self.file
            .sync_all()
            .map_err(AtomicFileCommitError::BeforePublish)?;
        let checked = check(&self.file).map_err(AtomicFileCommitError::BeforePublish)?;
        let directory = self.directory.as_raw_fd();
        rename(directory, self.stage.as_ptr(), self.target.as_ptr())
            .map_err(AtomicFileCommitError::BeforePublish)?;
        self.unpublished = false;
        self.directory
            .sync_all()
            .map_err(AtomicFileCommitError::PublishedButUnsynced)?;
        Ok(checked)
    }
}
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
impl<'directory> AtomicFile<'directory> {
    /// Start a stage for `target` (one entry name, never a path) in
    /// `directory`, filled from `source`. Nothing is published until
    /// `commit`. With a `cancellation` counter, a ready counter returns
    /// `Staged::Cancelled` without draining it. Copies check between bounded
    /// chunks (at most 1 MiB for file data) and sparse extents. A blocking
    /// reservation, clone or I/O call cannot be interrupted; the counter is
    /// checked again before returning a stage. Call on a worker thread.
    ///
    /// ```no_run
    /// # fn demo(dir: &std::fs::File, old: &std::fs::File) -> std::io::Result<()> {
    /// use lutin_android_bridge::native::{AtomicFile, StageSource, Staged};
    /// let source = StageSource::Range { file: old, offset: 0, len: 4096 };
    /// if let Staged::Ready { file: mut stage, .. } = AtomicFile::begin_with(dir, "copy.bin", source, None)? {
    ///     use std::io::Write;
    ///     stage.write_all(b"tail")?;
    ///     stage.commit().map_err(std::io::Error::other)?;
    /// }
    /// # Ok(()) }
    /// ```
    #[doc(alias = "begin_from_range")]
    #[doc(alias = "begin_reserved_from_range")]
    #[doc(alias = "begin_app_generation")]
    #[doc(alias = "begin_from_sparse_generation")]
    #[doc(alias = "begin_from_asset_region")]
    #[doc(alias = "begin_from_asset_stream")]
    #[doc(alias = "copy_file_atomically")]
    pub fn begin_with(
        directory: &'directory File,
        target: impl AsRef<OsStr>,
        source: StageSource<'_, '_>,
        cancellation: Option<&super::NativeEventCounter>,
    ) -> io::Result<Staged<'directory>> {
        let target = target.as_ref();
        let pending = || cancellation.map_or(Ok(false), super::NativeEventCounter::is_pending);
        let staged = match source {
            StageSource::Range { file, offset, len } => match cancellation {
                None => Some(Self::stage_range(directory, target, file, offset, len)?),
                Some(counter) => Self::stage_range_cancellable(directory, target, file, offset, len, counter)?,
            },
            StageSource::ReservedRange { file, offset, len } => match cancellation {
                None => Some(Self::stage_reserved_range(directory, target, file, offset, len)?),
                Some(_) if pending()? => None,
                Some(_) => Self::begin_cancellable_range_using(directory, target, file, offset, len, true, pending)?,
            },
            StageSource::AppGeneration { file, max_bytes, reflink } => {
                if pending()? { return Ok(Staged::Cancelled); }
                return Self::begin_app_generation_using(directory, target, file, max_bytes,
                    reflink || cfg!(target_os = "linux"), cancellation, try_clone_generation);
            }
            #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
            StageSource::SparseGeneration { file, max_logical_bytes, max_data_extents } => {
                if pending()? { return Ok(Staged::Cancelled); }
                Self::stage_sparse_using(directory, target, file, max_logical_bytes, max_data_extents, cancellation)?
            }
            #[cfg(target_os = "android")]
            StageSource::AssetRegion { region, max_bytes } => match cancellation {
                None => Some(Self::stage_asset_region(directory, target, region, max_bytes)?),
                Some(counter) => Self::stage_asset_region_cancellable(directory, target, region, max_bytes, counter)?,
            },
            #[cfg(target_os = "android")]
            StageSource::AssetStream { asset, offset, length, max_bytes } => match cancellation {
                None => Some(Self::stage_asset_stream(directory, target, asset, offset, length, max_bytes)?),
                Some(counter) => Self::stage_asset_stream_cancellable(
                    directory, target, asset, offset, length, max_bytes, counter,
                )?,
            },
            #[cfg(not(target_os = "android"))]
            StageSource::_Asset(_, never) => match never {},
        };
        let Some(file) = staged else { return Ok(Staged::Cancelled) };
        let transfer = if file.file.metadata()?.len() == 0 {
            FileGenerationTransfer::Empty
        } else {
            FileGenerationTransfer::Copied
        };
        Ok(Staged::Ready { file, transfer })
    }

    /// Use `begin_with(.., StageSource::Range { .. }, None)`.
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::Range")]
    pub fn begin_from_range(
        directory: &'directory File, target: &OsStr, source: &File, offset: u64, len: u64,
    ) -> io::Result<Self> {
        Self::stage_range(directory, target, source, offset, len)
    }

    /// Use `begin_with(.., StageSource::Range { .. }, Some(counter))`.
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::Range and a cancellation counter")]
    pub fn begin_from_range_cancellable(
        directory: &'directory File, target: &OsStr, source: &File, offset: u64, len: u64,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<Option<Self>> {
        Self::stage_range_cancellable(directory, target, source, offset, len, cancellation)
    }

    /// Use `begin_with(.., StageSource::ReservedRange { .. }, None)`.
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::ReservedRange")]
    pub fn begin_reserved_from_range(
        directory: &'directory File, target: &OsStr, source: &File, offset: u64, len: u64,
    ) -> io::Result<Self> {
        Self::stage_reserved_range(directory, target, source, offset, len)
    }

    /// Use `begin_with(.., StageSource::AppGeneration { reflink: false, .. }, None)`.
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::AppGeneration")]
    pub fn begin_app_generation(
        directory: &'directory File, target: &OsStr, source: &File, max_bytes: u64,
    ) -> io::Result<(Self, FileGenerationTransfer)> {
        Self::stage_app_generation(directory, target, source, max_bytes, false)
    }

    /// Use `begin_with(.., StageSource::AppGeneration { reflink: true, .. }, None)`.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::AppGeneration { reflink: true, .. }")]
    pub fn begin_app_generation_with_reflink(
        directory: &'directory File, target: &OsStr, source: &File, max_bytes: u64,
    ) -> io::Result<(Self, FileGenerationTransfer)> {
        Self::stage_app_generation(directory, target, source, max_bytes, true)
    }

    /// Use `begin_with(.., StageSource::SparseGeneration { .. }, None)`.
    #[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::SparseGeneration")]
    pub fn begin_from_sparse_generation(
        directory: &'directory File, target: &OsStr, source: &mut super::PublishedSparseFile,
        max_logical_bytes: u64, max_data_extents: usize,
    ) -> io::Result<Self> {
        Self::stage_sparse_generation(directory, target, source, max_logical_bytes, max_data_extents)
    }

    /// Use `begin_with(.., StageSource::AssetRegion { .. }, None)`.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::AssetRegion")]
    pub fn begin_from_asset_region(
        directory: &'directory File, target: &OsStr, source: &crate::raw::android::AssetRegion, max_bytes: u64,
    ) -> io::Result<Self> {
        Self::stage_asset_region(directory, target, source, max_bytes)
    }

    /// Use `begin_with(.., StageSource::AssetRegion { .. }, Some(counter))`.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::AssetRegion and a cancellation counter")]
    pub fn begin_from_asset_region_cancellable(
        directory: &'directory File, target: &OsStr, source: &crate::raw::android::AssetRegion, max_bytes: u64,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<Option<Self>> {
        Self::stage_asset_region_cancellable(directory, target, source, max_bytes, cancellation)
    }

    /// Use `begin_with(.., StageSource::AssetStream { .. }, None)`.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::AssetStream")]
    pub fn begin_from_asset_stream(
        directory: &'directory File, target: &OsStr, asset: &mut crate::raw::android::Asset<'_>,
        offset: u64, length: u64, max_bytes: u64,
    ) -> io::Result<Self> {
        Self::stage_asset_stream(directory, target, asset, offset, length, max_bytes)
    }

    /// Use `begin_with(.., StageSource::AssetStream { .. }, Some(counter))`.
    #[cfg(target_os = "android")]
    #[deprecated(note = "use AtomicFile::begin_with with StageSource::AssetStream and a cancellation counter")]
    pub fn begin_from_asset_stream_cancellable(
        directory: &'directory File, target: &OsStr, asset: &mut crate::raw::android::Asset<'_>,
        offset: u64, length: u64, max_bytes: u64, cancellation: &super::NativeEventCounter,
    ) -> io::Result<Option<Self>> {
        Self::stage_asset_stream_cancellable(directory, target, asset, offset, length, max_bytes, cancellation)
    }
}

impl Write for AtomicFile<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.file.write(data)
    }
    // Preserve File's scatter-write fast path. Like Write::write, this may
    // return a short count and does not commit or synchronize the stage.
    fn write_vectored(&mut self, buffers: &[io::IoSlice<'_>]) -> io::Result<usize> {
        self.file.write_vectored(buffers)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
impl Drop for AtomicFile<'_> {
    fn drop(&mut self) {
        if self.unpublished {
            // SAFETY: only the uniquely created staging entry in the
            // caller-controlled directory can be removed, never the target.
            unsafe { unlinkat(self.directory.as_raw_fd(), self.stage.as_ptr(), 0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Read, path::PathBuf};

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn anchored_fixture(label: &str) -> (PathBuf, impl Drop) {
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let root = std::env::temp_dir().join(format!("lutinrs-anchored-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        (root.clone(), Cleanup(root))
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn no_recovery_left(directory: &std::path::Path) -> bool {
        fs::read_dir(directory).unwrap().all(|entry| {
            !entry.unwrap().file_name().to_string_lossy().starts_with("LutinRS-recovery-")
        })
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn open_regular_follows_links_and_rejects_fifos_without_blocking() {
        let (root, _cleanup) = anchored_fixture("open-regular");
        fs::write(root.join("file"), b"data").unwrap();
        std::os::unix::fs::symlink(root.join("file"), root.join("link")).unwrap();
        let fifo = std::ffi::CString::new(root.join("fifo").as_os_str().as_bytes()).unwrap();
        extern "C" { fn mkfifo(path: *const std::ffi::c_char, mode: u32) -> i32; }
        // SAFETY: a valid NUL-terminated path; mkfifo only creates the node.
        assert_eq!(unsafe { mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let mut text = String::new();
        open_regular(&root.join("link")).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "data");
        // A plain open of a FIFO with no writer would block this test forever.
        assert_eq!(open_regular(&root.join("fifo")).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(open_regular(&root).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn a_private_snapshot_survives_truncating_its_source() {
        let (root, _cleanup) = anchored_fixture("snapshot");
        let bytes: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        fs::write(root.join("source"), &bytes).unwrap();
        let mut source = open_regular(&root.join("source")).unwrap();
        source.read_exact(&mut [0; 7]).unwrap(); // the offset is not 0
        let mut copy = private_snapshot(&source, &root).unwrap();
        // What "wt" on the same file does to the original.
        fs::OpenOptions::new().write(true).truncate(true).open(root.join("source")).unwrap();
        let mut read = Vec::new();
        copy.read_to_end(&mut read).unwrap();
        assert_eq!(read, bytes);
        let left: Vec<_> = fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["source"], "the copy has no name");
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn a_private_snapshot_takes_only_regular_files() {
        let (root, _cleanup) = anchored_fixture("snapshot-kind");
        fs::create_dir(root.join("folder")).unwrap();
        let folder = File::open(root.join("folder")).unwrap();
        assert_eq!(private_snapshot(&folder, &root).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        fs::write(root.join("empty"), b"").unwrap();
        let mut copy = private_snapshot(&open_regular(&root.join("empty")).unwrap(), &root).unwrap();
        let mut read = Vec::new();
        copy.read_to_end(&mut read).unwrap();
        assert!(read.is_empty());
        let mut left: Vec<_> = fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["empty", "folder"], "no copy is left behind");
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn anchored_directory_removes_and_moves_files_and_directories() {
        let (root, _cleanup) = anchored_fixture("flow");
        fs::create_dir_all(root.join("a/tree/inner")).unwrap();
        fs::write(root.join("a/tree/inner/leaf"), b"leaf").unwrap();
        fs::create_dir(root.join("a/empty")).unwrap();
        fs::write(root.join("a/file"), b"bytes").unwrap();
        fs::create_dir(root.join("b")).unwrap();
        let a = AnchoredDirectory::open(&root, &root.join("a")).unwrap();
        let b = AnchoredDirectory::open(&root, &root.join("b")).unwrap();
        // A non-empty directory moves across parents with its contents.
        a.move_checked(OsStr::new("tree"), &b, OsStr::new("moved"), |_| Ok(())).unwrap();
        assert_eq!(fs::read(root.join("b/moved/inner/leaf")).unwrap(), b"leaf");
        assert!(!root.join("a/tree").exists());
        a.remove_checked(OsStr::new("empty"), |m| {
            assert!(m.is_dir());
            Ok(())
        }).unwrap();
        assert!(!root.join("a/empty").exists());
        // Never replaces an existing destination; the source stays put.
        fs::write(root.join("b/taken"), b"keep").unwrap();
        assert!(a.move_checked(OsStr::new("file"), &b, OsStr::new("taken"), |_| Ok(())).is_err());
        assert_eq!(fs::read(root.join("a/file")).unwrap(), b"bytes");
        assert_eq!(fs::read(root.join("b/taken")).unwrap(), b"keep");
        // A rejected validation changes nothing.
        let refused = a.remove_checked(OsStr::new("file"), |_| Err(io::ErrorKind::PermissionDenied.into()));
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        a.remove_checked(OsStr::new("file"), |m| {
            assert_eq!(m.len(), 5);
            Ok(())
        }).unwrap();
        assert!(!root.join("a/file").exists());
        // Non-empty directories are never removed.
        assert_eq!(
            b.remove_checked(OsStr::new("moved"), |_| Ok(())).unwrap_err().kind(),
            io::ErrorKind::DirectoryNotEmpty
        );
        assert!(no_recovery_left(&root.join("a")) && no_recovery_left(&root.join("b")));
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn anchored_directory_refuses_a_directory_changed_after_validation() {
        let (root, _cleanup) = anchored_fixture("changed");
        fs::create_dir_all(root.join("a/tree")).unwrap();
        fs::create_dir(root.join("b")).unwrap();
        let a = AnchoredDirectory::open(&root, &root.join("a")).unwrap();
        let b = AnchoredDirectory::open(&root, &root.join("b")).unwrap();
        let changed = a.move_checked(OsStr::new("tree"), &b, OsStr::new("tree"), |_| {
            // Make the mtime change observable on coarse-timestamp filesystems.
            let past = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
            File::open(root.join("a/tree"))?.set_modified(past)
        });
        assert_eq!(changed.unwrap_err().to_string(), "entry changed during operation");
        assert!(root.join("a/tree").is_dir());
        assert!(!root.join("b/tree").exists());
        assert!(no_recovery_left(&root.join("a")));
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn claimed_entry_identity_ignores_directory_times_only_when_asked() {
        let (root, _cleanup) = anchored_fixture("identity");
        fs::create_dir(root.join("dir")).unwrap();
        fs::write(root.join("file"), b"x").unwrap();
        let past = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(2_000_000);
        for name in ["dir", "file"] {
            let path = root.join(name);
            let before = path.symlink_metadata().unwrap();
            // Stands in for f2fs bumping a moved directory's mtime.
            File::open(&path).unwrap().set_modified(past).unwrap();
            let after = path.symlink_metadata().unwrap();
            assert!(same_claimed_entry(&before, &after, false).unwrap());
            assert!(!same_claimed_entry(&before, &after, true).unwrap());
        }
        let dir = root.join("dir").symlink_metadata().unwrap();
        let file = root.join("file").symlink_metadata().unwrap();
        assert!(!same_claimed_entry(&dir, &file, false).unwrap());
    }

    #[test]
    fn staged_vectored_write_delegates_to_regular_file() -> io::Result<()> {
        let path = std::env::temp_dir().join(format!("lutinrs-stage-vectored-{}", std::process::id()));
        fs::create_dir(&path)?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path)?;
        let target = OsStr::new("record");
        let mut stage = AtomicFile::begin(&directory, target)?;
        let buffers = [
            io::IoSlice::new(b""),
            io::IoSlice::new(b"head"),
            io::IoSlice::new(b""),
            io::IoSlice::new(b"body"),
            io::IoSlice::new(b"tail"),
        ];
        assert_eq!(stage.write_vectored(&[])?, 0);
        assert_eq!(stage.write_vectored(&[io::IoSlice::new(b"")])?, 0);
        // This small regular-file write fits in a single scatter syscall
        // on supported Linux/Android filesystems. The public Write contract
        // still allows a short result, and callers must handle it.
        assert_eq!(stage.write_vectored(&buffers)?, 12);
        assert!(!path.join(target).exists());
        stage.write_all(b"!")?;
        stage.commit().map_err(io::Error::other)?;
        assert_eq!(fs::read(path.join(target))?, b"headbodytail!");
        Ok(())
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_pointer_width = "64", target_env = "gnu"))]
    #[test]
    fn post_sync_allocation_budget_refuses_before_rename() {
        let path = std::env::temp_dir().join(format!("lutinrs-commit-allocation-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let target = OsStr::new("target");
        let mut stage = AtomicFile::begin(&directory, target).unwrap();
        stage.write_all(&[42; 4096]).unwrap();
        let Err(AtomicFileCommitError::BeforePublish(cause)) = stage.commit_if_absent_with_allocated_limit(0) else {
            panic!("allocation cap must reject staged nonzero blocks");
        };
        let capped = cause.get_ref().and_then(|e| e.downcast_ref::<crate::native::AppFileAllocationLimitExceeded>()).unwrap();
        assert_eq!(capped.limit_bytes, 0);
        assert!(capped.observed_bytes > 0);
        assert!(fs::read_dir(&path).unwrap().next().is_none());

        let mut stage = AtomicFile::begin(&directory, target).unwrap();
        stage.write_all(&[13; 4096]).unwrap();
        let account = stage.commit_if_absent_with_allocated_limit(1 << 20).unwrap();
        assert_eq!(account.logical_bytes, 4096);
        assert_eq!(fs::read(path.join(target)).unwrap(), [13; 4096]);

        let empty = OsStr::new("empty");
        let account = AtomicFile::begin(&directory, empty).unwrap().commit_if_absent_with_allocated_limit(0).unwrap();
        assert_eq!(account.allocated_bytes, 0);
        assert!(path.join(empty).exists());
    }

    #[test]
    fn exact_stage_prefix_leaves_cursor_and_target_untouched() {
        use std::io::Seek;
        let path = std::env::temp_dir().join(format!("lutinrs-stage-prefix-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let mut stage = AtomicFile::begin(&directory, OsStr::new("target")).unwrap();
        stage.file.write_all(b"ABCDEF").unwrap();

        let mut output = [0_u8; 5];
        stage.read_exact_stage_at(0, &mut output[..3]).unwrap();
        assert_eq!(output, [b'A', b'B', b'C', 0, 0]);
        stage.read_exact_stage_at(3, &mut output[..3]).unwrap();
        assert_eq!(output, [b'D', b'E', b'F', 0, 0]);
        assert_eq!(stage.file.stream_position().unwrap(), 6);
        assert!(!path.join("target").exists());
        drop(stage);
        assert!(fs::read_dir(&path).unwrap().next().is_none());
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn app_generation_fallback_discards_failed_stage_and_keeps_source_cursor() {
        use std::io::{Seek, SeekFrom};
        let path = std::env::temp_dir().join(format!("lutinrs-generation-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        fs::write(path.join("source"), b"generation").unwrap();
        fs::write(path.join("final"), b"previous").unwrap();
        let mut source = File::open(path.join("source")).unwrap();
        source.seek(SeekFrom::Start(4)).unwrap();
        let directory = File::open(&path).unwrap();
        let target = OsStr::new("final");
        assert!(AtomicFile::begin_app_generation_using(
            &directory, target, &source, 9, true, None, |_, _, _| panic!("budget must reject before cloning")
        ).is_err());
        let Staged::Ready { file: mut stage, transfer: mode } = AtomicFile::begin_app_generation_using(
            &directory, target, &source, 10, true, None, |_, mut partial, length| {
                assert_eq!(length, 10);
                partial.write_all(b"discard entire failed inode")?;
                Err(io::Error::from_raw_os_error(13))
            }
        ).unwrap() else { panic!("no cancellation counter") };
        assert_eq!(mode, FileGenerationTransfer::Copied);
        assert_eq!(source.stream_position().unwrap(), 4);
        assert_eq!(fs::read(path.join("final")).unwrap(), b"previous");
        stage.write_all(b"!").unwrap();
        stage.commit().unwrap();
        assert_eq!(fs::read(path.join("final")).unwrap(), b"generation!");
        let denied = AtomicFile::begin_app_generation_using(
            &directory, target, &source, 10, true, None, |_, _, _| Err(io::Error::from_raw_os_error(28))
        );
        assert!(matches!(denied, Err(error) if error.raw_os_error() == Some(28)));
        // Latch cancellation during a native clone, both on success and
        // when the filesystem would normally trigger a fresh byte copy.
        for unsupported in [false, true] {
            let mut cancel = super::super::NativeEventCounter::new().unwrap();
            let sender = cancel.sender().unwrap();
            let result = AtomicFile::begin_app_generation_using(
                &directory, target, &source, 10, true, Some(&cancel), |_, stage, length| {
                    stage.set_len(length)?;
                    sender.notify(core::num::NonZeroU64::MIN)?;
                    if unsupported { Err(io::Error::from_raw_os_error(95)) } else { Ok(()) }
                },
            ).unwrap();
            assert!(matches!(result, Staged::Cancelled));
            assert_eq!(cancel.try_take().unwrap(), Some(core::num::NonZeroU64::MIN));
        }
        assert_eq!(fs::read(path.join("final")).unwrap(), b"generation!");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn bounded_pipe_preserves_staging_ceiling_and_cancellation_priority() {
        use core::num::NonZeroU64;
        use std::{io::Write, time::Duration};
        let path = std::env::temp_dir().join(format!("lutinrs-bounded-pipe-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        let dir = File::open(&path).unwrap();
        let name = OsStr::new("untouched");
        fs::write(path.join(name), b"original").unwrap();
        for (bytes, limit, expected, staged) in [
            (&b""[..], 0, BoundedPipeCopy::Complete(0), 0),
            (&b"x"[..], 0, BoundedPipeCopy::ByteLimitExceeded, 0),
            (&b"abc"[..], 3, BoundedPipeCopy::Complete(3), 3),
            (&b"abcd"[..], 3, BoundedPipeCopy::ByteLimitExceeded, 3),
        ] {
            let cancel = crate::native::NativeEventCounter::new().unwrap();
            let (mut read, mut write) = io::pipe().unwrap();
            write.write_all(bytes).unwrap();
            drop(write);
            let mut file = AtomicFile::begin(&dir, name).unwrap();
            assert_eq!(file.stage_bounded_pipe(&mut read, limit, Duration::from_secs(1), &cancel).unwrap(), expected);
            assert_eq!(file.file.metadata().unwrap().len(), staged);
        }
        {
            let cancel = crate::native::NativeEventCounter::new().unwrap();
            let (mut read, mut write) = io::pipe().unwrap();
            write.write_all(b"ready").unwrap();
            cancel.sender().unwrap().notify(NonZeroU64::MIN).unwrap();
            let mut file = AtomicFile::begin(&dir, name).unwrap();
            assert_eq!(file.stage_bounded_pipe(&mut read, 0, Duration::from_secs(1), &cancel).unwrap(),
                BoundedPipeCopy::Cancelled);
            let mut bytes = [0; 5];
            read.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes, b"ready");
            assert_eq!(file.file.metadata().unwrap().len(), 0);
        }
        {
            let cancel = crate::native::NativeEventCounter::new().unwrap();
            let (mut read, _idle_writer) = io::pipe().unwrap();
            let mut file = AtomicFile::begin(&dir, name).unwrap();
            assert_eq!(file.stage_bounded_pipe(&mut read, 1, Duration::from_millis(15), &cancel).unwrap(),
                BoundedPipeCopy::TimedOut);
        }
        assert_eq!(fs::read(path.join(name)).unwrap(), b"original");
        assert_eq!(fs::read_dir(path).unwrap().count(), 1);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn reserved_copy_keeps_offsets_and_publishes_only_exact_requested_range() {
        use std::io::{Seek, SeekFrom};
        let path =
            std::env::temp_dir().join(format!("lutinrs-reserved-copy-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let dir = File::open(&path).unwrap();
        let name = OsStr::new("record");
        fs::write(path.join(name), b"already published").unwrap();
        fs::write(path.join("source"), b"headerBODYtail").unwrap();
        let mut source = File::open(path.join("source")).unwrap();
        source.seek(SeekFrom::Start(2)).unwrap();
        assert!(AtomicFile::stage_reserved_range(&dir, name, &source, 6, 99).is_err());
        assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
        {
            let empty =
                AtomicFile::stage_reserved_range(&dir, name, &source, 14, 0).unwrap();
            assert_eq!(empty.file.metadata().unwrap().len(), 0);
        }
        let mut exact =
            AtomicFile::stage_reserved_range(&dir, name, &source, 6, 4).unwrap();
        assert_eq!(exact.file.metadata().unwrap().len(), 4);
        assert_eq!(source.stream_position().unwrap(), 2);
        assert_eq!(fs::read(path.join(name)).unwrap(), b"already published");
        exact.write_all(b"!").unwrap();
        exact.commit().unwrap();
        assert_eq!(fs::read(path.join(name)).unwrap(), b"BODY!");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn begin_with_stages_each_host_source_and_honours_a_ready_counter() {
        use std::{io::{Seek, SeekFrom}, num::NonZeroU64};
        let path = std::env::temp_dir().join(format!("lutinrs-begin-with-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        fs::write(path.join("out"), b"previous").unwrap();
        fs::write(path.join("source"), b"0123456789").unwrap();
        let mut source = File::open(path.join("source")).unwrap();
        source.seek(SeekFrom::Start(3)).unwrap();

        let range = StageSource::Range { file: &source, offset: 2, len: 5 };
        let Staged::Ready { file, transfer } = AtomicFile::begin_with(&directory, "out", range, None).unwrap() else {
            panic!("no counter, so nothing can cancel");
        };
        assert_eq!(transfer, FileGenerationTransfer::Copied);
        assert_eq!(fs::read(path.join("out")).unwrap(), b"previous");
        file.commit().unwrap();
        assert_eq!(fs::read(path.join("out")).unwrap(), b"23456");
        assert_eq!(source.stream_position().unwrap(), 3);

        let reserved = StageSource::ReservedRange { file: &source, offset: 0, len: 3 };
        AtomicFile::begin_with(&directory, "out", reserved, None).unwrap().into_file().unwrap().commit().unwrap();
        assert_eq!(fs::read(path.join("out")).unwrap(), b"012");

        let empty = fs::File::create(path.join("empty")).unwrap();
        let whole = StageSource::AppGeneration { file: &empty, max_bytes: 0, reflink: true };
        let Staged::Ready { transfer, .. } = AtomicFile::begin_with(&directory, "out", whole, None).unwrap() else {
            panic!("no counter, so nothing can cancel");
        };
        assert_eq!(transfer, FileGenerationTransfer::Empty);
        let too_big = StageSource::AppGeneration { file: &source, max_bytes: 9, reflink: false };
        assert_eq!(
            AtomicFile::begin_with(&directory, "out", too_big, None).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
        );
        assert!(AtomicFile::begin_with(&directory, "a/b", StageSource::Range { file: &source, offset: 0, len: 1 }, None).is_err());

        let mut sparse = super::super::PublishedSparseFile::open(&directory, OsStr::new("source")).unwrap();
        let mut counter = super::super::NativeEventCounter::new().unwrap();
        counter.sender().unwrap().notify(NonZeroU64::new(2).unwrap()).unwrap();
        for source in [
            StageSource::SparseGeneration { file: &mut sparse, max_logical_bytes: 10, max_data_extents: 1 },
            StageSource::Range { file: &source, offset: 0, len: 10 },
            StageSource::ReservedRange { file: &source, offset: 0, len: 10 },
            StageSource::AppGeneration { file: &source, max_bytes: 10, reflink: false },
        ] {
            let outcome = AtomicFile::begin_with(&directory, "out", source, Some(&counter)).unwrap();
            assert!(matches!(outcome, Staged::Cancelled));
        }
        // Only out, source and empty remain: no cancelled stage was left.
        assert_eq!(fs::read_dir(&path).unwrap().count(), 3);
        assert_eq!(fs::read(path.join("out")).unwrap(), b"012");
        assert_eq!(counter.try_take().unwrap(), NonZeroU64::new(2));
        let range = StageSource::Range { file: &source, offset: 0, len: 10 };
        AtomicFile::begin_with(&directory, "out", range, Some(&counter)).unwrap().into_file().unwrap().commit().unwrap();
        assert_eq!(fs::read(path.join("out")).unwrap(), b"0123456789");
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn cancelled_native_transfer_drops_first_chunk_without_publishing_or_draining() {
        use std::{io::{Seek, SeekFrom}, num::NonZeroU64};
        let path = std::env::temp_dir().join(format!("lutinrs-cancel-copy-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let target = OsStr::new("published");
        let len = 2 * 1024 * 1024_u64;
        fs::write(path.join(target), b"previous").unwrap();
        fs::write(path.join("source"), vec![0x72_u8; len as usize]).unwrap();
        let mut source = File::open(path.join("source")).unwrap();
        source.seek(SeekFrom::Start(7)).unwrap();
        let mut cancellation = super::super::NativeEventCounter::new().unwrap();
        let signal = NonZeroU64::new(3).unwrap();
        let sender = cancellation.sender().unwrap();
        let mut observed = 0;
        let stage = AtomicFile::begin_cancellable_range_using(
            &directory, target, &source, 0, len, true, || {
                observed += 1;
                if observed == 3 {
                    // First bounded syscall already completed. The stage
                    // exists but the previous target is still authoritative.
                    let stage_bytes = fs::read_dir(&path)?.filter_map(Result::ok)
                        .filter(|entry| !matches!(entry.file_name().to_str(), Some("published" | "source")))
                        .map(|entry| entry.metadata().map(|metadata| metadata.len()))
                        .collect::<io::Result<Vec<_>>>()?;
                    assert_eq!(stage_bytes.len(), 1);
                    assert!((1..=1024 * 1024).contains(&stage_bytes[0]));
                    assert_eq!(fs::read(path.join(target))?, b"previous");
                    sender.notify(signal)?;
                }
                cancellation.is_pending()
            },
        ).unwrap();
        assert!(stage.is_none());
        assert_eq!(observed, 3);
        assert_eq!(source.stream_position().unwrap(), 7);
        assert_eq!(cancellation.try_take().unwrap(), Some(signal));
        assert_eq!(fs::read(path.join(target)).unwrap(), b"previous");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    }

    #[test]
    fn private_file_lease_contends_across_host_processes() {
        const CHILD_PID: &str = "LUTINRS_PRIVATE_LEASE_HOST_FIXTURE_PARENT_PID";
        const CHILD_EXPECTED: &str = "LUTINRS_PRIVATE_LEASE_HOST_FIXTURE_EXPECTED";
        const SAME_TEST: &str =
            "native::atomic_file::tests::private_file_lease_contends_across_host_processes";
        let test_dir = |pid| std::env::temp_dir().join(format!("lutinrs-lease-process-{pid}"));
        let name = OsStr::new("anchor");
        if let Ok(pid) = std::env::var(CHILD_PID) {
            let pid = pid.parse::<u32>().unwrap();
            let directory = File::open(test_dir(pid)).unwrap();
            let expected = std::env::var(CHILD_EXPECTED).unwrap();
            let acquired = try_app_file_lease(&directory, name).unwrap();
            assert_eq!(acquired.is_some(), expected == "owner");
            if expected == "owner" {
                // Keep the lease alive across process exit. This verifies
                // kernel descriptor cleanup, independently of Rust Drop.
                std::process::exit(0);
            }
            return;
        }
        let pid = std::process::id();
        let path = test_dir(pid);
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let local = try_app_file_lease(&directory, name).unwrap().unwrap();
        let child = |expected: &str| {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--exact")
                .arg(SAME_TEST)
                .arg("--nocapture")
                .env(CHILD_PID, pid.to_string())
                .env(CHILD_EXPECTED, expected)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("running 1 test"));
        };
        child("busy");
        drop(local);
        child("owner");
        let _after_child_exit = try_app_file_lease(&directory, name).unwrap().unwrap();
    }

    #[test]
    fn independently_opened_local_file_leases_contend_and_anchor_survives_release() {
        let path = std::env::temp_dir().join(format!("lutinrs-app-lease-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let name = OsStr::new("lease");
        let lease = try_app_file_lease(&directory, name).unwrap().unwrap();
        let anchor = fs::metadata(path.join(name)).unwrap().ino();
        assert!(try_app_file_lease(&directory, name).unwrap().is_none());
        assert!(try_app_file_lease(&directory, OsStr::new("other"))
            .unwrap()
            .is_some());
        drop(lease);
        let _next = try_app_file_lease(&directory, name).unwrap().unwrap();
        assert_eq!(fs::metadata(path.join(name)).unwrap().ino(), anchor);
        std::os::unix::fs::symlink(name, path.join("linked")).unwrap();
        assert!(try_app_file_lease(&directory, OsStr::new("linked")).is_err());
        assert!(try_app_file_lease(&directory, OsStr::new("../lease")).is_err());
    }

    #[test]
    fn app_pipe_stage_distinguishes_would_block_short_transfer_and_eof() {
        let path = std::env::temp_dir().join(format!("lutinrs-pipe-stage-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let target = OsStr::new("target");
        fs::write(path.join(target), b"published").unwrap();
        let (mut reader, mut writer) = io::pipe().unwrap();
        let mut stage = AtomicFile::begin(&directory, target).unwrap();
        assert!(stage.try_stage_pipe(&mut reader, 0).is_err());
        assert!(stage.try_stage_pipe(&mut reader, 1024 * 1024 + 1).is_err());
        assert_eq!(
            stage.try_stage_pipe(&mut reader, 8).unwrap(),
            StagedPipeProgress::WouldBlock
        );
        stage.write_all(b"[").unwrap();
        writer.write_all(b"rust").unwrap();
        for limit in [2, 8] {
            assert!(
                matches!(stage.try_stage_pipe(&mut reader, limit).unwrap(), StagedPipeProgress::Bytes(n) if n.get() == 2)
            );
        }
        assert_eq!(
            stage.try_stage_pipe(&mut reader, 8).unwrap(),
            StagedPipeProgress::WouldBlock
        );
        drop(writer);
        // In the parallel suite a subprocess may briefly hold an
        // inherited writer until exec closes its close-on-exec descriptor.
        // Require EOF, but allow the kernel to publish that readiness.
        let cancellation = crate::native::NativeEventCounter::new().unwrap();
        assert_eq!(
            stage.stage_pipe_cancellable(
                &mut reader, 8, std::time::Duration::from_millis(250), &cancellation,
            ).unwrap(),
            CancellableStagedPipe::EndOfStream
        );
        stage.write_all(b"]").unwrap();
        assert_eq!(fs::read(path.join(target)).unwrap(), b"published");
        stage.commit().unwrap();
        assert_eq!(fs::read(path.join(target)).unwrap(), b"[rust]");
    }

    #[test]
    fn cancelled_pipe_splice_preserves_visible_file_and_resumes_exact_bytes() {
        use crate::native::NativeEventCounter;
        use core::num::NonZeroU64;
        use std::time::Duration;
        let path = std::env::temp_dir().join(format!("lutinrs-pipe-cancel-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let name = OsStr::new("published");
        fs::write(path.join(name), b"old").unwrap();
        let (mut reader, mut writer) = io::pipe().unwrap();
        let mut cancel = NativeEventCounter::new().unwrap();
        let notify = cancel.sender().unwrap();
        let mut stage = AtomicFile::begin(&directory, name).unwrap();
        stage.write_all(b"prefix:").unwrap();
        assert_eq!(
            stage
                .stage_pipe_cancellable(&mut reader, 8, Duration::ZERO, &cancel)
                .unwrap(),
            CancellableStagedPipe::TimedOut
        );
        writer.write_all(b"body").unwrap();
        drop(writer);
        notify.notify(NonZeroU64::MIN).unwrap();
        assert_eq!(
            stage
                .stage_pipe_cancellable(&mut reader, 0, Duration::ZERO, &cancel)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            stage
                .stage_pipe_cancellable(&mut reader, 8, Duration::ZERO, &cancel)
                .unwrap(),
            CancellableStagedPipe::Cancelled
        );
        assert_eq!(fs::read(path.join(name)).unwrap(), b"old");
        assert_eq!(cancel.try_take().unwrap(), Some(NonZeroU64::MIN));
        assert!(
            matches!(stage.stage_pipe_cancellable(&mut reader, 8, Duration::from_millis(200), &cancel).unwrap(),
            CancellableStagedPipe::Bytes(n) if n.get() == 4)
        );
        assert_eq!(
            stage
                .stage_pipe_cancellable(&mut reader, 8, Duration::from_millis(200), &cancel)
                .unwrap(),
            CancellableStagedPipe::EndOfStream
        );
        stage.commit().unwrap();
        assert_eq!(fs::read(path.join(name)).unwrap(), b"prefix:body");
    }

    #[test]
    fn stage_reservation_never_moves_cursor_extends_eof_or_touches_the_published_inode() {
        use std::io::Seek;
        let path =
            std::env::temp_dir().join(format!("lutinrs-stage-reservations-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let target = OsStr::new("target");
        fs::write(path.join(target), b"original").unwrap();
        let mut stage = AtomicFile::begin(&directory, target).unwrap();
        stage.write_all(b"ab").unwrap();
        assert!(stage.reserve_range(0, 0).is_err());
        assert!(stage.reserve_range(i64::MAX as u64, 1).is_err());
        assert!(stage.reserve_range(u64::MAX, 2).is_err());
        stage.reserve_range(0, 8192).unwrap();
        assert_eq!(stage.file.stream_position().unwrap(), 2);
        assert_eq!(stage.file.metadata().unwrap().len(), 2);
        assert_eq!(fs::read(path.join(target)).unwrap(), b"original");
        stage.write_all(b"cd").unwrap();
        stage.commit().unwrap();
        assert_eq!(fs::read(path.join(target)).unwrap(), b"abcd");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
    }

    #[cfg(target_env = "gnu")]
    #[test]
    fn stage_clear_preserves_bytes_outside_range_and_published_inode() {
        use std::io::Seek;
        let path = std::env::temp_dir().join(format!("lutinrs-stage-hole-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let dir = File::open(&path).unwrap();
        let name = OsStr::new("published");
        let file_path = path.join(name);
        fs::write(&file_path, b"old").unwrap();
        let mut stage = AtomicFile::begin(&dir, name).unwrap();
        let mut expected = vec![0x6b; 128 * 1024];
        stage.write_all(&expected).unwrap();
        for (offset, length) in [(0, 0), (expected.len() as u64, 1), (u64::MAX, 2)] {
            assert_eq!(
                stage.clear_staged_range(offset, length).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        let clear = 17..expected.len() - 13;
        let result = stage.clear_staged_range(clear.start as u64, clear.len() as u64);
        if result
            .as_ref()
            .err()
            .is_some_and(|err| err.kind() == io::ErrorKind::Unsupported)
        {
            assert_eq!(fs::read(&file_path).unwrap(), b"old");
            return;
        }
        result.unwrap();
        assert_eq!(stage.file.metadata().unwrap().len(), expected.len() as u64);
        assert_eq!(stage.file.stream_position().unwrap(), expected.len() as u64);
        assert_eq!(fs::read(&file_path).unwrap(), b"old");
        stage.write_all(b"!").unwrap();
        stage.commit().unwrap();
        expected[clear].fill(0);
        expected.push(b'!');
        assert_eq!(fs::read(&file_path).unwrap(), expected);
    }

    #[test]
    fn rejects_paths_and_the_reserved_staging_namespace() {
        for name in ["", ".", "..", "a/b", "/a", "a\0b", ".lutinrs-stage-X"] {
            assert!(entry_name(OsStr::new(name)).is_err());
        }
        assert!(entry_name(OsStr::from_bytes(&[0xff])).is_ok());
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn no_replace_has_one_winner_and_refuses_to_follow_a_target_symlink() {
        let path = std::env::temp_dir().join(format!("lutinrs-no-replace-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let directory = File::open(&path).unwrap();
        let mut a = AtomicFile::begin(&directory, OsStr::new("winner")).unwrap();
        let mut b = AtomicFile::begin(&directory, OsStr::new("winner")).unwrap();
        a.write_all(b"one").unwrap();
        b.write_all(b"two").unwrap();
        let together = std::sync::Barrier::new(2);
        let (first, second) = std::thread::scope(|s| {
            let first = s.spawn(|| {
                together.wait();
                a.commit_if_absent()
            });
            let second = s.spawn(|| {
                together.wait();
                b.commit_if_absent()
            });
            (first.join().unwrap(), second.join().unwrap())
        });
        let contents = fs::read(path.join("winner")).unwrap();
        match (first, second) {
            (Ok(()), Err(AtomicFileCommitError::BeforePublish(e))) => {
                assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
                assert_eq!(&contents, b"one");
            }
            (Err(AtomicFileCommitError::BeforePublish(e)), Ok(())) => {
                assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
                assert_eq!(&contents, b"two");
            }
            result => panic!("unexpected atomic race result: {result:?}"),
        }
        assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
        std::os::unix::fs::symlink("missing", path.join("link")).unwrap();
        let mut rejected = AtomicFile::begin(&directory, OsStr::new("link")).unwrap();
        rejected.write_all(b"not published").unwrap();
        assert!(matches!(rejected.commit_if_absent(),
            Err(AtomicFileCommitError::BeforePublish(e)) if e.kind() == io::ErrorKind::AlreadyExists));
        assert_eq!(
            fs::read_link(path.join("link")).unwrap(),
            PathBuf::from("missing")
        );
        assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    }

    #[test]
    fn published_snapshot_rejects_symlinks_and_holds_the_original_inode() {
        let path =
            std::env::temp_dir().join(format!("lutinrs-inode-snapshot-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Clean(path.clone());
        let directory = File::open(&path).unwrap();
        fs::write(path.join("record"), b"before").unwrap();
        std::os::unix::fs::symlink("record", path.join("pretend")).unwrap();
        fs::create_dir(path.join("folder")).unwrap();
        assert!(open_published_app_file(&directory, OsStr::new("pretend")).is_err());
        assert!(open_published_app_file(&directory, OsStr::new("folder")).is_err());
        assert!(open_published_app_file(&directory, OsStr::new("../record")).is_err());
        let mut old = open_published_app_file(&directory, OsStr::new("record")).unwrap();
        let record = OsStr::new("record");
        assert!(matches!(refresh_published_app_file(&directory, record, &old).unwrap(), PublishedAppFileUpdate::Unchanged));
        assert!(matches!(refresh_published_app_file(&directory, OsStr::new("missing"), &old).unwrap(), PublishedAppFileUpdate::Missing));
        assert!(refresh_published_app_file(&directory, OsStr::new("pretend"), &old).is_err());
        assert!(refresh_published_app_file(&directory, OsStr::new("folder"), &old).is_err());
        let mut stage = AtomicFile::begin(&directory, record).unwrap();
        stage.write_all(b"after").unwrap();
        stage.commit().unwrap();
        let PublishedAppFileUpdate::Replaced(mut new) =
            refresh_published_app_file(&directory, record, &old).unwrap()
        else { panic!("new inode was not observed") };
        assert!(matches!(refresh_published_app_file(&directory, record, &new).unwrap(), PublishedAppFileUpdate::Unchanged));
        let mut retained = Vec::new();
        old.read_to_end(&mut retained).unwrap();
        assert_eq!(&retained, b"before");
        let mut latest = Vec::new();
        new.read_to_end(&mut latest).unwrap();
        assert_eq!(&latest, b"after");
    }

    #[test]
    fn abort_and_publish_have_distinct_reader_visibility() {
        let path = std::env::temp_dir().join(format!("lutinrs-atomic-test-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_file(self.0.join("record"));
                let _ = fs::remove_file(self.0.join("referent"));
                let _ = fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let target = path.join("record");
        fs::write(&target, b"original").unwrap();
        let mut old = File::open(&target).unwrap();
        let dir = File::open(&path).unwrap();
        {
            let mut staged = AtomicFile::begin(&dir, OsStr::new("record")).unwrap();
            staged.write_all(b"incomplete").unwrap();
        }
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
        {
            let mut staged = AtomicFile::begin(&dir, OsStr::new("record")).unwrap();
            staged.write_all(b"complete").unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"original");
            staged.commit().unwrap();
        }
        let mut old_bytes = Vec::new();
        old.read_to_end(&mut old_bytes).unwrap();
        assert_eq!(old_bytes, b"original");
        assert_eq!(fs::read(&target).unwrap(), b"complete");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 1);

        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            use std::io::{Seek, SeekFrom};
            let source_path = path.join("referent");
            fs::write(&source_path, b"before-PAYLOAD-after").unwrap();
            let mut source = File::open(source_path).unwrap();
            source.seek(SeekFrom::Start(2)).unwrap();
            let error = AtomicFile::stage_range(&dir, OsStr::new("record"), &source, 7, 80)
                .err()
                .unwrap();
            assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
            assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
            let mut stage =
                AtomicFile::stage_range(&dir, OsStr::new("record"), &source, 7, 7).unwrap();
            stage.write_all(b"!").unwrap();
            assert_eq!(source.stream_position().unwrap(), 2);
            assert_eq!(fs::read(&target).unwrap(), b"complete");
            stage.commit().unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"PAYLOAD!");
            // A sparse source catches an accidental narrow off_t without
            // writing or allocating the gap before the chosen bytes.
            use std::os::unix::fs::FileExt;
            let sparse = fs::OpenOptions::new()
                .write(true)
                .open(path.join("referent"))
                .unwrap();
            let large_offset = (1_u64 << 31) + 9;
            sparse.write_all_at(b"upper", large_offset).unwrap();
            let stage = AtomicFile::stage_range(
                &dir,
                OsStr::new("record"),
                &source,
                large_offset,
                5,
            )
            .unwrap();
            stage.commit().unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"upper");
        }

        // Replacing a symlink changes that entry, not the referenced inode.
        let referent = path.join("referent");
        fs::write(&referent, b"leave intact").unwrap();
        fs::remove_file(&target).unwrap();
        std::os::unix::fs::symlink(&referent, &target).unwrap();
        let mut staged = AtomicFile::begin(&dir, OsStr::new("record")).unwrap();
        staged.write_all(b"regular data").unwrap();
        staged.commit().unwrap();
        assert!(!fs::symlink_metadata(&target).unwrap().is_symlink());
        assert_eq!(fs::read(&referent).unwrap(), b"leave intact");
    }
}
