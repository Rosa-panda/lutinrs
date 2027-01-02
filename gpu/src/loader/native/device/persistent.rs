//! Persistent Vulkan device/queue and coherent mapped buffer resources.
use super::{buffer, offscreen, probe, result, Allocator, DeviceRef, Handle, Library, Operation, RawHandle, VkVoidFunction};
use buffer::{DestroyResource, OwnedResource, RawResource, Resource, UnmapMemory, NULL_RESOURCE};
use crate::{BufferDescriptor, BufferUsage, GpuError, TextureDescriptor};
use crate::api::{AddressMode, CompareFunction, FilterMode, SamplerDescriptor, TextureAspect, TextureViewDescriptor};
use std::ffi::c_void;
use std::cell::{Cell, RefCell};
use std::ptr::{self, NonNull};
use std::rc::{Rc, Weak};
#[cfg(any(target_os = "windows", target_os = "android"))]
mod presentation;
#[cfg(any(target_os = "windows", target_os = "android"))]
pub(crate) use presentation::{PersistentWindowSurface, PersistentWindowFrame};

struct Context {
    // Destruction order is device -> instance -> loader.
    device: RawHandle,
    #[cfg(any(target_os = "windows", target_os = "android"))]
    presentation: Option<super::wsi::SurfaceOwner>,
    #[cfg(any(target_os = "windows", target_os = "android"))]
    presentation_claimed: Cell<bool>,
    _instance: RawHandle,
    library: Library,
    physical: Handle,
    queue: Handle,
    family: u32,
    queue_flags: u32,
    timestamp_valid_bits:u32,
    image_cube_array: bool,
    independent_blend: bool,
    dual_src_blend:bool,
    logic_op:bool,
    depth_raster_support:crate::api::DepthRasterSupport,
    multisample_raster_support:crate::api::MultisampleRasterSupport,
    multi_draw_indirect: bool,
    draw_indirect_first_instance: bool,
    full_draw_index_uint32: bool,
    fill_mode_non_solid: bool,
    large_points: bool,
    sampler_anisotropy: bool,
    compressed_textures: [bool; 3],
    state: Cell<DeviceState>,
    idle_command_pool: RefCell<Option<IdleCommandPool>>,
    pipeline_cache:RefCell<PipelineCacheState>,
    reported_limits:Cell<Option<crate::native_device::VulkanDeviceLimits>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceState { Active, Busy, Lost, Quarantined }
struct HostBufferBorrow<'a>{state:&'a Cell<DeviceState>}
impl Drop for HostBufferBorrow<'_>{fn drop(&mut self){if self.state.get()==DeviceState::Busy{self.state.set(DeviceState::Active);}}}

enum PipelineCacheState{NotCreated,Available(RawResource),Unavailable}

impl Context {
    fn active(&self) -> Result<(), GpuError> {
        match self.state.get() {
            DeviceState::Active => Ok(()),
            DeviceState::Busy=>Err(GpuError::DeviceBusy),
            DeviceState::Lost => Err(GpuError::NativeError(-4)),
            DeviceState::Quarantined => Err(GpuError::DeviceQuarantined),
        }
    }
    fn reference(&self) -> DeviceRef<'_> {
        DeviceRef { pointer: self.device.pointer, _library: &self.library }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if let Some(idle) = self.idle_command_pool.get_mut().take() {
            // SAFETY: only a known idle command pool can enter the cache.
            // Parent device is still alive before its field destructor.
            unsafe { idle.release(self.device.as_ptr()) };
        }
        if let PipelineCacheState::Available(cache)=std::mem::replace(self.pipeline_cache.get_mut(),PipelineCacheState::NotCreated){
            // SAFETY: device still alive, pipeline creation is synchronous.
            unsafe{cache.release(self.device.as_ptr());}
        }
    }
}

type StagingCache = Rc<RefCell<Option<Rc<PersistentBuffer>>>>;
type PassFramebufferCache=Rc<RefCell<Option<Rc<CachedPassFramebuffer>>>>;
#[derive(Clone)]
pub(crate) struct PersistentDevice(Rc<Context>, StagingCache, PassFramebufferCache);

pub(crate) struct PersistentBuffer {
    // Active coherent map survives the creation call and is unmapped before
    // its resource and memory are destroyed. Synchronous operations wait before host access; uncertain work quarantines the owner.
    mapping: Option<(NonNull<u8>, UnmapMemory)>,
    buffer: Option<RawResource>,
    memory: Option<RawResource>,
    size: usize,
    memory_flags:u32,
    context: Rc<Context>,
}

impl Drop for PersistentBuffer {
    fn drop(&mut self) {
        let device = self.context.device.as_ptr();
        if let (Some(memory), Some((_, unmap))) = (self.memory.as_ref(), self.mapping.take()) {
            // SAFETY: sole active mapping and no pending normal operation; quarantined owners retained.
            unsafe { unmap(device, memory.handle) };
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
        (BufferUsage::INDEX, 0x40), (BufferUsage::VERTEX, 0x80), (BufferUsage::INDIRECT, 0x100),
    ] {
        if usage.contains(flag) { flags |= value; }
    }
    flags
}

impl PersistentDevice {
    pub(crate) fn trim_caches(&self)->Result<(),GpuError>{
        self.0.active()?;
        drop(self.2.borrow_mut().take());
        drop(self.1.borrow_mut().take());
        if let Some(idle)=self.0.idle_command_pool.borrow_mut().take(){
            // SAFETY: only acknowledged, resettable idle pools enter this slot;
            // no caller exposes a live native command buffer.
            unsafe { idle.release(self.0.device.as_ptr()) };
        }
        Ok(())
    }

    pub(crate) fn trim_texture_caches(&self,texture:&Rc<PersistentTexture>)->Result<(),GpuError>{
        self.texture_owner(texture)?;
        let evict=self.2.borrow().as_ref().is_some_and(|cache|cache.attachments.iter().any(|(member,_,_)|member.as_ptr()==Rc::as_ptr(texture)));
        if evict {drop(self.2.borrow_mut().take());}
        drop(texture.color_framebuffer.borrow_mut().take());
        texture.storage_view.borrow_mut().clear();
        Ok(())
    }

    pub(crate) fn trim_render_pipeline_caches(&self,pipeline:&Rc<PersistentRenderPipeline>)->Result<(),GpuError>{
        self.0.active()?;
        if !Rc::ptr_eq(&pipeline.context,&self.0) {return Err(GpuError::InvalidDescriptor("render pipeline belongs to another Vulkan owner"));}
        let evict=self.2.borrow().as_ref().is_some_and(|cache|Rc::ptr_eq(&cache.pipeline,pipeline));
        if evict {drop(self.2.borrow_mut().take());}
        pipeline.descriptor_cache.borrow_mut().clear();
        Ok(())
    }

    pub(crate) fn trim_compute_pipeline_caches(&self,pipeline:&Rc<PersistentComputePipeline>)->Result<(),GpuError>{
        self.0.active()?;
        if !Rc::ptr_eq(&pipeline.context,&self.0) {return Err(GpuError::InvalidDescriptor("compute pipeline belongs to another Vulkan owner"));}
        pipeline.buffer_descriptor_cache.borrow_mut().clear();
        pipeline.image_descriptor_cache.borrow_mut().clear();
        Ok(())
    }

    pub(super) fn from_parts(library: Library, instance: RawHandle, device: RawHandle, physical: Handle, queue: Handle, family: u32, graphics_options: (u32, bool, bool, bool, bool, bool, [bool; 3], [bool;10],u32)) -> Self {
        let (queue_flags, image_cube_array, independent_blend, fill_mode_non_solid, large_points, sampler_anisotropy, compressed_textures, [multi_draw_indirect, draw_indirect_first_instance, full_draw_index_uint32, dual_src_blend, logic_op,depth_clamp,depth_bias_clamp,depth_bounds,sample_rate_shading,alpha_to_one],timestamp_valid_bits) = graphics_options;
        Self(Rc::new(Context { device, #[cfg(any(target_os = "windows", target_os = "android"))] presentation: None, #[cfg(any(target_os = "windows", target_os = "android"))] presentation_claimed: Cell::new(false), _instance: instance, library, physical, queue, family, queue_flags,timestamp_valid_bits, image_cube_array, independent_blend, dual_src_blend, logic_op,depth_raster_support:crate::api::DepthRasterSupport{clamp_depth:depth_clamp,bounds:depth_bounds,bias_clamp:depth_bias_clamp},multisample_raster_support:crate::api::MultisampleRasterSupport{sample_shading:sample_rate_shading,alpha_to_one}, multi_draw_indirect, draw_indirect_first_instance, full_draw_index_uint32, fill_mode_non_solid, large_points, sampler_anisotropy, compressed_textures, state: Cell::new(DeviceState::Active), idle_command_pool: RefCell::new(None),pipeline_cache:RefCell::new(PipelineCacheState::NotCreated),reported_limits:Cell::new(None) }), Rc::new(RefCell::new(None)),Rc::new(RefCell::new(None)))
    }

    #[cfg(any(target_os = "windows", target_os = "android"))]
    pub(super) fn with_window(mut self, surface: super::wsi::SurfaceOwner) -> Self {
        Rc::get_mut(&mut self.0).expect("new persistent context is unique").presentation = Some(surface);
        self
    }

    #[cfg(any(target_os = "windows", target_os = "android"))]
    pub(crate) fn open_window(window: &super::wsi::PlatformWindow, choice: crate::native_device::AdapterChoice) -> Result<Self, GpuError> {
        let mut output = None;
        probe(Operation::OpenWindow(choice, window, &mut output))?;
        output.ok_or(GpuError::InvalidNativeHandle("persistent Vulkan presentation device"))
    }

    #[cfg(any(target_os = "windows", target_os = "android"))]
    pub(crate) fn window_extent(&self) -> Result<Option<crate::Extent2d>, GpuError> {
        self.0.active()?;
        match &self.0.presentation { Some(surface) => surface.extent(), None => Ok(None) }
    }

    #[cfg(any(target_os = "windows", target_os = "android"))]
    pub(crate) fn create_window_surface(&self) -> Result<PersistentWindowSurface, crate::api::SurfaceError> {
        PersistentWindowSurface::new(Rc::clone(&self.0))
    }

    pub(crate) fn open(choice: crate::native_device::AdapterChoice) -> Result<Self, GpuError> {
        let mut output = None;
        probe(Operation::Open(choice, &mut output))?;
        output.ok_or(GpuError::InvalidNativeHandle("persistent Vulkan device"))
    }

    pub(crate) fn create_buffer(&self, descriptor: BufferDescriptor) -> Result<Rc<PersistentBuffer>, GpuError> {
        self.create_host_buffer_with_preference(descriptor,crate::native_device::HostBufferPreference::Default).map(|(buffer,_)|buffer)
    }
    pub(crate) fn create_host_buffer_with_preference(&self,descriptor:BufferDescriptor,preference:crate::native_device::HostBufferPreference)->Result<(Rc<PersistentBuffer>,u32),GpuError>{
        self.0.active()?;
        let size = usize::try_from(descriptor.size()).map_err(|_| GpuError::SizeOverflow)?;
        if size > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let library = &self.0.library;
        let allocation = buffer::allocate_host_buffer_preferred(library,self.0.physical,self.0.reference(),descriptor.size(),buffer_usage(descriptor.usage()),isize::MAX as u64,preference)?;
        let flags=allocation.memory_flags;
        let mapping = buffer::map_buffer(library, &allocation, descriptor.size())?;
        // SAFETY: fresh coherent host mapping, valid bounded extent, no GPU work.
        unsafe { ptr::write_bytes(mapping.ptr.as_ptr(), 0, size) };
        let (mapped, unmap) = mapping.into_raw();
        let buffer = allocation.buffer.into_raw();
        let memory = allocation.memory.into_raw();
        Ok((Rc::new(PersistentBuffer { mapping: Some((mapped, unmap)), buffer: Some(buffer), memory: Some(memory),
            size,memory_flags:flags, context: Rc::clone(&self.0) }),flags))
    }

    pub(crate) fn create_device_buffer(&self, descriptor: BufferDescriptor) -> Result<Rc<PersistentBuffer>, GpuError> {
        self.0.active()?;
        let size = usize::try_from(descriptor.size()).map_err(|_| GpuError::SizeOverflow)?;
        if size > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let allocation = buffer::allocate_device_buffer(&self.0.library, self.0.physical, self.0.reference(),
            descriptor.size(), buffer_usage(descriptor.usage()))?;
        let flags=allocation.memory_flags;
        let resource = Rc::new(PersistentBuffer { mapping: None, buffer: Some(allocation.buffer.into_raw()),
            memory: Some(allocation.memory.into_raw()), size,memory_flags:flags, context: Rc::clone(&self.0) });
        self.zero_device_buffer(&resource, descriptor.size())?;
        Ok(resource)
    }

    pub(crate) fn host_buffer_cache_mode(&self,buffer:&PersistentBuffer)->Result<crate::native_device::HostBufferCacheMode,GpuError>{
        self.check(buffer,0,0)?;
        if buffer.mapping.is_none(){return Err(GpuError::InvalidDescriptor("device-local buffer has no host cache mode"));}
        Ok(if buffer.memory_flags&0x8!=0{crate::native_device::HostBufferCacheMode::VulkanCoherentCached}else{crate::native_device::HostBufferCacheMode::VulkanCoherentUncached})
    }
    pub(crate) fn owns_buffer(&self,buffer:&PersistentBuffer)->Result<bool,GpuError>{
        self.0.active()?;Ok(Rc::ptr_eq(&self.0,&buffer.context))
    }
    pub(crate) fn initialize_pooled_buffer(&self,buffer:&PersistentBuffer,size:u64)->Result<(),GpuError>{
        let length=usize::try_from(size).map_err(|_|GpuError::SizeOverflow)?;
        self.check(buffer,0,length)?;
        let (mapped,_)=buffer.mapping.ok_or(GpuError::InvalidDescriptor("pooled host buffer is not mapped"))?;
        // SAFETY: exclusive app-owned coherent mapped allocation and checked
        // entire described range; all preceding ordinary commands completed.
        unsafe{ptr::write_bytes(mapped.as_ptr(),0,length)};Ok(())
    }

    fn check(&self, buffer: &PersistentBuffer, offset: u64, length: usize) -> Result<usize, GpuError> {
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &buffer.context) {
            return Err(GpuError::InvalidDescriptor("resource belongs to another Vulkan device owner"));
        }
        let offset = usize::try_from(offset).map_err(|_| GpuError::SizeOverflow)?;
        if offset.checked_add(length).is_none_or(|end| end > buffer.size) {
            return Err(GpuError::InvalidDescriptor("persistent mapped buffer range outside allocation"));
        }
        Ok(offset)
    }

    pub(crate) fn supports_indirect_first_instance(&self) -> bool { self.0.draw_indirect_first_instance }
    pub(crate) fn supports_dual_source_blend(&self)->bool{self.0.dual_src_blend}
    pub(crate) fn multisample_raster_support(&self)->crate::api::MultisampleRasterSupport{self.0.multisample_raster_support}
    pub(crate) fn supports_logic_operation(&self)->bool{self.0.logic_op}
    pub(crate) fn depth_raster_support(&self)->crate::api::DepthRasterSupport{self.0.depth_raster_support}
    pub(crate) fn supports_full_u32_indices(&self) -> bool { self.0.full_draw_index_uint32 }

    pub(crate) fn validate_index_buffer_owner(&self, buffer: &PersistentBuffer) -> Result<(), GpuError> { self.check(buffer, 0, 0).map(|_| ()) }

    pub(crate) fn write_buffer(&self, buffer: &PersistentBuffer, offset: u64, bytes: &[u8]) -> Result<(), GpuError> {
        let offset = self.check(buffer, offset, bytes.len())?;
        // SAFETY: checked disjoint caller/internal range, no pending normal GPU operation.
        let (mapped, _) = buffer.mapping.ok_or(GpuError::InvalidDescriptor("device-local buffer is not mapped"))?;
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.as_ptr().add(offset), bytes.len()) };
        Ok(())
    }

    pub(crate) fn check_host_borrow_allowed(&self)->Result<(),GpuError>{
        self.0.active()?;
        #[cfg(any(target_os="windows",target_os="android"))]
        if self.0.presentation_claimed.get(){return Err(GpuError::DeviceBusy);}
        Ok(())
    }
    pub(crate) fn with_host_buffer_bytes<R,F>(&self,buffer:&PersistentBuffer,offset:u64,length:usize,callback:F)->Result<R,GpuError>
    where F:for<'a> FnOnce(&'a [u8])->R{
        self.check_host_borrow_allowed()?;
        let offset=self.check(buffer,offset,length)?;
        let (mapped,_)=buffer.mapping.ok_or(GpuError::InvalidDescriptor("host buffer is not mapped"))?;
        self.0.state.set(DeviceState::Busy);
        let _borrow=HostBufferBorrow{state:&self.0.state};
        // SAFETY: exact checked app-owned coherent map; no pending GPU work,
        // all same-owner native operations are blocked for borrow duration.
        let bytes=unsafe{std::slice::from_raw_parts(mapped.as_ptr().add(offset),length)};
        Ok(callback(bytes))
    }
    pub(crate) fn with_host_buffer_bytes_mut<R,F>(&self,buffer:&PersistentBuffer,offset:u64,length:usize,callback:F)->Result<R,GpuError>
    where F:for<'a> FnOnce(&'a mut [u8])->R{
        self.check_host_borrow_allowed()?;
        let offset=self.check(buffer,offset,length)?;
        let (mapped,_)=buffer.mapping.ok_or(GpuError::InvalidDescriptor("host buffer is not mapped"))?;
        self.0.state.set(DeviceState::Busy);
        let _borrow=HostBufferBorrow{state:&self.0.state};
        // SAFETY: only this callback has mutable access while owner Busy;
        // range is within initialized coherent host map and cannot escape.
        let bytes=unsafe{std::slice::from_raw_parts_mut(mapped.as_ptr().add(offset),length)};
        Ok(callback(bytes))
    }

    pub(crate) fn read_buffer(&self, buffer: &PersistentBuffer, offset: u64, bytes: &mut [u8]) -> Result<(), GpuError> {
        let offset = self.check(buffer, offset, bytes.len())?;
        // SAFETY: checked and initialized range, no pending normal native commands.
        let (mapped, _) = buffer.mapping.ok_or(GpuError::InvalidDescriptor("device-local buffer is not mapped"))?;
        unsafe { ptr::copy_nonoverlapping(mapped.as_ptr().add(offset), bytes.as_mut_ptr(), bytes.len()) };
        Ok(())
    }
}

struct ShapedAttachmentAlias{image:Rc<ShapedImage>,mip:u32,layer:u32,index:usize}

pub(crate) struct PersistentTexture {
    image: Option<RawResource>,
    shaped_attachment:Option<ShapedAttachmentAlias>,
    memory: Option<RawResource>,
    #[cfg(any(target_os = "windows", target_os = "android"))]
    presentation: Option<(Resource, Rc<presentation::AcquiredFrame>)>,
    descriptor: TextureDescriptor,
    layouts: Cell<[i32; 32]>,
    color_framebuffer: RefCell<Option<Rc<CachedColorFramebuffer>>>,
    storage_view: RefCell<std::collections::BTreeMap<u32,Rc<PersistentResource>>>,
    context: Rc<Context>,
}

impl Drop for PersistentTexture {
    fn drop(&mut self) {
        // Cached view has no parent Rc to avoid a cycle. Retire the framebuffer
        // and its view before releasing this image and allocation.
        drop(self.color_framebuffer.get_mut().take());
        self.storage_view.get_mut().clear();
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

pub(crate) struct ShapedImage {
    image: Option<RawResource>, memory: Option<RawResource>,
    descriptor: crate::image::ImageDescriptor,
    layouts: Vec<Cell<i32>>,
    context: Rc<Context>,
}
impl Drop for ShapedImage {
    fn drop(&mut self) {
        // SAFETY: unique owners and no pending commands; image precedes allocation.
        unsafe {
            if let Some(image) = self.image.take() { image.release(self.context.device.as_ptr()); }
            if let Some(memory) = self.memory.take() { memory.release(self.context.device.as_ptr()); }
        }
    }
}

impl ShapedImage {
    fn transfer_state(&self, mip: u32, layer: u32, next: i32) -> Result<(usize, u32, ImageBarrier, BufferImageCopy), GpuError> {
        let index = self.descriptor.subresource_index(mip, layer)?;
        let previous = self.layouts[index].get();
        let (stage, access) = match previous {
            UNDEFINED if matches!(next,TRANSFER_DST|DEPTH_ATTACHMENT|COLOR_ATTACHMENT) => (1,0),
            TRANSFER_DST => (TRANSFER_STAGE, TRANSFER_WRITE),
            TRANSFER_SRC => (TRANSFER_STAGE, TRANSFER_READ),
            DEPTH_ATTACHMENT=>(DEPTH_STAGE,DEPTH_ACCESS),
            COLOR_ATTACHMENT=>(COLOR_STAGE,COLOR_ACCESS),
            GENERAL=>(COMPUTE_STAGE,COMPUTE_ACCESS),
            SHADER_READ => (SHADER_STAGE, SHADER_READ_ACCESS),
            _ => return Err(GpuError::InvalidDescriptor("uninitialized or unknown shaped image subresource")),
        };
        let extent = self.descriptor.extent().mip(mip)?;
        let image = self.image.as_ref().ok_or(GpuError::InvalidNativeHandle("shaped image"))?.handle;
        let barrier = ImageBarrier { s_type: 45, next: ptr::null(), src_access: access,
            dst_access: match next { TRANSFER_SRC => TRANSFER_READ, SHADER_READ => SHADER_READ_ACCESS, DEPTH_ATTACHMENT=>DEPTH_ACCESS,COLOR_ATTACHMENT=>COLOR_ACCESS, _ => TRANSFER_WRITE },
            old_layout: previous, new_layout: next, src_family: u32::MAX, dst_family: u32::MAX, image,
            range: ImageRange { aspect_mask: if self.descriptor.format().has_depth(){2}else{1}, base_mip: mip, mip_count: 1, base_layer: layer, layer_count: 1 } };
        let region = BufferImageCopy { buffer_offset: 0, row_length: 0, image_height: 0,
            layers: [1, mip, layer, 1], offset: [0; 3], extent: [extent.width(), extent.height(), extent.depth()] };
        Ok((index, stage, barrier, region))
    }
}

impl PersistentDevice {
    pub(crate) fn upload_shaped_images(&self, image: &Rc<ShapedImage>, uploads: &[crate::native_device::ImageUpload<'_>]) -> Result<(), GpuError> {
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &image.context) { return Err(GpuError::InvalidDescriptor("foreign native image")); }
        let mut regions = Vec::with_capacity(uploads.len());
        let mut transitions = Vec::new();
        let mut total = 0usize;
        for upload in uploads {
            let region = upload.region;
            let first = image.transfer_state(region.mip, region.base_layer, TRANSFER_DST)?;
            let (_, _, _, mut copy_region) = first;
            transitions.push(first);
            for layer in region.base_layer + 1..region.base_layer + region.layer_count {
                transitions.push(image.transfer_state(region.mip, layer, TRANSFER_DST)?);
            }
            // RGB8 needs a multiple of three; 12 also satisfies four-byte alignment.
            // Other admitted texel/block byte widths divide 16.
            let alignment = if image.descriptor.format().block().bytes == 3 { 12 } else { 16 };
            total = total.checked_add(alignment - 1).ok_or(GpuError::SizeOverflow)? / alignment * alignment;
            copy_region.buffer_offset = total as u64;
            total = total.checked_add(upload.bytes.len()).ok_or(GpuError::SizeOverflow)?;
            copy_region.layers[3] = region.layer_count;
            copy_region.offset = [region.origin.x as i32, region.origin.y as i32, region.origin.z as i32];
            copy_region.extent = [region.extent.width(), region.extent.height(), region.extent.depth()];
            regions.push(copy_region);
        }
        if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let staging = self.staging(total)?;
        for (upload, region) in uploads.iter().zip(&regions) { self.write_buffer(&staging, region.buffer_offset, upload.bytes)?; }
        let buffer = staging.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("shaped upload staging"))?.handle;
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyBufferToImage", "vkCmdCopyBufferToImage", CopyToImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: independent checked subresources and initialized staging ranges.
        unsafe {
            for (_, stage, transition, _) in &transitions {
                barrier(session.command, *stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast());
            }
            copy(session.command, buffer, transitions[0].2.image, TRANSFER_DST, regions.len() as u32, regions.as_ptr());
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(image)); std::mem::forget(Rc::clone(&staging)); std::mem::forget(Rc::clone(&self.0));
        });
        for (index, _, _, _) in transitions { image.layouts[index].set(if completed.is_ok() { TRANSFER_DST } else { UNKNOWN }); }
        completed
    }

    pub(crate) fn clear_shaped_color_layers(&self,targets:&[crate::native_device::PreparedShapedColorClear<'_,ShapedImage>])->Result<(),GpuError>{
        self.0.active()?;let library=&self.0.library;let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);let mut prepared=Vec::with_capacity(targets.len());
        for &(image,descriptor,mip,layer,color) in targets{
            if !Rc::ptr_eq(&self.0,&image.context){return Err(GpuError::InvalidDescriptor("foreign color image"));}
            let e=descriptor.extent().mip(mip)?;let extent=crate::Extent2d::new(e.width(),e.height())?;let format=descriptor.format().color_texture_format().ok_or(GpuError::InvalidDescriptor("not an exact color image"))?;
            let native=image.image.as_ref().ok_or(GpuError::InvalidNativeHandle("color image"))?.handle;
            let info=ViewInfo{s_type:15,next:ptr::null(),flags:0,image:native,view_type:1,format:offscreen::native_format(format),components:[0;4],range:ViewRange{aspect_mask:1,base_mip_level:mip,level_count:1,base_array_layer:layer,layer_count:1}};
            let resource=create!(library,self.0.reference(),info,ViewInfo,c"vkCreateImageView","vkCreateImageView",c"vkDestroyImageView","vkDestroyImageView");let view=Rc::new(ShapedView{resource:Some(resource),_parent:Rc::clone(image)});
            let attachment=TextureDescriptor::new(extent,format,1,descriptor.samples(),crate::TextureUsage::RENDER_ATTACHMENT)?;let pass=Rc::new(offscreen::triangle::color_clear_pass(library,self.0.reference(),attachment)?);
            let view_handle=view.resource.as_ref().ok_or(GpuError::InvalidNativeHandle("color image view"))?.handle;let framebuffer=Rc::new(offscreen::triangle::graph_framebuffer(library,self.0.reference(),pass.handle,&[view_handle],extent)?);
            let (index,stage,transition,_)=image.transfer_state(mip,layer,COLOR_ATTACHMENT)?;prepared.push((framebuffer,pass,view,image,index,stage,transition,extent,color));
        }
        let session=CommandSession::begin(&self.0)?;
        for (framebuffer,pass,_,_,_,stage,transition,extent,color) in &prepared{
            // SAFETY: validated distinct color attachment owner, view and layout.
            unsafe{barrier(session.command,*stage,COLOR_STAGE,0,0,ptr::null(),0,ptr::null(),1,(transition as *const ImageBarrier).cast())};
            offscreen::triangle::record_color_clear(library,session.command,pass.handle,framebuffer.handle,*extent,*color)?;
        }
        let completed=session.finish(&self.0,||{for (framebuffer,pass,view,image,..) in &prepared{std::mem::forget(Rc::clone(framebuffer));std::mem::forget(Rc::clone(pass));std::mem::forget(Rc::clone(view));std::mem::forget(Rc::clone(image));}std::mem::forget(Rc::clone(&self.0));});
        for (_,_,_,image,index,..) in prepared{image.layouts[index].set(if completed.is_ok(){COLOR_ATTACHMENT}else{UNKNOWN});}completed
    }

    pub(crate) fn clear_shaped_depth_layers(&self,targets:&[crate::native_device::PreparedShapedDepthClear<'_,ShapedImage>])->Result<(),GpuError>{
        self.0.active()?;let library=&self.0.library;let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let mut prepared=Vec::with_capacity(targets.len());
        for &(image,descriptor,mip,layer,depth) in targets{
            if !Rc::ptr_eq(&self.0,&image.context){return Err(GpuError::InvalidDescriptor("foreign depth image"));}
            let e=descriptor.extent().mip(mip)?;let extent=crate::Extent2d::new(e.width(),e.height())?;let format=descriptor.format().depth_texture_format().ok_or(GpuError::InvalidDescriptor("not a depth-only image"))?;
            let native=image.image.as_ref().ok_or(GpuError::InvalidNativeHandle("depth image"))?.handle;
            let info=ViewInfo{s_type:15,next:ptr::null(),flags:0,image:native,view_type:1,format:offscreen::native_format(format),components:[0;4],range:ViewRange{aspect_mask:2,base_mip_level:mip,level_count:1,base_array_layer:layer,layer_count:1}};
            let resource=create!(library,self.0.reference(),info,ViewInfo,c"vkCreateImageView","vkCreateImageView",c"vkDestroyImageView","vkDestroyImageView");
            let view=Rc::new(ShapedView{resource:Some(resource),_parent:Rc::clone(image)});
            let attachment=TextureDescriptor::new(extent,format,1,descriptor.samples(),crate::TextureUsage::RENDER_ATTACHMENT)?;
            let pass=Rc::new(offscreen::triangle::depth_clear_pass(library,self.0.reference(),attachment)?);
            let view_handle=view.resource.as_ref().ok_or(GpuError::InvalidNativeHandle("depth image view"))?.handle;
            let framebuffer=Rc::new(offscreen::triangle::graph_framebuffer(library,self.0.reference(),pass.handle,&[view_handle],extent)?);
            let (index,stage,transition,_)=image.transfer_state(mip,layer,DEPTH_ATTACHMENT)?;
            prepared.push((framebuffer,pass,view,image,index,stage,transition,extent,depth));
        }
        let session=CommandSession::begin(&self.0)?;
        for (framebuffer,pass,_,_,_,stage,transition,extent,depth) in &prepared{
            // SAFETY: distinct validated owned depth view and legal attachment layout.
            unsafe{barrier(session.command,*stage,DEPTH_STAGE,0,0,ptr::null(),0,ptr::null(),1,(transition as *const ImageBarrier).cast())};
            offscreen::triangle::record_depth_clear(library,session.command,pass.handle,framebuffer.handle,*extent,*depth,0)?;
        }
        let completed=session.finish(&self.0,||{for (framebuffer,pass,view,image,..) in &prepared{std::mem::forget(Rc::clone(framebuffer));std::mem::forget(Rc::clone(pass));std::mem::forget(Rc::clone(view));std::mem::forget(Rc::clone(image));}std::mem::forget(Rc::clone(&self.0));});
        for (_,_,_,image,index,..) in prepared{image.layouts[index].set(if completed.is_ok(){DEPTH_ATTACHMENT}else{UNKNOWN});}completed
    }

    pub(crate) fn copy_texture_shaped_batch(&self,copies:&[crate::native_device::PreparedTextureImageCopy<'_,Rc<PersistentTexture>,Rc<ShapedImage>>])->Result<(),GpuError>{
        let mut prepared=Vec::with_capacity(copies.len());
        for copy in copies {
            let texture=copy.texture;let image=copy.image;
            self.texture_owner(texture)?;
            if !Rc::ptr_eq(&self.0,&image.context){return Err(GpuError::InvalidDescriptor("foreign shaped image"));}
            let (tex_next,img_next)=if copy.to_image {(TRANSFER_SRC,TRANSFER_DST)}else{(TRANSFER_DST,TRANSFER_SRC)};
            if !copy.to_image&&!copy.full_texture&&texture.layouts.get()[texture.mip_index(copy.texture_mip)?]==UNDEFINED{return Err(GpuError::InvalidDescriptor("partial texture destination requires initialized mip"));}
            let (tex_index,tex_stage,tex_barrier)=texture.transition(copy.texture_mip,tex_next)?;
            let (img_index,img_stage,img_barrier,_)=image.transfer_state(copy.image_mip,copy.layer,img_next)?;
            let aspect=if texture.descriptor.format().is_depth(){2}else{1};
            let (source,destination,src_layers,dst_layers)=if copy.to_image {(tex_barrier.image,img_barrier.image,[aspect,copy.texture_mip,0,1],[aspect,copy.image_mip,copy.layer,1])}else{(img_barrier.image,tex_barrier.image,[aspect,copy.image_mip,copy.layer,1],[aspect,copy.texture_mip,0,1])};
            let tex_offset=[copy.texture_origin[0] as i32,copy.texture_origin[1] as i32,0];let img_offset=[copy.image_origin[0] as i32,copy.image_origin[1] as i32,0];
            let (src_offset,dst_offset)=if copy.to_image{(tex_offset,img_offset)}else{(img_offset,tex_offset)};
            let region=ImageCopy{src_layers,src_offset,dst_layers,dst_offset,extent:[copy.extent.width(),copy.extent.height(),1]};
            prepared.push((tex_index,tex_stage,tex_barrier,tex_next,img_index,img_stage,img_barrier,img_next,source,destination,region));
        }
        let library=&self.0.library;
        let copy=direct_command!(library,c"vkCmdCopyImage","vkCmdCopyImage",CopyImage);
        let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let session=CommandSession::begin(&self.0)?;
        for (_,tex_stage,tex_barrier,_,_,img_stage,img_barrier,_,source,destination,region) in &prepared {
            // SAFETY: all owner, exact format, full extent, distinct subresource
            // and directed layout checks completed before native recording.
            unsafe{
                barrier(session.command,*tex_stage,TRANSFER_STAGE,0,0,ptr::null(),0,ptr::null(),1,(tex_barrier as *const ImageBarrier).cast());
                barrier(session.command,*img_stage,TRANSFER_STAGE,0,0,ptr::null(),0,ptr::null(),1,(img_barrier as *const ImageBarrier).cast());
                copy(session.command,*source,TRANSFER_SRC,*destination,TRANSFER_DST,1,region);
            }
        }
        let completed=session.finish(&self.0,||{for copy in copies{std::mem::forget(Rc::clone(copy.texture));std::mem::forget(Rc::clone(copy.image));}std::mem::forget(Rc::clone(&self.0));});
        for (copy,(tex_index,_,_,tex_next,img_index,_,_,img_next,..)) in copies.iter().zip(prepared){
            copy.texture.set_layout(tex_index,if completed.is_ok(){tex_next}else{UNKNOWN});copy.image.layouts[img_index].set(if completed.is_ok(){img_next}else{UNKNOWN});
        }
        completed
    }

    pub(crate) fn copy_shaped_images(&self, source: &Rc<ShapedImage>, destination: &Rc<ShapedImage>, copies: &[crate::native_device::ImageCopyRegion]) -> Result<(), GpuError> {
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &source.context) || !Rc::ptr_eq(&self.0, &destination.context) {
            return Err(GpuError::InvalidDescriptor("foreign shaped image copy"));
        }
        // Caller validates the entire batch: same-image source and destination
        // subresource sets are disjoint, so their layouts and memory never overlap.
        let mut sources = Vec::new();
        let mut destinations = Vec::new();
        let mut regions = Vec::with_capacity(copies.len());
        let offset = |region: crate::image::ImageRegion| [region.origin.x as i32, region.origin.y as i32, region.origin.z as i32];
        for copy in copies {
            let (src, dst) = (copy.source, copy.destination);
            for layer in 0..src.layer_count {
                sources.push(source.transfer_state(src.mip, src.base_layer + layer, TRANSFER_SRC)?);
                destinations.push(destination.transfer_state(dst.mip, dst.base_layer + layer, TRANSFER_DST)?);
            }
            let extent = src.extent;
            let aspect=if source.descriptor.format().has_depth(){2}else{1};
            regions.push(ImageCopy { src_layers: [aspect, src.mip, src.base_layer, src.layer_count], src_offset: offset(src),
                dst_layers: [aspect, dst.mip, dst.base_layer, dst.layer_count], dst_offset: offset(dst),
                extent: [extent.width(), extent.height(), extent.depth()] });
        }
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyImage", "vkCmdCopyImage", CopyImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: independent owned image subresources with matching format/type/extent and correct layouts.
        unsafe {
            for (_, stage, transition, _) in sources.iter().chain(&destinations) {
                barrier(session.command, *stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast());
            }
            copy(session.command, sources[0].2.image, TRANSFER_SRC, destinations[0].2.image, TRANSFER_DST, regions.len() as u32, regions.as_ptr());
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(source)); std::mem::forget(Rc::clone(destination)); std::mem::forget(Rc::clone(&self.0));
        });
        for (index, _, _, _) in sources { source.layouts[index].set(if completed.is_ok() { TRANSFER_SRC } else { UNKNOWN }); }
        for (index, _, _, _) in destinations { destination.layouts[index].set(if completed.is_ok() { TRANSFER_DST } else { UNKNOWN }); }
        completed
    }

    pub(crate) fn generate_shaped_mips(&self, image: &Rc<ShapedImage>) -> Result<(), GpuError> {
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &image.context) { return Err(GpuError::InvalidDescriptor("foreign native image")); }
        let library = &self.0.library;
        let get_format = direct_command!(library, c"vkGetPhysicalDeviceFormatProperties", "vkGetPhysicalDeviceFormatProperties", GetFormatProperties);
        let mut props = FormatProperties::default();
        // SAFETY: live physical device and exact native format structure.
        unsafe { get_format(self.0.physical, offscreen::shaped_format(image.descriptor.format())?, &mut props) };
        const REQUIRED: u32 = 0x400 | 0x800 | 0x1000;
        if props.optimal & REQUIRED != REQUIRED { return Err(GpuError::InvalidDescriptor("native shaped image lacks linear blit support")); }
        let extent = image.descriptor.extent();
        let mut chains = Vec::with_capacity(image.descriptor.layers() as usize);
        for layer in 0..image.descriptor.layers() {
            let (_, stage, base, _) = image.transfer_state(0, layer, TRANSFER_SRC)?;
            let mut steps = Vec::with_capacity((image.descriptor.mips() - 1) as usize);
            for mip in 1..image.descriptor.mips() {
                let (_, stage, dest, _) = image.transfer_state(mip, layer, TRANSFER_DST)?;
                let src = extent.mip(mip - 1)?;
                let dst = extent.mip(mip)?;
                let region = ImageBlit { src_layers: [1, mip - 1, layer, 1],
                    src_offsets: [[0; 3], [src.width() as i32, src.height() as i32, src.depth() as i32]],
                    dst_layers: [1, mip, layer, 1],
                    dst_offsets: [[0; 3], [dst.width() as i32, dst.height() as i32, dst.depth() as i32]] };
                steps.push((stage, dest, region));
            }
            chains.push((stage, base, steps));
        }
        let blit = direct_command!(library, c"vkCmdBlitImage", "vkCmdBlitImage", BlitImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: complete separate mip/layer regions, source initialized before each blit,
        // native filter availability and transfer write/read dependencies.
        unsafe {
            for (stage, base, steps) in chains {
                let handle = base.image;
                barrier(session.command, stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (&base as *const ImageBarrier).cast());
                for (stage, mut dest, region) in steps {
                    barrier(session.command, stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (&dest as *const ImageBarrier).cast());
                    blit(session.command, handle, TRANSFER_SRC, handle, TRANSFER_DST, 1, &region, 1);
                    dest.old_layout = TRANSFER_DST; dest.new_layout = TRANSFER_SRC;
                    dest.src_access = TRANSFER_WRITE; dest.dst_access = TRANSFER_READ;
                    barrier(session.command, TRANSFER_STAGE, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (&dest as *const ImageBarrier).cast());
                }
            }
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(image)); std::mem::forget(Rc::clone(&self.0));
        });
        for layout in &image.layouts { layout.set(if completed.is_ok() { TRANSFER_SRC } else { UNKNOWN }); }
        completed
    }

    pub(crate) fn read_shaped_images(&self, image: &Rc<ShapedImage>, reads: &mut [crate::native_device::ImageRead<'_>]) -> Result<(), GpuError> {
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &image.context) { return Err(GpuError::InvalidDescriptor("foreign native image")); }
        let mut regions = Vec::with_capacity(reads.len());
        let mut transitions = Vec::new();
        let mut total = 0usize;
        for read in reads.iter() {
            let region = read.region;
            let first = image.transfer_state(region.mip, region.base_layer, TRANSFER_SRC)?;
            let (_, _, _, mut copy_region) = first;
            transitions.push(first);
            for layer in region.base_layer + 1..region.base_layer + region.layer_count {
                transitions.push(image.transfer_state(region.mip, layer, TRANSFER_SRC)?);
            }
            let alignment = if image.descriptor.format().block().bytes == 3 { 12 } else { 16 };
            total = total.checked_add(alignment - 1).ok_or(GpuError::SizeOverflow)? / alignment * alignment;
            copy_region.buffer_offset = total as u64;
            total = total.checked_add(read.output.len()).ok_or(GpuError::SizeOverflow)?;
            copy_region.layers[3] = region.layer_count;
            copy_region.offset = [region.origin.x as i32, region.origin.y as i32, region.origin.z as i32];
            copy_region.extent = [region.extent.width(), region.extent.height(), region.extent.depth()];
            regions.push(copy_region);
        }
        if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let staging = self.staging(total)?;
        let buffer = staging.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("shaped readback staging"))?.handle;
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyImageToBuffer", "vkCmdCopyImageToBuffer", CopyFromImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let host = BufferBarrier { s_type: 44, next: ptr::null(), src_access: TRANSFER_WRITE, dst_access: 0x2000,
            src_family: u32::MAX, dst_family: u32::MAX, buffer, offset: 0, size: total as u64 };
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: checked initialized source regions, independent staging ranges and transfer/host synchronization.
        unsafe {
            for (_, stage, transition, _) in &transitions {
                barrier(session.command, *stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast());
            }
            copy(session.command, transitions[0].2.image, TRANSFER_SRC, buffer, regions.len() as u32, regions.as_ptr());
            barrier(session.command, TRANSFER_STAGE, 0x4000, 0, 0, ptr::null(), 1, &host, 0, ptr::null());
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(image)); std::mem::forget(Rc::clone(&staging)); std::mem::forget(Rc::clone(&self.0));
        });
        for (index, _, _, _) in transitions { image.layouts[index].set(if completed.is_ok() { TRANSFER_SRC } else { UNKNOWN }); }
        completed?;
        for (read, region) in reads.iter_mut().zip(&regions) { self.read_buffer(&staging, region.buffer_offset, read.output)?; }
        Ok(())
    }

}

pub(crate) struct ShapedView {
    resource: Option<RawResource>,
    _parent: Rc<ShapedImage>,
}
impl Drop for ShapedView {
    fn drop(&mut self) {
        // SAFETY: unique view, its retained parent device/image still live.
        if let Some(view) = self.resource.take() { unsafe { view.release(self._parent.context.device.as_ptr()) }; }
    }
}

impl PersistentDevice {
    pub(crate) fn create_shaped_image(&self, descriptor: crate::image::ImageDescriptor) -> Result<Rc<ShapedImage>, GpuError> {
        self.0.active()?;
        descriptor.validate_native_baseline()?;
        if let Some(compression) = descriptor.format().compression_family() {
            let family = match compression {
                crate::image::CompressionFamily::Etc2Eac => 0,
                crate::image::CompressionFamily::AstcLdr => 1,
                crate::image::CompressionFamily::Bc => 2,
            };
            if !self.0.compressed_textures[family] { return Err(GpuError::NotImplemented(crate::Backend::Vulkan)); }
        }
        let layouts = (0..descriptor.subresource_count()?).map(|_| Cell::new(UNDEFINED)).collect();
        let allocation = offscreen::allocate_shaped_image(&self.0.library, self.0.physical, self.0.reference(), descriptor)?;
        Ok(Rc::new(ShapedImage { image: Some(allocation.image.into_raw()), memory: Some(allocation.memory.into_raw()),
            descriptor, layouts, context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_shaped_view(&self, image: &Rc<ShapedImage>, descriptor: crate::image::ImageViewDescriptor, format: crate::image::ImageFormat, swizzle: crate::image::ViewSwizzle) -> Result<Rc<ShapedView>, GpuError> {
        use crate::image::{ImageAspect, ImageUsage, ViewDimension};
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &image.context) { return Err(GpuError::InvalidDescriptor("foreign native image")); }
        descriptor.validate(image.descriptor)?;
        image.descriptor.validate_view_format(format)?;
        if image.descriptor.samples()>1&&(!matches!(descriptor.dimension,ViewDimension::D2|ViewDimension::D2Array)||descriptor.base_mip!=0||descriptor.mip_count!=1||!swizzle.is_identity()){return Err(GpuError::InvalidDescriptor("Vulkan multisample selected-layer/array sampled view requires native 2D identity view"));}
        let depth=image.descriptor.format().depth_texture_format().is_some();
        if descriptor.aspect!=if depth{ImageAspect::Depth}else{ImageAspect::Color} || !image.descriptor.usage().contains(ImageUsage::SAMPLED) || depth&&!swizzle.is_identity(){return Err(GpuError::InvalidDescriptor("native shaped view requires compatible sampled color/depth aspect"));}
        let view_type = match descriptor.dimension {
            ViewDimension::D1 => 0, ViewDimension::D2 => 1, ViewDimension::D3 => 2, ViewDimension::Cube => 3,
            ViewDimension::D1Array => 4, ViewDimension::D2Array => 5,
            ViewDimension::CubeArray if self.0.image_cube_array => 6,
            ViewDimension::CubeArray => return Err(GpuError::NotImplemented(crate::Backend::Vulkan)),
        };
        let native_format = offscreen::shaped_format(format)?;
        let get_format = direct_command!(&self.0.library, c"vkGetPhysicalDeviceFormatProperties", "vkGetPhysicalDeviceFormatProperties", GetFormatProperties);
        let mut properties = FormatProperties::default();
        // SAFETY: exact requested view format and owned physical device.
        unsafe { get_format(self.0.physical, native_format, &mut properties) };
        if properties.optimal & 1 == 0 { return Err(GpuError::InvalidDescriptor("native view format lacks sampled usage")); }
        let handle = image.image.as_ref().ok_or(GpuError::InvalidNativeHandle("shaped image"))?.handle;
        use crate::image::ViewChannel::*;
        let components = if swizzle.is_identity() { [0; 4] } else { swizzle.0.map(|channel| match channel {
            Zero => 1, One => 2, Red => 3, Green => 4, Blue => 5, Alpha => 6,
        }) };
        let info = ViewInfo { s_type: 15, next: ptr::null(), flags: 0, image: handle, view_type,
            format: native_format, components,
            range: ViewRange { aspect_mask: if depth{2}else{1}, base_mip_level: descriptor.base_mip, level_count: descriptor.mip_count,
                base_array_layer: descriptor.base_layer, layer_count: descriptor.layer_count } };
        let resource = create!(&self.0.library, self.0.reference(), info, ViewInfo,
            c"vkCreateImageView", "vkCreateImageView", c"vkDestroyImageView", "vkDestroyImageView");
        Ok(Rc::new(ShapedView { resource: Some(resource), _parent: Rc::clone(image) }))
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
            // SAFETY: uniquely owned and no pending normal native command references it.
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


fn address(mode: AddressMode) -> i32 {
    match mode { AddressMode::ClampToEdge => 2, AddressMode::Repeat => 0, AddressMode::MirrorRepeat => 1, AddressMode::ClampToBorder => 3 }
}
fn compare(mode: CompareFunction) -> i32 {
    match mode {
        CompareFunction::Never => 0, CompareFunction::Less => 1, CompareFunction::Equal => 2,
        CompareFunction::LessEqual => 3, CompareFunction::Greater => 4, CompareFunction::NotEqual => 5,
        CompareFunction::GreaterEqual => 6, CompareFunction::Always => 7,
    }
}

impl PersistentDevice {
    /// A short-lived private one-subresource render adapter retaining the
    /// shaped parent; never owns or frees the parent allocation itself.
    pub(crate) fn shaped_subresource_proxy(&self,image:&Rc<ShapedImage>,mip:u32,layer:u32,descriptor:TextureDescriptor)->Result<Rc<PersistentTexture>,GpuError>{
        self.0.active()?;if !Rc::ptr_eq(&self.0,&image.context){return Err(GpuError::InvalidDescriptor("foreign shaped attachment"));}
        let index=image.descriptor.subresource_index(mip,layer)?;let mut layouts=[UNDEFINED;32];layouts[0]=image.layouts[index].get();
        Ok(Rc::new(PersistentTexture{image:None,shaped_attachment:Some(ShapedAttachmentAlias{image:Rc::clone(image),mip,layer,index}),memory:None,
            #[cfg(any(target_os="windows",target_os="android"))] presentation:None,descriptor,layouts:Cell::new(layouts),color_framebuffer:RefCell::new(None),storage_view:RefCell::new(std::collections::BTreeMap::new()),context:Rc::clone(&self.0)}))
    }

    pub(crate) fn owns_shaped_image(&self,image:&ShapedImage)->Result<bool,GpuError>{
        self.0.active()?;Ok(Rc::ptr_eq(&self.0,&image.context))
    }
    pub(crate) fn discard_shaped_image_for_pool(&self,image:&Rc<ShapedImage>)->Result<bool,GpuError>{
        if !self.owns_shaped_image(image)?{return Err(GpuError::InvalidDescriptor("cannot discard foreign shaped image"));}
        if Rc::strong_count(image)!=1||image.image.is_none(){return Ok(false);}
        for layout in &image.layouts{layout.set(UNDEFINED);}Ok(true)
    }

    fn query_native_format_features(&self,format:i32)->Result<crate::native_device::NativeFormatFeatures,GpuError>{
        self.0.active()?;
        let query=direct_command!(&self.0.library,c"vkGetPhysicalDeviceFormatProperties","vkGetPhysicalDeviceFormatProperties",GetFormatProperties);
        let mut props=FormatProperties::default();
        // SAFETY: live selected physical device, admitted native format, live output.
        unsafe{query(self.0.physical,format,&mut props)};
        let has=|bit:u32|props.optimal&bit!=0;
        Ok(crate::native_device::NativeFormatFeatures{sampled:has(1),storage:has(2),color_attachment:has(0x80),color_blend:has(0x100),depth_stencil_attachment:has(0x200),blit_source:has(0x400),blit_destination:has(0x800),linear_filter:has(0x1000)})
    }
    pub(crate) fn query_texture_format_features(&self,format:crate::TextureFormat)->Result<crate::native_device::NativeFormatFeatures,GpuError>{
        self.query_native_format_features(offscreen::native_format(format))
    }
    pub(crate) fn query_image_format_features(&self,format:crate::image::ImageFormat)->Result<crate::native_device::NativeFormatFeatures,GpuError>{
        self.query_native_format_features(offscreen::shaped_format(format)?)
    }

    pub(crate) fn query_texture_configuration(&self,descriptor:TextureDescriptor)->Result<crate::native_device::NativeImageConfigurationSupport,GpuError>{
        self.0.active()?;offscreen::query_texture_configuration(&self.0.library,self.0.physical,descriptor)
    }
    pub(crate) fn query_image_configuration(&self,descriptor:crate::image::ImageDescriptor)->Result<crate::native_device::NativeImageConfigurationSupport,GpuError>{
        self.0.active()?;offscreen::query_shaped_configuration(&self.0.library,self.0.physical,descriptor)
    }

    pub(crate) fn create_texture(&self, descriptor: TextureDescriptor) -> Result<Rc<PersistentTexture>, GpuError> {
        self.0.active()?;
        let allocation = offscreen::allocate_texture(&self.0.library, self.0.physical, self.0.reference(), descriptor)?;
        let image = allocation.image.into_raw();
        let memory = allocation.memory.into_raw();
        Ok(Rc::new(PersistentTexture { image: Some(image), shaped_attachment:None,memory: Some(memory),
            #[cfg(any(target_os = "windows", target_os = "android"))] presentation: None, descriptor,
            layouts: Cell::new([0; 32]), color_framebuffer: RefCell::new(None), storage_view: RefCell::new(std::collections::BTreeMap::new()), context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_view(&self, texture: &Rc<PersistentTexture>, source: TextureDescriptor, view: TextureViewDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
        self.create_view_format(texture,source,view,source.format(),crate::image::ViewSwizzle::IDENTITY)
    }
    pub(crate) fn create_view_format(&self,texture:&Rc<PersistentTexture>,source:TextureDescriptor,view:TextureViewDescriptor,format:crate::TextureFormat,swizzle:crate::image::ViewSwizzle)->Result<Rc<PersistentResource>,GpuError>{
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &texture.context) {
            return Err(GpuError::InvalidDescriptor("resource belongs to another Vulkan device owner"));
        }
        view.validate(source)?;source.validate_view_format(format)?;
        let image = texture.get_image()?;
        if !swizzle.is_identity()&&(view.aspect!=TextureAspect::Color||source.samples()!=1||!source.usage().contains(crate::TextureUsage::SAMPLED)){return Err(GpuError::InvalidDescriptor("swizzle requires sampled single-sample color view"));}
        use crate::image::ViewChannel::*;
        let components=if swizzle.is_identity(){[0;4]}else{swizzle.0.map(|channel|match channel{Zero=>1,One=>2,Red=>3,Green=>4,Blue=>5,Alpha=>6})};
        if format!=source.format(){
            let get_format=direct_command!(&self.0.library,c"vkGetPhysicalDeviceFormatProperties","vkGetPhysicalDeviceFormatProperties",GetFormatProperties);
            let mut props=FormatProperties::default();
            // SAFETY: exact enabled paired color format and live physical device.
            unsafe{get_format(self.0.physical,offscreen::native_format(format),&mut props)};
            if props.optimal&1==0{return Err(GpuError::NotImplemented(crate::Backend::Vulkan));}
        }
        let (actual_mip,actual_layer)=texture.actual_subresource(view.base_mip);
        let info = ViewInfo {
            s_type: 15, next: ptr::null(), flags: 0, image, view_type: 1,
            format: offscreen::native_format(format), components,
            range: ViewRange {
                aspect_mask: match view.aspect { TextureAspect::Color => 1, TextureAspect::Depth => 2, TextureAspect::DepthStencil => 6 },
                base_mip_level: actual_mip, level_count: view.mip_count, base_array_layer: actual_layer, layer_count: 1,
            },
        };
        let resource = create!(&self.0.library, self.0.reference(), info, ViewInfo,
            c"vkCreateImageView", "vkCreateImageView", c"vkDestroyImageView", "vkDestroyImageView");
        Ok(Rc::new(PersistentResource { resource: Some(resource), _parent: Some(Rc::clone(texture)), context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_sampler(&self, descriptor: SamplerDescriptor) -> Result<Rc<PersistentResource>, GpuError> {
        self.0.active()?;
        descriptor.validate()?;
        // Vulkan's required limits specify maxSamplerAnisotropy >= 16 when
        // samplerAnisotropy is supported. The portable descriptor caps at 16.
        // https://docs.vulkan.org/refpages/latest/refpages/source/Required_Limits.html
        if descriptor.anisotropy > 1 && !self.0.sampler_anisotropy {
            return Err(GpuError::NotImplemented(crate::Backend::Vulkan));
        }
        let info = SamplerInfo {
            s_type: 31, next: ptr::null(), flags: 0,
            mag_filter: if descriptor.mag_filter == FilterMode::Linear { 1 } else { 0 },
            min_filter: if descriptor.min_filter == FilterMode::Linear { 1 } else { 0 },
            mip_mode: if descriptor.mip_filter == FilterMode::Linear { 1 } else { 0 },
            address_u: address(descriptor.address_u), address_v: address(descriptor.address_v), address_w: address(descriptor.address_w),
            mip_bias: 0.0, anisotropy_enable: u32::from(descriptor.anisotropy > 1), max_anisotropy: f32::from(descriptor.anisotropy),
            compare_enable: u32::from(descriptor.compare.is_some()), compare_op: descriptor.compare.map_or(0, compare),
            min_lod: descriptor.min_lod, max_lod: descriptor.max_lod, border_color: match descriptor.border_color {
                crate::api::BorderColor::TransparentBlack => 0, crate::api::BorderColor::OpaqueBlack => 2, crate::api::BorderColor::OpaqueWhite => 4,
            }, unnormalized: 0,
        };
        let resource = create!(&self.0.library, self.0.reference(), info, SamplerInfo,
            c"vkCreateSampler", "vkCreateSampler", c"vkDestroySampler", "vkDestroySampler");
        Ok(Rc::new(PersistentResource { resource: Some(resource), _parent: None, context: Rc::clone(&self.0) }))
    }

    pub(crate) fn create_shader(&self, words: &[u32]) -> Result<Rc<PersistentResource>, GpuError> {
        self.0.active()?;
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

#[repr(C)]
struct CommandPoolInfo {
    s_type: i32, next: *const c_void, flags: u32, queue_family_index: u32,
}
#[repr(C)]
struct CommandAllocateInfo {
    s_type: i32, next: *const c_void, pool: Resource, level: i32, count: u32,
}
#[repr(C)]
struct CommandBeginInfo {
    s_type: i32, next: *const c_void, flags: u32, inheritance: *const c_void,
}
#[repr(C)]
struct SubmitInfo {
    s_type: i32, next: *const c_void, wait_count: u32, waits: *const Resource,
    stage_masks: *const u32, command_count: u32, commands: *const Handle,
    signal_count: u32, signals: *const Resource,
}
#[repr(C)]
struct BufferCopy { source: u64, destination: u64, size: u64 }
#[repr(C)]
struct BufferBarrier {
    s_type: i32, next: *const c_void, src_access: u32, dst_access: u32,
    src_family: u32, dst_family: u32, buffer: Resource, offset: u64, size: u64,
}

type CreatePool = unsafe extern "system" fn(Handle, *const CommandPoolInfo, Allocator, *mut Resource) -> i32;
type ResetPool = unsafe extern "system" fn(Handle, Resource, u32) -> i32;
#[repr(C)]
struct CommandFenceInfo { s_type: i32, next: *const c_void, flags: u32 }
type CreateCommandFence = unsafe extern "system" fn(Handle, *const CommandFenceInfo, Allocator, *mut Resource) -> i32;
type ResetCommandFences = unsafe extern "system" fn(Handle, u32, *const Resource) -> i32;
type WaitCommandFences = unsafe extern "system" fn(Handle, u32, *const Resource, u32, u64) -> i32;
type AllocateCommand = unsafe extern "system" fn(Handle, *const CommandAllocateInfo, *mut Handle) -> i32;
type BeginCommand = unsafe extern "system" fn(Handle, *const CommandBeginInfo) -> i32;
type EndCommand = unsafe extern "system" fn(Handle) -> i32;
type QueueSubmit = unsafe extern "system" fn(Handle, u32, *const SubmitInfo, Resource) -> i32;
type WaitIdle = unsafe extern "system" fn(Handle) -> i32;
type FillBuffer = unsafe extern "system" fn(Handle, Resource, u64, u64, u32);
type CopyBuffer = unsafe extern "system" fn(Handle, Resource, Resource, u32, *const BufferCopy);
type PipelineBarrier = unsafe extern "system" fn(Handle, u32, u32, u32, u32, *const c_void, u32, *const BufferBarrier, u32, *const c_void);

/// A reusable, exclusively leased primary command buffer. The context holds
/// at most one known-idle pool; unknown submissions are never returned to it.
struct IdleCommandPool {
    pool: RawResource,
    fence: RawResource,
    command: Handle,
    reset: ResetPool,
    reset_fences: ResetCommandFences,
    wait_fences: WaitCommandFences,
    begin: BeginCommand,
    end: EndCommand,
    submit: QueueSubmit,
    queue_idle: WaitIdle,
    device_idle: WaitIdle,
}
impl IdleCommandPool {
    unsafe fn release(self, device: Handle) {
        // SAFETY: caller established completion or known loss for this pool/fence.
        unsafe { self.fence.release(device); self.pool.release(device); }
    }
}

#[repr(C)]
struct QueryPoolInfo{s_type:i32,next:*const c_void,flags:u32,query_type:i32,count:u32,pipeline_statistics:u32}
type ResetTimestampQueries=unsafe extern "system" fn(Handle,Resource,u32,u32);
type WriteTimestamp=unsafe extern "system" fn(Handle,u32,Resource,u32);
type ReadTimestampQueries=unsafe extern "system" fn(Handle,Resource,u32,u32,usize,*mut c_void,u64,u32)->i32;
struct TimestampCapture{context:Rc<Context>,pool:Option<RawResource>,reset:ResetTimestampQueries,write:WriteTimestamp,read:ReadTimestampQueries,bits:u32}
impl TimestampCapture{
    fn new(context:&Rc<Context>)->Result<Self,GpuError>{
        context.active()?;
        let bits=context.timestamp_valid_bits;
        if !(1..=64).contains(&bits){return Err(GpuError::NotImplemented(crate::Backend::Vulkan));}
        let library=&context.library;let device=context.reference();
        let reset=direct_command!(library,c"vkCmdResetQueryPool","vkCmdResetQueryPool",ResetTimestampQueries);
        let write=direct_command!(library,c"vkCmdWriteTimestamp","vkCmdWriteTimestamp",WriteTimestamp);
        let read=direct_command!(library,c"vkGetQueryPoolResults","vkGetQueryPoolResults",ReadTimestampQueries);
        let info=QueryPoolInfo{s_type:11,next:ptr::null(),flags:0,query_type:2,count:2,pipeline_statistics:0};
        let pool=create!(library,device,info,QueryPoolInfo,c"vkCreateQueryPool","vkCreateQueryPool",c"vkDestroyQueryPool","vkDestroyQueryPool");
        Ok(Self{context:Rc::clone(context),pool:Some(pool),reset,write,read,bits})
    }
    fn start(&self,command:Handle){
        let pool=self.pool.as_ref().expect("owned query pair").handle;
        // SAFETY: exclusive private command and two fresh timestamp queries.
        unsafe{(self.reset)(command,pool,0,2);(self.write)(command,1,pool,0);}
    }
    fn end(&self,command:Handle){
        let pool=self.pool.as_ref().expect("owned query pair").handle;
        // SAFETY: same private command, second query after recorded operations.
        unsafe{(self.write)(command,0x2000,pool,1);}
    }
    fn result(&self)->Result<crate::native_device::NativeGpuTiming,GpuError>{
        let pool=self.pool.as_ref().ok_or(GpuError::InvalidNativeHandle("timestamp query pool"))?.handle;
        let mut values=[0u64;2];
        // SAFETY: caller established queue completion, exactly two owned query
        // values, 64-bit results and correctly sized/aligned local destination.
        result(unsafe{(self.read)(self.context.device.as_ptr(),pool,0,2,std::mem::size_of_val(&values),values.as_mut_ptr().cast(),8,1)})?;
        let mask=u64::MAX>>(64-self.bits);
        Ok(crate::native_device::NativeGpuTiming::VulkanTicks{modular_ticks:values[1].wrapping_sub(values[0])&mask,valid_bits:self.bits})
    }
}
impl Drop for TimestampCapture{
    fn drop(&mut self){if let Some(pool)=self.pool.take(){
        // SAFETY: unsent recording, confirmed completion or known loss only;
        // uncertain submitted work deliberately forgets the capture.
        unsafe{pool.release(self.context.device.as_ptr());}
    }}
}

/// One actual Vulkan submission retaining its command pool, fence, both
/// resources and device until completion. The owner remains exclusive.
pub(crate) struct PersistentBufferCopySubmission{
    context:Rc<Context>,
    idle:Option<IdleCommandPool>,
    buffers:Option<Vec<Rc<PersistentBuffer>>>,
    timestamp:Option<TimestampCapture>,timing:Option<Result<crate::native_device::NativeGpuTiming,GpuError>>,
    error:Option<GpuError>,
}
impl PersistentBufferCopySubmission{
    fn finish_known(&mut self,mut lost:bool){
        if let Some(timestamp)=self.timestamp.take(){let result=if lost{Err(GpuError::NativeError(-4))}else{timestamp.result()};lost|=matches!(result,Err(GpuError::NativeError(-4)));self.timing=Some(result);}
        self.context.state.set(if lost{DeviceState::Lost}else{DeviceState::Active});
        if let Some(idle)=self.idle.take(){
            if lost{
                // SAFETY: known native device loss.
                unsafe{idle.release(self.context.device.as_ptr());}
            }else if let Some(previous)=self.context.idle_command_pool.replace(Some(idle)){
                // SAFETY: both pools are confirmed idle.
                unsafe{previous.release(self.context.device.as_ptr());}
            }
        }
        drop(self.buffers.take());
    }
    fn lost(&mut self)->Result<bool,GpuError>{
        self.error=Some(GpuError::NativeError(-4));self.finish_known(true);Err(GpuError::NativeError(-4))
    }
    fn finish_by_idle(&mut self)->Result<bool,GpuError>{
        let idle=self.idle.as_ref().ok_or(GpuError::InvalidNativeHandle("async command lease"))?;
        // SAFETY: busy owner is exclusive to this submission.
        let queue=unsafe{(idle.queue_idle)(self.context.queue)};
        if queue==-4{return self.lost();}
        if queue!=0{
            // SAFETY: same live exclusive device; completion fallback.
            let device=unsafe{(idle.device_idle)(self.context.device.as_ptr())};
            if device==-4{return self.lost();}
            if device!=0{
                self.context.state.set(DeviceState::Quarantined);
                let _quarantined_lease=self.idle.take(); // raw lease no destructor on uncertain completion
                if let Some(timestamp)=self.timestamp.take(){std::mem::forget(timestamp);self.timing=Some(Err(GpuError::SubmissionCompletionUnknown(device)));}
                if let Some(buffers)=self.buffers.take(){std::mem::forget(buffers);}
                std::mem::forget(Rc::clone(&self.context));
                let error=GpuError::SubmissionCompletionUnknown(device);self.error=Some(error);return Err(error);
            }
        }
        self.finish_known(false);Ok(true)
    }
    pub(crate) fn gpu_timing(&self)->Option<Result<crate::native_device::NativeGpuTiming,GpuError>>{self.timing}
    pub(crate) fn wait(&mut self,timeout_ns:u64)->Result<bool,GpuError>{
        if let Some(error)=self.error{return Err(error);}
        let Some(idle)=self.idle.as_ref()else{return Ok(true);};
        let fence=idle.fence.handle;
        // SAFETY: private fence and retained submit resources.
        let status=unsafe{(idle.wait_fences)(self.context.device.as_ptr(),1,&fence,1,timeout_ns)};
        match status{0=>{self.finish_known(false);Ok(true)},2=>Ok(false),-4=>self.lost(),_=>self.finish_by_idle()}
    }
}
impl Drop for PersistentBufferCopySubmission{
    fn drop(&mut self){
        if self.idle.is_some()&&matches!(self.wait(5_000_000_000),Ok(false)){let _=self.finish_by_idle();}
    }
}

/// One synchronous command batch. Its pool is recycled only after confirmed
/// completion, or when recording was aborted before submitting any work.
struct CommandSession<'a> {
    context: &'a Context,
    retained: Option<IdleCommandPool>,
    command: Handle,
}

impl<'a> CommandSession<'a> {
    fn begin(context: &'a Context) -> Result<Self, GpuError> {
        context.active()?;
        let cached = context.idle_command_pool.borrow_mut().take();
        if let Some(idle) = cached {
            // SAFETY: this exclusive pool was returned only after completion
            // (or unsent recording); reset invalidates all old references.
            let reset = unsafe { (idle.reset)(context.device.as_ptr(), idle.pool.handle, 0) };
            if reset != 0 {
                if reset == -4 { context.state.set(DeviceState::Lost); }
                // SAFETY: no command was submitted from this idle pool.
                unsafe { idle.release(context.device.as_ptr()) };
                return Err(GpuError::NativeError(reset));
            }
            let info = CommandBeginInfo { s_type: 42, next: ptr::null(), flags: 1, inheritance: ptr::null() };
            // SAFETY: reset primary buffer, same queue family and one-time usage.
            let begun = unsafe { (idle.begin)(idle.command, &info) };
            if begun != 0 {
                if begun == -4 { context.state.set(DeviceState::Lost); }
                // SAFETY: this command buffer has not been submitted.
                unsafe { idle.release(context.device.as_ptr()) };
                return Err(GpuError::NativeError(begun));
            }
            return Ok(Self { context, command: idle.command, retained: Some(idle) });
        }
        let library = &context.library;
        let device = context.reference();
        let create = direct_command!(library, c"vkCreateCommandPool", "vkCreateCommandPool", CreatePool);
        let destroy = direct_command!(library, c"vkDestroyCommandPool", "vkDestroyCommandPool", DestroyResource);
        let allocate = direct_command!(library, c"vkAllocateCommandBuffers", "vkAllocateCommandBuffers", AllocateCommand);
        let reset = direct_command!(library, c"vkResetCommandPool", "vkResetCommandPool", ResetPool);
        let create_fence = direct_command!(library, c"vkCreateFence", "vkCreateFence", CreateCommandFence);
        let destroy_fence = direct_command!(library, c"vkDestroyFence", "vkDestroyFence", DestroyResource);
        let reset_fences = direct_command!(library, c"vkResetFences", "vkResetFences", ResetCommandFences);
        let wait_fences = direct_command!(library, c"vkWaitForFences", "vkWaitForFences", WaitCommandFences);
        let begin = direct_command!(library, c"vkBeginCommandBuffer", "vkBeginCommandBuffer", BeginCommand);
        let end = direct_command!(library, c"vkEndCommandBuffer", "vkEndCommandBuffer", EndCommand);
        let submit = direct_command!(library, c"vkQueueSubmit", "vkQueueSubmit", QueueSubmit);
        let queue_idle = direct_command!(library, c"vkQueueWaitIdle", "vkQueueWaitIdle", WaitIdle);
        let device_idle = direct_command!(library, c"vkDeviceWaitIdle", "vkDeviceWaitIdle", WaitIdle);
        let info = CommandPoolInfo { s_type: 39, next: ptr::null(), flags: 1, queue_family_index: context.family };
        let mut pool = NULL_RESOURCE;
        // SAFETY: live persistent device and selected graphics queue family.
        result(unsafe { create(device.as_ptr(), &info, ptr::null(), &mut pool) })?;
        let pool = OwnedResource::new(pool, destroy, device, "vkCreateCommandPool")?;
        let alloc = CommandAllocateInfo { s_type: 40, next: ptr::null(), pool: pool.handle, level: 0, count: 1 };
        let mut command = ptr::null_mut();
        // SAFETY: allocate one primary buffer from the live command pool.
        result(unsafe { allocate(device.as_ptr(), &alloc, &mut command) })?;
        if command.is_null() { return Err(GpuError::InvalidNativeHandle("vkAllocateCommandBuffers")); }
        let info = CommandBeginInfo { s_type: 42, next: ptr::null(), flags: 1, inheritance: ptr::null() };
        // SAFETY: newly allocated primary buffer, one-time usage.
        result(unsafe { begin(command, &info) })?;
        let info = CommandFenceInfo { s_type: 8, next: ptr::null(), flags: 0 };
        let mut fence = NULL_RESOURCE;
        // SAFETY: live parent device and unsignaled private fence.
        result(unsafe { create_fence(device.as_ptr(), &info, ptr::null(), &mut fence) })?;
        let fence = OwnedResource::new(fence, destroy_fence, device, "command completion fence")?;
        Ok(Self { context, command, retained: Some(IdleCommandPool { pool: pool.into_raw(), fence: fence.into_raw(), command,
            reset, reset_fences, wait_fences, begin, end, submit, queue_idle, device_idle }) })
    }

    /// If neither native wait establishes completion, the provided closure must
    /// quarantine every referenced resource owner and the parent context.
    fn submit_owned_buffer_commands(mut self,context:&Rc<Context>,buffers:Vec<Rc<PersistentBuffer>>,timestamp:Option<TimestampCapture>)->Result<PersistentBufferCopySubmission,GpuError>{
        if !std::ptr::eq(self.context,context.as_ref()){return Err(GpuError::InvalidDescriptor("async session device mismatch"));}
        let idle=self.retained.as_ref().ok_or(GpuError::InvalidNativeHandle("async command lease"))?;
        // SAFETY: private recording complete; fence previous use known idle.
        let ended=unsafe{(idle.end)(self.command)};
        if ended==-4{context.state.set(DeviceState::Lost);}
        result(ended)?;
        let fence=idle.fence.handle;
        let reset=unsafe{(idle.reset_fences)(context.device.as_ptr(),1,&fence)};
        if reset==-4{context.state.set(DeviceState::Lost);}
        result(reset)?;
        let info=SubmitInfo{s_type:4,next:ptr::null(),wait_count:0,waits:ptr::null(),stage_masks:ptr::null(),command_count:1,commands:&self.command,signal_count:0,signals:ptr::null()};
        // SAFETY: exclusive queue; resource Rc owners retained in ticket.
        let status=unsafe{(idle.submit)(context.queue,1,&info,fence)};
        if status==-4{context.state.set(DeviceState::Lost);return Err(GpuError::NativeError(status));}
        if status!=0{
            // Failed submit must not wait on unsignaled fence.
            let queued=unsafe{(idle.queue_idle)(context.queue)};
            if queued==-4{context.state.set(DeviceState::Lost);return Err(GpuError::NativeError(queued));}
            if queued!=0{
                let fallback=unsafe{(idle.device_idle)(context.device.as_ptr())};
                if fallback==-4{context.state.set(DeviceState::Lost);return Err(GpuError::NativeError(fallback));}
                if fallback!=0{
                    context.state.set(DeviceState::Quarantined);let _quarantined_lease=self.retained.take();
                    std::mem::forget(buffers);std::mem::forget(timestamp);std::mem::forget(Rc::clone(context));
                    return Err(GpuError::SubmissionCompletionUnknown(fallback));
                }
            }
            return Err(GpuError::NativeError(status));
        }
        context.state.set(DeviceState::Busy);
        Ok(PersistentBufferCopySubmission{context:Rc::clone(context),idle:self.retained.take(),buffers:Some(buffers),timestamp,timing:None,error:None})
    }

    fn finish(mut self, context: &Context, quarantine: impl FnOnce()) -> Result<(), GpuError> {
        if !std::ptr::eq(context, self.context) { return Err(GpuError::InvalidDescriptor("command session belongs to another device")); }
        let idle = self.retained.as_ref().ok_or(GpuError::InvalidNativeHandle("command pool lease"))?;
        // SAFETY: all recording completed; no work submitted yet.
        let ended = unsafe { (idle.end)(self.command) };
        if ended == -4 { context.state.set(DeviceState::Lost); }
        result(ended)?;
        let fence = idle.fence.handle;
        // SAFETY: previous successful submissions were fence/idle-waited and
        // aborted recordings never submitted. This private fence is known idle.
        let reset = unsafe { (idle.reset_fences)(context.device.as_ptr(), 1, &fence) };
        if reset == -4 { context.state.set(DeviceState::Lost); }
        result(reset)?;
        let info = SubmitInfo {
            s_type: 4, next: ptr::null(), wait_count: 0, waits: ptr::null(), stage_masks: ptr::null(),
            command_count: 1, commands: &self.command, signal_count: 0, signals: ptr::null(),
        };
        // SAFETY: context is thread-local, queue access exclusive; command and
        // referenced resources remain live. The submit fence starts unsignaled.
        let submitted = unsafe { (idle.submit)(context.queue, 1, &info, fence) };
        if submitted == -4 { context.state.set(DeviceState::Lost); return Err(GpuError::NativeError(submitted)); }
        let waited = if submitted == 0 {
            // SAFETY: successful submit owns this fence until it signals.
            unsafe { (idle.wait_fences)(context.device.as_ptr(), 1, &fence, 1, 5_000_000_000) }
        } else {
            // A failed submission must not wait for an unsignaled fence.
            submitted
        };
        if submitted == 0 && waited == 0 { return Ok(()); }
        if waited == -4 { context.state.set(DeviceState::Lost); return Err(GpuError::NativeError(waited)); }
        // Fence wait/submit failed. Fall back to the known queue/device idle
        // completion policy rather than recycle an uncertain command or fence.
        // SAFETY: exclusive queue retained by this same live device.
        let queued = unsafe { (idle.queue_idle)(context.queue) };
        if queued == -4 { context.state.set(DeviceState::Lost); return Err(GpuError::NativeError(queued)); }
        if queued != 0 {
            // SAFETY: same exclusive live device.
            let fallback = unsafe { (idle.device_idle)(context.device.as_ptr()) };
            if fallback == -4 { context.state.set(DeviceState::Lost); return Err(GpuError::NativeError(fallback)); }
            if fallback != 0 {
                context.state.set(DeviceState::Quarantined);
                // Raw owners have no destructor. Remove them from the return
                // path without resetting/freeing potentially submitted work.
                let _quarantined_pool = self.retained.take();
                quarantine();
                return Err(GpuError::SubmissionCompletionUnknown(fallback));
            }
        }
        // Queue/device idle has established completion. A successful submit is
        // now complete even if the original fence wait temporarily failed.
        result(submitted)
    }
}

impl Drop for CommandSession<'_> {
    fn drop(&mut self) {
        let Some(idle) = self.retained.take() else { return; };
        match self.context.state.get() {
            DeviceState::Active => {
                let previous = self.context.idle_command_pool.replace(Some(idle));
                if let Some(previous) = previous {
                    // SAFETY: previous pool was already idle; keep only one.
                    unsafe { previous.release(self.context.device.as_ptr()) };
                }
            }
            DeviceState::Lost => {
                // SAFETY: known device loss, same native resource destruction policy.
                unsafe { idle.release(self.context.device.as_ptr()) };
            }
            DeviceState::Busy | DeviceState::Quarantined => {
                // No native call on a quarantined completion path. Raw pool
                // ownership is intentionally retained by the device.
            }
        }
    }
}

impl PersistentDevice {
    fn zero_device_buffer(&self, resource: &Rc<PersistentBuffer>, size: u64) -> Result<(), GpuError> {
        self.check(resource, 0, usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?)?;
        let buffer = resource.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("device-local buffer"))?.handle;
        let library = &self.0.library;
        let fill = direct_command!(library, c"vkCmdFillBuffer", "vkCmdFillBuffer", FillBuffer);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        let dependency = BufferBarrier { s_type: 44, next: ptr::null(), src_access: 0x1000,
            dst_access: 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40 | 0x800 | 0x1000,
            src_family: u32::MAX, dst_family: u32::MAX, buffer, offset: 0, size };
        // SAFETY: owned transfer-destination buffer and checked aligned full size.
        unsafe {
            fill(session.command, buffer, 0, size, 0);
            barrier(session.command, 0x1000, 0x10000, 0, 0, ptr::null(), 1, &dependency, 0, ptr::null());
        }
        session.finish(&self.0, || { std::mem::forget(Rc::clone(resource)); std::mem::forget(Rc::clone(&self.0)); })
    }

    pub(crate) fn fill_buffer_regions(&self, buffer: &Rc<PersistentBuffer>, regions: &[crate::native_device::BufferFillRegion]) -> Result<(), GpuError> {
        let mut first = u64::MAX; let mut last = 0;
        for region in regions {
            self.check(buffer, region.offset, usize::try_from(region.size).map_err(|_| GpuError::SizeOverflow)?)?;
            first = first.min(region.offset); last = last.max(region.offset + region.size);
        }
        let handle = buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("fill destination buffer"))?.handle;
        let library = &self.0.library;
        let fill = direct_command!(library, c"vkCmdFillBuffer", "vkCmdFillBuffer", FillBuffer);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        let dependency = BufferBarrier { s_type: 44, next: ptr::null(), src_access: 0x1000,
            dst_access: 0x2000 | 0x800 | 0x1000 | 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40,
            src_family: u32::MAX, dst_family: u32::MAX, buffer: handle, offset: first, size: last - first };
        // SAFETY: owned destination and validated independent bounded aligned ranges; fill uses a repeated byte pattern only.
        unsafe {
            for region in regions { fill(session.command, handle, region.offset, region.size, u32::from_ne_bytes([region.value; 4])); }
            barrier(session.command, TRANSFER_STAGE, 0x10000 | 0x4000, 0, 0, ptr::null(), 1, &dependency, 0, ptr::null());
        }
        session.finish(&self.0, || { std::mem::forget(Rc::clone(buffer)); std::mem::forget(Rc::clone(&self.0)); })
    }

    pub(crate) fn copy_buffer_batch(&self, source: &Rc<PersistentBuffer>, destination: &Rc<PersistentBuffer>,
        regions: &[crate::native_device::BufferCopyRegion]) -> Result<(), GpuError> {
        let mut copies = Vec::with_capacity(regions.len());
        let mut first = u64::MAX;
        let mut last = 0;
        for region in regions {
            let length = usize::try_from(region.size).map_err(|_| GpuError::SizeOverflow)?;
            self.check(source, region.source_offset, length)?;
            self.check(destination, region.destination_offset, length)?;
            first = first.min(region.destination_offset);
            last = last.max(region.destination_offset + region.size);
            copies.push(BufferCopy { source: region.source_offset, destination: region.destination_offset, size: region.size });
        }
        let src = source.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("batch source"))?.handle;
        let dst = destination.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("batch destination"))?.handle;
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyBuffer", "vkCmdCopyBuffer", CopyBuffer);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        let dependency = BufferBarrier { s_type: 44, next: ptr::null(), src_access: 0x1000,
            dst_access: 0x2000 | 0x800 | 0x1000 | 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40,
            src_family: u32::MAX, dst_family: u32::MAX, buffer: dst, offset: first, size: last - first };
        // SAFETY: validated disjoint destinations and for same-resource batches disjoint source/destination interval sets.
        unsafe {
            copy(session.command, src, dst, copies.len() as u32, copies.as_ptr());
            barrier(session.command, 0x1000, 0x10000 | 0x4000, 0, 0, ptr::null(), 1, &dependency, 0, ptr::null());
        }
        session.finish(&self.0, || {
            std::mem::forget(Rc::clone(source)); std::mem::forget(Rc::clone(destination)); std::mem::forget(Rc::clone(&self.0));
        })
    }

    pub(crate) fn copy_buffer_async(&self,source:&Rc<PersistentBuffer>,source_offset:u64,destination:&Rc<PersistentBuffer>,destination_offset:u64,size:u64)->Result<PersistentBufferCopySubmission,GpuError>{
        self.copy_buffer_batch_async(source,destination,&[crate::native_device::BufferCopyRegion{source_offset,destination_offset,size}])
    }

    pub(crate) fn copy_buffer_batch_async(&self,source:&Rc<PersistentBuffer>,destination:&Rc<PersistentBuffer>,regions:&[crate::native_device::BufferCopyRegion])->Result<PersistentBufferCopySubmission,GpuError>{
        #[cfg(any(target_os="windows",target_os="android"))]
        if self.0.presentation_claimed.get(){return Err(GpuError::DeviceBusy);}
        if regions.is_empty()||regions.len()>4096{return Err(GpuError::InvalidDescriptor("async copy batch count"));}
        let mut copies=Vec::with_capacity(regions.len());let mut first=u64::MAX;let mut last=0;
        for region in regions{
            let length=usize::try_from(region.size).map_err(|_|GpuError::SizeOverflow)?;
            self.check(source,region.source_offset,length)?;self.check(destination,region.destination_offset,length)?;
            first=first.min(region.destination_offset);last=last.max(region.destination_offset+region.size);
            copies.push(BufferCopy{source:region.source_offset,destination:region.destination_offset,size:region.size});
        }
        let source_handle=source.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("async source buffer"))?.handle;
        let destination_handle=destination.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("async destination buffer"))?.handle;
        let library=&self.0.library;
        let copy=direct_command!(library,c"vkCmdCopyBuffer","vkCmdCopyBuffer",CopyBuffer);
        let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let session=CommandSession::begin(&self.0)?;
        let dependency=BufferBarrier{s_type:44,next:ptr::null(),src_access:0x1000,dst_access:0x2000|0x800|0x1000|0x1|0x2|0x4|0x8|0x20|0x40,src_family:u32::MAX,dst_family:u32::MAX,buffer:destination_handle,offset:first,size:last-first};
        // SAFETY: checked disjoint destination spans; same-buffer read/write
        // sets entirely disjoint. Both owners retained until completion.
        unsafe{
            copy(session.command,source_handle,destination_handle,copies.len() as u32,copies.as_ptr());
            barrier(session.command,0x1000,0x10000|0x4000,0,0,ptr::null(),1,&dependency,0,ptr::null());
        }
        session.submit_owned_buffer_commands(&self.0,vec![Rc::clone(source),Rc::clone(destination)],None)
    }
    pub(crate) fn copy_buffer(&self, source: &Rc<PersistentBuffer>, source_offset: u64,
        destination: &Rc<PersistentBuffer>, destination_offset: u64, size: u64) -> Result<(), GpuError> {
        let length = usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?;
        self.check(source, source_offset, length)?;
        self.check(destination, destination_offset, length)?;
        let source_resource = source.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("persistent source buffer"))?;
        let destination_resource = destination.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("persistent destination buffer"))?;
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyBuffer", "vkCmdCopyBuffer", CopyBuffer);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        let region = BufferCopy { source: source_offset, destination: destination_offset, size };
        let to_host = BufferBarrier {
            s_type: 44, next: ptr::null(), src_access: 0x1000, // TRANSFER_WRITE
            dst_access: 0x2000 | 0x800 | 0x1000 | 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40, // host, transfer, graphics/compute reads
            src_family: u32::MAX, dst_family: u32::MAX,
            buffer: destination_resource.handle, offset: destination_offset, size,
        };
        // SAFETY: public portable copy validation checked direction, ranges,
        // disjoint same-buffer copies and alignment. Coherent host writes
        // precede queue submission; the barrier publishes destination writes.
        unsafe {
            copy(session.command, source_resource.handle, destination_resource.handle, 1, &region);
            barrier(session.command, 0x1000, 0x10000 | 0x4000, 0, 0, ptr::null(), 1, &to_host, 0, ptr::null());
        }
        session.finish(&self.0, || {
            // Keep pending resources and loader/device alive if driver waits
            // cannot establish retirement. Further operations are rejected.
            std::mem::forget(Rc::clone(source));
            std::mem::forget(Rc::clone(destination));
            std::mem::forget(Rc::clone(&self.0));
        })
    }
}

#[repr(C)]
struct ImageRange {
    aspect_mask: u32, base_mip: u32, mip_count: u32,
    base_layer: u32, layer_count: u32,
}
#[repr(C)]
struct ImageBarrier {
    s_type: i32, next: *const c_void, src_access: u32, dst_access: u32,
    old_layout: i32, new_layout: i32, src_family: u32, dst_family: u32,
    image: Resource, range: ImageRange,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct BufferImageCopy {
    buffer_offset: u64, row_length: u32, image_height: u32,
    layers: [u32; 4], offset: [i32; 3], extent: [u32; 3],
}
type CopyToImage = unsafe extern "system" fn(Handle, Resource, Resource, i32, u32, *const BufferImageCopy);
type CopyFromImage = unsafe extern "system" fn(Handle, Resource, i32, Resource, u32, *const BufferImageCopy);
#[repr(C)]
struct ImageCopy {
    src_layers: [u32; 4], src_offset: [i32; 3], dst_layers: [u32; 4], dst_offset: [i32; 3], extent: [u32; 3],
}
#[repr(C)]
struct ImageBlit {
    src_layers: [u32; 4], src_offsets: [[i32; 3]; 2],
    dst_layers: [u32; 4], dst_offsets: [[i32; 3]; 2],
}
type CopyImage = unsafe extern "system" fn(Handle, Resource, i32, Resource, i32, u32, *const ImageCopy);
type BlitImage = unsafe extern "system" fn(Handle, Resource, i32, Resource, i32, u32, *const ImageBlit, i32);
type ClearImage = unsafe extern "system" fn(Handle, Resource, i32, *const [f32; 4], u32, *const ImageRange);

const UNDEFINED: i32 = 0;
const PRESENT_SRC: i32 = 1000001002;
const TRANSFER_SRC: i32 = 6;
const TRANSFER_DST: i32 = 7;
const GENERAL: i32 = 1;
const COMPUTE_STAGE: u32 = 0x800;
const COMPUTE_ACCESS: u32 = 0x20 | 0x40;
const COLOR_ATTACHMENT: i32 = 2;
const DEPTH_ATTACHMENT: i32 = 3;
const DEPTH_STAGE: u32 = 0x100 | 0x200;
const DEPTH_ACCESS: u32 = 0x200 | 0x400;
const SHADER_READ: i32 = 5;
const SHADER_STAGE: u32 = 0x8 | 0x80;
const SHADER_READ_ACCESS: u32 = 0x20;
const COLOR_STAGE: u32 = 0x400;
const COLOR_WRITE: u32 = 0x100;
const COLOR_ACCESS: u32 = 0x80 | COLOR_WRITE;
const UNKNOWN: i32 = -1;
const TRANSFER_READ: u32 = 0x800;
const TRANSFER_WRITE: u32 = 0x1000;
const TRANSFER_STAGE: u32 = 0x1000;

impl PersistentTexture {
    fn mip_index(&self, mip: u32) -> Result<usize, GpuError> {
        if mip >= self.descriptor.mip_levels() { return Err(GpuError::InvalidDescriptor("texture mip outside resource")); }
        Ok(mip as usize)
    }
    fn set_layout(&self, mip: usize, layout: i32) {
        if let Some(alias)=&self.shaped_attachment{alias.image.layouts[alias.index].set(layout);}
        let mut states = self.layouts.get();
        states[mip] = layout;
        self.layouts.set(states);
    }
    fn actual_subresource(&self,mip:u32)->(u32,u32){self.shaped_attachment.as_ref().map_or((mip,0),|alias|(alias.mip,alias.layer))}
    fn get_image(&self) -> Result<Resource, GpuError> {
        if let Some(image) = &self.image { return Ok(image.handle); }
        if let Some(alias)=&self.shaped_attachment{return alias.image.image.as_ref().map(|image|image.handle).ok_or(GpuError::InvalidNativeHandle("shaped attachment image"));}
        #[cfg(any(target_os = "windows", target_os = "android"))]
        if let Some((image, _owner)) = &self.presentation { return Ok(*image); }
        Err(GpuError::InvalidNativeHandle("persistent texture image"))
    }

    fn transition(&self, mip: u32, next: i32) -> Result<(usize, u32, ImageBarrier), GpuError> {
        let index = self.mip_index(mip)?;
        let previous = self.layouts.get()[index];
        self.transition_from(mip, index, previous, next)
    }
    fn transition_from(&self, mip: u32, index: usize, previous: i32, next: i32) -> Result<(usize, u32, ImageBarrier), GpuError> {
        let (stage, access) = match previous {
            UNDEFINED => (1, 0),
            GENERAL => (COMPUTE_STAGE, COMPUTE_ACCESS),
            TRANSFER_DST => (TRANSFER_STAGE, TRANSFER_WRITE),
            TRANSFER_SRC => (TRANSFER_STAGE, TRANSFER_READ),
            COLOR_ATTACHMENT => (COLOR_STAGE, COLOR_WRITE),
            DEPTH_ATTACHMENT => (DEPTH_STAGE, DEPTH_ACCESS),
            SHADER_READ => (SHADER_STAGE, SHADER_READ_ACCESS),
            _ => return Err(GpuError::InvalidDescriptor("texture layout unknown after failed submission")),
        };
        if matches!(next, TRANSFER_SRC | SHADER_READ) && previous == UNDEFINED {
            return Err(GpuError::InvalidDescriptor("cannot read uninitialized texture mip"));
        }
        let (actual_mip,actual_layer)=self.actual_subresource(mip);
        let destination_access = match next { GENERAL => COMPUTE_ACCESS, TRANSFER_SRC => TRANSFER_READ, COLOR_ATTACHMENT => COLOR_ACCESS, DEPTH_ATTACHMENT => DEPTH_ACCESS, SHADER_READ => SHADER_READ_ACCESS, _ => TRANSFER_WRITE };
        Ok((index, stage, ImageBarrier {
            s_type: 45, next: ptr::null(), src_access: access, dst_access: destination_access,
            old_layout: previous, new_layout: next, src_family: u32::MAX, dst_family: u32::MAX,
            image: self.get_image()?, range: ImageRange { aspect_mask: if self.descriptor.format().has_stencil() { 6 } else if self.descriptor.format().is_depth() { 2 } else { 1 }, base_mip: actual_mip, mip_count: 1,
                base_layer: actual_layer, layer_count: 1 },
        }))
    }

    fn copy_region(&self, region: crate::native_device::ColorRegion) -> Result<BufferImageCopy, GpuError> {
        region.validate(self.descriptor)?;
        Ok(BufferImageCopy { buffer_offset: 0, row_length: 0, image_height: 0,
            layers: [1, region.mip, 0, 1], offset: [region.x as i32, region.y as i32, 0], extent: [region.extent.width(), region.extent.height(), 1] })
    }
}

impl PersistentDevice {
    pub(crate) fn owns_texture(&self,texture:&PersistentTexture)->Result<bool,GpuError>{
        self.0.active()?;Ok(Rc::ptr_eq(&self.0,&texture.context))
    }
    pub(crate) fn discard_texture_for_pool(&self,texture:&Rc<PersistentTexture>)->Result<bool,GpuError>{
        self.texture_owner(texture)?;
        if Rc::strong_count(texture)!=1||texture.image.is_none()||texture.shaped_attachment.is_some(){return Ok(false);}
        // All prior ordinary commands completed synchronously. The next
        // transition may use UNDEFINED as old layout to discard payload.
        texture.layouts.set([UNDEFINED;32]);Ok(true)
    }

    fn texture_owner(&self, texture: &PersistentTexture) -> Result<(), GpuError> {
        self.0.active()?;
        if !Rc::ptr_eq(&self.0, &texture.context) {
            return Err(GpuError::InvalidDescriptor("resource belongs to another Vulkan device owner"));
        }
        Ok(())
    }

    pub(crate) fn staging(&self, bytes: usize) -> Result<Rc<PersistentBuffer>, GpuError> {
        self.0.active()?;
        // The cache lives beside (not inside) Context: its buffer may retain
        // Context without creating a cycle. Only exclusive idle staging is
        // reused, and large one-off transfers do not inflate the cache.
        const LIMIT: usize = 32 * 1024 * 1024;
        let mut cache = self.1.borrow_mut();
        if let Some(buffer) = cache.as_ref() {
            if Rc::strong_count(buffer) == 1 && buffer.size >= bytes && bytes != 0 {
                return Ok(Rc::clone(buffer));
            }
        }
        let reusable = bytes != 0 && bytes <= LIMIT && cache.as_ref().is_none_or(|buffer| Rc::strong_count(buffer) == 1);
        let capacity = if reusable { bytes.max(4096).next_power_of_two() } else { bytes };
        let staging = self.create_buffer(BufferDescriptor::new(u64::try_from(capacity).map_err(|_| GpuError::SizeOverflow)?,
            BufferUsage::COPY_SOURCE | BufferUsage::COPY_DESTINATION)?)?;
        if reusable { *cache = Some(Rc::clone(&staging)); }
        Ok(staging)
    }

    pub(crate) fn upload_texture_regions(&self, texture: &Rc<PersistentTexture>, uploads: &[crate::native_device::ColorUpload<'_>]) -> Result<(), GpuError> {
        self.texture_owner(texture)?;
        let mut prepared = Vec::with_capacity(uploads.len());
        let mut regions = Vec::with_capacity(uploads.len());
        let mut total = 0usize;
        for upload in uploads {
            let region = upload.region;
            let transition = texture.transition(region.mip, TRANSFER_DST)?;
            if !region.validate(texture.descriptor)? && texture.layouts.get()[transition.0] == UNDEFINED {
                return Err(GpuError::InvalidDescriptor("partial upload requires initialized texture mip"));
            }
            let mut copy_region = texture.copy_region(region)?;
            // All admitted color texel widths divide sixteen, which also satisfies the four-byte buffer offset rule.
            total = total.checked_add(15).ok_or(GpuError::SizeOverflow)? & !15;
            copy_region.buffer_offset = total as u64;
            total = total.checked_add(upload.bytes.len()).ok_or(GpuError::SizeOverflow)?;
            prepared.push(transition);
            regions.push(copy_region);
        }
        if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let staging = self.staging(total)?;
        for (upload, region) in uploads.iter().zip(&regions) { self.write_buffer(&staging, region.buffer_offset, upload.bytes)?; }
        let staging_handle = staging.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("texture staging buffer"))?.handle;
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyBufferToImage", "vkCmdCopyBufferToImage", CopyToImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: all distinct checked color mips transition before native copies from initialized, aligned staging slices.
        unsafe {
            for (_, source_stage, image_barrier) in &prepared {
                barrier(session.command, *source_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (image_barrier as *const ImageBarrier).cast());
            }
            copy(session.command, staging_handle, prepared[0].2.image, TRANSFER_DST, regions.len() as u32, regions.as_ptr());
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(texture)); std::mem::forget(Rc::clone(&staging)); std::mem::forget(Rc::clone(&self.0));
        });
        for (index, _, _) in prepared { texture.set_layout(index, if completed.is_ok() { TRANSFER_DST } else { UNKNOWN }); }
        completed
    }

    pub(crate) fn read_texture_regions(&self, texture: &Rc<PersistentTexture>, reads: &mut [crate::native_device::ColorRead<'_>]) -> Result<(), GpuError> {
        self.texture_owner(texture)?;
        let mut prepared = Vec::with_capacity(reads.len());
        let mut regions = Vec::with_capacity(reads.len());
        let mut total = 0usize;
        for read in reads.iter() {
            let region = read.region;
            // Transition rejects an uninitialized or unknown source mip.
            prepared.push(texture.transition(region.mip, TRANSFER_SRC)?);
            let mut copy_region = texture.copy_region(region)?;
            total = total.checked_add(15).ok_or(GpuError::SizeOverflow)? & !15;
            copy_region.buffer_offset = total as u64;
            total = total.checked_add(read.output.len()).ok_or(GpuError::SizeOverflow)?;
            regions.push(copy_region);
        }
        if total > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        let staging = self.staging(total)?;
        let buffer = staging.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("texture readback staging"))?.handle;
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyImageToBuffer", "vkCmdCopyImageToBuffer", CopyFromImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let host = BufferBarrier { s_type: 44, next: ptr::null(), src_access: TRANSFER_WRITE, dst_access: 0x2000,
            src_family: u32::MAX, dst_family: u32::MAX, buffer, offset: 0, size: total as u64 };
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: initialized distinct mips, disjoint staging ranges, and native transfer-to-host dependency before any read.
        unsafe {
            for (_, source_stage, image_barrier) in &prepared {
                barrier(session.command, *source_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (image_barrier as *const ImageBarrier).cast());
            }
            copy(session.command, prepared[0].2.image, TRANSFER_SRC, buffer, regions.len() as u32, regions.as_ptr());
            barrier(session.command, TRANSFER_STAGE, 0x4000, 0, 0, ptr::null(), 1, &host, 0, ptr::null());
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(texture)); std::mem::forget(Rc::clone(&staging)); std::mem::forget(Rc::clone(&self.0));
        });
        for (index, _, _) in prepared { texture.set_layout(index, if completed.is_ok() { TRANSFER_SRC } else { UNKNOWN }); }
        completed?;
        for (read, region) in reads.iter_mut().zip(&regions) { self.read_buffer(&staging, region.buffer_offset, read.output)?; }
        Ok(())
    }

    pub(crate) fn resolve_color_attachments(&self,pairs:&[crate::native_device::PreparedColorResolve<'_,PersistentTexture>])->Result<(),GpuError>{
        let library=&self.0.library;let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let mut prepared=Vec::with_capacity(pairs.len());
        for &(source,src_mip,destination,dst_mip) in pairs{
            self.texture_owner(source)?;self.texture_owner(destination)?;
            if source.layouts.get()[source.mip_index(src_mip)?]==UNDEFINED{return Err(GpuError::InvalidDescriptor("color resolve requires initialized source"));}
            let extent=source.descriptor.extent().mip(src_mip)?;
            let src_view=self.create_view(source, source.descriptor,TextureViewDescriptor{base_mip:src_mip,mip_count:1,aspect:TextureAspect::Color})?;
            let dst_view=self.create_view(destination,destination.descriptor,TextureViewDescriptor{base_mip:dst_mip,mip_count:1,aspect:TextureAspect::Color})?;
            let pass=Rc::new(offscreen::triangle::color_resolve_pass(library,self.0.reference(),source.descriptor)?);
            let framebuffer=Rc::new(offscreen::triangle::graph_framebuffer(library,self.0.reference(),pass.handle,&[src_view.handle()?,dst_view.handle()?],extent)?);
            let a=source.transition(src_mip,COLOR_ATTACHMENT)?;let b=destination.transition(dst_mip,COLOR_ATTACHMENT)?;
            prepared.push((framebuffer,pass,src_view,dst_view,source,destination,a,b,extent));
        }
        let session=CommandSession::begin(&self.0)?;
        for (framebuffer,pass,_,_,_,_,(_,src_stage,src),(_,dst_stage,dst),extent) in &prepared{
            // SAFETY: checked native ownership, sample counts and disjoint attachment subresources.
            unsafe{barrier(session.command,*src_stage,COLOR_STAGE,0,0,ptr::null(),0,ptr::null(),1,(src as *const ImageBarrier).cast());barrier(session.command,*dst_stage,COLOR_STAGE,0,0,ptr::null(),0,ptr::null(),1,(dst as *const ImageBarrier).cast());}
            offscreen::triangle::record_color_resolve(library,session.command,pass.handle,framebuffer.handle,*extent)?;
        }
        let completed=session.finish(&self.0,||{
            for (framebuffer,pass,src_view,dst_view,source,destination,..) in &prepared{std::mem::forget(Rc::clone(framebuffer));std::mem::forget(Rc::clone(pass));std::mem::forget(Rc::clone(src_view));std::mem::forget(Rc::clone(dst_view));std::mem::forget(Rc::clone(source));std::mem::forget(Rc::clone(destination));}
            std::mem::forget(Rc::clone(&self.0));
        });
        for (_,_,_,_,source,destination,(a,_,_),(b,_,_),_) in prepared{let layout=if completed.is_ok(){COLOR_ATTACHMENT}else{UNKNOWN};source.set_layout(a,layout);destination.set_layout(b,layout);}completed
    }

    pub(crate) fn clear_color_attachments(&self,clears:&[(&Rc<PersistentTexture>,u32,[f32;4])])->Result<(),GpuError>{
        let library=&self.0.library;
        let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let mut prepared=Vec::with_capacity(clears.len());
        for &(texture,mip,color) in clears{
            self.texture_owner(texture)?;let descriptor=texture.descriptor;let extent=descriptor.extent().mip(mip)?;
            let view=self.create_view(texture,descriptor,TextureViewDescriptor{base_mip:mip,mip_count:1,aspect:TextureAspect::Color})?;
            let pass=Rc::new(offscreen::triangle::color_clear_pass(library,self.0.reference(),descriptor)?);
            let framebuffer=Rc::new(offscreen::triangle::graph_framebuffer(library,self.0.reference(),pass.handle,&[view.handle()?],extent)?);
            let transition=texture.transition(mip,COLOR_ATTACHMENT)?;
            prepared.push((framebuffer,pass,view,texture,transition,extent,color));
        }
        let session=CommandSession::begin(&self.0)?;
        for (framebuffer,pass,_,_,(_,stage,transition),extent,color) in &prepared{
            // SAFETY: complete validated attachment layouts and native owners.
            unsafe{barrier(session.command,*stage,COLOR_STAGE,0,0,ptr::null(),0,ptr::null(),1,(transition as *const ImageBarrier).cast())};
            offscreen::triangle::record_color_clear(library,session.command,pass.handle,framebuffer.handle,*extent,*color)?;
        }
        let completed=session.finish(&self.0,||{
            for (framebuffer,pass,view,texture,..) in &prepared{std::mem::forget(Rc::clone(framebuffer));std::mem::forget(Rc::clone(pass));std::mem::forget(Rc::clone(view));std::mem::forget(Rc::clone(texture));}
            std::mem::forget(Rc::clone(&self.0));
        });
        for (_,_,_,texture,(index,_,_),..) in prepared{texture.set_layout(index,if completed.is_ok(){COLOR_ATTACHMENT}else{UNKNOWN});}completed
    }

    pub(crate) fn clear_depth_textures(&self, targets: &[crate::render_plan::PreparedDepthClear<'_, PersistentTexture>]) -> Result<(), GpuError> {
        let library = &self.0.library;
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let mut prepared = Vec::with_capacity(targets.len());
        for &(texture, descriptor, mip, depth, stencil) in targets {
            self.texture_owner(texture)?;
            let extent = descriptor.extent().mip(mip)?;
            let aspect = if descriptor.format().has_stencil() { TextureAspect::DepthStencil } else { TextureAspect::Depth };
            let view = self.create_view(texture, descriptor, TextureViewDescriptor { base_mip: mip, mip_count: 1, aspect })?;
            let pass = Rc::new(offscreen::triangle::depth_clear_pass(library, self.0.reference(), descriptor)?);
            let framebuffer = Rc::new(offscreen::triangle::graph_framebuffer(library, self.0.reference(), pass.handle, &[view.handle()?], extent)?);
            let transition = texture.transition(mip, DEPTH_ATTACHMENT)?;
            // Drop in dependency order: framebuffer before pass and view.
            prepared.push((framebuffer, pass, view, texture, transition, extent, depth, stencil));
        }
        let session = CommandSession::begin(&self.0)?;
        for (framebuffer, pass, _, _, (_, stage, transition), extent, depth, stencil) in &prepared {
            // SAFETY: each validated distinct depth subresource is transitioned for an owned clear-only render pass.
            unsafe { barrier(session.command, *stage, DEPTH_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast()) };
            offscreen::triangle::record_depth_clear(library, session.command, pass.handle, framebuffer.handle, *extent, *depth, *stencil)?;
        }
        let completed = session.finish(&self.0, || {
            for (framebuffer, pass, view, texture, ..) in &prepared {
                std::mem::forget(Rc::clone(framebuffer)); std::mem::forget(Rc::clone(pass));
                std::mem::forget(Rc::clone(view)); std::mem::forget(Rc::clone(texture));
            }
            std::mem::forget(Rc::clone(&self.0));
        });
        for (_, _, _, texture, (index, _, _), ..) in prepared {
            texture.set_layout(index, if completed.is_ok() { DEPTH_ATTACHMENT } else { UNKNOWN });
        }
        completed
    }

    pub(crate) fn copy_textures(&self, copies: &[crate::render_plan::PreparedColorCopy<'_, PersistentTexture>]) -> Result<(), GpuError> {
        let library = &self.0.library;
        let copy = direct_command!(library, c"vkCmdCopyImage", "vkCmdCopyImage", CopyImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let mut prepared = Vec::with_capacity(copies.len());
        for &(source, src, destination, dst, whole_destination) in copies {
            self.texture_owner(source)?;
            self.texture_owner(destination)?;
            if (Rc::ptr_eq(source, destination) && src.mip==dst.mip) || !whole_destination && destination.layouts.get()[destination.mip_index(dst.mip)?] == UNDEFINED {
                return Err(GpuError::InvalidDescriptor("texture copy requires distinct subresources and initialized partial destination"));
            }
            let source_transition = source.transition(src.mip, TRANSFER_SRC)?;
            let destination_transition = destination.transition(dst.mip, TRANSFER_DST)?;
            let aspect=if source.descriptor.format().is_depth() {2}else{1};
            let region = ImageCopy { src_layers: [aspect, src.mip, 0, 1], src_offset: [src.x as i32, src.y as i32, 0],
                dst_layers: [aspect, dst.mip, 0, 1], dst_offset: [dst.x as i32, dst.y as i32, 0],
                extent: [src.extent.width(), src.extent.height(), 1] };
            prepared.push((source, source_transition, destination, destination_transition, region));
        }
        let session = CommandSession::begin(&self.0)?;
        for (_, (_, src_stage, src_barrier), _, (_, dst_stage, dst_barrier), region) in &prepared {
            // SAFETY: checked independent subresources, with owners held through completion.
            unsafe {
                barrier(session.command, *src_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (src_barrier as *const ImageBarrier).cast());
                barrier(session.command, *dst_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (dst_barrier as *const ImageBarrier).cast());
                copy(session.command, src_barrier.image, TRANSFER_SRC, dst_barrier.image, TRANSFER_DST, 1, region);
            }
        }
        let completed = session.finish(&self.0, || {
            for &(source, _, destination, _, _) in copies {
                std::mem::forget(Rc::clone(source));
                std::mem::forget(Rc::clone(destination));
            }
            std::mem::forget(Rc::clone(&self.0));
        });
        for (source, (src_index, _, _), destination, (dst_index, _, _), _) in prepared {
            source.set_layout(src_index, if completed.is_ok() { TRANSFER_SRC } else { UNKNOWN });
            destination.set_layout(dst_index, if completed.is_ok() { TRANSFER_DST } else { UNKNOWN });
        }
        completed
    }

    pub(crate) fn execute_transfer_commands(&self,commands:&[crate::render_plan::PreparedTransferCommand<'_,PersistentBuffer,PersistentTexture>])->Result<(),GpuError>{
        self.execute_transfer_commands_inner(commands,false,false).map(|_|())
    }
    pub(crate) fn execute_buffer_commands_async(&self,commands:&[crate::render_plan::PreparedTransferCommand<'_,PersistentBuffer,PersistentTexture>],profiled:bool)->Result<PersistentBufferCopySubmission,GpuError>{
        self.execute_transfer_commands_inner(commands,true,profiled)?.ok_or(GpuError::InvalidNativeHandle("async buffer ticket"))
    }
    fn execute_transfer_commands_inner(&self, commands: &[crate::render_plan::PreparedTransferCommand<'_, PersistentBuffer, PersistentTexture>],deferred:bool,profiled:bool) -> Result<Option<PersistentBufferCopySubmission>, GpuError> {
        use crate::render_plan::{PreparedTransferCommand as Transfer, PreparedColorCommand as Color, PreparedBufferCommand as Buffer};
        if deferred{
            if commands.is_empty()||commands.len()>64||commands.iter().any(|command|!matches!(command,Transfer::Buffer(_))){return Err(GpuError::InvalidDescriptor("async command list limited to 1..64 ordinary buffer operations"));}
            #[cfg(any(target_os="windows",target_os="android"))]
            if self.0.presentation_claimed.get(){return Err(GpuError::DeviceBusy);}
        }
        type Transition = (usize, u32, ImageBarrier);
        enum Recorded {
            Clear(Transition, [f32;4]),
            Copy(Transition, Transition, ImageCopy),
            Fill(Resource, u64, u64, u32),
            BufferCopy(Resource, Resource, BufferCopy),
            BufferTexture(Resource, Transition, BufferImageCopy, u64, bool),
        }
        // Predict exact image layouts without mutating actual resource state
        // before all commands, including dependent reads, are validated.
        fn advance<'a>(states: &mut Vec<(&'a Rc<PersistentTexture>, usize, i32)>, texture: &'a Rc<PersistentTexture>,
            mip: u32, next: i32, require_initialized: bool) -> Result<Transition, GpuError> {
            let index = texture.mip_index(mip)?;
            let entry = states.iter().position(|(other, level, _)| Rc::ptr_eq(other, texture) && *level == index);
            let previous = entry.map_or_else(|| texture.layouts.get()[index], |i| states[i].2);
            if require_initialized && previous == UNDEFINED { return Err(GpuError::InvalidDescriptor("ordered copy reads or partially writes uninitialized mip")); }
            let transition = texture.transition_from(mip, index, previous, next)?;
            if let Some(entry) = entry { states[entry].2 = next; } else { states.push((texture, index, next)); }
            Ok(transition)
        }
        let mut states = Vec::with_capacity(commands.len() * 2);
        let mut prepared = Vec::with_capacity(commands.len());
        let mut owners = Vec::with_capacity(commands.len() * 2);
        let mut writes = Vec::with_capacity(commands.len());
        let checked_handle = |buffer: &PersistentBuffer, offset, size| {
            self.check(buffer, offset, usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?)?;
            buffer.buffer.as_ref().map(|buffer| buffer.handle).ok_or(GpuError::InvalidNativeHandle("ordered command buffer resource"))
        };
        let publish = |buffer, offset, size, src_access, dst_access| BufferBarrier {
            s_type: 44, next: ptr::null(), src_access, dst_access,
            src_family: u32::MAX, dst_family: u32::MAX, buffer, offset, size
        };
        const FULL_VISIBLE: u32 = 0x2000 | TRANSFER_READ | TRANSFER_WRITE | 0x1 | 0x2 | 0x4 | 0x8 | 0x20 | 0x40;
        for command in commands {
            match command {
                Transfer::Color(Color::Clear(texture, mip, color)) => {
                    self.texture_owner(texture)?;
                    prepared.push(Recorded::Clear(advance(&mut states, texture, *mip, TRANSFER_DST, false)?, *color));
                }
                Transfer::Color(Color::Copy((source, src, destination, dst, whole))) => {
                    self.texture_owner(source)?;
                    self.texture_owner(destination)?;
                    if Rc::ptr_eq(source, destination) && src.mip==dst.mip { return Err(GpuError::InvalidDescriptor("ordered copy aliases its source mip")); }
                    let src_transition = advance(&mut states, source, src.mip, TRANSFER_SRC, true)?;
                    let dst_transition = advance(&mut states, destination, dst.mip, TRANSFER_DST, !whole)?;
                    let region = ImageCopy { src_layers: [1, src.mip, 0, 1], src_offset: [src.x as i32, src.y as i32, 0],
                        dst_layers: [1, dst.mip, 0, 1], dst_offset: [dst.x as i32, dst.y as i32, 0],
                        extent: [src.extent.width(), src.extent.height(), 1] };
                    prepared.push(Recorded::Copy(src_transition, dst_transition, region));
                }
                Transfer::Buffer(Buffer::Fill(buffer, region)) => {
                    let handle = checked_handle(buffer, region.offset, region.size)?;
                    owners.push(*buffer);
                    writes.push(publish(handle, region.offset, region.size, TRANSFER_WRITE, FULL_VISIBLE));
                    prepared.push(Recorded::Fill(handle, region.offset, region.size, u32::from_ne_bytes([region.value;4])));
                }
                Transfer::Buffer(Buffer::Copy(source, destination, region)) => {
                    if Rc::ptr_eq(source, destination) { return Err(GpuError::InvalidDescriptor("ordered buffer copy aliases source")); }
                    let src = checked_handle(source, region.source_offset, region.size)?;
                    let dst = checked_handle(destination, region.destination_offset, region.size)?;
                    owners.push(*source); owners.push(*destination);
                    writes.push(publish(dst, region.destination_offset, region.size, TRANSFER_WRITE, FULL_VISIBLE));
                    prepared.push(Recorded::BufferCopy(src, dst, BufferCopy { source: region.source_offset, destination: region.destination_offset, size: region.size }));
                }
                Transfer::BufferTexture(buffer, layout, texture, descriptor, region, bytes, upload) => {
                    self.texture_owner(texture)?;
                    let handle = checked_handle(buffer, layout.offset, *bytes)?;
                    owners.push(*buffer);
                    let next = if *upload { TRANSFER_DST } else { TRANSFER_SRC };
                    let image = advance(&mut states, texture, region.mip, next, !*upload || !region.validate(*descriptor)?)?;
                    let mut native_region = texture.copy_region(*region)?;
                    native_region.buffer_offset = layout.offset;
                    native_region.row_length = u32::try_from(u64::from(layout.row_pitch) / descriptor.format().bytes_per_texel()).map_err(|_| GpuError::SizeOverflow)?;
                    if !upload { writes.push(publish(handle, layout.offset, *bytes, TRANSFER_WRITE, FULL_VISIBLE)); }
                    prepared.push(Recorded::BufferTexture(handle, image, native_region, *bytes, *upload));
                }
            }
        }
        let library = &self.0.library;
        let clear = direct_command!(library, c"vkCmdClearColorImage", "vkCmdClearColorImage", ClearImage);
        let copy_image = direct_command!(library, c"vkCmdCopyImage", "vkCmdCopyImage", CopyImage);
        let fill = direct_command!(library, c"vkCmdFillBuffer", "vkCmdFillBuffer", FillBuffer);
        let copy_buffer = direct_command!(library, c"vkCmdCopyBuffer", "vkCmdCopyBuffer", CopyBuffer);
        let to_image = direct_command!(library, c"vkCmdCopyBufferToImage", "vkCmdCopyBufferToImage", CopyToImage);
        let from_image = direct_command!(library, c"vkCmdCopyImageToBuffer", "vkCmdCopyImageToBuffer", CopyFromImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        let command = session.command;
        let timestamp=if profiled{Some(TimestampCapture::new(&self.0)?)}else{None};
        if let Some(capture)=timestamp.as_ref(){capture.start(command);}
        let transition = |(_, stage, image): &Transition| {
            // SAFETY: admitted exact subresource and prior operation.
            unsafe { barrier(command, *stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (image as *const ImageBarrier).cast()); }
        };
        let mut dependencies = Vec::with_capacity(2);
        for operation in &prepared {
            // SAFETY: all resource identities, dimensions, copy ranges and usage
            // validated before recording. Each native operation uses its logical
            // dependency, and all referenced owners survive completion.
            unsafe {
                dependencies.clear();
                match operation {
                    Recorded::Clear(image, color) => {
                        transition(image);
                        clear(command, image.2.image, TRANSFER_DST, color, 1, &image.2.range);
                    }
                    Recorded::Copy(source, destination, region) => {
                        transition(source); transition(destination);
                        copy_image(command, source.2.image, TRANSFER_SRC, destination.2.image, TRANSFER_DST, 1, region);
                    }
                    Recorded::Fill(handle, offset, size, pattern) => {
                        fill(command, *handle, *offset, *size, *pattern);
                        dependencies.push(publish(*handle, *offset, *size, TRANSFER_WRITE, TRANSFER_READ | TRANSFER_WRITE));
                    }
                    Recorded::BufferCopy(source, destination, region) => {
                        copy_buffer(command, *source, *destination, 1, region);
                        dependencies.push(publish(*source, region.source, region.size, TRANSFER_READ, TRANSFER_WRITE));
                        dependencies.push(publish(*destination, region.destination, region.size, TRANSFER_WRITE, TRANSFER_READ | TRANSFER_WRITE));
                    }
                    Recorded::BufferTexture(buffer, image, region, bytes, upload) => {
                        transition(image);
                        if *upload {
                            to_image(command, *buffer, image.2.image, TRANSFER_DST, 1, region);
                            dependencies.push(publish(*buffer, region.buffer_offset, *bytes, TRANSFER_READ, TRANSFER_WRITE));
                        } else {
                            from_image(command, image.2.image, TRANSFER_SRC, *buffer, 1, region);
                            dependencies.push(publish(*buffer, region.buffer_offset, *bytes, TRANSFER_WRITE, TRANSFER_READ | TRANSFER_WRITE));
                        }
                    }
                }
                if !dependencies.is_empty() {
                    barrier(command, TRANSFER_STAGE, TRANSFER_STAGE, 0, 0, ptr::null(), dependencies.len() as u32, dependencies.as_ptr(), 0, ptr::null());
                }
            }
        }
        if !writes.is_empty() {
            // SAFETY: publish all written buffer ranges for subsequent commands and host reads.
            unsafe { barrier(command, TRANSFER_STAGE, 0x10000 | 0x4000, 0, 0, ptr::null(), writes.len() as u32, writes.as_ptr(), 0, ptr::null()); }
        }
        if deferred{
            if let Some(capture)=timestamp.as_ref(){capture.end(command);}
            // Already preflighted as buffer-only: no delayed texture layout
            // state transition. All buffer owners live until fence completion.
            return session.submit_owned_buffer_commands(&self.0,owners.into_iter().cloned().collect(),timestamp).map(Some);
        }
        let completed = session.finish(&self.0, || {
            for &(texture, _, _) in &states { std::mem::forget(Rc::clone(texture)); }
            for owner in owners { std::mem::forget(Rc::clone(owner)); }
            std::mem::forget(Rc::clone(&self.0));
        });
        for (texture, index, layout) in states { texture.set_layout(index, if completed.is_ok() { layout } else { UNKNOWN }); }
        completed.map(|_|None)
    }

    pub(crate) fn generate_mips(&self, texture: &Rc<PersistentTexture>) -> Result<(), GpuError> {
        self.texture_owner(texture)?;
        let library = &self.0.library;
        let get_format = direct_command!(library, c"vkGetPhysicalDeviceFormatProperties", "vkGetPhysicalDeviceFormatProperties", GetFormatProperties);
        let mut props = FormatProperties::default();
        // SAFETY: live physical device and exact native format property structure.
        unsafe { get_format(self.0.physical, offscreen::native_format(texture.descriptor.format()), &mut props) };
        const REQUIRED: u32 = 0x400 | 0x800 | 0x1000; // blit source, destination, linear filter
        if props.optimal & REQUIRED != REQUIRED {
            return Err(GpuError::InvalidDescriptor("native format lacks linear mip blit support"));
        }
        let blit = direct_command!(library, c"vkCmdBlitImage", "vkCmdBlitImage", BlitImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let (_, source_stage, base_barrier) = texture.transition(0, TRANSFER_SRC)?;
        let levels = texture.descriptor.mip_levels();
        let extent = texture.descriptor.extent();
        let mut steps = Vec::with_capacity((levels - 1) as usize);
        for mip in 1..levels {
            let (_, stage, dest) = texture.transition(mip, TRANSFER_DST)?;
            let src = extent.mip(mip - 1)?;
            let dst = extent.mip(mip)?;
            let region = ImageBlit { src_layers: [1, mip - 1, 0, 1],
                src_offsets: [[0; 3], [src.width() as i32, src.height() as i32, 1]],
                dst_layers: [1, mip, 0, 1],
                dst_offsets: [[0; 3], [dst.width() as i32, dst.height() as i32, 1]] };
            steps.push((stage, dest, region));
        }
        let session = CommandSession::begin(&self.0)?;
        let image = base_barrier.image;
        // SAFETY: initialized base mip; each blit uses disjoint source/destination
        // subresources, and each generated destination is published to next source.
        unsafe {
            barrier(session.command, source_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                (&base_barrier as *const ImageBarrier).cast());
            for (stage, mut dest, region) in steps {
                barrier(session.command, stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (&dest as *const ImageBarrier).cast());
                blit(session.command, image, TRANSFER_SRC, image, TRANSFER_DST, 1, &region, 1);
                dest.old_layout = TRANSFER_DST;
                dest.new_layout = TRANSFER_SRC;
                dest.src_access = TRANSFER_WRITE;
                dest.dst_access = TRANSFER_READ;
                barrier(session.command, TRANSFER_STAGE, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (&dest as *const ImageBarrier).cast());
            }
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(texture));
            std::mem::forget(Rc::clone(&self.0));
        });
        for mip in 0..levels { texture.set_layout(mip as usize, if completed.is_ok() { TRANSFER_SRC } else { UNKNOWN }); }
        completed
    }

    pub(crate) fn clear_textures(&self, clears: &[(&Rc<PersistentTexture>, u32, [f32;4])]) -> Result<(), GpuError> {
        let mut transitions = Vec::with_capacity(clears.len());
        for &(texture, mip, _) in clears {
            self.texture_owner(texture)?;
            transitions.push(texture.transition(mip, TRANSFER_DST)?);
        }
        let library = &self.0.library;
        let clear = direct_command!(library, c"vkCmdClearColorImage", "vkCmdClearColorImage", ClearImage);
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        // SAFETY: each color subresource is distinct and has validated usage/owner.
        unsafe {
            for ((_, _, color), (_, source_stage, image_barrier)) in clears.iter().zip(&transitions) {
                barrier(session.command, *source_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                    (image_barrier as *const ImageBarrier).cast());
                clear(session.command, image_barrier.image, TRANSFER_DST, color, 1, &image_barrier.range);
            }
        }
        let completed = session.finish(&self.0, || {
            for &(texture, _, _) in clears { std::mem::forget(Rc::clone(texture)); }
            std::mem::forget(Rc::clone(&self.0));
        });
        for ((texture, _, _), (index, _, _)) in clears.iter().zip(transitions) { texture.set_layout(index, if completed.is_ok() { TRANSFER_DST } else { UNKNOWN }); }
        completed
    }

}

#[repr(C)]
struct DescriptorBinding {
    binding: u32, ty: i32, count: u32, stages: u32, immutable_samplers: *const Resource,
}
#[repr(C)]
struct SetLayoutInfo {
    s_type: i32, next: *const c_void, flags: u32, count: u32, bindings: *const DescriptorBinding,
}
#[repr(C)]
struct PipelineCacheInfo{s_type:i32,next:*const c_void,flags:u32,initial_size:usize,initial_data:*const c_void}
#[repr(C)]
struct PipelineLayoutInfo {
    s_type: i32, next: *const c_void, flags: u32, set_count: u32,
    sets: *const Resource, push_count: u32, push_ranges: *const c_void,
}
#[repr(C)]
struct PoolSize { ty: i32, count: u32 }
#[repr(C)]
struct DescriptorPoolInfo {
    s_type: i32, next: *const c_void, flags: u32, max_sets: u32, count: u32, sizes: *const PoolSize,
}
#[repr(C)]
struct DescriptorAllocate {
    s_type: i32, next: *const c_void, pool: Resource, count: u32, layouts: *const Resource,
}
#[repr(C)]
struct DescriptorBuffer { buffer: Resource, offset: u64, range: u64 }
#[repr(C)]
struct DescriptorWrite {
    s_type: i32, next: *const c_void, set: Resource, binding: u32, array_element: u32,
    count: u32, ty: i32, image_info: *const c_void, buffer_info: *const DescriptorBuffer, texel_views: *const Resource,
}
#[repr(C)]
struct ComputeStage {
    s_type: i32, next: *const c_void, flags: u32, stage: u32, module: Resource,
    name: *const std::ffi::c_char, specialization: *const c_void,
}
#[repr(C)]
struct ComputePipelineInfo {
    s_type: i32, next: *const c_void, flags: u32, stage: ComputeStage,
    layout: Resource, base: Resource, base_index: i32,
}
type AllocateDescriptors = unsafe extern "system" fn(Handle, *const DescriptorAllocate, *mut Resource) -> i32;
type UpdateDescriptors = unsafe extern "system" fn(Handle, u32, *const DescriptorWrite, u32, *const c_void);
type CreateComputePipelines = unsafe extern "system" fn(Handle, Resource, u32, *const ComputePipelineInfo, Allocator, *mut Resource) -> i32;
type BindPipeline = unsafe extern "system" fn(Handle, i32, Resource);
type BindDescriptorSets = unsafe extern "system" fn(Handle, i32, Resource, u32, u32, *const Resource, u32, *const u32);
type Dispatch = unsafe extern "system" fn(Handle, u32, u32, u32);

pub(crate) struct PersistentComputePipeline {
    // Descriptor pools drop before pipeline/layout owners.
    buffer_descriptor_cache: RefCell<std::collections::VecDeque<CachedComputeBufferDescriptor>>,
    image_descriptor_cache: RefCell<std::collections::VecDeque<CachedComputeImageDescriptor>>,
    // Pipeline is destroyed before its layout, which retains the set layout.
    pipeline: Rc<PersistentResource>,
    layout: Rc<PersistentResource>,
    set_layout: Rc<PersistentResource>,
    source_count: u8,
    image_format: Option<[Option<crate::TextureFormat>;3]>,
    context: Rc<Context>,
}
#[derive(Clone)]
struct ComputeDescriptors { pool: Rc<PersistentResource>, set: Resource }
struct ComputeBufferKey {
    source: Weak<PersistentBuffer>,
    second: Option<Weak<PersistentBuffer>>,
    destination: Weak<PersistentBuffer>,
    count: Weak<PersistentBuffer>,
    ranges: [u64;3],
    offsets:[u64;3],
}
impl ComputeBufferKey {
    fn matches(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.source, &other.source) && Weak::ptr_eq(&self.destination, &other.destination)
            && Weak::ptr_eq(&self.count, &other.count) && self.ranges == other.ranges && self.offsets==other.offsets
            && match (&self.second, &other.second) {
                (Some(a), Some(b)) => Weak::ptr_eq(a, b), (None, None) => true, _ => false,
            }
    }
}
struct CachedComputeBufferDescriptor { key: ComputeBufferKey, descriptors: ComputeDescriptors }
struct ComputeImageKey {
    source: Weak<PersistentResource>,
    second: Option<Weak<PersistentResource>>,
    destination: Weak<PersistentResource>,
    bounds:Weak<PersistentBuffer>,
}
impl ComputeImageKey {
    fn matches(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.source, &other.source) && Weak::ptr_eq(&self.destination, &other.destination) && Weak::ptr_eq(&self.bounds,&other.bounds)
            && match (&self.second, &other.second) {
                (Some(a), Some(b)) => Weak::ptr_eq(a, b), (None, None) => true, _ => false,
            }
    }
}
struct CachedComputeImageDescriptor { key: ComputeImageKey, descriptors: ComputeDescriptors }
const COMPUTE_DESCRIPTOR_CACHE_CAPACITY: usize = 4;

impl PersistentResource {
    fn handle(&self) -> Result<Resource, GpuError> {
        self.resource.as_ref().map(|r| r.handle).ok_or(GpuError::InvalidNativeHandle("persistent native resource"))
    }
}

impl PersistentDevice {
    fn own_raw(&self, resource: RawResource) -> Rc<PersistentResource> {
        Rc::new(PersistentResource { resource: Some(resource), _parent: None, context: Rc::clone(&self.0) })
    }

    pub(crate) fn check_active(&self)->Result<(),GpuError>{self.0.active()}
    fn validate_descriptor_counts(&self,bindings:&[DescriptorBinding],fragment_colors:u32)->Result<(),GpuError>{
        let limits=self.native_limits()?;
        let caps=[limits.max_per_stage_samplers,limits.max_per_stage_sampled_images,limits.max_per_stage_storage_images,limits.max_per_stage_uniform_buffers,limits.max_per_stage_storage_buffers];
        let set_caps=[limits.max_descriptor_set_samplers,limits.max_descriptor_set_sampled_images,limits.max_descriptor_set_storage_images,limits.max_descriptor_set_uniform_buffers,limits.max_descriptor_set_storage_buffers];
        let mut all=[0u32;5];let mut stages=[[0u32;5];3];
        for binding in bindings{
            let slot=match binding.ty{0=>0,2=>1,3=>2,6=>3,7=>4,_=>return Err(GpuError::InvalidDescriptor("descriptor type outside graph baseline"))};
            all[slot]=all[slot].checked_add(binding.count).ok_or(GpuError::SizeOverflow)?;
            for (index,flag) in [1,0x10,0x20].into_iter().enumerate(){if binding.stages&flag!=0{stages[index][slot]=stages[index][slot].checked_add(binding.count).ok_or(GpuError::SizeOverflow)?;}}
        }
        if all.iter().zip(set_caps).any(|(count,cap)|*count>cap)||stages.iter().enumerate().any(|(index,counts)|{let resources=counts[1..].iter().sum::<u32>()+if index==1{fragment_colors}else{0};counts.iter().zip(caps).any(|(count,cap)|*count>cap)||resources>limits.max_per_stage_resources}){
            return Err(GpuError::InvalidDescriptor("native Vulkan descriptor limits exceeded"));
        }
        Ok(())
    }
    fn validate_native_buffer_descriptor_range(&self,offset:u64,range:u64,storage:bool)->Result<(),GpuError>{
        let limits=self.native_limits()?;
        let (maximum,alignment)=if storage{(limits.max_storage_buffer_range,limits.min_storage_buffer_offset_alignment)}else{(limits.max_uniform_buffer_range,limits.min_uniform_buffer_offset_alignment)};
        if range==0||range>u64::from(maximum)||alignment==0||!offset.is_multiple_of(alignment){return Err(GpuError::InvalidDescriptor("native Vulkan descriptor range/alignment exceeded"));}
        Ok(())
    }
    pub(crate) fn native_limits(&self)->Result<crate::native_device::VulkanDeviceLimits,GpuError>{
        self.0.active()?;
        if let Some(limits)=self.0.reported_limits.get(){return Ok(limits);}
        let limits=super::limits::query(&self.0.library,self.0.physical)?;
        self.0.reported_limits.set(Some(limits));Ok(limits)
    }
    pub(crate) fn timestamp_valid_bits(&self)->Option<u32>{let bits=self.0.timestamp_valid_bits;(1..=64).contains(&bits).then_some(bits)}
    pub(crate) fn pipeline_cache_status(&self)->crate::native_device::NativePipelineCacheStatus{
        use crate::native_device::NativePipelineCacheStatus as Status;
        match &*self.0.pipeline_cache.borrow(){PipelineCacheState::NotCreated=>Status::NotCreated,PipelineCacheState::Available(_)=>Status::Available,PipelineCacheState::Unavailable=>Status::Unavailable}
    }
    pub(crate) fn reset_pipeline_cache(&self)->Result<(),GpuError>{
        self.0.active()?;
        if let PipelineCacheState::Available(cache)=self.0.pipeline_cache.replace(PipelineCacheState::NotCreated){
            // SAFETY: no pipeline creation pending, device owner retained.
            unsafe{cache.release(self.0.device.as_ptr());}
        }
        Ok(())
    }
    fn pipeline_cache(&self)->Result<Resource,GpuError>{
        self.0.active()?;
        match &*self.0.pipeline_cache.borrow(){
            PipelineCacheState::Available(cache)=>return Ok(cache.handle),
            PipelineCacheState::Unavailable=>return Ok(NULL_RESOURCE),
            PipelineCacheState::NotCreated=>{}
        }
        let library=&self.0.library;let device=self.0.reference();
        // Empty native cache only; never import caller-supplied driver binaries.
        let created=(||->Result<RawResource,GpuError>{
            let info=PipelineCacheInfo{s_type:17,next:ptr::null(),flags:0,initial_size:0,initial_data:ptr::null()};
            Ok(create!(library,device,info,PipelineCacheInfo,c"vkCreatePipelineCache","vkCreatePipelineCache",c"vkDestroyPipelineCache","vkDestroyPipelineCache"))
        })();
        match created{
            Ok(cache)=>{let handle=cache.handle;self.0.pipeline_cache.replace(PipelineCacheState::Available(cache));Ok(handle)}
            Err(GpuError::NativeError(-4))=>{self.0.state.set(DeviceState::Lost);Err(GpuError::NativeError(-4))}
            Err(_)=>{self.0.pipeline_cache.replace(PipelineCacheState::Unavailable);Ok(NULL_RESOURCE)}
        }
    }

    pub(crate) fn create_compute_pipeline(&self, description: &crate::shader::ComputeMapShader) -> Result<Rc<PersistentComputePipeline>, GpuError> {
        let source_count = description.source_count();
        let types = if source_count == 2 { &[7, 7, 6, 7][..] } else { &[7, 7, 6][..] };
        self.create_compute_pipeline_source(description.spirv(), source_count, types, None)
    }

    pub(crate) fn create_image_compute_pipeline(&self, description: &crate::shader::ComputeImageMapShader) -> Result<Rc<PersistentComputePipeline>, GpuError> {
        self.0.active()?;
        let library=&self.0.library;
        let get_format=direct_command!(library,c"vkGetPhysicalDeviceFormatProperties","vkGetPhysicalDeviceFormatProperties",GetFormatProperties);
        let formats=[Some(description.source_format()),Some(description.format()),description.second_format()];
        for (index,format) in formats.iter().flatten().enumerate() {
            if formats.iter().flatten().take(index).any(|previous| previous==format) { continue; }
            let mut properties=FormatProperties::default();
            // SAFETY: exact declared ordinary RGBA storage formats on owned physical device.
            unsafe { get_format(self.0.physical,offscreen::native_format(*format),&mut properties) };
            if properties.optimal & 2 == 0 { return Err(GpuError::NotImplemented(crate::Backend::Vulkan)); }
        }
        let source_count = description.source_count();
        let types=if source_count==2{&[3,3,3,6][..]}else{&[3,3,6][..]};
        self.create_compute_pipeline_source(description.spirv(), source_count, types, Some([Some(description.source_format()),Some(description.format()),description.second_format()]))
    }

    fn create_compute_pipeline_source(&self, words: &[u32], source_count: u8, types: &[i32], image_format: Option<[Option<crate::TextureFormat>;3]>) -> Result<Rc<PersistentComputePipeline>, GpuError> {
        self.0.active()?;
        if self.0.queue_flags & 2 == 0 { return Err(GpuError::InvalidDescriptor("Vulkan graphics queue does not support compute")); }
        let library = &self.0.library;
        let device = self.0.reference();
        let shader = self.create_shader(words)?;
        let mut bindings: Vec<_> = types.iter().copied().map(|ty| DescriptorBinding {
            binding: 0, ty, count: 1, stages: 0x20, immutable_samplers: ptr::null(),
        }).collect();
        for (index, binding) in bindings.iter_mut().enumerate() { binding.binding = index as u32; }
        self.validate_descriptor_counts(&bindings,0)?;
        let set_info = SetLayoutInfo { s_type: 32, next: ptr::null(), flags: 0, count: bindings.len() as u32, bindings: bindings.as_ptr() };
        let set_layout = self.own_raw(create!(library, device, set_info, SetLayoutInfo,
            c"vkCreateDescriptorSetLayout", "vkCreateDescriptorSetLayout", c"vkDestroyDescriptorSetLayout", "vkDestroyDescriptorSetLayout"));
        let set_layout_handle = set_layout.handle()?;
        let layout_info = PipelineLayoutInfo { s_type: 30, next: ptr::null(), flags: 0,
            set_count: 1, sets: &set_layout_handle, push_count: 0, push_ranges: ptr::null() };
        let layout = self.own_raw(create!(library, device, layout_info, PipelineLayoutInfo,
            c"vkCreatePipelineLayout", "vkCreatePipelineLayout", c"vkDestroyPipelineLayout", "vkDestroyPipelineLayout"));
        let create_pipeline = direct_command!(library, c"vkCreateComputePipelines", "vkCreateComputePipelines", CreateComputePipelines);
        let destroy_pipeline = direct_command!(library, c"vkDestroyPipeline", "vkDestroyPipeline", DestroyResource);
        let info = ComputePipelineInfo {
            s_type: 29, next: ptr::null(), flags: 0,
            stage: ComputeStage { s_type: 18, next: ptr::null(), flags: 0, stage: 0x20,
                module: shader.handle()?, name: c"gpu_compute".as_ptr(), specialization: ptr::null() },
            layout: layout.handle()?, base: NULL_RESOURCE, base_index: -1,
        };
        let mut pipeline = NULL_RESOURCE;
        // SAFETY: complete fixed compute pipeline with graph-generated bounded
        // shader and matching descriptor layout.
        let cache=self.pipeline_cache()?;
        let code = unsafe { create_pipeline(device.as_ptr(), cache, 1, &info, ptr::null(), &mut pipeline) };
        if code != 0 {
            if pipeline != NULL_RESOURCE {
                // SAFETY: a partial success handle may be returned even on error.
                unsafe { destroy_pipeline(device.as_ptr(), pipeline, ptr::null()) };
            }
            return Err(GpuError::NativeError(code));
        }
        let pipeline = self.own_raw(OwnedResource::new(pipeline, destroy_pipeline, device, "vkCreateComputePipelines")?.into_raw());
        Ok(Rc::new(PersistentComputePipeline { buffer_descriptor_cache: RefCell::new(std::collections::VecDeque::new()), image_descriptor_cache: RefCell::new(std::collections::VecDeque::new()), pipeline, layout, set_layout, source_count, image_format, context: Rc::clone(&self.0) }))
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_descriptors(&self, pipeline: &PersistentComputePipeline, source: Resource, second: Option<Resource>, destination: Resource,
        count: Resource, ranges: [u64;3],offsets:[u64;3]) -> Result<ComputeDescriptors, GpuError> {
        let library = &self.0.library;
        let device = self.0.reference();
        let set_layout_handle = pipeline.set_layout.handle()?;
        let pool_sizes = [PoolSize { ty: 7, count: 2 + u32::from(second.is_some()) }, PoolSize { ty: 6, count: 1 }];
        let pool_info = DescriptorPoolInfo { s_type: 33, next: ptr::null(), flags: 0,
            max_sets: 1, count: 2, sizes: pool_sizes.as_ptr() };
        let pool = self.own_raw(create!(library, device, pool_info, DescriptorPoolInfo,
            c"vkCreateDescriptorPool", "vkCreateDescriptorPool", c"vkDestroyDescriptorPool", "vkDestroyDescriptorPool"));
        let allocate = direct_command!(library, c"vkAllocateDescriptorSets", "vkAllocateDescriptorSets", AllocateDescriptors);
        let update = direct_command!(library, c"vkUpdateDescriptorSets", "vkUpdateDescriptorSets", UpdateDescriptors);
        let info = DescriptorAllocate { s_type: 34, next: ptr::null(), pool: pool.handle()?,
            count: 1, layouts: &set_layout_handle };
        let mut set = NULL_RESOURCE;
        // SAFETY: fixed pool capacity/layout and live device; pool owns the set.
        result(unsafe { allocate(device.as_ptr(), &info, &mut set) })?;
        if set == NULL_RESOURCE { return Err(GpuError::InvalidNativeHandle("vkAllocateDescriptorSets")); }
        let mut buffers = vec![
            DescriptorBuffer { buffer: source, offset: offsets[0], range:ranges[0] },
            DescriptorBuffer { buffer: destination, offset: offsets[1], range:ranges[1] },
            DescriptorBuffer { buffer: count, offset: 0, range: 16 },
        ];
        if let Some(second) = second { buffers.push(DescriptorBuffer { buffer: second, offset: offsets[2], range:ranges[2] }); }
        let writes: Vec<_> = (0..buffers.len()).map(|index| DescriptorWrite { s_type: 35, next: ptr::null(),
            set, binding: index as u32, array_element: 0, count: 1, ty: if index == 2 { 6 } else { 7 },
            image_info: ptr::null(), buffer_info: &buffers[index], texel_views: ptr::null(),
        }).collect();
        // SAFETY: exact binding types and descriptor ranges validated by public
        // map dispatch, all buffer owners outlive the submission.
        unsafe { update(device.as_ptr(), writes.len() as u32, writes.as_ptr(), 0, ptr::null()) };
        Ok(ComputeDescriptors { pool, set })
    }

    #[allow(clippy::too_many_arguments)]
    fn cached_compute_buffer_descriptors(&self, pipeline: &PersistentComputePipeline, source: &Rc<PersistentBuffer>,
        second: Option<&Rc<PersistentBuffer>>, destination: &Rc<PersistentBuffer>, count: &Rc<PersistentBuffer>, ranges:[u64;3],offsets:[u64;3]) -> Result<ComputeDescriptors, GpuError> {
        let key = ComputeBufferKey { source: Rc::downgrade(source), second: second.map(Rc::downgrade), destination: Rc::downgrade(destination), count: Rc::downgrade(count), ranges,offsets };
        {
            let mut cache = pipeline.buffer_descriptor_cache.borrow_mut();
            if let Some(index) = cache.iter().position(|entry| entry.key.matches(&key)) {
                let entry = cache.remove(index).ok_or(GpuError::InvalidDescriptor("compute descriptor cache index"))?;
                let descriptors = entry.descriptors.clone();
                cache.push_front(entry);
                return Ok(descriptors);
            }
        }
        let handle = |resource: &PersistentBuffer| resource.buffer.as_ref().map(|r| r.handle).ok_or(GpuError::InvalidNativeHandle("compute storage buffer"));
        let descriptors = self.compute_descriptors(pipeline, handle(source)?, second.map(|buffer| handle(buffer)).transpose()?, handle(destination)?, handle(count)?, ranges,offsets)?;
        let mut cache = pipeline.buffer_descriptor_cache.borrow_mut();
        cache.push_front(CachedComputeBufferDescriptor { key, descriptors: descriptors.clone() });
        if cache.len() > COMPUTE_DESCRIPTOR_CACHE_CAPACITY { drop(cache.pop_back()); }
        Ok(descriptors)
    }

    fn compute_image_descriptors(&self, pipeline: &PersistentComputePipeline, source: Resource, second: Option<Resource>, destination: Resource,bounds:Resource) -> Result<ComputeDescriptors, GpuError> {
        let library = &self.0.library;
        let device = self.0.reference();
        let set_layout_handle = pipeline.set_layout.handle()?;
        let sizes = [PoolSize { ty: 3, count: 2 + u32::from(second.is_some()) },PoolSize {ty:6,count:1}];
        let info = DescriptorPoolInfo { s_type: 33, next: ptr::null(), flags: 0, max_sets: 1, count: 2, sizes: sizes.as_ptr() };
        let pool = self.own_raw(create!(library, device, info, DescriptorPoolInfo,
            c"vkCreateDescriptorPool", "vkCreateDescriptorPool", c"vkDestroyDescriptorPool", "vkDestroyDescriptorPool"));
        let allocate = direct_command!(library, c"vkAllocateDescriptorSets", "vkAllocateDescriptorSets", AllocateDescriptors);
        let update = direct_command!(library, c"vkUpdateDescriptorSets", "vkUpdateDescriptorSets", UpdateDescriptors);
        let allocation = DescriptorAllocate { s_type: 34, next: ptr::null(), pool: pool.handle()?, count: 1, layouts: &set_layout_handle };
        let mut set = NULL_RESOURCE;
        // SAFETY: fixed layout, capacity and pool lifetime.
        result(unsafe { allocate(device.as_ptr(), &allocation, &mut set) })?;
        if set == NULL_RESOURCE { return Err(GpuError::InvalidNativeHandle("image compute descriptor set")); }
        let mut images = vec![DescriptorImage { sampler: NULL_RESOURCE, view: source, layout: GENERAL },
            DescriptorImage { sampler: NULL_RESOURCE, view: destination, layout: GENERAL }];
        if let Some(second) = second { images.push(DescriptorImage { sampler: NULL_RESOURCE, view: second, layout: GENERAL }); }
        let mut writes: Vec<_> = (0..images.len()).map(|index| DescriptorWrite { s_type: 35, next: ptr::null(), set, binding: index as u32,
            array_element: 0, count: 1, ty: 3, image_info: (&images[index] as *const DescriptorImage).cast(), buffer_info: ptr::null(), texel_views: ptr::null() }).collect();
        let region=DescriptorBuffer{buffer:bounds,offset:0,range:32};
        writes.push(DescriptorWrite{s_type:35,next:ptr::null(),set,binding:images.len() as u32,array_element:0,count:1,ty:6,image_info:ptr::null(),buffer_info:&region,texel_views:ptr::null()});
        // SAFETY: exact fixed storage image and bounds uniform bindings with owners retained through completion.
        unsafe { update(device.as_ptr(), writes.len() as u32, writes.as_ptr(), 0, ptr::null()) };
        Ok(ComputeDescriptors { pool, set })
    }

    /// The fixed RGBA8 storage view belongs to its texture. It has no parent Rc
    /// (which would form a cycle) and is retired before that native image.
    fn cached_storage_view(&self, texture: &Rc<PersistentTexture>,mip:u32) -> Result<Rc<PersistentResource>, GpuError> {
        self.texture_owner(texture)?;
        if !texture.descriptor.format().supports_graph_storage()
            || texture.descriptor.samples() != 1 || mip>=texture.descriptor.mip_levels()
            || !texture.descriptor.usage().contains(crate::TextureUsage::STORAGE) {
            return Err(GpuError::InvalidDescriptor("storage compute requires owned graph storage texture and valid mip"));
        }
        if let Some(view) = texture.storage_view.borrow().get(&mip) { return Ok(Rc::clone(view)); }
        let mut view = self.create_view(texture, texture.descriptor, TextureViewDescriptor { base_mip:mip, mip_count:1, aspect:TextureAspect::Color })?;
        let owner = Rc::get_mut(&mut view).ok_or(GpuError::InvalidDescriptor("fresh storage view was shared"))?;
        drop(owner._parent.take());
        texture.storage_view.borrow_mut().insert(mip,Rc::clone(&view));
        Ok(view)
    }

    fn cached_compute_image_descriptors(&self, pipeline: &PersistentComputePipeline, source: &Rc<PersistentResource>,
        second: Option<&Rc<PersistentResource>>, destination: &Rc<PersistentResource>,bounds:&Rc<PersistentBuffer>) -> Result<ComputeDescriptors, GpuError> {
        let key = ComputeImageKey { source: Rc::downgrade(source), second: second.map(Rc::downgrade), destination: Rc::downgrade(destination),bounds:Rc::downgrade(bounds) };
        {
            let mut cache = pipeline.image_descriptor_cache.borrow_mut();
            if let Some(index) = cache.iter().position(|entry| entry.key.matches(&key)) {
                let entry = cache.remove(index).ok_or(GpuError::InvalidDescriptor("compute image descriptor cache index"))?;
                let descriptors = entry.descriptors.clone();
                cache.push_front(entry);
                return Ok(descriptors);
            }
        }
        let descriptors = self.compute_image_descriptors(pipeline,source.handle()?,second.map(|view|view.handle()).transpose()?,destination.handle()?,bounds.buffer.as_ref().map(|r|r.handle).ok_or(GpuError::InvalidNativeHandle("image bounds uniform"))?)?;
        let mut cache = pipeline.image_descriptor_cache.borrow_mut();
        cache.push_front(CachedComputeImageDescriptor { key, descriptors: descriptors.clone() });
        if cache.len() > COMPUTE_DESCRIPTOR_CACHE_CAPACITY { drop(cache.pop_back()); }
        Ok(descriptors)
    }

    pub(crate) fn dispatch_image_compute_passes<'a>(&self,passes:&[crate::native_device::PreparedImageComputePass<'a,PersistentComputePipeline,PersistentTexture,PersistentBuffer>]) -> Result<(),GpuError> {
        self.0.active()?;
        let library=&self.0.library;
        let mut planned=std::collections::BTreeMap::<(*const PersistentTexture,usize),(&'a Rc<PersistentTexture>,i32)>::new();
        let mut transition=|texture:&'a Rc<PersistentTexture>,mip:u32,write:bool,require_initialized:bool| {
            self.texture_owner(texture)?;
            let index=texture.mip_index(mip)?;
            let key=(Rc::as_ptr(texture),index);
            let previous=planned.get(&key).map_or(texture.layouts.get()[index],|entry|entry.1);
            if require_initialized && previous==UNDEFINED { return Err(GpuError::InvalidDescriptor("image compute reads or partially writes uninitialized mip")); }
            let (_,stage,mut barrier)=texture.transition_from(mip,index,previous,GENERAL)?;
            barrier.dst_access=if write {0x40}else{0x20};
            planned.insert(key,(texture,GENERAL));
            Ok::<_,GpuError>((stage,barrier))
        };
        let mut prepared=Vec::with_capacity(passes.len());
        for pass in passes {
            let pipeline=pass.pipeline;
            let limits=self.native_limits()?;
            if pass.groups.into_iter().zip(limits.max_compute_workgroups).any(|(requested,maximum)|requested==0||requested>maximum)||limits.max_compute_workgroup_size[0]<8||limits.max_compute_workgroup_size[1]<8||limits.max_compute_invocations<64{return Err(GpuError::InvalidDescriptor("native Vulkan image compute workgroup limit exceeded"));}
            self.validate_native_buffer_descriptor_range(0,32,false)?;
            let (source,_,source_mip)=pass.source;
            let (destination,_,destination_mip)=pass.destination;
            let second=pass.second.map(|(texture,_,level)|(texture,level));
            if !Rc::ptr_eq(&pipeline.context,&self.0) || pipeline.image_format!=Some([Some(source.descriptor.format()),Some(destination.descriptor.format()),second.map(|(texture,_)|texture.descriptor.format())]) || pipeline.image_format!=Some(pass.formats)
                || pipeline.source_count!=1+u8::from(second.is_some()) || (Rc::ptr_eq(source,destination)&&source_mip==destination_mip) || second.is_some_and(|(texture,level)|(Rc::ptr_eq(source,texture)&&source_mip==level)||(Rc::ptr_eq(destination,texture)&&destination_mip==level)) {
                return Err(GpuError::InvalidDescriptor("image compute sequence pipeline/ownership/format mismatch"));
            }
            self.check(pass.bounds,0,32)?;
            let mut barriers=Vec::with_capacity(3);
            barriers.push(transition(source,source_mip,false,true)?);
            if let Some((texture,level))=second {barriers.push(transition(texture,level,false,true)?);}
            barriers.push(transition(destination,destination_mip,true,pass.partial)?);
            // The exact immutable pipeline format proof is checked above;
            // each texture passed its own image configuration query at allocation.
            let source_view=self.cached_storage_view(source,source_mip)?;
            let destination_view=self.cached_storage_view(destination,destination_mip)?;
            let second_view=second.map(|(texture,level)|self.cached_storage_view(texture,level)).transpose()?;
            let descriptors=self.cached_compute_image_descriptors(pipeline,&source_view,second_view.as_ref(),&destination_view,pass.bounds)?;
            let handles=(pipeline.pipeline.handle()?,pipeline.layout.handle()?);
            prepared.push((pipeline,source_view,destination_view,second_view,descriptors,handles,barriers,pass.groups));
        }
        let bind_pipeline=direct_command!(library,c"vkCmdBindPipeline","vkCmdBindPipeline",BindPipeline);
        let bind_sets=direct_command!(library,c"vkCmdBindDescriptorSets","vkCmdBindDescriptorSets",BindDescriptorSets);
        let dispatch=direct_command!(library,c"vkCmdDispatch","vkCmdDispatch",Dispatch);
        let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let session=CommandSession::begin(&self.0)?;
        for (_,_,_,_,sets,(pipeline,layout),transitions,groups) in &prepared {
            // SAFETY: preflighted owned distinct views and exact per-mip simulated
            // previous layouts, with a compute barrier before each dependent pass.
            unsafe {
                for (stage,transition) in transitions { barrier(session.command,*stage,COMPUTE_STAGE,0,0,ptr::null(),0,ptr::null(),1,(transition as *const ImageBarrier).cast()); }
                bind_pipeline(session.command,1,*pipeline);
                bind_sets(session.command,1,*layout,0,1,&sets.set,0,ptr::null());
                dispatch(session.command,groups[0],groups[1],1);
            }
        }
        let completed=session.finish(&self.0,|| {
            for (texture,_) in planned.values() { std::mem::forget(Rc::clone(texture)); }
            for pass in passes{std::mem::forget(Rc::clone(pass.bounds));}
            for (pipeline,source,destination,second,sets,_,_,_) in &prepared {
                std::mem::forget(Rc::clone(pipeline));
                std::mem::forget(Rc::clone(source));std::mem::forget(Rc::clone(destination));
                if let Some(second)=second { std::mem::forget(Rc::clone(second)); }
                std::mem::forget(Rc::clone(&sets.pool));
            }
            std::mem::forget(Rc::clone(&self.0));
        });
        for ((_,index),(texture,_)) in planned { texture.set_layout(index,if completed.is_ok() {GENERAL}else{UNKNOWN}); }
        completed
    }

    pub(crate) fn dispatch_compute_passes(&self,passes:&[crate::native_device::PreparedBufferComputePass<'_,PersistentComputePipeline,PersistentBuffer>]) -> Result<(),GpuError> {
        self.0.active()?;
        let library=&self.0.library;
        let mut prepared=Vec::with_capacity(passes.len());
        for pass in passes {
            let pipeline=pass.pipeline;
            if !Rc::ptr_eq(&pipeline.context,&self.0) || pipeline.image_format.is_some() || pipeline.source_count!=1+u8::from(pass.second.is_some()) || pass.threads==0 || pass.groups[0]!=pass.elements.div_ceil(pass.threads) {
                return Err(GpuError::InvalidDescriptor("buffer compute sequence pipeline or group mismatch"));
            }
            let ranges=pass.strides.map(|stride|u64::from(pass.elements)*stride);
            let limits=self.native_limits()?;
            if pass.groups[0]>limits.max_compute_workgroups[0]||pass.threads>limits.max_compute_workgroup_size[0]||pass.threads>limits.max_compute_invocations{return Err(GpuError::InvalidDescriptor("native Vulkan buffer compute workgroup limit exceeded"));}
            for (range,offset) in ranges.into_iter().zip(pass.offsets){if range!=0{self.validate_native_buffer_descriptor_range(offset,range,true)?;}}
            let checked_size=|range|usize::try_from(range).map_err(|_|GpuError::SizeOverflow);
            self.check(pass.source,pass.offsets[0],checked_size(ranges[0])?)?;
            if let Some(second)=pass.second {self.check(second,pass.offsets[2],checked_size(ranges[2])?)?;}
            self.check(pass.destination,pass.offsets[1],checked_size(ranges[1])?)?;self.check(pass.count,0,16)?;
            let destination_handle=pass.destination.buffer.as_ref().map(|r|r.handle).ok_or(GpuError::InvalidNativeHandle("compute storage buffer"))?;
            let descriptors=self.cached_compute_buffer_descriptors(pipeline,pass.source,pass.second,pass.destination,pass.count,ranges,pass.offsets)?;
            let handles=(pipeline.pipeline.handle()?,pipeline.layout.handle()?);
            let transition=BufferBarrier { s_type:44,next:ptr::null(),src_access:0x40,dst_access:0x2000|0x800|0x1000|0x20|0x40,src_family:u32::MAX,dst_family:u32::MAX,buffer:destination_handle,offset:pass.offsets[1],size:ranges[1] };
            prepared.push((descriptors,handles,transition,pass.groups));
        }
        let bind_pipeline=direct_command!(library,c"vkCmdBindPipeline","vkCmdBindPipeline",BindPipeline);
        let bind_sets=direct_command!(library,c"vkCmdBindDescriptorSets","vkCmdBindDescriptorSets",BindDescriptorSets);
        let dispatch=direct_command!(library,c"vkCmdDispatch","vkCmdDispatch",Dispatch);
        let barrier=direct_command!(library,c"vkCmdPipelineBarrier","vkCmdPipelineBarrier",PipelineBarrier);
        let session=CommandSession::begin(&self.0)?;
        for (descriptors,(pipeline,layout),transition,groups) in &prepared {
            // SAFETY: owned checked buffer spans and immutable per-pass uniform.
            // The compute execution dependency also orders earlier reads before
            // subsequent writes; destination writes become visible to later
            // compute/transfer/host consumers.
            unsafe {
                bind_pipeline(session.command,1,*pipeline);
                bind_sets(session.command,1,*layout,0,1,&descriptors.set,0,ptr::null());
                dispatch(session.command,groups[0],1,1);
                barrier(session.command,0x800,0x800|0x1000|0x4000,0,0,ptr::null(),1,transition,0,ptr::null());
            }
        }
        session.finish(&self.0,|| {
            for pass in passes {
                std::mem::forget(Rc::clone(pass.source));
                if let Some(second)=pass.second { std::mem::forget(Rc::clone(second)); }
                std::mem::forget(Rc::clone(pass.destination));std::mem::forget(Rc::clone(pass.count));std::mem::forget(Rc::clone(pass.pipeline));
            }
            for (sets,_,_,_) in &prepared { std::mem::forget(Rc::clone(&sets.pool)); }
            std::mem::forget(Rc::clone(&self.0));
        })
    }

}

#[repr(C)]
#[derive(Default)]
struct FormatProperties { linear: u32, optimal: u32, buffer: u32 }
type GetFormatProperties = unsafe extern "system" fn(Handle, i32, *mut FormatProperties);

/// One device-wrapper-rooted multi-attachment framebuffer. The wrapper
/// owns the cache, never the native Context or a member texture. Its views
/// keep the original images alive without forming texture-to-texture cycles.
struct CachedPassFramebuffer {
    framebuffer:Rc<PersistentResource>,
    _views:Vec<Rc<PersistentResource>>,
    pipeline:Rc<PersistentRenderPipeline>,
    attachments:Vec<(Weak<PersistentTexture>,u32,TextureAspect)>,
    extent:crate::Extent2d,
}

/// One retained full-color framebuffer per texture. It owns the pipeline
/// (and render pass) rather than retaining the texture through a reference
/// cycle. The image owner's explicit Drop retires this cache first.
struct CachedColorFramebuffer {
    framebuffer: Rc<PersistentResource>,
    _view: Rc<PersistentResource>,
    depth_view: Option<Rc<PersistentResource>>,
    resolve_view: Option<Rc<PersistentResource>>,
    pipeline: Rc<PersistentRenderPipeline>,
    mip: u32,
    depth_mip: Option<u32>,
    resolve_mip: Option<u32>,
    extent: crate::Extent2d,
}

pub(crate) type VulkanSequenceDraw<'a> = crate::render_plan::PreparedDraw<'a, PersistentTexture, PersistentBuffer, PersistentResource, PersistentResource, ShapedImage, ShapedView>;
pub(crate) type VulkanPipelineDraw<'a> = (&'a Rc<PersistentRenderPipeline>, &'a crate::render_plan::RenderPlan, VulkanSequenceDraw<'a>);

pub(crate) struct PersistentRenderPipeline {
    pipeline: Option<RawResource>,
    layout: Option<RawResource>,
    render_pass: Option<RawResource>,
    set_layout: Option<Rc<PersistentResource>>,
    descriptor_cache: RefCell<std::collections::VecDeque<CachedGraphDescriptor>>,
    context: Rc<Context>,
}

impl Drop for PersistentRenderPipeline {
    fn drop(&mut self) {
        // Release descriptor pools before the pipeline/layout owners.
        self.descriptor_cache.get_mut().clear();
        let device = self.context.device.as_ptr();
        // SAFETY: synchronous accepted operations complete before releasing
        // these owners; ambiguous commands retain the entire pipeline owner.
        if let Some(pipeline) = self.pipeline.take() { unsafe { pipeline.release(device) }; }
        if let Some(layout) = self.layout.take() { unsafe { layout.release(device) }; }
        if let Some(render_pass) = self.render_pass.take() { unsafe { render_pass.release(device) }; }
    }
}

impl PersistentDevice {
    pub(crate) fn create_graph_pipeline(&self, descriptor: crate::render_plan::GraphRenderDescriptor<'_>,
        plan: &crate::render_plan::RenderPlan) -> Result<Rc<PersistentRenderPipeline>, GpuError> {
        self.0.active()?;
        let limits=self.native_limits()?;
        if plan.vertex_buffers.len()>limits.max_vertex_bindings as usize
            ||plan.vertex_buffers.iter().map(|layout|layout.attributes.len()).sum::<usize>()>limits.max_vertex_attributes as usize
            ||plan.vertex_buffers.iter().any(|layout|layout.stride>limits.max_vertex_stride||layout.attributes.iter().any(|attr|attr.offset>limits.max_vertex_attribute_offset))
            ||plan.colors().count()>limits.max_color_attachments.min(limits.max_fragment_color_outputs) as usize
            ||plan.colors().next().is_some()&&limits.framebuffer_color_sample_counts&plan.samples()==0
            ||plan.depth().is_some()&&limits.framebuffer_depth_sample_counts&plan.samples()==0
            ||plan.depth().is_some_and(|depth|depth.format.has_stencil())&&limits.framebuffer_stencil_sample_counts&plan.samples()==0{
            return Err(GpuError::InvalidDescriptor("native Vulkan render pipeline device limits exceeded"));
        }
        let depth_options=plan.depth_raster_options();let support=self.0.depth_raster_support;
        if depth_options.clamp_depth&&!support.clamp_depth||depth_options.bounds.is_some()&&!support.bounds||depth_options.bias_clamp!=0.&&!support.bias_clamp{return Err(GpuError::NotImplemented(crate::Backend::Vulkan));}
        if plan.logic_operation().is_some()&&!self.0.logic_op{return Err(GpuError::NotImplemented(crate::Backend::Vulkan));}
        if plan.uses_dual_source_blend()&&!self.0.dual_src_blend{return Err(GpuError::NotImplemented(crate::Backend::Vulkan));}
        let msaa=plan.multisample_raster();
        if msaa.alpha_to_one&&!self.0.multisample_raster_support.alpha_to_one||(msaa.minimum_sample_shading.is_some()||plan.requires_sample_shading())&&!self.0.multisample_raster_support.sample_shading{return Err(GpuError::NotImplemented(crate::Backend::Vulkan));}
        if plan.point_size().is_some_and(|size| size > 1) && !self.0.large_points { return Err(GpuError::NotImplemented(crate::Backend::Vulkan)); }
        if plan.polygon_mode() == crate::api::PolygonMode::Line && !self.0.fill_mode_non_solid {
            return Err(GpuError::NotImplemented(crate::Backend::Vulkan));
        }
        if !self.0.image_cube_array && plan.bindings().iter().any(|binding| binding.shader.kind == crate::shader::BindingKind::ColorTextureCubeArray) {
            return Err(GpuError::NotImplemented(crate::Backend::Vulkan));
        }
        let get_format = direct_command!(&self.0.library, c"vkGetPhysicalDeviceFormatProperties", "vkGetPhysicalDeviceFormatProperties", GetFormatProperties);
        let mut props = FormatProperties::default();
        // SAFETY: live physical device and writable exact Vulkan structure.
        if !plan.is_depth_only() {
            unsafe { get_format(self.0.physical, offscreen::native_format(plan.color.format), &mut props) };
            if props.optimal & 0x80 == 0 || (plan.color.blend.is_some() && props.optimal & 0x100 == 0) {
                return Err(GpuError::InvalidDescriptor("native color target lacks required attachment/blend features"));
            }
            offscreen::require_attachment_samples(&self.0.library, self.0.physical, plan.color.format, plan.samples())?;
        }
        for second in plan.colors().skip(1) {
            if !self.0.independent_blend && (second.blend != plan.color.blend || second.write_mask != plan.color.write_mask) {
                return Err(GpuError::NotImplemented(crate::Backend::Vulkan));
            }
            unsafe { get_format(self.0.physical, offscreen::native_format(second.format), &mut props) };
            if props.optimal & 0x80 == 0 || (second.blend.is_some() && props.optimal & 0x100 == 0) {
                return Err(GpuError::InvalidDescriptor("second color target lacks required attachment/blend features"));
            }
            offscreen::require_attachment_samples(&self.0.library, self.0.physical, second.format, plan.samples())?;
        }
        if let Some(depth) = plan.depth() {
            offscreen::require_attachment_samples(&self.0.library, self.0.physical, depth.format, plan.samples())?;
            unsafe { get_format(self.0.physical, offscreen::native_format(depth.format), &mut props) };
            if props.optimal & 0x200 == 0 { return Err(GpuError::InvalidDescriptor("native depth attachment format unsupported")); }
        }
        for layout in &plan.vertex_buffers {
            for attribute in &layout.attributes {
                use crate::api::VertexFormat;
                let format = match attribute.format {
                    VertexFormat::Float32 => 100, VertexFormat::Float32x2 => 103, VertexFormat::Float32x3 => 106,
                    VertexFormat::Float32x4 => 109, VertexFormat::Unorm8x4 => 37, VertexFormat::Snorm8x4 => 38,
                    VertexFormat::Uint32 => 98, VertexFormat::Uint32x2 => 101, VertexFormat::Uint32x3=>104, VertexFormat::Uint32x4 => 107,
                    VertexFormat::Uint8x4 => 41, VertexFormat::Uint16x4 => 95,
                    VertexFormat::Sint32=>99,VertexFormat::Sint32x2=>102,VertexFormat::Sint32x3=>105,VertexFormat::Sint32x4=>108,VertexFormat::Sint8x4=>42,VertexFormat::Sint16x4=>96,
                    VertexFormat::Uint8x2=>20,VertexFormat::Sint8x2=>21,VertexFormat::Unorm8x2=>16,VertexFormat::Snorm8x2=>17,VertexFormat::Uint16x2=>81,VertexFormat::Sint16x2=>82,VertexFormat::Unorm16x2=>77,VertexFormat::Snorm16x2=>78,
                    VertexFormat::Uint8x3=>27,VertexFormat::Sint8x3=>28,VertexFormat::Unorm8x3=>23,VertexFormat::Snorm8x3=>24,VertexFormat::Uint16x3=>88,VertexFormat::Sint16x3=>89,VertexFormat::Unorm16x3=>84,VertexFormat::Snorm16x3=>85,VertexFormat::Float16x3=>90,
                    VertexFormat::Unorm16x4 => 91, VertexFormat::Snorm16x4 => 92,
                    VertexFormat::Float16x2 => 83, VertexFormat::Float16x4 => 97,
                };
                let mut props = FormatProperties::default();
                unsafe { get_format(self.0.physical, format, &mut props) };
                if props.buffer & 0x40 == 0 { return Err(GpuError::InvalidDescriptor("native format lacks vertex buffer support")); }
            }
        }
        let set_layout = self.create_graph_set_layout(plan)?;
        let set_handle = set_layout.as_ref().map(|layout| layout.handle()).transpose()?;
        let resources = offscreen::triangle::create_graph_pipeline(&self.0.library, self.0.reference(), descriptor, plan, set_handle,self.pipeline_cache()?)?;
        Ok(Rc::new(PersistentRenderPipeline {
            pipeline: Some(resources.pipeline.into_raw()), layout: Some(resources.layout.into_raw()),
            render_pass: Some(resources.render_pass.into_raw()), set_layout, descriptor_cache: RefCell::new(std::collections::VecDeque::new()), context: Rc::clone(&self.0),
        }))
    }

    fn cached_color_framebuffer(&self, pipeline: &Rc<PersistentRenderPipeline>,
        draw: &crate::render_plan::PreparedDraw<'_, PersistentTexture, PersistentBuffer, PersistentResource, PersistentResource, ShapedImage, ShapedView>,
        render_pass: Resource) -> Result<Rc<CachedColorFramebuffer>, GpuError> {
        let (target, mip, extent) = (draw.target, draw.mip, draw.extent);
        let depth = draw.depth.as_ref().map(|depth| (depth.texture, depth.mip));
        let resolve = draw.resolve;
        // This cache is rooted in a color texture. Depth cannot own one,
        // and a resolve edge strictly decreases the sample count. These
        // restrictions prevent target -> attachment -> target ownership cycles.
        if target.descriptor.format().is_depth()
            || depth.is_some_and(|(texture, _)| !texture.descriptor.format().is_depth())
            || resolve.is_some_and(|(texture, _)| target.descriptor.samples() == 1 || texture.descriptor.samples() != 1 || Rc::ptr_eq(texture, target)) {
            return Err(GpuError::InvalidDescriptor("invalid retained color framebuffer attachments"));
        }
        let matches_attachment = |cached: &Option<Rc<PersistentResource>>, mip: Option<u32>, requested: Option<(&Rc<PersistentTexture>, u32)>| match (cached, requested) {
            (Some(view), Some((texture, level))) => mip == Some(level) && view._parent.as_ref().is_some_and(|parent| Rc::ptr_eq(parent, texture)),
            (None, None) => true,
            _ => false,
        };
        // A direct swapchain image alias lives only for one acquire, whereas
        // its image-specific cache lives until the owning swapchain retires.
        #[cfg(any(target_os = "windows", target_os = "android"))]
        let cache_slot = if let Some((_, frame)) = &target.presentation { frame.framebuffer_slot()? } else { &target.color_framebuffer };
        #[cfg(not(any(target_os = "windows", target_os = "android")))]
        let cache_slot = &target.color_framebuffer;
        if let Some(cached) = cache_slot.borrow().as_ref() {
            if Rc::ptr_eq(&cached.pipeline, pipeline) && cached.mip == mip && cached.extent == extent
                && matches_attachment(&cached.depth_view, cached.depth_mip, depth)
                && matches_attachment(&cached.resolve_view, cached.resolve_mip, resolve) {
                return Ok(Rc::clone(cached));
            }
        }
        let mut view = self.create_view(target, target.descriptor, TextureViewDescriptor { base_mip: mip, mip_count: 1, aspect: TextureAspect::Color })?;
        // Unique fresh view is owned by its own target's cache and synchronous
        // draws; drop its strong parent to avoid a self-reference cycle.
        let owner = Rc::get_mut(&mut view).ok_or(GpuError::InvalidDescriptor("fresh cached framebuffer view was shared"))?;
        drop(owner._parent.take());
        let depth_view = depth.map(|(texture, mip)| self.create_view(texture, texture.descriptor, TextureViewDescriptor {
            base_mip: mip, mip_count: 1, aspect: if texture.descriptor.format().has_stencil() { TextureAspect::DepthStencil } else { TextureAspect::Depth }
        })).transpose()?;
        let resolve_view = resolve.map(|(texture, mip)| self.create_view(texture, texture.descriptor, TextureViewDescriptor {
            base_mip: mip, mip_count: 1, aspect: TextureAspect::Color
        })).transpose()?;
        let mut views = Vec::with_capacity(3);
        views.push(view.handle()?);
        if let Some(depth) = &depth_view { views.push(depth.handle()?); }
        if let Some(resolve) = &resolve_view { views.push(resolve.handle()?); }
        let framebuffer = self.own_raw(offscreen::triangle::graph_framebuffer(
            &self.0.library, self.0.reference(), render_pass, &views, extent)?.into_raw());
        let cached = Rc::new(CachedColorFramebuffer { framebuffer, _view:view, depth_view, resolve_view, pipeline: Rc::clone(pipeline), mip, extent,
            depth_mip: depth.map(|(_, mip)| mip), resolve_mip: resolve.map(|(_, mip)| mip) });
        *cache_slot.borrow_mut() = Some(Rc::clone(&cached));
        Ok(cached)
    }

    /// Record several compatible color pipeline draws within one native render
    /// pass. The current subset has one shared attachment and read-only inputs.
    fn cached_pass_framebuffer(&self,pipeline:&Rc<PersistentRenderPipeline>,render_pass:Resource,extent:crate::Extent2d,attachments:&[(&Rc<PersistentTexture>,u32,TextureAspect)]) -> Result<Rc<CachedPassFramebuffer>,GpuError> {
        if !Rc::ptr_eq(&pipeline.context,&self.0) {return Err(GpuError::InvalidDescriptor("framebuffer pipeline belongs to another Vulkan device owner"));}
        for (texture,mip,_) in attachments {self.texture_owner(texture)?;texture.mip_index(*mip)?;}
        // A retained exact hit already proved its immutable descriptor
        // footprint. Compare borrowed attachment identities directly rather
        // than allocating a vector of weak handles or re-summing mip sizes.
        if let Some(cache)=self.2.borrow().as_ref() {
            if Rc::ptr_eq(&cache.pipeline,pipeline)&&cache.extent==extent&&cache.attachments.len()==attachments.len()&&cache.attachments.iter().zip(attachments).all(|((a,am,aa),(b,bm,ba))|a.as_ptr()==Rc::as_ptr(b)&&am==bm&&aa==ba) {
                return Ok(Rc::clone(cache));
            }
        }
        // At most one entry with a conservative 64 MiB total logical
        // attachment footprint. Larger ordinary targets remain transient.
        let eligible=attachments.iter().try_fold(0u64,|size,(texture,_,_)| size.checked_add(texture.descriptor.logical_texel_bytes().ok()?)).is_some_and(|size|size<=64*1024*1024);
        let keys:Vec<_>=attachments.iter().map(|(texture,mip,aspect)|(Rc::downgrade(texture),*mip,*aspect)).collect();
        let views=attachments.iter().map(|(texture,mip,aspect)|self.create_view(texture,texture.descriptor,TextureViewDescriptor {base_mip:*mip,mip_count:1,aspect:*aspect})).collect::<Result<Vec<_>,_>>()?;
        let handles=views.iter().map(|view|view.handle()).collect::<Result<Vec<_>,_>>()?;
        let framebuffer=self.own_raw(offscreen::triangle::graph_framebuffer(&self.0.library,self.0.reference(),render_pass,&handles,extent)?.into_raw());
        let result=Rc::new(CachedPassFramebuffer {framebuffer,_views:views,pipeline:Rc::clone(pipeline),attachments:keys,extent});
        if eligible { *self.2.borrow_mut()=Some(Rc::clone(&result)); }
        Ok(result)
    }

    pub(crate) fn draw_graph_sequence(&self, draws: &[VulkanPipelineDraw<'_>]) -> Result<(), GpuError> {
        let (first_pipeline, first_plan, first) = draws.first().ok_or(GpuError::InvalidDescriptor("empty graph sequence"))?;
        if !Rc::ptr_eq(&first_pipeline.context,&self.0) {return Err(GpuError::InvalidDescriptor("sequence pipeline belongs to another Vulkan device owner"));}
        self.texture_owner(first.target)?;
        let depth_only = first_plan.is_depth_only();
        let samples = first_plan.samples();
        let preserve_color = first_plan.preserve_color();
        let preserve_depth = first_plan.preserve_depth();
        if preserve_color && first.target.layouts.get()[first.target.mip_index(first.mip)?] == UNDEFINED {
            return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized Vulkan sequence color attachment"));
        }
        if let Some((resolve, _)) = first.resolve { self.texture_owner(resolve)?; }
        let uses_stencil = first_plan.stencil().is_some();
        if let Some(depth) = &first.depth {
            self.texture_owner(depth.texture)?;
            if preserve_depth && depth.texture.layouts.get()[depth.texture.mip_index(depth.mip)?] == UNDEFINED {
                return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized Vulkan sequence depth attachment"));
            }
        }
        let first_render_pass = first_pipeline.render_pass.as_ref().ok_or(GpuError::InvalidNativeHandle("graph sequence render pass"))?.handle;
        let library = &self.0.library;
        let extras: Vec<_> = first.second_color.iter().chain(&first.additional_colors).collect();
        let mut attachments = Vec::new();
        let mut extra_transitions = Vec::new();
        let mut extra_resolve_transitions = Vec::new();
        let cache = if !depth_only && extras.is_empty() { Some(self.cached_color_framebuffer(first_pipeline, first, first_render_pass)?) } else { None };
        let shared = if cache.is_some() { None } else {
            if !depth_only { attachments.push((first.target,first.mip,TextureAspect::Color)); }
            for color in &extras {
                self.texture_owner(color.texture)?;
                if preserve_color && color.texture.layouts.get()[color.texture.mip_index(color.mip)?] == UNDEFINED { return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized sequence extra color")); }
                attachments.push((color.texture,color.mip,TextureAspect::Color));
                extra_transitions.push(color.texture.transition(color.mip,COLOR_ATTACHMENT)?);
            }
            if let Some(depth) = &first.depth { attachments.push((depth.texture,depth.mip,if uses_stencil {TextureAspect::DepthStencil}else{TextureAspect::Depth})); }
            if let Some((resolve,mip)) = first.resolve { attachments.push((resolve,mip,TextureAspect::Color)); }
            for (resolve,mip) in extras.iter().filter_map(|color| color.resolve) {
                self.texture_owner(resolve)?;
                attachments.push((resolve,mip,TextureAspect::Color));
                extra_resolve_transitions.push(resolve.transition(mip,COLOR_ATTACHMENT)?);
            }
            Some(self.cached_pass_framebuffer(first_pipeline,first_render_pass,first.extent,&attachments)?)
        };
        let framebuffer=cache.as_ref().map(|cache| &cache.framebuffer).or_else(||shared.as_ref().map(|cache|&cache.framebuffer)).ok_or(GpuError::InvalidNativeHandle("sequence framebuffer"))?;
        let framebuffer_handle=framebuffer.handle()?;
        let extra_clears: Vec<_> = extras.iter().map(|color| color.clear).collect();
        let mut prepared = Vec::with_capacity(draws.len());
        for (pipeline, plan, draw) in draws {
            if !Rc::ptr_eq(&pipeline.context, &self.0) || !Rc::ptr_eq(draw.target, first.target) || draw.mip != first.mip || draw.extent != first.extent
                || plan.preserve_depth() != preserve_depth || plan.stencil().is_some() != uses_stencil || plan.samples() != samples
                || plan.is_depth_only() != depth_only || plan.preserve_color() != preserve_color || (!draw.additional.is_empty() && draw.indirect.is_none()) {
                return Err(GpuError::InvalidDescriptor("incompatible graph sequence pass"));
            }
            let first_colors = first.second_color.iter().chain(&first.additional_colors);
                let next_colors = draw.second_color.iter().chain(&draw.additional_colors);
                let same_extra = first_colors.clone().count() == next_colors.clone().count() && first_colors.zip(next_colors).all(|(a,b)| {
                    Rc::ptr_eq(a.texture,b.texture) && a.mip == b.mip && a.clear.map(f32::to_bits) == b.clear.map(f32::to_bits)
                        && match (a.resolve,b.resolve) { (None,None) => true, (Some((a,am)),Some((b,bm))) => Rc::ptr_eq(a,b) && am == bm, _ => false }
                });
                if !same_extra { return Err(GpuError::InvalidDescriptor("incompatible extra sequence color attachments")); }
                let shared_resolve = match (first.resolve, draw.resolve) {
                (None, None) => depth_only || samples == 1,
                (Some((first, first_mip)), Some((resolve, level))) => samples > 1 && Rc::ptr_eq(first, resolve) && first_mip == level,
                _ => false,
            };
            if !shared_resolve { return Err(GpuError::InvalidDescriptor("incompatible graph sequence resolve attachment")); }
            let shared_depth = match (&first.depth, &draw.depth) {
                (None, None) => !uses_stencil,
                (Some(first), Some(depth)) => Rc::ptr_eq(first.texture, depth.texture) && first.mip == depth.mip
                    && first.clear.to_bits() == depth.clear.to_bits() && first.stencil_clear == depth.stencil_clear && (uses_stencil || depth.stencil_clear == 0) && depth.texture.descriptor.format().has_stencil() == uses_stencil,
                _ => false,
            };
            if !shared_depth { return Err(GpuError::InvalidDescriptor("incompatible graph sequence depth attachment")); }
            let mut vertices = Vec::with_capacity(draw.vertices.len());
            for (buffer, offset) in &draw.vertices {
                self.check(buffer, *offset, 0)?;
                vertices.push((buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("sequence vertex buffer"))?.handle, *offset));
            }
            let index = if let Some((buffer, offset, format)) = draw.index {
                self.check(buffer, offset, 0)?;
                Some((buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("sequence index buffer"))?.handle, offset, format))
            } else { None };
            let pipe = pipeline.pipeline.as_ref().ok_or(GpuError::InvalidNativeHandle("sequence pipeline"))?.handle;
            let layout = pipeline.layout.as_ref().ok_or(GpuError::InvalidNativeHandle("sequence pipeline layout"))?.handle;
            let indirect = if let Some((buffer,stride)) = draw.indirect {
                let expected = if index.is_some() {20} else {16};
                if stride!=expected { return Err(GpuError::InvalidDescriptor("sequence indirect stride mismatch")); }
                self.check(buffer,0,(draw.additional.len()+1).checked_mul(stride as usize).ok_or(GpuError::SizeOverflow)?)?;
                Some((buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("sequence indirect buffer"))?.handle,stride,self.0.multi_draw_indirect))
            } else { None };
            let descriptors = self.prepare_graph_descriptors(pipeline, draw, &draw.bindings)?;
            prepared.push((pipe, layout, vertices, index, descriptors,indirect));
        }
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let color = if depth_only { None } else { Some(first.target.transition(first.mip, COLOR_ATTACHMENT)?) };
        let resolve_transition = first.resolve.map(|(resolve, level)| resolve.transition(level, COLOR_ATTACHMENT)).transpose()?;
        let depth_transition = first.depth.as_ref().map(|depth| depth.texture.transition(depth.mip, DEPTH_ATTACHMENT)).transpose()?;
        let session = CommandSession::begin(&self.0)?;
        let mut sampled_seen = std::collections::BTreeSet::new();
        let mut shaped_seen = std::collections::BTreeSet::new();
        for (_, _, _, _, descriptors, _) in &prepared {
            if let Some(descriptors) = descriptors {
                for sampled in &descriptors.sampled {
                    if sampled_seen.insert((Rc::as_ptr(sampled.texture), sampled.index)) {
                        // SAFETY: exact owner and tracked initialized read-only subresource.
                        unsafe { barrier(session.command, sampled.source_stage, SHADER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                            (&sampled.barrier as *const ImageBarrier).cast()) };
                    }
                }
                for sampled in &descriptors.shaped {
                    if shaped_seen.insert((Rc::as_ptr(sampled.image), sampled.index)) {
                        // SAFETY: same tracked shaped sampled resource rules.
                        unsafe { barrier(session.command, sampled.source_stage, SHADER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                            (&sampled.barrier as *const ImageBarrier).cast()) };
                    }
                }
            }
        }
        // SAFETY: shared color attachment transitioned once for this entire pass.
        if let Some((_,stage,transition)) = &color { unsafe { barrier(session.command, *stage, COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast()) }; }
        for (_,stage,transition) in extra_transitions.iter().chain(&extra_resolve_transitions) {
            // SAFETY: matching owned extra color and resolve subresources.
            unsafe { barrier(session.command,*stage,COLOR_STAGE,0,0,ptr::null(),0,ptr::null(),1,(transition as *const ImageBarrier).cast()) };
        }
        if let Some((_, stage, transition)) = &resolve_transition {
            // SAFETY: the shared owned resolve image is written at the end of this pass.
            unsafe { barrier(session.command, *stage, COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast()) };
        }
        if let Some((_, stage, transition)) = &depth_transition {
            // SAFETY: same owned depth/stencil attachment for entire compatible pass.
            unsafe { barrier(session.command, *stage, DEPTH_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (transition as *const ImageBarrier).cast()) };
        }
        for (number, ((_, plan, draw), (pipeline, layout, buffers, index, descriptors,indirect))) in draws.iter().zip(&prepared).enumerate() {
            // All admitted render passes have the same ordered color formats and
            // sample count and optional common depth/resolve formats; render-pass compatibility
            // permits switching the graphics pipeline within the first pass.
            let span_geometry = (0..draw.additional.len()).map(|_| None).collect::<Vec<_>>();
            let span_sets = vec![None; draw.additional.len()];
            offscreen::triangle::record_graph(library, session.command, offscreen::triangle::GraphDrawCommands {
                pipeline: *pipeline, render_pass: first_render_pass, framebuffer: framebuffer_handle, layout: *layout,
                descriptor_set: descriptors.as_ref().map(|d| d.set), extent: draw.extent, clear: draw.clear,
                depth_clear: draw.depth.as_ref().map(|depth| depth.clear), extra_clears: &extra_clears, stencil_clear: draw.depth.as_ref().map_or(0, |depth| depth.stencil_clear), depth_only, viewport: draw.viewport, scissor: draw.scissor,
                buffers, index: *index, range: draw.range, instances: draw.instances, base_vertex: draw.base_vertex,
                stencil_reference: draw.stencil_reference, default_stencil_reference: plan.stencil().map(|state| state.references()), blend_constant: (!depth_only).then(|| draw.blend_constant.unwrap_or(plan.blend_constant())),
                additional: draw.additional, span_geometry: &span_geometry, span_sets: &span_sets, indirect: *indirect, begin_pass: number == 0, end_pass: number + 1 == draws.len(),
            })?;
        }
        #[cfg(any(target_os = "android", target_os = "windows"))]
        let final_layout = if first.target.presentation.is_some() { PRESENT_SRC } else { COLOR_ATTACHMENT };
        #[cfg(not(any(target_os = "android", target_os = "windows")))]
        let final_layout = COLOR_ATTACHMENT;
        if final_layout == PRESENT_SRC {
            let present = ImageBarrier { s_type: 45, next: ptr::null(), src_access: COLOR_WRITE, dst_access: 0,
                old_layout: COLOR_ATTACHMENT, new_layout: PRESENT_SRC, src_family: u32::MAX, dst_family: u32::MAX,
                image: first.target.get_image()?, range: ImageRange { aspect_mask: 1, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 } };
            // SAFETY: last compatible pass draw ended and stored the acquired image.
            unsafe { barrier(session.command, COLOR_STAGE, 0x2000, 0, 0, ptr::null(), 0, ptr::null(), 1, (&present as *const ImageBarrier).cast()); }
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(first.target));
            if let Some((resolve, _)) = first.resolve { std::mem::forget(Rc::clone(resolve)); }
            if let Some(depth) = &first.depth { std::mem::forget(Rc::clone(depth.texture)); }
            if let Some(cache) = &cache { std::mem::forget(Rc::clone(cache)); }
            if let Some(shared)=&shared {std::mem::forget(Rc::clone(shared));}
            for (pipeline, _, draw) in draws {
                std::mem::forget(Rc::clone(pipeline));
                for (buffer, _) in &draw.vertices { std::mem::forget(Rc::clone(buffer)); }
                if let Some((buffer,_)) = draw.indirect { std::mem::forget(Rc::clone(buffer)); }
                if let Some((buffer, _, _)) = draw.index { std::mem::forget(Rc::clone(buffer)); }
                for binding in &draw.bindings {
                    use crate::render_plan::PreparedResource;
                    match &binding.resource {
                        PreparedResource::Uniform { buffer, .. } => std::mem::forget(Rc::clone(buffer)),
                        PreparedResource::Sampler { sampler, .. } => std::mem::forget(Rc::clone(sampler)),
                        PreparedResource::Texture { texture, view, .. } => { std::mem::forget(Rc::clone(texture)); std::mem::forget(Rc::clone(view)); }
                        PreparedResource::ShapedTexture { image, view, .. } => { std::mem::forget(Rc::clone(image)); std::mem::forget(Rc::clone(view)); }
                    }
                }
            }
            for (_, _, _, _, descriptors, _) in &prepared {
                if let Some(descriptors) = descriptors { std::mem::forget(Rc::clone(&descriptors.pool)); }
            }
            std::mem::forget(Rc::clone(&self.0));
        });
        if let Some((index,_,_)) = color { first.target.set_layout(index, if completed.is_ok() { final_layout } else { UNKNOWN }); }
        if let (Some((resolve, _)), Some((index, _, _))) = (first.resolve, &resolve_transition) { resolve.set_layout(*index, if completed.is_ok() { COLOR_ATTACHMENT } else { UNKNOWN }); }
        if let (Some(depth), Some((index, _, _))) = (&first.depth, depth_transition) { depth.texture.set_layout(index, if completed.is_ok() { DEPTH_ATTACHMENT } else { UNKNOWN }); }
        for (color,(index,_,_)) in extras.iter().zip(&extra_transitions) { color.texture.set_layout(*index,if completed.is_ok() { COLOR_ATTACHMENT } else { UNKNOWN }); }
        for ((resolve,_),(index,_,_)) in extras.iter().filter_map(|color| color.resolve).zip(&extra_resolve_transitions) { resolve.set_layout(*index,if completed.is_ok() { COLOR_ATTACHMENT } else { UNKNOWN }); }
        for (_, _, _, _, descriptors, _) in prepared {
            if let Some(descriptors) = descriptors {
                for sampled in descriptors.sampled { sampled.texture.set_layout(sampled.index, if completed.is_ok() { SHADER_READ } else { UNKNOWN }); }
                for sampled in descriptors.shaped { sampled.image.layouts[sampled.index].set(if completed.is_ok() { SHADER_READ } else { UNKNOWN }); }
            }
        }
        completed
    }

    pub(crate) fn draw_graph(&self, pipeline: &Rc<PersistentRenderPipeline>, plan: &crate::render_plan::RenderPlan,
        draw: crate::render_plan::PreparedDraw<'_, PersistentTexture, PersistentBuffer, PersistentResource, PersistentResource, ShapedImage, ShapedView>) -> Result<(), GpuError> {
        self.texture_owner(draw.target)?;
        if plan.preserve_color() && draw.target.layouts.get()[draw.target.mip_index(draw.mip)?] == UNDEFINED {
            return Err(GpuError::InvalidDescriptor("cannot load uninitialized Vulkan color attachment"));
        }
        if let Some((resolve, _)) = draw.resolve { self.texture_owner(resolve)?; }
        for color in draw.second_color.iter().chain(&draw.additional_colors) {
            self.texture_owner(color.texture)?;
            if let Some((resolve, _)) = color.resolve { self.texture_owner(resolve)?; }
            if plan.preserve_color() && color.texture.layouts.get()[color.texture.mip_index(color.mip)?] == UNDEFINED {
                return Err(GpuError::InvalidDescriptor("cannot preserve uninitialized second Vulkan color"));
            }
        }
        if let Some(depth) = &draw.depth {
            self.texture_owner(depth.texture)?;
            let index = depth.texture.mip_index(depth.mip)?;
            if plan.preserve_depth() && depth.texture.layouts.get()[index] == UNDEFINED {
                return Err(GpuError::InvalidDescriptor("cannot load uninitialized Vulkan depth attachment"));
            }
            if !depth.clear.is_finite() { return Err(GpuError::InvalidDescriptor("invalid depth clear")); }
        }
        if !Rc::ptr_eq(&self.0, &pipeline.context) {
            return Err(GpuError::InvalidDescriptor("pipeline belongs to another Vulkan device owner"));
        }
        let mut vertices = Vec::with_capacity(draw.vertices.len());
        for (buffer, offset) in &draw.vertices {
            self.check(buffer, *offset, 0)?;
            let handle = buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("vertex buffer"))?.handle;
            vertices.push((handle, *offset));
        }
        let index = if let Some((buffer, offset, format)) = draw.index {
            self.check(buffer, offset, 0)?;
            let handle = buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("index buffer"))?.handle;
            Some((handle, offset, format))
        } else { None };
        let indirect = if let Some((buffer, stride)) = draw.indirect {
            let expected = if index.is_some() { 20 } else { 16 };
            if stride != expected || draw.span_geometry.iter().any(Option::is_some) || draw.span_bindings.iter().any(Option::is_some)
                || draw.additional.iter().any(|span| span.viewport.is_some() || span.scissor.is_some() || span.blend_constant.is_some() || span.stencil_reference != draw.stencil_reference) {
                return Err(GpuError::InvalidDescriptor("indirect draw buffer stride or overrides mismatch"));
            }
            let bytes = (draw.additional.len() + 1).checked_mul(stride as usize).ok_or(GpuError::SizeOverflow)?;
            self.check(buffer, 0, bytes)?;
            let handle = buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("indirect draw buffer"))?.handle;
            // Khronos Limit Requirements guarantee at least 65,535 indirect
            // draws when multiDrawIndirect is supported; our cap is 4,096.
            Some((handle, stride, self.0.multi_draw_indirect))
        } else { None };
        let span_geometry = draw.span_geometry.iter().map(|geometry| geometry.as_ref().map(|geometry| {
            let mut buffers = Vec::with_capacity(geometry.vertices.len());
            let mut offsets = Vec::with_capacity(geometry.vertices.len());
            for (buffer, offset) in &geometry.vertices {
                self.check(buffer, *offset, 0)?;
                buffers.push(buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("span vertex buffer"))?.handle);
                offsets.push(*offset);
            }
            let index = if let Some((buffer, offset, format)) = geometry.index {
                self.check(buffer, offset, 0)?;
                Some((buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("span index buffer"))?.handle, offset, format))
            } else { None };
            Ok::<_, GpuError>(offscreen::triangle::SpanGeometry { buffers, offsets, index })
        }).transpose()).collect::<Result<Vec<_>, GpuError>>()?;
        let pipeline_handle = pipeline.pipeline.as_ref().ok_or(GpuError::InvalidNativeHandle("graph pipeline"))?.handle;
        let render_pass = pipeline.render_pass.as_ref().ok_or(GpuError::InvalidNativeHandle("graph render pass"))?.handle;
        let layout = pipeline.layout.as_ref().ok_or(GpuError::InvalidNativeHandle("graph pipeline layout"))?.handle;
        let descriptors = self.prepare_graph_descriptors(pipeline, &draw, &draw.bindings)?;
        let span_descriptors = draw.span_bindings.iter().map(|material| match material {
            Some(bindings) => self.prepare_graph_descriptors(pipeline, &draw, bindings), None => Ok(None),
        }).collect::<Result<Vec<_>, GpuError>>()?;
        let span_sets: Vec<_> = span_descriptors.iter().map(|set| set.as_ref().map(|d| d.set)).collect();
        let color_transition = if !plan.is_depth_only() { Some(draw.target.transition(draw.mip,COLOR_ATTACHMENT)?) } else {None};
        let cached=if !plan.is_depth_only()&&draw.second_color.is_none()&&draw.additional_colors.is_empty() {Some(self.cached_color_framebuffer(pipeline,&draw,render_pass)?)}else{None};
        let library=&self.0.library;
        let extras:Vec<_>=draw.second_color.iter().chain(&draw.additional_colors).collect();
        let shared=if cached.is_some(){None}else{
            let mut attachments=Vec::with_capacity(9);
            if !plan.is_depth_only(){attachments.push((draw.target,draw.mip,TextureAspect::Color));}
            for color in &extras {attachments.push((color.texture,color.mip,TextureAspect::Color));}
            if let Some(depth)=&draw.depth {attachments.push((depth.texture,depth.mip,if depth.texture.descriptor.format().has_stencil(){TextureAspect::DepthStencil}else{TextureAspect::Depth}));}
            if let Some((resolve,mip))=draw.resolve {attachments.push((resolve,mip,TextureAspect::Color));}
            for (resolve,mip) in extras.iter().filter_map(|color|color.resolve){attachments.push((resolve,mip,TextureAspect::Color));}
            Some(self.cached_pass_framebuffer(pipeline,render_pass,draw.extent,&attachments)?)
        };
        let framebuffer=cached.as_ref().map(|cache|&cache.framebuffer).or_else(||shared.as_ref().map(|cache|&cache.framebuffer)).ok_or(GpuError::InvalidNativeHandle("graph framebuffer"))?;
        let extra_transitions=extras.iter().map(|color|color.texture.transition(color.mip,COLOR_ATTACHMENT)).collect::<Result<Vec<_>,_>>()?;
        let depth_transition=draw.depth.as_ref().map(|depth|depth.texture.transition(depth.mip,DEPTH_ATTACHMENT)).transpose()?;
        let resolve_transition=draw.resolve.map(|(texture,mip)|texture.transition(mip,COLOR_ATTACHMENT)).transpose()?;
        let extra_resolve_transitions=extras.iter().filter_map(|color|color.resolve).map(|(texture,mip)|texture.transition(mip,COLOR_ATTACHMENT)).collect::<Result<Vec<_>,_>>()?;
        let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
        let session = CommandSession::begin(&self.0)?;
        let mut sampled_seen = std::collections::BTreeSet::new();
        let mut shaped_seen = std::collections::BTreeSet::new();
        for descriptors in descriptors.iter().chain(span_descriptors.iter().flatten()) {
            for sampled in &descriptors.sampled {
                if sampled_seen.insert((Rc::as_ptr(sampled.texture), sampled.index)) {
                    // SAFETY: transition each owned subresource only once across all material sets.
                    unsafe { barrier(session.command, sampled.source_stage, SHADER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                        (&sampled.barrier as *const ImageBarrier).cast()) };
                }
            }
            for sampled in &descriptors.shaped {
                if shaped_seen.insert((Rc::as_ptr(sampled.image), sampled.index)) {
                    unsafe { barrier(session.command, sampled.source_stage, SHADER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                        (&sampled.barrier as *const ImageBarrier).cast()) };
                }
            }
        }
        // SAFETY: tracked layout transition into the render-pass color attachment.
        if let Some((_, source_stage, image_barrier)) = &color_transition {
            unsafe { barrier(session.command, *source_stage, COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                (image_barrier as *const ImageBarrier).cast()) };
        }
        for (_, stage, second_barrier) in &extra_transitions {
            unsafe { barrier(session.command, *stage, COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                (second_barrier as *const ImageBarrier).cast()) };
        }
        if let Some((_, stage, depth_barrier)) = &depth_transition {
            // SAFETY: validated depth aspect and tracked layout for this mip.
            unsafe { barrier(session.command, *stage, DEPTH_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                (depth_barrier as *const ImageBarrier).cast()) };
        }
        if let Some((_, stage, resolve_barrier)) = &resolve_transition {
            // SAFETY: owned matching single-sample resolve attachment.
            unsafe { barrier(session.command, *stage, COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1,
                (resolve_barrier as *const ImageBarrier).cast()) };
        }
        for (_, stage, resolve_barrier) in &extra_resolve_transitions {
            // SAFETY: owned matching extra single-sample resolve attachments.
            unsafe { barrier(session.command, *stage, COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (resolve_barrier as *const ImageBarrier).cast()) };
        }
        let extra_clears: Vec<_> = draw.second_color.iter().chain(&draw.additional_colors).map(|color| color.clear).collect();
        offscreen::triangle::record_graph(library, session.command, offscreen::triangle::GraphDrawCommands {
            pipeline: pipeline_handle, render_pass, framebuffer: framebuffer.handle()?, layout,
            descriptor_set: descriptors.as_ref().map(|d| d.set), extent: draw.extent,
            clear: draw.clear, depth_clear: draw.depth.as_ref().map(|d| d.clear), extra_clears: &extra_clears, stencil_clear: draw.depth.as_ref().map_or(0, |d| d.stencil_clear), depth_only: plan.is_depth_only(), viewport: draw.viewport, scissor: draw.scissor, buffers: &vertices, index, range: draw.range, instances: draw.instances,
            base_vertex: draw.base_vertex, stencil_reference: draw.stencil_reference, default_stencil_reference: plan.stencil().map(|state| state.references()), blend_constant: (!plan.is_depth_only()).then(|| draw.blend_constant.unwrap_or(plan.blend_constant())), additional: draw.additional, span_geometry: &span_geometry, span_sets: &span_sets, indirect, begin_pass: true, end_pass: true,
        })?;
        // An internal acquired-window alias has no owned image allocation.
        // A completed direct graph pass publishes the whole image for present
        // in this same native command buffer, without an offscreen copy.
        #[cfg(any(target_os = "android", target_os = "windows"))]
        let final_color_layout = if draw.target.presentation.is_some() { PRESENT_SRC } else { COLOR_ATTACHMENT };
        #[cfg(not(any(target_os = "android", target_os = "windows")))]
        let final_color_layout = COLOR_ATTACHMENT;
        if final_color_layout == PRESENT_SRC {
            let target_barrier = ImageBarrier { s_type: 45, next: ptr::null(), src_access: COLOR_WRITE, dst_access: 0,
                old_layout: COLOR_ATTACHMENT, new_layout: PRESENT_SRC, src_family: u32::MAX, dst_family: u32::MAX,
                image: draw.target.get_image()?, range: ImageRange { aspect_mask: 1, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 } };
            // SAFETY: exclusive acquired image, full render-pass stores finished,
            // no additional color/resolve target in this direct-window subset.
            unsafe { barrier(session.command, COLOR_STAGE, 0x2000, 0, 0, ptr::null(), 0, ptr::null(), 1, (&target_barrier as *const ImageBarrier).cast()); }
        }
        let completed = session.finish(&self.0, || {
            std::mem::forget(Rc::clone(pipeline));
            if let Some((buffer, _)) = draw.indirect { std::mem::forget(Rc::clone(buffer)); }
            std::mem::forget(Rc::clone(draw.target));
            if let Some(cache)=&cached {std::mem::forget(Rc::clone(cache));}
            if let Some(cache)=&shared {std::mem::forget(Rc::clone(cache));}
            if let Some(depth) = &draw.depth { std::mem::forget(Rc::clone(depth.texture)); }
            for color in draw.second_color.iter().chain(&draw.additional_colors) { std::mem::forget(Rc::clone(color.texture)); }
            if let Some((resolve, _)) = draw.resolve { std::mem::forget(Rc::clone(resolve)); }
            for (resolve, _) in draw.second_color.iter().chain(&draw.additional_colors).filter_map(|color| color.resolve) { std::mem::forget(Rc::clone(resolve)); }
            for (buffer, _) in &draw.vertices { std::mem::forget(Rc::clone(buffer)); }
            if let Some((buffer, _, _)) = draw.index { std::mem::forget(Rc::clone(buffer)); }
            for geometry in draw.span_geometry.iter().flatten() {
                for (buffer, _) in &geometry.vertices { std::mem::forget(Rc::clone(buffer)); }
                if let Some((buffer, _, _)) = geometry.index { std::mem::forget(Rc::clone(buffer)); }
            }
            for descriptors in descriptors.iter().chain(span_descriptors.iter().flatten()) { std::mem::forget(Rc::clone(&descriptors.pool)); }
            for binding in draw.bindings.iter().chain(draw.span_bindings.iter().flatten().flatten()) {
                use crate::render_plan::PreparedResource;
                match &binding.resource {
                    PreparedResource::Uniform { buffer, .. } => std::mem::forget(Rc::clone(buffer)),
                    PreparedResource::Sampler { sampler, .. } => std::mem::forget(Rc::clone(sampler)),
                    PreparedResource::Texture { texture, view, .. } => {
                        std::mem::forget(Rc::clone(texture)); std::mem::forget(Rc::clone(view));
                    }
                    PreparedResource::ShapedTexture { image, view, .. } => {
                        std::mem::forget(Rc::clone(image)); std::mem::forget(Rc::clone(view));
                    }
                }
            }
            std::mem::forget(Rc::clone(&self.0));
        });
        if let Some((index, _, _)) = &color_transition {
            draw.target.set_layout(*index, if completed.is_ok() { final_color_layout } else { UNKNOWN });
        }
        for (color, (index, _, _)) in draw.second_color.iter().chain(&draw.additional_colors).zip(&extra_transitions) {
            color.texture.set_layout(*index, if completed.is_ok() { COLOR_ATTACHMENT } else { UNKNOWN });
        }
        if let (Some(depth), Some((index, _, _))) = (&draw.depth, &depth_transition) {
            depth.texture.set_layout(*index, if completed.is_ok() { DEPTH_ATTACHMENT } else { UNKNOWN });
        }
        if let (Some((resolve, _)), Some((index, _, _))) = (draw.resolve, &resolve_transition) {
            resolve.set_layout(*index, if completed.is_ok() { COLOR_ATTACHMENT } else { UNKNOWN });
        }
        for ((resolve, _), (index, _, _)) in draw.second_color.iter().chain(&draw.additional_colors).filter_map(|color| color.resolve).zip(&extra_resolve_transitions) {
            resolve.set_layout(*index, if completed.is_ok() { COLOR_ATTACHMENT } else { UNKNOWN });
        }
        for descriptors in descriptors.into_iter().chain(span_descriptors.into_iter().flatten()) {
            for sampled in descriptors.sampled { sampled.texture.set_layout(sampled.index, if completed.is_ok() { SHADER_READ } else { UNKNOWN }); }
            for sampled in descriptors.shaped { sampled.image.layouts[sampled.index].set(if completed.is_ok() { SHADER_READ } else { UNKNOWN }); }
        }
        completed
    }
}

#[repr(C)]
struct DescriptorImage { sampler: Resource, view: Resource, layout: i32 }

struct SampledTransition<'a> {
    texture: &'a Rc<PersistentTexture>,
    index: usize,
    source_stage: u32,
    barrier: ImageBarrier,
}

struct ShapedSampledTransition<'a> { image: &'a Rc<ShapedImage>, index: usize, source_stage: u32, barrier: ImageBarrier }

/// A descriptor set is immutable after its native update. Weak identities
/// prevent address reuse and avoid retaining dead application resources.
/// The current draw holds its normal strong references through completion.
enum GraphDescriptorKey {
    Buffer { binding: u8, buffer: Weak<PersistentBuffer>, offset: u64, range: u64 },
    Sampler { binding: u8, sampler: Weak<PersistentResource> },
    Texture { binding: u8, view: Weak<PersistentResource> },
    Shaped { binding: u8, view: Weak<ShapedView> },
}
impl GraphDescriptorKey {
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Buffer { binding: a, buffer: x, offset: ao, range: ar },
                Self::Buffer { binding: b, buffer: y, offset: bo, range: br }) =>
                a == b && ao == bo && ar == br && Weak::ptr_eq(x, y),
            (Self::Sampler { binding: a, sampler: x }, Self::Sampler { binding: b, sampler: y }) =>
                a == b && Weak::ptr_eq(x, y),
            (Self::Texture { binding: a, view: x }, Self::Texture { binding: b, view: y }) =>
                a == b && Weak::ptr_eq(x, y),
            (Self::Shaped { binding: a, view: x }, Self::Shaped { binding: b, view: y }) =>
                a == b && Weak::ptr_eq(x, y),
            _ => false,
        }
    }
}
struct CachedGraphDescriptor {
    key: Vec<GraphDescriptorKey>,
    pool: Rc<PersistentResource>,
    set: Resource,
}
const GRAPH_DESCRIPTOR_CACHE_CAPACITY: usize = 4;

struct GraphDescriptors<'a> {
    pool: Rc<PersistentResource>,
    set: Resource,
    sampled: Vec<SampledTransition<'a>>,
    shaped: Vec<ShapedSampledTransition<'a>>,
}

fn descriptor_type(kind: crate::shader::BindingKind) -> i32 {
    use crate::shader::BindingKind;
    match kind {
        BindingKind::Uniform(_) | BindingKind::UniformMat3 | BindingKind::UniformMat4 | BindingKind::UniformMat4Array(_) | BindingKind::UniformMat3Array(_) | BindingKind::UniformVec4Array(_) => 6,
        BindingKind::ColorTexture1d | BindingKind::ColorTexture1dArray | BindingKind::ColorTexture2d | BindingKind::ColorTexture2dMs(_) | BindingKind::ColorTexture2dMsArray(_) | BindingKind::ColorTexture3d | BindingKind::ColorTextureCube | BindingKind::ColorTexture2dArray | BindingKind::ColorTextureCubeArray | BindingKind::DepthTexture2d | BindingKind::DepthTexture2dMs(_) | BindingKind::DepthTexture2dMsArray(_) | BindingKind::DepthTexture2dArray | BindingKind::DepthTextureCube | BindingKind::DepthTextureCubeArray => 2,
        BindingKind::Sampler | BindingKind::ComparisonSampler => 0,
    }
}

impl PersistentDevice {
    fn create_graph_set_layout(&self, plan: &crate::render_plan::RenderPlan) -> Result<Option<Rc<PersistentResource>>, GpuError> {
        if plan.bindings().is_empty() { return Ok(None); }
        use crate::api::ShaderStages;
        let bindings: Vec<_> = plan.bindings().iter().map(|binding| {
            let mut stages = 0;
            if binding.visibility.contains(ShaderStages::VERTEX) { stages |= 1; }
            if binding.visibility.contains(ShaderStages::FRAGMENT) { stages |= 0x10; }
            DescriptorBinding { binding: u32::from(binding.shader.binding), ty: descriptor_type(binding.shader.kind),
                count: 1, stages, immutable_samplers: ptr::null() }
        }).collect();
        self.validate_descriptor_counts(&bindings,plan.colors().count() as u32)?;
        let info = SetLayoutInfo { s_type: 32, next: ptr::null(), flags: 0,
            count: bindings.len() as u32, bindings: bindings.as_ptr() };
        let resource = create!(&self.0.library, self.0.reference(), info, SetLayoutInfo,
            c"vkCreateDescriptorSetLayout", "vkCreateDescriptorSetLayout", c"vkDestroyDescriptorSetLayout", "vkDestroyDescriptorSetLayout");
        Ok(Some(self.own_raw(resource)))
    }

    fn prepare_graph_descriptors<'a>(&self, pipeline: &PersistentRenderPipeline,
        draw: &crate::render_plan::PreparedDraw<'a, PersistentTexture, PersistentBuffer, PersistentResource, PersistentResource, ShapedImage, ShapedView>,
        bindings: &[crate::render_plan::PreparedBinding<'a, PersistentTexture, PersistentBuffer, PersistentResource, PersistentResource, ShapedImage, ShapedView>]) -> Result<Option<GraphDescriptors<'a>>, GpuError> {
        use crate::render_plan::PreparedResource;
        if bindings.is_empty() { return Ok(None); }
        let set_layout = pipeline.set_layout.as_ref().ok_or(GpuError::InvalidDescriptor("graph pipeline has no native binding layout"))?.handle()?;
        let device = self.0.reference();
        let library = &self.0.library;
        let mut counts = [0u32; 3]; // sampler, sampled image, uniform
        let mut sampled = Vec::<SampledTransition<'a>>::new();
        let mut shaped = Vec::<ShapedSampledTransition<'a>>::new();
        let mut buffer_infos = Vec::new();
        let mut image_infos = Vec::new();
        enum WriteIndex { Buffer(usize), Image(usize) }
        let mut indices = Vec::with_capacity(bindings.len());
        let mut key = Vec::with_capacity(bindings.len());
        let needs_linear = bindings.iter().any(|binding| matches!(&binding.resource,
            PreparedResource::Sampler { descriptor, .. } if descriptor.min_filter == FilterMode::Linear
                || descriptor.mag_filter == FilterMode::Linear || descriptor.mip_filter == FilterMode::Linear));
        let get_format = direct_command!(library, c"vkGetPhysicalDeviceFormatProperties", "vkGetPhysicalDeviceFormatProperties", GetFormatProperties);
        for binding in bindings {
            match &binding.resource {
                PreparedResource::Uniform { buffer, offset } => {
                    let range = binding.plan.shader.minimum_uniform_bytes().ok_or(GpuError::InvalidDescriptor("graph uniform range"))?;
                    self.validate_native_buffer_descriptor_range(*offset,range,false)?;
                    self.check(buffer, *offset, range as usize)?;
                    let handle = buffer.buffer.as_ref().ok_or(GpuError::InvalidNativeHandle("uniform buffer"))?.handle;
                    indices.push(WriteIndex::Buffer(buffer_infos.len()));
                    buffer_infos.push(DescriptorBuffer { buffer: handle, offset: *offset, range });
                    counts[2] += 1;
                    key.push(GraphDescriptorKey::Buffer { binding: binding.plan.shader.binding, buffer: Rc::downgrade(buffer), offset: *offset, range });
                }
                PreparedResource::Sampler { sampler, .. } => {
                    if !Rc::ptr_eq(&self.0, &sampler.context) { return Err(GpuError::InvalidDescriptor("foreign Vulkan sampler")); }
                    indices.push(WriteIndex::Image(image_infos.len()));
                    image_infos.push(DescriptorImage { sampler: sampler.handle()?, view: NULL_RESOURCE, layout: 0 });
                    counts[0] += 1;
                    key.push(GraphDescriptorKey::Sampler { binding: binding.plan.shader.binding, sampler: Rc::downgrade(sampler) });
                }
                PreparedResource::ShapedTexture { image, view, descriptor, format } => {
                    let overlaps=|texture:&PersistentTexture|texture.shaped_attachment.as_ref().is_some_and(|alias|Rc::ptr_eq(&alias.image,image)&&descriptor.contains_subresource(alias.mip,alias.layer));
                    if !Rc::ptr_eq(&self.0,&image.context)||!Rc::ptr_eq(image,&view._parent)||overlaps(draw.target)||draw.second_color.iter().chain(&draw.additional_colors).any(|color|overlaps(color.texture))||draw.depth.as_ref().is_some_and(|depth|overlaps(depth.texture))||draw.resolve.is_some_and(|(texture,_)|overlaps(texture))||draw.second_color.iter().chain(&draw.additional_colors).filter_map(|color|color.resolve).any(|(texture,_)|overlaps(texture)) {
                        return Err(GpuError::InvalidDescriptor("foreign shaped view or overlapping attachment"));
                    }
                    descriptor.validate(image.descriptor)?;
                    image.descriptor.validate_view_format(*format)?;
                    let mut props = FormatProperties::default();
                    unsafe { get_format(self.0.physical, offscreen::shaped_format(*format)?, &mut props) };
                    if props.optimal & 1 == 0 || (needs_linear && props.optimal & 0x1000 == 0) {
                        return Err(GpuError::InvalidDescriptor("native shaped sample/filter feature unavailable"));
                    }
                    for layer in descriptor.base_layer..descriptor.base_layer + descriptor.layer_count {
                        for mip in descriptor.base_mip..descriptor.base_mip + descriptor.mip_count {
                            let index = image.descriptor.subresource_index(mip, layer)?;
                            if !shaped.iter().any(|entry| Rc::ptr_eq(entry.image, image) && entry.index == index) {
                                let (_, source_stage, barrier, _) = image.transfer_state(mip, layer, SHADER_READ)?;
                                shaped.push(ShapedSampledTransition { image, index, source_stage, barrier });
                            }
                        }
                    }
                    let handle = view.resource.as_ref().ok_or(GpuError::InvalidNativeHandle("shaped sampled view"))?.handle;
                    indices.push(WriteIndex::Image(image_infos.len()));
                    image_infos.push(DescriptorImage { sampler: NULL_RESOURCE, view: handle, layout: SHADER_READ });
                    counts[1] += 1;
                    key.push(GraphDescriptorKey::Shaped { binding: binding.plan.shader.binding, view: Rc::downgrade(view) });
                }
                PreparedResource::Texture { texture, view, descriptor,format } => {
                    self.texture_owner(texture)?;
                    if !Rc::ptr_eq(&self.0,&view.context) || (Rc::ptr_eq(texture,draw.target)&&descriptor.contains_mip(draw.mip))
                        || draw.second_color.iter().chain(&draw.additional_colors).any(|c|Rc::ptr_eq(texture,c.texture)&&descriptor.contains_mip(c.mip))
                        || draw.depth.as_ref().is_some_and(|d|Rc::ptr_eq(texture,d.texture)&&descriptor.contains_mip(d.mip))
                        || draw.resolve.is_some_and(|(resolve,mip)|Rc::ptr_eq(texture,resolve)&&descriptor.contains_mip(mip)) || draw.second_color.iter().chain(&draw.additional_colors).filter_map(|color|color.resolve).any(|(resolve,mip)|Rc::ptr_eq(texture,resolve)&&descriptor.contains_mip(mip)) {
                        return Err(GpuError::InvalidDescriptor("foreign Vulkan texture view or feedback loop"));
                    }
                    descriptor.validate(texture.descriptor)?;texture.descriptor.validate_view_format(*format)?;
                    let mut props = FormatProperties::default();
                    // SAFETY: live physical device; exact writable format properties.
                    unsafe { get_format(self.0.physical, offscreen::native_format(*format), &mut props) };
                    if props.optimal & 1 == 0 || (needs_linear && props.optimal & 0x1000 == 0) {
                        return Err(GpuError::InvalidDescriptor("native sampled texture/filter feature unavailable"));
                    }
                    for mip in descriptor.base_mip..descriptor.base_mip + descriptor.mip_count {
                        if !sampled.iter().any(|entry| Rc::ptr_eq(entry.texture, texture) && entry.index == mip as usize) {
                            let (index, source_stage, barrier) = texture.transition(mip, SHADER_READ)?;
                            sampled.push(SampledTransition { texture, index, source_stage, barrier });
                        }
                    }
                    indices.push(WriteIndex::Image(image_infos.len()));
                    image_infos.push(DescriptorImage { sampler: NULL_RESOURCE, view: view.handle()?, layout: SHADER_READ });
                    counts[1] += 1;
                    key.push(GraphDescriptorKey::Texture { binding: binding.plan.shader.binding, view: Rc::downgrade(view) });
                }
            }
        }
        // Keep native allocations reusable without skipping any per-draw
        // ownership, feedback, format feature or layout/initialization checks.
        {
            let mut cache = pipeline.descriptor_cache.borrow_mut();
            if let Some(index) = cache.iter().position(|entry| entry.key.len() == key.len()
                && entry.key.iter().zip(&key).all(|(a,b)| a.matches(b))) {
                let entry = cache.remove(index).ok_or(GpuError::InvalidDescriptor("descriptor cache index"))?;
                let result = GraphDescriptors { pool: Rc::clone(&entry.pool), set: entry.set, sampled, shaped };
                cache.push_front(entry);
                return Ok(Some(result));
            }
        }
        let sizes: Vec<_> = [0, 2, 6].into_iter().zip(counts).filter(|(_, count)| *count != 0)
            .map(|(ty, count)| PoolSize { ty, count }).collect();
        let info = DescriptorPoolInfo { s_type: 33, next: ptr::null(), flags: 0,
            max_sets: 1, count: sizes.len() as u32, sizes: sizes.as_ptr() };
        let pool = self.own_raw(create!(library, device, info, DescriptorPoolInfo,
            c"vkCreateDescriptorPool", "vkCreateDescriptorPool", c"vkDestroyDescriptorPool", "vkDestroyDescriptorPool"));
        let allocate = direct_command!(library, c"vkAllocateDescriptorSets", "vkAllocateDescriptorSets", AllocateDescriptors);
        let update = direct_command!(library, c"vkUpdateDescriptorSets", "vkUpdateDescriptorSets", UpdateDescriptors);
        let info = DescriptorAllocate { s_type: 34, next: ptr::null(), pool: pool.handle()?, count: 1, layouts: &set_layout };
        let mut set = NULL_RESOURCE;
        // SAFETY: pool capacity exactly covers typed graph binding layout.
        result(unsafe { allocate(device.as_ptr(), &info, &mut set) })?;
        if set == NULL_RESOURCE { return Err(GpuError::InvalidNativeHandle("vkAllocateDescriptorSets")); }
        let writes: Vec<_> = bindings.iter().zip(indices).map(|(binding, index)| {
            let (image_info, buffer_info) = match index {
                WriteIndex::Buffer(i) => (ptr::null(), &buffer_infos[i] as *const DescriptorBuffer),
                WriteIndex::Image(i) => ((&image_infos[i] as *const DescriptorImage).cast(), ptr::null()),
            };
            DescriptorWrite { s_type: 35, next: ptr::null(), set, binding: u32::from(binding.plan.shader.binding),
                array_element: 0, count: 1, ty: descriptor_type(binding.plan.shader.kind), image_info,
                buffer_info, texel_views: ptr::null() }
        }).collect();
        // SAFETY: all descriptor arrays remain alive; owners retained until
        // completion and sampled image layouts transition before the draw.
        unsafe { update(device.as_ptr(), writes.len() as u32, writes.as_ptr(), 0, ptr::null()) };
        let mut cache = pipeline.descriptor_cache.borrow_mut();
        cache.push_front(CachedGraphDescriptor { key, pool: Rc::clone(&pool), set });
        if cache.len() > GRAPH_DESCRIPTOR_CACHE_CAPACITY { drop(cache.pop_back()); }
        Ok(Some(GraphDescriptors { pool, set, sampled, shaped }))
    }
}
