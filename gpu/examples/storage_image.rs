//! Local graphics consumer: premultiply a tiny caller-owned RGBA8 image.
use lutinrs_gpu::{Backend, Extent2d, TextureDescriptor, TextureFormat, TextureUsage};
use lutinrs_gpu::native_device::NativeDevice;
use lutinrs_gpu::shader::{Float4, Graph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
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
