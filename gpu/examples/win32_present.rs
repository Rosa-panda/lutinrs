//! Local opt-in example: display finite triangle frames in an owned window.
#[cfg(target_os = "windows")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lutinrs_gpu::{Extent2d, TextureFormat, native_device::{NativeDevice, AdapterChoice}, win32_window::Win32Window, surface_session::{SurfaceSession, SurfaceStatus}, api::{SurfaceConfiguration, PresentMode, AlphaMode, SurfaceError}};
    let window = Win32Window::new("LutinRS GPU presentation", Extent2d::new(640, 480)?)?;
    let device = NativeDevice::open_win32(&window, AdapterChoice::Default)?;
    use lutinrs_gpu::{BufferDescriptor, BufferUsage, TextureDescriptor, TextureUsage, api::{ColorTargetState, CullMode, DrawRange, FrontFace, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode}, native_device::{DrawRequest, VertexBufferBinding}, render_plan::GraphRenderDescriptor, shader::{Float, Float3, Float4, Graph}};
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let color = vertex.input::<Float3>(1)?;
    let varying = vertex.varying(0, color)?;
    let vertex = vertex.vertex(position, &[varying])?;
    let mut fragment = Graph::new()?;
    let color = fragment.input::<Float3>(0)?;
    let alpha = fragment.constant::<Float>(&[1.0])?;
    let output = fragment.rgba(color, alpha)?;
    let fragment = fragment.fragment(output)?;
    let attributes = [VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 }, VertexAttribute { location: 1, offset: 16, format: VertexFormat::Float32x3 }];
    let layouts = [VertexBufferLayout { stride: 28, step: VertexStepMode::Vertex, attributes: &attributes }];
    let pipeline = device.create_graph_pipeline(GraphRenderDescriptor { vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts, color: ColorTargetState { format: TextureFormat::Bgra8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0;4], alpha_to_coverage: false, depth: None, depth_bias: None, stencil: None, samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None })?;
    let values = [-0.75f32,-0.75,0.0,1.0,1.0,0.0,0.0, 0.75,-0.75,0.0,1.0,0.0,1.0,0.0, 0.0,0.75,0.0,1.0,0.0,0.0,1.0];
    let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
    let vertices = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&vertices, 0, &bytes)?;
    let buffers = [VertexBufferBinding { buffer: &vertices, offset: 0 }];
    let mut target: Option<lutinrs_gpu::native_device::NativeTexture> = None;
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
        if target.as_ref().is_none_or(|texture| texture.descriptor().extent() != extent) {
            target = Some(device.create_texture(TextureDescriptor::new(extent, TextureFormat::Bgra8Unorm, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?);
        }
        let target = target.as_ref().ok_or("no offscreen render target")?;
        let draw = DrawRequest { vertex_buffers: &buffers, index: None, range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &[], depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None };
        device.draw_graph(&pipeline, target, 0, draw, [i as f32 / 299.0, 0.2, 0.5, 1.0])?;
        let frame = match session.acquire() {
            Ok(frame) => frame,
            Err(SurfaceError::Unavailable | SurfaceError::Outdated | SurfaceError::Timeout) => continue,
            Err(error) => return Err(format!("{error:?}").into()),
        };
        frame.view().ok_or("no acquired frame")?.copy_from(target, 0).map_err(|error| format!("{error:?}"))?;
        match frame.present() {
            Ok(()) | Err(SurfaceError::Unavailable | SurfaceError::Outdated | SurfaceError::Timeout) => {}
            Err(error) => return Err(format!("{error:?}").into()),
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn main() { println!("Win32 presentation requires Windows."); }
