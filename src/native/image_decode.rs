//! Bounded first-frame RGBA decoding into application-owned storage.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum ImageDecodeError {
    DeviceUnsupported { requires: &'static str },
    InvalidInput,
    AssetSeekFailed,
    FileMetadataFailed(std::io::ErrorKind),
    FileSeekFailed(std::io::ErrorKind),
    InvalidGeometry,
    InvalidSourceMime,
    InvalidCrop,
    IncompatibleHardwareDestination,
    NotAnimated,
    FrameInfoAllocationFailed,
    InvalidFrameDuration(i64),
    InvalidSourceFrameRect { rect: EncodedAnimationFrameRect, width: i32, height: i32 },
    TargetSpaceRequiresF16,
    AnimationFaulted,
    AnimationRequiresPremultipliedAlpha,
    InvalidStride,
    ExceedsOutputBudget,
    ExceedsSourcePixelBudget,
    ExceedsEncodedByteBudget,
    DestinationTooSmall {
        required: usize,
    },
    Native {
        operation: &'static str,
        status: i32,
    },
}
impl core::fmt::Display for ImageDecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::InvalidInput => f.write_str("Android could not open the input as an image; pass complete PNG, JPEG, WebP, GIF, HEIF or AVIF bytes, and a sample size of 1 or more"),
            Self::AssetSeekFailed => f.write_str("The asset could not be rewound to its start; reopen the asset and retry"),
            Self::FileMetadataFailed(kind) => write!(f, "Reading the image file's size failed ({kind:?}); check the file is open and readable"),
            Self::FileSeekFailed(kind) => write!(f, "Rewinding the image file failed ({kind:?}); pass a seekable regular file"),
            Self::InvalidGeometry => f.write_str("The image reported a zero or oversized width or height; skip this image"),
            Self::InvalidSourceMime => f.write_str("The image reported an empty or non-ASCII MIME type; skip this image"),
            Self::InvalidCrop => f.write_str("Pass a crop rectangle inside the (scaled) image with positive width and height"),
            Self::IncompatibleHardwareDestination => f.write_str("Pass a HardwareBuffer with CPU write usage whose format and size match the decode target"),
            Self::NotAnimated => f.write_str("This image has one frame; decode it with the still-image call"),
            Self::FrameInfoAllocationFailed => f.write_str("Android could not allocate frame info; free memory and retry"),
            Self::InvalidFrameDuration(value) => write!(f, "The image reported a negative frame duration ({value} ns); skip this frame's timing"),
            Self::InvalidSourceFrameRect { rect, width, height } => write!(f, "The image reported frame rect {rect:?} outside its {width}x{height} canvas; stop decoding this animation"),
            Self::TargetSpaceRequiresF16 => f.write_str("Decode to RGBA_F16 when asking for this wide-gamut target color space"),
            Self::AnimationFaulted => f.write_str("An earlier frame failed to decode; rewind the animation or open the image again"),
            Self::AnimationRequiresPremultipliedAlpha => f.write_str("Decode animations with premultiplied alpha"),
            Self::InvalidStride => f.write_str("Pass a row stride of at least the decoder's minimum stride"),
            Self::ExceedsOutputBudget => f.write_str("The decoded pixels exceed the output size limit; decode at a smaller target size or raise the limit"),
            Self::ExceedsSourcePixelBudget => f.write_str("The image has more pixels than the source pixel limit; raise the limit or skip this image"),
            Self::ExceedsEncodedByteBudget => f.write_str("The encoded file is larger than the encoded byte limit; raise the limit or skip this file"),
            Self::DestinationTooSmall { required } => write!(f, "Pass a destination buffer of at least {required} bytes"),
            Self::Native { operation, status } => write!(f, "{operation} failed with AImageDecoder status {status}; the image data is corrupt or uses an unsupported feature"),
        }
    }
}
impl std::error::Error for ImageDecodeError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RgbaDecodeLayout {
    width: usize,
    height: usize,
    row_bytes: usize,
    bytes_per_pixel: usize,
    byte_limit: usize,
}
impl RgbaDecodeLayout {
    fn new(width: i32, height: i32, byte_limit: usize) -> Result<Self, ImageDecodeError> {
        Self::with_pixel_bytes(width, height, byte_limit, 4)
    }

    fn with_pixel_bytes(
        width: i32,
        height: i32,
        byte_limit: usize,
        bytes_per_pixel: usize,
    ) -> Result<Self, ImageDecodeError> {
        if width <= 0 || height <= 0 {
            return Err(ImageDecodeError::InvalidGeometry);
        }
        let (width, height) = (width as usize, height as usize);
        let row_bytes = width
            .checked_mul(bytes_per_pixel)
            .ok_or(ImageDecodeError::InvalidGeometry)?;
        let shape = Self {
            width,
            height,
            row_bytes,
            bytes_per_pixel,
            byte_limit,
        };
        shape.required_bytes(row_bytes)?;
        Ok(shape)
    }

    pub fn width(self) -> usize {
        self.width
    }
    pub fn height(self) -> usize {
        self.height
    }
    pub fn row_bytes(self) -> usize {
        self.row_bytes
    }

    /// Minimum addressable span at this stride. Padding after the final
    /// visible row is optional and does not count against the output budget.
    pub fn required_bytes(self, stride: usize) -> Result<usize, ImageDecodeError> {
        if stride < self.row_bytes || !stride.is_multiple_of(self.bytes_per_pixel) {
            return Err(ImageDecodeError::InvalidStride);
        }
        if stride > isize::MAX as usize {
            return Err(ImageDecodeError::ExceedsOutputBudget);
        }
        (self.height - 1)
            .checked_mul(stride)
            .and_then(|start| start.checked_add(self.row_bytes))
            .filter(|len| *len <= self.byte_limit && *len <= isize::MAX as usize)
            .ok_or(ImageDecodeError::ExceedsOutputBudget)
    }
}

/// The Android decoder's default alpha handling for its first frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageHeaderAlpha {
    Opaque,
    MayContainAlpha,
    Other(i32),
}

impl ImageHeaderAlpha {
    fn from_native_flags(flags: i32) -> Self {
        match flags {
            0 => Self::MayContainAlpha,
            1 => Self::Opaque,
            other => Self::Other(other),
        }
    }
}

/// Native decoder output defaults, before a target size, crop or color
/// conversion is selected. This describes the header, not decoded pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
#[doc(alias = "NativeImageSourceHeader")]
#[doc(alias = "AImageDecoderHeaderInfo")]
pub struct ImageDecoderHeaderInfo {
    pub width: u32,
    pub height: u32,
    pub mime: Box<str>,
    pub first_frame_alpha: ImageHeaderAlpha,
    /// Exact AndroidBitmapFormat code for the default output, not the
    /// encoded format or a guarantee about any configured decoder.
    pub default_bitmap_format: i32,
    /// Exact default output tag; UNKNOWN is meaningful and not sRGB.
    pub default_data_space: super::AndroidDataSpace,
}

fn header_size_within_limit(
    width: i32,
    height: i32,
    max_pixels: u64,
) -> Result<(u32, u32), ImageDecodeError> {
    if width <= 0 || height <= 0 {
        return Err(ImageDecodeError::InvalidGeometry);
    }
    let (width, height) = (width as u32, height as u32);
    if u64::from(width) * u64::from(height) > max_pixels {
        return Err(ImageDecodeError::ExceedsSourcePixelBudget);
    }
    Ok((width, height))
}

/// Bounds and subsampling rate for a native first-frame thumbnail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SampledImageDecode {
    /// Android's sample ratio, e.g. 2 selects around half width/height.
    pub sample_size: u32,
    /// Maximum encoded image area before configuring native scaling.
    pub max_source_pixels: u64,
    /// Maximum addressable caller output including inter-row padding.
    pub max_output_bytes: usize,
}

/// Output size for [`ImageDecoder::new`](crate::native::ImageDecoder::new).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageDecodeOptions {
    /// Full-size output. `max_output_bytes` bounds the caller's buffer,
    /// including row padding.
    Full { max_output_bytes: usize },
    /// Android's sampled (thumbnail) size, decoded straight into the
    /// smaller buffer; no full-size image is allocated by Rust.
    Sampled(SampledImageDecode),
    /// Sampled, then cropped. Crop coordinates are measured after
    /// sampling. The source-pixel cap still covers the whole encoded image,
    /// and a crop does not bound Android's internal working memory.
    Cropped(SampledImageDecode, ImageCrop),
}
impl ImageDecodeOptions {
    /// Full-size output in at most `max_output_bytes`.
    pub const fn full(max_output_bytes: usize) -> Self {
        Self::Full { max_output_bytes }
    }
}

#[cfg(any(target_os = "android", test))]
impl SampledImageDecode {
    fn checked_sample(self) -> Result<i32, ImageDecodeError> {
        if self.sample_size == 0 || self.max_source_pixels == 0 || self.max_output_bytes == 0 {
            return Err(ImageDecodeError::InvalidInput);
        }
        i32::try_from(self.sample_size).map_err(|_| ImageDecodeError::InvalidInput)
    }

    fn check_source(self, width: i32, height: i32) -> Result<(), ImageDecodeError> {
        header_size_within_limit(width, height, self.max_source_pixels).map(|_| ())
    }

    fn layout(
        self,
        source: (i32, i32),
        sampled: (i32, i32),
    ) -> Result<RgbaDecodeLayout, ImageDecodeError> {
        if sampled.0 > source.0 || sampled.1 > source.1 {
            return Err(ImageDecodeError::InvalidGeometry);
        }
        RgbaDecodeLayout::new(sampled.0, sampled.1, self.max_output_bytes)
    }
}

/// Nonempty half-open bounds in native output coordinates after subsampling.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImageCrop {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[cfg(any(target_os = "android", test))]
impl ImageCrop {
    fn dimensions(self, (width, height): (i32, i32)) -> Result<(i32, i32), ImageDecodeError> {
        if self.left < 0
            || self.top < 0
            || self.right <= self.left
            || self.bottom <= self.top
            || self.right > width
            || self.bottom > height
        {
            return Err(ImageDecodeError::InvalidCrop);
        }
        Ok((self.right - self.left, self.bottom - self.top))
    }
}

/// Channel codes from Android's packed RGBA_1010102 format. Alpha has
/// only four representable values; these are not 8-bit samples or nits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackedRgba10 {
    pub red: u16,
    pub green: u16,
    pub blue: u16,
    pub alpha: u8,
}

impl PackedRgba10 {
    /// Explicit numeric packing from IEEE binary16 RGBA channel words.
    /// Clamp finite values to \[0,1\], use ties-to-even rounding, map NaNs
    /// to zero and infinities to the corresponding endpoint. This is not
    /// color management, alpha association, tone mapping or decoder fallback.
    pub const fn word_from_f16([r, g, b, a]: [u16; 4]) -> u32 {
        quantize_half_rgb10(r)
            | (quantize_half_rgb10(g) << 10)
            | (quantize_half_rgb10(b) << 20)
            | (quantize_half_alpha2(a) << 30)
    }

    pub const fn from_word(word: u32) -> Self {
        Self {
            red: (word & 0x3ff) as u16,
            green: ((word >> 10) & 0x3ff) as u16,
            blue: ((word >> 20) & 0x3ff) as u16,
            alpha: (word >> 30) as u8,
        }
    }
}

const fn quantize_half_rgb10(bits: u16) -> u32 {
    // The positive binary16 encodings are ordered numerically up to +inf.
    // Negative values and NaNs map to zero; values below the first
    // half-code rounding to 1 (0x1002) include every subnormal.
    if bits < 0x1002 || bits > 0x7c00 {
        return 0;
    }
    if bits >= 0x3bff {
        return 1023;
    }
    let shift = 25 - (bits >> 10) as u32;
    let significand = 1024 + (bits & 0x3ff) as u32;
    let product = significand * 1023;
    let whole = product >> shift;
    // Round once, ties-to-even: bias by half minus one, then add one
    // only for odd integer parts (an exact tie rounds toward even).
    (product + (1_u32 << (shift - 1)) - 1 + (whole & 1)) >> shift
}

const fn quantize_half_alpha2(bits: u16) -> u32 {
    // First positive half-codes rounding to 1, 2 and 3, respectively:
    // ceil in binary16 at 1/6, exact 1/2 (odd-to-even tie), and
    // strictly above 5/6 (even-to-odd tie excluded). Infinity clamps.
    if bits > 0x7c00 {
        return 0;
    }
    (bits >= 0x3156) as u32 + (bits >= 0x3800) as u32 + (bits >= 0x3aab) as u32
}

// The const public packer stays arithmetic. Large decoded pixel copies
// reuse the exact precomputed nontrivial positive RGB range: about 22 KiB,
// rather than a full 65,536-entry table. Clamp/NaN and alpha handling use
// the same numeric rules as the arithmetic packer.
#[cfg(any(target_os = "android", test))]
const RGB10_FIRST: u16 = 0x1002;
#[cfg(any(target_os = "android", test))]
const RGB10_CLAMP: u16 = 0x3bff;
#[cfg(any(target_os = "android", test))]
const RGB10_TABLE_LEN: usize = (RGB10_CLAMP - RGB10_FIRST) as usize;
#[cfg(any(target_os = "android", test))]
static RGB10_TABLE: [u16; RGB10_TABLE_LEN] = {
    let mut table = [0; RGB10_TABLE_LEN];
    let mut i = 0;
    while i < RGB10_TABLE_LEN {
        table[i] = quantize_half_rgb10(RGB10_FIRST + i as u16) as u16;
        i += 1;
    }
    table
};

#[cfg(any(target_os = "android", test))]
#[inline]
fn quantize_half_rgb10_bulk(bits: u16) -> u32 {
    if !(RGB10_FIRST..=0x7c00).contains(&bits) {
        return 0;
    }
    if bits >= RGB10_CLAMP {
        return 1023;
    }
    u32::from(RGB10_TABLE[usize::from(bits - RGB10_FIRST)])
}

#[cfg(any(target_os = "android", test))]
#[inline]
fn pack_half_bulk([r, g, b, a]: [u16; 4]) -> u32 {
    if r | g | b == 0 {
        return quantize_half_alpha2(a) << 30;
    }
    quantize_half_rgb10_bulk(r)
        | (quantize_half_rgb10_bulk(g) << 10)
        | (quantize_half_rgb10_bulk(b) << 20)
        | (quantize_half_alpha2(a) << 30)
}

#[cfg(any(target_os = "android", test))]
const DENSE_TABLE_LEN: usize = 0x4000;
#[cfg(any(target_os = "android", test))]
static DENSE_TABLE: [u16; DENSE_TABLE_LEN] = {
    let mut table = [0; DENSE_TABLE_LEN];
    let mut i = 0;
    while i < DENSE_TABLE_LEN {
        table[i] = quantize_half_rgb10(i as u16) as u16;
        i += 1;
    }
    table
};

#[cfg(any(target_os = "android", test))]
#[inline]
fn quantize_dense_rgb10(bits: u16) -> u32 {
    if bits < DENSE_TABLE_LEN as u16 {
        u32::from(DENSE_TABLE[bits as usize])
    } else {
        1023 * u32::from(bits <= 0x7c00)
    }
}

#[cfg(any(target_os = "android", test))]
#[inline]
fn pack_dense([r, g, b, a]: [u16; 4]) -> u32 {
    let rgb = r | g | b;
    let alpha = quantize_half_alpha2(a) << 30;
    if rgb < DENSE_TABLE_LEN as u16 {
        if r == g && r == b {
            return (u32::from(DENSE_TABLE[r as usize]) * 0x0010_0401) | alpha;
        }
        return u32::from(DENSE_TABLE[r as usize])
            | (u32::from(DENSE_TABLE[g as usize]) << 10)
            | (u32::from(DENSE_TABLE[b as usize]) << 20) | alpha;
    }
    quantize_dense_rgb10(r)
        | (quantize_dense_rgb10(g) << 10)
        | (quantize_dense_rgb10(b) << 20)
        | alpha
}


// The second, bounded table is used only by the dense contiguous path.
// Preserve the original packing loop (and its compiler vectorization)
// for caller-padded rows and for the rest of an image after its first
// black pixel. Dense packing and its gate are a single pass.
#[cfg(any(target_os = "android", test))]
fn dense_rgb_layout(words: usize, width: usize, stride: usize, output_stride: usize) -> bool {
    words >= 1024 && width == stride && width == output_stride
}

// Pack until the first word with zero RGB and return how many were packed.
// Callers finish the rest with `pack_half_bulk`; both give identical words.
#[cfg(any(target_os = "android", test))]
#[inline(never)]
fn pack_dense_prefix(words: &[u64], output: &mut [u32]) -> usize {
    const RGB_MASK: u64 = if cfg!(target_endian = "little") { 0x0000_ffff_ffff_ffff } else { 0xffff_ffff_ffff_0000 };
    for (index, (dst, &word)) in output.iter_mut().zip(words).enumerate() {
        if word & RGB_MASK == 0 {
            return index;
        }
        *dst = pack_dense(f16_channel_words(word));
    }
    words.len().min(output.len())
}

#[cfg(any(target_os = "android", test))]
fn f16_channel_words(word: u64) -> [u16; 4] {
    let bytes = word.to_ne_bytes();
    core::array::from_fn(|channel| {
        let i = channel * 2;
        u16::from_ne_bytes([bytes[i], bytes[i + 1]])
    })
}


/// Interpretation of decoded RGBA samples.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodedColorSpace {
    /// The Android decoder selected its default output. Do not assume sRGB.
    Native,
    /// Explicitly converted by Android to sRGB.
    Srgb,
    /// Explicitly converted by Android to Display P3 with its transfer curve.
    DisplayP3,
    /// Extended-range linear sRGB (scRGB linear), not gamma encoded.
    ExtendedLinearSrgb,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageDecodeTargetSpace {
    Srgb,
    DisplayP3,
    ExtendedLinearSrgb,
}

#[cfg(target_os = "android")]
impl DecodedColorSpace {
    fn explicit_dataspace(self) -> Option<i32> {
        match self {
            Self::Native => None,
            Self::Srgb => Some(142_671_872),
            Self::DisplayP3 => Some(143_261_696),
            Self::ExtendedLinearSrgb => Some(406_913_024),
        }
    }
}

/// Relationship between RGB and alpha in the returned RGBA samples.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodedAlphaMode {
    Premultiplied,
    Straight,
}

/// Interpretation of successfully written native hardware-buffer pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodedHardwareRgba {
    pub color_space: DecodedColorSpace,
    pub alpha_mode: DecodedAlphaMode,
}

/// How Android disposes of the encoded frame before showing its successor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnimatedFrameDisposal { Keep, RestoreBackground, RestorePrevious, Unrecognized(i32) }

/// How Android combines this encoded frame with the prior composited image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnimatedFrameBlend { Replace, SourceOver, Unrecognized(i32) }

/// Half-open bounds in the original encoded animation canvas.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EncodedAnimationFrameRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AnimatedFrameMetadata {
    pub source_width: i32,
    pub source_height: i32,
    /// Half-open encoded canvas rectangle, not a composited output-damage rect.
    pub source_rect: EncodedAnimationFrameRect,
    pub disposal: AnimatedFrameDisposal,
    pub blend: AnimatedFrameBlend,
    /// Whether this encoded rectangle may contain alpha, not a pixel scan.
    pub may_have_alpha_in_rect: bool,
}

/// Up to two conservative rectangles in the encoded canvas. Account for
/// sampling, crop and filters before applying them to decoded output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AnimatedSourceDamage {
    regions: [EncodedAnimationFrameRect; 2],
    count: usize,
}

impl AnimatedSourceDamage {
    pub fn regions(&self) -> &[EncodedAnimationFrameRect] { &self.regions[..self.count] }

    #[cfg(any(target_os = "android", test))]
    fn after(current: AnimatedFrameMetadata, previous: Option<AnimatedFrameMetadata>) -> Self {
        let empty = EncodedAnimationFrameRect { left: 0, top: 0, right: 0, bottom: 0 };
        let mut damage = Self { regions: [empty; 2], count: 0 };
        let Some(previous) = previous.filter(|previous| {
            previous.source_width == current.source_width
                && previous.source_height == current.source_height
                && !matches!(previous.disposal, AnimatedFrameDisposal::Unrecognized(_))
                && !matches!(current.blend, AnimatedFrameBlend::Unrecognized(_))
        }) else {
            damage.push(EncodedAnimationFrameRect { right: current.source_width, bottom: current.source_height, ..empty });
            return damage;
        };
        // Android's disposal affects the previous rectangle before blending.
        if previous.disposal != AnimatedFrameDisposal::Keep {
            damage.push(previous.source_rect);
        }
        damage.push(current.source_rect);
        damage
    }

    #[cfg(any(target_os = "android", test))]
    fn push(&mut self, region: EncodedAnimationFrameRect) {
        if region.left < region.right && region.top < region.bottom && !self.regions().contains(&region) {
            self.regions[self.count] = region;
            self.count += 1;
        }
    }
}

#[cfg(test)]
#[test]
fn animated_damage_keeps_disjoint_restore_and_update_regions() {
    let left = EncodedAnimationFrameRect { left: 0, top: 0, right: 1, bottom: 2 };
    let right = EncodedAnimationFrameRect { left: 7, top: 7, right: 8, bottom: 8 };
    let older = validate_animation_metadata([8, 8], left, 3, 1, true).unwrap();
    let next = validate_animation_metadata([8, 8], right, 1, 2, false).unwrap();
    let full = EncodedAnimationFrameRect { left: 0, top: 0, right: 8, bottom: 8 };
    assert_eq!(AnimatedSourceDamage::after(next, Some(older)).regions(), &[left, right]);
    assert_eq!(AnimatedSourceDamage::after(next, None).regions(), &[full]);
    assert_eq!(AnimatedSourceDamage::after(next,
        Some(AnimatedFrameMetadata { disposal: AnimatedFrameDisposal::Unrecognized(99), ..older })).regions(), &[full]);
    assert_eq!(AnimatedSourceDamage::after(next,
        Some(AnimatedFrameMetadata { disposal: AnimatedFrameDisposal::Keep, ..older })).regions(), &[right]);
    assert_eq!(AnimatedSourceDamage::after(older, Some(older)).regions(), &[left]);
}

#[cfg(any(target_os = "android", test))]
fn validate_animation_metadata(
    [width, height]: [i32; 2], rect: EncodedAnimationFrameRect, disposal: i32, blend: i32, alpha: bool,
) -> Result<AnimatedFrameMetadata, ImageDecodeError> {
    if width <= 0 || height <= 0 || rect.left < 0 || rect.top < 0
        || rect.right < rect.left || rect.bottom < rect.top
        || rect.right > width || rect.bottom > height
    {
        return Err(ImageDecodeError::InvalidSourceFrameRect { rect, width, height });
    }
    Ok(AnimatedFrameMetadata {
        source_width: width, source_height: height, source_rect: rect,
        disposal: match disposal {
            1 => AnimatedFrameDisposal::Keep,
            2 => AnimatedFrameDisposal::RestoreBackground,
            3 => AnimatedFrameDisposal::RestorePrevious,
            code => AnimatedFrameDisposal::Unrecognized(code),
        },
        blend: match blend {
            1 => AnimatedFrameBlend::Replace,
            2 => AnimatedFrameBlend::SourceOver,
            code => AnimatedFrameBlend::Unrecognized(code),
        },
        may_have_alpha_in_rect: alpha,
    })
}

#[cfg(test)]
#[test]
fn animated_metadata_bounds_use_encoded_canvas_and_preserve_unknown_modes() {
    let rect = EncodedAnimationFrameRect { left: 1, top: 2, right: 4, bottom: 3 };
    let frame = validate_animation_metadata([4, 3], rect, 3, 2, true).unwrap();
    assert_eq!(frame.source_rect, rect);
    assert_eq!(frame.disposal, AnimatedFrameDisposal::RestorePrevious);
    assert_eq!(frame.blend, AnimatedFrameBlend::SourceOver);
    assert!(frame.may_have_alpha_in_rect);
    let unknown = validate_animation_metadata([4, 3], rect, 29, 41, false).unwrap();
    assert_eq!(unknown.disposal, AnimatedFrameDisposal::Unrecognized(29));
    assert_eq!(unknown.blend, AnimatedFrameBlend::Unrecognized(41));
    for bad in [EncodedAnimationFrameRect { left: -1, ..rect }, EncodedAnimationFrameRect { right: 0, ..rect },
        EncodedAnimationFrameRect { bottom: 4, ..rect }, EncodedAnimationFrameRect { top: 3, bottom: 2, ..rect }]
    {
        assert_eq!(validate_animation_metadata([4, 3], bad, 1, 1, false),
            Err(ImageDecodeError::InvalidSourceFrameRect { rect: bad, width: 4, height: 3 }));
    }
}

/// Number of repeats *after* the first play-through. Does not auto-loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnimatedImageRepeat {
    Finite(u32),
    Infinite,
}

#[cfg(target_os = "android")]
mod android {
    use super::{
        AnimatedFrameMetadata, AnimatedSourceDamage, AnimatedImageRepeat, DecodedAlphaMode, DecodedColorSpace, DecodedHardwareRgba, ImageCrop,
        EncodedAnimationFrameRect, validate_animation_metadata,
        ImageDecodeError, ImageDecodeOptions, ImageDecodeTargetSpace, PackedRgba10, RgbaDecodeLayout,
        SampledImageDecode, ImageHeaderAlpha, ImageDecoderHeaderInfo, header_size_within_limit, pack_half_bulk, dense_rgb_layout, pack_dense_prefix, f16_channel_words,
    };
    use crate::native::{HardwareWrite, PixelFormat};
    use crate::raw::android::Asset;
    use core::{
        ffi::{c_char, c_void, CStr},
        marker::PhantomData,
        ptr::NonNull,
    };
    use std::{
        fs::File,
        io::{Seek, SeekFrom},
        os::fd::AsRawFd,
        rc::Rc,
        sync::OnceLock,
        time::Duration,
    };

    type Open = unsafe extern "C" fn(*const c_void, usize, *mut *mut c_void) -> i32;
    type OpenFd = unsafe extern "C" fn(i32, *mut *mut c_void) -> i32;
    type OpenAsset = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> i32;
    type Delete = unsafe extern "C" fn(*mut c_void);
    type Header = unsafe extern "C" fn(*const c_void) -> *const c_void;
    type Dimension = unsafe extern "C" fn(*const c_void) -> i32;
    type HeaderMime = unsafe extern "C" fn(*const c_void) -> *const c_char;
    type SetFormat = unsafe extern "C" fn(*mut c_void, i32) -> i32;
    type ComputeSample = unsafe extern "C" fn(*const c_void, i32, *mut i32, *mut i32) -> i32;
    type SetTarget = unsafe extern "C" fn(*mut c_void, i32, i32) -> i32;
    const _: () = {
        assert!(core::mem::size_of::<ImageCrop>() == 16);
        assert!(core::mem::align_of::<ImageCrop>() == 4);
        assert!(core::mem::offset_of!(ImageCrop, bottom) == 12);
    };
    type SetAlpha = unsafe extern "C" fn(*mut c_void, bool) -> i32;
    type SetCrop = unsafe extern "C" fn(*mut c_void, ImageCrop) -> i32;
    type MinStride = unsafe extern "C" fn(*mut c_void) -> usize;
    type Decode = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, usize) -> i32;

    type IsAnimated = unsafe extern "C" fn(*mut c_void) -> bool;
    type AnimationOp = unsafe extern "C" fn(*mut c_void) -> i32;
    type NewFrameInfo = unsafe extern "C" fn() -> *mut c_void;
    type GetFrameInfo = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;
    type FrameDuration = unsafe extern "C" fn(*const c_void) -> i64;
    type FrameRect = unsafe extern "C" fn(*const c_void) -> EncodedAnimationFrameRect;
    const _: () = {
        assert!(core::mem::size_of::<EncodedAnimationFrameRect>() == 16);
        assert!(core::mem::align_of::<EncodedAnimationFrameRect>() == 4);
        assert!(core::mem::offset_of!(EncodedAnimationFrameRect, bottom) == 12);
    };
    type FrameAlpha = unsafe extern "C" fn(*const c_void) -> bool;

    #[derive(Clone, Copy)]
    struct FrameMetadataApi {
        rect: FrameRect,
        alpha: FrameAlpha,
        disposal: Dimension,
        blend: Dimension,
    }

    struct AnimationApi {
        animated: IsAnimated,
        repeat: AnimationOp,
        advance: AnimationOp,
        rewind: AnimationOp,
        create_info: NewFrameInfo,
        delete_info: Delete,
        get_info: GetFrameInfo,
        duration: FrameDuration,
        metadata: Option<FrameMetadataApi>,
    }

    struct Api {
        open: Open,
        open_asset: Option<OpenAsset>,
        open_fd: Option<OpenFd>,
        delete: Delete,
        header: Header,
        width: Dimension,
        height: Dimension,
        header_mime: Option<HeaderMime>,
        header_alpha: Option<Dimension>,
        header_bitmap_format: Option<Dimension>,
        header_data_space: Option<Dimension>,
        set_format: SetFormat,
        set_dataspace: Option<SetFormat>,
        set_alpha: Option<SetAlpha>,
        compute_sample: Option<ComputeSample>,
        set_target: Option<SetTarget>,
        set_crop: Option<SetCrop>,
        min_stride: MinStride,
        decode: Decode,
        animation: Option<AnimationApi>,
    }

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }

    fn api() -> Result<&'static Api, ImageDecodeError> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| {
            let lib = NonNull::new(unsafe { dlopen(c"libjnigraphics.so".as_ptr(), 2) })?;
            struct Loaded(NonNull<c_void>);
            impl Drop for Loaded {
                fn drop(&mut self) {
                    unsafe { dlclose(self.0.as_ptr()) };
                }
            }
            let guard = Loaded(lib);
            macro_rules! sym {
                ($name:expr, $kind:ty) => {{
                    let symbol = NonNull::new(unsafe { dlsym(lib.as_ptr(), $name.as_ptr()) })?;
                    unsafe { core::mem::transmute::<*mut c_void, $kind>(symbol.as_ptr()) }
                }};
            }
            macro_rules! opt_sym {
                ($name:expr, $kind:ty) => {{
                    NonNull::new(unsafe { dlsym(lib.as_ptr(), $name.as_ptr()) }).map(
                        |symbol| unsafe {
                            core::mem::transmute::<*mut c_void, $kind>(symbol.as_ptr())
                        },
                    )
                }};
            }
            let animation = (|| {
                Some(AnimationApi {
                    animated: opt_sym!(c"AImageDecoder_isAnimated", IsAnimated)?,
                    repeat: opt_sym!(c"AImageDecoder_getRepeatCount", AnimationOp)?,
                    advance: opt_sym!(c"AImageDecoder_advanceFrame", AnimationOp)?,
                    rewind: opt_sym!(c"AImageDecoder_rewind", AnimationOp)?,
                    create_info: opt_sym!(c"AImageDecoderFrameInfo_create", NewFrameInfo)?,
                    delete_info: opt_sym!(c"AImageDecoderFrameInfo_delete", Delete)?,
                    get_info: opt_sym!(c"AImageDecoder_getFrameInfo", GetFrameInfo)?,
                    duration: opt_sym!(c"AImageDecoderFrameInfo_getDuration", FrameDuration)?,
                    metadata: (|| Some(FrameMetadataApi {
                        rect: opt_sym!(c"AImageDecoderFrameInfo_getFrameRect", FrameRect)?,
                        alpha: opt_sym!(c"AImageDecoderFrameInfo_hasAlphaWithinBounds", FrameAlpha)?,
                        disposal: opt_sym!(c"AImageDecoderFrameInfo_getDisposeOp", Dimension)?,
                        blend: opt_sym!(c"AImageDecoderFrameInfo_getBlendOp", Dimension)?,
                    }))(),
                })
            })();
            let result = Api {
                open: sym!(c"AImageDecoder_createFromBuffer", Open),
                open_asset: NonNull::new(unsafe {
                    dlsym(lib.as_ptr(), c"AImageDecoder_createFromAAsset".as_ptr())
                })
                .map(|p| unsafe { core::mem::transmute::<*mut c_void, OpenAsset>(p.as_ptr()) }),
                open_fd: opt_sym!(c"AImageDecoder_createFromFd", OpenFd),
                delete: sym!(c"AImageDecoder_delete", Delete),
                header: sym!(c"AImageDecoder_getHeaderInfo", Header),
                width: sym!(c"AImageDecoderHeaderInfo_getWidth", Dimension),
                height: sym!(c"AImageDecoderHeaderInfo_getHeight", Dimension),
                header_mime: opt_sym!(c"AImageDecoderHeaderInfo_getMimeType", HeaderMime),
                header_alpha: opt_sym!(c"AImageDecoderHeaderInfo_getAlphaFlags", Dimension),
                header_bitmap_format: opt_sym!(c"AImageDecoderHeaderInfo_getAndroidBitmapFormat", Dimension),
                header_data_space: opt_sym!(c"AImageDecoderHeaderInfo_getDataSpace", Dimension),
                set_format: sym!(c"AImageDecoder_setAndroidBitmapFormat", SetFormat),
                set_dataspace: opt_sym!(c"AImageDecoder_setDataSpace", SetFormat),
                set_alpha: opt_sym!(c"AImageDecoder_setUnpremultipliedRequired", SetAlpha),
                compute_sample: opt_sym!(c"AImageDecoder_computeSampledSize", ComputeSample),
                set_target: opt_sym!(c"AImageDecoder_setTargetSize", SetTarget),
                set_crop: opt_sym!(c"AImageDecoder_setCrop", SetCrop),
                min_stride: sym!(c"AImageDecoder_getMinimumStride", MinStride),
                decode: sym!(c"AImageDecoder_decodeImage", Decode),
                animation,
            };
            // Function pointers are process-lifetime once resolved.
            core::mem::forget(guard);
            Some(result)
        })
        .as_ref()
        .ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder (Android 11, API 30)" })
    }

    fn check(operation: &'static str, status: i32) -> Result<(), ImageDecodeError> {
        if status == 0 {
            Ok(())
        } else {
            Err(ImageDecodeError::Native { operation, status })
        }
    }

    struct DecoderHandle {
        api: &'static Api,
        raw: NonNull<c_void>,
    }
    impl Drop for DecoderHandle {
        fn drop(&mut self) {
            unsafe { (self.api.delete)(self.raw.as_ptr()) };
        }
    }

    struct DecodePlan {
        options: SampledImageDecode,
        sample: i32,
        crop: Option<ImageCrop>,
    }

    impl DecodePlan {
        fn new(
            options: SampledImageDecode,
            crop: Option<ImageCrop>,
        ) -> Result<Self, ImageDecodeError> {
            Ok(Self {
                sample: options.checked_sample()?,
                options,
                crop,
            })
        }
    }

    /// Read Android image-header defaults without decoding a pixel buffer.
    /// The input is borrowed only for this call.
    /// `max_source_pixels` limits accepted dimensions, not work Android
    /// may already have done to parse the encoded input.
    pub fn probe_native_image_source_header(
        encoded: &[u8],
        max_source_pixels: u64,
    ) -> Result<ImageDecoderHeaderInfo, ImageDecodeError> {
        EncodedImageSource::open(encoded, max_source_pixels).map(|source| source.header)
    }

    impl DecoderHandle {
        fn source_header(&self, max_source_pixels: u64) -> Result<ImageDecoderHeaderInfo, ImageDecodeError> {
            let api = self.api;
            let (mime, alpha, bitmap_format, data_space) = (
                api.header_mime.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoderHeaderInfo_getMimeType" })?,
                api.header_alpha.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoderHeaderInfo_getAlphaFlags" })?,
                api.header_bitmap_format.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoderHeaderInfo_getAndroidBitmapFormat" })?,
                api.header_data_space.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoderHeaderInfo_getDataSpace" })?,
            );
            // SAFETY: the native header is borrowed from this live decoder.
            let header = unsafe { (api.header)(self.raw.as_ptr()) };
            if header.is_null() {
                return Err(ImageDecodeError::InvalidGeometry);
            }
            let (width, height) = header_size_within_limit(
                unsafe { (api.width)(header) },
                unsafe { (api.height)(header) },
                max_source_pixels,
            )?;
            let mime = unsafe { mime(header) };
            if mime.is_null() {
                return Err(ImageDecodeError::InvalidSourceMime);
            }
            // SAFETY: the NDK returns a NUL-terminated MIME literal. Keep only
            // an owned text copy here, not a decoder- or library-bound pointer.
            let mime = unsafe { CStr::from_ptr(mime) }
                .to_str()
                .ok()
                .filter(|mime| !mime.is_empty() && mime.len() <= 127 && mime.is_ascii())
                .ok_or(ImageDecodeError::InvalidSourceMime)?;
            Ok(ImageDecoderHeaderInfo {
                width,
                height,
                mime: mime.into(),
                first_frame_alpha: ImageHeaderAlpha::from_native_flags(unsafe { alpha(header) }),
                default_bitmap_format: unsafe { bitmap_format(header) },
                default_data_space: crate::native::AndroidDataSpace::from_raw(unsafe {
                    data_space(header)
                }),
            })
        }
    }

    fn open_regular_file(
        file: &mut File, max_encoded_bytes: Option<u64>,
    ) -> Result<DecoderHandle, ImageDecodeError> {
        let metadata = file.metadata()
            .map_err(|error| ImageDecodeError::FileMetadataFailed(error.kind()))?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(ImageDecodeError::InvalidInput);
        }
        if max_encoded_bytes.is_some_and(|limit| metadata.len() > limit) {
            return Err(ImageDecodeError::ExceedsEncodedByteBudget);
        }
        let api = api()?;
        let open = api.open_fd.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_createFromFd" })?;
        file.seek(SeekFrom::Start(0))
            .map_err(|error| ImageDecodeError::FileSeekFailed(error.kind()))?;
        let mut raw = core::ptr::null_mut();
        // SAFETY: every caller keeps this live regular file borrowed until
        // the native decoder is dropped. Android borrows/duplicates the fd.
        check("AImageDecoder_createFromFd", unsafe { open(file.as_raw_fd(), &mut raw) })?;
        Ok(DecoderHandle { api, raw: NonNull::new(raw).ok_or(ImageDecodeError::InvalidInput)? })
    }

    /// Read codec dimensions and output defaults from one completed
    /// app-private standalone image. No pixels are decoded.
    /// The file is rewound before opening; the returned offset is unspecified.
    /// Use a private exclusive file description, not a clone of an active
    /// reader; Android may duplicate and share the seek position.
    /// The caller keeps the file immutable for the duration of the call.
    /// The encoded size and pixel count are admission limits, not limits on
    /// work the Android codec may do while reading a header.
    pub fn probe_native_image_source_header_from_file(
        file: &mut File, max_encoded_bytes: u64, max_source_pixels: u64,
    ) -> Result<ImageDecoderHeaderInfo, ImageDecodeError> {
        if max_encoded_bytes == 0 || max_source_pixels == 0 {
            return Err(ImageDecodeError::InvalidInput);
        }
        let decoder = open_regular_file(file, Some(max_encoded_bytes))?;
        decoder.source_header(max_source_pixels)
    }

    /// An Android decoder not yet configured for output, whose bytes stay
    /// borrowed. Inspect its source header, then consume the same handle
    /// to configure output without creating a second native decoder.
    #[doc(alias = "NativeImageSource")]
    #[doc(alias = "AImageDecoder")]
    pub struct EncodedImageSource<'encoded> {
        decoder: DecoderHandle,
        header: ImageDecoderHeaderInfo,
        _input: PhantomData<&'encoded [u8]>,
        _thread: PhantomData<Rc<()>>,
    }

    impl<'encoded> EncodedImageSource<'encoded> {
        /// Read the header and reject source geometry over the caller's limit.
        pub fn open(
            encoded: &'encoded [u8],
            max_source_pixels: u64,
        ) -> Result<Self, ImageDecodeError> {
            if encoded.is_empty() || max_source_pixels == 0 {
                return Err(ImageDecodeError::InvalidInput);
            }
            let api = api()?;
            let mut raw = core::ptr::null_mut();
            // SAFETY: the immutable source and out parameter live for this call,
            // and the owner keeps its borrow until the handle is dropped.
            check("AImageDecoder_createFromBuffer", unsafe {
                (api.open)(encoded.as_ptr().cast(), encoded.len(), &mut raw)
            })?;
            let decoder = DecoderHandle {
                api,
                raw: NonNull::new(raw).ok_or(ImageDecodeError::InvalidInput)?,
            };
            let header = decoder.source_header(max_source_pixels)?;
            Ok(Self {
                decoder,
                header,
                _input: PhantomData,
                _thread: PhantomData,
            })
        }

        pub fn header(&self) -> &ImageDecoderHeaderInfo {
            &self.header
        }

        /// Configure full-size premultiplied RGBA output on the same handle.
        pub fn into_rgba(
            self,
            max_output_bytes: usize,
        ) -> Result<ImageDecoder<'encoded>, ImageDecodeError> {
            if max_output_bytes == 0 {
                return Err(ImageDecodeError::InvalidInput);
            }
            ImageDecoder::configure(self.decoder, max_output_bytes, None)
        }

        /// Configure sampled and optionally cropped premultiplied RGBA
        /// output on this handle. The options may impose a stricter source
        /// cap than the one applied when opening.
        pub fn into_sampled_rgba(
            self,
            options: SampledImageDecode,
            crop: Option<ImageCrop>,
        ) -> Result<ImageDecoder<'encoded>, ImageDecodeError> {
            let plan = DecodePlan::new(options, crop)?;
            ImageDecoder::configure(self.decoder, options.max_output_bytes, Some(plan))
        }
    }

    /// Where [`ImageDecoder::new`] reads the encoded image. Each form stays
    /// borrowed until the decoder drops. `&[u8]`, `&mut Asset` and
    /// `&mut File` convert into it, so pass them directly.
    pub enum ImageSource<'encoded, 'asset> {
        /// Encoded bytes in memory.
        Bytes(&'encoded [u8]),
        /// An open APK asset, read as a seekable stream without copying it
        /// into Rust. It is rewound first; its cursor is unspecified after
        /// the decoder drops.
        Asset(&'encoded mut Asset<'asset>),
        /// An open, readable regular file, rewound first. Its final offset
        /// is unspecified. Do not seek or write through cloned handles while
        /// the decoder lives; the platform may share the file offset.
        File(&'encoded mut File),
    }
    impl<'encoded> From<&'encoded [u8]> for ImageSource<'encoded, '_> {
        fn from(bytes: &'encoded [u8]) -> Self {
            Self::Bytes(bytes)
        }
    }
    impl<'encoded> From<&'encoded Vec<u8>> for ImageSource<'encoded, '_> {
        fn from(bytes: &'encoded Vec<u8>) -> Self {
            Self::Bytes(bytes)
        }
    }
    impl<'encoded, const N: usize> From<&'encoded [u8; N]> for ImageSource<'encoded, '_> {
        fn from(bytes: &'encoded [u8; N]) -> Self {
            Self::Bytes(bytes)
        }
    }
    impl<'encoded, 'asset> From<&'encoded mut Asset<'asset>> for ImageSource<'encoded, 'asset> {
        fn from(asset: &'encoded mut Asset<'asset>) -> Self {
            Self::Asset(asset)
        }
    }
    impl<'encoded> From<&'encoded mut File> for ImageSource<'encoded, '_> {
        fn from(file: &'encoded mut File) -> Self {
            Self::File(file)
        }
    }

    /// First-frame Android NDK image decoder. Open it with
    /// [`ImageDecoder::new`]. The input stays borrowed for its full
    /// lifetime. No Java Bitmap or extra Rust payload buffer.
    #[doc(alias = "NativeImageDecoder")]
    #[doc(alias = "AImageDecoder")]
    pub struct ImageDecoder<'encoded> {
        handle: DecoderHandle,
        layout: RgbaDecodeLayout,
        color_space: DecodedColorSpace,
        alpha_mode: DecodedAlphaMode,
        _input: PhantomData<&'encoded [u8]>,
        _thread: PhantomData<Rc<()>>,
    }
    impl<'encoded> ImageDecoder<'encoded> {
        /// Open a first-frame decoder for `source` (bytes, an APK asset or a
        /// regular file) with premultiplied RGBA8888 output, preserving the
        /// native decoder's color-space behavior. `options` sets the output
        /// size: full, sampled (a thumbnail) or sampled then cropped. Budgets
        /// bound caller output, not memory the Android codec may allocate
        /// internally.
        /// ```no_run
        /// # use lutin_android_bridge::native::{ImageDecoder, ImageDecodeOptions, ImageDecodeError};
        /// fn decode(png: &[u8]) -> Result<(), ImageDecodeError> {
        ///     let mut decoder = ImageDecoder::new(png, ImageDecodeOptions::full(4 << 20))?;
        ///     let layout = decoder.layout();
        ///     let mut pixels = vec![0u8; layout.required_bytes(layout.row_bytes())?];
        ///     let _image = decoder.decode_into(&mut pixels, layout.row_bytes())?;
        ///     Ok(())
        /// }
        /// ```
        #[doc(alias = "AImageDecoder")]
        #[doc(alias = "from_bytes")]
        #[doc(alias = "from_asset")]
        #[doc(alias = "from_file")]
        pub fn new<'asset>(
            source: impl Into<ImageSource<'encoded, 'asset>>,
            options: ImageDecodeOptions,
        ) -> Result<Self, ImageDecodeError>
        where
            'asset: 'encoded,
        {
            let (max_output_bytes, plan) = match options {
                ImageDecodeOptions::Full { max_output_bytes } => (max_output_bytes, None),
                ImageDecodeOptions::Sampled(sampled) => {
                    (sampled.max_output_bytes, Some(DecodePlan::new(sampled, None)?))
                }
                ImageDecodeOptions::Cropped(sampled, crop) => {
                    (sampled.max_output_bytes, Some(DecodePlan::new(sampled, Some(crop))?))
                }
            };
            match source.into() {
                ImageSource::Bytes(encoded) => Self::open_bytes(encoded, max_output_bytes, plan),
                ImageSource::Asset(asset) => Self::open_asset(asset, max_output_bytes, plan),
                ImageSource::File(file) => Self::open_file(file, max_output_bytes, plan),
            }
        }

        /// Same as [`ImageDecoder::new`] with [`ImageDecodeOptions::full`].
        #[deprecated(note = "use ImageDecoder::new(bytes, ImageDecodeOptions::full(max_output_bytes))")]
        pub fn from_bytes(
            encoded: &'encoded [u8],
            max_output_bytes: usize,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(encoded, ImageDecodeOptions::full(max_output_bytes))
        }

        /// Same as [`ImageDecoder::new`] with [`ImageDecodeOptions::Sampled`].
        #[deprecated(note = "use ImageDecoder::new(bytes, ImageDecodeOptions::Sampled(options))")]
        pub fn sampled_from_bytes(
            encoded: &'encoded [u8],
            options: SampledImageDecode,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(encoded, ImageDecodeOptions::Sampled(options))
        }

        /// Same as [`ImageDecoder::new`] with [`ImageDecodeOptions::Cropped`].
        #[deprecated(note = "use ImageDecoder::new(bytes, ImageDecodeOptions::Cropped(options, crop))")]
        pub fn cropped_from_bytes(
            encoded: &'encoded [u8],
            options: SampledImageDecode,
            crop: ImageCrop,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(encoded, ImageDecodeOptions::Cropped(options, crop))
        }

        fn open_bytes(
            encoded: &'encoded [u8],
            max_output_bytes: usize,
            sampled: Option<DecodePlan>,
        ) -> Result<Self, ImageDecodeError> {
            if encoded.is_empty() || max_output_bytes == 0 {
                return Err(ImageDecodeError::InvalidInput);
            }
            let api = api()?;
            let mut raw = core::ptr::null_mut();
            // SAFETY: immutable input storage is tied to the decoder lifetime.
            check("AImageDecoder_createFromBuffer", unsafe {
                (api.open)(encoded.as_ptr().cast(), encoded.len(), &mut raw)
            })?;
            Self::finish_open(api, raw, max_output_bytes, sampled)
        }

        /// Same as [`ImageDecoder::new`] over an asset with [`ImageDecodeOptions::full`].
        #[deprecated(note = "use ImageDecoder::new(asset, ImageDecodeOptions::full(max_output_bytes))")]
        pub fn from_asset(
            asset: &'encoded mut Asset<'_>,
            max_output_bytes: usize,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(asset, ImageDecodeOptions::full(max_output_bytes))
        }

        /// Same as [`ImageDecoder::new`] over an asset with [`ImageDecodeOptions::Sampled`].
        #[deprecated(note = "use ImageDecoder::new(asset, ImageDecodeOptions::Sampled(options))")]
        pub fn sampled_from_asset(
            asset: &'encoded mut Asset<'_>,
            options: SampledImageDecode,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(asset, ImageDecodeOptions::Sampled(options))
        }

        /// Same as [`ImageDecoder::new`] over an asset with [`ImageDecodeOptions::Cropped`].
        #[deprecated(note = "use ImageDecoder::new(asset, ImageDecodeOptions::Cropped(options, crop))")]
        pub fn cropped_from_asset(
            asset: &'encoded mut Asset<'_>,
            options: SampledImageDecode,
            crop: ImageCrop,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(asset, ImageDecodeOptions::Cropped(options, crop))
        }

        fn open_asset(
            asset: &'encoded mut Asset<'_>,
            max_output_bytes: usize,
            sampled: Option<DecodePlan>,
        ) -> Result<Self, ImageDecodeError> {
            if max_output_bytes == 0 {
                return Err(ImageDecodeError::InvalidInput);
            }
            let api = api()?;
            let open = api.open_asset.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_createFromAAsset" })?;
            asset
                .seek(SeekFrom::Start(0))
                .map_err(|_| ImageDecodeError::AssetSeekFailed)?;
            let mut raw = core::ptr::null_mut();
            // SAFETY: the exact live AAsset stays exclusively borrowed until
            // our decoder is deleted. Android does not own the AAsset handle.
            check("AImageDecoder_createFromAAsset", unsafe {
                open(asset.native_input_ptr().as_ptr(), &mut raw)
            })?;
            Self::finish_open(api, raw, max_output_bytes, sampled)
        }

        /// Same as [`ImageDecoder::new`] over a file with [`ImageDecodeOptions::full`].
        #[deprecated(note = "use ImageDecoder::new(file, ImageDecodeOptions::full(max_output_bytes))")]
        pub fn from_file(
            file: &'encoded mut File,
            max_output_bytes: usize,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(file, ImageDecodeOptions::full(max_output_bytes))
        }

        /// Same as [`ImageDecoder::new`] over a file with [`ImageDecodeOptions::Sampled`].
        #[deprecated(note = "use ImageDecoder::new(file, ImageDecodeOptions::Sampled(options))")]
        pub fn sampled_from_file(
            file: &'encoded mut File,
            options: SampledImageDecode,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(file, ImageDecodeOptions::Sampled(options))
        }

        /// Same as [`ImageDecoder::new`] over a file with [`ImageDecodeOptions::Cropped`].
        #[deprecated(note = "use ImageDecoder::new(file, ImageDecodeOptions::Cropped(options, crop))")]
        pub fn cropped_from_file(
            file: &'encoded mut File,
            options: SampledImageDecode,
            crop: ImageCrop,
        ) -> Result<Self, ImageDecodeError> {
            Self::new(file, ImageDecodeOptions::Cropped(options, crop))
        }

        fn open_file(
            file: &'encoded mut File,
            max_output_bytes: usize,
            sampled: Option<DecodePlan>,
        ) -> Result<Self, ImageDecodeError> {
            if max_output_bytes == 0 {
                return Err(ImageDecodeError::InvalidInput);
            }
            let handle = open_regular_file(file, None)?;
            Self::configure(handle, max_output_bytes, sampled)
        }

        fn finish_open(
            api: &'static Api,
            raw: *mut c_void,
            max_output_bytes: usize,
            sampled: Option<DecodePlan>,
        ) -> Result<Self, ImageDecodeError> {
            let handle = DecoderHandle {
                api,
                raw: NonNull::new(raw).ok_or(ImageDecodeError::InvalidInput)?,
            };
            Self::configure(handle, max_output_bytes, sampled)
        }

        fn configure(
            handle: DecoderHandle,
            max_output_bytes: usize,
            sampled: Option<DecodePlan>,
        ) -> Result<Self, ImageDecodeError> {
            let api = handle.api;
            let decoder = handle.raw.as_ptr();
            let header = unsafe { (api.header)(decoder) };
            if header.is_null() {
                return Err(ImageDecodeError::InvalidGeometry);
            }
            let width = unsafe { (api.width)(header) };
            let height = unsafe { (api.height)(header) };
            let layout = if let Some(DecodePlan {
                options,
                sample,
                crop,
            }) = sampled
            {
                options.check_source(width, height)?;
                let compute = api.compute_sample.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_computeSampledSize" })?;
                let target = api.set_target.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_setTargetSize" })?;
                let (mut out_width, mut out_height) = (0, 0);
                check("AImageDecoder_computeSampledSize", unsafe {
                    compute(decoder, sample, &mut out_width, &mut out_height)
                })?;
                let sampled = (out_width, out_height);
                if sampled.0 <= 0 || sampled.1 <= 0 || sampled.0 > width || sampled.1 > height {
                    return Err(ImageDecodeError::InvalidGeometry);
                }
                let layout = if let Some(crop) = crop {
                    let (w, h) = crop.dimensions(sampled)?;
                    RgbaDecodeLayout::new(w, h, options.max_output_bytes)?
                } else {
                    options.layout((width, height), sampled)?
                };
                if (width, height) != sampled {
                    check("AImageDecoder_setTargetSize", unsafe {
                        target(decoder, out_width, out_height)
                    })?;
                }
                if let Some(crop) = crop {
                    let set = api.set_crop.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_setCrop" })?;
                    // SAFETY: exact by-value ARect ABI and an in-bounds rectangle
                    // in the Android decoder's current target dimensions.
                    check("AImageDecoder_setCrop", unsafe { set(decoder, crop) })?;
                }
                layout
            } else {
                RgbaDecodeLayout::new(width, height, max_output_bytes)?
            };
            const RGBA_8888: i32 = 1;
            check("AImageDecoder_setAndroidBitmapFormat", unsafe {
                (api.set_format)(decoder, RGBA_8888)
            })?;
            if unsafe { (api.min_stride)(decoder) } != layout.row_bytes() {
                return Err(ImageDecodeError::InvalidGeometry);
            }
            Ok(Self {
                handle,
                layout,
                color_space: DecodedColorSpace::Native,
                alpha_mode: DecodedAlphaMode::Premultiplied,
                _input: PhantomData,
                _thread: PhantomData,
            })
        }

        pub fn layout(&self) -> RgbaDecodeLayout {
            self.layout
        }

        /// Select Android's explicit sRGB transform without a Rust heap
        /// image or a second pixel pass. If native configuration fails, the
        /// consumed decoder is dropped rather than returned in an unknown state.
        pub fn into_srgb(self) -> Result<Self, ImageDecodeError> {
            self.into_target_space(ImageDecodeTargetSpace::Srgb)
        }

        /// Select an explicit native decode target. Extended linear sRGB
        /// can only be requested on the floating-point output type below;
        /// a byte-format consumer must not silently clamp that range.
        pub fn into_target_space(
            self,
            target: ImageDecodeTargetSpace,
        ) -> Result<Self, ImageDecodeError> {
            if target == ImageDecodeTargetSpace::ExtendedLinearSrgb {
                return Err(ImageDecodeError::TargetSpaceRequiresF16);
            }
            self.select_native_space(target)
        }

        fn select_native_space(
            mut self,
            target: ImageDecodeTargetSpace,
        ) -> Result<Self, ImageDecodeError> {
            let space = match target {
                ImageDecodeTargetSpace::Srgb => DecodedColorSpace::Srgb,
                ImageDecodeTargetSpace::DisplayP3 => DecodedColorSpace::DisplayP3,
                ImageDecodeTargetSpace::ExtendedLinearSrgb => DecodedColorSpace::ExtendedLinearSrgb,
            };
            if self.color_space != space {
                self.apply_native_dataspace(
                    space
                        .explicit_dataspace()
                        .ok_or(ImageDecodeError::InvalidInput)?,
                )?;
                self.color_space = space;
            }
            Ok(self)
        }

        fn apply_native_dataspace(&self, dataspace: i32) -> Result<(), ImageDecodeError> {
            let set = self
                .handle
                .api
                .set_dataspace
                .ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_setDataSpace" })?;
            // SAFETY: sole decoder owner and one of the fixed public data spaces.
            check("AImageDecoder_setDataSpace", unsafe {
                set(self.handle.raw.as_ptr(), dataspace)
            })
        }

        /// Require native straight-alpha RGBA before decoding. Android can
        /// reject this when the selected scaling needs premultiplied samples.
        /// No fallback silently changes the requested alpha interpretation.
        pub fn into_straight_alpha(mut self) -> Result<Self, ImageDecodeError> {
            if self.alpha_mode == DecodedAlphaMode::Straight {
                return Ok(self);
            }
            let set = self
                .handle
                .api
                .set_alpha
                .ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_setUnpremultipliedRequired" })?;
            // SAFETY: sole owner of an API30+ first-frame decoder.
            check("AImageDecoder_setUnpremultipliedRequired", unsafe {
                set(self.handle.raw.as_ptr(), true)
            })?;
            self.alpha_mode = DecodedAlphaMode::Straight;
            Ok(self)
        }

        /// Require the native eight-byte RGBA_F16 output format. This keeps
        /// the existing source borrow, crop, target size and output budget
        /// but returns a separate type so bytes cannot be mistaken for RGBA8.
        pub fn into_f16(self) -> Result<F16ImageDecoder<'encoded>, ImageDecodeError> {
            let layout = RgbaDecodeLayout::with_pixel_bytes(
                self.layout.width as i32,
                self.layout.height as i32,
                self.layout.byte_limit,
                8,
            )?;
            const RGBA_F16: i32 = 9;
            self.apply_output_format(
                RGBA_F16,
                "AImageDecoder_setAndroidBitmapFormat RGBA_F16",
                layout,
            )?;
            Ok(F16ImageDecoder {
                inner: self,
                layout,
            })
        }

        /// Select Android's packed 10-bit RGB + 2-bit alpha format. Native
        /// decoder refusal is propagated; there is no conversion through RGBA8.
        pub fn into_rgba10(self) -> Result<PackedImageDecoder<'encoded>, ImageDecodeError> {
            const RGBA_1010102: i32 = 10;
            self.apply_output_format(
                RGBA_1010102,
                "AImageDecoder_setAndroidBitmapFormat RGBA_1010102",
                self.layout,
            )?;
            Ok(PackedImageDecoder { inner: self })
        }

        fn apply_output_format(
            &self,
            format: i32,
            operation: &'static str,
            layout: RgbaDecodeLayout,
        ) -> Result<(), ImageDecodeError> {
            let decoder = self.handle.raw.as_ptr();
            let api = self.handle.api;
            check(operation, unsafe { (api.set_format)(decoder, format) })?;
            // Preserve explicit choices, and fail rather than claiming a
            // color/alpha transform the platform cannot supply for this format.
            if let Some(dataspace) = self.color_space.explicit_dataspace() {
                self.apply_native_dataspace(dataspace)?;
            }
            if self.alpha_mode == DecodedAlphaMode::Straight {
                let set = api.set_alpha.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder_setUnpremultipliedRequired" })?;
                check("AImageDecoder_setUnpremultipliedRequired", unsafe {
                    set(decoder, true)
                })?;
            }
            if unsafe { (api.min_stride)(decoder) } != layout.row_bytes() {
                return Err(ImageDecodeError::InvalidGeometry);
            }
            Ok(())
        }

        /// Switch to sequential animation decoding. The exact same
        /// caller-owned storage is kept exclusively borrowed across dependent
        /// frames. Android handles disposal of previous frames by default.
        /// This can allocate Android-owned scratch memory; the output limit
        /// still bounds only the caller's pixel span.
        pub fn into_animation<'output>(
            self,
            destination: &'output mut [u8],
            stride: usize,
        ) -> Result<ImageAnimation<'encoded, 'output>, ImageDecodeError> {
            if self.alpha_mode != DecodedAlphaMode::Premultiplied {
                return Err(ImageDecodeError::AnimationRequiresPremultipliedAlpha);
            }
            let required = self.layout.required_bytes(stride)?;
            let output = destination
                .get_mut(..required)
                .ok_or(ImageDecodeError::DestinationTooSmall { required })?;
            let api = self
                .handle
                .api
                .animation
                .as_ref()
                .ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder animation calls (Android 12, API 31)" })?;
            let decoder = self.handle.raw.as_ptr();
            if !unsafe { (api.animated)(decoder) } {
                return Err(ImageDecodeError::NotAnimated);
            }
            let repeat = match unsafe { (api.repeat)(decoder) } {
                i32::MAX => AnimatedImageRepeat::Infinite,
                n if n >= 0 => AnimatedImageRepeat::Finite(n as u32),
                status => {
                    return Err(ImageDecodeError::Native {
                        operation: "AImageDecoder_getRepeatCount",
                        status,
                    })
                }
            };
            check("AImageDecoder_rewind", unsafe { (api.rewind)(decoder) })?;
            let info = AnimationFrameInfo {
                raw: NonNull::new(unsafe { (api.create_info)() })
                    .ok_or(ImageDecodeError::FrameInfoAllocationFailed)?,
                delete: api.delete_info,
            };
            Ok(ImageAnimation {
                info,
                decoder: self,
                api,
                output,
                stride,
                repeat,
                state: AnimationState::First,
                source_dimensions: None,
                previous_damage_frame: None,
            })
        }

        /// Decode straight into matching RGBA8888 app hardware-buffer rows
        /// while its exclusive CPU write lock is held. No Rust pixel buffer
        /// is allocated. This does not publish the buffer or unlock/fence it.
        /// A native error may leave partial pixels; discard or fully rewrite
        /// them before making the allocation visible to consumers.
        pub fn decode_into_hardware(
            &mut self,
            destination: &mut HardwareWrite<'_>,
        ) -> Result<DecodedHardwareRgba, ImageDecodeError> {
            let layout = destination.layout();
            if layout.format() != PixelFormat::Rgba8888
                || layout.width() != self.layout.width()
                || layout.height() != self.layout.height()
            {
                return Err(ImageDecodeError::IncompatibleHardwareDestination);
            }
            let stride = layout.stride_bytes();
            let required = self.layout.required_bytes(stride)?;
            let output = destination
                .native_write_bytes(required)
                .ok_or(ImageDecodeError::IncompatibleHardwareDestination)?;
            // SAFETY: the lock guarantees exclusive packed CPU access. The NDK
            // writes to a checked span and need not read preexisting pixels.
            check("AImageDecoder_decodeImage AHardwareBuffer", unsafe {
                (self.handle.api.decode)(
                    self.handle.raw.as_ptr(),
                    output.as_mut_ptr().cast(),
                    stride,
                    required,
                )
            })?;
            Ok(DecodedHardwareRgba {
                color_space: self.color_space,
                alpha_mode: self.alpha_mode,
            })
        }

        /// Decode directly into the declared visible output span. Invalid
        /// destination geometry is rejected before the native decode. A
        /// native decode error can leave partial bytes but returns no view.
        pub fn decode_into<'output>(
            &mut self,
            destination: &'output mut [u8],
            stride: usize,
        ) -> Result<DecodedRgba<'output>, ImageDecodeError> {
            let required = self.layout.required_bytes(stride)?;
            let output = destination
                .get_mut(..required)
                .ok_or(ImageDecodeError::DestinationTooSmall { required })?;
            // SAFETY: output is uniquely borrowed, initialized and checked;
            // decoding is synchronous and cannot overlap borrowed source bytes.
            check("AImageDecoder_decodeImage", unsafe {
                (self.handle.api.decode)(
                    self.handle.raw.as_ptr(),
                    output.as_mut_ptr().cast(),
                    stride,
                    required,
                )
            })?;
            Ok(DecodedRgba {
                output,
                stride,
                layout: self.layout,
                color_space: self.color_space,
                alpha_mode: self.alpha_mode,
            })
        }
    }

    struct AnimationFrameInfo {
        raw: NonNull<c_void>,
        delete: Delete,
    }
    impl Drop for AnimationFrameInfo {
        fn drop(&mut self) {
            unsafe { (self.delete)(self.raw.as_ptr()) }
        }
    }

    #[derive(Clone, Copy)]
    enum AnimationState {
        First,
        Advance,
        Ended,
        Faulted,
    }

    /// Sequential native animation cursor. A returned frame borrows the
    /// cursor so the next decode cannot overwrite pixels still in use.
    #[doc(alias = "NativeImageAnimation")]
    #[doc(alias = "AImageDecoder_advanceFrame")]
    pub struct ImageAnimation<'encoded, 'output> {
        info: AnimationFrameInfo,
        decoder: ImageDecoder<'encoded>,
        api: &'static AnimationApi,
        output: &'output mut [u8],
        stride: usize,
        repeat: AnimatedImageRepeat,
        state: AnimationState,
        source_dimensions: Option<[i32; 2]>,
        previous_damage_frame: Option<AnimatedFrameMetadata>,
    }

    /// Composited pixels and display duration for one frame.
    #[doc(alias = "NativeAnimatedImageFrame")]
    #[doc(alias = "AImageDecoderFrameInfo")]
    pub struct AnimatedImageFrame<'frame> {
        pub duration: Duration,
        pub pixels: DecodedRgba<'frame>,
    }

    /// One animation frame with its metadata and source damage.
    #[doc(alias = "NativeAnimatedFrameUpdate")]
    #[doc(alias = "AImageDecoderFrameInfo")]
    pub struct AnimatedFrameUpdate<'frame> {
        pub frame: AnimatedImageFrame<'frame>,
        pub metadata: AnimatedFrameMetadata,
        pub source_damage: AnimatedSourceDamage,
    }

    impl ImageAnimation<'_, '_> {
        pub fn repeat(&self) -> AnimatedImageRepeat {
            self.repeat
        }

        /// Explicitly go back to the first frame, including after an error.
        pub fn rewind(&mut self) -> Result<(), ImageDecodeError> {
            self.previous_damage_frame = None;
            self.state = AnimationState::Faulted;
            check("AImageDecoder_rewind", unsafe {
                (self.api.rewind)(self.decoder.handle.raw.as_ptr())
            })?;
            self.state = AnimationState::First;
            Ok(())
        }

        /// Decode and yield the next frame, or None until explicitly rewound.
        /// A native error faults this cursor rather than exposing partial
        /// composited pixels or advancing across a broken frame dependency.
        pub fn next_frame(
            &mut self,
        ) -> Result<Option<AnimatedImageFrame<'_>>, ImageDecodeError> {
            Ok(self.next_with(|animation| {
                animation.previous_damage_frame = None;
                Ok(())
            })?.map(|(frame, ())| frame))
        }

        /// Decode the next composited frame and return its encoded-frame
        /// geometry and policy. Metadata is opt-in; unavailable getters do
        /// not advance the cursor or affect the ordinary decode path.
        pub fn next_frame_with_metadata(
            &mut self,
        ) -> Result<Option<(AnimatedImageFrame<'_>, AnimatedFrameMetadata)>, ImageDecodeError> {
            let metadata = self.api.metadata.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder frame info calls (Android 12, API 31)" })?;
            self.next_with(|animation| {
                animation.previous_damage_frame = None;
                animation.frame_metadata(metadata)
            })
        }

        /// Conservatively report source changes including the preceding
        /// frame's disposal. Use consecutively with a consumer that kept
        /// the prior composited frame. The first call, rewind, switching
        /// read modes, or unknown policy uses the full encoded canvas.
        pub fn next_frame_with_source_damage(
            &mut self,
        ) -> Result<Option<AnimatedFrameUpdate<'_>>, ImageDecodeError> {
            let metadata = self.api.metadata.ok_or(ImageDecodeError::DeviceUnsupported { requires: "AImageDecoder frame info calls (Android 12, API 31)" })?;
            let update = self.next_with(|animation| {
                let frame = animation.frame_metadata(metadata)?;
                let damage = AnimatedSourceDamage::after(frame, animation.previous_damage_frame.replace(frame));
                Ok((frame, damage))
            })?;
            Ok(update.map(|(frame, (metadata, source_damage))| AnimatedFrameUpdate {
                frame, metadata, source_damage,
            }))
        }

        fn frame_metadata(&mut self, metadata: FrameMetadataApi) -> Result<AnimatedFrameMetadata, ImageDecodeError> {
            let dimensions = match self.source_dimensions {
                Some(dimensions) => dimensions,
                None => {
                    let handle = &self.decoder.handle;
                    // SAFETY: the native header is borrowed from this live decoder.
                    let header = unsafe { (handle.api.header)(handle.raw.as_ptr()) };
                    if header.is_null() { return Err(ImageDecodeError::InvalidGeometry); }
                    // SAFETY: a non-null header obtained from the same handle.
                    let dimensions = unsafe { [(handle.api.width)(header), (handle.api.height)(header)] };
                    self.source_dimensions = Some(dimensions);
                    dimensions
                }
            };
            let frame = self.info.raw.as_ptr();
            // SAFETY: populated by the successful getFrameInfo call in next_with.
            let (rect, disposal, blend, alpha) = unsafe {
                ((metadata.rect)(frame), (metadata.disposal)(frame), (metadata.blend)(frame),
                 (metadata.alpha)(frame))
            };
            validate_animation_metadata(dimensions, rect, disposal, blend, alpha)
        }

        fn next_with<T>(
            &mut self, inspect: impl FnOnce(&mut Self) -> Result<T, ImageDecodeError>,
        ) -> Result<Option<(AnimatedImageFrame<'_>, T)>, ImageDecodeError> {
            let decoder = self.decoder.handle.raw.as_ptr();
            match self.state {
                AnimationState::Ended => return Ok(None),
                AnimationState::Faulted => return Err(ImageDecodeError::AnimationFaulted),
                AnimationState::First => self.state = AnimationState::Faulted,
                AnimationState::Advance => {
                    self.state = AnimationState::Faulted;
                    let status = unsafe { (self.api.advance)(decoder) };
                    const FINISHED: i32 = -10;
                    if status == FINISHED {
                        self.state = AnimationState::Ended;
                        return Ok(None);
                    }
                    check("AImageDecoder_advanceFrame", status)?;
                }
            }
            check("AImageDecoder_getFrameInfo", unsafe {
                (self.api.get_info)(decoder, self.info.raw.as_ptr())
            })?;
            let nanos = unsafe { (self.api.duration)(self.info.raw.as_ptr()) };
            let duration = u64::try_from(nanos)
                .map(Duration::from_nanos)
                .map_err(|_| ImageDecodeError::InvalidFrameDuration(nanos))?;
            let metadata = inspect(self)?;
            let pixels = self.decoder.decode_into(self.output, self.stride)?;
            self.state = AnimationState::Advance;
            Ok(Some((AnimatedImageFrame { duration, pixels }, metadata)))
        }
    }

    /// First-frame packed 10-bit decoder, separate from the byte RGBA and
    /// F16 decoder types. One aligned output word holds a native pixel.
    #[doc(alias = "NativePackedImageDecoder")]
    #[doc(alias = "AImageDecoder")]
    pub struct PackedImageDecoder<'encoded> {
        inner: ImageDecoder<'encoded>,
    }

    impl PackedImageDecoder<'_> {
        pub fn layout(&self) -> RgbaDecodeLayout {
            self.inner.layout
        }

        pub fn into_target_space(
            mut self,
            target: ImageDecodeTargetSpace,
        ) -> Result<Self, ImageDecodeError> {
            if target == ImageDecodeTargetSpace::ExtendedLinearSrgb {
                return Err(ImageDecodeError::TargetSpaceRequiresF16);
            }
            self.inner = self.inner.select_native_space(target)?;
            Ok(self)
        }

        pub fn decode_into<'output>(
            &mut self,
            destination: &'output mut [u32],
            stride: usize,
        ) -> Result<DecodedPackedRgba<'output>, ImageDecodeError> {
            let layout = self.inner.layout;
            let span = layout.required_bytes(stride)?;
            let output = destination
                .get_mut(..span / 4)
                .ok_or(ImageDecodeError::DestinationTooSmall { required: span })?;
            // SAFETY: unique aligned output covering the exact bounded span.
            check("AImageDecoder_decodeImage RGBA_1010102", unsafe {
                (self.inner.handle.api.decode)(
                    self.inner.handle.raw.as_ptr(),
                    output.as_mut_ptr().cast(),
                    stride,
                    span,
                )
            })?;
            Ok(DecodedPackedRgba {
                output,
                stride_words: stride / 4,
                layout,
                color_space: self.inner.color_space,
                alpha_mode: self.inner.alpha_mode,
            })
        }
    }

    pub struct DecodedPackedRgba<'output> {
        output: &'output [u32],
        stride_words: usize,
        layout: RgbaDecodeLayout,
        color_space: DecodedColorSpace,
        alpha_mode: DecodedAlphaMode,
    }

    impl DecodedPackedRgba<'_> {
        pub fn color_space(&self) -> DecodedColorSpace {
            self.color_space
        }
        pub fn alpha_mode(&self) -> DecodedAlphaMode {
            self.alpha_mode
        }
        pub fn row_words(&self, y: usize) -> Option<&[u32]> {
            if y >= self.layout.height() {
                return None;
            }
            let start = y * self.stride_words;
            self.output.get(start..start + self.layout.width())
        }
        pub fn pixel(&self, x: usize, y: usize) -> Option<PackedRgba10> {
            self.row_words(y)?
                .get(x)
                .copied()
                .map(PackedRgba10::from_word)
        }
    }

    /// First-frame half-float RGBA output into aligned caller storage.
    #[doc(alias = "NativeF16ImageDecoder")]
    #[doc(alias = "AImageDecoder")]
    pub struct F16ImageDecoder<'encoded> {
        inner: ImageDecoder<'encoded>,
        layout: RgbaDecodeLayout,
    }

    impl F16ImageDecoder<'_> {
        /// Select a native F16 color target, including extended linear
        /// sRGB. Android performs the transform, without a Rust pixel pass.
        pub fn into_target_space(
            mut self,
            target: ImageDecodeTargetSpace,
        ) -> Result<Self, ImageDecodeError> {
            self.inner = self.inner.select_native_space(target)?;
            Ok(self)
        }

        pub fn layout(&self) -> RgbaDecodeLayout {
            self.layout
        }

        /// Decode directly into exactly sized, exclusively CPU-locked
        /// Android RGBA_F16 storage. Opt into alignment, span and native
        /// format checks; this performs no alternate format or pixel copy.
        pub fn decode_hardware(
            &mut self,
            destination: &mut HardwareWrite<'_>,
        ) -> Result<DecodedHardwareRgba, ImageDecodeError> {
            let layout = destination.layout();
            if layout.format() != PixelFormat::RgbaF16
                || (layout.width(), layout.height()) != (self.layout.width(), self.layout.height())
            {
                return Err(ImageDecodeError::IncompatibleHardwareDestination);
            }
            let stride = layout.stride_bytes();
            let span = self.layout.required_bytes(stride)?;
            let bytes = destination.native_write_bytes(span)
                .ok_or(ImageDecodeError::IncompatibleHardwareDestination)?;
            if bytes.as_mut_ptr().align_offset(8) != 0 {
                return Err(ImageDecodeError::IncompatibleHardwareDestination);
            }
            // SAFETY: the target is exclusively CPU-mapped and provides
            // the complete checked native F16 span, stride and alignment.
            check("AImageDecoder_decodeImage RGBA_F16 hardware", unsafe {
                (self.inner.handle.api.decode)(
                    self.inner.handle.raw.as_ptr(), bytes.as_mut_ptr().cast(), stride, span,
                )
            })?;
            Ok(DecodedHardwareRgba {
                color_space: self.inner.color_space,
                alpha_mode: self.inner.alpha_mode,
            })
        }

        /// Each destination word has room for one 8-byte pixel. Stride
        /// remains in bytes, and both the limit and addressable span are
        /// checked before invoking the platform.
        pub fn decode_into<'output>(
            &mut self,
            destination: &'output mut [u64],
            stride: usize,
        ) -> Result<DecodedRgbaF16<'output>, ImageDecodeError> {
            let span = self.layout.required_bytes(stride)?;
            let output = destination
                .get_mut(..span / 8)
                .ok_or(ImageDecodeError::DestinationTooSmall { required: span })?;
            // SAFETY: initialized exclusive and aligned output; each native
            // pixel writes exactly two bytes per channel into the checked span.
            check("AImageDecoder_decodeImage RGBA_F16", unsafe {
                (self.inner.handle.api.decode)(
                    self.inner.handle.raw.as_ptr(),
                    output.as_mut_ptr().cast(),
                    stride,
                    span,
                )
            })?;
            Ok(DecodedRgbaF16 {
                output,
                stride_words: stride / 8,
                layout: self.layout,
                color_space: self.inner.color_space,
                alpha_mode: self.inner.alpha_mode,
            })
        }
    }

    /// Borrowed visible half-float pixels. Values are exact binary16 bits,
    /// not synthesized HDR/color data or converted Rust floating-point values.
    pub struct DecodedRgbaF16<'output> {
        output: &'output [u64],
        stride_words: usize,
        layout: RgbaDecodeLayout,
        color_space: DecodedColorSpace,
        alpha_mode: DecodedAlphaMode,
    }

    impl DecodedRgbaF16<'_> {
        pub fn color_space(&self) -> DecodedColorSpace {
            self.color_space
        }
        pub fn alpha_mode(&self) -> DecodedAlphaMode {
            self.alpha_mode
        }

        pub fn row_words(&self, y: usize) -> Option<&[u64]> {
            if y >= self.layout.height() {
                return None;
            }
            let start = y * self.stride_words;
            self.output.get(start..start + self.layout.width())
        }

        /// Explicitly pack visible F16 channel codes into caller-owned
        /// R10G10B10A2 words. It leaves padding alone and makes no promise
        /// about target color space or a changed alpha representation.
        /// Returns the number of addressable words including inter-row stride.
        pub fn write_packed_rgba10(&self, output: &mut [u32], stride_words: usize) -> Result<usize, ImageDecodeError> {
            let stride = stride_words.checked_mul(4).ok_or(ImageDecodeError::ExceedsOutputBudget)?;
            let layout = RgbaDecodeLayout::new(self.layout.width() as i32, self.layout.height() as i32, self.layout.byte_limit)?;
            let span = layout.required_bytes(stride)?;
            let output = output.get_mut(..span / 4)
                .ok_or(ImageDecodeError::DestinationTooSmall { required: span })?;
            // Contiguous visible source and destination have identical
            // pixel counts; never scan padding or alter the scalar row path.
            if self.output.len() == output.len() && dense_rgb_layout(
                self.output.len(), layout.width(), self.stride_words, stride_words,
            ) {
                let done = pack_dense_prefix(self.output, output);
                for (dst, word) in output[done..].iter_mut().zip(&self.output[done..]) {
                    *dst = pack_half_bulk(f16_channel_words(*word));
                }
                return Ok(span / 4);
            }
            for y in 0..layout.height() {
                let start = y * stride_words;
                let source = self.row_words(y).ok_or(ImageDecodeError::InvalidGeometry)?;
                for (dst, word) in output[start..start + layout.width()].iter_mut().zip(source) {
                    *dst = pack_half_bulk(f16_channel_words(*word));
                }
            }
            Ok(span / 4)
        }

        /// Pack numeric F16 codes directly into an exclusively CPU-locked,
        /// exactly sized Android R10G10B10A2 buffer. This allocates no
        /// temporary packed frame and does not initialize row padding.
        /// The caller still controls color interpretation and unlocks the buffer.
        pub fn write_hardware_rgba10(
            &self,
            destination: &mut HardwareWrite<'_>,
        ) -> Result<(), ImageDecodeError> {
            let layout = destination.layout();
            if layout.format() != PixelFormat::Rgba1010102
                || (layout.width(), layout.height()) != (self.layout.width(), self.layout.height())
            {
                return Err(ImageDecodeError::IncompatibleHardwareDestination);
            }
            let stride = layout.stride_bytes();
            let length = (layout.height() - 1).checked_mul(stride)
                .and_then(|offset| offset.checked_add(layout.row_bytes()))
                .ok_or(ImageDecodeError::ExceedsOutputBudget)?;
            if length > self.layout.byte_limit {
                return Err(ImageDecodeError::ExceedsOutputBudget);
            }
            let bytes = destination.native_write_bytes(length)
                .ok_or(ImageDecodeError::IncompatibleHardwareDestination)?;
            for y in 0..layout.height() {
                let start = y * stride;
                let source = self.row_words(y).ok_or(ImageDecodeError::InvalidGeometry)?;
                let row = &mut bytes[start..start + layout.row_bytes()];
                for (packed, source) in row.as_chunks_mut::<4>().0.iter_mut().zip(source) {
                    let word = pack_half_bulk(f16_channel_words(*source));
                    for (slot, byte) in packed.iter_mut().zip(word.to_le_bytes()) {
                        slot.write(byte);
                    }
                }
            }
            Ok(())
        }

        pub fn pixel_bits(&self, x: usize, y: usize) -> Option<[u16; 4]> {
            self.row_words(y)?.get(x).copied().map(f16_channel_words)
        }
    }
    /// Borrowed decoded visible rows; never includes row padding.
    pub struct DecodedRgba<'output> {
        output: &'output [u8],
        stride: usize,
        layout: RgbaDecodeLayout,
        color_space: DecodedColorSpace,
        alpha_mode: DecodedAlphaMode,
    }
    impl DecodedRgba<'_> {
        pub fn color_space(&self) -> DecodedColorSpace {
            self.color_space
        }

        pub fn alpha_mode(&self) -> DecodedAlphaMode {
            self.alpha_mode
        }

        pub fn row(&self, index: usize) -> Option<&[u8]> {
            if index >= self.layout.height() {
                return None;
            }
            let start = index * self.stride;
            self.output.get(start..start + self.layout.row_bytes())
        }
    }
}

/// Renamed to [`ImageDecoder`]; open it with [`ImageDecoder::new`].
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::ImageDecoder; open with ImageDecoder::new(source, options)")]
pub type NativeImageDecoder<'encoded> = ImageDecoder<'encoded>;
#[cfg(target_os = "android")]
pub use android::{
    DecodedPackedRgba, DecodedRgba, DecodedRgbaF16, AnimatedFrameUpdate, AnimatedImageFrame,
    F16ImageDecoder, ImageAnimation, ImageDecoder, ImageSource, EncodedImageSource, PackedImageDecoder,
    probe_native_image_source_header, probe_native_image_source_header_from_file,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_source_headers_preserve_alpha_and_bound_unsigned_area() {
        assert_eq!(ImageHeaderAlpha::from_native_flags(0), ImageHeaderAlpha::MayContainAlpha);
        assert_eq!(ImageHeaderAlpha::from_native_flags(1), ImageHeaderAlpha::Opaque);
        assert_eq!(ImageHeaderAlpha::from_native_flags(2), ImageHeaderAlpha::Other(2));
        assert_eq!(header_size_within_limit(3, 5, 15), Ok((3, 5)));
        assert_eq!(header_size_within_limit(i32::MAX, i32::MAX, u32::MAX.into()),
            Err(ImageDecodeError::ExceedsSourcePixelBudget));
        assert_eq!(header_size_within_limit(0, -1, u64::MAX),
            Err(ImageDecodeError::InvalidGeometry));
    }

    #[test]
    fn rejects_empty_unordered_and_outside_crop_rectangles() {
        let crop = ImageCrop {
            left: 2,
            top: 1,
            right: 5,
            bottom: 4,
        };
        assert_eq!(crop.dimensions((5, 4)), Ok((3, 3)));
        assert_eq!(crop.dimensions((4, 4)), Err(ImageDecodeError::InvalidCrop));
        assert_eq!(
            ImageCrop { top: -1, ..crop }.dimensions((5, 4)),
            Err(ImageDecodeError::InvalidCrop)
        );
        assert_eq!(
            ImageCrop { right: 2, ..crop }.dimensions((5, 4)),
            Err(ImageDecodeError::InvalidCrop)
        );
        assert_eq!(
            ImageCrop {
                left: i32::MIN,
                ..crop
            }
            .dimensions((5, 4)),
            Err(ImageDecodeError::InvalidCrop)
        );
    }

    #[test]
    fn packed_ten_bit_values_keep_low_red_and_top_alpha() {
        assert_eq!(
            PackedRgba10::from_word(0x8000_0fff),
            PackedRgba10 {
                red: 1023,
                green: 3,
                blue: 0,
                alpha: 2,
            }
        );
    }

    #[test]
    fn half_float_layout_requires_eight_bytes_per_pixel_and_exact_span() {
        let shape = RgbaDecodeLayout::with_pixel_bytes(3, 2, 56, 8).unwrap();
        assert_eq!(shape.row_bytes(), 24);
        assert_eq!(shape.required_bytes(24), Ok(48));
        assert_eq!(shape.required_bytes(32), Ok(56));
        assert_eq!(
            shape.required_bytes(28),
            Err(ImageDecodeError::InvalidStride)
        );
        assert_eq!(
            shape.required_bytes(40),
            Err(ImageDecodeError::ExceedsOutputBudget)
        );
    }

    #[test]
    fn checks_layout_stride_and_budget() {
        let shape = RgbaDecodeLayout::new(3, 2, 28).unwrap();
        assert_eq!(shape.required_bytes(12), Ok(24));
        assert_eq!(shape.required_bytes(16), Ok(28));
        assert_eq!(
            shape.required_bytes(11),
            Err(ImageDecodeError::InvalidStride)
        );
        assert_eq!(
            shape.required_bytes(13),
            Err(ImageDecodeError::InvalidStride)
        );
        assert_eq!(
            shape.required_bytes(20),
            Err(ImageDecodeError::ExceedsOutputBudget)
        );
        assert_eq!(
            RgbaDecodeLayout::new(3, 2, 23),
            Err(ImageDecodeError::ExceedsOutputBudget)
        );
        assert!(RgbaDecodeLayout::new(0, 4, 100).is_err());
        assert_eq!(
            shape.required_bytes(usize::MAX & !3),
            Err(ImageDecodeError::ExceedsOutputBudget)
        );
    }
    #[test]
    fn sampled_source_and_destination_have_independent_checked_budgets() {
        let options = SampledImageDecode {
            sample_size: 2,
            max_source_pixels: 192,
            max_output_bytes: 212,
        };
        assert_eq!(options.checked_sample(), Ok(2));
        assert_eq!(
            SampledImageDecode {
                sample_size: u32::MAX,
                ..options
            }
            .checked_sample(),
            Err(ImageDecodeError::InvalidInput)
        );
        assert_eq!(options.check_source(16, 12), Ok(()));
        assert_eq!(
            options.check_source(17, 12),
            Err(ImageDecodeError::ExceedsSourcePixelBudget)
        );
        assert_eq!(
            options.layout((16, 12), (8, 6)).unwrap().required_bytes(36),
            Ok(212)
        );
        assert_eq!(
            options.layout((16, 12), (17, 6)),
            Err(ImageDecodeError::InvalidGeometry)
        );
        assert_eq!(
            options.layout((16, 12), (0, 6)),
            Err(ImageDecodeError::InvalidGeometry)
        );
        assert_eq!(
            SampledImageDecode {
                max_output_bytes: 191,
                ..options
            }
            .layout((16, 12), (8, 6)),
            Err(ImageDecodeError::ExceedsOutputBudget)
        );
    }
}

#[cfg(test)]
#[test]
fn bulk_rgb10_table_preserves_every_half_code_and_packed_output() {
    for bits in 0..=u16::MAX {
        assert_eq!(quantize_half_rgb10_bulk(bits), quantize_half_rgb10(bits));
        assert_eq!(pack_half_bulk([0, 0, 0, bits]), PackedRgba10::word_from_f16([0, 0, 0, bits]));
        let channels = [bits, !bits, bits.rotate_left(3), bits];
        assert_eq!(pack_half_bulk(channels), PackedRgba10::word_from_f16(channels));
    }
    let mut state = 0x6ba2_98eeu32;
    for _ in 0..100_000 {
        let mut channels = [0; 4];
        for channel in &mut channels {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *channel = (state >> 16) as u16;
        }
        assert_eq!(pack_half_bulk(channels), PackedRgba10::word_from_f16(channels));
    }
}

#[cfg(test)]
#[test]
fn exact_half_quantization_matches_reference_for_all_bit_patterns() {
    for bits in 0..=u16::MAX {
        let e = i32::from((bits >> 10) & 31);
        let m = f64::from(bits & 1023);
        let unsigned = if e == 31 {
            if m == 0.0 { f64::INFINITY } else { f64::NAN }
        } else if e == 0 { m * 2.0_f64.powi(-24) }
        else { (1.0 + m / 1024.0) * 2.0_f64.powi(e - 15) };
        let value = if bits & 0x8000 != 0 { -unsigned } else { unsigned };
        for maximum in [3, 1023] {
            let expected = if value.is_nan() { 0 }
                else { (value.clamp(0.0, 1.0) * f64::from(maximum)).round_ties_even() as u32 };
            let actual = if maximum == 3 { quantize_half_alpha2(bits) } else { quantize_half_rgb10(bits) };
            assert_eq!(actual, expected, "{bits:04x}");
        }
    }
    assert_eq!(PackedRgba10::from_word(PackedRgba10::word_from_f16([0x3c00, 0x3800, 0x7e00, 0x3800])),
        PackedRgba10 { red: 1023, green: 512, blue: 0, alpha: 2 });
}

#[cfg(test)]
#[test]
fn half_pack_matches_scalar_reference_for_mixed_pixels() {
    fn old(bits: u16, maximum: u32) -> u32 {
        let exponent = ((bits >> 10) & 31) as u32;
        let fraction = (bits & 1023) as u32;
        if bits & 0x8000 != 0 || exponent == 31 && fraction != 0 { return 0; }
        if exponent >= 15 { return maximum; }
        let (significand, shift) = if exponent == 0 { (fraction, 24) } else { (1024 + fraction, 25 - exponent) };
        let product = significand * maximum;
        let whole = product >> shift;
        let half = 1_u32 << (shift - 1);
        let remainder = product & ((1_u32 << shift) - 1);
        whole + ((remainder > half || remainder == half && whole & 1 == 1) as u32)
    }
    let mut seed = 1_u32;
    for _ in 0..100_000 {
        let channels = core::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as u16
        });
        let [r, g, b, a] = channels;
        let reference = old(r, 1023) | (old(g, 1023) << 10) | (old(b, 1023) << 20) | (old(a, 3) << 30);
        assert_eq!(PackedRgba10::word_from_f16(channels), reference);
    }
}


#[cfg(test)]
#[test]
fn dense_prefix_preserves_exact_packing_and_stops_at_black_or_padding() {
    let pack = |channels: [u16;4]| {
        let mut bytes = [0;8];
        for (dst, value) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(channels) {
            *dst = value.to_ne_bytes();
        }
        u64::from_ne_bytes(bytes)
    };
    let mut words = vec![pack([0x1002,0x3800,0x3bff,0x3c00]); 1024];
    assert!(dense_rgb_layout(words.len(), 32,32,32));
    assert!(!dense_rgb_layout(1023, 32,32,32));
    assert!(!dense_rgb_layout(words.len(), 32,33,32));
    assert!(!dense_rgb_layout(words.len(), 32,32,33));
    let mut scratch = vec![0; 1024];
    assert_eq!(pack_dense_prefix(&words, &mut scratch), 1024);
    for i in [0,1,31,32,512,1023] {
        let save = words[i];
        words[i] = pack([0,0,0,0x3c00]);
        scratch.fill(0xdeadbeef);
        // Stops at the black word and leaves it and the rest untouched.
        assert_eq!(pack_dense_prefix(&words, &mut scratch), i);
        assert!(scratch[i..].iter().all(|&w| w == 0xdeadbeef));
        assert!(scratch[..i].iter().all(|&w| w == PackedRgba10::word_from_f16([0x1002,0x3800,0x3bff,0x3c00])));
        words[i] = save;
    }
    // Compare all half patterns even when they are outside normalized RGB.
    for bits in 0..=u16::MAX {
        let gray = [bits,bits,bits,bits.rotate_left(3)];
        assert_eq!(pack_dense(gray),PackedRgba10::word_from_f16(gray));
        for lane in 0..4 {
            let mut pixel = [0x1002,0x3800,0x3bff,0x3c00];
            pixel[lane] = bits;
            assert_eq!(pack_dense(pixel),PackedRgba10::word_from_f16(pixel));
        }
    }
    let source = (0..1024).map(|i| pack([1+i as u16,0x3800,0x3bff,0x3c00])).collect::<Vec<_>>();
    let mut output = vec![0xdeadbeef; 1025];
    assert_eq!(pack_dense_prefix(&source,&mut output[..1024]), 1024);
    // Prefix plus bulk tail equals the scalar packing for a mid-image black pixel.
    let mut mixed = source.clone();
    mixed[700] = pack([0,0,0,0x3c00]);
    let mut combined = vec![0; 1024];
    let done = pack_dense_prefix(&mixed, &mut combined);
    assert_eq!(done, 700);
    for (dst, word) in combined[done..].iter_mut().zip(&mixed[done..]) {
        *dst = pack_half_bulk(f16_channel_words(*word));
    }
    assert_eq!(combined, mixed.iter().map(|&w| PackedRgba10::word_from_f16(f16_channel_words(w))).collect::<Vec<_>>());
    assert_eq!(output[..1024],source.iter().map(|&w| PackedRgba10::word_from_f16(f16_channel_words(w))).collect::<Vec<_>>());
    assert_eq!(output[1024],0xdeadbeef);
}
