//! Ordinary owned native 3D, array and cube resources; no rendering claimed.
use lutinrs_gpu::{Backend, native_device::{NativeDevice, ImageUpload, ImageRead, ImageCopyRegion}, image::{Extent3d, ImageDescriptor, ImageShape, ImageFormat, ImageUsage, ImageViewDescriptor, ImageAspect, ViewDimension, ImageRegion, Origin3d}};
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
        let subset = match dimension {
            ViewDimension::D3 => ImageViewDescriptor { dimension: ViewDimension::D3, aspect: ImageAspect::Color, base_mip: 1, mip_count: 1, base_layer: 0, layer_count: 1 },
            _ => ImageViewDescriptor { dimension: ViewDimension::D2, aspect: ImageAspect::Color, base_mip: 1, mip_count: 1, base_layer: layers - 1, layer_count: 1 },
        };
        let subset_view = device.create_image_view(&image, subset)?;
        assert_eq!(subset_view.descriptor(), subset);
        let layer = layers - 1;
        let size = image.descriptor().subresource_bytes(1, layer)?;
        let mut source: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        device.upload_image(&image, 1, layer, &source)?;
        let region = ImageRegion { mip: 1, base_layer: layer, layer_count: 1, origin: Origin3d { x: 1, y: 0, z: 0 }, extent: Extent3d::new(1,1,1)? };
        let patch = [255,0,0,255];
        device.upload_image_region(&image, region, &patch)?;
        source[4..8].copy_from_slice(&patch);
        let mut patch_read = [0;4];
        device.read_image_region(&image, region, &mut patch_read)?;
        assert_eq!(patch_read, patch);
        let mut output = vec![0; size];
        let copy = device.create_image(image.descriptor())?;
        device.copy_image(&image, 1, layer, &copy, 1, layer)?;
        device.read_image(&copy, 1, layer, &mut output)?;
        assert_eq!(output, source);
        let destination_region = ImageRegion { origin: Origin3d::default(), ..region };
        device.copy_image_region(&image, region, &copy, destination_region)?;
        source[..4].copy_from_slice(&patch);
        device.read_image(&copy, 1, layer, &mut output)?;
        assert_eq!(output, source);
        let layer_bytes = image.descriptor().subresource_bytes(0, 0)?;
        let bytes = [16, 32, 64, 255].repeat(layer_bytes / 4 * layers as usize);
        device.upload_image_layers(&image, 0, 0, layers, &bytes)?;
        let mut batch_read = vec![0; bytes.len()];
        device.read_image_layers(&image, 0, 0, layers, &mut batch_read)?;
        assert_eq!(batch_read, bytes);
        let full_layers = ImageRegion::full(image.descriptor(), 0, 0, layers)?;
        device.copy_image_region(&image, full_layers, &copy, full_layers)?;
        device.read_image_layers(&copy, 0, 0, layers, &mut batch_read)?;
        assert_eq!(batch_read, bytes);
        device.generate_image_mips(&image)?;
        let mut last = vec![0; image.descriptor().subresource_bytes(2, layers - 1)?];
        device.read_image(&image, 2, layers - 1, &mut last)?;
        assert!(last.as_chunks::<4>().0.iter().all(|pixel| *pixel == [16, 32, 64, 255]));
        drop(image);
        assert_eq!(view.image().descriptor().shape(), shape);
    }
    let line = device.create_image(ImageDescriptor::new(ImageShape::D1 { width: 8, layers: 1 }, ImageFormat::Rgba8Unorm, 1, 1,
        ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION | ImageUsage::COPY_SOURCE)?)?;
    let line_copy = device.create_image(line.descriptor())?;
    let bytes = [31u8; 32];
    device.upload_image(&line, 0, 0, &bytes)?;
    device.copy_image(&line, 0, 0, &line_copy, 0, 0)?;
    let mut output = [0; 32];
    device.read_image(&line_copy, 0, 0, &mut output)?;
    assert_eq!(output, bytes);
    if std::env::args().any(|arg| arg == "--bc1") {
        let (width, height) = (7, 5);
        let compressed = device.create_image(ImageDescriptor::new(ImageShape::D2 { width, height, layers: 2 }, ImageFormat::Bc1Unorm, 3, 1,
            ImageUsage::SAMPLED | ImageUsage::COPY_DESTINATION | ImageUsage::COPY_SOURCE)?)?;
        let block_bytes = compressed.descriptor().subresource_bytes(0, 0)?;
        assert_eq!(block_bytes, 32);
        // All-zero BC1 encodes valid black blocks, not external texture data.
        let compressed_bytes = vec![0; block_bytes * 2];
        let small_payload = [0u8; 16];
        let regions = [
            ImageUpload { region: ImageRegion::full(compressed.descriptor(), 0, 0, 2)?, bytes: &compressed_bytes },
            ImageUpload { region: ImageRegion::full(compressed.descriptor(), 1, 0, 2)?, bytes: &small_payload },
            ImageUpload { region: ImageRegion::full(compressed.descriptor(), 2, 0, 2)?, bytes: &small_payload },
        ];
        device.upload_image_regions(&compressed, &regions)?;
        let mut compressed_read = vec![0; compressed_bytes.len()];
        let mut small_first = [0xff; 16]; let mut small_last = [0xff; 16];
        device.read_image_regions(&compressed, &mut [
            ImageRead { region: regions[0].region, output: &mut compressed_read },
            ImageRead { region: regions[1].region, output: &mut small_first },
            ImageRead { region: regions[2].region, output: &mut small_last },
        ])?;
        assert_eq!(compressed_read, compressed_bytes);
        assert_eq!(small_first, small_payload); assert_eq!(small_last, small_payload);
        let compressed_copy = device.create_image(compressed.descriptor())?;
        let copies = regions.map(|upload| ImageCopyRegion { source: upload.region, destination: upload.region });
        device.copy_image_regions(&compressed, &compressed_copy, &copies)?;
        for mip in 1..3 {
            let bytes = compressed.descriptor().subresource_bytes(mip, 0)?;
            assert_eq!(bytes, 8);
            let payload = vec![0; bytes * 2];
            let mut output = vec![0; payload.len()];
            device.read_image_layers(&compressed_copy, mip, 0, 2, &mut output)?;
            assert_eq!(output, payload);
        }
    }
    println!("{backend:?}: owned 1D, 3D, array and cube resources/views and subresource transfer");
    Ok(())
}
