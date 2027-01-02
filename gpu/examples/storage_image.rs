//! Local graphics consumer: premultiply a tiny caller-owned RGBA8 image.
use lutinrs_gpu::{Backend, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::native_device::{NativeDevice,NativeImageComputePass};
use lutinrs_gpu::shader::{Float,Float3,Float4,Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    if std::env::args().any(|arg|arg=="--array") {
        use lutinrs_gpu::image::{ImageDescriptor,ImageShape,ImageFormat,ImageUsage};
        use lutinrs_gpu::native_device::{NativeMixedImageComputePass,NativeImageComputeTarget as Target};
        let extent=Extent2d::new(9,7)?;let format=TextureFormat::Rgba8Unorm;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let array=device.create_image(ImageDescriptor::new(ImageShape::D2{width:9,height:7,layers:2},ImageFormat::Rgba8Unorm,1,1,ImageUsage::STORAGE|ImageUsage::COPY_SOURCE)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&[64,128,192,255].repeat(63))?;
        let mut graph=Graph::new()?;let value=graph.input::<Float4>(0)?;let factor=graph.constant::<Float4>(&[1.,0.,1.,1.])?;let output=graph.mul(value,factor)?;
        let pipeline=device.create_image_compute_pipeline(&graph.compute_image_map(output)?)?;
        let mut copy=Graph::new()?;let value=copy.input::<Float4>(0)?;
        let copy=device.create_image_compute_pipeline(&copy.compute_image_map(value)?)?;
        device.execute_mixed_image_compute_passes(&[
            NativeMixedImageComputePass{pipeline:&pipeline,source:Target::Texture(&source,0),second:None,destination:Target::Shaped(&array,0,0),mapping:None},
            NativeMixedImageComputePass{pipeline:&copy,source:Target::Shaped(&array,0,0),second:None,destination:Target::Shaped(&array,0,1),mapping:None},
            NativeMixedImageComputePass{pipeline:&copy,source:Target::Shaped(&array,0,1),second:None,destination:Target::Texture(&destination,0),mapping:None},
        ])?;
        let mut array_pixels=[0;63*4];let mut pixels=[0;63*4];
        device.read_image(&array,0,1,&mut array_pixels)?;device.read_texture(&destination,0,&mut pixels)?;
        assert_eq!(array_pixels,pixels);assert!(pixels.as_chunks::<4>().0.iter().all(|p|*p==[64,0,192,255]));
        println!("{backend:?}: ordinary texture → layer 0 → layer 1 → ordinary texture");return Ok(());
    }
    if std::env::args().any(|arg|arg=="--rect") {
        use lutinrs_gpu::native_device::{ImageComputeRect,NativeImageRegionComputePass};
        let extent=Extent2d::new(9,7)?;let format=TextureFormat::Rgba8Unorm;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let dest=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&[64,128,192,255].repeat(63))?;device.upload_texture(&dest,0,&[10,20,30,255].repeat(63))?;
        let mut graph=Graph::new()?;let value=graph.input::<Float4>(0)?;let factor=graph.constant::<Float4>(&[1.0,0.0,0.0,1.0])?;let output=graph.mul(value,factor)?;
        let pipeline=device.create_image_compute_pipeline(&graph.compute_image_map(output)?)?;
        device.execute_image_compute_regions(&[NativeImageRegionComputePass{pass:NativeImageComputePass{pipeline:&pipeline,source:(&source,0),second:None,destination:(&dest,0)},rect:ImageComputeRect{x:2,y:1,extent:Extent2d::new(3,4)?}}])?;
        let mut pixels=[0;63*4];device.read_texture(&dest,0,&mut pixels)?;
        for (i,pixel) in pixels.as_chunks::<4>().0.iter().enumerate(){let expected=if (2..5).contains(&(i%9))&&(1..5).contains(&(i/9)){[64,0,0,255]}else{[10,20,30,255]};assert_eq!(*pixel,expected);}
        println!("{backend:?}: dirty rectangle preserves surrounding initialized pixels");return Ok(());
    }
    if std::env::args().any(|arg|arg=="--packed") {
        let extent=Extent2d::new(9,7)?;let source_format=TextureFormat::Rgba32Float;let packed_format=TextureFormat::Rg11b10Float;
        let source=device.create_texture(TextureDescriptor::new(extent,source_format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let packed=device.create_texture(TextureDescriptor::new(extent,packed_format,1,1,TextureUsage::STORAGE)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,source_format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        let source_value=[1.0f32,2.0,0.5,0.25];let input:Vec<_>=source_value.repeat(63).into_iter().flat_map(f32::to_ne_bytes).collect();
        device.upload_texture(&source,0,&input)?;
        let mut encode=Graph::new()?;let value=encode.input::<Float4>(0)?;let rgb=encode.xyz(value)?;
        let encode=device.create_image_compute_pipeline(&encode.compute_image_channel_map(rgb,source_format,packed_format)?)?;
        let mut decode=Graph::new()?;let rgb=decode.input::<Float3>(0)?;let alpha=decode.constant::<Float>(&[1.0])?;let value=decode.rgba(rgb,alpha)?;
        let decode=device.create_image_compute_pipeline(&decode.compute_image_channel_map(value,packed_format,source_format)?)?;
        device.execute_image_compute_passes(&[
            NativeImageComputePass{pipeline:&encode,source:(&source,0),second:None,destination:(&packed,0)},
            NativeImageComputePass{pipeline:&decode,source:(&packed,0),second:None,destination:(&destination,0)},
        ])?;
        let mut output=vec![0;input.len()];device.read_texture(&destination,0,&mut output)?;
        let expected=[1.0f32,2.0,0.5,1.0];
        assert!(output.as_chunks::<16>().0.iter().all(|pixel|pixel.as_chunks::<4>().0.iter().map(|word|f32::from_ne_bytes(*word)).zip(expected).all(|(actual,wanted)|(actual-wanted).abs()<1e-6)));
        println!("{backend:?}: exact packed R11G11B10 ordinary HDR round-trip");return Ok(());
    }
    if std::env::args().any(|arg|arg=="--channels") {
        let extent=Extent2d::new(9,7)?;let color_format=TextureFormat::Rgba8Unorm;let mask_format=TextureFormat::R8Unorm;
        let source=device.create_texture(TextureDescriptor::new(extent,color_format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let mask=device.create_texture(TextureDescriptor::new(extent,mask_format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let dest=device.create_texture(TextureDescriptor::new(extent,color_format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&[64,128,192,255].repeat(63))?;
        device.upload_texture(&mask,0,&[100u8;63])?;
        let mut graph=Graph::new()?;let color=graph.input::<Float4>(0)?;let opacity=graph.input::<Float>(1)?;let rgb=graph.xyz(color)?;let output=graph.rgba(rgb,opacity)?;
        let shader=graph.compute_image_channel_zip(output,[color_format,mask_format],color_format)?;
        device.dispatch_image_compute_zip(&shader,[&source,&mask],&dest)?;
        let mut bytes=[0u8;63*4];device.read_texture(&dest,0,&mut bytes)?;
        assert!(bytes.as_chunks::<4>().0.iter().all(|pixel|pixel.iter().zip([64,128,192,100]).all(|(a,b)|a.abs_diff(b)<=1)));
        println!("{backend:?}: independent scalar mask and RGBA material channels");
        return Ok(());
    }
    if std::env::args().any(|arg|arg=="--scalar") {
        let extent=Extent2d::new(9,7)?;let format=TextureFormat::R32Float;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let mask=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let dest=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&3.0f32.to_ne_bytes().repeat(63))?;
        device.upload_texture(&mask,0,&(-0.5f32).to_ne_bytes().repeat(63))?;
        let mut graph=Graph::new()?;let first=graph.input::<Float>(0)?;let second=graph.input::<Float>(1)?;let output=graph.mul(first,second)?;
        let shader=graph.compute_scalar_image_zip_map(output)?;
        device.dispatch_image_compute_zip(&shader,[&source,&mask],&dest)?;
        let mut bytes=[0u8;63*4];device.read_texture(&dest,0,&mut bytes)?;
        assert!(bytes.as_chunks::<4>().0.iter().all(|word|f32::from_ne_bytes(*word)==-1.5));
        println!("{backend:?}: scalar R32Float graphics map");
        return Ok(());
    }
    if std::env::args().any(|arg|arg=="--snorm") {
        let extent=Extent2d::new(9,7)?;let format=TextureFormat::Rgba8Snorm;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&[(-64i8) as u8,64,127,127].repeat(63))?;
        let mut graph=Graph::new()?;let input=graph.input::<Float4>(0)?;
        let factor=graph.constant::<Float4>(&[2.0,0.5,2.0,1.0])?;
        let output=graph.mul(input,factor)?;let shader=graph.compute_image_map_with_format(output,format)?;
        device.dispatch_image_compute(&shader,&source,&destination)?;
        let mut pixels=[0u8;63*4];device.read_texture(&destination,0,&mut pixels)?;
        assert!(pixels.as_chunks::<4>().0.iter().all(|pixel|pixel[0] as i8<=-127&&pixel[1].abs_diff(32)<=1&&pixel[2]==127&&pixel[3]==127));
        println!("{backend:?}: signed normalized storage graph preserves negative color components");
        return Ok(());
    }
    if std::env::args().any(|arg|arg=="--srgb") {
        let extent=Extent2d::new(9,7)?;let format=TextureFormat::Rgba32Float;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let linear=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        let data=[0.5f32,0.02,-0.5,0.7];let input:Vec<u8>=data.repeat(63).into_iter().flat_map(f32::to_ne_bytes).collect();
        device.upload_texture(&source,0,&input)?;
        let mut decode=Graph::new()?;let value=decode.input::<Float4>(0)?;let rgb=decode.xyz(value)?;let alpha=decode.extract(value,3)?;let rgb=decode.srgb_decode_rgb(rgb)?;let value=decode.rgba(rgb,alpha)?;
        let decode=device.create_image_compute_pipeline(&decode.compute_image_map_with_format(value,format)?)?;
        let mut encode=Graph::new()?;let value=encode.input::<Float4>(0)?;let rgb=encode.xyz(value)?;let alpha=encode.extract(value,3)?;let rgb=encode.srgb_encode_rgb(rgb)?;let value=encode.rgba(rgb,alpha)?;
        let encode=device.create_image_compute_pipeline(&encode.compute_image_map_with_format(value,format)?)?;
        device.execute_image_compute_passes(&[
            NativeImageComputePass {pipeline:&decode,source:(&source,0),second:None,destination:(&linear,0)},
            NativeImageComputePass {pipeline:&encode,source:(&linear,0),second:None,destination:(&destination,0)},
        ])?;
        let mut output=vec![0;input.len()];
        device.read_texture(&linear,0,&mut output)?;
        let expected=[0.21404114f32,0.0015479876,-0.21404114,0.7];
        assert!(output.as_chunks::<16>().0.iter().all(|pixel|pixel.as_chunks::<4>().0.iter().map(|word|f32::from_ne_bytes(*word)).zip(expected).all(|(got,wanted)|(got-wanted).abs()<1e-5)));
        device.read_texture(&destination,0,&mut output)?;
        assert!(output.as_chunks::<16>().0.iter().all(|pixel|pixel.as_chunks::<4>().0.iter().map(|word|f32::from_ne_bytes(*word)).zip(data).all(|(got,wanted)|(got-wanted).abs()<1e-5)));
        println!("{backend:?}: explicit extended sRGB decode/encode with untouched alpha");
        return Ok(());
    }
    if std::env::args().any(|arg|arg=="--components") {
        let extent=Extent2d::new(9,7)?;let format=TextureFormat::Rgba8Unorm;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&[32,200,64,255].repeat(63))?;
        let mut graph=Graph::new()?;let input=graph.input::<Float4>(0)?;
        let threshold=graph.constant::<Float4>(&[0.5;4])?;
        let one=graph.constant::<Float4>(&[1.0;4])?;let zero=graph.constant::<Float4>(&[0.0;4])?;
        let result=graph.select_components(lutinrs_gpu::shader::ScalarComparison::Greater,input,threshold,one,zero)?;
        let shader=graph.compute_image_map(result)?;
        device.dispatch_image_compute(&shader,&source,&destination)?;
        let mut output=[0u8;63*4];device.read_texture(&destination,0,&mut output)?;
        assert!(output.as_chunks::<4>().0.iter().all(|pixel| *pixel==[0,255,0,255]));
        println!("{backend:?}: individually selected RGBA channels");
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--sequence") {
        let extent=Extent2d::new(9,7)?;
        let format=TextureFormat::Rgba8Unorm;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let middle=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE)?)?;
        let output=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        device.upload_texture(&source,0,&[64,128,192,255].repeat(63))?;
        let mut first=Graph::new()?;let input=first.input::<Float4>(0)?;let scale=first.constant::<Float4>(&[0.5,0.5,0.5,1.0])?;let value=first.mul(input,scale)?;
        let pipeline=device.create_image_compute_pipeline(&first.compute_image_map(value)?)?;
        device.execute_image_compute_passes(&[
            NativeImageComputePass { pipeline:&pipeline,source:(&source,0),second:None,destination:(&middle,0) },
            NativeImageComputePass { pipeline:&pipeline,source:(&middle,0),second:None,destination:(&output,0) },
        ])?;
        let mut pixels=[0u8;63*4];
        device.read_texture(&output,0,&mut pixels)?;
        assert!(pixels.as_chunks::<4>().0.iter().all(|p|p[0].abs_diff(16)<=1&&p[1].abs_diff(32)<=1&&p[2].abs_diff(48)<=1&&p[3]==255));
        println!("{backend:?}: dependent two-pass storage map in one native submission");
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--mip") {
        let extent=Extent2d::new(18,14)?;
        let source=device.create_texture(TextureDescriptor::new(extent,TextureFormat::Rgba8Unorm,2,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,TextureFormat::Rgba8Unorm,2,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION|TextureUsage::COPY_SOURCE)?)?;
        let pixels=[64u8,128,255,255].repeat(63);
        let base=[19u8,23,29,255].repeat(18*14);
        device.upload_texture(&source,1,&pixels)?;
        device.upload_texture(&destination,0,&base)?;
        let mut graph=Graph::new()?;
        let input=graph.input::<Float4>(0)?;
        let pipeline=device.create_image_compute_pipeline(&graph.compute_image_map(input)?)?;
        device.dispatch_image_compute_pipeline_level(&pipeline,(&source,1),(&destination,1))?;
        let mut output=vec![0;pixels.len()];
        device.read_texture(&destination,1,&mut output)?;
        assert_eq!(output,pixels);
        let mut base_output=vec![0;base.len()];
        device.read_texture(&destination,0,&mut base_output)?;
        assert_eq!(base_output,base);
        println!("{backend:?}: selected mip storage map preserved other level");
        return Ok(());
    }
    if std::env::args().any(|arg| arg == "--hdr") {
        let extent=Extent2d::new(9,7)?;
        let format=TextureFormat::Rgba32Float;
        let source=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        let destination=device.create_texture(TextureDescriptor::new(extent,format,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        let pixels:Vec<u8>=[4.0f32,-2.0,1.5,0.5].repeat(63).into_iter().flat_map(f32::to_ne_bytes).collect();
        device.upload_texture(&source,0,&pixels)?;
        let mut graph=Graph::new()?;
        let input=graph.input::<Float4>(0)?;
        let factor=graph.constant::<Float4>(&[2.0,2.0,2.0,2.0])?;
        let result=graph.mul(input,factor)?;
        let shader=graph.compute_image_map_with_format(result,format)?;
        device.dispatch_image_compute(&shader,&source,&destination)?;
        let mut output=vec![0;pixels.len()];
        device.read_texture(&destination,0,&mut output)?;
        let expected:Vec<_>=[8.0f32,-4.0,3.0,1.0].into_iter().flat_map(f32::to_ne_bytes).collect();
        assert!(output.as_chunks::<16>().0.iter().all(|pixel| pixel.as_slice()==expected.as_slice()));
        let ldr=device.create_texture(TextureDescriptor::new(extent,TextureFormat::Rgba8Unorm,1,1,TextureUsage::STORAGE|TextureUsage::COPY_SOURCE)?)?;
        let tonemap=graph.compute_image_map_convert(result,format,TextureFormat::Rgba8Unorm)?;
        device.dispatch_image_compute(&tonemap,&source,&ldr)?;
        let mut ldr_output=vec![0;63*4];
        device.read_texture(&ldr,0,&mut ldr_output)?;
        assert!(ldr_output.as_chunks::<4>().0.iter().all(|pixel| *pixel==[255,0,255,255]));
        let mask=device.create_texture(TextureDescriptor::new(extent,TextureFormat::Rgba8Unorm,1,1,TextureUsage::STORAGE|TextureUsage::COPY_DESTINATION)?)?;
        device.upload_texture(&mask,0,&[255,0,255,255].repeat(63))?;
        let mut mixed=Graph::new()?;
        let first=mixed.input::<Float4>(0)?;let second=mixed.input::<Float4>(1)?;
        let multiplied=mixed.mul(first,second)?;
        let shader=mixed.compute_image_zip_map_formats(multiplied,[format,TextureFormat::Rgba8Unorm],format)?;
        device.dispatch_image_compute_zip(&shader,[&source,&mask],&destination)?;
        device.read_texture(&destination,0,&mut output)?;
        assert!(output.as_chunks::<16>().0.iter().all(|pixel| pixel.as_chunks::<4>().0.iter().map(|word|f32::from_ne_bytes(*word)).eq([4.0f32,0.0,1.5,0.5])));
        println!("{backend:?}: HDR RGB data, explicit conversion and mixed-format mask");
        return Ok(());
    }
    // Not a multiple of 8 in either direction: the shader must guard edge threads.
    let extent = Extent2d::new(9, 7)?;
    let source = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm,
        1, 1, TextureUsage::STORAGE | TextureUsage::COPY_DESTINATION)?)?;
    let destination = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm,
        1, 1, TextureUsage::STORAGE | TextureUsage::COPY_SOURCE)?)?;
    let rgba = [128u8, 64, 32, 128].repeat(63);
    device.upload_texture(&source, 0, &rgba)?;
    let mut graph = Graph::new()?;
    let input = graph.input::<Float4>(0)?;
    let rgb = graph.xyz(input)?;
    let alpha = graph.extract(input, 3)?;
    let rgb = graph.scale(rgb, alpha)?;
    let premultiplied = graph.rgba(rgb, alpha)?;
    let shader = graph.compute_image_map(premultiplied)?;
    let pipeline = device.create_image_compute_pipeline(&shader)?;
    device.dispatch_image_compute_pipeline(&pipeline, &source, &destination)?;
    let mut output = vec![0; rgba.len()];
    device.read_texture(&destination, 0, &mut output)?;
    assert!(output.as_chunks::<4>().0.iter().all(|pixel|
        pixel[0].abs_diff(64) <= 1 && pixel[1].abs_diff(32) <= 1 && pixel[2].abs_diff(16) <= 1 && pixel[3] == 128));
    if std::env::args().any(|arg| arg == "--zip") {
        let mask = device.create_texture(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm,
            1, 1, TextureUsage::STORAGE | TextureUsage::COPY_DESTINATION)?)?;
        device.upload_texture(&mask, 0, &[255, 128, 0, 255].repeat(63))?;
        let mut graph = Graph::new()?;
        let color = graph.input::<Float4>(0)?; let mask_color = graph.input::<Float4>(1)?;
        let combined = graph.mul(color, mask_color)?;
        let shader = graph.compute_image_zip_map(combined)?;
        let pipeline = device.create_image_compute_pipeline(&shader)?;
        device.dispatch_image_compute_pipeline_zip(&pipeline, [&source, &mask], &destination)?;
        device.read_texture(&destination, 0, &mut output)?;
        assert!(output.as_chunks::<4>().0.iter().all(|pixel| pixel[0] == 128 && pixel[1].abs_diff(32) <= 1 && pixel[2] == 0 && pixel[3] == 128));
    }
    println!("{backend:?}: premultiplied 63 owned RGBA8 texels");
    Ok(())
}
