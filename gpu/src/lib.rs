//! A dependency-free foundation for native graphics.
//!
//! This initial milestone provides validated resource descriptors and a Vulkan
//! loader-version check and transient logical-device/graphics-queue probe. It
//! does not yet allocate GPU buffers or images, create pipelines or surfaces,
//! or render. Metal remains explicitly unimplemented.

#![deny(unsafe_op_in_unsafe_fn)]

mod descriptor;
mod loader;

pub use descriptor::{
    BufferDescriptor, BufferUsage, Extent2d, TextureCopyLayout, TextureDescriptor,
    TextureFormat, TextureUsage,
};

/// A native graphics backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Vulkan,
    Metal,
}

/// Native graphics API version. A loader version is not a device version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ApiVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

/// Proposed Vulkan baseline; device support must be checked separately.
pub const VULKAN_BASELINE: ApiVersion = ApiVersion { major: 1, minor: 1, patch: 0 };

/// Information about a loaded graphics API, not a rendering capability claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoaderInfo {
    pub backend: Backend,
    pub api_version: ApiVersion,
}

impl LoaderInfo {
    /// Whether the loader advertises the proposed Vulkan baseline.
    /// This does not validate a physical device or its features.
    pub fn meets_vulkan_baseline(self) -> bool {
        self.backend == Backend::Vulkan && self.api_version >= VULKAN_BASELINE
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuError {
    UnsupportedPlatform(Backend),
    NotImplemented(Backend),
    LoaderUnavailable(Backend),
    MissingLoaderEntry,
    MissingNativeCommand(&'static str),
    InvalidNativeHandle(&'static str),
    EnumerationLimit,
    NoGraphicsQueue,
    UnexpectedApiVersion(u32),
    NativeError(i32),
    InvalidDescriptor(&'static str),
    SizeOverflow,
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedPlatform(b) => write!(f, "{b:?} is not supported on this platform"),
            Self::NotImplemented(b) => write!(f, "{b:?} is not implemented in this milestone"),
            Self::LoaderUnavailable(b) => write!(f, "{b:?} system graphics loader is unavailable"),
            Self::MissingLoaderEntry => f.write_str("graphics loader entry is missing"),
            Self::MissingNativeCommand(name) => write!(f, "native graphics command {name} is missing"),
            Self::InvalidNativeHandle(name) => write!(f, "native graphics command {name} returned a null handle"),
            Self::EnumerationLimit => f.write_str("graphics enumeration exceeded the bounded probe limit"),
            Self::NoGraphicsQueue => f.write_str("no physical device with a graphics queue was found"),
            Self::UnexpectedApiVersion(v) => write!(f, "unexpected graphics API version {v:#x}"),
            Self::NativeError(code) => write!(f, "native graphics API returned {code}"),
            Self::InvalidDescriptor(reason) => write!(f, "invalid graphics descriptor: {reason}"),
            Self::SizeOverflow => f.write_str("graphics resource size overflows u64"),
        }
    }
}

impl std::error::Error for GpuError {}

/// Query the fixed native graphics loader, without creating a GPU device.
///
/// Only the Vulkan loader on Linux, Android and Windows is implemented. The
/// graphics API may be absent; the result is explicit and never a fake success.
/// No application-specific DLL path or function name is accepted.
pub fn probe_loader(backend: Backend) -> Result<LoaderInfo, GpuError> {
    match backend {
        Backend::Vulkan => loader::vulkan(),
        Backend::Metal => Err(if cfg!(any(target_os = "macos", target_os = "ios")) {
            GpuError::NotImplemented(backend)
        } else {
            GpuError::UnsupportedPlatform(backend)
        }),
    }
}

/** Receipt from the transient graphics device probe; no persistent native
 *  handle is exposed. It does not establish offscreen rendering support.
 */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsDeviceInfo {
    pub backend: Backend,
    pub graphics_queue_family: u32,
}

/// Create one temporary native logical device and acquire one graphics queue.
/// No commands are submitted; the queue, device and instance are released
/// before returning. The probe uses Vulkan 1.0 core commands and does not
/// claim that the physical device supports the proposed Vulkan 1.1 baseline.
pub fn probe_graphics_device(backend: Backend) -> Result<GraphicsDeviceInfo, GpuError> {
    match backend {
        Backend::Vulkan => loader::graphics_device(),
        Backend::Metal => Err(if cfg!(any(target_os = "macos", target_os = "ios")) {
            GpuError::NotImplemented(backend)
        } else {
            GpuError::UnsupportedPlatform(backend)
        }),
    }
}
