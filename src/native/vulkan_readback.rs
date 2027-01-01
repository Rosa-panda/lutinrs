//! Private Vulkan readback. No imports, shaders or raw handles.
use super::*;

const MAX_WHOLE_MAPPING: u64 = 1024 * 1024;
const WHOLE_SIZE: u64 = u64::MAX;
const TRANSFER_DST: u32 = 0x2;
const TRANSFER_STAGE: u32 = 0x1000;
const HOST_STAGE: u32 = 0x4000;
const TRANSFER_WRITE: u32 = 0x1000;
const HOST_READ: u32 = 0x2000;
const MAX_WORDS: usize = 65_536;
#[path = "vulkan_image_copy.rs"]
mod image_copy;
pub(super) use image_copy::{ImageTransfer, copy_foreign_f16_image, release_uninitialized_image};

pub(super) enum Command {
    Fill(u32),
    ClearImage([u8; 4]),
}

#[repr(C)]
struct BufferCreate {
    stype: u32,
    next: *const c_void,
    flags: u32,
    size: u64,
    usage: u32,
    sharing: u32,
    family_count: u32,
    families: *const u32,
}
#[repr(C)]
#[derive(Default)]
struct Requirements {
    size: u64,
    alignment: u64,
    memory_types: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryType {
    flags: u32,
    heap: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryHeap {
    size: u64,
    flags: u32,
}
#[repr(C)]
#[derive(Default)]
struct MemoryProperties {
    type_count: u32,
    types: [MemoryType; 32],
    heap_count: u32,
    heaps: [MemoryHeap; 16],
}
#[repr(C)]
struct Allocate {
    stype: u32,
    next: *const c_void,
    size: u64,
    memory_type: u32,
}
#[repr(C)]
struct MemoryBarrier {
    stype: u32,
    next: *const c_void,
    source_access: u32,
    destination_access: u32,
}

#[repr(C)]
struct MappedRange {
    stype: u32,
    next: *const c_void,
    memory: NonDispatch,
    offset: u64,
    size: u64,
}

#[link(name = "vulkan")]
unsafe extern "C" {
    fn vkCreateBuffer(
        device: Handle,
        info: *const BufferCreate,
        alloc: *const c_void,
        out: *mut NonDispatch,
    ) -> i32;
    fn vkDestroyBuffer(device: Handle, buffer: NonDispatch, alloc: *const c_void);
    fn vkGetBufferMemoryRequirements(device: Handle, buffer: NonDispatch, out: *mut Requirements);
    fn vkGetPhysicalDeviceMemoryProperties(physical: Handle, out: *mut MemoryProperties);
    fn vkAllocateMemory(
        device: Handle,
        info: *const Allocate,
        alloc: *const c_void,
        out: *mut NonDispatch,
    ) -> i32;
    fn vkFreeMemory(device: Handle, memory: NonDispatch, alloc: *const c_void);
    fn vkBindBufferMemory(
        device: Handle,
        buffer: NonDispatch,
        memory: NonDispatch,
        offset: u64,
    ) -> i32;
    fn vkMapMemory(
        device: Handle,
        memory: NonDispatch,
        offset: u64,
        size: u64,
        flags: u32,
        out: *mut Handle,
    ) -> i32;
    fn vkUnmapMemory(device: Handle, memory: NonDispatch);
    fn vkInvalidateMappedMemoryRanges(device: Handle, range_count: u32, ranges: *const MappedRange) -> i32;
    fn vkCmdFillBuffer(cmd: Handle, buffer: NonDispatch, offset: u64, size: u64, word: u32);
    fn vkCmdPipelineBarrier(
        cmd: Handle,
        source_stage: u32,
        destination_stage: u32,
        flags: u32,
        memory_count: u32,
        memory: *const MemoryBarrier,
        buffer_count: u32,
        buffer: *const c_void,
        image_count: u32,
        image: *const c_void,
    );
}

pub(super) struct Readback {
    device: Handle,
    buffer: NonDispatch,
    memory: NonDispatch,
    mapped: Option<NonNull<u32>>,
    words: usize,
    requires_invalidation: bool,
}

impl Readback {
    pub(super) fn new(device: Handle, physical: Handle, words: usize) -> Result<Self, VulkanError> {
        Self::with_visibility(device, physical, words, false)
    }

    fn reusable(&self, words: usize, allow_invalidation: bool) -> bool {
        self.words == words && (allow_invalidation || !self.requires_invalidation)
    }

    fn with_visibility(
        device: Handle,
        physical: Handle,
        words: usize,
        allow_invalidation: bool,
    ) -> Result<Self, VulkanError> {
        if !(1..=MAX_WORDS).contains(&words) {
            return Err(VulkanError::ResourceLimit);
        }
        let size = (words * core::mem::size_of::<u32>()) as u64;
        let create = BufferCreate {
            stype: 12,
            next: ptr::null(),
            flags: 0,
            size,
            usage: TRANSFER_DST,
            sharing: 0,
            family_count: 0,
            families: ptr::null(),
        };
        let mut result = Self {
            device,
            buffer: null_non_dispatch(),
            memory: null_non_dispatch(),
            mapped: None,
            words,
            requires_invalidation: false,
        };
        let mut buffer = null_non_dispatch();
        check("vkCreateBuffer readback", unsafe {
            vkCreateBuffer(device, &create, ptr::null(), &mut buffer)
        })?;
        if buffer == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        result.buffer = buffer;
        let mut requirements = Requirements::default();
        let mut properties = MemoryProperties::default();
        unsafe {
            vkGetBufferMemoryRequirements(device, buffer, &mut requirements);
            vkGetPhysicalDeviceMemoryProperties(physical, &mut properties);
        }
        if requirements.size < size || properties.type_count > 32 || properties.heap_count > 16 {
            return Err(VulkanError::ResourceLimit);
        }
        let (kind, requires_invalidation) = crate::native::vulkan_memory_plan::readback_memory_type(
            requirements.memory_types,
            properties.heap_count,
            properties.types[..properties.type_count as usize]
                .iter().map(|kind| (kind.flags, kind.heap)),
            allow_invalidation,
        ).ok_or(VulkanError::DeviceUnsupported { requires: "host-visible Vulkan memory for readback" })?;
        if requires_invalidation && requirements.size > MAX_WHOLE_MAPPING {
            return Err(VulkanError::ResourceLimit);
        }
        result.requires_invalidation = requires_invalidation;
        let allocation = Allocate {
            stype: 5,
            next: ptr::null(),
            size: requirements.size,
            memory_type: kind,
        };
        let mut memory = null_non_dispatch();
        check("vkAllocateMemory readback", unsafe {
            vkAllocateMemory(device, &allocation, ptr::null(), &mut memory)
        })?;
        if memory == null_non_dispatch() {
            return Err(VulkanError::NullResult);
        }
        result.memory = memory;
        check("vkBindBufferMemory readback", unsafe {
            vkBindBufferMemory(device, buffer, memory, 0)
        })?;
        let mut mapped = ptr::null_mut();
        // The non-coherent path maps its own whole allocation from zero.
        // A later whole-range invalidate therefore needs no atom-size guess.
        let mapped_size = if requires_invalidation { WHOLE_SIZE } else { size };
        check("vkMapMemory readback", unsafe {
            vkMapMemory(device, memory, 0, mapped_size, 0, &mut mapped)
        })?;
        result.mapped = NonNull::new(mapped.cast());
        if !mapped.cast::<u32>().is_aligned() || result.mapped.is_none() {
            return Err(VulkanError::NullResult);
        }
        Ok(result)
    }

    // This may only run after the owning queue observes a signaled fence.
    pub(super) fn make_completed_transfer_visible(&self) -> Result<(), VulkanError> {
        if !self.requires_invalidation {
            return Ok(());
        }
        let range = MappedRange {
            stype: 6, next: ptr::null(), memory: self.memory, offset: 0, size: WHOLE_SIZE,
        };
        // SAFETY: GPU fence and transfer-to-host barrier precede this
        // read-only host operation; the entire private allocation is mapped.
        check("vkInvalidateMappedMemoryRanges readback", unsafe {
            vkInvalidateMappedMemoryRanges(self.device, 1, &range)
        })
    }

    fn record(&self, command: Handle, word: u32) {
        unsafe { vkCmdFillBuffer(command, self.buffer, 0, (self.words * 4) as u64, word) };
        Self::record_host_visibility(command);
    }

    fn record_host_visibility(command: Handle) {
        let barrier = MemoryBarrier {
            stype: 46,
            next: ptr::null(),
            source_access: TRANSFER_WRITE,
            destination_access: HOST_READ,
        };
        unsafe {
            vkCmdPipelineBarrier(
                command,
                TRANSFER_STAGE,
                HOST_STAGE,
                0,
                1,
                &barrier,
                0,
                ptr::null(),
                0,
                ptr::null(),
            );
        }
    }

    /// Only the caller that observed the GPU completion may know how much
    /// of the mapping is initialized. Never form a slice over its unused tail.
    pub(super) unsafe fn f16_prefix(&self, pixels: usize) -> Option<&[[u8; 8]]> {
        if pixels == 0 || pixels.checked_mul(2)? > self.words {
            return None;
        }
        let raw = self.mapped?.cast::<[u8; 8]>();
        // SAFETY: checked mapping extent, byte alignment and caller-proven initialization.
        Some(unsafe { core::slice::from_raw_parts(raw.as_ptr(), pixels) })
    }

    fn words(&self) -> &[u32] {
        // Caller has observed the owning queue fence for the complete fill;
        // the allocation stays mapped, with invalidate complete if needed.
        unsafe {
            core::slice::from_raw_parts(self.mapped.expect("readback mapping").as_ptr(), self.words)
        }
    }
}
impl Drop for Readback {
    fn drop(&mut self) {
        unsafe {
            if self.mapped.take().is_some() {
                vkUnmapMemory(self.device, self.memory);
            }
            if self.buffer != null_non_dispatch() {
                vkDestroyBuffer(self.device, self.buffer, ptr::null());
            }
            if self.memory != null_non_dispatch() {
                vkFreeMemory(self.device, self.memory, ptr::null());
            }
        }
    }
}

impl NativeVulkanQueue {
    /// Configure a bounded private host-visible, host-coherent readback
    /// allocation. Replacing or reusing it is only allowed when no commands are pending.
    pub fn prepare_readback(&mut self, words: usize) -> Result<(), VulkanError> {
        self.prepare_readback_buffer(words, false).map(|_| ())
    }

    /// Prepare a readback even if the device lacks a compatible coherent
    /// memory type. The fallback uses a bounded private whole allocation
    /// and explicit host invalidation after the fence. Returns true if the
    /// selected type needs this step. Existing coherent-only APIs are unchanged.
    pub fn prepare_portable_readback(&mut self, words: usize) -> Result<bool, VulkanError> {
        self.prepare_readback_buffer(words, true)
    }

    fn prepare_readback_buffer(&mut self, words: usize, allow_invalidation: bool) -> Result<bool, VulkanError> {
        self.ensure_idle()?;
        if !self.readback.as_ref().is_some_and(|buffer| buffer.reusable(words, allow_invalidation)) {
            // Keep the previous allocation/result if a replacement fails.
            self.readback = Some(Readback::with_visibility(self.device.as_ptr(), self.physical, words, allow_invalidation)?);
        }
        let invalidates = self.readback.as_ref().expect("prepared readback").requires_invalidation;
        self.readback_image = None;
        // Re-preparing a private allocation must still hide the previous
        // result until a new transfer has completed.
        self.readback_result = false;
        Ok(invalidates)
    }

    /// Submit a real GPU transfer across all words of the prepared buffer.
    /// The mapped contents are unavailable until a successful fence wait.
    pub fn submit_readback_fill(&mut self, word: u32) -> Result<(), VulkanError> {
        self.submit_private(Some(Command::Fill(word)))
    }

    /// Prepare an app-owned RGBA8 image with tightly packed coherent
    /// readback storage. The image never becomes a foreign handle.
    pub fn prepare_rgba8_image_readback(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(), VulkanError> {
        self.ensure_idle()?;
        // Keep a small, portable offline surface; total pixels also fit
        // our separate readback allocation bound.
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return Err(VulkanError::ResourceLimit);
        }
        let words = (width * height) as usize;
        // Prepare all newly required resources before committing either.
        // The old buffer/image and completed result survive allocation errors.
        let readback = if self.readback.as_ref().is_some_and(|buffer| buffer.reusable(words, false)) {
            None
        } else {
            Some(Readback::new(self.device.as_ptr(), self.physical, words)?)
        };
        let image = if self.readback_image.as_ref().is_some_and(|image| image.matches_extent(width, height)) {
            None
        } else {
            Some(ImageTransfer::new(self.device.as_ptr(), self.physical, width, height)?)
        };
        if let Some(readback) = readback {
            self.readback = Some(readback);
        }
        if let Some(image) = image {
            self.readback_image = Some(image);
        }
        self.readback_result = false;
        Ok(())
    }

    /// Clear the private image and copy it to the fenced host-readback buffer.
    /// Use `readback_words` after the completion fence, with `to_ne_bytes` to
    /// interpret each native word as R, G, B and A bytes.
    pub fn submit_rgba8_image_readback(&mut self, color: [u8; 4]) -> Result<(), VulkanError> {
        self.ensure_idle()?;
        if self.readback_image.is_none() {
            return Err(VulkanError::ReadbackNotPrepared);
        }
        self.submit_private(Some(Command::ClearImage(color)))
    }

    /// Borrow the completed transfer without copying to a new Rust allocation.
    pub fn readback_words(&self) -> Option<&[u32]> {
        if self.ensure_idle().is_err() || !self.readback_result {
            return None;
        }
        self.readback.as_ref().map(Readback::words)
    }
}

pub(super) fn record_fill(readback: &Readback, command: Handle, word: u32) {
    readback.record(command, word);
}
