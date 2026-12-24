//! App-owned immutable data through kernel-enforced memfd seals.
use super::NativePageSize;
use core::{
    ffi::{c_char, c_void},
    ptr::{self, NonNull},
};
use std::{
    ffi::CStr,
    fs::File,
    io::{self, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
        unix::fs::PermissionsExt,
    },
};

const MFD_CLOEXEC: u32 = 1;
// Since Linux 6.3 this explicitly chooses non-executable, sealable memfd.
const MFD_NOEXEC_SEAL: u32 = 8;
// Linux memfd includes the six-byte memfd: prefix in its name limit.
const MAX_MEMFD_NAME_BYTES: usize = 249;
const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;
const ADD_SEALS: i32 = 1033;
const GET_SEALS: i32 = 1034;
const GET_DESCRIPTOR_FLAGS: i32 = 1;
const CLOSE_ON_EXEC: i32 = 1;
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;
const MAP_PRIVATE: i32 = 2;
const MADV_DONTNEED: i32 = 4;
// Linux UAPI, available on kernels supporting MADV_POPULATE_READ.
const MADV_POPULATE_READ: i32 = 22;
const NOEXEC_SEAL: i32 = 0x20;
const IMMUTABLE_SEALS: i32 = 0x0f; // SEAL, SHRINK, GROW, WRITE; not just FUTURE_WRITE.
const REQUIRED_SEALS: i32 = IMMUTABLE_SEALS | NOEXEC_SEAL;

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
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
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
        "descriptor does not carry immutable content, size and non-executable mode seals",
    )
}

/// Result of probing the complete, strict sealed-memory creation path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealedMemorySupport {
    Available,
    /// The runtime libc does not expose the necessary entry point.
    LibcUnavailable,
    /// The syscall or its required non-executable creation flags are unavailable.
    KernelUnavailable { errno: i32 },
}

fn unavailable_create_errno(error: &io::Error) -> Option<i32> {
    // Only used at creation, for a checked name and fixed strict flags.
    error.raw_os_error().filter(|errno| matches!(*errno, EINVAL | ENOSYS))
}

fn classify_probe_create_error(error: io::Error) -> io::Result<SealedMemorySupport> {
    unavailable_create_errno(&error)
        .map(|errno| SealedMemorySupport::KernelUnavailable { errno })
        .ok_or(error)
}

#[derive(Debug)]
struct StrictMemfdUnavailable(io::Error);

impl core::fmt::Display for StrictMemfdUnavailable {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "strict non-executable memfd is unavailable: {}", self.0)
    }
}

impl std::error::Error for StrictMemfdUnavailable {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// Failure before publishing an immutable generated region.
#[derive(Debug)]
pub enum SealedMemoryGenerationError<E> {
    Generate(E),
    LengthOutOfBounds,
    Native(io::Error),
}

impl<E: core::fmt::Display> core::fmt::Display for SealedMemoryGenerationError<E> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Generate(error) => write!(f, "sealed data generator: {error}"),
            Self::LengthOutOfBounds => f.write_str("sealed data length exceeds staging capacity"),
            Self::Native(error) => write!(f, "native sealed data: {error}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SealedMemoryGenerationError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Generate(error) => Some(error),
            Self::Native(error) => Some(error),
            Self::LengthOutOfBounds => None,
        }
    }
}
impl<E> From<io::Error> for SealedMemoryGenerationError<E> {
    fn from(error: io::Error) -> Self {
        Self::Native(error)
    }
}

fn private_file(name: &CStr) -> io::Result<File> {
    private_file_with(memfd_api(), name)
}

fn private_file_with(create: Option<Create>, name: &CStr) -> io::Result<File> {
    if name.to_bytes().len() > MAX_MEMFD_NAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "memfd name exceeds 249 bytes"));
    }
    let create = create.ok_or_else(|| {
        io::Error::new(io::ErrorKind::Unsupported, "memfd_create is not available")
    })?;
    create_private_file(create, name).map_err(|error| {
        if unavailable_create_errno(&error).is_some() {
            io::Error::new(io::ErrorKind::Unsupported, StrictMemfdUnavailable(error))
        } else {
            error
        }
    })
}

fn probe_support_with(create: Option<Create>) -> io::Result<SealedMemorySupport> {
    let Some(create) = create else {
        return Ok(SealedMemorySupport::LibcUnavailable);
    };
    let file = match create_private_file(create, c"lutinrs-seal-capability") {
        Ok(file) => file,
        Err(error) => return classify_probe_create_error(error),
    };
    let _probe = publish_file(file, 0)?;
    Ok(SealedMemorySupport::Available)
}

fn create_private_file(create: Create, name: &CStr) -> io::Result<File> {
    let raw = unsafe { create(name.as_ptr(), MFD_CLOEXEC | MFD_NOEXEC_SEAL) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: success transfers a new descriptor not yet exposed to any peer.
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(raw) }))
}

fn publish_file(file: File, maximum: usize) -> io::Result<SealedAppMemory> {
    if unsafe { fcntl(file.as_raw_fd(), ADD_SEALS, IMMUTABLE_SEALS) } < 0 {
        return Err(io::Error::last_os_error());
    }
    SealedAppMemory::from_owned_descriptor(file.into(), maximum)
}

struct WritableStaging<'file> {
    _file: &'file mut File,
    pointer: Option<NonNull<u8>>,
    size: usize,
}
impl<'file> WritableStaging<'file> {
    fn map(file: &'file mut File, size: usize) -> io::Result<Self> {
        if size == 0 {
            return Ok(Self {
                _file: file,
                pointer: None,
                size,
            });
        }
        let raw = unsafe {
            mmap(
                ptr::null_mut(),
                size,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if raw as usize == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        let Some(pointer) = NonNull::new(raw.cast()) else {
            unsafe { munmap(raw, size) };
            return Err(io::Error::other("native staging mapping is null"));
        };
        Ok(Self {
            _file: file,
            pointer: Some(pointer),
            size,
        })
    }

    fn bytes(&mut self) -> &mut [u8] {
        match self.pointer {
            // SAFETY: zero-filled fresh file mapped for its checked size. The
            // only descriptor remains private and the exclusive borrow controls the view.
            Some(pointer) => unsafe {
                core::slice::from_raw_parts_mut(pointer.as_ptr(), self.size)
            },
            None => &mut [],
        }
    }

    fn unmap(&mut self) -> io::Result<()> {
        if let Some(pointer) = self.pointer {
            if unsafe { munmap(pointer.as_ptr().cast(), self.size) } != 0 {
                return Err(io::Error::last_os_error());
            }
            self.pointer = None;
        }
        Ok(())
    }
}

impl Drop for WritableStaging<'_> {
    fn drop(&mut self) {
        let _ = self.unmap();
    }
}

/// An app-owned immutable data descriptor. The kernel rejects all shared
/// writes and length changes; this is stronger than future-map write denial.
pub struct SealedAppMemory {
    fd: OwnedFd,
    size: usize,
}

impl SealedAppMemory {
    /// Check this runtime's strict capability using an empty private descriptor.
    /// The same flags, publication and receiver checks apply as for actual data.
    /// Permission denials, resource failures and seal verification errors remain
    /// errors. Never retries with weaker flags or overrides platform policy.
    pub fn probe_support() -> io::Result<SealedMemorySupport> {
        probe_support_with(memfd_api())
    }

    /// Copy initialized app bytes once into a new anonymous file and apply
    /// all required seals before exposing it. This never maps writable code
    /// and does not substitute ASharedMemory when full seals are unavailable.
    /// Unsupported means the strict creation entry point or flags were
    /// unavailable. Policy and resource errors remain separate.
    pub fn from_bytes(name: &CStr, bytes: &[u8], maximum: usize) -> io::Result<Self> {
        if bytes.len() > maximum || bytes.len() > isize::MAX as usize {
            return Err(size_error());
        }
        let mut file = private_file(name)?;
        file.write_all(bytes)?;
        publish_file(file, maximum)
    }

    /// Write directly into fresh, private, zero-initialized mapped pages.
    /// Only the returned prefix is kept. The writable map is released and
    /// the file truncated before full seals are applied; on any error or
    /// unwinding, nothing is published.
    pub fn try_generate<E>(
        name: &CStr,
        capacity: usize,
        generate: impl FnOnce(&mut [u8]) -> Result<usize, E>,
    ) -> Result<Self, SealedMemoryGenerationError<E>> {
        if capacity > isize::MAX as usize {
            return Err(SealedMemoryGenerationError::LengthOutOfBounds);
        }
        let mut file = private_file(name)?;
        file.set_len(capacity as u64)?;
        let used = {
            let mut map = WritableStaging::map(&mut file, capacity)?;
            let used = generate(map.bytes()).map_err(SealedMemoryGenerationError::Generate)?;
            if used > capacity {
                return Err(SealedMemoryGenerationError::LengthOutOfBounds);
            }
            map.unmap()?;
            used
        };
        file.set_len(used as u64)?;
        Ok(publish_file(file, capacity)?)
    }

    /// Adopt a descriptor delivered by the app's own native handoff.
    /// The kernel's full seals are checked before the size is read and
    /// no source path or peer service is opened. An inherited-on-exec
    /// descriptor is rejected rather than retroactively changing flags.
    pub fn from_owned_descriptor(fd: OwnedFd, maximum: usize) -> io::Result<Self> {
        let flags = unsafe { fcntl(fd.as_raw_fd(), GET_DESCRIPTOR_FLAGS) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        if flags & CLOSE_ON_EXEC == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sealed data handoff requires a close-on-exec descriptor",
            ));
        }
        let seals = unsafe { fcntl(fd.as_raw_fd(), GET_SEALS) };
        if seals < 0 {
            return Err(io::Error::last_os_error());
        }
        if seals & REQUIRED_SEALS != REQUIRED_SEALS {
            return Err(seal_error());
        }
        let file = File::from(fd);
        let meta = file.metadata()?;
        let size = usize::try_from(meta.len()).map_err(|_| size_error())?;
        if meta.permissions().mode() & 0o111 != 0 {
            return Err(seal_error());
        }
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
        self.map_range(0, self.size)
    }

    /// Map only the pages covering a checked byte range. Unaligned offsets
    /// are supported without hard-coding the Android kernel page size.
    pub fn map_range(&self, offset: usize, length: usize) -> io::Result<SealedAppMemoryView<'_>> {
        if offset > self.size || length > self.size - offset {
            return Err(size_error());
        }
        if length == 0 {
            return Ok(SealedAppMemoryView {
                _memory: self,
                pointer: None,
                mapping_size: 0,
                prefix: 0,
                size: 0,
            });
        }
        let page = NativePageSize::current()?;
        let prefix = page.offset_in_page(offset);
        // Caller range is already contained by the sealed valid file size.
        let mapping_size = prefix.checked_add(length).ok_or_else(size_error)?;
        let mapping_offset = isize::try_from(offset - prefix).map_err(|_| size_error())?;
        // The read scope must not request shared-write eligibility.
        let raw = unsafe {
            mmap(
                ptr::null_mut(),
                mapping_size,
                PROT_READ,
                MAP_PRIVATE,
                self.fd.as_raw_fd(),
                mapping_offset,
            )
        };
        if raw as usize == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        let Some(pointer) = NonNull::new(raw.cast()) else {
            unsafe { munmap(raw, mapping_size) };
            return Err(io::Error::other("native read-only mapping is null"));
        };
        Ok(SealedAppMemoryView {
            _memory: self,
            pointer: Some(pointer),
            mapping_size,
            prefix,
            size: length,
        })
    }
}

pub struct SealedAppMemoryView<'memory> {
    _memory: &'memory SealedAppMemory,
    pointer: Option<NonNull<u8>>,
    mapping_size: usize,
    prefix: usize,
    size: usize,
}
impl SealedAppMemoryView<'_> {
    /// Advise the Linux kernel that this immutable mapping need not stay
    /// resident. This affects only our mapped address range; it neither
    /// discards the sealed file contents nor promises reclaimed RAM.
    /// The next read may fault the same immutable bytes back into the map.
    /// Requires an exclusive view so no byte slice from it is borrowed.
    pub fn advise_pages_not_needed(&mut self) -> io::Result<()> {
        self.advise(MADV_DONTNEED)
    }

    /// Populate readable page tables for this bounded immutable mapping.
    ///
    /// This is synchronous; use a worker or a non-latency-sensitive phase,
    /// and map only the bytes the app expects to read. Pages are not pinned,
    /// and an error may leave part of the range populated. Native errors
    /// are preserved, including EINVAL if the kernel lacks this operation.
    /// Empty views are a no-op; the backing bytes and view bounds do not change.
    pub fn prefault_readable(&self) -> io::Result<()> {
        self.advise(MADV_POPULATE_READ)
    }

    fn advise(&self, kind: i32) -> io::Result<()> {
        let Some(mapping) = self.pointer else {
            // Empty windows were never mapped.
            return Ok(());
        };
        // SAFETY: mmap returned the page-aligned origin of this private,
        // sealed read-only mapping. Its exact length covers the entire view.
        // Only the two private, byte-preserving advice constants above are
        // supplied; neither changes permissions or unmaps this address.
        if unsafe { madvise(mapping.as_ptr().cast(), self.mapping_size, kind) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub fn bytes(&self) -> &[u8] {
        match self.pointer {
            // SAFETY: full kernel seals prevent shared writes or shrink,
            // and the requested subrange is contained by the live map.
            Some(pointer) => unsafe {
                core::slice::from_raw_parts(pointer.as_ptr().add(self.prefix), self.size)
            },
            None => &[],
        }
    }
}
impl Drop for SealedAppMemoryView<'_> {
    fn drop(&mut self) {
        if let Some(pointer) = self.pointer {
            unsafe { munmap(pointer.as_ptr().cast(), self.mapping_size) };
        }
    }
}

#[cfg(all(target_os = "linux", test))]
mod tests {
    use super::*;
    use std::os::unix::fs::FileExt;

    fn strict_memfd_for_host_fixture() -> bool {
        match SealedAppMemory::probe_support().expect("strict memfd probe returned an unexpected policy or native error") {
            SealedMemorySupport::Available => true,
            unavailable => {
                assert_ne!(
                    std::env::var_os("LUTINRS_REQUIRE_STRICT_MEMFD_FIXTURES").as_deref(),
                    Some(std::ffi::OsStr::new("1")),
                    "strict memfd fixtures are required on this runner: {unavailable:?}"
                );
                eprintln!("strict memfd fixture unavailable on test host: {unavailable:?}");
                false
            }
        }
    }

    #[test]
    fn advice_on_unaligned_two_page_view_preserves_sealed_bytes_and_other_views() {
        if !strict_memfd_for_host_fixture() { return; }
        let page = NativePageSize::current().unwrap().bytes();
        let data = SealedAppMemory::try_generate(c"page-advice", page + 16, |bytes| {
            bytes[page - 2..page + 3].copy_from_slice(b"cache");
            Ok::<_, io::Error>(page + 8)
        })
        .unwrap();
        let mut view = data.map_range(page - 2, 5).unwrap();
        let peer = data.map_range(page, 3).unwrap();
        assert_eq!(view.bytes(), b"cache");
        assert_eq!(peer.bytes(), b"che");
        for _ in 0..3 {
            view.advise_pages_not_needed().unwrap();
            assert_eq!(view.bytes(), b"cache");
            assert_eq!(peer.bytes(), b"che");
        }
        data.map_range(data.len(), 0).unwrap().advise_pages_not_needed().unwrap();
    }

    #[test]
    fn prefaults_a_window_spanning_two_pages_without_changing_view_bounds() {
        if !strict_memfd_for_host_fixture() { return; }
        let page = NativePageSize::current().unwrap().bytes();
        let data = SealedAppMemory::try_generate(c"prefault", page + 3, |bytes| {
            bytes[page - 2..page + 3].copy_from_slice(b"pages");
            Ok::<_, io::Error>(page + 3)
        })
        .unwrap();
        let mut view = data.map_range(page - 2, 5).unwrap();
        let sibling = data.map_range(page + 1, 2).unwrap();
        view.advise_pages_not_needed().unwrap();
        view.prefault_readable().unwrap();
        let bytes = view.bytes();
        // Read prefaulting does not invalidate an existing immutable byte view.
        view.prefault_readable().unwrap();
        assert_eq!(bytes, b"pages");
        assert_eq!(sibling.bytes(), b"es");
        data.map_range(data.len(), 0).unwrap().prefault_readable().unwrap();
    }

    #[test]
    fn maps_exact_ranges_on_both_sides_of_the_native_page_boundary() {
        if !strict_memfd_for_host_fixture() { return; }
        let page = NativePageSize::current().unwrap().bytes();
        let data = SealedAppMemory::try_generate(c"page-boundary", page + 5, |bytes| {
            bytes[page - 1..page + 3].copy_from_slice(b"wide");
            Ok::<_, io::Error>(page + 3)
        })
        .unwrap();
        assert_eq!(data.map_range(page - 1, 4).unwrap().bytes(), b"wide");
        assert_eq!(data.map_range(page + 1, 2).unwrap().bytes(), b"de");
        assert!(data.map_range(data.len(), 0).unwrap().bytes().is_empty());
        assert!(data.map_range(data.len(), 1).is_err());
        assert!(data.map_range(usize::MAX, usize::MAX).is_err());
    }

    #[test]
    fn generates_into_new_pages_and_seals_only_the_declared_prefix() {
        if !strict_memfd_for_host_fixture() { return; }
        let generated = SealedAppMemory::try_generate(c"generated", 16, |bytes| {
            assert_eq!(bytes, [0; 16]);
            bytes[..3].copy_from_slice(b"abc");
            bytes[8] = 125;
            Ok::<_, io::Error>(3)
        })
        .unwrap();
        assert_eq!(generated.map().unwrap().bytes(), b"abc");
        assert_eq!(
            File::from(generated.as_fd().try_clone_to_owned().unwrap())
                .metadata()
                .unwrap()
                .len(),
            3
        );
        assert!(matches!(
            SealedAppMemory::try_generate(c"abort", 16, |_| Err::<usize, _>("cancelled")),
            Err(SealedMemoryGenerationError::Generate("cancelled")),
        ));
        assert!(matches!(
            SealedAppMemory::try_generate(c"oversize", 4, |_| Ok::<_, io::Error>(5)),
            Err(SealedMemoryGenerationError::LengthOutOfBounds),
        ));
        let empty = SealedAppMemory::try_generate(c"empty", 0, |bytes| {
            assert!(bytes.is_empty());
            Ok::<_, io::Error>(0)
        })
        .unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn distinguishes_inheritable_even_when_the_content_is_fully_sealed() {
        if !strict_memfd_for_host_fixture() { return; }
        let create = memfd_api().unwrap();
        let raw = unsafe { create(c"inheritable-test".as_ptr(), MFD_NOEXEC_SEAL) };
        assert!(raw >= 0);
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        assert_eq!(
            unsafe { fcntl(fd.as_raw_fd(), ADD_SEALS, IMMUTABLE_SEALS) },
            0
        );
        assert_eq!(
            unsafe { fcntl(fd.as_raw_fd(), GET_SEALS) } & IMMUTABLE_SEALS,
            IMMUTABLE_SEALS
        );
        let owned_cloexec = fd.as_fd().try_clone_to_owned().unwrap();
        assert!(SealedAppMemory::from_owned_descriptor(fd, 0).is_err());
        assert!(SealedAppMemory::from_owned_descriptor(owned_cloexec, 0)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn probe_only_classifies_unsupported_creation_errnos() {
        for errno in [EINVAL, ENOSYS] {
            assert_eq!(
                classify_probe_create_error(io::Error::from_raw_os_error(errno)).unwrap(),
                SealedMemorySupport::KernelUnavailable { errno }
            );
        }
        // EPERM, ENOMEM, EACCES, EMFILE: policy and resource failures stay errors.
        for errno in [1, 12, 13, 24] {
            assert_eq!(
                classify_probe_create_error(io::Error::from_raw_os_error(errno))
                    .unwrap_err()
                    .raw_os_error(),
                Some(errno)
            );
        }
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn library_probe_and_strict_create_refuse_an_unavailable_kernel_without_fallback() {
        #[link(name = "c")]
        unsafe extern "C" {
            fn __errno_location() -> *mut i32;
        }
        unsafe extern "C" fn reject_flags(_: *const c_char, flags: u32) -> i32 {
            // SAFETY: testing this thread's libc errno. Mismatched/weakened
            // flags deliberately return a different error.
            unsafe {
                __errno_location().write(if flags == (MFD_CLOEXEC | MFD_NOEXEC_SEAL) { EINVAL } else { 1 });
            }
            -1
        }
        unsafe extern "C" fn reject_policy(_: *const c_char, _: u32) -> i32 {
            unsafe { __errno_location().write(1) };
            -1
        }
        assert_eq!(probe_support_with(None).unwrap(), SealedMemorySupport::LibcUnavailable);
        assert_eq!(private_file_with(None, c"fixture").unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(
            probe_support_with(Some(reject_flags)).unwrap(),
            SealedMemorySupport::KernelUnavailable { errno: EINVAL },
        );
        let error = private_file_with(Some(reject_flags), c"fixture").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert_eq!(
            error.get_ref().and_then(|e| e.downcast_ref::<StrictMemfdUnavailable>())
                .and_then(|e| e.0.raw_os_error()),
            Some(EINVAL),
        );
        assert_eq!(probe_support_with(Some(reject_policy)).unwrap_err().raw_os_error(), Some(1));
        assert_eq!(private_file_with(Some(reject_policy), c"fixture").unwrap_err().raw_os_error(), Some(1));
        let oversize = std::ffi::CString::new(vec![b'x'; MAX_MEMFD_NAME_BYTES + 1]).unwrap();
        assert_eq!(private_file_with(Some(reject_policy), &oversize).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn checks_immutability_after_independent_descriptor_adoption() {
        if !strict_memfd_for_host_fixture() { return; }
        let source = SealedAppMemory::from_bytes(c"test", &[8, 3, 112], 3).unwrap();
        assert_eq!(source.map().unwrap().bytes(), [8, 3, 112]);
        let flags = unsafe { fcntl(source.as_fd().as_raw_fd(), GET_SEALS) };
        assert_eq!(flags & NOEXEC_SEAL, NOEXEC_SEAL);
        let meta = File::from(source.as_fd().try_clone_to_owned().unwrap())
            .metadata()
            .unwrap();
        assert_eq!(meta.permissions().mode() & 0o111, 0);
        let guard = File::from(source.as_fd().try_clone_to_owned().unwrap());
        assert!(guard.write_at(&[3], 0).is_err());
        assert!(guard.set_len(1).is_err());
        assert!(guard.set_len(4).is_err());
        let received = SealedAppMemory::from_owned_descriptor(guard.into(), 3).unwrap();
        drop(source);
        assert_eq!(received.map().unwrap().bytes(), [8, 3, 112]);
        let raw =
            unsafe { memfd_api().unwrap()(c"unsealed".as_ptr(), MFD_NOEXEC_SEAL | MFD_CLOEXEC) };
        assert!(raw >= 0);
        let unsealed = unsafe { OwnedFd::from_raw_fd(raw) };
        assert!(SealedAppMemory::from_owned_descriptor(unsealed, 3).is_err());
        assert!(SealedAppMemory::from_bytes(c"over-budget", &[2], 0).is_err());
        let empty = SealedAppMemory::from_bytes(c"test-empty", &[], 0).unwrap();
        assert!(empty.is_empty() && empty.map().unwrap().bytes().is_empty());
    }
}
