//! App-allocated AHardwareBuffer ownership and CPU-write/GPU interop seam.
//! Does not import other apps' buffers, capture a screen or bypass policy.
mod channel;
pub use channel::{app_hardware_buffer_channel, AppHardwareBufferReceiver, AppHardwareBufferSender};
mod p010;
pub use p010::{P010HardwareBuffer, P010HardwareError, P010HardwareRead};

use super::{BufferLayout, LayoutError, SyncFence, PixelFormat, PixelRect, SyncFenceStatus};
use core::{
    ffi::c_void,
    marker::PhantomData,
    mem::MaybeUninit,
    ptr::{self, NonNull},
};
use std::{
    os::fd::{FromRawFd, OwnedFd},
    rc::Rc,
    sync::OnceLock,
};
#[repr(C)]
struct Buffer {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Description {
    width: u32,
    height: u32,
    layers: u32,
    format: u32,
    usage: u64,
    stride: u32,
    rfu0: u32,
    rfu1: u64,
}
const _: () = {
    assert!(core::mem::offset_of!(Description, usage) == 16);
    assert!(core::mem::offset_of!(Description, stride) == 24);
    assert!(core::mem::offset_of!(Description, rfu1) == 32);
    assert!(core::mem::size_of::<Description>() == 40);
};
#[link(name = "android")]
unsafe extern "C" {
    fn AHardwareBuffer_allocate(desc: *const Description, out: *mut *mut Buffer) -> i32;
    fn AHardwareBuffer_acquire(buffer: *mut Buffer);
    fn AHardwareBuffer_release(buffer: *mut Buffer);
    fn AHardwareBuffer_describe(buffer: *const Buffer, out: *mut Description);
    fn AHardwareBuffer_lock(
        buffer: *mut Buffer,
        usage: u64,
        fence: i32,
        rect: *const PixelRect,
        out: *mut *mut c_void,
    ) -> i32;
    fn AHardwareBuffer_unlock(buffer: *mut Buffer, fence: *mut i32) -> i32;
}
type LockAndGetInfo = unsafe extern "C" fn(
    *mut Buffer,
    u64,
    i32,
    *const PixelRect,
    *mut *mut c_void,
    *mut i32,
    *mut i32,
) -> i32;

fn lock_info_api() -> Option<LockAndGetInfo> {
    static API: OnceLock<Option<LockAndGetInfo>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(c"libandroid.so", c"AHardwareBuffer_lockAndGetInfo")
            // SAFETY: this fixed public API-29 symbol has the checked NDK ABI.
            .map(|symbol| unsafe {
                core::mem::transmute::<*mut c_void, LockAndGetInfo>(symbol.as_ptr())
            })
    })
}

type IsSupported = unsafe extern "C" fn(*const Description) -> i32;

fn is_supported_api() -> Option<IsSupported> {
    static API: OnceLock<Option<IsSupported>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(c"libandroid.so", c"AHardwareBuffer_isSupported")
            // SAFETY: fixed public API-29 symbol and exact checked descriptor ABI.
            .map(|symbol| unsafe {
                core::mem::transmute::<*mut c_void, IsSupported>(symbol.as_ptr())
            })
    })
}

/// Equality token for an app-owned native allocation, not a capability,
/// pixel-lock, producer generation, or disk-persistent key. Use only to
/// correlate resources in the lifetime of the owning app.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub struct HardwareBufferId(u64);

type GetId = unsafe extern "C" fn(*const Buffer, *mut u64) -> i32;

/// SAFETY: raw must point to a live native AHardwareBuffer for this call.
pub(super) unsafe fn allocation_id(
    raw: NonNull<c_void>,
) -> Result<Option<HardwareBufferId>, HardwareBufferError> {
    static API: OnceLock<Option<GetId>> = OnceLock::new();
    let get = API.get_or_init(|| {
        super::image_reader::lookup_optional(c"libandroid.so", c"AHardwareBuffer_getId")
            // SAFETY: public API-31 symbol with exact checked NDK prototype.
            .map(|symbol| unsafe { core::mem::transmute::<*mut c_void, GetId>(symbol.as_ptr()) })
    });
    let Some(get) = get else { return Ok(None) };
    let mut id = 0;
    // SAFETY: live buffer, writable u64 output; no access to buffer pixels.
    status("AHardwareBuffer_getId", unsafe { get(raw.as_ptr().cast(), &mut id) })?;
    Ok(Some(HardwareBufferId(id)))
}

const CPU_WRITE_OFTEN: u64 = 3 << 4;
const CPU_READ_OFTEN: u64 = 3;
const GPU_SAMPLED: u64 = 1 << 8;
const GPU_COLOR: u64 = 1 << 9;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareBufferUsage {
    CpuWrite,
    CpuReadWrite,
    GpuSampled,
    GpuRenderTarget,
    CpuReadWriteGpuSampled,
    CpuReadWriteGpuRenderTarget,
}
impl HardwareBufferUsage {
    fn raw(self) -> u64 {
        CPU_WRITE_OFTEN
            | match self {
                Self::CpuWrite => 0,
                Self::CpuReadWrite => CPU_READ_OFTEN,
                Self::GpuSampled => GPU_SAMPLED,
                Self::GpuRenderTarget => GPU_SAMPLED | GPU_COLOR,
                Self::CpuReadWriteGpuSampled => CPU_READ_OFTEN | GPU_SAMPLED,
                Self::CpuReadWriteGpuRenderTarget => CPU_READ_OFTEN | GPU_SAMPLED | GPU_COLOR,
            }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareAllocationSupport {
    ApiUnavailable,
    Unsupported,
    /// Supported by this implementation, without reserving or guaranteeing resources.
    Supported,
}

fn allocation_description(
    width: i32,
    height: i32,
    format: PixelFormat,
    usage: HardwareBufferUsage,
) -> Result<Description, HardwareBufferError> {
    BufferLayout::new(width, height, width, format)?;
    let format_raw = format.raw().ok_or(LayoutError::UnsupportedFormat)? as u32;
    Ok(Description {
        width: width as u32,
        height: height as u32,
        layers: 1,
        format: format_raw,
        usage: usage.raw(),
        stride: 0,
        rfu0: 0,
        rfu1: 0,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HardwareBufferError {
    InvalidGeometry,
    NullBuffer,
    Layout(LayoutError),
    Poisoned,
    LockOutstanding,
    InvalidRow,
    InvalidRegion,
    ReadUsageNotDeclared,
    UnexpectedMappedLayout,
    FenceQuery(Option<i32>),
    FenceStatus(SyncFenceStatus),
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for HardwareBufferError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidGeometry => f.write_str("Pass a width, height and layer count greater than zero that fit the chosen format"),
            Self::NullBuffer => f.write_str("Android returned a null HardwareBuffer; lower the size or usage flags and retry"),
            Self::Layout(error) => core::fmt::Display::fmt(error, f),
            Self::Poisoned => f.write_str("A previous lock or unlock on this buffer failed and left it unusable; drop it and allocate a new one"),
            Self::LockOutstanding => f.write_str("Drop the current CPU lock guard before locking this buffer again"),
            Self::InvalidRow => f.write_str("Pass a row index below the buffer height"),
            Self::InvalidRegion => f.write_str("Pass a lock region inside the buffer with positive width and height"),
            Self::ReadUsageNotDeclared => f.write_str("Allocate the buffer with CPU_READ usage before locking it for reading"),
            Self::UnexpectedMappedLayout => f.write_str("Android mapped the buffer with a layout this format does not allow; allocate a new buffer"),
            Self::FenceQuery(Some(code)) => write!(f, "Reading the buffer's sync fence failed (errno {code}); retry the lock"),
            Self::FenceQuery(None) => f.write_str("Reading the buffer's sync fence failed; retry the lock"),
            Self::FenceStatus(status) => write!(f, "The buffer's sync fence reported {status:?}; wait for the producer to finish and retry"),
            Self::Native { operation, code } => write!(f, "{operation} failed with status {code}; check the buffer's usage flags and size"),
        }
    }
}
impl std::error::Error for HardwareBufferError {}
impl From<LayoutError> for HardwareBufferError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}
fn check_acquire_fence(fence: &SyncFence) -> Result<bool, HardwareBufferError> {
    fence
        .status()
        .map_err(|error| HardwareBufferError::FenceQuery(error.raw_os_error()))?
        .cpu_acquire_ready()
        .map_err(HardwareBufferError::FenceStatus)
}

fn status(operation: &'static str, code: i32) -> Result<(), HardwareBufferError> {
    if code == 0 {
        Ok(())
    } else {
        Err(HardwareBufferError::Native { operation, code })
    }
}
/// Public descriptor reported for a Java-owned app allocation. A stride
/// value here describes pixels, not a promise of a CPU-mapped byte layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JavaHardwareBufferDescription {
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub raw_format: u32,
    pub usage: u64,
    pub stride_pixels: u32,
}

/// Independent native reference to an app-provided Java hardware buffer.
/// This owner exposes only metadata: it does not acquire pixel access,
/// assume initialization, or remap/import a potentially aliased buffer.
pub struct JavaHardwareBuffer {
    ptr: NonNull<Buffer>,
    _thread: PhantomData<Rc<()>>,
}
impl JavaHardwareBuffer {
    /// # Safety
    /// The borrowed source remains alive through AHardwareBuffer_acquire.
    pub(crate) unsafe fn from_borrowed(raw: NonNull<c_void>) -> Self {
        let ptr = raw.cast();
        // SAFETY: the caller keeps the original strong owner live here.
        unsafe { AHardwareBuffer_acquire(ptr.as_ptr()) };
        // SAFETY: the reference just acquired belongs to this owner now.
        unsafe { Self::from_acquired(raw) }
    }

    /// Adopt one already-acquired native reference.
    ///
    /// # Safety
    /// The caller transfers exactly one independently releasable
    /// AHardwareBuffer reference, and must not release it afterwards.
    pub(crate) unsafe fn from_acquired(raw: NonNull<c_void>) -> Self {
        Self { ptr: raw.cast(), _thread: PhantomData }
    }

    /// Compare this native owner with another owner of the same allocation.
    /// Returns None when the platform lacks the API-31 query.
    pub fn allocation_id(&self) -> Result<Option<HardwareBufferId>, HardwareBufferError> {
        // SAFETY: the independent native reference is held by self.
        unsafe { allocation_id(self.ptr.cast()) }
    }

    pub fn describe(&self) -> JavaHardwareBufferDescription {
        let mut out = MaybeUninit::<Description>::zeroed();
        // SAFETY: this independent owner keeps the referenced allocation
        // live, and Android fills the public descriptor without pixel access.
        unsafe { AHardwareBuffer_describe(self.ptr.as_ptr(), out.as_mut_ptr()) };
        let out = unsafe { out.assume_init() };
        JavaHardwareBufferDescription {
            width: out.width,
            height: out.height,
            layers: out.layers,
            raw_format: out.format,
            usage: out.usage,
            stride_pixels: out.stride,
        }
    }
}

impl Drop for JavaHardwareBuffer {
    fn drop(&mut self) {
        // SAFETY: exactly one independently acquired native reference.
        unsafe { AHardwareBuffer_release(self.ptr.as_ptr()) };
    }
}

/// Owned app allocation, single-layer CPU writable format. The raw handle
/// is the GPU interop seam; cross-API consumers must acquire their own
/// reference and synchronize externally. Non-Send controller.
pub struct HardwareBuffer {
    ptr: NonNull<Buffer>,
    layout: BufferLayout,
    usage: u64,
    poisoned: bool,
    cpu_locked: bool,
    _owner: PhantomData<Rc<()>>,
}
impl HardwareBuffer {
    /// Ask Android whether it can allocate this exact app-owned packed
    /// buffer description. The probe does not reserve resources
    /// or claim GPU import, format performance, or later success.
    pub fn allocation_support(
        width: i32,
        height: i32,
        format: PixelFormat,
        usage: HardwareBufferUsage,
    ) -> Result<HardwareAllocationSupport, HardwareBufferError> {
        // Share the exact checked request path with the real allocator.
        let descriptor = allocation_description(width, height, format, usage)?;
        let Some(check) = is_supported_api() else {
            return Ok(HardwareAllocationSupport::ApiUnavailable);
        };
        // SAFETY: a live, fully initialized exact NDK descriptor.
        match unsafe { check(&descriptor) } {
            0 => Ok(HardwareAllocationSupport::Unsupported),
            1 => Ok(HardwareAllocationSupport::Supported),
            code => Err(HardwareBufferError::Native {
                operation: "AHardwareBuffer_isSupported",
                code,
            }),
        }
    }

    pub fn allocate(
        width: i32,
        height: i32,
        format: PixelFormat,
        usage: HardwareBufferUsage,
    ) -> Result<Self, HardwareBufferError> {
        let desc = allocation_description(width, height, format, usage)?;
        let format_raw = desc.format;
        let usage = desc.usage;
        let mut ptr = ptr::null_mut();
        // SAFETY: initialized exact ABI descriptor, writable out pointer.
        status("AHardwareBuffer_allocate", unsafe {
            AHardwareBuffer_allocate(&desc, &mut ptr)
        })?;
        let ptr = NonNull::new(ptr).ok_or(HardwareBufferError::NullBuffer)?;
        struct Pending(Option<NonNull<Buffer>>);
        impl Drop for Pending {
            fn drop(&mut self) {
                if let Some(ptr) = self.0.take() {
                    unsafe { AHardwareBuffer_release(ptr.as_ptr()) }
                }
            }
        }
        let mut pending = Pending(Some(ptr));
        let mut actual = MaybeUninit::<Description>::uninit();
        // SAFETY: successful allocation and writable descriptor.
        unsafe { AHardwareBuffer_describe(ptr.as_ptr(), actual.as_mut_ptr()) };
        let actual = unsafe { actual.assume_init() };
        if actual.width != width as u32
            || actual.height != height as u32
            || actual.layers != 1
            || actual.format != format_raw
            || actual.usage & usage != usage
        {
            return Err(HardwareBufferError::InvalidGeometry);
        }
        let stride =
            i32::try_from(actual.stride).map_err(|_| HardwareBufferError::InvalidGeometry)?;
        let layout = BufferLayout::new(width, height, stride, format)?;
        pending.0.take();
        Ok(Self {
            ptr,
            layout,
            usage: actual.usage,
            poisoned: false,
            cpu_locked: false,
            _owner: PhantomData,
        })
    }
    pub fn layout(&self) -> BufferLayout {
        self.layout
    }
    #[cfg_attr(not(feature = "graphics"), allow(dead_code))]
    pub(super) fn gpu_importable(&self) -> bool {
        !self.poisoned && !self.cpu_locked && self.usage & GPU_SAMPLED != 0
    }
    /// Native identity of this allocation, independent of its
    /// JNI wrapper or dimensions. This makes no claim about pixel readiness.
    pub fn allocation_id(&self) -> Result<Option<HardwareBufferId>, HardwareBufferError> {
        // SAFETY: self owns its native reference until drop.
        unsafe { allocation_id(self.ptr.cast()) }
    }

    pub fn usage_flags(&self) -> u64 {
        self.usage
    }
    pub(crate) fn java_export_handle(&self) -> Option<NonNull<c_void>> {
        (!self.poisoned && !self.cpu_locked).then(|| self.ptr.cast())
    }

    /// Borrow the native allocation for explicit EGL/Vulkan interop.
    /// This does not transfer the owning reference or synchronize GPU access.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.ptr.cast()
    }
    /// Acquire an independent reference to the same allocation for native
    /// interop, preserving ownership. External users must not CPU-lock
    /// simultaneously with the original and must manage GPU fences.
    /// # Safety
    /// Caller coordinates all access to shared native memory and obeys
    /// CPU/GPU synchronization. No native CPU lock, including a forgotten
    /// guard, may be outstanding on this owner when retaining it.
    pub unsafe fn retain(&self) -> Self {
        unsafe { AHardwareBuffer_acquire(self.ptr.as_ptr()) };
        Self {
            ptr: self.ptr,
            layout: self.layout,
            usage: self.usage,
            poisoned: self.poisoned,
            cpu_locked: false, // A retained reference never owns this reference's CPU lock.
            _owner: PhantomData,
        }
    }
    /// Lock this app allocation for CPU reads without passing a fence to
    /// Android. This exposes only initialized visible bytes, never padding.
    ///
    /// # Safety
    /// All visible bytes of the packed image must be initialized, including
    /// unused X bytes when present. The caller must ensure all producer work
    /// completed and that no other CPU or GPU user accesses this buffer while
    /// locked.
    pub unsafe fn lock_read(&mut self) -> Result<HardwareRead<'_>, HardwareBufferError> {
        let bits = self.lock_cpu(CPU_READ_OFTEN)?;
        Ok(HardwareRead {
            owner: self,
            bits,
        })
    }

    /// Read only initialized visible bytes in an app-owned rectangle.
    /// The native mapping can cover the allocation; only this safe view
    /// is narrowed. No native work outside the rectangle is ruled out.
    ///
    /// # Safety
    /// All bytes inside the rectangle must be initialized, including any
    /// unused X bytes where present. Complete prior producer work and
    /// prevent any concurrent CPU or GPU use of the allocation while locked.
    pub unsafe fn lock_read_region(
        &mut self, region: PixelRect,
    ) -> Result<HardwareReadRegion<'_>, HardwareBufferError> {
        if !region.fits_in(self.layout.width(), self.layout.height()) {
            return Err(HardwareBufferError::InvalidRegion);
        }
        let bits = self.lock_cpu(CPU_READ_OFTEN)?;
        Ok(HardwareReadRegion { read: HardwareRead { owner: self, bits }, region })
    }

    /// Like lock_read, but require Android to independently report the
    /// CPU mapping's byte stride and pixel size. A missing symbol
    /// returns None, mapper errors are reported, and an inconsistent layout
    /// returns an error after unlocking. It never infers an unknown layout.
    ///
    /// # Safety
    /// Same initialized-content, synchronization and exclusive access
    /// requirements as lock_read.
    pub unsafe fn lock_read_verified_layout(
        &mut self,
    ) -> Result<Option<HardwareRead<'_>>, HardwareBufferError> {
        self.check_cpu_usage(CPU_READ_OFTEN)?;
        let Some(lock) = lock_info_api() else {
            return Ok(None);
        };
        let (mut bytes_per_pixel, mut bytes_per_stride) = (0, 0);
        let mut address = ptr::null_mut();
        // SAFETY: app-owned live buffer, validated usage and writable
        // output pointers. Caller guarantees CPU access is safe.
        status("AHardwareBuffer_lockAndGetInfo", unsafe {
            lock(
                self.ptr.as_ptr(),
                CPU_READ_OFTEN,
                -1,
                ptr::null(),
                &mut address,
                &mut bytes_per_pixel,
                &mut bytes_per_stride,
            )
        })?;
        self.cpu_locked = true;
        let bits = NonNull::new(address.cast::<u8>());
        if bits.is_none()
            || usize::try_from(bytes_per_pixel).ok() != self.layout.format().bytes_per_pixel()
            || usize::try_from(bytes_per_stride).ok() != Some(self.layout.stride_bytes())
        {
            // A successful native lock must be balanced, even on validation failure.
            unlock_cpu(self, false)?;
            return Err(HardwareBufferError::UnexpectedMappedLayout);
        }
        let bits = bits.ok_or(HardwareBufferError::NullBuffer)?;
        Ok(Some(HardwareRead {
            owner: self,
            bits,
        }))
    }

    /// Inspect the supplied sync-file without waiting. A pending fence
    /// yields None before any Android mapping call; failed or unknown
    /// status never reaches the lock. After a successful dependency check,
    /// the native lock can still have its own platform synchronization cost.
    ///
    /// # Safety
    /// The fence must cover every writer of this exact allocation and its
    /// successful completion must make every visible byte valid to read.
    /// No other CPU/GPU access may overlap the returned lock. This function
    /// cannot pair an arbitrary sync fd with a physical buffer.
    pub unsafe fn try_lock_read_after(
        &mut self,
        fence: &SyncFence,
    ) -> Result<Option<HardwareRead<'_>>, HardwareBufferError> {
        self.check_cpu_usage(CPU_READ_OFTEN)?;
        if !check_acquire_fence(fence)? {
            return Ok(None);
        }
        // SAFETY: fence was successful; caller establishes dependency
        // coverage, valid bytes, and exclusive use.
        unsafe { self.lock_read() }.map(Some)
    }

    /// Inspect an exact producer fence before a scoped rectangle read.
    /// A pending dependency returns None before the native mapping call.
    ///
    /// # Safety
    /// The caller pairs a fence with every producer of this exact allocation.
    /// Completion must initialize every byte of the selected visible region.
    /// No CPU/GPU use may overlap the native read lock.
    pub unsafe fn try_lock_read_region_after(
        &mut self, region: PixelRect, fence: &SyncFence,
    ) -> Result<Option<HardwareReadRegion<'_>>, HardwareBufferError> {
        if !region.fits_in(self.layout.width(), self.layout.height()) {
            return Err(HardwareBufferError::InvalidRegion);
        }
        self.check_cpu_usage(CPU_READ_OFTEN)?;
        if !check_acquire_fence(fence)? {
            return Ok(None);
        }
        // SAFETY: the caller establishes provenance, initialization, and exclusive access.
        unsafe { self.lock_read_region(region) }.map(Some)
    }

    fn check_cpu_usage(&self, usage: u64) -> Result<(), HardwareBufferError> {
        if self.poisoned {
            return Err(HardwareBufferError::Poisoned);
        }
        if self.cpu_locked {
            return Err(HardwareBufferError::LockOutstanding);
        }
        if usage == CPU_READ_OFTEN && self.usage & CPU_READ_OFTEN != CPU_READ_OFTEN {
            return Err(HardwareBufferError::ReadUsageNotDeclared);
        }
        Ok(())
    }

    /// CPU lock without an input fence. Caller must ensure prior GPU work
    /// on this allocation completed before calling. Only writable visible
    /// row bytes are exposed, as MaybeUninit to prevent undefined reads.
    /// # Safety
    /// Caller guarantees no other CPU/GPU user accesses the buffer while
    /// locked and all prior GPU/fence synchronization has completed.
    pub unsafe fn lock_write(&mut self) -> Result<HardwareWrite<'_>, HardwareBufferError> {
        let bits = self.lock_cpu(CPU_WRITE_OFTEN)?;
        Ok(HardwareWrite {
            owner: self,
            bits,
        })
    }

    /// Limit native CPU writes to a nonempty region of this app-owned buffer.
    /// All rows are relative to the region and padding remains inaccessible.
    ///
    /// # Safety
    /// The caller guarantees completed prior GPU use and exclusive access to
    /// the allocation during the lock, including outside the region.
    pub unsafe fn lock_write_region(
        &mut self, region: PixelRect,
    ) -> Result<HardwareWriteRegion<'_>, HardwareBufferError> {
        if !region.fits_in(self.layout.width(), self.layout.height()) {
            return Err(HardwareBufferError::InvalidRegion);
        }
        let bits = self.lock_cpu_region(CPU_WRITE_OFTEN, Some(&region))?;
        Ok(HardwareWriteRegion { write: HardwareWrite { owner: self, bits }, region })
    }

    /// Write a bounded region only when a GPU/CPU release fence has succeeded.
    /// A pending dependency returns None before entering the native lock.
    /// Region geometry is checked before the fence, and no fence is consumed.
    ///
    /// # Safety
    /// The fence must cover all previous accesses to this exact allocation,
    /// not just the region; all overlapping CPU/GPU access is prohibited.
    pub unsafe fn try_lock_write_region_after(
        &mut self, region: PixelRect, fence: &SyncFence,
    ) -> Result<Option<HardwareWriteRegion<'_>>, HardwareBufferError> {
        if !region.fits_in(self.layout.width(), self.layout.height()) {
            return Err(HardwareBufferError::InvalidRegion);
        }
        self.check_cpu_usage(CPU_WRITE_OFTEN)?;
        if !check_acquire_fence(fence)? {
            return Ok(None);
        }
        // SAFETY: caller guarantees exact fence provenance and whole-buffer exclusivity.
        unsafe { self.lock_write_region(region) }.map(Some)
    }

    /// Try to enter an app-owned CPU write only after an explicit
    /// successful release fence. A pending dependency returns None
    /// before AHardwareBuffer_lock; an errored/unknown fence is rejected.
    /// The ordinary native lock can still have its own platform cost.
    ///
    /// # Safety
    /// The fence must cover every earlier reader and writer of this exact
    /// allocation. No CPU or GPU access may overlap the returned write.
    /// This method cannot prove that a sync-file belongs to this buffer.
    pub unsafe fn try_lock_write_after(
        &mut self,
        fence: &SyncFence,
    ) -> Result<Option<HardwareWrite<'_>>, HardwareBufferError> {
        self.check_cpu_usage(CPU_WRITE_OFTEN)?;
        if !check_acquire_fence(fence)? {
            return Ok(None);
        }
        // SAFETY: caller establishes exclusive access and coverage of
        // all earlier uses; we checked exact native fence success.
        unsafe { self.lock_write() }.map(Some)
    }

    // Used only from checked public lock entry points with exclusive access.
    fn lock_cpu(&mut self, usage: u64) -> Result<NonNull<u8>, HardwareBufferError> {
        self.lock_cpu_region(usage, None)
    }

    fn lock_cpu_region(
        &mut self, usage: u64, region: Option<&PixelRect>,
    ) -> Result<NonNull<u8>, HardwareBufferError> {
        self.check_cpu_usage(usage)?;
        let mut address = ptr::null_mut();
        let rect = region.map_or(ptr::null(), |region| region as *const PixelRect);
        status("AHardwareBuffer_lock", unsafe {
            AHardwareBuffer_lock(self.ptr.as_ptr(), usage, -1, rect, &mut address)
        })?;
        self.cpu_locked = true;
        let Some(bits) = NonNull::new(address.cast::<u8>()) else {
            unlock_cpu(self, false)?;
            return Err(HardwareBufferError::NullBuffer);
        };
        Ok(bits)
    }
}
impl Drop for HardwareBuffer {
    fn drop(&mut self) {
        // An intentionally forgotten guard leaves a tracked native lock;
        // reclaim it here before releasing this native reference.
        let _ = unlock_cpu(self, false);
        // SAFETY: this owner holds one acquired native reference.
        unsafe { AHardwareBuffer_release(self.ptr.as_ptr()) }
    }
}
/// Visible packed rows borrowed from a read-only native CPU lock.
pub struct HardwareRead<'buffer> {
    owner: &'buffer mut HardwareBuffer,
    bits: NonNull<u8>,
}
impl HardwareRead<'_> {
    pub fn layout(&self) -> BufferLayout {
        self.owner.layout
    }
    pub fn row(&self, row: usize) -> Option<&[u8]> {
        let range = self.owner.layout.visible_row(row)?;
        // SAFETY: first lock validated the native geometry. Borrow only the
        // initialized visible bytes under this live read lock, not padding.
        Some(unsafe {
            core::slice::from_raw_parts(self.bits.as_ptr().add(range.start), range.len())
        })
    }
    pub fn unlock_sync(self) -> Result<(), HardwareBufferError> {
        unlock_cpu(self.owner, false).map(|_| ())
    }
}
impl Drop for HardwareRead<'_> {
    fn drop(&mut self) {
        let _ = unlock_cpu(self.owner, false);
    }
}

/// Visible initialized rows of one app-owned rectangle. No full-buffer
/// read view is exposed by this guard.
pub struct HardwareReadRegion<'buffer> {
    read: HardwareRead<'buffer>,
    region: PixelRect,
}
impl HardwareReadRegion<'_> {
    pub fn region(&self) -> PixelRect {
        self.region
    }

    pub fn row(&self, row: usize) -> Option<&[u8]> {
        let range = self.read.owner.layout.visible_region_row(self.region, row)?;
        // SAFETY: the caller initializes the selected visible rectangle;
        // checked geometry limits each slice to this live native mapping.
        Some(unsafe {
            core::slice::from_raw_parts(self.read.bits.as_ptr().add(range.start), range.len())
        })
    }

    /// Copy only visible ROI bytes into an existing, optionally padded destination.
    /// A short destination is rejected before any byte is changed.
    pub fn copy_to_strided(
        &self, output: &mut [u8], stride: usize,
    ) -> Result<(), HardwareBufferError> {
        let row_bytes = self.row(0).ok_or(HardwareBufferError::InvalidRegion)?.len();
        let rows = self.region.y().len();
        let required = super::surface_layout::required_strided_span(row_bytes, rows, stride)?;
        if output.len() < required {
            return Err(LayoutError::InvalidDataLength.into());
        }
        if stride == row_bytes {
            let layout = self.read.owner.layout;
            if let Some(range) = layout.contiguous_visible_region(self.region)
                .filter(|range| range.len() == required)
            {
                // SAFETY: the same locked ROI initialization contract as row().
                // Each visible row covers the whole native stride, checked
                // first/last bounds are contiguous, and no row padding or
                // pixels outside this rectangle enter the aggregate slice.
                let visible = unsafe {
                    core::slice::from_raw_parts(self.read.bits.as_ptr().add(range.start), range.len())
                };
                output[..required].copy_from_slice(visible);
                return Ok(());
            }
        }
        for y in 0..rows {
            let row = self.row(y).ok_or(HardwareBufferError::InvalidRow)?;
            let start = y * stride;
            output[start..start + row_bytes].copy_from_slice(row);
        }
        Ok(())
    }

    pub fn unlock_sync(self) -> Result<(), HardwareBufferError> {
        self.read.unlock_sync()
    }
}

fn unlock_cpu(
    owner: &mut HardwareBuffer,
    with_fence: bool,
) -> Result<Option<OwnedFd>, HardwareBufferError> {
    if !core::mem::replace(&mut owner.cpu_locked, false) {
        return Ok(None);
    }
    let mut fd = -1;
    let out = if with_fence { &mut fd } else { ptr::null_mut() };
    // SAFETY: exactly one balanced native lock; returned fd ownership is
    // transferred by Android only on success.
    let code = unsafe { AHardwareBuffer_unlock(owner.ptr.as_ptr(), out) };
    if code != 0 {
        owner.poisoned = true;
        return Err(HardwareBufferError::Native {
            operation: "AHardwareBuffer_unlock",
            code,
        });
    }
    if fd >= 0 {
        Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) }))
    } else {
        Ok(None)
    }
}

pub struct HardwareWrite<'buffer> {
    owner: &'buffer mut HardwareBuffer,
    bits: NonNull<u8>,
}
impl HardwareWrite<'_> {
    pub fn layout(&self) -> BufferLayout {
        self.owner.layout
    }
    pub fn row_mut(&mut self, row: usize) -> Option<&mut [MaybeUninit<u8>]> {
        let range = self.owner.layout.visible_row(row)?;
        // SAFETY: locked single-layer packed format, validated stride and
        // visible row; caller guarantees exclusive CPU/GPU access.
        Some(unsafe {
            core::slice::from_raw_parts_mut(self.bits.as_ptr().add(range.start).cast(), range.len())
        })
    }
    // Internal users receive only a checked addressable span for a synchronous
    // native CPU writer. It need not have been initialized and is never promoted
    // to a read view here.
    pub(super) fn native_write_bytes(&mut self, length: usize) -> Option<&mut [MaybeUninit<u8>]> {
        if !self.owner.cpu_locked || length > self.owner.layout.total_bytes() {
            return None;
        }
        // SAFETY: exclusive live CPU lock on single-layer packed storage.
        Some(unsafe { core::slice::from_raw_parts_mut(self.bits.as_ptr().cast(), length) })
    }

    pub fn write_row(&mut self, row: usize, source: &[u8]) -> Result<(), HardwareBufferError> {
        let output = self.row_mut(row).ok_or(HardwareBufferError::InvalidRow)?;
        if output.len() != source.len() {
            return Err(HardwareBufferError::InvalidRow);
        }
        unsafe {
            ptr::copy_nonoverlapping(
                source.as_ptr(),
                output.as_mut_ptr().cast::<u8>(),
                source.len(),
            )
        };
        Ok(())
    }
    /// Copy a packed frame without touching undefined native row padding.
    pub fn write_packed(&mut self, data: &[u8]) -> Result<(), HardwareBufferError> {
        // SAFETY: caller owns exclusive CPU/GPU access for this locked buffer.
        unsafe { super::surface_layout::copy_packed_visible(self.owner.layout, self.bits, data) }?;
        Ok(())
    }
    /// Complete CPU work synchronously. Blocking on the owner's thread,
    /// not a render/audio callback.
    pub fn unlock_sync(mut self) -> Result<(), HardwareBufferError> {
        self.unlock(false).map(|_| ())
    }
    /// Return an owned platform sync fd if work has not completed. The
    /// caller must wait or pass this fence into its GPU sync integration
    /// before any subsequent access. None means completion already.
    pub fn unlock_fence(mut self) -> Result<Option<OwnedFd>, HardwareBufferError> {
        self.unlock(true)
    }
    /// Return a typed sync fence for this CPU write when Android needs
    /// asynchronous completion. None means the native unlock completed.
    pub fn unlock_sync_fence(self) -> Result<Option<super::SyncFence>, HardwareBufferError> {
        self.unlock_fence()
            .map(|fd| fd.map(super::SyncFence::from_native_owned))
    }

    fn unlock(&mut self, with_fence: bool) -> Result<Option<OwnedFd>, HardwareBufferError> {
        unlock_cpu(self.owner, with_fence)
    }
}
impl Drop for HardwareWrite<'_> {
    fn drop(&mut self) {
        let _ = self.unlock(false);
    }
}

/// A native CPU write lock that cannot expose bytes outside its requested region.
pub struct HardwareWriteRegion<'buffer> {
    write: HardwareWrite<'buffer>,
    region: PixelRect,
}

impl HardwareWriteRegion<'_> {
    pub fn region(&self) -> PixelRect {
        self.region
    }

    pub fn row_mut(&mut self, row: usize) -> Option<&mut [MaybeUninit<u8>]> {
        let range = self.write.owner.layout.visible_region_row(self.region, row)?;
        // SAFETY: NDK returns the allocation's base address. The checked
        // visible region row stays in the rectangle and the exclusive lock.
        Some(unsafe {
            core::slice::from_raw_parts_mut(self.write.bits.as_ptr().add(range.start).cast(), range.len())
        })
    }

    /// Copy visible bytes from region-relative rows with a byte stride.
    /// Validate the entire source extent before touching the buffer. Padding
    /// is never copied; the final row need not include trailing padding.
    pub fn write_strided(&mut self, source: &[u8], source_stride: usize) -> Result<(), HardwareBufferError> {
        let layout = self.write.owner.layout;
        // The same checked tile copier already serves the native window.
        // It validates the entire source and target before writing, skips
        // repeated row geometry checks and coalesces a tight full-width tile.
        // SAFETY: this live write guard owns exclusive access to the exact
        // region; the helper writes only that rectangle and no native padding.
        unsafe {
            super::surface_layout::copy_redraw_tile(
                layout, self.write.bits, self.region, source, source_stride,
            )
        }.map_err(|error| match error {
            LayoutError::InvalidDimensions => HardwareBufferError::InvalidRegion,
            other => other.into(),
        })
    }

    pub fn unlock_sync(self) -> Result<(), HardwareBufferError> {
        self.write.unlock_sync()
    }

    pub fn unlock_sync_fence(self) -> Result<Option<SyncFence>, HardwareBufferError> {
        self.write.unlock_sync_fence()
    }
}
