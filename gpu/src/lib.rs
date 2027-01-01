//! A dependency-free foundation for native graphics.
//!
//! This initial milestone provides validated resource descriptors and a Vulkan
//! loader-version check. It does not yet create devices, GPU resources, pipelines,
//! surfaces, or rendered images. Metal remains explicitly unimplemented.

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
