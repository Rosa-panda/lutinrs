//! Local Windows-owned surface creation probe; not a swapchain/display renderer.
#[cfg(target_os = "windows")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lutinrs_gpu::{Extent2d, native_device::{NativeDevice, AdapterChoice}, win32_window::Win32Window};
    let window = Win32Window::new("LutinRS GPU owned surface", Extent2d::new(640, 480)?)?;
    let device = NativeDevice::open_win32(&window, AdapterChoice::Default)?;
    window.poll_events();
    println!("Owned Win32 Vulkan surface, current extent {:?}", device.window_extent()?);
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn main() { println!("Win32 surface example requires Windows."); }
