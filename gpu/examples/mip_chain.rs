//! A tiny independent native mip-chain consumer using constant synthetic texels.
use lutinrs_gpu::{Backend, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::native_device::{ColorRegion, ColorUpload, ColorRead, ColorMipReduction, ColorFilterMip, ColorMatrixKernel, ColorResampleFilter, NativeDevice};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os="macos", target_os="ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    if std::env::args().any(|arg|arg=="--filter"){
        let size=Extent2d::new(3,3)?;let format=TextureFormat::Rgba8Unorm;
        let source=device.create_texture(TextureDescriptor::new(size,format,1,1,TextureUsage::SAMPLED|TextureUsage::COPY_DESTINATION)?)?;
        let filtered=device.create_texture(TextureDescriptor::new(size,format,1,1,TextureUsage::SAMPLED|TextureUsage::COPY_SOURCE|TextureUsage::RENDER_ATTACHMENT)?)?;
        let mut input=[0;36];for pixel in input.as_chunks_mut::<4>().0{pixel[3]=255;}input[4*4]=90;
        device.upload_texture(&source,0,&input)?;
        let kernel=ColorMatrixKernel::new(3,3,&[1./9.;9])?;
        let filter=device.create_color_matrix_filter(format,size,&kernel)?;
        device.filter_color_mip(&filter,ColorFilterMip::Texture(&source,0),ColorFilterMip::Texture(&filtered,0))?;
        let mut result=[0;36];device.read_texture(&filtered,0,&mut result)?;
        assert!(result.as_chunks::<4>().0.iter().all(|p|p[0].abs_diff(10)<=1&&p[1]==0&&p[2]==0&&p[3]==255));
        let large=Extent2d::new(6,6)?;
        let destination=device.create_texture(TextureDescriptor::new(large,format,1,1,TextureUsage::COPY_SOURCE|TextureUsage::RENDER_ATTACHMENT)?)?;
        for mode in [ColorResampleFilter::Nearest,ColorResampleFilter::Linear,ColorResampleFilter::CatmullRom]{
            let resampler=device.create_color_resampler(format,size,large,mode)?;
            let src=if mode==ColorResampleFilter::Nearest{&source}else{&filtered};
            device.filter_color_mip(&resampler,ColorFilterMip::Texture(src,0),ColorFilterMip::Texture(&destination,0))?;
            let mut pixels=[0;144];device.read_texture(&destination,0,&mut pixels)?;
            for (i,pixel) in pixels.as_chunks::<4>().0.iter().enumerate(){
                let expected=if mode==ColorResampleFilter::Nearest{if (2..4).contains(&(i%6))&&(2..4).contains(&(i/6)){90}else{0}}else{10};
                assert!(pixel[0].abs_diff(expected)<=1&&pixel[1]==0&&pixel[2]==0&&pixel[3]>=254);
            }
        }
        println!("{backend:?}: native bounded matrix impulse convolution and nearest/linear cubic upscale");return Ok(());
    }
    if std::env::args().any(|arg|arg=="--reduction"){
        let descriptor=TextureDescriptor::new(Extent2d::new(5,3)?,TextureFormat::Rgba8Unorm,3,1,
            TextureUsage::COPY_DESTINATION|TextureUsage::COPY_SOURCE|TextureUsage::RENDER_ATTACHMENT|TextureUsage::SAMPLED)?;
        let input:Vec<_>=(0..3u8).flat_map(|y|(0..5u8).flat_map(move |x|[x*12+y*24,0,0,255])).collect();
        for (mode,mip1,mip2) in [
            (ColorMipReduction::Minimum,[0,24],0),
            (ColorMipReduction::Maximum,[60,96],96),
            (ColorMipReduction::Average,[30,60],45),
        ]{
            let texture=device.create_texture(descriptor)?;
            device.upload_texture(&texture,0,&input)?;
            device.reduce_color_texture_mips(&texture,mode)?;
            let mut middle=[0;8];let mut last=[0;4];
            device.read_texture(&texture,1,&mut middle)?;device.read_texture(&texture,2,&mut last)?;
            // Exact integer means; allow one 8-bit LSB of native quantization.
            assert!(middle[0].abs_diff(mip1[0])<=1&&middle[4].abs_diff(mip1[1])<=1);
            assert!(last[0].abs_diff(mip2)<=1);
            assert_eq!([middle[1],middle[2],middle[3],middle[5],middle[6],middle[7]],[0,0,255,0,0,255]);
        }
        let normal=device.create_texture(TextureDescriptor::new(Extent2d::new(2,2)?,TextureFormat::Rgba8Unorm,2,1,descriptor.usage())?)?;
        let input=[255,128,128,255, 0,127,127,255, 255,128,128,255, 0,127,127,255];
        device.upload_texture(&normal,0,&input)?;device.reduce_color_texture_mips(&normal,ColorMipReduction::NormalMapRgb)?;
        let mut value=[0;4];device.read_texture(&normal,1,&mut value)?;
        assert!(value[0].abs_diff(128)<=1&&value[1].abs_diff(128)<=1&&value[2]>=254&&value[3]==255);
        println!("{backend:?}: odd-edge min/max/box reduction and cancelled normal fallback");return Ok(());
    }
    let texture = device.create_texture(TextureDescriptor::new(Extent2d::new(8, 8)?, TextureFormat::Rgba8Unorm,
        4, 1, TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION | TextureUsage::SAMPLED)?)?;
    if std::env::args().any(|arg| arg == "--upload-batch") {
        let data = [[1,2,3,255].repeat(64), [4,5,6,255].repeat(16), [7,8,9,255].repeat(4), vec![32,64,128,255]];
        let mut uploads = Vec::new();
        for (mip, bytes) in data.iter().enumerate() {
            let side = 8 >> mip;
            uploads.push(ColorUpload { region: ColorRegion { mip: mip as u32, x: 0, y: 0, extent: Extent2d::new(side,side)? }, bytes });
        }
        device.upload_texture_regions(&texture, &uploads)?;
        let mut outputs: Vec<Vec<u8>> = data.iter().map(|bytes| vec![0; bytes.len()]).collect();
        let mut reads: Vec<_> = outputs.iter_mut().zip(&uploads).map(|(output, upload)| ColorRead { region: upload.region, output }).collect();
        device.read_texture_regions(&texture, &mut reads)?;
        drop(reads);
        assert_eq!(outputs.as_slice(), data.as_slice());
    } else {
        device.upload_texture(&texture, 0, &[32, 64, 128, 255].repeat(64))?;
        device.generate_mips(&texture)?;
    }
    let one = Extent2d::new(1, 1)?;
    let copy = device.create_texture(TextureDescriptor::new(one, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::COPY_SOURCE | TextureUsage::COPY_DESTINATION)?)?;
    device.copy_texture(&texture, ColorRegion { mip: 3, x: 0, y: 0, extent: one },
        &copy, ColorRegion { mip: 0, x: 0, y: 0, extent: one })?;
    let mut pixel = [0; 4];
    device.read_texture(&copy, 0, &mut pixel)?;
    assert_eq!(pixel, [32, 64, 128, 255]);
    println!("{backend:?}: native 8x8 to 1x1 mip chain");
    Ok(())
}
