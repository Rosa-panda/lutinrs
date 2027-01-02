//! Ordinary owned native 3D, array and cube resources; no rendering claimed.
use lutinrs_gpu::{Backend, native_device::NativeDevice, image::{Extent3d, ImageDescriptor, ImageShape, ImageFormat, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension}};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = if cfg!(any(target_os="macos", target_os="ios")) { Backend::Metal } else { Backend::Vulkan };
    let device = NativeDevice::open(backend)?;
    for (shape, dimension, layers) in [
        (ImageShape::D3(Extent3d::new(8, 4, 4)?), ViewDimension::D3, 1),
        (ImageShape::D2 { width: 8, height: 8, layers: 3 }, ViewDimension::D2Array, 3),
        (ImageShape::Cube { size: 8, cubes: 1 }, ViewDimension::Cube, 6),
    ] {
        let image = device.create_image(ImageDescriptor::new(shape, ImageFormat::Rgba8Unorm, 3, 1,
            ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION | ImageUsage::COPY_SOURCE)?)?;
        let view = device.create_image_view(&image, ImageViewDescriptor {
            dimension, aspect: ImageAspect::Color, base_mip: 0, mip_count: 3, base_layer: 0, layer_count: layers,
        })?;
        let layer = layers - 1;
        let size = image.descriptor().subresource_bytes(1, layer)?;
        let source: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        device.upload_image(&image, 1, layer, &source)?;
        let mut output = vec![0; size];
        device.read_image(&image, 1, layer, &mut output)?;
        assert_eq!(output, source);
        drop(image);
        assert_eq!(view.image().descriptor().shape(), shape);
    }
    println!("{backend:?}: owned 3D, array and cube resources/views and subresource transfer");
    Ok(())
}
