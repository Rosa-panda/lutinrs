//! Ordinary application-owned Win32/Android Vulkan surface and presentation capability queries.
use super::{Allocator, Handle, VkVoidFunction, result};
use super::super::GetInstanceProcAddr;
use super::buffer::{Resource, NULL_RESOURCE, DestroyResource};
use crate::{Extent2d, GpuError};
#[cfg(target_os = "windows")]
pub(super) use crate::win32_window::Win32Window as PlatformWindow;
#[cfg(target_os = "windows")]
use crate::win32_window::Win32SurfaceLease as WindowLease;
#[cfg(target_os = "android")]
pub(super) use crate::android_window::AndroidWindow as PlatformWindow;
#[cfg(target_os = "android")]
use crate::android_window::AndroidSurfaceLease as WindowLease;
use std::{ffi::{c_char, c_void}, ptr};

#[cfg(target_os = "windows")]
#[repr(C)]
struct Win32SurfaceInfo { s_type: i32, next: *const c_void, flags: u32, instance: Handle, window: Handle }
#[cfg(target_os = "windows")]
type CreateWin32Surface = unsafe extern "system" fn(Handle, *const Win32SurfaceInfo, Allocator, *mut Resource) -> i32;
#[cfg(target_os = "android")]
#[repr(C)]
struct AndroidSurfaceInfo { s_type: i32, next: *const c_void, flags: u32, window: Handle }
#[cfg(target_os = "android")]
type CreateAndroidSurface = unsafe extern "system" fn(Handle, *const AndroidSurfaceInfo, Allocator, *mut Resource) -> i32;
type SurfaceSupport = unsafe extern "system" fn(Handle, u32, Resource, *mut u32) -> i32;
#[repr(C)]
#[derive(Clone)]
struct ExtensionProperty { name: [u8; 256], _version: u32 }
type EnumerateInstanceExtensions = unsafe extern "system" fn(*const c_char, *mut u32, *mut ExtensionProperty) -> i32;
type EnumerateDeviceExtensions = unsafe extern "system" fn(Handle, *const c_char, *mut u32, *mut ExtensionProperty) -> i32;

pub(super) struct SurfaceOwner {
    pub(super) handle: Resource,
    instance: Handle,
    destroy: DestroyResource,
    support: SurfaceSupport,
    // Window must outlive the Vulkan surface and all associated swapchains.
    lease: WindowLease,
}

impl SurfaceOwner {
    pub(super) fn create(get: GetInstanceProcAddr, instance: Handle, window: &PlatformWindow) -> Result<Self, GpuError> {
        let lease = window.claim_surface()?;
        let destroy = instance_command!(get, instance, c"vkDestroySurfaceKHR", "vkDestroySurfaceKHR", DestroyResource);
        #[cfg(target_os = "windows")]
        let create = instance_command!(get, instance, c"vkCreateWin32SurfaceKHR", "vkCreateWin32SurfaceKHR", CreateWin32Surface);
        let support = instance_command!(get, instance, c"vkGetPhysicalDeviceSurfaceSupportKHR", "vkGetPhysicalDeviceSurfaceSupportKHR", SurfaceSupport);
        #[cfg(target_os = "android")]
        let create = instance_command!(get, instance, c"vkCreateAndroidSurfaceKHR", "vkCreateAndroidSurfaceKHR", CreateAndroidSurface);
        #[cfg(target_os = "windows")]
        let (hinstance, hwnd) = lease.handles();
        #[cfg(target_os = "windows")]
        let info = Win32SurfaceInfo { s_type: 1000009000, next: ptr::null(), flags: 0, instance: hinstance, window: hwnd };
        #[cfg(target_os = "android")]
        let info = AndroidSurfaceInfo { s_type: 1000008000, next: ptr::null(), flags: 0, window: lease.window() };
        let mut handle = NULL_RESOURCE;
        // SAFETY: live instance with the fixed extensions enabled, retained app native window,
        // exact ABI, and writable output. No foreign surface or custom allocator.
        result(unsafe { create(instance, &info, ptr::null(), &mut handle) })?;
        if handle == NULL_RESOURCE { return Err(GpuError::InvalidNativeHandle("vkCreatePlatformSurfaceKHR")); }
        Ok(Self { handle, instance, destroy, support, lease })
    }

    pub(super) fn supports(&self, physical: Handle, family: u32) -> Result<bool, GpuError> {
        let mut supported = 0;
        // SAFETY: physical and surface share the live instance; family was enumerated.
        result(unsafe { (self.support)(physical, family, self.handle, &mut supported) })?;
        Ok(supported != 0)
    }
    pub(super) fn extent(&self) -> Result<Option<Extent2d>, GpuError> { self.lease.extent() }
}
impl Drop for SurfaceOwner {
    fn drop(&mut self) {
        // SAFETY: parent instance retained and all swapchains must drop before this owner.
        unsafe { (self.destroy)(self.instance, self.handle, ptr::null()) };
    }
}

/// Check only the fixed swapchain extension before choosing a presentation adapter.
pub(super) fn supports_swapchain(get: GetInstanceProcAddr, instance: Handle, physical: Handle) -> Result<bool, GpuError> {
    let enumerate = instance_command!(get, instance, c"vkEnumerateDeviceExtensionProperties", "vkEnumerateDeviceExtensionProperties", EnumerateDeviceExtensions);
    let mut count = 0u32;
    // SAFETY: valid physical device; null layer/array requests the extension count.
    result(unsafe { enumerate(physical, ptr::null(), &mut count, ptr::null_mut()) })?;
    if count > 4096 { return Err(GpuError::EnumerationLimit); }
    let mut properties = vec![ExtensionProperty { name: [0; 256], _version: 0 }; count as usize];
    // SAFETY: bounded initialized backing array with the exact property layout.
    result(unsafe { enumerate(physical, ptr::null(), &mut count, properties.as_mut_ptr()) })?;
    if count as usize > properties.len() { return Err(GpuError::EnumerationLimit); }
    Ok(properties[..count as usize].iter().any(|property| {
        let end = property.name.iter().position(|&byte| byte == 0).unwrap_or(property.name.len());
        &property.name[..end] == b"VK_KHR_swapchain"
    }))
}

/// Admit exactly the two required instance extensions, before creating a
/// windowed graphics instance. No general extension list is exposed.
pub(super) fn require_instance_extensions(get: GetInstanceProcAddr) -> Result<(), GpuError> {
    let enumerate = instance_command!(get, ptr::null_mut(), c"vkEnumerateInstanceExtensionProperties", "vkEnumerateInstanceExtensionProperties", EnumerateInstanceExtensions);
    let mut count = 0u32;
    // SAFETY: null layer and properties requests the global extension count.
    result(unsafe { enumerate(ptr::null(), &mut count, ptr::null_mut()) })?;
    if count > 4096 { return Err(GpuError::EnumerationLimit); }
    let mut properties = vec![ExtensionProperty { name: [0;256], _version: 0 }; count as usize];
    // SAFETY: bounded writable exact extension property ABI.
    result(unsafe { enumerate(ptr::null(), &mut count, properties.as_mut_ptr()) })?;
    if count as usize > properties.len() { return Err(GpuError::EnumerationLimit); }
    let has = |name: &[u8]| properties[..count as usize].iter().any(|property| {
        let end = property.name.iter().position(|&byte| byte == 0).unwrap_or(property.name.len());
        &property.name[..end] == name
    });
    #[cfg(target_os = "windows")]
    let platform: &[u8] = b"VK_KHR_win32_surface";
    #[cfg(target_os = "android")]
    let platform: &[u8] = b"VK_KHR_android_surface";
    if !has(b"VK_KHR_surface") || !has(platform) { return Err(GpuError::NativeError(-7)); }
    Ok(())
}
