use crate::{GpuError, GraphicsDeviceInfo, LoaderInfo};
#[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
use crate::Backend;

#[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
mod native {
    use crate::{ApiVersion, Backend, GpuError, LoaderInfo};
    use std::ffi::{c_char, c_void, CStr};
    use std::ptr::{self, NonNull};

    type VkVoidFunction = unsafe extern "system" fn();
    type GetInstanceProcAddr =
        unsafe extern "system" fn(*mut c_void, *const c_char) -> Option<VkVoidFunction>;
    type EnumerateInstanceVersion = unsafe extern "system" fn(*mut u32) -> i32;

    struct Library(NonNull<c_void>);
    mod device;
    #[cfg(any(target_os = "windows", target_os = "android"))]
    pub(crate) use device::persistent::{PersistentWindowSurface, PersistentWindowFrame};
    pub(crate) use device::persistent::{PersistentBuffer, PersistentBufferCopySubmission, PersistentDevice, PersistentTexture, PersistentResource, PersistentRenderPipeline, PersistentComputePipeline, ShapedImage, ShapedView};

    #[cfg(any(target_os = "android", target_os = "linux"))]
    mod system {
        use super::*;
        use std::ffi::c_int;

        #[link(name = "dl")]
        unsafe extern "C" {
            fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
            fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
            fn dlclose(handle: *mut c_void) -> c_int;
        }

        impl Library {
            pub(super) fn open() -> Result<Self, GpuError> {
                #[cfg(target_os = "android")]
                let name = c"libvulkan.so";
                #[cfg(target_os = "linux")]
                let name = c"libvulkan.so.1";
                // SAFETY: a fixed NUL-terminated loader name; RTLD_NOW is 2.
                NonNull::new(unsafe { dlopen(name.as_ptr(), 2) })
                    .map(Self)
                    .ok_or(GpuError::LoaderUnavailable(Backend::Vulkan))
            }

            pub(super) fn symbol(&self, name: &CStr) -> Option<VkVoidFunction> {
                // SAFETY: library is live; all names are fixed internal commands.
                let address = unsafe { dlsym(self.0.as_ptr(), name.as_ptr()) };
                NonNull::new(address).map(|address| {
                    // SAFETY: dlsym returns a function address for the fixed Vulkan commands.
                    unsafe { std::mem::transmute::<*mut c_void, VkVoidFunction>(address.as_ptr()) }
                })
            }
        }
        impl Drop for Library {
            fn drop(&mut self) {
                // SAFETY: this handle is owned and is closed exactly once.
                unsafe { dlclose(self.0.as_ptr()) };
            }
        }
    }

    #[cfg(target_os = "windows")]
    mod system {
        use super::*;

        type FarProc = unsafe extern "system" fn() -> isize;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LoadLibraryExW(name: *const u16, reserved: *mut c_void, flags: u32) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, name: *const c_char) -> Option<FarProc>;
            fn FreeLibrary(module: *mut c_void) -> i32;
        }

        impl Library {
            pub(super) fn open() -> Result<Self, GpuError> {
                let name: Vec<u16> = "vulkan-1.dll".encode_utf16().chain([0]).collect();
                // SAFETY: fixed NUL-terminated name; LOAD_LIBRARY_SEARCH_SYSTEM32.
                NonNull::new(unsafe { LoadLibraryExW(name.as_ptr(), ptr::null_mut(), 0x800) })
                    .map(Self)
                    .ok_or(GpuError::LoaderUnavailable(Backend::Vulkan))
            }
            pub(super) fn symbol(&self, name: &CStr) -> Option<VkVoidFunction> {
                // SAFETY: library is live; name is a fixed internal command.
                unsafe { GetProcAddress(self.0.as_ptr(), name.as_ptr()) }.map(|entry| {
                    // SAFETY: FARPROC is a function pointer; fixed Vulkan commands use system ABI.
                    unsafe { std::mem::transmute::<FarProc, VkVoidFunction>(entry) }
                })
            }
        }
        impl Drop for Library {
            fn drop(&mut self) {
                // SAFETY: this handle is owned and closed exactly once.
                unsafe { FreeLibrary(self.0.as_ptr()) };
            }
        }
    }

    impl Library {
        fn entry(&self) -> Result<GetInstanceProcAddr, GpuError> {
            let entry = self.symbol(c"vkGetInstanceProcAddr").ok_or(GpuError::MissingLoaderEntry)?;
            // SAFETY: Vulkan specifies this fixed symbol's exact system ABI.
            Ok(unsafe { std::mem::transmute::<VkVoidFunction, GetInstanceProcAddr>(entry) })
        }
    }

    pub(super) fn graphics_device() -> Result<crate::GraphicsDeviceInfo, GpuError> {
        device::probe(device::Operation::Device)
    }

    pub(super) fn buffer_roundtrip(bytes: &[u8]) -> Result<crate::GraphicsDeviceInfo, GpuError> {
        device::probe(device::Operation::Buffer(bytes))
    }

    pub(super) fn offscreen_clear(output: &mut Vec<u8>) -> Result<crate::GraphicsDeviceInfo, GpuError> {
        device::probe(device::Operation::Offscreen(output))
    }

    pub(super) fn offscreen_triangle(output: &mut Vec<u8>) -> Result<crate::GraphicsDeviceInfo, GpuError> {
        device::probe(device::Operation::Triangle(output))
    }

    fn decode_version(raw: u32) -> Result<ApiVersion, GpuError> {
        let variant = raw >> 29;
        let major = (raw >> 22) & 0x7f;
        if variant != 0 || major == 0 {
            return Err(GpuError::UnexpectedApiVersion(raw));
        }
        Ok(ApiVersion { major, minor: (raw >> 12) & 0x3ff, patch: raw & 0xfff })
    }

    pub(super) fn vulkan() -> Result<LoaderInfo, GpuError> {
        let library = Library::open()?;
        let get_proc = library.entry()?;
        // SAFETY: vkGetInstanceProcAddr accepts null for this global command.
        let version_proc = unsafe { get_proc(ptr::null_mut(), c"vkEnumerateInstanceVersion".as_ptr()) };
        let raw = if let Some(version_proc) = version_proc {
            // SAFETY: this global command has the Vulkan enumeration signature.
            let enumerate = unsafe { std::mem::transmute::<VkVoidFunction, EnumerateInstanceVersion>(version_proc) };
            let mut version = 0u32;
            // SAFETY: valid writable storage, and the loader remains open.
            let result = unsafe { enumerate(&mut version) };
            if result != 0 {
                return Err(GpuError::NativeError(result));
            }
            version
        } else {
            // Vulkan 1.0 loaders do not expose vkEnumerateInstanceVersion.
            1 << 22
        };
        Ok(LoaderInfo { backend: Backend::Vulkan, api_version: Some(decode_version(raw)?) })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn exact_version_fields() {
            assert_eq!(decode_version((1 << 22) | (3 << 12) | 257).unwrap(),
                ApiVersion { major: 1, minor: 3, patch: 257 });
            assert!(decode_version(0).is_err());
            assert!(decode_version((1 << 29) | (1 << 22)).is_err());
        }
    }
}

pub(crate) fn vulkan() -> Result<LoaderInfo, GpuError> {
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    { native::vulkan() }
    #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
    { Err(GpuError::UnsupportedPlatform(Backend::Vulkan)) }
}

pub(crate) fn graphics_device() -> Result<GraphicsDeviceInfo, GpuError> {
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    { native::graphics_device() }
    #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
    { Err(GpuError::UnsupportedPlatform(Backend::Vulkan)) }
}

pub(crate) fn buffer_roundtrip(bytes: &[u8]) -> Result<GraphicsDeviceInfo, GpuError> {
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    { native::buffer_roundtrip(bytes) }
    #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
    { let _ = bytes; Err(GpuError::UnsupportedPlatform(Backend::Vulkan)) }
}

pub(crate) fn offscreen_clear(output: &mut Vec<u8>) -> Result<GraphicsDeviceInfo, GpuError> {
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    { native::offscreen_clear(output) }
    #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
    { let _ = output; Err(GpuError::UnsupportedPlatform(Backend::Vulkan)) }
}

pub(crate) fn offscreen_triangle(output: &mut Vec<u8>) -> Result<GraphicsDeviceInfo, GpuError> {
    #[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
    { native::offscreen_triangle(output) }
    #[cfg(not(any(target_os = "android", target_os = "linux", target_os = "windows")))]
    { let _ = output; Err(GpuError::UnsupportedPlatform(Backend::Vulkan)) }
}

#[cfg(any(target_os = "android", target_os = "linux", target_os = "windows"))]
pub(crate) use native::{PersistentBuffer, PersistentBufferCopySubmission, PersistentDevice, PersistentTexture, PersistentResource, PersistentRenderPipeline, PersistentComputePipeline, ShapedImage, ShapedView};

#[cfg(any(target_os = "windows", target_os = "android"))]
pub(crate) use native::{PersistentWindowSurface, PersistentWindowFrame};
