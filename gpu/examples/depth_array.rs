//! Local public-API consumer: two ordinary depth maps copied to an array,
//! then a bounded dynamically selected layer sampled by the fragment graph.
use lutinrs_gpu::{Backend,BufferDescriptor,BufferUsage,Extent2d,TextureDescriptor,TextureFormat,TextureUsage};
use lutinrs_gpu::api::{ColorTargetState,CompareFunction,DepthState,CullMode,DrawRange,FilterMode,FrontFace,PrimitiveTopology,SamplerDescriptor,VertexAttribute,VertexBufferLayout,VertexFormat,VertexStepMode};
use lutinrs_gpu::image::{ImageAspect,ImageDescriptor,ImageFormat,ImageShape,ImageUsage,ImageViewDescriptor,ViewDimension};
use lutinrs_gpu::native_device::{DepthTarget,DrawRequest,GraphBinding,GraphBindingResource,NativeDevice,TextureImageCopy,TextureImageCopyDirection,VertexBufferBinding};
use lutinrs_gpu::render_plan::{GraphDepthDescriptor,GraphRenderDescriptor};
use lutinrs_gpu::shader::{Float,Float2,Float4,Graph};

fn main()->Result<(),Box<dyn std::error::Error>>{
    let backend=if cfg!(any(target_os="macos",target_os="ios")){Backend::Metal}else{Backend::Vulkan};
    let device=NativeDevice::open(backend)?;
    let extent=Extent2d::new(8,8)?;
    let direct=std::env::args().any(|arg|arg=="--direct");
    let array_usage=if direct{ImageUsage::SAMPLED|ImageUsage::DEPTH_STENCIL_ATTACHMENT}else{ImageUsage::SAMPLED|ImageUsage::COPY_DESTINATION};
    let array=device.create_image(ImageDescriptor::new(ImageShape::D2{width:8,height:8,layers:2},ImageFormat::Depth32Float,1,1,array_usage)?)?;
    if !direct{
        let depth_desc=TextureDescriptor::new(extent,TextureFormat::Depth32Float,1,1,TextureUsage::RENDER_ATTACHMENT|TextureUsage::COPY_SOURCE)?;
        let first=device.create_texture(depth_desc)?;let second=device.create_texture(depth_desc)?;
        device.clear_depth_textures(&[DepthTarget{texture:&first,mip:0,clear:0.2,stencil_clear:0},DepthTarget{texture:&second,mip:0,clear:0.8,stencil_clear:0}])?;
        device.copy_depth_texture_image_batch(&[
            TextureImageCopy{texture:&first,texture_mip:0,image:&array,image_mip:0,layer:0,direction:TextureImageCopyDirection::TextureToImage},
            TextureImageCopy{texture:&second,texture_mip:0,image:&array,image_mip:0,layer:1,direction:TextureImageCopyDirection::TextureToImage},
        ])?;
    }
    let view=device.create_image_view(&array,ImageViewDescriptor{dimension:ViewDimension::D2Array,aspect:ImageAspect::Depth,base_mip:0,mip_count:1,base_layer:0,layer_count:2})?;
    let sampler=device.create_sampler(SamplerDescriptor{min_filter:FilterMode::Nearest,mag_filter:FilterMode::Nearest,mip_filter:FilterMode::Nearest,..SamplerDescriptor::default()})?;
    let bindings=[GraphBinding{binding:0,resource:GraphBindingResource::ShapedTexture(&view)},GraphBinding{binding:1,resource:GraphBindingResource::Sampler(&sampler)}];
    let mut vertex=Graph::new()?;let position=vertex.input::<Float4>(0)?;let vertex=vertex.vertex(position,&[])?;
    let vertices=[-1.0f32,-1.0,0.0,1.0,3.0,-1.0,0.0,1.0,-1.0,3.0,0.0,1.0];
    let bytes:Vec<_>=vertices.into_iter().flat_map(f32::to_ne_bytes).collect();
    let vb=device.create_buffer(BufferDescriptor::new(bytes.len() as u64,BufferUsage::VERTEX|BufferUsage::COPY_DESTINATION)?)?;
    device.write_buffer(&vb,0,&bytes)?;
    let attrs=[VertexAttribute{location:0,offset:0,format:VertexFormat::Float32x4}];
    let layouts=[VertexBufferLayout{stride:16,step:VertexStepMode::Vertex,attributes:&attrs}];
    let vertex_buffers=[VertexBufferBinding{buffer:&vb,offset:0}];
    if direct{
        let request=DrawRequest{vertex_buffers:&vertex_buffers,index:None,range:DrawRange{first:0,count:3},instances:DrawRange{first:0,count:1},base_vertex:0,stencil_reference:None,blend_constant:None,bindings:&[],depth:None,second_color:None,additional_colors:&[],resolve:None,viewport:None,scissor:None};
        let descriptor=GraphDepthDescriptor{vertex:&vertex,vertex_buffers:&layouts,depth:DepthState{format:TextureFormat::Depth32Float,write:true,compare:CompareFunction::Less},depth_bias:None,stencil:None,preserve_depth:false,topology:PrimitiveTopology::TriangleList,cull:CullMode::None,front_face:FrontFace::CounterClockwise};
        for (layer,value) in [(0,0.2f32),(1,0.8)]{
            let mut graph=Graph::new()?;let value=graph.constant::<Float>(&[value])?;let fragment=graph.depth_output(value,None)?;
            let pipeline=device.create_depth_output_graph_pipeline(descriptor,&fragment)?;
            device.draw_depth_graph_image_layer(&pipeline,&array,0,layer,request,&[],1.0)?;
        }
    }
    let target=device.create_texture(TextureDescriptor::new(extent,TextureFormat::Rgba8Unorm,1,1,TextureUsage::RENDER_ATTACHMENT|TextureUsage::COPY_SOURCE)?)?;
    for (layer,expected) in [(0.0f32,51u8),(1.0,204)]{
        let mut fragment=Graph::new()?;let depth=fragment.depth_texture2d_array(0)?;let sampler=fragment.sampler(1)?;let uv=fragment.constant::<Float2>(&[0.5,0.5])?;let layer=fragment.constant::<Float>(&[layer])?;
        let sampled=fragment.sample_depth_array_value_dynamic(depth,sampler,uv,layer,2,true)?;let alpha=fragment.constant::<Float>(&[1.0])?;let output=fragment.vec4(sampled,sampled,sampled,alpha)?;let fragment=fragment.fragment(output)?;
        let pipeline=device.create_graph_pipeline(GraphRenderDescriptor{vertex:&vertex,fragment:&fragment,vertex_buffers:&layouts,color:ColorTargetState{format:TextureFormat::Rgba8Unorm,blend:None,write_mask:0xf},second_color:None,additional_colors:&[],blend_constant:[0.0;4],alpha_to_coverage:false,depth:None,depth_bias:None,stencil:None,samples:1,preserve_color:false,preserve_depth:false,topology:PrimitiveTopology::TriangleList,cull:CullMode::None,front_face:FrontFace::CounterClockwise})?;
        let request=DrawRequest{vertex_buffers:&vertex_buffers,index:None,range:DrawRange{first:0,count:3},instances:DrawRange{first:0,count:1},base_vertex:0,stencil_reference:None,blend_constant:None,bindings:&bindings,depth:None,second_color:None,additional_colors:&[],resolve:None,viewport:None,scissor:None};
        device.draw_graph(&pipeline,&target,0,request,[0.0,0.0,0.0,1.0])?;
        let mut pixels=[0u8;256];device.read_texture(&target,0,&mut pixels)?;
        assert!(pixels.as_chunks::<4>().0.iter().all(|pixel|pixel[0].abs_diff(expected)<=1&&pixel[1].abs_diff(expected)<=1&&pixel[2].abs_diff(expected)<=1&&pixel[3]==255));
    }
    println!("{backend:?}: rendered depth layers sampled through bounded depth array");
    Ok(())
}
