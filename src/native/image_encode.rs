//! Synchronous Android NDK image encoding from caller-owned RGBA pixels.
use std::{
    any::Any,
    io::{self, Write},
    panic::{catch_unwind, AssertUnwindSafe},
};

#[derive(Debug)]
pub enum ImageEncodeError {
    Unavailable,
    InvalidGeometry,
    InputTooSmall { required: usize },
    JpegRequiresOpaquePixels,
    OutputLimit,
    Writer(io::Error),
    InvalidCallback,
    Native(i32),
}
impl core::fmt::Display for ImageEncodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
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

/// API 30 Android bitmap encoding formats, with no implicit WebP mode switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeImageEncoding {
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
    pixels.chunks_exact(stride as usize).all(|row| {
        row[3..width as usize * 4]
            .iter()
            .step_by(4)
            .all(|&a| a == 255)
    })
}

fn input_len(width: u32, height: u32, stride: u32) -> Result<usize, ImageEncodeError> {
    if width == 0
        || height == 0
        || width > i32::MAX as u32
        || height > i32::MAX as u32
        || width.checked_mul(4).is_none_or(|row| stride < row)
        || !stride.is_multiple_of(4)
    {
        return Err(ImageEncodeError::InvalidGeometry);
    }
    // Keep full pixel rows, including the final row's declared padding.
    (stride as usize)
        .checked_mul(height as usize)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(ImageEncodeError::InvalidGeometry)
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
    use super::{input_len, jpeg_is_opaque, EncodeStream, ImageEncodeError, NativeImageEncoding};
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
            NativeImageEncoding::Png,
            pixels,
            width,
            height,
            stride,
            output_limit,
            output,
        )
    }

    /// Encode app-owned premultiplied sRGB RGBA into a writer on API30+.
    /// The input includes complete stride bytes for every row. It is not
    /// copied by the Rust bridge. JPEG scans visible alpha before writing;
    /// pad bytes are not pixels and are not scanned. The writer may hold partial bytes
    /// on failure; stage it with AtomicAppFile if publication must be atomic.
    /// The byte cap bounds encoded bytes given to the writer, not platform
    /// memory or time. A writer panic resumes only after C has returned.
    pub fn encode_native_image(
        encoding: NativeImageEncoding,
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
            NativeImageEncoding::Png => (PNG, 100, PREMULTIPLIED),
            NativeImageEncoding::Jpeg(quality) => {
                if !jpeg_is_opaque(pixels, width, stride) {
                    return Err(ImageEncodeError::JpegRequiresOpaquePixels);
                }
                (JPEG, i32::from(quality.get()), OPAQUE)
            }
            NativeImageEncoding::WebpLossy(quality) => {
                (WEBP_LOSSY, i32::from(quality.get()), PREMULTIPLIED)
            }
            NativeImageEncoding::WebpLossless { effort } => {
                (WEBP_LOSSLESS, i32::from(effort.get()), PREMULTIPLIED)
            }
        };
        let compress = compress_api().ok_or(ImageEncodeError::Unavailable)?;
        let info = BitmapInfo {
            width,
            height,
            stride,
            format: RGBA_8888,
            flags,
        };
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
                &info,
                SRGB,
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
pub use android::{encode_native_image, encode_native_png};

#[cfg(test)]
mod tests {
    use super::*;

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
