//! App-owned immutable data through kernel-enforced memfd seals.
use core::{
    ffi::{c_char, c_void},
    ptr::{self, NonNull},
};
use std::{
    ffi::CStr,
    fs::File,
    io::{self, Write},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

const MFD_CLOEXEC: u32 = 1;
const MFD_ALLOW_SEALING: u32 = 2;
const ADD_SEALS: i32 = 1033;
const GET_SEALS: i32 = 1034;
const PROT_READ: i32 = 1;
const MAP_SHARED: i32 = 1;
const IMMUTABLE_SEALS: i32 = 0x0f; // SEAL, SHRINK, GROW, WRITE; not just FUTURE_WRITE.

#[link(name = "c")]
unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, ...) -> i32;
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

type Create = unsafe extern "C" fn(*const c_char, u32) -> i32;

#[cfg(target_os = "android")]
fn memfd_api() -> Option<Create> {
    use std::sync::OnceLock;
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }
    static CREATE: OnceLock<Option<Create>> = OnceLock::new();
    *CREATE.get_or_init(|| {
        let flags = if cfg!(target_pointer_width = "64") {
            2
        } else {
            0
        };
        let handle = NonNull::new(unsafe { dlopen(c"libc.so".as_ptr(), flags) })?;
        let pointer = NonNull::new(unsafe { dlsym(handle.as_ptr(), c"memfd_create".as_ptr()) });
        if pointer.is_none() {
            unsafe { dlclose(handle.as_ptr()) };
        }
        // Keep the libc reference as long as the fixed public symbol can be called.
        pointer.map(|p| unsafe { core::mem::transmute::<*mut c_void, Create>(p.as_ptr()) })
    })
}

#[cfg(all(target_os = "linux", test))]
fn memfd_api() -> Option<Create> {
    #[link(name = "c")]
    unsafe extern "C" {
        fn memfd_create(name: *const c_char, flags: u32) -> i32;
    }
    Some(memfd_create)
}

fn size_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "sealed data size exceeds the caller limit",
    )
}
fn seal_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "descriptor does not carry full immutable content and size seals",
    )
}

/// An app-owned immutable data descriptor. The kernel rejects all shared
/// writes and length changes; this is stronger than future-map write denial.
pub struct SealedAppMemory {
    fd: OwnedFd,
    size: usize,
}

impl SealedAppMemory {
    /// Copy initialized app bytes once into a new anonymous file and apply
    /// all required seals before exposing it. This never maps writable code
    /// and does not substitute ASharedMemory when full seals are unavailable.
    pub fn from_bytes(name: &CStr, bytes: &[u8], maximum: usize) -> io::Result<Self> {
        if bytes.len() > maximum || bytes.len() > isize::MAX as usize {
            return Err(size_error());
        }
        let create = memfd_api().ok_or_else(|| {
            io::Error::new(io::ErrorKind::Unsupported, "memfd_create is not available")
        })?;
        let raw = unsafe { create(name.as_ptr(), MFD_CLOEXEC | MFD_ALLOW_SEALING) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: create success transfers the new file descriptor.
        let mut file = File::from(unsafe { OwnedFd::from_raw_fd(raw) });
        file.write_all(bytes)?;
        if unsafe { fcntl(file.as_raw_fd(), ADD_SEALS, IMMUTABLE_SEALS) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Self::from_owned_descriptor(file.into(), maximum)
    }

    /// Adopt a descriptor delivered by the app's own native handoff.
    /// The kernel's full seals are checked before the size is read and
    /// no source path or peer service is opened.
    pub fn from_owned_descriptor(fd: OwnedFd, maximum: usize) -> io::Result<Self> {
        let seals = unsafe { fcntl(fd.as_raw_fd(), GET_SEALS) };
        if seals < 0 {
            return Err(io::Error::last_os_error());
        }
        if seals & IMMUTABLE_SEALS != IMMUTABLE_SEALS {
            return Err(seal_error());
        }
        let file = File::from(fd);
        let meta = file.metadata()?;
        let size = usize::try_from(meta.len()).map_err(|_| size_error())?;
        if !meta.is_file() || size > maximum || size > isize::MAX as usize {
            return Err(size_error());
        }
        Ok(Self {
            fd: file.into(),
            size,
        })
    }

    pub fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    pub fn len(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// A checked read-only mapping with a borrowed native lifetime.
    pub fn map(&self) -> io::Result<SealedAppMemoryView<'_>> {
        if self.size == 0 {
            return Ok(SealedAppMemoryView {
                memory: self,
                pointer: None,
            });
        }
        let raw = unsafe {
            mmap(
                ptr::null_mut(),
                self.size,
                PROT_READ,
                MAP_SHARED,
                self.fd.as_raw_fd(),
                0,
            )
        };
        if raw as usize == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        let Some(pointer) = NonNull::new(raw.cast()) else {
            unsafe { munmap(raw, self.size) };
            return Err(io::Error::other("native read-only mapping is null"));
        };
        Ok(SealedAppMemoryView {
            memory: self,
            pointer: Some(pointer),
        })
    }
}

pub struct SealedAppMemoryView<'memory> {
    memory: &'memory SealedAppMemory,
    pointer: Option<NonNull<u8>>,
}
impl SealedAppMemoryView<'_> {
    pub fn bytes(&self) -> &[u8] {
        match self.pointer {
            // SAFETY: full kernel seals prevent any shared writer or shrink;
            // the read-only mapping is live and the returned view borrows it.
            Some(pointer) => unsafe {
                core::slice::from_raw_parts(pointer.as_ptr(), self.memory.size)
            },
            None => &[],
        }
    }
}
impl Drop for SealedAppMemoryView<'_> {
    fn drop(&mut self) {
        if let Some(pointer) = self.pointer {
            unsafe { munmap(pointer.as_ptr().cast(), self.memory.size) };
        }
    }
}

#[cfg(all(target_os = "linux", test))]
mod tests {
    use super::*;
    use std::os::unix::fs::FileExt;

    #[test]
    fn checks_immutability_after_independent_descriptor_adoption() {
        let source = SealedAppMemory::from_bytes(c"test", &[8, 3, 112], 3).unwrap();
        assert_eq!(source.map().unwrap().bytes(), [8, 3, 112]);
        let guard = File::from(source.as_fd().try_clone_to_owned().unwrap());
        assert!(guard.write_at(&[3], 0).is_err());
        assert!(guard.set_len(1).is_err());
        assert!(guard.set_len(4).is_err());
        let received = SealedAppMemory::from_owned_descriptor(guard.into(), 3).unwrap();
        drop(source);
        assert_eq!(received.map().unwrap().bytes(), [8, 3, 112]);
        let raw = unsafe { memfd_api().unwrap()(c"unsealed".as_ptr(), MFD_ALLOW_SEALING) };
        assert!(raw >= 0);
        let unsealed = unsafe { OwnedFd::from_raw_fd(raw) };
        assert!(SealedAppMemory::from_owned_descriptor(unsealed, 3).is_err());
        assert!(SealedAppMemory::from_bytes(c"over-budget", &[2], 0).is_err());
        let empty = SealedAppMemory::from_bytes(c"test-empty", &[], 0).unwrap();
        assert!(empty.is_empty() && empty.map().unwrap().bytes().is_empty());
    }
}
