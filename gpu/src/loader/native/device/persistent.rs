//! Persistent Vulkan device/queue and coherent mapped buffer resources.
use super::{buffer, probe, DeviceRef, Handle, Library, Operation, RawHandle};
use buffer::{RawResource, UnmapMemory};
use crate::{BufferDescriptor, BufferUsage, GpuError};
use std::ptr::{self, NonNull};
use std::rc::Rc;

struct Context {
    // Destruction order is device -> instance -> loader.
    device: RawHandle,
    _instance: RawHandle,
    library: Library,
    physical: Handle,
    _queue: Handle,
    _family: u32,
}

impl Context {
    fn reference(&self) -> DeviceRef<'_> {
        DeviceRef { pointer: self.device.pointer, _library: &self.library }
    }
}

#[derive(Clone)]
pub(crate) struct PersistentDevice(Rc<Context>);

pub(crate) struct PersistentBuffer {
    // Active coherent map survives the creation call and is unmapped before
    // its resource and memory are destroyed. No native commands may use it yet.
    mapped: NonNull<u8>,
    unmap: UnmapMemory,
    buffer: Option<RawResource>,
    memory: Option<RawResource>,
    size: usize,
    context: Rc<Context>,
}

impl Drop for PersistentBuffer {
    fn drop(&mut self) {
        let device = self.context.device.as_ptr();
        if let Some(memory) = self.memory.as_ref() {
            // SAFETY: this owner holds the sole active mapping, and no general
            // native GPU submission can access the buffer yet.
            unsafe { (self.unmap)(device, memory.handle) };
        }
        if let Some(buffer) = self.buffer.take() {
            // SAFETY: unique owner; no work pending; context remains live.
            unsafe { buffer.release(device) };
        }
        if let Some(memory) = self.memory.take() {
            // SAFETY: buffer destroyed and map removed before freeing memory.
            unsafe { memory.release(device) };
        }
    }
}

fn buffer_usage(usage: BufferUsage) -> u32 {
    let mut flags = 0u32;
    for (flag, value) in [
        (BufferUsage::COPY_SOURCE, 1), (BufferUsage::COPY_DESTINATION, 2),
        (BufferUsage::UNIFORM, 0x10), (BufferUsage::STORAGE, 0x20),
        (BufferUsage::INDEX, 0x40), (BufferUsage::VERTEX, 0x80),
    ] {
        if usage.contains(flag) { flags |= value; }
    }
    flags
}

impl PersistentDevice {
    pub(super) fn from_parts(library: Library, instance: RawHandle, device: RawHandle, physical: Handle, queue: Handle, family: u32) -> Self {
        Self(Rc::new(Context { device, _instance: instance, library, physical, _queue: queue, _family: family }))
    }

    pub(crate) fn open() -> Result<Self, GpuError> {
        let mut output = None;
        probe(Operation::Open(&mut output))?;
        output.ok_or(GpuError::InvalidNativeHandle("persistent Vulkan device"))
    }

    pub(crate) fn create_buffer(&self, descriptor: BufferDescriptor) -> Result<Rc<PersistentBuffer>, GpuError> {
        let size = usize::try_from(descriptor.size()).map_err(|_| GpuError::SizeOverflow)?;
        if size > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let library = &self.0.library;
        let allocation = buffer::allocate_buffer_with_limit(library, self.0.physical, self.0.reference(),
            descriptor.size(), buffer_usage(descriptor.usage()), isize::MAX as u64)?;
        let mapping = buffer::map_buffer(library, &allocation, descriptor.size())?;
        // SAFETY: fresh coherent host mapping, valid bounded extent, no GPU work.
        unsafe { ptr::write_bytes(mapping.ptr.as_ptr(), 0, size) };
        let (mapped, unmap) = mapping.into_raw();
        let buffer = allocation.buffer.into_raw();
        let memory = allocation.memory.into_raw();
        Ok(Rc::new(PersistentBuffer { mapped, unmap, buffer: Some(buffer), memory: Some(memory),
            size, context: Rc::clone(&self.0) }))
    }

    fn check(&self, buffer: &PersistentBuffer, offset: u64, length: usize) -> Result<usize, GpuError> {
        if !Rc::ptr_eq(&self.0, &buffer.context) {
            return Err(GpuError::InvalidDescriptor("resource belongs to another Vulkan device owner"));
        }
        let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
        if offset.checked_add(length).is_none_or(|end| end > buffer.size) {
            return Err(GpuError::InvalidDescriptor("persistent mapped buffer range outside allocation"));
        }
        Ok(offset)
    }

    pub(crate) fn write_buffer(&self, buffer: &PersistentBuffer, offset: u64, bytes: &[u8]) -> Result<(), GpuError> {
        let offset = self.check(buffer, offset, bytes.len())?;
        // SAFETY: checked disjoint caller/internal range, no persistent GPU use.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.mapped.as_ptr().add(offset), bytes.len()) };
        Ok(())
    }

    pub(crate) fn read_buffer(&self, buffer: &PersistentBuffer, offset: u64, bytes: &mut [u8]) -> Result<(), GpuError> {
        let offset = self.check(buffer, offset, bytes.len())?;
        // SAFETY: checked and initialized range, no pending native commands.
        unsafe { ptr::copy_nonoverlapping(buffer.mapped.as_ptr().add(offset), bytes.as_mut_ptr(), bytes.len()) };
        Ok(())
    }
}
