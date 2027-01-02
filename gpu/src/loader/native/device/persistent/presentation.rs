//! Synchronous ordinary Vulkan WSI baseline. All Win32/Android windows and swapchains are
//! application-owned. No external window enumeration or surface handles.
use super::*;
use crate::api::{AlphaMode, PresentMode, SurfaceConfiguration, SurfaceError, SurfaceSupport};
use crate::Extent2d;
use crate::TextureFormat;
use std::ffi::c_char;

const OUT_OF_DATE: i32 = -1000001004;
const SURFACE_LOST: i32 = -1000000000;
const SUBOPTIMAL: i32 = 1000001003;
const WINDOW_IMAGE_LIMIT: u32 = 16;

#[repr(C)]
#[derive(Default)]
struct Capabilities {
    min_count: u32, max_count: u32, current_extent: [u32; 2],
    min_extent: [u32; 2], max_extent: [u32; 2], max_layers: u32,
    transforms: u32, current_transform: u32, alpha: u32, usage: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SurfaceFormat { format: i32, color_space: i32 }
#[repr(C)]
struct SwapchainInfo {
    s_type: i32, next: *const c_void, flags: u32, surface: Resource, min_images: u32,
    format: i32, color_space: i32, extent: [u32; 2], layers: u32, usage: u32,
    sharing: i32, family_count: u32, families: *const u32, transform: u32,
    alpha: u32, present_mode: i32, clipped: u32, old_swapchain: Resource,
}
#[repr(C)]
struct PresentInfo {
    s_type: i32, next: *const c_void, wait_count: u32, wait_semaphores: *const Resource,
    chain_count: u32, chains: *const Resource, image_indices: *const u32, results: *mut i32,
}
#[repr(C)]
struct FenceInfo { s_type: i32, next: *const c_void, flags: u32 }

type SurfaceCapabilities = unsafe extern "system" fn(Handle, Resource, *mut Capabilities) -> i32;
type SurfaceFormats = unsafe extern "system" fn(Handle, Resource, *mut u32, *mut SurfaceFormat) -> i32;
type SurfaceModes = unsafe extern "system" fn(Handle, Resource, *mut u32, *mut i32) -> i32;
type GetDeviceProc = unsafe extern "system" fn(Handle, *const c_char) -> Option<VkVoidFunction>;
type CreateSwapchain = unsafe extern "system" fn(Handle, *const SwapchainInfo, Allocator, *mut Resource) -> i32;
type SwapchainImages = unsafe extern "system" fn(Handle, Resource, *mut u32, *mut Resource) -> i32;
type AcquireImage = unsafe extern "system" fn(Handle, Resource, u64, Resource, Resource, *mut u32) -> i32;
type QueuePresent = unsafe extern "system" fn(Handle, *const PresentInfo) -> i32;
type CreateFence = unsafe extern "system" fn(Handle, *const FenceInfo, Allocator, *mut Resource) -> i32;
type WaitFences = unsafe extern "system" fn(Handle, u32, *const Resource, u32, u64) -> i32;
type ResetFences = unsafe extern "system" fn(Handle, u32, *const Resource) -> i32;

fn native_error(code: i32) -> SurfaceError {
    match code { 1 | 2 => SurfaceError::Timeout, OUT_OF_DATE | SUBOPTIMAL => SurfaceError::Outdated,
        SURFACE_LOST | -4 => SurfaceError::Lost, _ => SurfaceError::Device(GpuError::NativeError(code)) }
}
fn map_error(error: GpuError) -> SurfaceError {
    match error { GpuError::NativeError(code) => native_error(code), _ => SurfaceError::Device(error) }
}
fn success(code: i32) -> Result<(), SurfaceError> { if code == 0 { Ok(()) } else { Err(native_error(code)) } }

#[derive(Clone, Copy)]
struct Commands {
    create: CreateSwapchain, destroy: DestroyResource, images: SwapchainImages,
    acquire: AcquireImage, present: QueuePresent, capabilities: SurfaceCapabilities,
    formats: SurfaceFormats, modes: SurfaceModes, create_fence: CreateFence,
    destroy_fence: DestroyResource, wait_fences: WaitFences, reset_fences: ResetFences, queue_idle: WaitIdle, device_idle: WaitIdle,
}
impl Commands {
    fn load(context: &Context) -> Result<Self, GpuError> {
        let library = &context.library;
        let get = library.entry()?;
        let instance = context._instance.as_ptr();
        let device = context.device.as_ptr();
        let get_device = instance_command!(get, instance, c"vkGetDeviceProcAddr", "vkGetDeviceProcAddr", GetDeviceProc);
        macro_rules! device_command {
            ($name:literal, $label:literal, $ty:ty) => {{
                // SAFETY: live device and fixed enabled swapchain command with exact ABI.
                let entry = unsafe { get_device(device, $name.as_ptr()) }.ok_or(GpuError::MissingNativeCommand($label))?;
                // SAFETY: fixed Vulkan extension function's ABI.
                unsafe { std::mem::transmute::<VkVoidFunction, $ty>(entry) }
            }};
        }
        Ok(Self {
            create: device_command!(c"vkCreateSwapchainKHR", "vkCreateSwapchainKHR", CreateSwapchain),
            destroy: device_command!(c"vkDestroySwapchainKHR", "vkDestroySwapchainKHR", DestroyResource),
            images: device_command!(c"vkGetSwapchainImagesKHR", "vkGetSwapchainImagesKHR", SwapchainImages),
            acquire: device_command!(c"vkAcquireNextImageKHR", "vkAcquireNextImageKHR", AcquireImage),
            present: device_command!(c"vkQueuePresentKHR", "vkQueuePresentKHR", QueuePresent),
            capabilities: instance_command!(get, instance, c"vkGetPhysicalDeviceSurfaceCapabilitiesKHR", "vkGetPhysicalDeviceSurfaceCapabilitiesKHR", SurfaceCapabilities),
            formats: instance_command!(get, instance, c"vkGetPhysicalDeviceSurfaceFormatsKHR", "vkGetPhysicalDeviceSurfaceFormatsKHR", SurfaceFormats),
            modes: instance_command!(get, instance, c"vkGetPhysicalDeviceSurfacePresentModesKHR", "vkGetPhysicalDeviceSurfacePresentModesKHR", SurfaceModes),
            create_fence: direct_command!(library, c"vkCreateFence", "vkCreateFence", CreateFence),
            destroy_fence: direct_command!(library, c"vkDestroyFence", "vkDestroyFence", DestroyResource),
            wait_fences: direct_command!(library, c"vkWaitForFences", "vkWaitForFences", WaitFences),
            reset_fences: direct_command!(library, c"vkResetFences", "vkResetFences", ResetFences),
            queue_idle: direct_command!(library, c"vkQueueWaitIdle", "vkQueueWaitIdle", WaitIdle),
            device_idle: direct_command!(library, c"vkDeviceWaitIdle", "vkDeviceWaitIdle", WaitIdle),
        })
    }
}

/// A lease remains claimed even if the surface object drops while a caller
/// still retains an acquired frame. The native WSI session cannot be duplicated.
struct PresentationLease { context: Rc<Context> }
impl Drop for PresentationLease {
    fn drop(&mut self) { self.context.presentation_claimed.set(false); }
}
struct Chain {
    resource: Option<RawResource>,
    acquire_fence: Option<RawResource>,
    images: Vec<Resource>,
    framebuffers: Vec<RefCell<Option<Rc<CachedColorFramebuffer>>>>,
    configuration: SurfaceConfiguration,
    client_extent: Extent2d,
    direct_render: bool,
    commands: Commands,
    lease: Rc<PresentationLease>,
}
impl Chain {
    fn context(&self) -> &Context { &self.lease.context }
    fn handle(&self) -> Result<Resource, SurfaceError> {
        self.resource.as_ref().map(|resource| resource.handle)
            .ok_or(SurfaceError::Outdated)
    }
    fn wait_present(&self) -> Result<(), SurfaceError> {
        let context = self.context();
        context.active().map_err(map_error)?;
        // SAFETY: this is the exclusive owned graphics/present queue.
        let waited = unsafe { (self.commands.queue_idle)(context.queue) };
        if waited == 0 { return Ok(()); }
        if waited == -4 { context.state.set(DeviceState::Lost); return Err(SurfaceError::Lost); }
        // SAFETY: only the owned device; try to establish completion before freeing native objects.
        let fallback = unsafe { (self.commands.device_idle)(context.device.as_ptr()) };
        if fallback == -4 { context.state.set(DeviceState::Lost); return Err(SurfaceError::Lost); }
        if fallback != 0 {
            context.state.set(DeviceState::Quarantined);
            return Err(SurfaceError::Device(GpuError::SubmissionCompletionUnknown(fallback)));
        }
        Err(native_error(waited))
    }
}
impl Drop for Chain {
    fn drop(&mut self) {
        if self.context().state.get() == DeviceState::Active {
            let _ = self.wait_present();
        }
        // Framebuffers/views must retire before the corresponding swapchain
        // images, never while a native completion is unproven.
        let quarantined = self.context().state.get() == DeviceState::Quarantined;
        for slot in &mut self.framebuffers {
            if let Some(cached) = slot.get_mut().take() {
                if quarantined { std::mem::forget(cached); } else { drop(cached); }
            }
        }
        if let Some(fence) = self.acquire_fence.take() {
            if !quarantined {
                // SAFETY: no unproven acquisition remains associated with this fence.
                unsafe { fence.release(self.context().device.as_ptr()) };
            }
        }
        if let Some(resource) = self.resource.take() {
            if self.context().state.get() == DeviceState::Quarantined {
                // Retain the native device/instance/window if completion cannot be proved.
                std::mem::forget(Rc::clone(&self.lease));
            } else {
                // SAFETY: all application use of the acquired images is complete or device-lost.
                unsafe { resource.release(self.context().device.as_ptr()) };
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameStatus { Acquired, Written, Ended }
pub(super) struct AcquiredFrame {
    chain: Rc<Chain>, index: u32, status: Cell<FrameStatus>, suboptimal: bool,
}
impl AcquiredFrame {
    pub(super) fn framebuffer_slot(&self) -> Result<&RefCell<Option<Rc<CachedColorFramebuffer>>>, GpuError> {
        self.chain.framebuffers.get(self.index as usize).ok_or(GpuError::InvalidDescriptor("acquired image framebuffer slot unavailable"))
    }
}
pub(crate) struct PersistentWindowFrame { state: Rc<AcquiredFrame> }
impl PersistentWindowFrame {
    pub(crate) fn configuration(&self) -> SurfaceConfiguration { self.state.chain.configuration }
    pub(crate) fn supports_direct_render(&self) -> bool { self.state.chain.direct_render }
    pub(crate) fn render_target(&self) -> Result<Rc<PersistentTexture>, SurfaceError> {
        if self.state.status.get() != FrameStatus::Acquired { return Err(SurfaceError::Outdated); }
        let chain = &self.state.chain;
        chain.context().active().map_err(map_error)?;
        if !chain.direct_render { return Err(SurfaceError::Unavailable); }
        let image = *chain.images.get(self.state.index as usize).ok_or(SurfaceError::Outdated)?;
        let descriptor = TextureDescriptor::new(chain.configuration.extent, chain.configuration.format, 1, 1, crate::TextureUsage::RENDER_ATTACHMENT).map_err(map_error)?;
        Ok(Rc::new(PersistentTexture { image: None, shaped_attachment:None,memory: None, presentation: Some((image, Rc::clone(&self.state))), descriptor,
            layouts: Cell::new([UNDEFINED;32]), color_framebuffer: RefCell::new(None), storage_view: RefCell::new(std::collections::BTreeMap::new()), context: Rc::clone(&chain.lease.context) }))
    }
    pub(crate) fn complete_render(&self, success: bool) {
        self.state.status.set(if success { FrameStatus::Written } else { FrameStatus::Ended });
    }
    /// Transfer a complete initialized mip from an owned same-device color texture.
    pub(crate) fn copy_from(&self, source: &Rc<PersistentTexture>, mip: u32) -> Result<(), SurfaceError> {
        if self.state.status.get() != FrameStatus::Acquired { return Err(SurfaceError::Outdated); }
        let chain = &self.state.chain;
        let context = chain.context();
        context.active().map_err(map_error)?;
        if !Rc::ptr_eq(&source.context, &chain.lease.context) || source.descriptor.samples() != 1
            || source.descriptor.format() != chain.configuration.format
            || !source.descriptor.usage().contains(crate::TextureUsage::COPY_SOURCE)
            || source.descriptor.extent().mip(mip).map_err(map_error)? != chain.configuration.extent {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("window copy requires same-device single-sample exact-format and extent COPY_SOURCE mip")));
        }
        let (src_index, src_stage, src_barrier) = source.transition(mip, TRANSFER_SRC).map_err(map_error)?;
        let image = *chain.images.get(self.state.index as usize).ok_or(SurfaceError::Outdated)?;
        let library = &context.library;
        let barrier = (|| -> Result<PipelineBarrier, GpuError> { Ok(direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier)) })().map_err(map_error)?;
        let copy = (|| -> Result<CopyImage, GpuError> { Ok(direct_command!(library, c"vkCmdCopyImage", "vkCmdCopyImage", CopyImage)) })().map_err(map_error)?;
        let session = CommandSession::begin(context).map_err(map_error)?;
        let range = || ImageRange { aspect_mask: 1, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 };
        let to_transfer = ImageBarrier { s_type: 45, next: ptr::null(), src_access: 0, dst_access: TRANSFER_WRITE,
            old_layout: UNDEFINED, new_layout: TRANSFER_DST, src_family: u32::MAX, dst_family: u32::MAX, image, range: range() };
        let to_present = ImageBarrier { s_type: 45, next: ptr::null(), src_access: TRANSFER_WRITE, dst_access: 0,
            old_layout: TRANSFER_DST, new_layout: PRESENT_SRC, src_family: u32::MAX, dst_family: u32::MAX, image, range: range() };
        let region = ImageCopy { src_layers: [1, mip, 0, 1], src_offset: [0;3], dst_layers: [1, 0, 0, 1], dst_offset: [0;3],
            extent: [chain.configuration.extent.width(), chain.configuration.extent.height(), 1] };
        // SAFETY: independently owned initialized source, exact full mip, acquired
        // destination and host-waited acquisition. Owners live through completion.
        unsafe {
            barrier(session.command, src_stage, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (&src_barrier as *const ImageBarrier).cast());
            barrier(session.command, 1, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (&to_transfer as *const ImageBarrier).cast());
            copy(session.command, src_barrier.image, TRANSFER_SRC, image, TRANSFER_DST, 1, &region);
            barrier(session.command, TRANSFER_STAGE, 0x2000, 0, 0, ptr::null(), 0, ptr::null(), 1, (&to_present as *const ImageBarrier).cast());
        }
        let done = session.finish(context, || { std::mem::forget(Rc::clone(chain)); std::mem::forget(Rc::clone(source)); });
        source.set_layout(src_index, if done.is_ok() { TRANSFER_SRC } else { UNKNOWN });
        self.state.status.set(if done.is_ok() { FrameStatus::Written } else { FrameStatus::Ended });
        done.map_err(map_error)
    }

    pub(crate) fn clear(&self, color: [f32;4]) -> Result<(), SurfaceError> {
        if self.state.status.get() != FrameStatus::Acquired {
            return Err(SurfaceError::Outdated);
        }
        if color.iter().any(|value| !value.is_finite() || !(0.0..=1.0).contains(value)) {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("window clear color must be finite and normalized")));
        }
        let chain = &self.state.chain;
        let context = chain.context();
        context.active().map_err(map_error)?;
        let image = *chain.images.get(self.state.index as usize).ok_or(SurfaceError::Outdated)?;
        let library = &context.library;
        let barrier = (|| -> Result<PipelineBarrier, GpuError> { Ok(direct_command!(library, c"vkCmdPipelineBarrier", "vkCmdPipelineBarrier", PipelineBarrier)) })().map_err(map_error)?;
        let clear = (|| -> Result<ClearImage, GpuError> { Ok(direct_command!(library, c"vkCmdClearColorImage", "vkCmdClearColorImage", ClearImage)) })().map_err(map_error)?;
        let session = CommandSession::begin(context).map_err(map_error)?;
        let range = || ImageRange { aspect_mask: 1, base_mip: 0, mip_count: 1, base_layer: 0, layer_count: 1 };
        let to_transfer = ImageBarrier { s_type: 45, next: ptr::null(), src_access: 0, dst_access: TRANSFER_WRITE,
            old_layout: UNDEFINED, new_layout: TRANSFER_DST, src_family: u32::MAX, dst_family: u32::MAX, image, range: range() };
        let to_present = ImageBarrier { s_type: 45, next: ptr::null(), src_access: TRANSFER_WRITE, dst_access: 0,
            old_layout: TRANSFER_DST, new_layout: PRESENT_SRC, src_family: u32::MAX, dst_family: u32::MAX, image, range: range() };
        // SAFETY: image belongs to the already acquired own swapchain, fence was waited,
        // full color image overwritten, and TRANSFER_DST was admitted by its capabilities.
        unsafe {
            barrier(session.command, 1, TRANSFER_STAGE, 0, 0, ptr::null(), 0, ptr::null(), 1, (&to_transfer as *const ImageBarrier).cast());
            clear(session.command, image, TRANSFER_DST, &color, 1, &range());
            barrier(session.command, TRANSFER_STAGE, 0x2000, 0, 0, ptr::null(), 0, ptr::null(), 1, (&to_present as *const ImageBarrier).cast());
        }
        let done = session.finish(context, || { std::mem::forget(Rc::clone(chain)); });
        if done.is_ok() { self.state.status.set(FrameStatus::Written); } else { self.state.status.set(FrameStatus::Ended); }
        done.map_err(map_error)
    }
}
impl Drop for PersistentWindowFrame {
    fn drop(&mut self) { self.state.status.set(FrameStatus::Ended); }
}

pub(crate) struct PersistentWindowSurface {
    lease: Rc<PresentationLease>,
    commands: Commands,
    chain: Option<Rc<Chain>>,
    outstanding: Option<Rc<AcquiredFrame>>,
}

impl PersistentWindowSurface {
    pub(super) fn new(context: Rc<Context>) -> Result<Self, SurfaceError> {
        context.active().map_err(map_error)?;
        if context.presentation.is_none() { return Err(SurfaceError::Unavailable); }
        let commands = Commands::load(&context).map_err(map_error)?;
        if context.presentation_claimed.replace(true) { return Err(SurfaceError::Device(GpuError::InvalidDescriptor("one presentation session per owned surface"))); }
        Ok(Self { lease: Rc::new(PresentationLease { context }), commands, chain: None, outstanding: None })
    }
    fn context(&self) -> &Context { &self.lease.context }

    fn query_support(&self) -> Result<(SurfaceSupport, Capabilities, Extent2d), SurfaceError> {
        let context = self.context();
        context.active().map_err(map_error)?;
        let surface = context.presentation.as_ref().ok_or(SurfaceError::Unavailable)?;
        let client = surface.extent().map_err(map_error)?.ok_or(SurfaceError::Unavailable)?;
        let mut caps = Capabilities::default();
        // SAFETY: exact surface and physical device received from the same live instance.
        success(unsafe { (self.commands.capabilities)(context.physical, surface.handle, &mut caps) })?;
        if caps.min_extent[0] > caps.max_extent[0] || caps.min_extent[1] > caps.max_extent[1]
            || caps.max_layers < 1 || caps.usage & 2 == 0 || caps.transforms & caps.current_transform == 0 {
            return Err(SurfaceError::Unavailable);
        }
        let extent = if caps.current_extent == [u32::MAX;2] {
            [client.width().clamp(caps.min_extent[0], caps.max_extent[0]), client.height().clamp(caps.min_extent[1], caps.max_extent[1])]
        } else { caps.current_extent };
        if extent.contains(&0) || extent.iter().zip(caps.min_extent).zip(caps.max_extent).any(|((&size, min), max)| size < min || size > max) { return Err(SurfaceError::Unavailable); }
        let extent = Extent2d::new(extent[0], extent[1]).map_err(map_error)?;
        let mut format_count = 0;
        // SAFETY: exact surface and count query.
        success(unsafe { (self.commands.formats)(context.physical, surface.handle, &mut format_count, ptr::null_mut()) })?;
        if format_count == 0 || format_count > 256 { return Err(SurfaceError::Unavailable); }
        let mut formats = vec![SurfaceFormat::default(); format_count as usize];
        // SAFETY: initialized bounded format array.
        success(unsafe { (self.commands.formats)(context.physical, surface.handle, &mut format_count, formats.as_mut_ptr()) })?;
        if format_count as usize > formats.len() { return Err(SurfaceError::Unavailable); }
        formats.truncate(format_count as usize);
        let undefined = formats.len() == 1 && formats[0].format == 0 && formats[0].color_space == 0;
        let formats = [TextureFormat::Bgra8Unorm, TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Srgb, TextureFormat::Rgba8Srgb]
            .into_iter().filter(|format| undefined || formats.iter().any(|item| item.format == offscreen::native_format(*format) && item.color_space == 0)).collect();
        let mut mode_count = 0;
        // SAFETY: count query on the owned surface.
        success(unsafe { (self.commands.modes)(context.physical, surface.handle, &mut mode_count, ptr::null_mut()) })?;
        if mode_count == 0 || mode_count > 256 { return Err(SurfaceError::Unavailable); }
        let mut modes = vec![0; mode_count as usize];
        // SAFETY: bounded present modes array.
        success(unsafe { (self.commands.modes)(context.physical, surface.handle, &mut mode_count, modes.as_mut_ptr()) })?;
        if mode_count as usize > modes.len() { return Err(SurfaceError::Unavailable); }
        let present_modes = [(PresentMode::Fifo, 2), (PresentMode::Mailbox, 1), (PresentMode::Immediate, 0)].into_iter()
            .filter_map(|(mode, native)| modes[..mode_count as usize].contains(&native).then_some(mode)).collect();
        let alpha_modes = [(AlphaMode::Opaque, 1), (AlphaMode::Premultiplied, 2)].into_iter()
            .filter_map(|(mode, bit)| (caps.alpha & bit != 0).then_some(mode)).collect();
        Ok((SurfaceSupport { extent: Some(extent), formats, present_modes, alpha_modes }, caps, client))
    }
    pub(crate) fn support(&self) -> Result<SurfaceSupport, SurfaceError> { self.query_support().map(|(support, _, _)| support) }
    fn create_chain(&self, configuration: SurfaceConfiguration) -> Result<Rc<Chain>, SurfaceError> {
        configuration.validate().map_err(map_error)?;
        let context = self.context();
        let surface = context.presentation.as_ref().ok_or(SurfaceError::Unavailable)?;
        let (support, caps, client_extent) = self.query_support()?;
        if support.extent != Some(configuration.extent) { return Err(SurfaceError::Outdated); }
        if !support.formats.contains(&configuration.format) || !support.present_modes.contains(&configuration.present_mode)
            || !support.alpha_modes.contains(&configuration.alpha) {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("requested swapchain format, alpha or mode unsupported")));
        }
        let format = offscreen::native_format(configuration.format);
        let present_mode = match configuration.present_mode { PresentMode::Immediate => 0, PresentMode::Mailbox => 1, PresentMode::Fifo => 2 };
        let alpha = match configuration.alpha { AlphaMode::Opaque => 1, AlphaMode::Premultiplied => 2 };
        let extent = [configuration.extent.width(), configuration.extent.height()];
        let mut count = caps.min_count.saturating_add(1).min(WINDOW_IMAGE_LIMIT);
        if caps.max_count != 0 { count = count.min(caps.max_count); }
        if count < caps.min_count || count == 0 { return Err(SurfaceError::Unavailable); }
        let direct_render = caps.usage & 0x10 != 0;
        let info = SwapchainInfo { s_type: 1000001000, next: ptr::null(), flags: 0, surface: surface.handle, min_images: count,
            format, color_space: 0, extent, layers: 1, usage: 2 | if direct_render { 0x10 } else { 0 }, sharing: 0, family_count: 0, families: ptr::null(),
            transform: caps.current_transform, alpha, present_mode, clipped: 1, old_swapchain: NULL_RESOURCE };
        let mut handle = NULL_RESOURCE;
        // SAFETY: capability-checked native create info, owned surface, no arbitrary handle.
        success(unsafe { (self.commands.create)(context.device.as_ptr(), &info, ptr::null(), &mut handle) })?;
        let owned = OwnedResource::new(handle, self.commands.destroy, context.reference(), "vkCreateSwapchainKHR").map_err(map_error)?;
        let mut images_count = 0;
        // SAFETY: live exclusively owned swapchain.
        success(unsafe { (self.commands.images)(context.device.as_ptr(), handle, &mut images_count, ptr::null_mut()) })?;
        if images_count == 0 || images_count > WINDOW_IMAGE_LIMIT { return Err(SurfaceError::Unavailable); }
        let mut images = vec![NULL_RESOURCE; images_count as usize];
        // SAFETY: bounded image handle vector; swapchain retains their underlying ownership.
        success(unsafe { (self.commands.images)(context.device.as_ptr(), handle, &mut images_count, images.as_mut_ptr()) })?;
        if images_count == 0 || images_count as usize > images.len() { return Err(SurfaceError::Unavailable); }
        images.truncate(images_count as usize);
        if images.contains(&NULL_RESOURCE) { return Err(SurfaceError::Unavailable); }
        let fence_info = FenceInfo { s_type: 8, next: ptr::null(), flags: 0 };
        let mut fence = NULL_RESOURCE;
        // SAFETY: live device and zero flags create an unsignaled fence.
        success(unsafe { (self.commands.create_fence)(context.device.as_ptr(), &fence_info, ptr::null(), &mut fence) })?;
        let fence = OwnedResource::new(fence, self.commands.destroy_fence, context.reference(), "swapchain acquire fence").map_err(map_error)?;
        let framebuffers = (0..images.len()).map(|_| RefCell::new(None)).collect();
        Ok(Rc::new(Chain { resource: Some(owned.into_raw()), acquire_fence: Some(fence.into_raw()), images, framebuffers, configuration, client_extent, direct_render, commands: self.commands, lease: Rc::clone(&self.lease) }))
    }

    fn retire_chain(&mut self) {
        if let Some(frame) = self.outstanding.take() { frame.status.set(FrameStatus::Ended); }
        drop(self.chain.take());
    }
    pub(crate) fn suspend(&mut self) { self.retire_chain(); }
    pub(crate) fn configure(&mut self, configuration: SurfaceConfiguration) -> Result<(), SurfaceError> {
        if self.outstanding.as_ref().is_some_and(|frame| frame.status.get() != FrameStatus::Ended) { return Err(SurfaceError::Outdated); }
        self.retire_chain();
        self.chain = Some(self.create_chain(configuration)?);
        Ok(())
    }

    pub(crate) fn acquire(&mut self) -> Result<PersistentWindowFrame, SurfaceError> {
        if let Some(frame) = &self.outstanding {
            if frame.status.get() == FrameStatus::Ended { self.retire_chain(); }
            return Err(SurfaceError::Outdated);
        }
        let chain = Rc::clone(self.chain.as_ref().ok_or(SurfaceError::Unavailable)?);
        let context = chain.context();
        context.active().map_err(map_error)?;
        let client = context.presentation.as_ref().ok_or(SurfaceError::Unavailable)?.extent().map_err(map_error)?.ok_or(SurfaceError::Unavailable)?;
        if client != chain.client_extent { return Err(SurfaceError::Outdated); }
        let fence = chain.acquire_fence.as_ref().map(|owner| owner.handle).ok_or(SurfaceError::Outdated)?;
        // SAFETY: no outstanding frame and every previous successful
        // acquisition fence was host-waited; unsuccessful acquire does not
        // associate a pending signal. Reset before reusing this owned fence.
        let reset = unsafe { (self.commands.reset_fences)(context.device.as_ptr(), 1, &fence) };
        if reset != 0 {
            if reset == -4 { context.state.set(DeviceState::Lost); }
            self.retire_chain();
            return Err(native_error(reset));
        }
        let mut index = 0;
        // SAFETY: live chain; unsignaled known-idle fence is retained by chain until completion.
        let acquired = unsafe { (self.commands.acquire)(context.device.as_ptr(), chain.handle()?, 50_000_000, NULL_RESOURCE, fence, &mut index) };
        if acquired != 0 && acquired != SUBOPTIMAL {
            if acquired == -4 { context.state.set(DeviceState::Lost); }
            if acquired == OUT_OF_DATE || acquired == SURFACE_LOST { self.retire_chain(); }
            return Err(native_error(acquired));
        }
        // SAFETY: acquire succeeded and the fence is live; host waits before image commands.
        let waited = unsafe { (self.commands.wait_fences)(context.device.as_ptr(), 1, &fence, 1, 5_000_000_000) };
        if waited != 0 {
            if waited == -4 { context.state.set(DeviceState::Lost); }
            else {
                // Acquisition completion is ambiguous. Never destroy its fence/chain.
                context.state.set(DeviceState::Quarantined);
                std::mem::forget(Rc::clone(&chain));
            }
            self.retire_chain();
            return Err(if waited == -4 { SurfaceError::Lost } else { SurfaceError::Device(GpuError::SubmissionCompletionUnknown(waited)) });
        }
        if index as usize >= chain.images.len() { self.retire_chain(); return Err(SurfaceError::Outdated); }
        let state = Rc::new(AcquiredFrame { chain, index, status: Cell::new(FrameStatus::Acquired), suboptimal: acquired == SUBOPTIMAL });
        self.outstanding = Some(Rc::clone(&state));
        Ok(PersistentWindowFrame { state })
    }

    pub(crate) fn present(&mut self, frame: PersistentWindowFrame) -> Result<(), SurfaceError> {
        if !self.outstanding.as_ref().is_some_and(|current| Rc::ptr_eq(current, &frame.state)) {
            return Err(SurfaceError::Device(GpuError::InvalidDescriptor("foreign window frame")));
        }
        if frame.state.status.get() != FrameStatus::Written { self.retire_chain(); return Err(SurfaceError::Outdated); }
        let chain = &frame.state.chain;
        let context = chain.context();
        context.active().map_err(map_error)?;
        let handle = chain.handle()?;
        let info = PresentInfo { s_type: 1000001001, next: ptr::null(), wait_count: 0, wait_semaphores: ptr::null(),
            chain_count: 1, chains: &handle, image_indices: &frame.state.index, results: ptr::null_mut() };
        // SAFETY: same exclusive queue, fully recorded/finished frame already in PRESENT_SRC.
        // No semaphore is recycled: command completion was established synchronously.
        let presented = unsafe { (self.commands.present)(context.queue, &info) };
        if presented == -4 { context.state.set(DeviceState::Lost); }
        let outdated = frame.state.suboptimal || presented == SUBOPTIMAL;
        frame.state.status.set(FrameStatus::Ended);
        drop(self.outstanding.take());
        if presented == 0 && !outdated {
            // Render command completion is already established. A successful
            // queue present needs no second queue-wide idle wait; the chain
            // remains alive and each later image is used only after acquire
            // fence completion. This is acceptance, not proof of scanout.
            return Ok(());
        }
        let completion = chain.wait_present();
        if completion.is_err() && context.state.get() == DeviceState::Quarantined { std::mem::forget(Rc::clone(chain)); }
        self.retire_chain();
        completion?;
        if presented == OUT_OF_DATE || presented == SUBOPTIMAL || presented == 0 && outdated { return Err(SurfaceError::Outdated); }
        Err(native_error(presented))
    }

    pub(crate) fn discard(&mut self, frame: PersistentWindowFrame) {
        if self.outstanding.as_ref().is_some_and(|current| Rc::ptr_eq(current, &frame.state)) {
            // Legacy swapchains have no release-acquired-images call. Retire the whole
            // chain rather than presenting unwritten contents or reusing a live image.
            self.retire_chain();
        }
    }
}
impl Drop for PersistentWindowSurface { fn drop(&mut self) { self.retire_chain(); } }
