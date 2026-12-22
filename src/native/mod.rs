//! Direct public Android NDK resource ownership. No Java UI or private service.
mod event;
#[cfg(target_os = "android")]
mod hardware_buffer;
mod surface_layout;
#[cfg(target_os = "android")]
pub use hardware_buffer::{
    HardwareBuffer, HardwareBufferError, HardwareBufferUsage, HardwareWrite,
};
pub use surface_layout::{BufferLayout, LayoutError, PixelFormat};
#[cfg(target_os = "android")]
mod window;
pub use event::{FdInterest, FdToken, LoopError, PollEvent, PollOutcome, ReadyFlags};
#[cfg(target_os = "android")]
pub use window::{NativeWindow, WindowBuffer, WindowError};
#[cfg(target_os = "android")]
mod looper;
#[cfg(target_os = "android")]
pub use looper::{NativeLooper, RegisterError, WakeHandle};
