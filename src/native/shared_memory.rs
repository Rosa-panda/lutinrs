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
}
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        write!(f, "{self:?}")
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
