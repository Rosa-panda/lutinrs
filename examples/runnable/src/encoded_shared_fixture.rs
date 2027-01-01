//! Integrated native codec and private descriptor-lifetime smoke fixture.
use core::num::NonZeroI32;
use lutin_android_bridge::native::{
    encode_native_linear_png16, AppLocalBinder, ImageDecodeTargetSpace, ImageDecoder, ImageDecodeOptions,
    SealedAppMemory,
};
use std::io::Cursor;

pub(super) fn verify() -> Result<(), Box<dyn std::error::Error>> {
    const LIMIT: usize = 4096;
    let pixel = u64::from_ne_bytes([0, 0x3c, 0, 0, 0, 0, 0, 0x3c]);
    let encoded = SealedAppMemory::try_generate(c"lutinrs-app-png16", LIMIT, |staging| {
        let mut writer = Cursor::new(staging);
        encode_native_linear_png16(&[pixel], 1, 1, 8, LIMIT, &mut writer)
    })?;
    if encoded.is_empty() || encoded.len() >= LIMIT {
        return Err("encoded memfd did not publish exactly the PNG16 prefix".into());
    }

    let reject = NonZeroI32::new(-17).ok_or("nonzero fixture status")?;
    let endpoint = AppLocalBinder::new_with_fd_handler(
        |_, value| Ok(value),
        move |_, fd| {
            let borrowed = SealedAppMemory::from_owned_descriptor(fd, LIMIT).map_err(|_| reject)?;
            let encoded = borrowed.map().map_err(|_| reject)?;
            let mut decoder = ImageDecoder::new(encoded.bytes(), ImageDecodeOptions::full(8))
                .and_then(ImageDecoder::into_f16)
                .and_then(|decoder| {
                    decoder.into_target_space(ImageDecodeTargetSpace::ExtendedLinearSrgb)
                })
                .map_err(|_| reject)?;
            let mut destination = [0];
            let view = decoder
                .decode_into(&mut destination, 8)
                .map_err(|_| reject)?;
            if view.pixel_bits(0, 0) != Some([0x3c00, 0, 0, 0x3c00]) {
                return Err(reject);
            }
            Ok(borrowed.len() as i64)
        },
    )?;
    if endpoint.call_with_fd(1, encoded.as_fd())? != encoded.len() as i64 {
        return Err("native private receiver did not decode the complete sealed PNG16".into());
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkImageSourceHeader(
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> i32 {
    check_image_source_header().err().unwrap_or_default()
}

fn check_image_source_header() -> Result<(), i32> {
    use lutin_android_bridge::native::{
        encode_native_image, encode_native_png, probe_native_image_source_header,
        ImageCompressionLevel, ImageDecodeError, ImageHeaderAlpha, NativeImageEncoding,
    };
    const LIMIT: usize = 4096;
    // Two premultiplied red pixels, one with alpha.
    let mut png = Vec::new();
    encode_native_png(&[255, 0, 0, 255, 128, 0, 0, 128], 2, 1, 8, LIMIT, &mut png)
        .map_err(|_| 1)?;
    if probe_native_image_source_header(&png, 1) != Err(ImageDecodeError::ExceedsSourcePixelBudget)
        || probe_native_image_source_header(&png, 0) != Err(ImageDecodeError::InvalidInput)
    {
        return Err(2);
    }
    let header = probe_native_image_source_header(&png, 2).map_err(|_| 3)?;
    drop(png);
    if (header.width, header.height) != (2, 1)
        || &*header.mime != "image/png"
        || header.first_frame_alpha != ImageHeaderAlpha::MayContainAlpha
        || header.default_bitmap_format != 1
        || header.default_data_space.raw() != 142_671_872
    {
        return Err(4);
    }
    let mut jpeg = Vec::new();
    encode_native_image(
        NativeImageEncoding::Jpeg(ImageCompressionLevel::new(90).ok_or(5)?),
        &[0, 0, 255, 255, 0, 0, 255, 255],
        1,
        2,
        4,
        LIMIT,
        &mut jpeg,
    )
    .map_err(|_| 5)?;
    let header = probe_native_image_source_header(&jpeg, 2).map_err(|_| 6)?;
    if (header.width, header.height) != (1, 2)
        || &*header.mime != "image/jpeg"
        || header.first_frame_alpha != ImageHeaderAlpha::Opaque
    {
        return Err(7);
    }
    Ok(())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkImageSourceReuse(
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> i32 {
    check_image_source_reuse().err().unwrap_or_default()
}

fn check_image_source_reuse() -> Result<(), i32> {
    use lutin_android_bridge::native::{
        encode_native_image, encode_native_png, ImageCompressionLevel, ImageCrop, ImageDecodeError,
        NativeImageEncoding, NativeImageSource, SampledImageDecode,
    };
    let mut png = Vec::new();
    encode_native_png(&[255, 0, 0, 255, 0, 0, 255, 255], 2, 1, 8, 4096, &mut png)
        .map_err(|_| 1)?;
    let source = NativeImageSource::open(&png, 2).map_err(|_| 2)?;
    if source.header().width != 2 || source.header().height != 1 {
        return Err(2);
    }
    let crop = ImageCrop {
        left: 1,
        top: 0,
        right: 2,
        bottom: 1,
    };
    let plan = SampledImageDecode {
        sample_size: 1,
        max_source_pixels: 2,
        max_output_bytes: 4,
    };
    let mut decoder = source.into_sampled_rgba(plan, Some(crop)).map_err(|_| 3)?;
    let mut pixel = [0; 4];
    let pixels = decoder.decode_into(&mut pixel, 4).map_err(|_| 4)?;
    if pixels.row(0) != Some(&[0, 0, 255, 255]) {
        return Err(4);
    }
    drop(decoder);

    let full = NativeImageSource::open(&png, 2).map_err(|_| 5)?;
    if !matches!(full.into_rgba(4), Err(ImageDecodeError::ExceedsOutputBudget)) {
        return Err(5);
    }
    let source = NativeImageSource::open(&png, 2).map_err(|_| 6)?;
    let strict = SampledImageDecode { max_source_pixels: 1, ..plan };
    if !matches!(
        source.into_sampled_rgba(strict, Some(crop)),
        Err(ImageDecodeError::ExceedsSourcePixelBudget)
    ) {
        return Err(6);
    }
    // Same 3x2 content, only EXIF IFD0 Orientation differs. The NDK
    // exposes logical output dimensions, which swap for orientation 6.
    let mut jpeg = Vec::new();
    encode_native_image(
        NativeImageEncoding::Jpeg(ImageCompressionLevel::new(90).ok_or(7)?),
        &[255; 24],
        3,
        2,
        12,
        4096,
        &mut jpeg,
    )
    .map_err(|_| 7)?;
    if !jpeg.starts_with(&[0xff, 0xd8]) {
        return Err(7);
    }
    for (orientation, expected) in [(1, (3, 2)), (6, (2, 3))] {
        let app1 = [
            0xff, 0xe1, 0, 34, b'E', b'x', b'i', b'f', 0, 0, // marker and EXIF identifier
            b'I', b'I', 42, 0, 8, 0, 0, 0, // little-endian TIFF and IFD0 offset
            1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0, // one SHORT
            0, 0, 0, 0, // no next IFD
        ];
        let mut tagged = Vec::with_capacity(jpeg.len() + app1.len());
        tagged.extend_from_slice(&jpeg[..2]);
        tagged.extend_from_slice(&app1);
        tagged.extend_from_slice(&jpeg[2..]);
        let source = NativeImageSource::open(&tagged, 6).map_err(|_| 8)?;
        if (source.header().width, source.header().height) != expected {
            return Err(8);
        }
        let output = source.into_rgba(24).map_err(|_| 9)?;
        if (output.layout().width(), output.layout().height())
            != (expected.0 as usize, expected.1 as usize)
        {
            return Err(9);
        }
    }
    Ok(())
}
