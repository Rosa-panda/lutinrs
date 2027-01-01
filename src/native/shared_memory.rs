//! App-owned anonymous shared memory through the public NDK ABI.
//! Ownership, mapping and protection are explicit; no arbitrary process
//! memory access or executable mappings.
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    mem::MaybeUninit,
    ptr::{self, NonNull},
};
use std::{
    ffi::CStr,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    rc::Rc,
};
#[link(name = "android")]
unsafe extern "C" {
    fn ASharedMemory_create(name: *const c_char, size: usize) -> i32;
    fn ASharedMemory_getSize(fd: i32) -> usize;
    fn ASharedMemory_setProt(fd: i32, prot: i32) -> i32;
}
#[link(name = "c")]
unsafe extern "C" {
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: isize,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
    fn read(fd: i32, out: *mut c_void, len: usize) -> isize;
}
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SharedMemoryError {
    InvalidSize,
    InvalidRange,
    ReadOnly,
    Native {
        operation: &'static str,
        errno: Option<i32>,
    },
}
impl core::fmt::Display for SharedMemoryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidSize => f.write_str("Pass a shared memory size greater than zero"),
            Self::InvalidRange => f.write_str("Pass an offset and length inside the shared memory region"),
            Self::ReadOnly => f.write_str("This shared memory was opened read-only; write through a writable mapping instead"),
            Self::Native { operation, errno: Some(code) } => write!(f, "{operation} failed (errno {code}); close unused fds or lower the size and retry"),
            Self::Native { operation, errno: None } => write!(f, "{operation} failed; close unused fds or lower the size and retry"),
        }
    }
}
impl std::error::Error for SharedMemoryError {}
fn os_error(op: &'static str) -> SharedMemoryError {
    SharedMemoryError::Native {
        operation: op,
        errno: std::io::Error::last_os_error().raw_os_error(),
    }
}

/// An app-owned shared region, anonymous to the filesystem. Descriptor
/// ownership remains in Rust; the app decides any IPC export and policy.
pub struct SharedMemory {
    fd: OwnedFd,
    size: usize,
    writable: bool,
}
impl SharedMemory {
    /// Allocate exactly the requested region using the Android NDK. The
    /// optional debug name need not be a file path. No external imports.
    pub fn create(name: &CStr, size: usize) -> Result<Self, SharedMemoryError> {
        if size == 0 || size > isize::MAX as usize {
            return Err(SharedMemoryError::InvalidSize);
        }
        let raw = unsafe { ASharedMemory_create(name.as_ptr(), size) };
        if raw < 0 {
            return Err(os_error("ASharedMemory_create"));
        }
        // SAFETY: successful create transfers new descriptor ownership.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let actual = unsafe { ASharedMemory_getSize(fd.as_raw_fd()) };
        if actual != size {
            return Err(SharedMemoryError::InvalidSize);
        }
        Ok(Self {
            fd,
            size: actual,
            writable: true,
        })
    }
    pub fn size(&self) -> usize {
        self.size
    }
    /// Borrow fd for an app-owned native integration. The borrower cannot
    /// take or close its ownership. External sharing/mapping must synchronize.
    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
    /// Drop write permissions for all subsequent mappings. Android does
    /// not revoke an already existing foreign write mapping: caller must
    /// coordinate any previously exported descriptor.
    pub fn restrict_read_only(&mut self) -> Result<(), SharedMemoryError> {
        if !self.writable {
            return Ok(());
        }
        if unsafe { ASharedMemory_setProt(self.fd.as_raw_fd(), PROT_READ) } != 0 {
            return Err(os_error("ASharedMemory_setProt"));
        }
        self.writable = false;
        Ok(())
    }
    /// Map for app-owned CPU writing. Not executable. The exclusive Rust
    /// borrow controls mappings through this object; external copies must
    /// obey the same synchronization contract.
    /// # Safety
    /// no other CPU/GPU or process may read/write unsynchronized while
    /// the mapping is used; caller manages any descriptor export.
    pub unsafe fn map_mut(&mut self) -> Result<SharedMapping<'_>, SharedMemoryError> {
        if !self.writable {
            return Err(SharedMemoryError::ReadOnly);
        }
        unsafe { self.map(PROT_READ | PROT_WRITE, true) }
    }
    /// Map read-only. Caller must ensure writes are complete and no
    /// external writer races native reads.
    /// # Safety
    /// contents being read must be initialized and synchronized by owner.
    pub unsafe fn map_read(&self) -> Result<SharedMapping<'_>, SharedMemoryError> {
        unsafe { self.map(PROT_READ, false) }
    }
    unsafe fn map(
        &self,
        prot: i32,
        writable: bool,
    ) -> Result<SharedMapping<'_>, SharedMemoryError> {
        // SAFETY: own descriptor and checked size, fixed MAP_SHARED, no
        // MAP_FIXED, executable permission, or arbitrary address.
        let raw = unsafe {
            mmap(
                ptr::null_mut(),
                self.size,
                prot,
                MAP_SHARED,
                self.fd.as_raw_fd(),
                0,
            )
        };
        if raw as usize == usize::MAX {
            return Err(os_error("mmap"));
        }
        let Some(ptr) = NonNull::new(raw.cast::<u8>()) else {
            unsafe { munmap(raw, self.size) };
            return Err(SharedMemoryError::InvalidRange);
        };
        Ok(SharedMapping {
            ptr: Some(ptr),
            size: self.size,
            writable,
            _owner: PhantomData,
            _thread: PhantomData,
        })
    }
}
/// Owned Rust duplicate of an app-supplied Java SharedMemory descriptor.
/// Rust exposes only read mapping, not a raw FD or changes to the original
/// memory's protection. This does not assert that foreign writers stopped.
pub struct JavaSharedMemory(SharedMemory);

impl JavaSharedMemory {
    pub(crate) fn from_native_duplicate(
        temporary: OwnedFd, max_bytes: usize,
    ) -> Result<Self, SharedMemoryError> {
        // Native returned an independently owned descriptor, which can be
        // temporarily non-CLOEXEC. Replace it with Rust's CLOEXEC dup before
        // publishing the owner; temporary closes on every path.
        let fd = temporary.try_clone().map_err(|error| SharedMemoryError::Native {
            operation: "clone shared descriptor with close-on-exec",
            errno: error.raw_os_error(),
        })?;
        drop(temporary);
        let actual = unsafe { ASharedMemory_getSize(fd.as_raw_fd()) };
        if actual == 0 || actual > max_bytes || actual > isize::MAX as usize {
            return Err(SharedMemoryError::InvalidSize);
        }
        Ok(Self(SharedMemory { fd, size: actual, writable: false }))
    }

    pub fn size(&self) -> usize {
        self.0.size()
    }

    /// Map the same allocation with read-only protection.
    ///
    /// # Safety
    /// No unsynchronized writer may access the borrowed bytes through any
    /// other Java, native or process mapping. The caller must ensure region
    /// contents are initialized before reading with SharedMapping::bytes.
    pub unsafe fn map_read(&self) -> Result<SharedMapping<'_>, SharedMemoryError> {
        // SAFETY: caller explicitly upholds shared-memory synchronization.
        unsafe { self.0.map_read() }
    }
}

/// Scoped mmap region; unmaps independently of fd ownership. App-defined
/// synchronization is explicit rather than implicitly promising data races
/// cannot occur through a separately exported fd.
pub struct SharedMapping<'memory> {
    ptr: Option<NonNull<u8>>,
    size: usize,
    writable: bool,
    _owner: PhantomData<&'memory SharedMemory>,
    _thread: PhantomData<Rc<()>>,
}
impl SharedMapping<'_> {
    pub fn size(&self) -> usize {
        self.size
    }
    fn range(&self, offset: usize, len: usize) -> Result<NonNull<u8>, SharedMemoryError> {
        if offset > self.size || len > self.size - offset {
            return Err(SharedMemoryError::InvalidRange);
        }
        let ptr = self.ptr.ok_or(SharedMemoryError::InvalidRange)?;
        // SAFETY: within mapping or one-past for zero-length.
        Ok(unsafe { NonNull::new_unchecked(ptr.as_ptr().add(offset)) })
    }
    /// Direct checked write using initialized app bytes.
    pub fn write_at(&mut self, offset: usize, bytes: &[u8]) -> Result<(), SharedMemoryError> {
        if !self.writable {
            return Err(SharedMemoryError::ReadOnly);
        }
        let ptr = self.range(offset, bytes.len())?;
        // SAFETY: checked destination, map_mut caller guarantees no
        // unsynchronized aliases. Source is a Rust shared slice.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.as_ptr(), bytes.len()) };
        Ok(())
    }
    /// Read-only borrow of initialized shared bytes.
    /// # Safety
    /// caller guarantees this byte range initialized and no concurrent
    /// writers outside this Rust borrow's synchronization scope.
    pub unsafe fn bytes(&self, offset: usize, len: usize) -> Result<&[u8], SharedMemoryError> {
        let ptr = self.range(offset, len)?;
        Ok(unsafe { core::slice::from_raw_parts(ptr.as_ptr(), len) })
    }
    /// Writable region without claiming the previous bytes were initialized.
    /// Safety of external synchronization established by map_mut.
    pub fn writable_region(
        &mut self,
        offset: usize,
        len: usize,
    ) -> Result<&mut [MaybeUninit<u8>], SharedMemoryError> {
        if !self.writable {
            return Err(SharedMemoryError::ReadOnly);
        }
        let ptr = self.range(offset, len)?;
        Ok(unsafe { core::slice::from_raw_parts_mut(ptr.as_ptr().cast(), len) })
    }
    pub fn close(mut self) -> Result<(), SharedMemoryError> {
        self.unmap()
    }
    fn unmap(&mut self) -> Result<(), SharedMemoryError> {
        let Some(ptr) = self.ptr else {
            return Ok(());
        };
        if unsafe { munmap(ptr.as_ptr().cast(), self.size) } != 0 {
            return Err(os_error("munmap"));
        }
        self.ptr = None;
        Ok(())
    }
}
impl Drop for SharedMapping<'_> {
    fn drop(&mut self) {
        let _ = self.unmap();
    }
}

/// A private native region with one initialized prefix and no writer or
/// descriptor exposed. Readers can borrow that prefix without a buffer copy.
pub struct SharedSnapshot {
    memory: SharedMemory,
    len: usize,
}

/// Append-only access to the temporary writable mapping of a snapshot.
pub struct SharedSnapshotWriter<'mapping, 'memory> {
    mapping: &'mapping mut SharedMapping<'memory>,
    len: usize,
    /// Bytes the next generic `append_read` offers (and must zero).
    read_offer: usize,
}

/// Largest span a generic reader is offered and zeroed per call.
const MAX_READ_OFFER: usize = 16 * 1024;
/// Smallest span after short reads.
const MIN_READ_OFFER: usize = 512;

/// Adapt the next generic-read offer to what the source actually returns:
/// a read that fills its offer doubles it (up to 16 KiB); a short read
/// shrinks it to twice the returned count (at least 512 bytes). Small
/// socket-sized reads then stop clearing 16 KiB on every call.
fn next_read_offer(current: usize, offered: usize, count: usize) -> usize {
    if count >= offered {
        if offered >= current { (current * 2).min(MAX_READ_OFFER) } else { current }
    } else {
        count.saturating_mul(2).clamp(MIN_READ_OFFER, MAX_READ_OFFER)
    }
}

/// Owns a read-only mapping of an initialized snapshot prefix.
pub struct SharedSnapshotRead<'memory> {
    mapping: SharedMapping<'memory>,
    len: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SharedSnapshotError<E> {
    Native(SharedMemoryError),
    Generate(E),
}
impl<E: core::fmt::Display> core::fmt::Display for SharedSnapshotError<E> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Native(error) => write!(f, "shared snapshot: {error}"),
            Self::Generate(error) => write!(f, "shared snapshot generator: {error}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SharedSnapshotError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Native(error) => error,
            Self::Generate(error) => error,
        })
    }
}

impl SharedSnapshot {
    /// Build a bounded snapshot. Unmap the only writable view before asking
    /// Android to restrict future maps to read-only. A generator error, panic,
    /// unmap failure or protection failure cannot publish a partial snapshot.
    pub fn try_generate<E>(
        name: &CStr,
        capacity: usize,
        generate: impl FnOnce(&mut SharedSnapshotWriter<'_, '_>) -> Result<(), E>,
    ) -> Result<Self, SharedSnapshotError<E>> {
        let mut memory =
            SharedMemory::create(name, capacity).map_err(SharedSnapshotError::Native)?;
        // SAFETY: freshly created storage, its FD is never handed out, and
        // generation owns the only writable mapping.
        let mut mapping = unsafe { memory.map_mut() }.map_err(SharedSnapshotError::Native)?;
        let mut writer = SharedSnapshotWriter {
            mapping: &mut mapping,
            len: 0,
            read_offer: MAX_READ_OFFER,
        };
        generate(&mut writer).map_err(SharedSnapshotError::Generate)?;
        let len = writer.len;
        mapping.close().map_err(SharedSnapshotError::Native)?;
        memory
            .restrict_read_only()
            .map_err(SharedSnapshotError::Native)?;
        Ok(Self { memory, len })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Map the snapshot on the calling thread without copying its bytes.
    pub fn read(&self) -> Result<SharedSnapshotRead<'_>, SharedMemoryError> {
        // SAFETY: prefix initialized by successful append operations; no
        // writable mappings survive construction and the FD remains private.
        let mapping = unsafe { self.memory.map_read()? };
        Ok(SharedSnapshotRead {
            mapping,
            len: self.len,
        })
    }
}

impl SharedSnapshotWriter<'_, '_> {
    pub fn remaining(&self) -> usize {
        self.mapping.size() - self.len
    }

    /// Append all bytes or leave the initialized prefix unchanged.
    pub fn append(&mut self, bytes: &[u8]) -> Result<(), SharedMemoryError> {
        self.mapping.write_at(self.len, bytes)?;
        self.len += bytes.len();
        Ok(())
    }

    /// Read once directly into the final snapshot mapping, without an
    /// intermediate buffer. At most 16 KiB is offered and zeroed per
    /// generic read (the first call offers the full 16 KiB, capped by
    /// `max_bytes`). After a short read the next offer shrinks to twice
    /// the returned count, but not below 512 bytes, and doubles again
    /// whenever a read fills it, so small reads do not each clear 16 KiB.
    /// A short read appends only its returned prefix. A source
    /// error or invalid byte count does not advance the snapshot prefix
    /// or undo side effects on the source.
    ///
    /// Zero bytes requested is a no-op. An oversized span fails before
    /// reading. This call does not retry or change the source's blocking
    /// mode; use a worker for a potentially blocking reader.
    pub fn append_read<R: io::Read + ?Sized>(
        &mut self,
        source: &mut R,
        max_bytes: usize,
    ) -> io::Result<usize> {
        if max_bytes == 0 {
            return Ok(0);
        }
        if max_bytes > self.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "requested read exceeds the shared snapshot capacity",
            ));
        }
        // A generic Read may inspect unfilled output before writing.
        // Bound clearing independently of the caller's remaining capacity.
        let offered = max_bytes.min(self.read_offer);
        let span = self.mapping.writable_region(self.len, offered).map_err(io::Error::other)?;
        let bytes = span.as_mut_ptr().cast::<u8>();
        // SAFETY: span is the bounded exclusive writable suffix of our
        // private mapping. Zero it even after earlier failed attempts,
        // since a safe Read implementation can inspect any offered byte.
        let bytes = unsafe {
            ptr::write_bytes(bytes, 0, offered);
            core::slice::from_raw_parts_mut(bytes, offered)
        };
        let count = source.read(bytes)?;
        let published = self.publish_read_count(count, offered)?;
        self.read_offer = next_read_offer(self.read_offer, offered, count);
        Ok(published)
    }

    /// Read once from an app-supplied descriptor directly into its final
    /// mapping. The kernel initializes exactly its returned byte count,
    /// so no pre-zeroing or intermediate buffer is needed. This uses the
    /// descriptor's current position and blocking mode, propagates source
    /// errors, and does not retry EINTR. A zero request makes no syscall.
    pub fn append_fd_read(&mut self, source: BorrowedFd<'_>, max_bytes: usize) -> io::Result<usize> {
        if max_bytes == 0 {
            return Ok(0);
        }
        if max_bytes > self.remaining() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "requested read exceeds the shared snapshot capacity"));
        }
        let span = self.mapping.writable_region(self.len, max_bytes).map_err(io::Error::other)?;
        // SAFETY: live descriptor and a bounded exclusive writable span.
        // POSIX read writes the output; it does not inspect its prior bytes.
        let count = unsafe { read(source.as_raw_fd(), span.as_mut_ptr().cast(), max_bytes) };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        self.publish_read_count(count as usize, max_bytes)
    }

    fn publish_read_count(&mut self, count: usize, offered: usize) -> io::Result<usize> {
        if count > offered {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "reader returned more bytes than the shared snapshot offered",
            ));
        }
        self.len += count;
        Ok(count)
    }
}

impl SharedSnapshotRead<'_> {
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: every byte in the prefix was written before sealing; no
        // caller can reopen a writable view or retain a mapping past this guard.
        unsafe { self.mapping.bytes(0, self.len) }.expect("validated immutable shared prefix")
    }
}
