//! Read-only inventory and byte-confirmed duplicates. No persistent index.
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs::{self, File, Metadata},
    hash::{BuildHasher, Hasher, RandomState},
    io::{self, Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_FILES: usize = 100_000;
const MAX_ENTRIES: usize = 250_000;
const MAX_PATH_BYTES: usize = 16 << 20;
const MAX_DEPTH: usize = 64;
const MAX_READ: u64 = 32 << 30;
const BLOCK: usize = 128 << 10;
const SAMPLE: u64 = 4096;
// One size bucket at a time. Bound retained key bytes even if all contents
// differ. Map entries are separately bounded by MAX_FILES.
const EXACT_BYTES: u64 = 8 << 20;
const SHOW: usize = 20;

#[derive(Default, Debug, Clone)]
pub struct FileAnalysis {
    /// Unique regular files and logical bytes observed during enumeration.
    pub files: u64,
    pub bytes: u64,
    /// Inaccessible, changed, excluded, linked or non-regular entries.
    pub skipped: u64,
    /// A work or storage limit was reached, not merely a display limit.
    pub partial: bool,
    /// Up to 20 largest files. All paths in the report are relative to root.
    pub largest: Vec<(PathBuf, u64)>,
    /// Top 12 first-level subtrees by inventoried bytes. Direct files are
    /// grouped under the scanned directory itself (empty path for root).
    pub by_folder: Vec<(PathBuf, u64)>,
    /// Up to 20 groups by reclaimable size, showing at most 10 names each.
    pub duplicates: Vec<Vec<PathBuf>>,
    /// Logical bytes beyond one copy per confirmed group, before display limits.
    pub duplicate_bytes: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    id: (u64, u64),
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

#[cfg(unix)]
fn unix_stamp(m: &Metadata) -> io::Result<Stamp> {
    use std::os::unix::fs::MetadataExt;
    if !m.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Stamp {
        id: (m.dev(), m.ino()),
        len: m.len(),
        modified: (m.mtime(), m.mtime_nsec()),
        changed: (m.ctime(), m.ctime_nsec()),
    })
}

#[cfg(not(windows))]
fn stamp(file: &File) -> io::Result<Stamp> {
    #[cfg(unix)]
    return unix_stamp(&file.metadata()?);
    #[cfg(not(unix))]
    {
        let _ = file;
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
fn stamp(file: &File) -> io::Result<Stamp> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    // Stable Rust's MetadataExt does not yet expose the volume/file index.
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        attributes: u32,
        creation: [u32; 2],
        access: [u32; 2],
        write: [u32; 2],
        volume: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(handle: *mut c_void, info: *mut Info) -> i32;
    }
    let mut info = Info::default();
    // SAFETY: the file stays open and Info matches BY_HANDLE_FILE_INFORMATION.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.attributes & (0x10 | 0x400) != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let pair = |hi: u32, lo: u32| (u64::from(hi) << 32) | u64::from(lo);
    Ok(Stamp {
        id: (info.volume.into(), pair(info.index_high, info.index_low)),
        len: pair(info.size_high, info.size_low),
        modified: (info.write[0].into(), info.write[1].into()),
        changed: (info.creation[0].into(), info.creation[1].into()),
    })
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes junctions and other reparse points.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

fn protected(path: &Path) -> bool {
    let mut android = false;
    for part in path.iter() {
        if android && (part.eq_ignore_ascii_case("data") || part.eq_ignore_ascii_case("obb")) {
            return true;
        }
        android = part.eq_ignore_ascii_case("Android");
    }
    false
}

#[cfg(target_os = "android")]
fn entries(root: &Path, path: &Path) -> io::Result<(fs::ReadDir, super::AnchoredDirectory)> {
    let anchor = super::AnchoredDirectory::open(root, &root.join(path))?;
    Ok((fs::read_dir(anchor.path())?, anchor))
}

#[cfg(target_os = "android")]
fn open(root: &Path, path: &Path) -> io::Result<File> {
    super::open_regular_beneath(root, &root.join(path))
}

#[cfg(not(target_os = "android"))]
fn host_dir(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let mut dir = root.to_owned();
    for part in path.iter() {
        dir.push(part);
        let meta = dir.symlink_metadata()?;
        if linked(&meta) || !meta.is_dir() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(dir)
}

#[cfg(not(target_os = "android"))]
fn entries(root: &Path, path: &Path) -> io::Result<(fs::ReadDir, ())> {
    Ok((fs::read_dir(host_dir(root, path)?)?, ()))
}

#[cfg(not(target_os = "android"))]
fn open(root: &Path, path: &Path) -> io::Result<File> {
    let dir = host_dir(root, path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let source = dir.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    #[cfg(not(windows))]
    if !source.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    options.open(source)
}

struct Candidate {
    path: Box<Path>,
    stamp: Stamp,
    tag: u64,
    group: u32,
    valid: bool,
}

impl Candidate {
    fn checked(&self, root: &Path) -> io::Result<File> {
        let file = open(root, &self.path)?;
        self.verify(&file)?;
        Ok(file)
    }

    fn verify(&self, file: &File) -> io::Result<()> {
        if stamp(file)? != self.stamp {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn finish_folder(report: &mut FileAnalysis, folder: &Path, before: (u64, u64)) {
    if report.files == before.0 {
        return;
    }
    let bytes = report.bytes - before.1;
    let rank = report.by_folder.partition_point(|(path, size)| {
        *size > bytes || (*size == bytes && path.as_path() < folder)
    });
    if rank < 12 {
        report.by_folder.insert(rank, (folder.to_owned(), bytes));
        report.by_folder.truncate(12);
    }
}

fn inventory(
    root: &Path,
    relative: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
    report: &mut FileAnalysis,
) -> io::Result<Vec<Candidate>> {
    let mut pending = vec![relative.to_owned().into_boxed_path()];
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut path_bytes = 0;
    let mut visited = 0;
    // The LIFO walk finishes all descendants before entering a sibling.
    // Count each subtree by differencing totals, without a map of folders.
    let mut folder = relative.to_owned();
    let mut before = (report.files, report.bytes);
    'walk: while let Some(dir) = pending.pop() {
        check(cancel)?;
        if dir.parent() == Some(relative) {
            finish_folder(report, &folder, before);
            before = (report.files, report.bytes);
            folder.clear();
            folder.push(&dir);
        }
        // Keep the Android directory anchor alive through all metadata calls.
        let (list, _anchor) = match entries(root, &dir) {
            Ok(list) => list,
            Err(e) if dir.as_ref() == relative => return Err(e),
            Err(_) => {
                report.skipped += 1;
                continue;
            }
        };
        let depth = dir.components().count();
        let android = dir
            .file_name()
            .or_else(|| root.file_name())
            .is_some_and(|name| name.eq_ignore_ascii_case("Android"));
        for entry in list {
            check(cancel)?;
            if visited == MAX_ENTRIES {
                report.partial = true;
                break 'walk;
            }
            visited += 1;
            let Ok(entry) = entry else {
                report.skipped += 1;
                continue;
            };
            let name = entry.file_name();
            if android && (name.eq_ignore_ascii_case("data") || name.eq_ignore_ascii_case("obb")) {
                report.skipped += 1;
                continue;
            }
            let path = dir.join(name);
            let Ok(meta) = entry.metadata() else {
                report.skipped += 1;
                continue;
            };
            if linked(&meta) || !(meta.is_dir() || meta.is_file()) {
                report.skipped += 1;
                continue;
            }
            path_bytes += path.as_os_str().len();
            if path_bytes > MAX_PATH_BYTES || files.len() == MAX_FILES {
                report.partial = true;
                break 'walk;
            }
            if meta.is_dir() {
                if depth >= MAX_DEPTH {
                    report.partial = true;
                    report.skipped += 1;
                } else {
                    pending.push(path.into_boxed_path());
                }
                continue;
            }
            #[cfg(unix)]
            let observed = unix_stamp(&meta);
            #[cfg(not(unix))]
            let observed = open(root, &path).and_then(|file| stamp(&file));
            let Ok(observed) = observed else {
                report.skipped += 1;
                continue;
            };
            if !seen.insert(observed.id) {
                report.skipped += 1;
                continue;
            }
            let Some(total) = report.bytes.checked_add(observed.len) else {
                report.partial = true;
                break 'walk;
            };
            files.push(Candidate {
                path: path.into_boxed_path(),
                stamp: observed,
                tag: files.len() as u64,
                group: 0,
                valid: true,
            });
            report.files += 1;
            report.bytes = total;
            if report.files == 1 || report.files.is_multiple_of(128) {
                progress(report.files, total);
            }
        }
    }
    finish_folder(report, &folder, before);
    Ok(files)
}

// Never share a directory descriptor between screening and the independent
// final read-access and identity check, even when there is just one parent.
struct Reader<'a> {
    root: &'a Path,
    #[cfg(target_os = "android")]
    parent: Option<(PathBuf, File)>,
}
impl<'a> Reader<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            #[cfg(target_os = "android")]
            parent: None,
        }
    }
    #[cfg(not(target_os = "android"))]
    fn checked(&mut self, item: &Candidate) -> io::Result<File> {
        item.checked(self.root)
    }

    #[cfg(target_os = "android")]
    fn checked(&mut self, item: &Candidate) -> io::Result<File> {
        use std::os::fd::AsRawFd;
        let source = self.root.join(&item.path);
        let parent = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        if self.parent.as_ref().is_none_or(|(path, _)| path != parent) {
            let dir = super::open_directory_beneath(self.root, parent)?;
            self.parent = Some((parent.to_owned(), dir));
        }
        let (_, dir) = self.parent.as_ref().unwrap();
        // Open just one validated name under the pinned parent. Before any
        // content read, rule out a renamed ancestor and check the inventory
        // stamp. For unsupported proc paths or reserved app names, use the
        // original full walk. Never trust a cached parent path alone.
        match super::open_published_app_file(dir, name) {
            Ok(file) => {
                let path = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()));
                if path.is_ok_and(|path| path == source) {
                    item.verify(&file)?;
                    return Ok(file);
                }
                self.parent = None;
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => {}
            Err(e) => return Err(e),
        }
        item.checked(self.root)
    }
}

// Byte comparison failures identify the side that could not be read.
enum CompareFailure {
    Left,
    Right,
    Work(io::Error),
}

struct Work<'a> {
    reader: Reader<'a>,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(u64, u64),
    total: u64,
    screened: u64,
    hash: RandomState,
    remaining: u64,
    exhausted: bool,
    groups: u32,
    left: Vec<u8>,
    right: Vec<u8>,
}

impl Work<'_> {
    fn charge(&mut self, size: u64) -> io::Result<()> {
        check(self.cancel)?;
        if self.remaining < size {
            self.exhausted = true;
            return Err(io::ErrorKind::Other.into());
        }
        self.remaining -= size;
        Ok(())
    }

    fn digest(&mut self, item: &Candidate, sample: bool) -> io::Result<u64> {
        let mut file = self.reader.checked(item)?;
        let mut hash = self.hash.build_hasher();
        let len = item.stamp.len;
        if sample && len > 3 * SAMPLE {
            for offset in [0, (len - SAMPLE) / 2, len - SAMPLE] {
                self.charge(SAMPLE)?;
                file.seek(SeekFrom::Start(offset))?;
                let buf = &mut self.left[..SAMPLE as usize];
                file.read_exact(buf)?;
                hash.write(buf);
            }
        } else {
            let mut left = len;
            while left != 0 {
                let n = left.min(BLOCK as u64);
                self.charge(n)?;
                let buf = &mut self.left[..n as usize];
                file.read_exact(buf)?;
                hash.write(buf);
                left -= n;
            }
        }
        item.verify(&file)?;
        Ok(hash.finish())
    }

    fn screened_one(&mut self) -> io::Result<()> {
        self.screened += 1;
        if self.screened < self.total && self.screened.is_multiple_of(64) {
            #[cfg(target_os = "android")]
            {
                self.reader.parent = None;
            }
            (self.progress)(self.screened, self.total);
            check(self.cancel)?;
        }
        Ok(())
    }

    // Small files are already read in full during screening. Use their entire
    // contents as the key: HashMap compares [u8] with byte-for-byte Eq, never
    // just a fingerprint. Retain only one copy per distinct value. The index
    // is valid until we leave this bucket; its path may still fail revalidation.
    fn exact(&mut self, items: &mut [Candidate], size: usize) -> io::Result<()> {
        let mut first = HashMap::<Box<[u8]>, usize>::new();
        for i in 0..items.len() {
            check(self.cancel)?;
            let item = &items[i];
            let result = self.reader.checked(item).and_then(|mut file| {
                self.charge(size as u64)?;
                file.read_exact(&mut self.left[..size])?;
                item.verify(&file)
            });
            if self.exhausted {
                break;
            }
            if result.is_err() {
                items[i].valid = false;
            } else {
                let bytes = &self.left[..size];
                if let Some(&j) = first.get(bytes) {
                    if items[j].group == 0 {
                        self.groups += 1;
                        items[j].group = self.groups;
                    }
                    items[i].group = items[j].group;
                } else {
                    first.insert(bytes.into(), i);
                }
            }
            self.screened_one()?;
        }
        Ok(())
    }

    fn partition(&mut self, items: &mut [Candidate], sample: bool) -> io::Result<()> {
        for item in items.iter_mut() {
            check(self.cancel)?;
            match self.digest(item, sample) {
                Ok(tag) => item.tag = tag,
                Err(_) if self.exhausted => return Ok(()),
                Err(_) => item.valid = false,
            }
            if sample {
                self.screened_one()?;
            }
        }
        items.sort_unstable_by_key(|x| (!x.valid, x.tag));
        for group in items.chunk_by_mut(|a, b| a.valid == b.valid && a.tag == b.tag) {
            if self.exhausted || !group[0].valid {
                break;
            }
            if group.len() < 2 {
                continue;
            }
            // Never start a pass that cannot finish even one comparison.
            // This also bounds work on huge, sparsely allocated files.
            let len = group[0].stamp.len;
            let full_hash = sample && group.len() > 2 && len > 3 * SAMPLE;
            let reads = if full_hash { group.len() as u64 + 2 } else { 2 };
            if len > self.remaining / reads {
                self.exhausted = true;
                break;
            }
            // Two survivors need only one byte comparison. For larger
            // buckets a streaming hash avoids pairwise comparisons even
            // when every file has identical header, middle and trailer.
            if full_hash {
                self.partition(group, false)?;
            } else {
                self.confirm(group)?;
            }
        }
        Ok(())
    }

    fn equal(
        &mut self, a: &mut (impl Read + Seek), b: &mut impl Read, len: u64,
    ) -> Result<bool, CompareFailure> {
        a.rewind().map_err(|_| CompareFailure::Left)?;
        let mut left = len;
        while left != 0 {
            let size = left.min(BLOCK as u64);
            self.charge(size * 2).map_err(CompareFailure::Work)?;
            let n = size as usize;
            a.read_exact(&mut self.left[..n]).map_err(|_| CompareFailure::Left)?;
            b.read_exact(&mut self.right[..n]).map_err(|_| CompareFailure::Right)?;
            if self.left[..n] != self.right[..n] {
                return Ok(false);
            }
            left -= size;
        }
        Ok(true)
    }

    fn confirm(&mut self, items: &mut [Candidate]) -> io::Result<()> {
        self.confirm_using(items, |work, a, b, len| work.equal(a, b, len))
    }

    fn confirm_using(
        &mut self, mut items: &mut [Candidate],
        mut equal: impl FnMut(&mut Self, &mut File, &mut File, u64) -> Result<bool, CompareFailure>,
    ) -> io::Result<()> {
        // Bound even adversarial full-hash collisions. A hash is never
        // evidence of equality: only a successful byte comparison is.
        let mut comparisons = items.len() * 4;
        while let Some((first, rest)) = items.split_first_mut() {
            check(self.cancel)?;
            if !first.valid || rest.is_empty() {
                items = rest;
                continue;
            }
            let Ok(mut a) = self.reader.checked(first) else {
                first.valid = false;
                items = rest;
                continue;
            };
            let mut matches = 0;
            for i in 0..rest.len() {
                check(self.cancel)?;
                let other = &mut rest[i];
                if !other.valid {
                    continue;
                }
                if comparisons == 0 {
                    self.exhausted = true;
                    return Ok(());
                }
                comparisons -= 1;
                let Ok(mut b) = self.reader.checked(other) else {
                    other.valid = false;
                    continue;
                };
                match equal(self, &mut a, &mut b, first.stamp.len) {
                    Err(CompareFailure::Work(error)) => {
                        if self.exhausted {
                            return Ok(());
                        }
                        return Err(error);
                    }
                    Err(CompareFailure::Left) => {
                        // A read failure need not alter metadata. Retire
                        // this failed anchor, not a healthy comparison peer.
                        // Earlier provisional matches stay in rest and may
                        // independently form their own group on the next pass.
                        first.valid = false;
                        break;
                    }
                    Err(CompareFailure::Right) => {
                        if first.verify(&a).is_err() {
                            first.valid = false;
                            break;
                        }
                        other.valid = false;
                    }
                    Ok(same) => {
                        if other.verify(&b).is_err() {
                            other.valid = false;
                        } else if same {
                            rest.swap(i, matches);
                            matches += 1;
                        }
                    }
                }
            }
            if first.verify(&a).is_err() || !first.valid {
                first.valid = false;
                items = rest;
                continue;
            }
            if matches > 0 {
                self.groups += 1;
                first.group = self.groups;
                for other in &mut rest[..matches] {
                    other.group = self.groups;
                }
            }
            items = &mut rest[matches..];
        }
        Ok(())
    }
}

/// Run both phases. Progress retains the original inventory (files, bytes)
/// semantics. For separate content progress, call [`inventory_files`] first.
pub fn analyze_files(
    root: &Path,
    relative: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> io::Result<FileAnalysis> {
    inventory_files(root, relative, cancel, progress)?.confirm_duplicates(cancel, |_, _| {})
}

/// In-memory inventory. Only names and metadata survive between phases;
/// no file or directory handles are retained.
pub struct FileInventory {
    root: PathBuf,
    files: Vec<Candidate>,
    report: FileAnalysis,
}

#[cfg(not(target_os = "android"))]
fn validate_root(root: &Path) -> io::Result<()> {
    for ancestor in root.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = ancestor.symlink_metadata()?;
        if linked(&meta) || !meta.is_dir() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

/// Inventory a directory below a caller-authorized root without hashing or
/// reading file contents. Empty relative path selects the root. Progress
/// reports cumulative file and byte counts. Cancellation returns `Interrupted`.
///
/// This is a live scan, not an atomic filesystem snapshot. Revalidate before
/// acting on results. Android uses descriptor-relative opens; host callers
/// must keep ancestor directories stable during each phase.
pub fn inventory_files(
    root: &Path,
    relative: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> io::Result<FileInventory> {
    check(cancel)?;
    if root.as_os_str().is_empty() || relative.as_os_str().len() > MAX_PATH_BYTES {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = std::path::absolute(root)?;
    let mut start = PathBuf::new();
    for part in relative.components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(name) => {
                #[cfg(windows)]
                if name.as_encoded_bytes().contains(&b':')
                    || name.to_string_lossy().ends_with(['.', ' '])
                {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                start.push(name);
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    if start.components().count() > MAX_DEPTH {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if protected(&root.join(&start)) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(not(target_os = "android"))]
    validate_root(&root)?;
    let mut report = FileAnalysis::default();
    let mut files = inventory(&root, &start, cancel, &mut progress, &mut report)?;
    check(cancel)?;
    progress(report.files, report.bytes);
    check(cancel)?;
    // Keep the original directory order within each size bucket without a
    // stable sort's temporary candidate array. Later passes can reuse `tag`.
    files.sort_unstable_by_key(|x| (Reverse(x.stamp.len), x.tag));
    let mut inventory = FileInventory {
        root,
        files,
        report,
    };
    inventory.refresh_paths(cancel)?;
    Ok(inventory)
}

impl FileInventory {
    /// Enumeration totals, directory usage and largest files, before duplicate detection.
    pub fn report(&self) -> &FileAnalysis {
        &self.report
    }

    /// Re-open reported names, not just handles: an atomic replacement leaves
    /// the old descriptor readable but invalidates the path result.
    fn refresh_paths(&mut self, cancel: &AtomicBool) -> io::Result<()> {
        let report = &mut self.report;
        let mut reader = Reader::new(&self.root);
        report.largest.clear();
        for item in &mut self.files {
            check(cancel)?;
            if item.valid && (item.group != 0 || report.largest.len() < SHOW) {
                item.valid = reader.checked(item).is_ok();
            }
            if !item.valid {
                report.skipped += 1;
            } else if report.largest.len() < SHOW {
                report
                    .largest
                    .push((item.path.to_path_buf(), item.stamp.len));
            }
        }
        self.files.retain(|x| x.valid);
        check(cancel)
    }

    /// Check only stored candidates, never enumerate directories again.
    /// Progress is (files screened, files in non-singleton size buckets),
    /// including skipped reads. Each candidate counts once, not once per
    /// hash or comparison. Completion is withheld until final revalidation;
    /// a work limit can stop progress early. No candidates yields (0, 0).
    pub fn confirm_duplicates(
        mut self,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> io::Result<FileAnalysis> {
        check(cancel)?;
        #[cfg(not(target_os = "android"))]
        validate_root(&self.root)?;
        let same_size = |a: &Candidate, b: &Candidate| a.stamp.len == b.stamp.len;
        let total = self
            .files
            .chunk_by(same_size)
            .filter(|group| group.len() > 1)
            .map(|group| group.len() as u64)
            .sum();
        progress(0, total);
        check(cancel)?;
        let mut exhausted = false;
        if total != 0 {
            let mut work = Work {
                reader: Reader::new(&self.root),
                cancel,
                progress: &mut progress,
                total,
                screened: 0,
                hash: RandomState::new(),
                remaining: MAX_READ,
                exhausted: false,
                groups: 0,
                left: vec![0; BLOCK],
                right: vec![0; BLOCK],
            };
            for group in self.files.chunk_by_mut(same_size) {
                check(cancel)?;
                if group.len() > 1 {
                    let size = group[0].stamp.len;
                    if size <= 3 * SAMPLE && size <= EXACT_BYTES / group.len() as u64 {
                        work.exact(group, size as usize)?;
                    } else {
                        work.partition(group, true)?;
                    }
                    if work.exhausted {
                        exhausted = true;
                        self.report.partial = true;
                        break;
                    }
                }
            }
        }
        self.refresh_paths(cancel)?;
        let Self {
            mut report,
            mut files,
            ..
        } = self;
        files.retain(|x| x.group != 0);
        files.sort_unstable_by_key(|x| x.group);
        let mut best = Vec::new();
        for group in files.chunk_by(|a, b| a.group == b.group) {
            check(cancel)?;
            if group.len() > 1 {
                let saved = group[0].stamp.len * (group.len() as u64 - 1);
                report.duplicate_bytes += saved;
                let pos = best.partition_point(|&(other, _)| other >= saved);
                if pos < SHOW {
                    best.insert(pos, (saved, group));
                    best.truncate(SHOW);
                }
            }
        }
        for (_, group) in best {
            report.duplicates.push(
                group
                    .iter()
                    .take(10)
                    .map(|x| x.path.to_path_buf())
                    .collect(),
            );
        }
        check(cancel)?;
        if total != 0 && !exhausted {
            progress(total, total);
            check(cancel)?;
        }
        Ok(report)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod compare_tests {
    use super::*;
    use std::io::Cursor;

    struct Faulty<R>(R);
    impl<R> Read for Faulty<R> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from_raw_os_error(5)) // Synthetic EIO, no failing device.
        }
    }
    impl<R: Seek> Seek for Faulty<R> {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> { self.0.seek(pos) }
    }

    fn work<'a>(root: &'a Path, cancel: &'a AtomicBool, progress: &'a mut dyn FnMut(u64,u64)) -> Work<'a> {
        Work {
            reader: Reader::new(root), cancel, progress,
            total: 3, screened: 0, hash: RandomState::new(),
            remaining: MAX_READ, exhausted: false, groups: 0,
            left: vec![0; BLOCK], right: vec![0; BLOCK],
        }
    }

    #[test]
    fn compare_distinguishes_io_side_and_work_limit() {
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};
        let mut work = work(Path::new(""), &cancel, &mut progress);
        let data = b"same";
        assert!(matches!(work.equal(&mut Faulty(Cursor::new(data)), &mut Cursor::new(data), 4), Err(CompareFailure::Left)));
        assert!(matches!(work.equal(&mut Cursor::new(data), &mut Faulty(Cursor::new(data)), 4), Err(CompareFailure::Right)));
        assert!(matches!(work.equal(&mut Cursor::new(data), &mut Cursor::new(data), 4), Ok(true)));
        assert!(matches!(work.equal(&mut Cursor::new(data), &mut Cursor::new(b"diff"), 4), Ok(false)));
        work.remaining = 7;
        assert!(matches!(work.equal(&mut Cursor::new(data), &mut Cursor::new(data), 4), Err(CompareFailure::Work(_))));
        assert!(work.exhausted);
        assert_eq!(work.remaining, 7);
        work.exhausted = false;
        cancel.store(true, Ordering::Relaxed);
        let error = work.equal(&mut Cursor::new(data), &mut Cursor::new(data), 4);
        assert!(matches!(error, Err(CompareFailure::Work(e)) if e.kind() == io::ErrorKind::Interrupted));
        assert!(!work.exhausted);
        assert_eq!(work.remaining, 7);
    }

    #[test]
    fn left_read_failure_preserves_healthy_peers_and_provisional_matches() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("lutinrs-compare-eio-{}", std::process::id()));
        fs::create_dir(&root)?;
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Clean(root.clone());
        for name in ["a", "b", "c"] {
            fs::write(root.join(name), b"same")?;
        }
        let candidates = || -> io::Result<Vec<Candidate>> {
            ["a", "b", "c"].into_iter().map(|name| {
                let path = Path::new(name).to_owned().into_boxed_path();
                let stamp = stamp(&File::open(root.join(name))?)?;
                Ok(Candidate { path, stamp, tag: 0, group: 0, valid: true })
            }).collect()
        };
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};
        for fail_left in [true, false] {
            let mut items = candidates()?;
            let mut work = work(&root, &cancel, &mut progress);
            let mut calls = 0;
            work.confirm_using(&mut items, |work, a, b, len| {
                calls += 1;
                // For a left-side failure, first a==b matches before a
                // fails while comparing with c. b and c must be regrouped.
                if fail_left && calls == 2 {
                    work.equal(&mut Faulty(a), b, len)
                } else if !fail_left && calls == 1 {
                    work.equal(a, &mut Faulty(b), len)
                } else {
                    work.equal(a, b, len)
                }
            })?;
            assert!(!work.exhausted);
            assert_eq!(work.groups, 1);
            let rejected = Path::new(if fail_left { "a" } else { "b" });
            for item in &items {
                if item.path.as_ref() == rejected {
                    assert!(!item.valid, "unreadable comparison side must retire: {:?}", item.path);
                    assert_eq!(item.group, 0);
                } else {
                    assert!(item.valid, "healthy peer must not retire: {:?}", item.path);
                    assert_eq!(item.group, 1);
                }
                // Every underlying synthetic file retains its original stamp:
                // EIO has no metadata-change signal to reveal the bad side.
                item.verify(&File::open(root.join(&item.path))?)?;
            }
            assert_eq!(calls, if fail_left { 3 } else { 2 });
        }
        // Cancel wins even if the next comparison also exceeds its budget;
        // neither case incorrectly labels either source as unreadable.
        for cancelled in [false, true] {
            let mut items = candidates()?;
            let mut work = work(&root, &cancel, &mut progress);
            work.remaining = 7;
            let outcome = work.confirm_using(&mut items, |work, a, b, len| {
                cancel.store(cancelled, Ordering::Relaxed);
                work.equal(a, b, len)
            });
            if cancelled {
                assert!(matches!(outcome, Err(e) if e.kind() == io::ErrorKind::Interrupted));
                assert!(!work.exhausted);
            } else {
                outcome?;
                assert!(work.exhausted);
            }
            assert_eq!(work.groups, 0);
            assert_eq!(work.remaining, 7);
            assert!(items.iter().all(|item| item.valid && item.group == 0));
            cancel.store(false, Ordering::Relaxed);
        }
        Ok(())
    }
}
