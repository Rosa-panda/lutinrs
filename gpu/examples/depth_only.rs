//! Native depth-only pass then sample the resulting depth in a separate color pass.
use lutinrs_gpu::{Backend, BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::api::{ColorTargetState, CompareFunction, CullMode, DepthState, FilterMode, DrawRange, FrontFace, PrimitiveTopology, SamplerDescriptor, TextureAspect, TextureViewDescriptor, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use lutinrs_gpu::native_device::{DepthTarget, DrawRequest, GraphBinding, GraphBindingResource, NativeDevice, PipelineDraw, PipelineIndirectDraw, IndirectDrawArguments, VertexBufferBinding};
use lutinrs_gpu::render_plan::{GraphDepthDescriptor, GraphRenderDescriptor};
use lutinrs_gpu::shader::{Float, Float2, Float3, Float4, Graph};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os="macos", target_os="ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    let mut vertex = Graph::new()?;
    let position = vertex.input::<Float4>(0)?;
    let vertex = vertex.vertex(position, &[])?;
    let attrs = [VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 }];
    let layouts = [VertexBufferLayout { stride: 16, step: VertexStepMode::Vertex, attributes: &attrs }];
    let depth_descriptor = GraphDepthDescriptor {
        vertex: &vertex, vertex_buffers: &layouts, depth: DepthState { format: TextureFormat::Depth32Float, write: true, compare: CompareFunction::Less }, depth_bias: None, stencil: None,
        preserve_depth: false, topology: PrimitiveTopology::TriangleList, cull: CullMode::None, front_face: FrontFace::CounterClockwise,
    };
    let data = [-0.75f32,-0.75,0.2,1.0, 0.75,-0.75,0.2,1.0, 0.0,0.75,0.2,1.0];
    let bytes: Vec<_> = data.into_iter().flat_map(f32::to_ne_bytes).collect();
    let buffer = device.create_buffer(BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&buffer, 0, &bytes)?;
    let extent = Extent2d::new(8,8)?;
    let copy_depth=std::env::args().any(|arg|arg=="--copy-depth");
    let depth_usage=if copy_depth {TextureUsage::RENDER_ATTACHMENT|TextureUsage::SAMPLED|TextureUsage::COPY_SOURCE} else {TextureUsage::RENDER_ATTACHMENT|TextureUsage::SAMPLED};
    let depth = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Depth32Float, 1, 1,depth_usage)?)?;
    let vertex_buffers = [VertexBufferBinding { buffer: &buffer, offset: 0 }];
    let request = DrawRequest { vertex_buffers: &vertex_buffers, index: None, range: DrawRange { first: 0, count: 3 },
        instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &[], depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None };
    let cutout = std::env::args().any(|arg| arg == "--alpha-cutout");
    let custom=std::env::args().any(|arg|arg=="--custom-depth");
    let second_depth = if !cutout && !custom && std::env::args().any(|arg| arg == "--clear-batch") {
        Some(device.create_texture(TextureDescriptor::new(extent, TextureFormat::Depth32Float, 1, 1,
            TextureUsage::RENDER_ATTACHMENT | TextureUsage::SAMPLED)?)?)
    } else { None };
    if custom {
        let mut graph=Graph::new()?;
        let depth_value=graph.constant::<Float>(&[0.8])?;
        let fragment=graph.depth_output(depth_value,None)?;
        let pipeline=device.create_depth_output_graph_pipeline(depth_descriptor,&fragment)?;
        device.draw_depth_graph(&pipeline,DepthTarget {texture:&depth,mip:0,clear:1.0,stencil_clear:0},request,&[])?;
    } else if cutout {
        let mut graph = Graph::new()?;
        let mask = graph.texture2d(0)?;
        let sampler = graph.sampler(1)?;
        let uv = graph.constant::<Float2>(&[0.5,0.5])?;
        let texel = graph.sample(mask, sampler, uv)?;
        let alpha = graph.extract(texel, 3)?;
        let threshold = graph.constant::<Float>(&[0.5])?;
        let fragment = graph.depth_cutout(alpha, threshold)?;
        let pipeline = device.create_depth_cutout_graph_pipeline(depth_descriptor, &fragment)?;
        let mask = device.create_texture(TextureDescriptor::new(Extent2d::new(1,1)?, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::SAMPLED | TextureUsage::COPY_DESTINATION)?)?;
        device.upload_texture(&mask, 0, &[255,255,255,0])?;
        let view = device.create_texture_view(&mask, TextureViewDescriptor { base_mip: 0, mip_count: 1, aspect: TextureAspect::Color })?;
        let sampler = device.create_sampler(SamplerDescriptor::default())?;
        let bindings = [GraphBinding { binding: 0, resource: GraphBindingResource::Texture(&view) }, GraphBinding { binding: 1, resource: GraphBindingResource::Sampler(&sampler) }];
        device.draw_depth_graph(&pipeline, DepthTarget { texture: &depth, mip: 0, clear: 1.0, stencil_clear: 0 }, DrawRequest { bindings: &bindings, ..request }, &[])?;
    } else if let Some(second) = &second_depth {
        device.clear_depth_textures(&[DepthTarget { texture: &depth, mip: 0, clear: 0.2, stencil_clear: 0 },
            DepthTarget { texture: second, mip: 0, clear: 0.8, stencil_clear: 0 }])?;
    } else if std::env::args().any(|arg| arg == "--clear-only") {
        device.clear_depth_texture(DepthTarget { texture: &depth, mip: 0, clear: 0.2, stencil_clear: 0 })?;
    } else {
        let depth_pipeline = device.create_depth_graph_pipeline(depth_descriptor)?;
        let target = DepthTarget { texture: &depth, mip: 0, clear: 1.0, stencil_clear: 0 };
        if std::env::args().any(|arg| arg == "--indirect-sequence") {
            let other=device.create_depth_graph_pipeline(depth_descriptor)?;
            let packet=IndirectDrawArguments { range:request.range,instances:request.instances,base_vertex:request.base_vertex };
            let arguments=device.create_indirect_draws(&[packet,packet],false)?;
            device.draw_depth_graph_indirect_sequence(target,&[PipelineIndirectDraw { pipeline:&depth_pipeline,request,arguments:&arguments },PipelineIndirectDraw { pipeline:&other,request,arguments:&arguments }])?;
        } else if std::env::args().any(|arg| arg == "--sequence") {
            let other = device.create_depth_graph_pipeline(depth_descriptor)?;
            device.draw_depth_graph_sequence(target,&[PipelineDraw { pipeline:&depth_pipeline,request },PipelineDraw { pipeline:&other,request }])?;
        } else { device.draw_depth_graph(&depth_pipeline, target, request, &[])?; }
    }

    let mut fragment = Graph::new()?;
    let map = fragment.depth_texture2d(0)?;
    let raw = std::env::args().any(|arg| arg == "--raw-depth");
    let gather = std::env::args().any(|arg| arg == "--depth-gather");
    let uv = fragment.constant::<Float2>(&[0.5,0.5])?;
    let reference = fragment.constant::<Float>(&[0.5])?;
    let one = fragment.constant::<Float>(&[1.0])?;
    let visible = if raw {
        let sampler = fragment.sampler(1)?;
        let value = fragment.sample_depth_value_level_zero(map, sampler, uv)?;
        let zero = fragment.constant::<Float>(&[0.0])?;
        fragment.select(lutinrs_gpu::shader::ScalarComparison::Less, value, reference, one, zero)?
    } else {
        let sampler = fragment.comparison_sampler(1)?;
        let comparison = if gather { fragment.gather_depth_comparison_average(map, sampler, uv, reference)? }
            else if std::env::args().any(|arg| arg == "--level-zero") { fragment.sample_depth_level_zero(map, sampler, uv, reference)? }
            else { fragment.sample_depth(map, sampler, uv, reference)? };
        fragment.sub(one, comparison)?
    };
    let green = fragment.constant::<Float3>(&[0.0,1.0,0.0])?;
    let rgb = fragment.scale(green, visible)?;
    let output = fragment.rgba(rgb, one)?;
    let fragment = fragment.fragment(output)?;
    let pipeline = device.create_graph_pipeline(GraphRenderDescriptor { vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
        color: ColorTargetState { format: TextureFormat::Rgba8Unorm, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0; 4], alpha_to_coverage: false, depth: None, depth_bias: None, stencil: None,
        samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList,
        front_face: FrontFace::CounterClockwise, cull: CullMode::None })?;
    let copied=if copy_depth {
        let copied=device.create_texture(TextureDescriptor::new(extent,TextureFormat::Depth32Float,1,1,TextureUsage::SAMPLED|TextureUsage::COPY_DESTINATION)?)?;
        device.copy_depth_mip(&depth,0,&copied,0)?;Some(copied)
    } else {None};
    let view = device.create_texture_view(copied.as_ref().unwrap_or(&depth), TextureViewDescriptor { base_mip: 0, mip_count: 1, aspect: TextureAspect::Depth })?;
    let sampler = device.create_sampler(SamplerDescriptor { compare: if raw { None } else { Some(CompareFunction::Less) }, min_filter: FilterMode::Nearest, mag_filter: FilterMode::Nearest, mip_filter: FilterMode::Nearest, ..SamplerDescriptor::default() })?;
    let bindings = [GraphBinding { binding: 0, resource: GraphBindingResource::Texture(&view) }, GraphBinding { binding: 1, resource: GraphBindingResource::Sampler(&sampler) }];
    let target = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE)?)?;
    device.draw_graph(&pipeline, &target, 0, DrawRequest { bindings: &bindings, ..request }, [0.0,0.0,0.0,1.0])?;
    let mut pixels = [0;256];
    device.read_texture(&target,0,&mut pixels)?;
    assert_eq!(pixels.as_chunks::<4>().0.iter().filter(|p| **p == [0,255,0,255]).count(), if cutout||custom { 0 } else { 18 });
    if let Some(second) = &second_depth {
        let other_view = device.create_texture_view(second, TextureViewDescriptor { base_mip: 0, mip_count: 1, aspect: TextureAspect::Depth })?;
        let other = [GraphBinding { binding: 0, resource: GraphBindingResource::Texture(&other_view) }, GraphBinding { binding: 1, resource: GraphBindingResource::Sampler(&sampler) }];
        device.draw_graph(&pipeline, &target, 0, DrawRequest { bindings: &other, ..request }, [0.0,0.0,0.0,1.0])?;
        device.read_texture(&target, 0, &mut pixels)?;
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| *p == [0,0,0,255]));
    }
    println!("{backend:?}: native depth-only and depth comparison sample");
    Ok(())
}
