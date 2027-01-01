//! Synchronous Android NDK image encoding from caller-owned RGBA pixels.
use std::{
    any::Any,
    io::{self, Write},
    panic::{catch_unwind, AssertUnwindSafe},
};

#[derive(Debug)]
#[non_exhaustive]
pub enum ImageEncodeError {
    DeviceUnsupported { requires: &'static str },
    InvalidGeometry,
    InputTooSmall { required: usize },
    JpegRequiresOpaquePixels,
    NonNormalizedF16Pixel,
    UnexpectedPngDepth,
    OutputLimit,
    Writer(io::Error),
    InvalidCallback,
    Native(i32),
}
impl core::fmt::Display for ImageEncodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::InvalidGeometry => f.write_str("Pass a width and height greater than zero and a stride of at least width times bytes per pixel"),
            Self::InputTooSmall { required } => write!(f, "Pass at least {required} bytes of pixels"),
            Self::JpegRequiresOpaquePixels => f.write_str("JPEG has no alpha; make every pixel opaque or encode PNG or WebP"),
            Self::NonNormalizedF16Pixel => f.write_str("Keep every F16 channel between 0.0 and 1.0 and finite before encoding"),
            Self::UnexpectedPngDepth => f.write_str("Android wrote a PNG with an unexpected bit depth; encode again as 8-bit RGBA"),
            Self::OutputLimit => f.write_str("The encoded image is larger than the output limit; lower the quality or size, or raise the limit"),
            Self::Writer(error) => write!(f, "Writing the encoded image failed: {error}"),
            Self::InvalidCallback => f.write_str("Android called the encoder's write callback with invalid data; stop and discard the output"),
            Self::Native(code) => write!(f, "AndroidBitmap_compress failed with status {code}; check the pixel format and quality"),
        }
    }
}
impl std::error::Error for ImageEncodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Writer(error) = self {
            Some(error)
        } else {
            None
        }
    }
}

/// A native compressor setting in the inclusive range 0–100.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageCompressionLevel(u8);

impl ImageCompressionLevel {
    pub const fn new(level: u8) -> Option<Self> {
        if level <= 100 {
            Some(Self(level))
        } else {
            None
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Android bitmap encoding formats, with no implicit WebP mode switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(alias = "NativeImageEncoding")]
#[doc(alias = "AndroidBitmapCompressFormat")]
pub enum ImageEncoding {
    Png,
    /// Visual quality. Input pixels must be opaque; no implicit alpha drop.
    Jpeg(ImageCompressionLevel),
    /// Visual quality, distinct from compression effort.
    WebpLossy(ImageCompressionLevel),
    /// Effort to reduce size, not visual quality.
    WebpLossless {
        effort: ImageCompressionLevel,
    },
}

#[cfg(any(target_os = "android", test))]
fn jpeg_is_opaque(pixels: &[u8], width: u32, stride: u32) -> bool {
    const ALPHA: u64 = 0xff00_0000_ff00_0000;
    let visible = width as usize * 4;
    pixels.chunks_exact(stride as usize).all(|row| {
        let (blocks, rest) = row[..visible].as_chunks::<128>();
        // AND combines the alpha lanes of 32 visible pixels. Every
        // alpha must be 255 for the combined alpha mask to survive;
        // the fixed-size reduction allows vectorization without new unsafe.
        if !blocks.iter().all(|block| {
            let (pairs, _) = block.as_chunks::<8>();
            pairs.iter().fold(u64::MAX, |bits, pair| bits & u64::from_le_bytes(*pair))
                & ALPHA == ALPHA
        }) {
            return false;
        }
        let (pairs, tail) = rest.as_chunks::<8>();
        pairs.iter().all(|pair| u64::from_le_bytes(*pair) & ALPHA == ALPHA)
            && tail.last().is_none_or(|&alpha| alpha == 255)
    })
}

fn input_len(width: u32, height: u32, stride: u32) -> Result<usize, ImageEncodeError> {
    input_len_for(width, height, stride, 4)
}

fn input_len_for(
    width: u32,
    height: u32,
    stride: u32,
    bytes_per_pixel: u32,
) -> Result<usize, ImageEncodeError> {
    if width == 0
        || height == 0
        || width > i32::MAX as u32
        || height > i32::MAX as u32
        || width
            .checked_mul(bytes_per_pixel)
            .is_none_or(|row| stride < row)
        || !stride.is_multiple_of(bytes_per_pixel)
    {
        return Err(ImageEncodeError::InvalidGeometry);
    }
    // Keep full pixel rows, including the final row's declared padding.
    (stride as usize)
        .checked_mul(height as usize)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(ImageEncodeError::InvalidGeometry)
}

fn normalized_premul_f16_pixel(pixel: u64) -> bool {
    const LANE_HIGH: u64 = 0x8000_8000_8000_8000;
    const LANES: u64 = 0x0001_0001_0001_0001;
    let pixel = if pixel & LANE_HIGH != 0 {
        let magnitude = pixel & !LANE_HIGH;
        // Subtract one per guarded lane. Only a zero magnitude clears
        // its guard, so negative nonzero lanes cannot pass this check.
        let nonzero = ((magnitude | LANE_HIGH) - LANES) & LANE_HIGH;
        if pixel & nonzero != 0 {
            return false;
        }
        magnitude // The only sign bits removed were signed zeros.
    } else {
        pixel
    };
    let alpha = if cfg!(target_endian = "little") { (pixel >> 48) as u16 } else { pixel as u16 };
    if alpha > 0x3c00 {
        return false;
    }
    // Each guarded bound is >= 0x8000, each sign-clear lane <= 0x7fff:
    // subtraction cannot borrow between lanes. A guard stays set only
    // when that channel is <= its (replicated) alpha bound.
    let bounds = (u64::from(alpha) * LANES) | LANE_HIGH;
    (bounds - pixel) & LANE_HIGH == LANE_HIGH
}

const OPAQUE_ALPHA: u64 = if cfg!(target_endian = "little") { 0x3c00_0000_0000_0000 } else { 0x3c00 };
const ALPHA_MASK: u64 = if cfg!(target_endian = "little") { 0xffff_0000_0000_0000 } else { 0xffff };

#[inline(never)]
fn normalized_opaque_row(row: &[u64]) -> bool {
    // Binary16 nonnegative encodings are ordered by magnitude through
    // 1.0 (0x3c00). Subtract sign-clear lanes from guarded 0x3c00
    // bounds: no lane borrows from another, and a cleared guard means
    // that lane exceeds 1.0. Require fixed positive 1.0 alpha and no
    // sign bits for the fast proof; all other cases use the existing
    // exact premultiplied/signed-zero validator.
    let (blocks, rest) = row.as_chunks::<16>();
    for (i, block) in blocks.iter().enumerate() {
        const GUARD: u64 = 0x8000_8000_8000_8000;
        const LIMIT: u64 = 0xbc00_bc00_bc00_bc00;
        let violation = block.iter().fold(0, |bad, &pixel| {
            bad | (pixel & GUARD) | ((pixel ^ OPAQUE_ALPHA) & ALPHA_MASK)
                | (!(LIMIT.wrapping_sub(pixel & !GUARD)) & GUARD)
        });
        if violation != 0 {
            // Avoid paying for both checks in every subsequent block
            // of a row that contains translucent or signed-zero pixels.
            return row[i * 16..].iter().copied().all(normalized_premul_f16_pixel);
        }
    }
    rest.iter().copied().all(normalized_premul_f16_pixel)
}

fn normalized_premul_f16(pixels: &[u64], width: u32, stride_words: usize) -> bool {
    let width = width as usize;
    // Choose once, and preserve the original scalar scan for the
    // usual translucent or short image. Opaque rows still validate
    // each pixel and fall back if the sample was not representative.
    if width >= 64 && pixels.len() >= stride_words && [pixels[0], pixels[width/4], pixels[width/2], pixels[width-1]]
        .iter().all(|p| p & ALPHA_MASK == OPAQUE_ALPHA) {
        return pixels.chunks_exact(stride_words).all(|row| normalized_opaque_row(&row[..width]));
    }
    pixels.chunks_exact(stride_words).all(|row| {
        row[..width].iter().copied().all(normalized_premul_f16_pixel)
    })
}

const PNG_HEADER_DEPTH: usize = 25;
struct Png16Header<'writer> {
    writer: &'writer mut dyn Write,
    prefix: [u8; PNG_HEADER_DEPTH],
    got: usize,
    verified: bool,
    invalid: bool,
}

impl<'writer> Png16Header<'writer> {
    fn new(writer: &'writer mut dyn Write) -> Self {
        Self {
            writer,
            prefix: [0; PNG_HEADER_DEPTH],
            got: 0,
            verified: false,
            invalid: false,
        }
    }
}
impl Write for Png16Header<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut offset = 0;
        if !self.verified {
            offset = (PNG_HEADER_DEPTH - self.got).min(bytes.len());
            self.prefix[self.got..self.got + offset].copy_from_slice(&bytes[..offset]);
            self.got += offset;
            if self.got < PNG_HEADER_DEPTH {
                return Ok(bytes.len());
            }
            if !self.prefix.starts_with(b"\x89PNG\r\n\x1a\n")
                || self.prefix[8..16] != *b"\x00\x00\x00\x0dIHDR"
                || self.prefix[24] != 16
            {
                self.invalid = true;
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "native encoder did not emit a PNG16 header",
                ));
            }
            self.writer.write_all(&self.prefix)?;
            self.verified = true;
        }
        self.writer.write_all(&bytes[offset..])?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

struct EncodeStream<'writer> {
    writer: &'writer mut dyn Write,
    maximum: usize,
    written: usize,
    error: Option<ImageEncodeError>,
    panic: Option<Box<dyn Any + Send>>,
}
impl EncodeStream<'_> {
    fn push(&mut self, bytes: &[u8]) -> bool {
        if self.error.is_some() || self.panic.is_some() {
            return false;
        }
        let Some(written) = self
            .written
            .checked_add(bytes.len())
            .filter(|n| *n <= self.maximum)
        else {
            self.error = Some(ImageEncodeError::OutputLimit);
            return false;
        };
        // Keep writer failures and unwinding on the Rust side, never through C.
        match catch_unwind(AssertUnwindSafe(|| self.writer.write_all(bytes))) {
            Ok(Ok(())) => {
                self.written = written;
                true
            }
            Ok(Err(error)) => {
                self.error = Some(ImageEncodeError::Writer(error));
                false
            }
            Err(panic) => {
                self.panic = Some(panic);
                false
            }
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{
        input_len, input_len_for, jpeg_is_opaque, normalized_premul_f16, EncodeStream,
        ImageEncodeError, ImageEncoding, Png16Header,
    };
    use core::{
        ffi::{c_char, c_void},
        ptr::NonNull,
    };
    use std::{io::Write, panic::resume_unwind, sync::OnceLock};

    #[repr(C)]
    struct BitmapInfo {
        width: u32,
        height: u32,
        stride: u32,
        format: i32,
        flags: u32,
    }
    const _: () = {
        assert!(core::mem::size_of::<BitmapInfo>() == 20);
        assert!(core::mem::offset_of!(BitmapInfo, flags) == 16);
    };
    const RGBA_8888: i32 = 1;
    const RGBA_F16: i32 = 9;
    const SRGB_LINEAR: i32 = 138_477_568;
    const PREMULTIPLIED: u32 = 0;
    const OPAQUE: u32 = 1;
    const JPEG: i32 = 0;
    const PNG: i32 = 1;
    const WEBP_LOSSY: i32 = 3;
    const WEBP_LOSSLESS: i32 = 4;
    const SRGB: i32 = 142_671_872;
    type WriteFn = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> bool;
    type Compress = unsafe extern "C" fn(
        *const BitmapInfo,
        i32,
        *const c_void,
        i32,
        i32,
        *mut c_void,
        WriteFn,
    ) -> i32;

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }
    fn compress_api() -> Option<Compress> {
        static API: OnceLock<Option<Compress>> = OnceLock::new();
        *API.get_or_init(|| {
            let lib = NonNull::new(unsafe { dlopen(c"libjnigraphics.so".as_ptr(), 2) })?;
            let symbol =
                NonNull::new(unsafe { dlsym(lib.as_ptr(), c"AndroidBitmap_compress".as_ptr()) });
            if symbol.is_none() {
                unsafe { dlclose(lib.as_ptr()) };
            }
            // Hold the library reference for the lifetime of the fixed public symbol.
            symbol.map(|pointer| unsafe {
                core::mem::transmute::<*mut c_void, Compress>(pointer.as_ptr())
            })
        })
    }

    unsafe extern "C" fn write_image(
        context: *mut c_void,
        data: *const c_void,
        len: usize,
    ) -> bool {
        // SAFETY: AndroidBitmap_compress calls its stream synchronously. This
        // pointer is to the exclusive local stream for that compression call.
        let Some(stream) = (unsafe { context.cast::<EncodeStream<'_>>().as_mut() }) else {
            return false;
        };
        if stream.error.is_some() || stream.panic.is_some() {
            return false;
        }
        if len == 0 {
            return true;
        }
        if data.is_null() || len > isize::MAX as usize {
            stream.error = Some(ImageEncodeError::InvalidCallback);
            return false;
        }
        // SAFETY: live readable chunk owned by Android for this callback only.
        stream.push(unsafe { core::slice::from_raw_parts(data.cast::<u8>(), len) })
    }

    /// Encode PNG via the same bounded stream as the other native formats.
    pub fn encode_native_png(
        pixels: &[u8],
        width: u32,
        height: u32,
        stride: u32,
        output_limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, ImageEncodeError> {
        encode_native_image(
            ImageEncoding::Png,
            pixels,
            width,
            height,
            stride,
            output_limit,
            output,
        )
    }

    /// Encode app-owned premultiplied sRGB RGBA into a writer.
    /// The input includes complete stride bytes for every row. It is not
    /// copied by the Rust bridge. JPEG scans visible alpha before writing;
    /// pad bytes are not pixels and are not scanned. The writer may hold partial bytes
    /// on failure; stage it with AtomicFile if publication must be atomic.
    /// The byte cap bounds encoded bytes given to the writer, not platform
    /// memory or time. A writer panic resumes only after C has returned.
    pub fn encode_native_image(
        encoding: ImageEncoding,
        pixels: &[u8],
        width: u32,
        height: u32,
        stride: u32,
        output_limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, ImageEncodeError> {
        let required = input_len(width, height, stride)?;
        let pixels = pixels
            .get(..required)
            .ok_or(ImageEncodeError::InputTooSmall { required })?;
        if output_limit == 0 {
            return Err(ImageEncodeError::OutputLimit);
        }
        let (format, level, flags) = match encoding {
            ImageEncoding::Png => (PNG, 100, PREMULTIPLIED),
            ImageEncoding::Jpeg(quality) => {
                if !jpeg_is_opaque(pixels, width, stride) {
                    return Err(ImageEncodeError::JpegRequiresOpaquePixels);
                }
                (JPEG, i32::from(quality.get()), OPAQUE)
            }
            ImageEncoding::WebpLossy(quality) => {
                (WEBP_LOSSY, i32::from(quality.get()), PREMULTIPLIED)
            }
            ImageEncoding::WebpLossless { effort } => {
                (WEBP_LOSSLESS, i32::from(effort.get()), PREMULTIPLIED)
            }
        };
        let info = BitmapInfo {
            width,
            height,
            stride,
            format: RGBA_8888,
            flags,
        };
        compress_pixels(&info, SRGB, pixels, format, level, output_limit, output)
    }

    /// Encode normalized, premultiplied linear-sRGB half-float pixels using
    /// Android's PNG encoder. Extra row padding is not inspected. The sink
    /// receives nothing if Android chooses a non-PNG16 output header.
    /// This does not preserve HDR/extended values or promise bit-exact roundtrip.
    pub fn encode_native_linear_png16(
        pixels: &[u64],
        width: u32,
        height: u32,
        stride: u32,
        output_limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, ImageEncodeError> {
        let required = input_len_for(width, height, stride, 8)?;
        let pixels = pixels
            .get(..required / 8)
            .ok_or(ImageEncodeError::InputTooSmall { required })?;
        if output_limit == 0 {
            return Err(ImageEncodeError::OutputLimit);
        }
        if !normalized_premul_f16(pixels, width, (stride / 8) as usize) {
            return Err(ImageEncodeError::NonNormalizedF16Pixel);
        }
        // SAFETY: all u64 words are initialized, aligned and borrowed for
        // synchronous native encoding; byte length is the checked row span.
        let pixels = unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), required) };
        let info = BitmapInfo {
            width,
            height,
            stride,
            format: RGBA_F16,
            flags: PREMULTIPLIED,
        };
        let mut header = Png16Header::new(output);
        let result = compress_pixels(
            &info,
            SRGB_LINEAR,
            pixels,
            PNG,
            100,
            output_limit,
            &mut header,
        );
        if header.invalid || (result.is_ok() && !header.verified) {
            return Err(ImageEncodeError::UnexpectedPngDepth);
        }
        result
    }

    fn compress_pixels(
        info: &BitmapInfo,
        dataspace: i32,
        pixels: &[u8],
        format: i32,
        level: i32,
        output_limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, ImageEncodeError> {
        let compress = compress_api().ok_or(ImageEncodeError::DeviceUnsupported {
            requires: "AndroidBitmap_compress (Android 11, API 30)",
        })?;
        let mut stream = EncodeStream {
            writer: output,
            maximum: output_limit,
            written: 0,
            error: None,
            panic: None,
        };
        // SAFETY: checked complete RGBA rows, exact C-compatible metadata and
        // a stack context kept alive until synchronous encoding returns.
        let status = unsafe {
            compress(
                info,
                dataspace,
                pixels.as_ptr().cast(),
                format,
                level,
                (&mut stream as *mut EncodeStream<'_>).cast(),
                write_image,
            )
        };
        if let Some(panic) = stream.panic {
            resume_unwind(panic);
        }
        if let Some(error) = stream.error {
            return Err(error);
        }
        if status != 0 {
            return Err(ImageEncodeError::Native(status));
        }
        Ok(stream.written)
    }
}
#[cfg(target_os = "android")]
pub use android::{encode_native_image, encode_native_linear_png16, encode_native_png};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_half_float_input_must_be_finite_normalized_and_premultiplied() {
        let pixel = |r: u16, a: u16| {
            let [r0, r1] = r.to_ne_bytes();
            let [a0, a1] = a.to_ne_bytes();
            u64::from_ne_bytes([r0, r1, 0, 0, 0, 0, a0, a1])
        };
        assert!(normalized_premul_f16(
            &[pixel(0x3800, 0x3800), u64::MAX],
            1,
            2
        ));
        assert!(!normalized_premul_f16(&[pixel(0x3c00, 0x3800)], 1, 1));
        assert!(!normalized_premul_f16(&[pixel(0, 0x7e00)], 1, 1));
        assert!(!normalized_premul_f16(&[pixel(0xbc00, 0x3c00)], 1, 1));
    }

    #[test]
    fn fragmented_png16_header_gates_every_byte_before_writer_dispatch() {
        let mut prefix =
            *b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x10";
        let mut output = Vec::new();
        {
            let mut accepted = Png16Header::new(&mut output);
            accepted.write_all(&prefix[..16]).unwrap();
            assert!(!accepted.verified);
            accepted.write_all(&prefix[16..]).unwrap();
            accepted.write_all(b"next").unwrap();
            assert!(accepted.verified);
        }
        assert_eq!(output, [prefix.as_slice(), b"next"].concat());
        output.clear();
        prefix[24] = 8;
        let mut rejected = Png16Header::new(&mut output);
        assert!(rejected.write_all(&prefix).is_err());
        assert!(rejected.invalid);
        assert!(output.is_empty());
    }

    #[test]
    fn validates_full_input_rows_for_encoder() {
        assert_eq!(input_len(3, 2, 16).unwrap(), 32);
        assert!(input_len(3, 2, 11).is_err());
        assert!(input_len(3, 2, 13).is_err());
        assert!(input_len(u32::MAX, 2, u32::MAX).is_err());
        assert!(input_len(0, 2, 4).is_err());
    }

    #[test]
    fn jpeg_checks_all_visible_alpha_and_ignores_padding() {
        let mut pixels = [22, 25, 27, 255, 0, 0, 0, 0].repeat(2);
        assert!(jpeg_is_opaque(&pixels, 1, 8));
        pixels[11] = 254;
        assert!(!jpeg_is_opaque(&pixels, 1, 8));
    }

    #[test]
    fn validates_inclusive_compression_levels() {
        assert_eq!(ImageCompressionLevel::new(0).unwrap().get(), 0);
        assert_eq!(ImageCompressionLevel::new(100).unwrap().get(), 100);
        assert!(ImageCompressionLevel::new(101).is_none());
        assert!(ImageCompressionLevel::new(255).is_none());
    }

    #[test]
    fn caps_output_before_calling_writer_and_stays_stopped() {
        let mut output = Vec::new();
        {
            let mut stream = EncodeStream {
                writer: &mut output,
                maximum: 3,
                written: 0,
                error: None,
                panic: None,
            };
            assert!(stream.push(b"ab"));
            assert!(!stream.push(b"cd"));
            assert!(!stream.push(b"e"));
            assert!(matches!(stream.error, Some(ImageEncodeError::OutputLimit)));
        }
        assert_eq!(output, b"ab");
    }

    #[test]
    fn catches_writer_panic_before_native_boundary() {
        struct Panics;
        impl Write for Panics {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                panic!("fixture writer");
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut output = Panics;
        let mut stream = EncodeStream {
            writer: &mut output,
            maximum: 3,
            written: 0,
            error: None,
            panic: None,
        };
        assert!(!stream.push(b"a"));
        assert!(!stream.push(b"b"));
        assert!(stream.panic.is_some());
    }
}

#[cfg(test)]
#[test]
fn jpeg_opaque_pairs_handle_unaligned_rows_odd_tail_and_each_alpha() {
    for width in 1..=70usize {
        let stride = (width + 3) * 4;
        let mut storage = vec![0; 1 + stride * 3];
        let pixels = &mut storage[1..]; // no alignment assumption
        for row in pixels.chunks_exact_mut(stride) {
            for pixel in row[..width * 4].as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
        }
        assert!(jpeg_is_opaque(pixels, width as u32, stride as u32));
        for row in 0..3 {
            for x in 0..width {
                let position = row * stride + x * 4 + 3;
                pixels[position] = 254;
                assert!(!jpeg_is_opaque(pixels, width as u32, stride as u32));
                pixels[position] = 255;
            }
        }
    }
}

#[cfg(test)]
#[test]
fn parallel_f16_channel_validation_matches_scalar_for_every_half_word() {
    let pack = |channels: [u16; 4]| {
        let mut bytes = [0; 8];
        for (i, channel) in channels.into_iter().enumerate() {
            bytes[2 * i..2 * i + 2].copy_from_slice(&channel.to_ne_bytes());
        }
        u64::from_ne_bytes(bytes)
    };
    let normalize = |v| if v == 0x8000 { 0 } else { v };
    for alpha in [0, 1, 0x3800, 0x3c00, 0x8000, 0x7e00] {
        for lane in 0..4 {
            for word in 0..=u16::MAX {
                let mut channels = [0u16, 0x8000, 0, alpha];
                // Alternate sign-clear and signed-zero companion lanes.
                if word & 0x100 != 0 { channels[1] = 0; }
                channels[lane] = word;
                let [r, g, b, a] = channels.map(normalize);
                let expected = a <= 0x3c00 && [r, g, b].into_iter().all(|value| value <= a);
                assert_eq!(normalized_premul_f16_pixel(pack(channels)), expected, "{channels:?}");
            }
        }
    }
    assert!(normalized_premul_f16_pixel(pack([0x8000; 4])));
    assert!(!normalized_premul_f16_pixel(pack([1, 0x8000, 0, 0x8000])));
    let mut seed = 0x42ad_2656_dce0_71f3_u64;
    for i in 0..100_000 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let bytes = seed.to_ne_bytes();
        let mut channels = std::array::from_fn(|lane| {
            u16::from_ne_bytes([bytes[2 * lane], bytes[2 * lane + 1]])
        });
        if i % 2 == 0 {
            // Regular positive and signed-zero values in the valid range,
            // with arbitrary alpha relationships to the other channels.
            for channel in &mut channels {
                *channel = if *channel & 0x20 != 0 { 0x8000 } else { *channel % 0x3c01 };
            }
        }
        let [r, g, b, a] = channels.map(normalize);
        let expected = a <= 0x3c00 && [r, g, b].into_iter().all(|value| value <= a);
        assert_eq!(normalized_premul_f16_pixel(pack(channels)), expected, "{channels:?}");
    }

}


#[cfg(test)]
#[test]
fn opaque_f16_batch_preserves_scalar_validation_and_ignores_padding() {
    let pack = |channels: [u16; 4]| {
        let mut bytes = [0; 8];
        for (i, channel) in channels.into_iter().enumerate() {
            bytes[2*i..2*i+2].copy_from_slice(&channel.to_ne_bytes());
        }
        u64::from_ne_bytes(bytes)
    };
    let opaque = pack([0x3000, 0x3400, 0x3800, 0x3c00]);
    let mut pixels = vec![opaque; 64];
    for index in [0, 1, 15, 16, 31, 63] {
        for lane in 0..4 {
            for word in 0..=u16::MAX {
                let mut channels = [0x3000, 0x3400, 0x3800, 0x3c00];
                channels[lane] = word;
                pixels[index] = pack(channels);
                let expected = pixels.iter().copied().all(normalized_premul_f16_pixel);
                assert_eq!(normalized_premul_f16(&pixels, 64, 64), expected);
            }
            pixels[index] = opaque;
        }
    }
    for width in [1, 15, 16, 63, 64, 65, 95, 128, 129] {
        let stride = width + 7;
        let mut padded = vec![opaque; stride * 3];
        for row in padded.chunks_exact_mut(stride) {
            row[width..].fill(u64::MAX);
        }
        assert!(normalized_premul_f16(&padded, width as u32, stride));
        padded[stride + width - 1] = pack([0x8000, 0, 0, 0]);
        assert!(normalized_premul_f16(&padded, width as u32, stride));
        padded[stride + width - 1] = pack([1, 0, 0, 0]);
        assert!(!normalized_premul_f16(&padded, width as u32, stride));
    }
}
