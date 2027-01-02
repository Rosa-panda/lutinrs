//! Local owned ordinary signed-normalized render target, 8 or 16 bits.
use lutinrs_gpu::{Backend,BufferDescriptor,BufferUsage,Extent2d,TextureDescriptor,TextureFormat,TextureUsage};
use lutinrs_gpu::api::{ColorTargetState,CullMode,DrawRange,FrontFace,PrimitiveTopology,VertexAttribute,VertexBufferLayout,VertexFormat,VertexStepMode};
use lutinrs_gpu::native_device::{DrawRequest,NativeDevice,VertexBufferBinding};
use lutinrs_gpu::render_plan::GraphRenderDescriptor;
use lutinrs_gpu::shader::{Float4,Graph};
fn main()->Result<(),Box<dyn std::error::Error>>{
    let backend=if cfg!(any(target_os="macos",target_os="ios")){Backend::Metal}else{Backend::Vulkan};
    let device=NativeDevice::open(backend)?;
    let wide=std::env::args().any(|arg|arg=="--16");
    let format=if wide {TextureFormat::Rgba16Snorm}else{TextureFormat::Rgba8Snorm};
    let target=device.create_texture(TextureDescriptor::new(Extent2d::new(8,8)?,format,1,1,TextureUsage::RENDER_ATTACHMENT|TextureUsage::COPY_SOURCE)?)?;
    let mut vertex=Graph::new()?;let pos=vertex.input::<Float4>(0)?;let vertex=vertex.vertex(pos,&[])?;
    let mut fragment=Graph::new()?;let color=fragment.constant::<Float4>(&[-0.5,0.5,1.0,1.0])?;let fragment=fragment.fragment(color)?;
    let attrs=[VertexAttribute {location:0,offset:0,format:VertexFormat::Float32x4}];
    let layouts=[VertexBufferLayout {stride:16,step:VertexStepMode::Vertex,attributes:&attrs}];
    let pipeline=device.create_graph_pipeline(GraphRenderDescriptor {vertex:&vertex,fragment:&fragment,vertex_buffers:&layouts,color:ColorTargetState {format,blend:None,write_mask:0xf},second_color:None,additional_colors:&[],blend_constant:[0.0;4],alpha_to_coverage:false,depth:None,depth_bias:None,stencil:None,samples:1,preserve_color:false,preserve_depth:false,topology:PrimitiveTopology::TriangleList,front_face:FrontFace::CounterClockwise,cull:CullMode::None})?;
    let values=[-0.75f32,-0.75,0.0,1.0,0.75,-0.75,0.0,1.0,0.0,0.75,0.0,1.0];
    let bytes:Vec<u8>=values.into_iter().flat_map(f32::to_ne_bytes).collect();
    let vertices=device.create_buffer(BufferDescriptor::new(bytes.len() as u64,BufferUsage::VERTEX|BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&vertices,0,&bytes)?;
    let buffers=[VertexBufferBinding {buffer:&vertices,offset:0}];
    device.draw_graph(&pipeline,&target,0,DrawRequest {vertex_buffers:&buffers,index:None,range:DrawRange {first:0,count:3},instances:DrawRange {first:0,count:1},base_vertex:0,stencil_reference:None,blend_constant:None,bindings:&[],depth:None,second_color:None,additional_colors:&[],resolve:None,viewport:None,scissor:None},[0.0;4])?;
    let mut pixels=vec![0;64*format.bytes_per_texel() as usize];device.read_texture(&target,0,&mut pixels)?;
    let mut count=0;
    for pixel in pixels.chunks_exact(format.bytes_per_texel() as usize) {
        if pixel.iter().all(|value|*value==0){continue;}
        if wide {
            let p:Vec<_>=pixel.as_chunks::<2>().0.iter().map(|word|i16::from_ne_bytes(*word)).collect();
            assert!(p[0].abs_diff(-16384)<=1&&p[1].abs_diff(16384)<=1&&p[2]==32767&&p[3]==32767);
        } else {
            let p=[pixel[0] as i8,pixel[1] as i8,pixel[2] as i8,pixel[3] as i8];
            assert!(p[0].abs_diff(-64)<=1&&p[1].abs_diff(64)<=1&&p[2]==127&&p[3]==127);
        }
        count+=1;
    }
    assert_eq!(count,18);
    println!("{backend:?}: 18 pixels in signed-normalized target {format:?}");
    Ok(())
}
