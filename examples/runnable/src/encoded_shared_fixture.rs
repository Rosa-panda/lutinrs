//! Integrated native codec and private descriptor-lifetime smoke fixture.
use core::num::NonZeroI32;
use lutin_android_bridge::native::{
    encode_native_linear_png16, AppLocalBinder, ImageDecodeTargetSpace, NativeImageDecoder,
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
            let mut decoder = NativeImageDecoder::from_bytes(encoded.bytes(), 8)
                .and_then(NativeImageDecoder::into_f16)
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
