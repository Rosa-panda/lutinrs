//! Local opt-in example: display finite changing colors in an owned window.
#[cfg(target_os = "windows")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lutinrs_gpu::{Extent2d, TextureFormat, native_device::{NativeDevice, AdapterChoice}, win32_window::Win32Window, surface_session::{SurfaceSession, SurfaceStatus}, api::{SurfaceConfiguration, PresentMode, AlphaMode, SurfaceError}};
    let window = Win32Window::new("LutinRS GPU presentation", Extent2d::new(640, 480)?)?;
    let device = NativeDevice::open_win32(&window, AdapterChoice::Default)?;
    let mut session = SurfaceSession::new(device.create_win32_surface().map_err(|e| format!("{e:?}"))?);
    for i in 0..300 {
        window.poll_events();
        let Some(extent) = window.client_extent()? else {
            session.suspend();
            std::thread::sleep(std::time::Duration::from_millis(16));
            continue;
        };
        let configuration = SurfaceConfiguration { extent, format: TextureFormat::Bgra8Unorm, present_mode: PresentMode::Fifo, alpha: AlphaMode::Opaque };
        if session.configuration() != Some(configuration) || session.status() != SurfaceStatus::Ready {
            match session.configure(configuration) {
                Ok(()) => {}
                Err(SurfaceError::Unavailable | SurfaceError::Outdated | SurfaceError::Timeout) => continue,
                Err(error) => return Err(format!("{error:?}").into()),
            }
        }
        let frame = match session.acquire() {
            Ok(frame) => frame,
            Err(SurfaceError::Unavailable | SurfaceError::Outdated | SurfaceError::Timeout) => continue,
            Err(error) => return Err(format!("{error:?}").into()),
        };
        frame.view().ok_or("no acquired frame")?.clear([i as f32 / 299.0, 0.2, 0.5, 1.0]).map_err(|error| format!("{error:?}"))?;
        match frame.present() {
            Ok(()) | Err(SurfaceError::Unavailable | SurfaceError::Outdated | SurfaceError::Timeout) => {}
            Err(error) => return Err(format!("{error:?}").into()),
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn main() { println!("Win32 presentation requires Windows."); }
