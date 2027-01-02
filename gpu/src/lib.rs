//! A dependency-free foundation for native graphics.
//!
//! Validated descriptors, persistent ordinary Vulkan/Metal graphics resources,
//! typed SPIR-V/MSL expression lowering and synchronous offscreen rendering,
//! compute/transfer operations with explicit resource ownership. General async
//! encoders, window presentation and advanced texture types remain incomplete.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod api;
pub mod command_state;
pub mod frame_graph;
pub mod resource;
pub mod image;
pub mod native_device;
pub mod render_plan;
pub mod shader;
pub mod uniform;
#[cfg(target_os = "windows")]
pub mod win32_window;
#[cfg(target_os = "android")]
pub mod android_window;
pub mod surface_session;
mod descriptor;
mod loader;
mod metal;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use metal::MetalLayerWindow;
mod shader_fixture;
pub use shader_fixture::{triangle_shader_words, TRIANGLE_METAL_SOURCE};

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
    /// Vulkan supplies a numeric loader version; Metal does not.
    pub api_version: Option<ApiVersion>,
}

impl LoaderInfo {
    /// Whether the loader advertises the proposed Vulkan baseline.
    /// This does not validate a physical device or its features.
    pub fn meets_vulkan_baseline(self) -> bool {
        self.backend == Backend::Vulkan && self.api_version.is_some_and(|version| version >= VULKAN_BASELINE)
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
    NoCoherentHostMemory,
    BufferRoundtripMismatch,
    OffscreenReadbackMismatch,
    OffscreenQuarantined,
    DeviceQuarantined,
    DeviceBusy,
    SubmissionCompletionUnknown(i32),
    UnexpectedApiVersion(u32),
    NativeError(i32),
    MetalCommandFailed(usize),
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
            Self::NoCoherentHostMemory => f.write_str("no compatible host-visible coherent buffer memory type"),
            Self::BufferRoundtripMismatch => f.write_str("mapped buffer bytes differ from the uploaded bytes"),
            Self::OffscreenReadbackMismatch => f.write_str("GPU clear readback differs from the expected RGBA pixels"),
            Self::OffscreenQuarantined => f.write_str("offscreen probe disabled after ambiguous driver completion"),
            Self::DeviceBusy=>f.write_str("graphics device has an outstanding asynchronous operation"),
            Self::DeviceQuarantined => f.write_str("persistent device quarantined after ambiguous driver completion"),
            Self::SubmissionCompletionUnknown(code) => write!(f, "submitted work completion unknown ({code}); native resources quarantined"),
            Self::UnexpectedApiVersion(v) => write!(f, "unexpected graphics API version {v:#x}"),
            Self::NativeError(code) => write!(f, "native graphics API returned {code}"),
            Self::MetalCommandFailed(status) => write!(f, "Metal command buffer did not complete successfully (status {status})"),
            Self::InvalidDescriptor(reason) => write!(f, "invalid graphics descriptor: {reason}"),
            Self::SizeOverflow => f.write_str("graphics resource size overflows u64"),
        }
    }
}

impl std::error::Error for GpuError {}

/// Query Vulkan's fixed native graphics loader, or the availability of the
/// default Metal device. Metal does not expose a numeric loader version.
/// No application-specific DLL path or function name is accepted.
pub fn probe_loader(backend: Backend) -> Result<LoaderInfo, GpuError> {
    match backend {
        Backend::Vulkan => loader::vulkan(),
        Backend::Metal => metal::loader(),
    }
}

/** Receipt from the transient graphics device probe; no persistent native
 *  handle is exposed. It does not establish offscreen rendering support.
 */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsDeviceInfo {
    pub backend: Backend,
    /// Vulkan exposes a queue-family index; Metal has no equivalent.
    pub graphics_queue_family: Option<u32>,
}

/// Create one temporary native logical device and acquire one graphics queue.
/// No commands are submitted; the queue, device and instance are released
/// before returning. The probe uses Vulkan 1.0 core commands and does not
/// claim that the physical device supports the proposed Vulkan 1.1 baseline.
pub fn probe_graphics_device(backend: Backend) -> Result<GraphicsDeviceInfo, GpuError> {
    match backend {
        Backend::Vulkan => loader::graphics_device(),
        Backend::Metal => metal::graphics_device(),
    }
}

/// Maximum caller byte count accepted by the short-lived buffer probe.
pub const MAX_BUFFER_PROBE_BYTES: usize = 4 * 1024 * 1024;

/// Create a temporary graphics device and native transfer buffer, then copy
/// and compare the caller's bytes through host-visible, coherent device
/// memory. No GPU commands execute; this is host mapping verification, not
/// an offscreen rendering or GPU readback test.
///
/// Rejects empty inputs and requests over MAX_BUFFER_PROBE_BYTES before
/// loading a native backend. All memory and device resources are released
/// before returning; no native handles or mapped pointer escape.
pub fn probe_buffer_roundtrip(backend: Backend, bytes: &[u8]) -> Result<GraphicsDeviceInfo, GpuError> {
    if bytes.is_empty() || bytes.len() > MAX_BUFFER_PROBE_BYTES {
        return Err(GpuError::InvalidDescriptor("buffer probe length outside bounds"));
    }
    match backend {
        Backend::Vulkan => loader::buffer_roundtrip(bytes),
        Backend::Metal => metal::buffer_roundtrip(bytes),
    }
}

#[cfg(test)]
mod probe_tests {
    use super::*;
    #[test]
    fn buffer_probe_length_precedes_backend() {
        assert!(matches!(probe_buffer_roundtrip(Backend::Metal, &[]), Err(GpuError::InvalidDescriptor(_))));
        let too_large = vec![0; MAX_BUFFER_PROBE_BYTES + 1];
        assert!(matches!(probe_buffer_roundtrip(Backend::Metal, &too_large), Err(GpuError::InvalidDescriptor(_))));
    }
}

/// Actual byte-for-byte validated RGBA readback from the fixed offscreen clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffscreenClearImage {
    pub extent: Extent2d,
    pub rgba: Vec<u8>,
}

/// Allocate a native 8×8 RGBA8 image, clear to opaque magenta, transfer into
/// a coherent host-visible buffer, wait for completion and return the actual
/// pixel data. No window, shader or draw pipeline is used. The temporary
/// device and resources are destroyed before return on ordinary paths.
///
/// If native queue and device waits both fail without establishing completion
/// or device loss, the possibly in-use objects are deliberately not destroyed
/// and further offscreen probes are disabled for the process. This is a
/// bounded safety quarantine, not a normal cleanup path.
pub fn probe_offscreen_clear(backend: Backend) -> Result<OffscreenClearImage, GpuError> {
    let extent = Extent2d::new(8, 8)?;
    let mut rgba = Vec::with_capacity(8 * 8 * 4);
    match backend {
        Backend::Vulkan => { loader::offscreen_clear(&mut rgba)?; }
        Backend::Metal => { rgba = metal::render(false)?; }
    }
    Ok(OffscreenClearImage { extent, rgba })
}

/// Draw the fixed opaque-green triangle into an 8×8 RGBA8 native target over
/// opaque black, read the actual pixels back and check all 64 pixel centers.
/// Uses a vertex buffer, vertex/fragment shaders and a graphics pipeline.
/// This is a fixed acceptance scene, not a general rendering API.
pub fn probe_offscreen_triangle(backend: Backend) -> Result<OffscreenClearImage, GpuError> {
    let extent = Extent2d::new(8, 8)?;
    let mut rgba = Vec::with_capacity(8 * 8 * 4);
    match backend {
        Backend::Vulkan => { loader::offscreen_triangle(&mut rgba)?; }
        Backend::Metal => { rgba = metal::render(true)?; }
    }
    Ok(OffscreenClearImage { extent, rgba })
}
