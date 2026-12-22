//! App-allocated AHardwareBuffer ownership and CPU-write/GPU interop seam.
//! Does not import other apps' buffers, capture a screen or bypass policy.
use super::{BufferLayout, LayoutError, PixelFormat};
use core::{
    ffi::c_void,
    marker::PhantomData,
    mem::MaybeUninit,
    ptr::{self, NonNull},
};
use std::{
    os::fd::{FromRawFd, OwnedFd},
    rc::Rc,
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
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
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
        rect: *const Rect,
        out: *mut *mut c_void,
    ) -> i32;
    fn AHardwareBuffer_unlock(buffer: *mut Buffer, fence: *mut i32) -> i32;
}
const CPU_WRITE_OFTEN: u64 = 3 << 4;
const GPU_SAMPLED: u64 = 1 << 8;
const GPU_COLOR: u64 = 1 << 9;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareBufferUsage {
    CpuWrite,
    GpuSampled,
    GpuRenderTarget,
}
impl HardwareBufferUsage {
    fn raw(self) -> u64 {
        CPU_WRITE_OFTEN
            | match self {
                Self::CpuWrite => 0,
                Self::GpuSampled => GPU_SAMPLED,
                Self::GpuRenderTarget => GPU_SAMPLED | GPU_COLOR,
            }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareBufferError {
    InvalidGeometry,
    NullBuffer,
    Layout(LayoutError),
    Poisoned,
    InvalidRow,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for HardwareBufferError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for HardwareBufferError {}
impl From<LayoutError> for HardwareBufferError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}
fn status(operation: &'static str, code: i32) -> Result<(), HardwareBufferError> {
    if code == 0 {
        Ok(())
    } else {
        Err(HardwareBufferError::Native { operation, code })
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
    _owner: PhantomData<Rc<()>>,
}
impl HardwareBuffer {
    pub fn allocate(
        width: i32,
        height: i32,
        format: PixelFormat,
        usage: HardwareBufferUsage,
    ) -> Result<Self, HardwareBufferError> {
        // Validate minimum image size and known packed CPU format before allocator.
        BufferLayout::new(width, height, width, format)?;
        let format_raw = format.raw().ok_or(LayoutError::UnsupportedFormat)? as u32;
        let usage = usage.raw();
        let desc = Description {
            width: width as u32,
            height: height as u32,
            layers: 1,
            format: format_raw,
            usage,
            stride: 0,
            rfu0: 0,
            rfu1: 0,
        };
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
            _owner: PhantomData,
        })
    }
    pub fn layout(&self) -> BufferLayout {
        self.layout
    }
    pub(super) fn gpu_importable(&self) -> bool {
        !self.poisoned && self.usage & GPU_SAMPLED != 0
    }
    pub fn usage_flags(&self) -> u64 {
        self.usage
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
    /// CPU/GPU synchronization; no external producer may race a CPU write.
    pub unsafe fn retain(&self) -> Self {
        unsafe { AHardwareBuffer_acquire(self.ptr.as_ptr()) };
        Self {
            ptr: self.ptr,
            layout: self.layout,
            usage: self.usage,
            poisoned: self.poisoned,
            _owner: PhantomData,
        }
    }
    /// CPU lock without an input fence. Caller must ensure prior GPU work
    /// on this allocation completed before calling. Only writable visible
    /// row bytes are exposed, as MaybeUninit to prevent undefined reads.
    /// # Safety
    /// Caller guarantees no other CPU/GPU user accesses the buffer while
    /// locked and all prior GPU/fence synchronization has completed.
    pub unsafe fn lock_write(&mut self) -> Result<HardwareWrite<'_>, HardwareBufferError> {
        if self.poisoned {
            return Err(HardwareBufferError::Poisoned);
        }
        let mut address = ptr::null_mut();
        status("AHardwareBuffer_lock", unsafe {
            AHardwareBuffer_lock(
                self.ptr.as_ptr(),
                CPU_WRITE_OFTEN,
                -1,
                ptr::null(),
                &mut address,
            )
        })?;
        let Some(bits) = NonNull::new(address.cast::<u8>()) else {
            let code = unsafe { AHardwareBuffer_unlock(self.ptr.as_ptr(), ptr::null_mut()) };
            if code != 0 {
                self.poisoned = true;
                return Err(HardwareBufferError::Native {
                    operation: "AHardwareBuffer_unlock",
                    code,
                });
            }
            return Err(HardwareBufferError::NullBuffer);
        };
        Ok(HardwareWrite {
            owner: self,
            bits,
            locked: true,
        })
    }
}
impl Drop for HardwareBuffer {
    fn drop(&mut self) {
        unsafe { AHardwareBuffer_release(self.ptr.as_ptr()) }
    }
}
pub struct HardwareWrite<'buffer> {
    owner: &'buffer mut HardwareBuffer,
    bits: NonNull<u8>,
    locked: bool,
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
    pub fn unlock_sync_fence(self) -> Result<Option<super::NativeSyncFence>, HardwareBufferError> {
        self.unlock_fence()
            .map(|fd| fd.map(super::NativeSyncFence::from_native_owned))
    }

    fn unlock(&mut self, with_fence: bool) -> Result<Option<OwnedFd>, HardwareBufferError> {
        if !self.locked {
            return Ok(None);
        }
        self.locked = false;
        let mut fd = -1;
        let out = if with_fence { &mut fd } else { ptr::null_mut() };
        // SAFETY: exactly one balanced native lock. NDK transfers ownership
        // of a returned fence descriptor to caller on success.
        let code = unsafe { AHardwareBuffer_unlock(self.owner.ptr.as_ptr(), out) };
        if code != 0 {
            self.owner.poisoned = true;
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
}
impl Drop for HardwareWrite<'_> {
    fn drop(&mut self) {
        let _ = self.unlock(false);
    }
}
