//! Fixed RGBA clear and transfer readback. No display surface or shader pipeline.
use super::{buffer, result, Allocator, Handle, Library, DeviceRef, VkVoidFunction};
use buffer::{DestroyResource, MemoryAllocateInfo, MemoryProperties, MemoryRequirements, OwnedResource, Resource, NULL_RESOURCE};
use crate::{GpuError, TextureDescriptor, TextureFormat, TextureUsage};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
pub(super) mod triangle;

pub(super) const WIDTH: u32 = 8;
pub(super) const HEIGHT: u32 = 8;
const BYTE_COUNT: usize = WIDTH as usize * HEIGHT as usize * 4;
const COLOR: [u8; 4] = [255, 0, 255, 255];
const FORMAT_RGBA8_UNORM: i32 = 37;
const IMAGE_USAGE_TRANSFER: u32 = 1 | 2;
const ASPECT_COLOR: u32 = 1;
const LAYOUT_UNDEFINED: i32 = 0;
const LAYOUT_TRANSFER_SOURCE: i32 = 6;
const LAYOUT_TRANSFER_DESTINATION: i32 = 7;
const QUEUE_FAMILY_IGNORED: u32 = u32::MAX;
const STAGE_TOP: u32 = 0x1;
const STAGE_TRANSFER: u32 = 0x1000;
const STAGE_HOST: u32 = 0x4000;
const ACCESS_TRANSFER_READ: u32 = 0x800;
const ACCESS_TRANSFER_WRITE: u32 = 0x1000;
const ACCESS_HOST_READ: u32 = 0x2000;
const DEVICE_LOST: i32 = -4;

// Serialize offscreen probes and disable the path after an ambiguous native
// completion failure. Resources are quarantined rather than destroyed while
// the driver could still be executing commands.
static LOCK: Mutex<()> = Mutex::new(());
static QUARANTINED: AtomicBool = AtomicBool::new(false);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Extent3d { width: u32, height: u32, depth: u32 }

#[repr(C)]
#[derive(Default)]
struct ImageFormatProperties {
    max_extent: Extent3d,
    max_mip_levels: u32,
    max_array_layers: u32,
    sample_counts: u32,
    max_resource_size: u64,
}

#[repr(C)]
struct ImageCreateInfo {
    s_type: i32,
    p_next: *const c_void,
    flags: u32,
    image_type: i32,
    format: i32,
    extent: Extent3d,
    mip_levels: u32,
    array_layers: u32,
    samples: u32,
    tiling: i32,
    usage: u32,
    sharing_mode: i32,
    queue_family_index_count: u32,
    queue_family_indices: *const u32,
    initial_layout: i32,
}

#[repr(C)]
struct CommandPoolCreateInfo {
    s_type: i32, p_next: *const c_void, flags: u32, queue_family_index: u32,
}

#[repr(C)]
struct CommandBufferAllocateInfo {
    s_type: i32, p_next: *const c_void, command_pool: Resource, level: i32, command_buffer_count: u32,
}

#[repr(C)]
struct CommandBufferBeginInfo {
    s_type: i32, p_next: *const c_void, flags: u32, inheritance_info: *const c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ImageSubresourceRange {
    aspect_mask: u32, base_mip_level: u32, level_count: u32,
    base_array_layer: u32, layer_count: u32,
}

const COLOR_RANGE: ImageSubresourceRange = ImageSubresourceRange {
    aspect_mask: ASPECT_COLOR, base_mip_level: 0, level_count: 1,
    base_array_layer: 0, layer_count: 1,
};

#[repr(C)]
struct ImageMemoryBarrier {
    s_type: i32,
    p_next: *const c_void,
    src_access_mask: u32,
    dst_access_mask: u32,
    old_layout: i32,
    new_layout: i32,
    src_queue_family_index: u32,
    dst_queue_family_index: u32,
    image: Resource,
    subresource_range: ImageSubresourceRange,
}

#[repr(C)]
struct BufferMemoryBarrier {
    s_type: i32,
    p_next: *const c_void,
    src_access_mask: u32,
    dst_access_mask: u32,
    src_queue_family_index: u32,
    dst_queue_family_index: u32,
    buffer: Resource,
    offset: u64,
    size: u64,
}

#[repr(C)]
struct ImageSubresourceLayers {
    aspect_mask: u32, mip_level: u32, base_array_layer: u32, layer_count: u32,
}

#[repr(C)]
struct Offset3d { x: i32, y: i32, z: i32 }

#[repr(C)]
struct BufferImageCopy {
    buffer_offset: u64,
    buffer_row_length: u32,
    buffer_image_height: u32,
    image_subresource: ImageSubresourceLayers,
    image_offset: Offset3d,
    image_extent: Extent3d,
}

#[repr(C)]
struct SubmitInfo {
    s_type: i32,
    p_next: *const c_void,
    wait_semaphore_count: u32,
    wait_semaphores: *const Resource,
    wait_dst_stage_mask: *const u32,
    command_buffer_count: u32,
    command_buffers: *const Handle,
    signal_semaphore_count: u32,
    signal_semaphores: *const Resource,
}

type GetImageFormatProperties = unsafe extern "system" fn(Handle, i32, i32, i32, u32, u32, *mut ImageFormatProperties) -> i32;
type CreateImage = unsafe extern "system" fn(Handle, *const ImageCreateInfo, Allocator, *mut Resource) -> i32;
type GetRequirements = unsafe extern "system" fn(Handle, Resource, *mut MemoryRequirements);
type GetMemoryProperties = unsafe extern "system" fn(Handle, *mut MemoryProperties);
type AllocateMemory = unsafe extern "system" fn(Handle, *const MemoryAllocateInfo, Allocator, *mut Resource) -> i32;
type BindImageMemory = unsafe extern "system" fn(Handle, Resource, Resource, u64) -> i32;
type CreateCommandPool = unsafe extern "system" fn(Handle, *const CommandPoolCreateInfo, Allocator, *mut Resource) -> i32;
type AllocateCommandBuffers = unsafe extern "system" fn(Handle, *const CommandBufferAllocateInfo, *mut Handle) -> i32;
type BeginCommandBuffer = unsafe extern "system" fn(Handle, *const CommandBufferBeginInfo) -> i32;
type EndCommandBuffer = unsafe extern "system" fn(Handle) -> i32;
type PipelineBarrier = unsafe extern "system" fn(Handle, u32, u32, u32, u32, *const c_void, u32, *const BufferMemoryBarrier, u32, *const ImageMemoryBarrier);
type ClearColor = unsafe extern "system" fn(Handle, Resource, i32, *const [f32; 4], u32, *const ImageSubresourceRange);
type CopyImageToBuffer = unsafe extern "system" fn(Handle, Resource, i32, Resource, u32, *const BufferImageCopy);
type QueueSubmit = unsafe extern "system" fn(Handle, u32, *const SubmitInfo, Resource) -> i32;
type WaitIdle = unsafe extern "system" fn(Handle) -> i32;

pub(super) struct ImageAllocation<'a> {
    pub(super) image: OwnedResource<'a>,
    pub(super) memory: OwnedResource<'a>,
}

pub(super) const fn native_format(format: TextureFormat) -> i32 {
    match format {
        TextureFormat::R8Unorm=>9,TextureFormat::R8Snorm=>10,TextureFormat::Rg8Unorm=>16,TextureFormat::Rg8Snorm=>17,
        TextureFormat::R16Unorm=>70,TextureFormat::R16Snorm=>71,TextureFormat::R16Float=>76,TextureFormat::Rg16Unorm=>77,TextureFormat::Rg16Snorm=>78,TextureFormat::Rg16Float=>83,
        TextureFormat::R32Float => 100, TextureFormat::Rg32Float => 103, TextureFormat::Rgba32Float => 109,
        TextureFormat::Rgba8Unorm=>37,TextureFormat::Rgba8Snorm=>38,TextureFormat::Rgba8Srgb=>43,
        TextureFormat::Bgra8Unorm => 44, TextureFormat::Bgra8Srgb => 50,
        TextureFormat::Rgba16Unorm=>91,TextureFormat::Rgba16Snorm=>92,TextureFormat::Rgba16Float=>97, TextureFormat::Rgb10a2Unorm => 64, TextureFormat::Rg11b10Float => 122, TextureFormat::Depth16Unorm => 124, TextureFormat::Depth24Stencil8 => 129, TextureFormat::Depth32Float => 126, TextureFormat::Depth32FloatStencil8 => 130,
    }
}

struct ImageParameters {
    format: i32, width: u32, height: u32, depth: u32, layers: u32, mips: u32, samples: u32,
    image_type: i32, flags: u32, usage: u32, logical_bytes: u64, allocation_limit: u64,
}

fn allocate_image<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, usage: u32) -> Result<ImageAllocation<'a>, GpuError> {
    allocate_image_config(library, physical, device, ImageParameters {
        format: FORMAT_RGBA8_UNORM, width: WIDTH, height: HEIGHT, depth: 1, layers: 1, mips: 1, samples: 1, image_type: 1, flags: 0,
        usage, logical_bytes: BYTE_COUNT as u64, allocation_limit: buffer::MAX_ALLOCATION,
    })
}

fn texture_parameters(descriptor:TextureDescriptor)->Result<ImageParameters,GpuError>{
    let mut usage = 0u32;
    if descriptor.usage().contains(TextureUsage::COPY_SOURCE) { usage |= 1; }
    if descriptor.usage().contains(TextureUsage::COPY_DESTINATION) { usage |= 2; }
    if descriptor.usage().contains(TextureUsage::SAMPLED) { usage |= 4; }
    if descriptor.usage().contains(TextureUsage::STORAGE) { usage |= 8; }
    if descriptor.usage().contains(TextureUsage::RENDER_ATTACHMENT) {
        usage |= if descriptor.format().is_depth() { 0x20 } else { 0x10 };
    }
    Ok(ImageParameters {
        format: native_format(descriptor.format()), width: descriptor.extent().width(),
        height: descriptor.extent().height(), depth: 1, layers: 1, mips: descriptor.mip_levels(), image_type: 1, flags: if descriptor.allows_srgb_views(){8}else{0},
        samples: descriptor.samples(), usage, logical_bytes: descriptor.logical_texel_bytes()?,
        allocation_limit: u64::MAX,
    })
}

pub(super) fn allocate_texture<'a>(library:&Library,physical:Handle,device:DeviceRef<'a>,descriptor:TextureDescriptor)->Result<ImageAllocation<'a>,GpuError>{
    allocate_image_config(library,physical,device,texture_parameters(descriptor)?)
}

pub(super) fn query_texture_configuration(library:&Library,physical:Handle,descriptor:TextureDescriptor)->Result<crate::native_device::NativeImageConfigurationSupport,GpuError>{
    query_image_parameters(library,physical,&texture_parameters(descriptor)?)
}

pub(super) fn shaped_format(format: crate::image::ImageFormat) -> Result<i32, GpuError> {
    use crate::image::ImageFormat::*;
    Ok(match format {
        R8Unorm => 9, R8Snorm => 10, Rg8Unorm => 16, Rg8Snorm => 17, Rgb8Unorm => 23, Rgb8Srgb => 29, Rgba8Unorm => 37, Rgba8Snorm => 38, Rgba8Srgb => 43,
        Bgra8Unorm => 44, Bgra8Srgb => 50, R16Unorm => 70, R16Snorm => 71, R16Float => 76, Rg16Unorm => 77, Rg16Snorm => 78, Rg16Float => 83,
        Rgba16Unorm => 91, Rgba16Snorm => 92,
        Rgba16Float => 97, R32Float => 100, Rg32Float => 103, Rgba32Float => 109, Rgb10a2Unorm => 64, Rg11b10Float => 122,
        Depth16Unorm=>124,Depth32Float=>126,Depth24Stencil8=>129,Depth32Stencil8=>130,
        Bc1RgbUnorm => 131, Bc1RgbSrgb => 132, Bc1Unorm => 133, Bc1Srgb => 134, Bc2Unorm => 135, Bc2Srgb => 136, Bc3Unorm => 137, Bc3Srgb => 138, Bc4Unorm => 139, Bc4Snorm => 140, Bc5Unorm => 141, Bc5Snorm => 142, Bc6hUfloat => 143, Bc6hSfloat => 144, Bc7Unorm => 145, Bc7Srgb => 146,
        Etc2Rgb8Unorm => 147, Etc2Rgb8Srgb => 148, Etc2Rgb8A1Unorm => 149, Etc2Rgb8A1Srgb => 150, Etc2Rgba8Unorm => 151, Etc2Rgba8Srgb => 152, EacR11Unorm => 153, EacR11Snorm => 154, EacRg11Unorm => 155, EacRg11Snorm => 156,
        Astc4x4Unorm => 157, Astc4x4Srgb => 158,
        Astc5x4Unorm => 159, Astc5x4Srgb => 160,
        Astc5x5Unorm => 161, Astc5x5Srgb => 162,
        Astc6x5Unorm => 163, Astc6x5Srgb => 164,
        Astc6x6Unorm => 165, Astc6x6Srgb => 166,
        Astc8x5Unorm => 167, Astc8x5Srgb => 168,
        Astc8x6Unorm => 169, Astc8x6Srgb => 170,
        Astc8x8Unorm => 171, Astc8x8Srgb => 172,
        Astc10x5Unorm => 173, Astc10x5Srgb => 174,
        Astc10x6Unorm => 175, Astc10x6Srgb => 176,
        Astc10x8Unorm => 177, Astc10x8Srgb => 178,
        Astc10x10Unorm => 179, Astc10x10Srgb => 180,
        Astc12x10Unorm => 181, Astc12x10Srgb => 182,
        Astc12x12Unorm => 183, Astc12x12Srgb => 184,
        _ => return Err(GpuError::InvalidDescriptor("unsupported native shaped-image format")),
    })
}

fn shaped_parameters(descriptor:crate::image::ImageDescriptor)->Result<ImageParameters,GpuError>{
    use crate::image::{ImageShape, ImageUsage};
    descriptor.validate_native_baseline()?;
    let mut usage = 0;
    if descriptor.usage().contains(ImageUsage::COPY_SOURCE) { usage |= 1; }
    if descriptor.usage().contains(ImageUsage::COPY_DESTINATION) { usage |= 2; }
    if descriptor.usage().contains(ImageUsage::SAMPLED) { usage |= 4; }
    if descriptor.usage().contains(ImageUsage::STORAGE){usage|=8;}
    if descriptor.usage().contains(ImageUsage::DEPTH_STENCIL_ATTACHMENT){usage|=0x20;}
    if descriptor.usage().contains(ImageUsage::COLOR_ATTACHMENT){usage|=0x10;}
    let (image_type, mut flags) = match descriptor.shape() {
        ImageShape::D1 { .. } => (0, 0), ImageShape::D2 { .. } => (1, 0),
        ImageShape::D3(_) => (2, 0), ImageShape::Cube { .. } => (1, 0x10),
    };
    if descriptor.srgb_views() { flags |= 0x8; } // VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT
    let extent = descriptor.extent();
    Ok(ImageParameters {
        format: shaped_format(descriptor.format())?, width: extent.width(), height: extent.height(), depth: extent.depth(),
        layers: descriptor.layers(), mips: descriptor.mips(), samples: descriptor.samples(), image_type, flags, usage,
        logical_bytes: descriptor.logical_bytes()?, allocation_limit: u64::MAX,
    })
}

pub(super) fn allocate_shaped_image<'a>(library:&Library,physical:Handle,device:DeviceRef<'a>,descriptor:crate::image::ImageDescriptor)->Result<ImageAllocation<'a>,GpuError>{
    allocate_image_config(library,physical,device,shaped_parameters(descriptor)?)
}

pub(super) fn query_shaped_configuration(library:&Library,physical:Handle,descriptor:crate::image::ImageDescriptor)->Result<crate::native_device::NativeImageConfigurationSupport,GpuError>{
    query_image_parameters(library,physical,&shaped_parameters(descriptor)?)
}

fn query_native_image_parameters(library:&Library,physical:Handle,params:&ImageParameters)->Result<ImageFormatProperties,GpuError>{
    let get_format=direct_command!(library,c"vkGetPhysicalDeviceImageFormatProperties","vkGetPhysicalDeviceImageFormatProperties",GetImageFormatProperties);
    let mut format=ImageFormatProperties::default();
    // SAFETY: live owned physical device; exact descriptor-derived ABI query.
    result(unsafe{get_format(physical,params.format,params.image_type,0,params.usage,params.flags,&mut format)})?;
    Ok(format)
}

fn fits_image_parameters(params:&ImageParameters,format:&ImageFormatProperties)->bool{
    format.max_extent.width>=params.width&&format.max_extent.height>=params.height&&format.max_extent.depth>=params.depth&&format.max_mip_levels>=params.mips&&format.max_array_layers>=params.layers&&format.sample_counts&params.samples!=0&&format.max_resource_size>=params.logical_bytes
}

fn query_image_parameters(library:&Library,physical:Handle,params:&ImageParameters)->Result<crate::native_device::NativeImageConfigurationSupport,GpuError>{
    use crate::native_device::{NativeImageConfigurationSupport as Support,NativeImageLimits};
    let format=match query_native_image_parameters(library,physical,params){
        Err(GpuError::NativeError(-11))=>return Ok(Support::Unsupported), // VK_ERROR_FORMAT_NOT_SUPPORTED
        value=>value?,
    };
    if !fits_image_parameters(params,&format){return Ok(Support::Unsupported);}
    Ok(Support::Reported(NativeImageLimits{maximum_extent:[format.max_extent.width,format.max_extent.height,format.max_extent.depth],maximum_mips:format.max_mip_levels,maximum_layers:format.max_array_layers,sample_count_mask:format.sample_counts,maximum_resource_bytes:format.max_resource_size}))
}

/// Check the exact attachment format/sample-count combination before pipeline creation.
pub(super) fn require_attachment_samples(library: &Library, physical: Handle, format: TextureFormat, samples: u32) -> Result<(), GpuError> {
    let query = direct_command!(library, c"vkGetPhysicalDeviceImageFormatProperties", "vkGetPhysicalDeviceImageFormatProperties", GetImageFormatProperties);
    let mut props = ImageFormatProperties::default();
    let usage = if format.is_depth() { 0x20 } else { 0x10 };
    // SAFETY: owned physical device and writable native image format properties.
    result(unsafe { query(physical, native_format(format), 1, 0, usage, 0, &mut props) })?;
    if props.sample_counts & samples == 0 { return Err(GpuError::InvalidDescriptor("native attachment sample count unsupported")); }
    Ok(())
}

fn allocate_image_config<'a>(library: &Library, physical: Handle, device: DeviceRef<'a>, params: ImageParameters) -> Result<ImageAllocation<'a>, GpuError> {
    let create = direct_command!(library, c"vkCreateImage", "vkCreateImage", CreateImage);
    let destroy = direct_command!(library, c"vkDestroyImage", "vkDestroyImage", DestroyResource);
    let requirements = direct_command!(library, c"vkGetImageMemoryRequirements", "vkGetImageMemoryRequirements", GetRequirements);
    let memory_properties = direct_command!(library, c"vkGetPhysicalDeviceMemoryProperties", "vkGetPhysicalDeviceMemoryProperties", GetMemoryProperties);
    let allocate = direct_command!(library, c"vkAllocateMemory", "vkAllocateMemory", AllocateMemory);
    let free = direct_command!(library, c"vkFreeMemory", "vkFreeMemory", DestroyResource);
    let bind = direct_command!(library, c"vkBindImageMemory", "vkBindImageMemory", BindImageMemory);

    let format=query_native_image_parameters(library,physical,&params)?;
    if !fits_image_parameters(&params,&format){return Err(GpuError::InvalidDescriptor("native device lacks requested image configuration"));}

    let info = ImageCreateInfo {
        s_type: 14, p_next: ptr::null(), flags: params.flags, image_type: params.image_type, format: params.format,
        extent: Extent3d { width: params.width, height: params.height, depth: params.depth },
        mip_levels: params.mips, array_layers: params.layers, samples: params.samples, tiling: 0,
        usage: params.usage, sharing_mode: 0, queue_family_index_count: 0,
        queue_family_indices: ptr::null(), initial_layout: LAYOUT_UNDEFINED,
    };
    let mut image = NULL_RESOURCE;
    // SAFETY: queried format and checked bounded image creation configuration.
    result(unsafe { create(device.as_ptr(), &info, ptr::null(), &mut image) })?;
    let image = OwnedResource::new(image, destroy, device, "vkCreateImage")?;
    let mut required = MemoryRequirements::default();
    // SAFETY: live image, exact writable requirements structure.
    unsafe { requirements(device.as_ptr(), image.handle, &mut required) };
    if required.size == 0 || required.size > params.allocation_limit || required.alignment == 0 {
        return Err(GpuError::InvalidDescriptor("native image allocation requirements outside requested bounds"));
    }
    let mut props = MemoryProperties::default();
    // SAFETY: live physical device and exact output storage.
    unsafe { memory_properties(physical, &mut props) };
    let ty = buffer::image_memory_type(&props, required.memory_type_bits, required.size)?;
    let info = MemoryAllocateInfo {
        s_type: 5, p_next: ptr::null(), allocation_size: required.size, memory_type_index: ty,
    };
    let mut memory = NULL_RESOURCE;
    // SAFETY: size and type derived from native requirements; allocator may reject.
    result(unsafe { allocate(device.as_ptr(), &info, ptr::null(), &mut memory) })?;
    let memory = OwnedResource::new(memory, free, device, "vkAllocateMemory")?;
    // SAFETY: compatible allocation and zero aligned offset, never bound previously.
    result(unsafe { bind(device.as_ptr(), image.handle, memory.handle, 0) })?;
    Ok(ImageAllocation { image, memory })
}

fn transition(image: Resource, old_layout: i32, new_layout: i32, src_access: u32, dst_access: u32) -> ImageMemoryBarrier {
    ImageMemoryBarrier {
        s_type: 45, p_next: ptr::null(), src_access_mask: src_access, dst_access_mask: dst_access,
        old_layout, new_layout, src_queue_family_index: QUEUE_FAMILY_IGNORED,
        dst_queue_family_index: QUEUE_FAMILY_IGNORED, image, subresource_range: COLOR_RANGE,
    }
}

fn completion_known(code: i32) -> bool { code == 0 || code == DEVICE_LOST }

pub(super) fn render(library: &Library, physical: Handle, device: DeviceRef<'_>, queue: Handle, family: u32, output: &mut Vec<u8>, draw_triangle: bool) -> Result<(), GpuError> {
    let _lock = LOCK.lock().map_err(|_| GpuError::OffscreenQuarantined)?;
    if QUARANTINED.load(Ordering::Acquire) { return Err(GpuError::OffscreenQuarantined); }
    let usage = IMAGE_USAGE_TRANSFER | if draw_triangle { triangle::COLOR_USAGE } else { 0 };
    let image = allocate_image(library, physical, device, usage)?;
    let readback = buffer::allocate_buffer(library, physical, device, BYTE_COUNT as u64)?;
    let triangle = if draw_triangle { Some(triangle::Triangle::new(library, physical, device, image.image.handle)?) } else { None };

    let create_pool = direct_command!(library, c"vkCreateCommandPool", "vkCreateCommandPool", CreateCommandPool);
    let destroy_pool = direct_command!(library, c"vkDestroyCommandPool", "vkDestroyCommandPool", DestroyResource);
    let allocate_commands = direct_command!(library, c"vkAllocateCommandBuffers", "vkAllocateCommandBuffers", AllocateCommandBuffers);
    let begin = direct_command!(library, c"vkBeginCommandBuffer", "vkBeginCommandBuffer", BeginCommandBuffer);
    let end = direct_command!(library, c"vkEndCommandBuffer", "vkEndCommandBuffer", EndCommandBuffer);
    let barrier = direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier);
    let clear = direct_command!(library, c"vkCmdClearColorImage", "vkCmdClearColorImage", ClearColor);
    let copy = direct_command!(library, c"vkCmdCopyImageToBuffer", "vkCmdCopyImageToBuffer", CopyImageToBuffer);
    let submit = direct_command!(library, c"vkQueueSubmit", "vkQueueSubmit", QueueSubmit);
    let queue_idle = direct_command!(library, c"vkQueueWaitIdle", "vkQueueWaitIdle", WaitIdle);
    let device_idle = direct_command!(library, c"vkDeviceWaitIdle", "vkDeviceWaitIdle", WaitIdle);

    let pool_info = CommandPoolCreateInfo { s_type: 39, p_next: ptr::null(), flags: 1, queue_family_index: family };
    let mut pool = NULL_RESOURCE;
    // SAFETY: queue family was selected from the live device; transient pool.
    result(unsafe { create_pool(device.as_ptr(), &pool_info, ptr::null(), &mut pool) })?;
    let pool = OwnedResource::new(pool, destroy_pool, device, "vkCreateCommandPool")?;
    let alloc = CommandBufferAllocateInfo { s_type: 40, p_next: ptr::null(), command_pool: pool.handle, level: 0, command_buffer_count: 1 };
    let mut command = ptr::null_mut();
    // SAFETY: allocate one primary command buffer from the live pool.
    result(unsafe { allocate_commands(device.as_ptr(), &alloc, &mut command) })?;
    if command.is_null() { return Err(GpuError::InvalidNativeHandle("vkAllocateCommandBuffers")); }
    let begin_info = CommandBufferBeginInfo { s_type: 42, p_next: ptr::null(), flags: 1, inheritance_info: ptr::null() };
    // SAFETY: initial primary command buffer, one-time submission.
    result(unsafe { begin(command, &begin_info) })?;

    let to_destination = transition(image.image.handle, LAYOUT_UNDEFINED, LAYOUT_TRANSFER_DESTINATION, 0, ACCESS_TRANSFER_WRITE);
    let to_source = transition(image.image.handle, LAYOUT_TRANSFER_DESTINATION, LAYOUT_TRANSFER_SOURCE, ACCESS_TRANSFER_WRITE, ACCESS_TRANSFER_READ);
    let to_host = BufferMemoryBarrier {
        s_type: 44, p_next: ptr::null(), src_access_mask: ACCESS_TRANSFER_WRITE,
        dst_access_mask: ACCESS_HOST_READ, src_queue_family_index: QUEUE_FAMILY_IGNORED,
        dst_queue_family_index: QUEUE_FAMILY_IGNORED, buffer: readback.buffer.handle, offset: 0, size: BYTE_COUNT as u64,
    };
    let color = [1.0f32, 0.0, 1.0, 1.0];
    let region = BufferImageCopy {
        buffer_offset: 0, buffer_row_length: 0, buffer_image_height: 0,
        image_subresource: ImageSubresourceLayers { aspect_mask: ASPECT_COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 },
        image_offset: Offset3d { x: 0, y: 0, z: 0 }, image_extent: Extent3d { width: WIDTH, height: HEIGHT, depth: 1 },
    };
    if let Some(draw) = &triangle {
        let to_color = transition(image.image.handle, LAYOUT_UNDEFINED, triangle::COLOR_LAYOUT, 0, triangle::COLOR_WRITE);
        let color_to_source = transition(image.image.handle, triangle::COLOR_LAYOUT, LAYOUT_TRANSFER_SOURCE, triangle::COLOR_WRITE, ACCESS_TRANSFER_READ);
        // SAFETY: transition the owned image for a color attachment, then
        // synchronize its completed color writes with the subsequent copy.
        unsafe { barrier(command, STAGE_TOP, triangle::COLOR_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, &to_color) };
        draw.record(library, command)?;
        unsafe { barrier(command, triangle::COLOR_STAGE, STAGE_TRANSFER, 0, 0, ptr::null(), 0, ptr::null(), 1, &color_to_source) };
    } else {
        // SAFETY: fixed owned resources and complete image subresource.
        unsafe {
            barrier(command, STAGE_TOP, STAGE_TRANSFER, 0, 0, ptr::null(), 0, ptr::null(), 1, &to_destination);
            clear(command, image.image.handle, LAYOUT_TRANSFER_DESTINATION, &color, 1, &COLOR_RANGE);
            barrier(command, STAGE_TRANSFER, STAGE_TRANSFER, 0, 0, ptr::null(), 0, ptr::null(), 1, &to_source);
        }
    }
    // SAFETY: source image is now in transfer-source layout; the host barrier
    // makes the complete copied buffer visible after queue completion.
    unsafe {
        copy(command, image.image.handle, LAYOUT_TRANSFER_SOURCE, readback.buffer.handle, 1, &region);
        barrier(command, STAGE_TRANSFER, STAGE_HOST, 0, 0, ptr::null(), 1, &to_host, 0, ptr::null());
    }
    // SAFETY: recording complete.
    result(unsafe { end(command) })?;

    let submission = SubmitInfo {
        s_type: 4, p_next: ptr::null(), wait_semaphore_count: 0, wait_semaphores: ptr::null(),
        wait_dst_stage_mask: ptr::null(), command_buffer_count: 1, command_buffers: &command,
        signal_semaphore_count: 0, signal_semaphores: ptr::null(),
    };
    // SAFETY: all resources live, one executable primary command buffer, the
    // queue is exclusively owned by this temporary device and this thread.
    let submitted = unsafe { submit(queue, 1, &submission, NULL_RESOURCE) };
    // Even on a failed submit, conservatively establish quiescence before
    // releasing resources. No allocations, panicking code or mapping between
    // submit and wait.
    // SAFETY: exclusive queue access, valid queue handle.
    let waited = unsafe { queue_idle(queue) };
    if !completion_known(waited) {
        // SAFETY: device is exclusively used here and remains live.
        let fallback = unsafe { device_idle(device.as_ptr()) };
        if !completion_known(fallback) {
            QUARANTINED.store(true, Ordering::Release);
            // The caller also quarantines the device, instance and loader.
            // A bounded leak on a broken driver is preferable to destroying
            // objects while still referenced by submitted commands.
            std::mem::forget(pool);
            std::mem::forget(triangle);
            std::mem::forget(readback);
            std::mem::forget(image);
            return Err(GpuError::SubmissionCompletionUnknown(fallback));
        }
        return Err(GpuError::NativeError(if fallback == DEVICE_LOST { fallback } else { waited }));
    }
    result(submitted)?;
    result(waited)?;

    let mapping = buffer::map_buffer(library, &readback, BYTE_COUNT as u64)?;
    // SAFETY: copy initialized every byte of the tightly packed readback
    // range; transfer-to-host barrier, queue completion and coherent memory
    // establish availability/visibility, guard keeps the mapping live.
    let bytes = unsafe { std::slice::from_raw_parts(mapping.ptr.as_ptr(), BYTE_COUNT) };
    let matches = if draw_triangle { triangle::matches_pixels(bytes) } else { bytes.as_chunks::<4>().0.iter().all(|pixel| *pixel == COLOR) };
    if !matches {
        return Err(GpuError::OffscreenReadbackMismatch);
    }
    output.extend_from_slice(bytes);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_layout_and_completion_contract() {
        let to_destination = transition(NULL_RESOURCE, LAYOUT_UNDEFINED, LAYOUT_TRANSFER_DESTINATION, 0, ACCESS_TRANSFER_WRITE);
        assert_eq!(to_destination.dst_access_mask, ACCESS_TRANSFER_WRITE);
        assert_eq!(to_destination.src_queue_family_index, QUEUE_FAMILY_IGNORED);
        assert_eq!(to_destination.subresource_range.level_count, 1);
        let to_source = transition(NULL_RESOURCE, LAYOUT_TRANSFER_DESTINATION, LAYOUT_TRANSFER_SOURCE, ACCESS_TRANSFER_WRITE, ACCESS_TRANSFER_READ);
        assert_eq!((to_source.src_access_mask, to_source.dst_access_mask), (ACCESS_TRANSFER_WRITE, ACCESS_TRANSFER_READ));
        assert!(completion_known(0));
        assert!(completion_known(DEVICE_LOST));
        assert!(!completion_known(-1));
        assert!(!completion_known(-2));
        assert!(!completion_known(-13));
        assert_eq!(std::mem::size_of::<BufferImageCopy>(), 56);
        assert_eq!(BYTE_COUNT, 256);
    }
}
