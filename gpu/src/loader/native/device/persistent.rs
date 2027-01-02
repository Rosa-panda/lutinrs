//! Persistent Vulkan device/queue and coherent mapped buffer resources.
use super::{buffer, offscreen, probe, result, Allocator, DeviceRef, Handle, Library, Operation, RawHandle, VkVoidFunction};
use buffer::{DestroyResource, OwnedResource, RawResource, Resource, UnmapMemory, NULL_RESOURCE};
use crate::{BufferDescriptor, BufferUsage, GpuError, TextureDescriptor};
use crate::api::{AddressMode, CompareFunction, FilterMode, SamplerDescriptor, TextureAspect, TextureViewDescriptor};
use std::ffi::c_void;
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

pub(crate) struct PersistentTexture {
    image: Option<RawResource>,
    memory: Option<RawResource>,
    context: Rc<Context>,
}

impl Drop for PersistentTexture {
    fn drop(&mut self) {
        let device = self.context.device.as_ptr();
        if let Some(image) = self.image.take() {
            // SAFETY: unique owner, no pending native command, live context.
            unsafe { image.release(device) };
        }
        if let Some(memory) = self.memory.take() {
            // SAFETY: image destroyed before its allocation.
            unsafe { memory.release(device) };
        }
    }
}

pub(crate) struct PersistentResource {
    resource: Option<RawResource>,
    // If this is an image view, keep its source image alive.
    _parent: Option<Rc<PersistentTexture>>,
    context: Rc<Context>,
}

impl Drop for PersistentResource {
    fn drop(&mut self) {
        if let Some(resource) = self.resource.take() {
            // SAFETY: uniquely owned and unused by any persistent native command.
            unsafe { resource.release(self.context.device.as_ptr()) };
        }
    }
}

#[repr(C)]
struct ViewRange {
    aspect_mask: u32, base_mip_level: u32, level_count: u32,
    base_array_layer: u32, layer_count: u32,
}

#[repr(C)]
struct ViewInfo {
    s_type: i32, next: *const c_void, flags: u32, image: Resource,
    view_type: i32, format: i32, components: [i32; 4], range: ViewRange,
}

#[repr(C)]
struct SamplerInfo {
    s_type: i32, next: *const c_void, flags: u32,
    mag_filter: i32, min_filter: i32, mip_mode: i32,
    address_u: i32, address_v: i32, address_w: i32,
    mip_bias: f32, anisotropy_enable: u32, max_anisotropy: f32,
    compare_enable: u32, compare_op: i32, min_lod: f32, max_lod: f32,
    border_color: i32, unnormalized: u32,
}

#[repr(C)]
struct ShaderInfo {
    s_type: i32, next: *const c_void, flags: u32, code_size: usize, code: *const u32,
}

macro_rules! create {
    ($library:expr, $device:expr, $info:expr, $ty:ty, $create:literal, $create_name:literal, $destroy:literal, $destroy_name:literal) => {{
        type Create = unsafe extern "system" fn(Handle, *const $ty, Allocator, *mut Resource) -> i32;
        let create = direct_command!($library, $create, $create_name, Create);
        let destroy = direct_command!($library, $destroy, $destroy_name, DestroyResource);
        let mut handle = NULL_RESOURCE;
        // SAFETY: exact fixed command/structure ABI and live checked descriptor.
        result(unsafe { create($device.as_ptr(), &$info, ptr::null(), &mut handle) })?;
        OwnedResource::new(handle, destroy, $device, $create_name)?.into_raw()
    }};
}

fn address(mode: AddressMode) -> i32 {
    match mode { AddressMode::ClampToEdge => 2, AddressMode::Repeat => 0, AddressMode::MirrorRepeat => 1 }
}
fn compare(mode: CompareFunction) -> i32 {
    match mode {
        CompareFunction::Never => 0, CompareFunction::Less => 1, CompareFunction::Equal => 2,
        CompareFunction::LessEqual => 3, CompareFunction::Greater => 4, CompareFunction::NotEqual => 5,
        CompareFunction::GreaterEqual => 6, CompareFunction::Always => 7,
    }
}

impl PersistentDevice {
    pub(crate) fn create_texture(&self, descriptor: TextureDescriptor) -> Result<Rc<PersistentTexture>, GpuError> {
        let allocation = offscreen::allocate_texture(&self.0.library, self.0.physical, self.0.reference(), descriptor)?;
        let image = allocation.image.into_raw();
        let memory = allocation.memory.into_raw();
        Ok(Rc::new(PersistentTexture { image: Some(image), memory: Some(memory), context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_view(&self, texture: &Rc<PersistentTexture>, source: TextureDescriptor, view: TextureViewDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
        if !Rc::ptr_eq(&self.0, &texture.context) {
            return Err(GpuError::InvalidDescriptor("resource belongs to another Vulkan device owner"));
        }
        view.validate(source)?;
        let image = texture.image.as_ref().ok_or(GpuError::InvalidNativeHandle("persistent texture"))?;
        let info = ViewInfo {
            s_type: 15, next: ptr::null(), flags: 0, image: image.handle, view_type: 1,
            format: offscreen::native_format(source.format()), components: [0; 4],
            range: ViewRange {
                aspect_mask: if view.aspect == TextureAspect::Color { 1 } else { 2 },
                base_mip_level: view.base_mip, level_count: view.mip_count, base_array_layer: 0, layer_count: 1,
            },
        };
        let resource = create!(&self.0.library, self.0.reference(), info, ViewInfo,
            c"vkCreateImageView", "vkCreateImageView", c"vkDestroyImageView", "vkDestroyImageView");
        Ok(Rc::new(PersistentResource { resource: Some(resource), _parent: Some(Rc::clone(texture)), context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_sampler(&self, descriptor: SamplerDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
        descriptor.validate()?;
        // Persistent core device currently enables no optional Vulkan features.
        // Do not silently degrade an explicitly requested anisotropic sampler.
        if descriptor.anisotropy > 1 {
            return Err(GpuError::InvalidDescriptor("Vulkan sampler anisotropy feature not enabled"));
        }
        let info = SamplerInfo {
            s_type: 31, next: ptr::null(), flags: 0,
            mag_filter: if descriptor.mag_filter == FilterMode::Linear { 1 } else { 0 },
            min_filter: if descriptor.min_filter == FilterMode::Linear { 1 } else { 0 },
            mip_mode: if descriptor.mip_filter == FilterMode::Linear { 1 } else { 0 },
            address_u: address(descriptor.address_u), address_v: address(descriptor.address_v), address_w: 2,
            mip_bias: 0.0, anisotropy_enable: 0, max_anisotropy: 1.0,
            compare_enable: u32::from(descriptor.compare.is_some()), compare_op: descriptor.compare.map_or(0, compare),
            min_lod: descriptor.min_lod, max_lod: descriptor.max_lod, border_color: 0, unnormalized: 0,
        };
        let resource = create!(&self.0.library, self.0.reference(), info, SamplerInfo,
            c"vkCreateSampler", "vkCreateSampler", c"vkDestroySampler", "vkDestroySampler");
        Ok(Rc::new(PersistentResource { resource: Some(resource), _parent: None, context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_shader(&self, words: &[u32]) -> Result<Rc<PersistentResource>, GpuError> {
        if words.get(1) != Some(&0x0001_0000) {
            return Err(GpuError::InvalidDescriptor("persistent Vulkan core device requires SPIR-V 1.0"));
        }
        let info = ShaderInfo {
            s_type: 16, next: ptr::null(), flags: 0,
            code_size: std::mem::size_of_val(words), code: words.as_ptr(),
        };
        let resource = create!(&self.0.library, self.0.reference(), info, ShaderInfo,
            c"vkCreateShaderModule", "vkCreateShaderModule", c"vkDestroyShaderModule", "vkDestroyShaderModule");
        Ok(Rc::new(PersistentResource { resource: Some(resource), _parent: None, context: Rc::clone(&self.0) }))
    }
}
