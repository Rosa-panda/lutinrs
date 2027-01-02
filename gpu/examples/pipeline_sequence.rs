//! Two compatible material pipelines in one ordinary native color pass.
use lutinrs_gpu::{Backend, Extent2d, BufferDescriptor, BufferUsage, TextureDescriptor, TextureFormat, TextureUsage,
    api::{ColorTargetState, CullMode, DrawRange, FrontFace, DepthState, CompareFunction, StencilState, StencilFace, StencilOperation, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode},
    native_device::{NativeDevice, DrawRequest, DepthTarget, IndirectDrawArguments, PipelineDraw, PipelineIndirectDraw, VertexBufferBinding},
    render_plan::GraphRenderDescriptor, shader::{Float4, Graph}};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let vertex = vertex.vertex(position, &[])?;
    let make_fragment = |rgba: [f32;4]| -> Result<_, lutinrs_gpu::GpuError> {
        let mut graph = Graph::new()?;
        let color = graph.constant::<Float4>(&rgba)?;
        graph.fragment(color)
    };
    let green = make_fragment([0.0,1.0,0.0,1.0])?;
    let red = make_fragment([1.0,0.0,0.0,1.0])?;
    let attributes = [VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 }];
    let layouts = [VertexBufferLayout { stride: 16, step: VertexStepMode::Vertex, attributes: &attributes }];
    let samples = if std::env::args().any(|arg| arg == "--msaa") { 4 } else { 1 };
    let preserve = std::env::args().any(|arg| arg == "--preserve");
    if preserve && samples != 1 { return Err("--preserve requires single-sample color".into()); }
    let with_stencil = std::env::args().any(|arg| arg == "--stencil");
    let with_depth = with_stencil || std::env::args().any(|arg| arg == "--depth");
    let depth_format = if with_stencil { TextureFormat::Depth32FloatStencil8 } else { TextureFormat::Depth32Float };
    let write = StencilFace { compare: CompareFunction::Always, fail: StencilOperation::Keep, depth_fail: StencilOperation::Keep, pass: StencilOperation::Replace };
    let read = StencilFace { compare: CompareFunction::NotEqual, fail: StencilOperation::Keep, depth_fail: StencilOperation::Keep, pass: StencilOperation::Keep };
    let writer = with_stencil.then_some(StencilState { front: write, back: write, read_mask: 255, write_mask: 255, reference: 1, back_masks: None });
    let reader = with_stencil.then_some(StencilState { front: read, back: read, read_mask: 255, write_mask: 0, reference: 1, back_masks: None });
    let descriptor = GraphRenderDescriptor {
        vertex: &vertex, fragment: &green, vertex_buffers: &layouts, color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf },
        second_color: None, additional_colors: &[], blend_constant: [0.0;4], alpha_to_coverage: false, depth: with_depth.then_some(DepthState { format: depth_format, write: !with_stencil, compare: if with_stencil { CompareFunction::Always } else { CompareFunction::Less } }), depth_bias: None, stencil: writer, samples,
        preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList, front_face: FrontFace::CounterClockwise, cull: CullMode::None,
    };
    let initial_pipeline = device.create_graph_pipeline(descriptor)?;
    let descriptor = GraphRenderDescriptor { preserve_color: preserve, preserve_depth: preserve && with_depth, ..descriptor };
    let green_pipeline = device.create_graph_pipeline(descriptor)?;
    let red_pipeline = device.create_graph_pipeline(GraphRenderDescriptor { fragment: &red, stencil: reader, ..descriptor })?;
    let values = [-0.9f32,-0.7,0.0,1.0, -0.1,-0.7,0.0,1.0, -0.5,0.7,0.0,1.0, 0.1,-0.7,0.0,1.0, 0.9,-0.7,0.0,1.0, 0.5,0.7,0.0,1.0];
    let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
    let buffer = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&buffer, 0, &bytes)?;
    let bindings = [VertexBufferBinding { buffer: &buffer, offset: 0 }];
    let depth = if with_depth { Some(device.create_texture(TextureDescriptor::new(Extent2d::new(16,8)?, depth_format, 1, samples, TextureUsage::RENDER_ATTACHMENT)?)?) } else { None };
    let target = device.create_texture(TextureDescriptor::new(Extent2d::new(16,8)?, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?;
    let multisample = if samples > 1 { Some(device.create_texture(TextureDescriptor::new(Extent2d::new(16,8)?, TextureFormat::Rgba8Unorm, 1, samples, TextureUsage::RENDER_ATTACHMENT)?)?) } else { None };
    let request = DrawRequest { vertex_buffers: &bindings, index: None, range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0,
        stencil_reference: None, blend_constant: None, bindings: &[], depth: depth.as_ref().map(|texture| DepthTarget { texture, mip: 0, clear: 1.0, stencil_clear: 0 }), second_color: None, additional_colors: &[], resolve: multisample.as_ref().map(|_| (&target, 0)), viewport: None, scissor: None };
    if preserve { device.draw_graph(&initial_pipeline, &target, 0, request, [0.0,0.0,1.0,1.0])?; }
    let second = DrawRequest { range: if with_stencil { DrawRange { first: 0,count:6 } } else { DrawRange { first:3,count:3 } },..request };
    if std::env::args().any(|arg| arg == "--indirect") {
        let args = |request:DrawRequest<'_>| IndirectDrawArguments { range:request.range,instances:request.instances,base_vertex:request.base_vertex };
        let left = device.create_indirect_draws(&[args(request),args(request)],false)?;
        let right = device.create_indirect_draws(&[args(second),args(second)],false)?;
        device.draw_graph_indirect_sequence(multisample.as_ref().unwrap_or(&target),0,&[
            PipelineIndirectDraw { pipeline:&green_pipeline,request,arguments:&left },
            PipelineIndirectDraw { pipeline:&red_pipeline,request:second,arguments:&right },
        ],[0.0,0.0,0.0,1.0])?;
    } else {
        device.draw_graph_sequence(multisample.as_ref().unwrap_or(&target), 0, &[
            PipelineDraw { pipeline: &green_pipeline, request },
            PipelineDraw { pipeline: &red_pipeline, request:second },
        ], [0.0,0.0,0.0,1.0])?;
    }
    let mut pixels = [0u8;512];
    device.read_texture(&target, 0, &mut pixels)?;
    let pixels = pixels.as_chunks::<4>().0;
    assert!(pixels.contains(&[0,255,0,255]) && pixels.contains(&[255,0,0,255]));
    if samples == 1 {
        let background = if preserve { [0,0,255,255] } else { [0,0,0,255] };
        assert!(pixels.contains(&background));
        assert!(pixels.iter().all(|pixel| *pixel == background || matches!(*pixel, [0,255,0,255] | [255,0,0,255])));
    }
    else { assert!(pixels.iter().all(|pixel| pixel[2] == 0 && pixel[3] == 255)); assert!(pixels.iter().any(|pixel| (pixel[0] > 0 && pixel[0] < 255) || (pixel[1] > 0 && pixel[1] < 255))); }
    println!("Two native graph pipelines in one color render pass");
    Ok(())
}
