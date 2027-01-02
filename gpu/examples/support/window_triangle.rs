//! Reusable ordinary color triangle consumer, no platform event loop or raw pointers.
//! App owns window/layer lifecycle and calls draw after receiving positive pixel dimensions.
use lutinrs_gpu::{BufferDescriptor, BufferUsage, Extent2d, TextureDescriptor, TextureFormat, TextureUsage,
    api::{ColorTargetState, CullMode, DrawRange, FrontFace, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode, SurfaceError},
    native_device::{DrawRequest, VertexBufferBinding, NativeBuffer, NativeDevice, NativeIndirectDraws, IndirectDrawArguments, PipelineDraw, PipelineIndirectDraw, NativeRenderPipeline, NativeTexture, NativeWindowSurface},
    surface_session::{SurfaceSession, SurfaceStatus},
    render_plan::GraphRenderDescriptor, shader::{Float, Float3, Float4, Graph}};

pub struct TrianglePresenter {
    device: NativeDevice,
    session: SurfaceSession<NativeWindowSurface>,
    vertices: NativeBuffer,
    pipeline: Option<(TextureFormat, NativeRenderPipeline)>,
    target: Option<NativeTexture>,
    last_client: Option<Extent2d>,
    indirect: Option<NativeIndirectDraws>,
    sequence: bool,
    secondary: Option<(TextureFormat, NativeRenderPipeline)>,
}
impl TrianglePresenter {
    pub fn new(device: NativeDevice, session: SurfaceSession<NativeWindowSurface>) -> Result<Self, SurfaceError> {
        let values = [-0.75f32,-0.75,0.0,1.0,1.0,0.0,0.0, 0.75,-0.75,0.0,1.0,0.0,1.0,0.0, 0.0,0.75,0.0,1.0,0.0,0.0,1.0];
        let bytes: Vec<u8> = values.into_iter().flat_map(f32::to_ne_bytes).collect();
        let descriptor = BufferDescriptor::new(bytes.len() as u64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION).map_err(SurfaceError::Device)?;
        let vertices = device.create_buffer(descriptor).map_err(SurfaceError::Device)?;
        device.write_buffer(&vertices, 0, &bytes).map_err(SurfaceError::Device)?;
        Ok(Self { device, session, vertices, pipeline: None, target: None, last_client: None, indirect: None, sequence: false, secondary: None })
    }
    pub fn enable_indirect(&mut self) -> Result<(), SurfaceError> {
        let packet = IndirectDrawArguments { range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0 };
        self.indirect = Some(self.device.create_indirect_draws(&[packet, packet], false).map_err(SurfaceError::Device)?);
        Ok(())
    }
    pub fn enable_sequence(&mut self) { self.sequence = true; }
    pub fn suspend(&mut self) { self.session.suspend(); self.last_client = None; self.target = None; }
    fn make_pipeline(&self, format: TextureFormat, tint: bool) -> Result<NativeRenderPipeline, lutinrs_gpu::GpuError> {
        let mut vertex = Graph::new()?;
        let position = vertex.input::<Float4>(0)?;
        let color = vertex.input::<Float3>(1)?;
        let varying = vertex.varying(0, color)?;
        let vertex = vertex.vertex(position, &[varying])?;
        let mut fragment = Graph::new()?;
        let color = fragment.input::<Float3>(0)?;
        let color = if tint { let factor = fragment.constant::<Float3>(&[0.4, 1.0, 0.4])?; fragment.mul(color, factor)? } else { color };
        let alpha = fragment.constant::<Float>(&[1.0])?;
        let output = fragment.rgba(color, alpha)?;
        let fragment = fragment.fragment(output)?;
        let attributes = [VertexAttribute { location: 0, offset: 0, format: VertexFormat::Float32x4 }, VertexAttribute { location: 1, offset: 16, format: VertexFormat::Float32x3 }];
        let layouts = [VertexBufferLayout { stride: 28, step: VertexStepMode::Vertex, attributes: &attributes }];
        self.device.create_graph_pipeline(GraphRenderDescriptor { vertex: &vertex, fragment: &fragment, vertex_buffers: &layouts,
            color: ColorTargetState { format, blend: None, write_mask: 0xf }, second_color: None, additional_colors: &[], blend_constant: [0.0;4], alpha_to_coverage: false,
            depth: None, depth_bias: None, stencil: None, samples: 1, preserve_color: false, preserve_depth: false, topology: PrimitiveTopology::TriangleList,
            front_face: FrontFace::CounterClockwise, cull: CullMode::None })
    }
    /// On Outdated/Unavailable/Timeout caller can retry on a later app frame;
    /// on Lost/Device error tear down the presenter and re-open a live window.
    pub fn draw(&mut self, client: Extent2d, clear: [f32;4]) -> Result<(), SurfaceError> {
        if self.last_client != Some(client) || self.session.status() != SurfaceStatus::Ready {
            let configuration = self.session.support()?.preferred(client)?;
            self.session.configure(configuration)?;
            self.last_client = Some(client);
        }
        let configuration = self.session.configuration().ok_or(SurfaceError::Unavailable)?;
        if self.pipeline.as_ref().is_none_or(|(format, _)| *format != configuration.format) {
            self.pipeline = Some((configuration.format, self.make_pipeline(configuration.format, false).map_err(SurfaceError::Device)?));
        }
        if self.sequence && self.secondary.as_ref().is_none_or(|(format, _)| *format != configuration.format) {
            self.secondary = Some((configuration.format, self.make_pipeline(configuration.format, true).map_err(SurfaceError::Device)?));
        }
        let (_, pipeline) = self.pipeline.as_ref().ok_or(SurfaceError::Unavailable)?;
        let secondary = self.secondary.as_ref().filter(|_| self.sequence).map(|(_, pipeline)| pipeline);
        let buffers = [VertexBufferBinding { buffer: &self.vertices, offset: 0 }];
        let draw = DrawRequest { vertex_buffers: &buffers, index: None, range: DrawRange { first: 0, count: 3 }, instances: DrawRange { first: 0, count: 1 }, base_vertex: 0, stencil_reference: None, blend_constant: None, bindings: &[], depth: None, second_color: None, additional_colors: &[], resolve: None, viewport: None, scissor: None };
        let frame = self.session.acquire()?;
        let view = frame.view().ok_or(SurfaceError::Outdated)?;
        if view.supports_direct_render() {
            self.target = None;
            if let (Some(secondary),Some(indirect))=(secondary,&self.indirect) { self.device.draw_window_graph_indirect_sequence(view,&[PipelineIndirectDraw { pipeline,request:draw,arguments:indirect },PipelineIndirectDraw { pipeline:secondary,request:draw,arguments:indirect }],clear)?; }
            else if let Some(secondary) = secondary { self.device.draw_window_graph_sequence(view, &[PipelineDraw { pipeline, request: draw }, PipelineDraw { pipeline: secondary, request: draw }], clear)?; }
            else if let Some(indirect) = &self.indirect { self.device.draw_window_graph_indirect(pipeline, view, draw, indirect, clear)?; }
            else { self.device.draw_window_graph(pipeline, view, draw, clear)?; }
        } else {
            if self.target.as_ref().is_none_or(|texture| texture.descriptor().extent() != configuration.extent || texture.descriptor().format() != configuration.format) {
                let descriptor = TextureDescriptor::new(configuration.extent, configuration.format, 1, 1, TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SOURCE).map_err(SurfaceError::Device)?;
                self.target = Some(self.device.create_texture(descriptor).map_err(SurfaceError::Device)?);
            }
            let target = self.target.as_ref().ok_or(SurfaceError::Unavailable)?;
            if let (Some(secondary),Some(indirect))=(secondary,&self.indirect) { self.device.draw_graph_indirect_sequence(target,0,&[PipelineIndirectDraw { pipeline,request:draw,arguments:indirect },PipelineIndirectDraw { pipeline:secondary,request:draw,arguments:indirect }],clear).map_err(SurfaceError::Device)?; }
            else if let Some(secondary) = secondary { self.device.draw_graph_sequence(target, 0, &[PipelineDraw { pipeline, request: draw }, PipelineDraw { pipeline: secondary, request: draw }], clear).map_err(SurfaceError::Device)?; }
            else if let Some(indirect) = &self.indirect { self.device.draw_graph_indirect(pipeline, target, 0, draw, indirect, clear).map_err(SurfaceError::Device)?; }
            else { self.device.draw_graph(pipeline, target, 0, draw, clear).map_err(SurfaceError::Device)?; }
            view.copy_from(target, 0)?;
        }
        frame.present()
    }
}
