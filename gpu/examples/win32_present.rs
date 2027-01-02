//! Local opt-in example: display finite triangle frames in an owned window.
#[cfg(target_os = "windows")]
#[path = "support/window_triangle.rs"]
mod window_triangle;
#[cfg(target_os = "windows")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lutinrs_gpu::{Extent2d, native_device::{NativeDevice, AdapterChoice}, win32_window::Win32Window, api::SurfaceError};
    let window = Win32Window::new("LutinRS GPU presentation", Extent2d::new(640, 480)?)?;
    let (device, session) = NativeDevice::open_window(&window, AdapterChoice::Default).map_err(|error| format!("{error:?}"))?;
    let mut presenter = window_triangle::TrianglePresenter::new(device, session).map_err(|error| format!("{error:?}"))?;
    let indirect = std::env::args().any(|arg| arg == "--indirect");
    let sequence = std::env::args().any(|arg| arg == "--sequence");
    if indirect && sequence { return Err("choose --indirect or --sequence".into()); }
    if indirect { presenter.enable_indirect().map_err(|error| format!("{error:?}"))?; }
    if sequence { presenter.enable_sequence(); }
    for i in 0..300 {
        window.poll_events();
        if window.is_closed() { presenter.suspend(); break; }
        let Some(client) = window.client_extent()? else {
            presenter.suspend();
            std::thread::sleep(std::time::Duration::from_millis(16));
            continue;
        };
        match presenter.draw(client, [i as f32 / 299.0, 0.2, 0.5, 1.0]) {
            Ok(()) | Err(SurfaceError::Unavailable | SurfaceError::Outdated | SurfaceError::Timeout) => {}
            Err(error) => return Err(format!("{error:?}").into()),
        }
    }
    Ok(())
}
#[cfg(not(target_os = "windows"))]
fn main() { println!("Win32 presentation requires Windows. For an Android or Apple app, use the same support/window_triangle.rs with its own lifecycle."); }
