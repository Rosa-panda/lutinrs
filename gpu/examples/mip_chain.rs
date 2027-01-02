//! A tiny independent native mip-chain consumer using constant synthetic texels.
use lutinrs_gpu::{Backend, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::native_device::{ColorRegion, ColorUpload, ColorRead, NativeDevice};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os="macos", target_os="ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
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
