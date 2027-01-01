//! Zero-copy, read-only YCbCr 4:2:0 projection for app-owned images.

use core::mem::MaybeUninit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YuvCrop {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl YuvCrop {
    /// Convert known nonempty luma bounds to the smallest chroma rectangle
    /// containing the samples used by luma under a 2:1 coordinate scale.
    fn chroma_of_nonempty(self) -> Self {
        Self {
            left: self.left / 2,
            top: self.top / 2,
            right: (self.right - 1) / 2 + 1,
            bottom: (self.bottom - 1) / 2 + 1,
        }
    }

    pub(super) fn contains_nonempty(self, crop: Self) -> bool {
        crop.left < crop.right && crop.top < crop.bottom
            && crop.left >= self.left && crop.top >= self.top
            && crop.right <= self.right && crop.bottom <= self.bottom
    }

    fn relative_to_within(self, parent: Self) -> Result<Self, YuvPlaneError> {
        if !parent.contains_nonempty(self) {
            return Err(YuvPlaneError::InvalidCrop);
        }
        Ok(Self {
            left: self.left - parent.left,
            top: self.top - parent.top,
            right: self.right - parent.left,
            bottom: self.bottom - parent.top,
        })
    }
}

/// CPU-readable planar or interleaved storage. For interleaved chroma,
/// both inputs can point into the same immutable backing allocation.
#[derive(Clone, Copy, Debug)]
pub struct YuvPlaneBytes<'a> {
    pub bytes: &'a [u8],
    pub row_stride: usize,
    pub pixel_stride: usize,
}

#[derive(Clone, Copy, Debug)]
struct PlaneStorage<'a> {
    bytes: &'a [MaybeUninit<u8>],
    row_stride: usize,
    pixel_stride: usize,
}

impl<'a> From<YuvPlaneBytes<'a>> for PlaneStorage<'a> {
    fn from(input: YuvPlaneBytes<'a>) -> Self {
        // SAFETY: MaybeUninit<u8> and u8 have the same layout; source is
        // an initialized immutable slice, and this projection cannot mutate it.
        let bytes =
            unsafe { core::slice::from_raw_parts(input.bytes.as_ptr().cast(), input.bytes.len()) };
        Self {
            bytes,
            row_stride: input.row_stride,
            pixel_stride: input.pixel_stride,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum YuvPlaneError {
    InvalidCrop,
    InvalidStride,
    Truncated,
    LayoutOverflow,
    WrongFormat,
    Platform { function: &'static str, status: i32 },
}
impl core::fmt::Display for YuvPlaneError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidCrop => f.write_str("The image reported a crop outside its planes; skip this frame"),
            Self::InvalidStride => f.write_str("The image reported a plane stride too small for its width; skip this frame"),
            Self::Truncated => f.write_str("A plane is shorter than its stride and height require; skip this frame"),
            Self::LayoutOverflow => f.write_str("The plane size does not fit in memory; skip this frame"),
            Self::WrongFormat => f.write_str("Use an image in YUV_420_888 format for this call"),
            Self::Platform { function, status } => write!(f, "{function} failed with media status {status}; skip this frame"),
        }
    }
}
impl std::error::Error for YuvPlaneError {}

/// A cropped plane view. Row reads exclude padding, interleaved neighbors,
/// and any trailing allocation beyond the final visible sample.
#[derive(Clone, Copy, Debug)]
pub struct YuvPlane<'a> {
    bytes: &'a [MaybeUninit<u8>],
    width: usize,
    height: usize,
    row_stride: usize,
    pixel_stride: usize,
}

// Public-row iteration has its own explicit nth so seeking does not
// fall through Iterator's repeated next() path for a dynamic stride.
struct ActiveRowSamples<'a> {
    bytes: &'a [MaybeUninit<u8>],
    pixels: core::ops::Range<usize>,
    stride: usize,
}
impl ActiveRowSamples<'_> {
    #[inline]
    fn get(&self, x: usize) -> u8 {
        // SAFETY: the checked row and its pixel range select only initialized
        // active samples. A stride never reads its intervening bytes.
        unsafe { self.bytes[x * self.stride].assume_init() }
    }
}
impl Iterator for ActiveRowSamples<'_> {
    type Item = u8;
    #[inline]
    fn next(&mut self) -> Option<u8> {
        let x = self.pixels.next()?;
        Some(self.get(x))
    }
    #[inline]
    fn nth(&mut self, n: usize) -> Option<u8> {
        let x = self.pixels.nth(n)?;
        Some(self.get(x))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.pixels.size_hint()
    }
    fn count(self) -> usize {
        self.pixels.len()
    }
    fn last(self) -> Option<u8> {
        (!self.pixels.is_empty()).then(|| self.get(self.pixels.end - 1))
    }
    fn fold<B, F>(self, init: B, f: F) -> B where F: FnMut(B, u8) -> B {
        if self.pixels.is_empty() {
            return init;
        }
        // Preserve the existing efficient strided bulk iteration for
        // sequential consumers; only seeking needs the direct index path.
        let start = self.pixels.start * self.stride;
        let end = (self.pixels.end - 1) * self.stride + 1;
        self.bytes[start..end].iter().step_by(self.stride)
            // SAFETY: the remaining range selects only active samples.
            .map(|byte| unsafe { byte.assume_init() }).fold(init, f)
    }
}
impl ExactSizeIterator for ActiveRowSamples<'_> {}
impl core::iter::FusedIterator for ActiveRowSamples<'_> {}

impl<'a> YuvPlane<'a> {
    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn sample(&self, x: usize, y: usize) -> Option<u8> {
        if x >= self.width || y >= self.height {
            return None;
        }
        // The plane constructor validated the largest active offset and
        // both strides. Random access does not need to form a whole-row
        // iterator, and this offset cannot name padding.
        let offset = y * self.row_stride + x * self.pixel_stride;
        // SAFETY: exactly one active, previously validated sample.
        self.bytes.get(offset).map(|byte| unsafe { byte.assume_init() })
    }

    pub fn row(&self, y: usize) -> Option<impl ExactSizeIterator<Item = u8> + 'a> {
        if y >= self.height { return None; }
        let start = y * self.row_stride;
        let stride = self.pixel_stride;
        let count = (self.width - 1) * stride + 1;
        let bytes = self.bytes.get(start..start + count)?;
        Some(ActiveRowSamples { bytes, pixels: 0..self.width, stride })
    }

    // A nonzero const stride is selected only after the view's actual
    // layout is checked, so every visited byte remains an active sample.
    fn row_with_stride<const STRIDE: usize>(
        &self,
        y: usize,
    ) -> Option<impl ExactSizeIterator<Item = u8> + 'a> {
        debug_assert!(STRIDE == 0 || STRIDE == self.pixel_stride);
        if y >= self.height {
            return None;
        }
        // Construction verified the maximum reachable offset and every
        // stride is positive. Borrow only through the row's last sample.
        let start = y * self.row_stride;
        let count = (self.width - 1) * self.pixel_stride + 1;
        Some(
            self.bytes
                .get(start..start + count)?
                .iter()
                .step_by(if STRIDE == 0 { self.pixel_stride } else { STRIDE })
                // SAFETY: we visit only validated active sample positions;
                // padding is never assumed initialized.
                .map(|byte| unsafe { byte.assume_init() }),
        )
    }
}

/// Explicit 8-bit Y′CbCr matrix and range. Neither is inferred from
/// plane strides or native storage format; transfer conversion is separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum YuvRgbaMatrix {
    Bt601Limited,
    Bt709Limited,
    Bt601Full,
    Bt709Full,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum YuvRgbaError {
    UnsupportedCodecColor,
    InvalidOutputStride,
    DestinationTooSmall { required: usize },
    OutputLayoutOverflow,
    InconsistentSource,
    IncompatibleHardwareDestination,
}
impl core::fmt::Display for YuvRgbaError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnsupportedCodecColor => f.write_str("The codec reported a color standard or range this converter does not handle; use BT.601, BT.709 or BT.2020 limited or full range"),
            Self::InvalidOutputStride => f.write_str("Pass an RGBA output stride of at least width times 4 bytes"),
            Self::DestinationTooSmall { required } => write!(f, "Pass an RGBA output buffer of at least {required} bytes"),
            Self::OutputLayoutOverflow => f.write_str("The RGBA output size does not fit in memory; convert a smaller crop"),
            Self::InconsistentSource => f.write_str("The YUV planes disagree with the frame size; skip this frame"),
            Self::IncompatibleHardwareDestination => f.write_str("Pass a HardwareBuffer with CPU write usage in RGBA_8888 format and the frame's size"),
        }
    }
}
impl std::error::Error for YuvRgbaError {}

/// Initialized visible rows after converting into caller-owned uninitialized
/// storage. Inter-row padding is deliberately never exposed.
pub struct ConvertedYuvRgba<'output> {
    bytes: &'output [MaybeUninit<u8>],
    stride: usize,
    row_bytes: usize,
    height: usize,
}

impl ConvertedYuvRgba<'_> {
    pub fn addressable_span(&self) -> usize {
        self.bytes.len()
    }

    pub fn row(&self, y: usize) -> Option<&[u8]> {
        if y >= self.height {
            return None;
        }
        let start = y * self.stride;
        let visible = self.bytes.get(start..start + self.row_bytes)?;
        // SAFETY: the successful decoder wrote every visible byte. The
        // padding outside this slice may remain uninitialized.
        Some(unsafe { core::slice::from_raw_parts(visible.as_ptr().cast(), self.row_bytes) })
    }
}

impl YuvRgbaMatrix {
    fn luma_scale_bias(self) -> (i32, i32) {
        match self {
            Self::Bt601Limited | Self::Bt709Limited => (298, 128 - 298 * 16),
            Self::Bt601Full | Self::Bt709Full => (256, 128),
        }
    }

    #[cfg(all(feature = "media-codec", any(target_os = "android", test)))]
    pub(super) fn rgba_sample(self, [y, cb, cr]: [u8; 3]) -> [u8; 4] {
        Self::pixel(self.luma_scale_bias(), y, self.offsets(cb, cr))
    }

    #[inline]
    fn pixel((scale, bias): (i32, i32), y: u8, offsets: [i32; 3]) -> [u8; 4] {
        let luma = scale * i32::from(y) + bias;
        let channel = |delta: i32| ((luma + delta) >> 8).clamp(0, 255) as u8;
        [channel(offsets[0]), channel(offsets[1]), channel(offsets[2]), 255]
    }

    fn offsets(self, cb: u8, cr: u8) -> [i32; 3] {
        let u = i32::from(cb) - 128;
        let v = i32::from(cr) - 128;
        // Rounded 8-bit fixed point coefficients derived from each luma
        // definition and its signal range. See libyuv row_common.cc's
        // full-range BT.601 and BT.709 equations for the reference terms.
        match self {
            Self::Bt601Limited => [409 * v, -100 * u - 208 * v, 516 * u],
            Self::Bt709Limited => [459 * v, -55 * u - 136 * v, 541 * u],
            Self::Bt601Full => [359 * v, -88 * u - 183 * v, 454 * u],
            Self::Bt709Full => [403 * v, -48 * u - 120 * v, 475 * u],
        }
    }
}

/// Read-only Y, Cb and Cr with full-resolution crop phase retained.
#[derive(Clone, Copy, Debug)]
pub struct Yuv420View<'a> {
    crop: YuvCrop,
    y: YuvPlane<'a>,
    cb: YuvPlane<'a>,
    cr: YuvPlane<'a>,
}

impl<'a> Yuv420View<'a> {
    pub fn new(
        width: usize,
        height: usize,
        crop: YuvCrop,
        y: YuvPlaneBytes<'a>,
        cb: YuvPlaneBytes<'a>,
        cr: YuvPlaneBytes<'a>,
    ) -> Result<Self, YuvPlaneError> {
        // SAFETY: every source byte is initialized in the safe slice API.
        unsafe { Self::from_storage(width, height, crop, y.into(), cb.into(), cr.into()) }
    }

    // Safety: each sample (but not padding) selected by the crop geometry
    // must be initialized and immutable for the returned views' lifetime.
    unsafe fn from_storage(
        width: usize,
        height: usize,
        crop: YuvCrop,
        y: PlaneStorage<'a>,
        cb: PlaneStorage<'a>,
        cr: PlaneStorage<'a>,
    ) -> Result<Self, YuvPlaneError> {
        if crop.left >= crop.right
            || crop.top >= crop.bottom
            || crop.right > width
            || crop.bottom > height
        {
            return Err(YuvPlaneError::InvalidCrop);
        }
        if y.pixel_stride != 1
            || cb.row_stride != cr.row_stride
            || cb.pixel_stride != cr.pixel_stride
        {
            return Err(YuvPlaneError::InvalidStride);
        }
        let chroma = crop.chroma_of_nonempty();
        Ok(Self {
            crop,
            y: plane(crop, y)?,
            cb: plane(chroma, cb)?,
            cr: plane(chroma, cr)?,
        })
    }

    pub fn crop(&self) -> YuvCrop {
        self.crop
    }

    /// Borrow a nonempty subrectangle using the original image's absolute,
    /// half-open luma coordinates. It must be inside this view's crop.
    /// No plane is copied or remapped. Floor-dividing the absolute start
    /// before translating to the parent chroma plane preserves odd phase.
    pub fn subcrop(&self, crop: YuvCrop) -> Result<Self, YuvPlaneError> {
        let y = crop.relative_to_within(self.crop)?;
        let chroma = crop.chroma_of_nonempty()
            .relative_to_within(self.crop.chroma_of_nonempty())?;
        // Each selected plane sample is a subset of previously validated
        // samples. Full native row strides still separate projected rows.
        let project = |r, source: YuvPlane<'a>| {
            plane(r, PlaneStorage {
                bytes: source.bytes,
                row_stride: source.row_stride,
                pixel_stride: source.pixel_stride,
            })
        };
        Ok(Self {
            crop,
            y: project(y, self.y)?,
            cb: project(chroma, self.cb)?,
            cr: project(chroma, self.cr)?,
        })
    }

    pub fn planes(&self) -> (YuvPlane<'a>, YuvPlane<'a>, YuvPlane<'a>) {
        (self.y, self.cb, self.cr)
    }

    /// Convert visible luma and nearest chroma samples into caller-owned
    /// RGBA8888 with opaque alpha. Chroma phase includes an odd crop origin;
    /// row padding is not read or written. No color profile, transfer curve
    /// or HDR tone mapping is inferred from the chosen matrix.
    pub fn convert_rgba_into(
        &self,
        matrix: YuvRgbaMatrix,
        output: &mut [u8],
        stride: usize,
    ) -> Result<usize, YuvRgbaError> {
        // SAFETY: MaybeUninit<u8> permits the already initialized caller
        // slice; the converter writes each visible byte before returning a view.
        let output = unsafe {
            core::slice::from_raw_parts_mut(
                output.as_mut_ptr().cast::<MaybeUninit<u8>>(),
                output.len(),
            )
        };
        self.convert_rgba_into_uninitialized(matrix, output, stride)
            .map(|view| view.addressable_span())
    }

    /// Convert using explicit supported limited-range SDR metadata for
    /// these exact decoded pixels. Callers must associate the codec output
    /// metadata with this image, not infer it from the source TrackFormat or
    /// a previously decoded frame. Unsupported metadata leaves output intact.
    #[cfg(any(target_os = "android", test))]
    pub fn convert_codec_sdr_rgba_into(
        &self,
        color: super::CodecVideoColor,
        output: &mut [u8],
        stride: usize,
    ) -> Result<usize, YuvRgbaError> {
        let matrix = color
            .limited_sdr_matrix()
            .ok_or(YuvRgbaError::UnsupportedCodecColor)?;
        self.convert_rgba_into(matrix, output, stride)
    }

    fn rgba_span(&self, stride: usize) -> Result<(usize, usize), YuvRgbaError> {
        let visible = self
            .y
            .width
            .checked_mul(4)
            .ok_or(YuvRgbaError::OutputLayoutOverflow)?;
        if stride < visible {
            return Err(YuvRgbaError::InvalidOutputStride);
        }
        let span = (self.y.height - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(visible))
            .ok_or(YuvRgbaError::OutputLayoutOverflow)?;
        Ok((visible, span))
    }

    /// Convert into an uninitialized destination without clearing or
    /// publishing row padding. Only a successful view may expose pixels.
    pub fn convert_rgba_into_uninitialized<'output>(
        &self,
        matrix: YuvRgbaMatrix,
        output: &'output mut [MaybeUninit<u8>],
        stride: usize,
    ) -> Result<ConvertedYuvRgba<'output>, YuvRgbaError> {
        // Android YUV_420_888 normally has contiguous luma and either
        // planar (stride 1) or interleaved (stride 2) chroma. Specialize
        // those checked layouts once per image, not every sample.
        // Keep the generic implementation for all other valid layouts.
        // Construction requires contiguous luma and matching Cb/Cr strides.
        match self.cb.pixel_stride {
            1 => self.convert_rgba_rows::<1>(matrix, output, stride),
            2 => self.convert_rgba_rows::<2>(matrix, output, stride),
            _ => self.convert_rgba_rows::<0>(matrix, output, stride),
        }
    }

    fn convert_rgba_rows<'output, const UV: usize>(
        &self,
        matrix: YuvRgbaMatrix,
        output: &'output mut [MaybeUninit<u8>],
        stride: usize,
    ) -> Result<ConvertedYuvRgba<'output>, YuvRgbaError> {
        let (visible, span) = self.rgba_span(stride)?;
        let output = output
            .get_mut(..span)
            .ok_or(YuvRgbaError::DestinationTooSmall { required: span })?;
        let x_phase = self.crop.left & 1;
        let y_phase = self.crop.top & 1;
        let luma = matrix.luma_scale_bias();
        let rgba = |y, offsets| YuvRgbaMatrix::pixel(luma, y, offsets).map(MaybeUninit::new);
        let mut row = 0;
        while row < self.y.height {
            let y = self.y.row_with_stride::<1>(row).ok_or(YuvRgbaError::InconsistentSource)?;
            let chroma_row = (row + y_phase) / 2;
            let cb = self
                .cb
                .row_with_stride::<UV>(chroma_row)
                .ok_or(YuvRgbaError::InconsistentSource)?;
            let cr = self
                .cr
                .row_with_stride::<UV>(chroma_row)
                .ok_or(YuvRgbaError::InconsistentSource)?;
            let mut chroma = cb.zip(cr);
            let next_offsets = |(cb, cr)| matrix.offsets(cb, cr);
            let mut offsets = chroma
                .next()
                .map(next_offsets)
                .ok_or(YuvRgbaError::InconsistentSource)?;
            let mut offsets_at = |column| -> Result<[i32; 3], YuvRgbaError> {
                // Reuse transformed offsets until the next 4:2:0 cell.
                if column != 0 && (column + x_phase) & 1 == 0 {
                    offsets = chroma
                        .next()
                        .map(next_offsets)
                        .ok_or(YuvRgbaError::InconsistentSource)?;
                }
                Ok(offsets)
            };
            let tail = &mut output[row * stride..];
            if (row + y_phase) & 1 == 0 && row + 1 < self.y.height {
                // These disjoint output rows share one source chroma row.
                let y_next = self.y.row_with_stride::<1>(row + 1).ok_or(YuvRgbaError::InconsistentSource)?;
                let (first, second) = tail.split_at_mut(stride);
                let pair = first[..visible].as_chunks_mut::<4>().0.iter_mut().zip(y)
                    .zip(second[..visible].as_chunks_mut::<4>().0.iter_mut().zip(y_next));
                for (column, ((pixel, y), (pixel_next, y_next))) in pair.enumerate() {
                    let offsets = offsets_at(column)?;
                    *pixel = rgba(y, offsets);
                    *pixel_next = rgba(y_next, offsets);
                }
                row += 2;
            } else {
                for (column, (pixel, y)) in tail[..visible].as_chunks_mut::<4>().0.iter_mut().zip(y).enumerate() {
                    *pixel = rgba(y, offsets_at(column)?);
                }
                row += 1;
            }
        }
        Ok(ConvertedYuvRgba {
            bytes: output,
            stride,
            row_bytes: visible,
            height: self.y.height,
        })
    }

    /// Convert directly into a caller-owned matching packed hardware buffer
    /// with an already-held exclusive CPU write lock. Unlock/fence ownership
    /// stays with the caller, independently of conversion success.
    #[cfg(target_os = "android")]
    pub fn convert_rgba_into_hardware(
        &self,
        matrix: YuvRgbaMatrix,
        output: &mut crate::native::HardwareWrite<'_>,
    ) -> Result<(), YuvRgbaError> {
        let layout = output.layout();
        if layout.format() != crate::native::PixelFormat::Rgba8888
            || layout.width() != self.y.width
            || layout.height() != self.y.height
        {
            return Err(YuvRgbaError::IncompatibleHardwareDestination);
        }
        let stride = layout.stride_bytes();
        let (_, span) = self.rgba_span(stride)?;
        let bytes = output
            .native_write_bytes(span)
            .ok_or(YuvRgbaError::IncompatibleHardwareDestination)?;
        self.convert_rgba_into_uninitialized(matrix, bytes, stride)
            .map(|_| ())
    }

    /// Convert directly from this app image to an already CPU write-locked
    /// RGBA hardware buffer using its corresponding decoder output color.
    /// Unsupported metadata is rejected before any destination bytes are
    /// accessed. Lock completion and fence ownership stay with the caller.
    /// This does not set the destination's rendering dataspace or synchronize
    /// another producer; the app retains those responsibilities.
    #[cfg(target_os = "android")]
    pub fn convert_codec_sdr_rgba_into_hardware(
        &self,
        color: super::CodecVideoColor,
        output: &mut crate::native::HardwareWrite<'_>,
    ) -> Result<(), YuvRgbaError> {
        let matrix = color
            .limited_sdr_matrix()
            .ok_or(YuvRgbaError::UnsupportedCodecColor)?;
        self.convert_rgba_into_hardware(matrix, output)
    }

    /// Sample relative to the luma crop; odd crop origins preserve chroma phase.
    pub fn sample(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        if x >= self.y.width || y >= self.y.height {
            return None;
        }
        let cx = (x + self.crop.left) / 2 - self.crop.left / 2;
        let cy = (y + self.crop.top) / 2 - self.crop.top / 2;
        Some([
            self.y.sample(x, y)?,
            self.cb.sample(cx, cy)?,
            self.cr.sample(cx, cy)?,
        ])
    }
}

fn plane<'a>(r: YuvCrop, data: PlaneStorage<'a>) -> Result<YuvPlane<'a>, YuvPlaneError> {
    let invalid = YuvPlaneError::LayoutOverflow;
    if data.row_stride == 0 || data.pixel_stride == 0 {
        return Err(YuvPlaneError::InvalidStride);
    }
    let last_x = (r.right - 1)
        .checked_mul(data.pixel_stride)
        .ok_or(invalid)?;
    if last_x >= data.row_stride {
        return Err(YuvPlaneError::InvalidStride);
    }
    let start = r
        .top
        .checked_mul(data.row_stride)
        .and_then(|y| {
            r.left
                .checked_mul(data.pixel_stride)
                .and_then(|x| y.checked_add(x))
        })
        .ok_or(invalid)?;
    let end = (r.bottom - 1)
        .checked_mul(data.row_stride)
        .and_then(|y| y.checked_add(last_x))
        .and_then(|last| last.checked_add(1))
        .ok_or(invalid)?;
    Ok(YuvPlane {
        bytes: data.bytes.get(start..end).ok_or(YuvPlaneError::Truncated)?,
        width: r.right - r.left,
        height: r.bottom - r.top,
        row_stride: data.row_stride,
        pixel_stride: data.pixel_stride,
    })
}

#[cfg(test)]
#[test]
fn yuv_rgba_conversion_preserves_odd_xy_crop_phases_and_padding() {
    let y = [81; 15];
    let view = Yuv420View::new(
        4,
        3,
        YuvCrop {
            left: 1,
            top: 1,
            right: 4,
            bottom: 3,
        },
        YuvPlaneBytes {
            bytes: &y,
            row_stride: 5,
            pixel_stride: 1,
        },
        YuvPlaneBytes {
            bytes: &[90, 9, 128, 9, 128, 9, 90, 9],
            row_stride: 4,
            pixel_stride: 2,
        },
        YuvPlaneBytes {
            bytes: &[240, 9, 128, 9, 128, 9, 240, 9],
            row_stride: 4,
            pixel_stride: 2,
        },
    )
    .unwrap();
    let mut unknown = [MaybeUninit::<u8>::uninit(); 28];
    let converted = view
        .convert_rgba_into_uninitialized(YuvRgbaMatrix::Bt601Limited, &mut unknown, 16)
        .unwrap();
    assert_eq!(converted.addressable_span(), 28);
    assert_eq!(&converted.row(0).unwrap()[..4], [255, 0, 0, 255]);
    assert_eq!(converted.row(1).map(<[u8]>::len), Some(12));
    assert_eq!(converted.row(2), None);
    let mut output = [0xa5; 32];
    use super::{CodecColorRange, CodecColorStandard, CodecColorTransfer, CodecVideoColor};
    let unspecified = CodecVideoColor {
        standard: Some(CodecColorStandard::Bt709),
        transfer: Some(CodecColorTransfer::Pq),
        range: Some(CodecColorRange::Limited),
    };
    assert_eq!(
        view.convert_codec_sdr_rgba_into(unspecified, &mut output, 16),
        Err(YuvRgbaError::UnsupportedCodecColor),
    );
    assert_eq!(output, [0xa5; 32]);
    assert_eq!(
        view.convert_rgba_into(YuvRgbaMatrix::Bt601Limited, &mut output, 11),
        Err(YuvRgbaError::InvalidOutputStride)
    );
    assert_eq!(
        view.convert_rgba_into(YuvRgbaMatrix::Bt601Limited, &mut output[..27], 16),
        Err(YuvRgbaError::DestinationTooSmall { required: 28 })
    );
    assert_eq!(output, [0xa5; 32]);
    assert_eq!(
        view.convert_rgba_into(YuvRgbaMatrix::Bt601Limited, &mut output, 16),
        Ok(28)
    );
    let red = [255, 0, 0, 255];
    let grey = [76, 76, 76, 255];
    assert_eq!(&output[..12], [red, grey, grey].concat());
    assert_eq!(&output[16..28], [grey, red, red].concat());
    assert_eq!(output[12..16], [0xa5; 4]);
    assert_eq!(output[28..], [0xa5; 4]);
    assert_eq!(
        view.convert_rgba_into(YuvRgbaMatrix::Bt709Limited, &mut output, 16),
        Ok(28)
    );
    assert_eq!(output[..4], [255, 24, 0, 255]);
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use core::{ffi::c_void, ptr::NonNull};

    use crate::native::image_reader::{
        AImage_getCropRect, AImage_getFormat, AImage_getHeight, AImage_getNumberOfPlanes,
        AImage_getPlaneData, AImage_getPlanePixelStride, AImage_getPlaneRowStride, AImage_getWidth,
        Crop, Image,
    };

    fn status(function: &'static str, status: i32) -> Result<(), YuvPlaneError> {
        if status == 0 {
            Ok(())
        } else {
            Err(YuvPlaneError::Platform { function, status })
        }
    }

    impl<'a> Yuv420View<'a> {
        /// Borrow the CPU planes of the app's acquired YUV_420_888 or YV12 AImage.
        /// Does not acquire or free a slot, access a camera, or convert color.
        ///
        /// # Safety
        /// Image must be a live app-owned acquired AImage from a CPU-readable
        /// reader, with all producer fences resolved. While a returned view
        /// or any plane is alive, the image and reader must remain live and
        /// no producer, native call or alias may mutate, close or reuse storage.
        pub unsafe fn from_ndk_image(image: NonNull<c_void>) -> Result<Self, YuvPlaneError> {
            let image = image.cast::<Image>().as_ptr();
            let (mut format, mut planes, mut width, mut height) = (0, 0, 0, 0);
            let mut crop = Crop::default();
            // SAFETY: precondition guarantees acquired live image; all native
            // outputs point to valid C integers/rect on the current stack.
            unsafe {
                status("AImage_getFormat", AImage_getFormat(image, &mut format))?;
                status(
                    "AImage_getNumberOfPlanes",
                    AImage_getNumberOfPlanes(image, &mut planes),
                )?;
                // Some readers expose the backing YV12 format instead of the
                // requested flexible format. Use the NDK's logical Y/Cb/Cr
                // planes, never infer chroma offsets from physical YV12 order.
                const YV12: i32 = i32::from_le_bytes(*b"YV12");
                if !matches!(format, 0x23 | YV12) || planes != 3 {
                    return Err(YuvPlaneError::WrongFormat);
                }
                status("AImage_getWidth", AImage_getWidth(image, &mut width))?;
                status("AImage_getHeight", AImage_getHeight(image, &mut height))?;
                status("AImage_getCropRect", AImage_getCropRect(image, &mut crop))?;
            }
            let dimension =
                |value: i32| usize::try_from(value).map_err(|_| YuvPlaneError::InvalidCrop);
            let crop = YuvCrop {
                left: dimension(crop.left)?,
                top: dimension(crop.top)?,
                right: dimension(crop.right)?,
                bottom: dimension(crop.bottom)?,
            };
            // AOSP can report the crop extent as the AImage dimensions
            // while the plane pointers still address backing-frame origins.
            // Accept that case explicitly; plane lengths independently bound
            // the last sample even when full backing dimensions are unknown.
            let right = dimension(width)?;
            let bottom = dimension(height)?;
            if (crop.right > right && crop.right.checked_sub(crop.left) != Some(right))
                || (crop.bottom > bottom && crop.bottom.checked_sub(crop.top) != Some(bottom))
            {
                return Err(YuvPlaneError::InvalidCrop);
            }
            let get_plane = |index: i32| -> Result<PlaneStorage<'a>, YuvPlaneError> {
                let (mut row, mut pixel, mut len) = (0, 0, 0);
                let mut bytes = core::ptr::null_mut();
                // SAFETY: acquired three-plane YUV image verified above; index
                // is one of Y, Cb, Cr, exact signatures and stack out slots.
                unsafe {
                    status(
                        "AImage_getPlaneRowStride",
                        AImage_getPlaneRowStride(image, index, &mut row),
                    )?;
                    status(
                        "AImage_getPlanePixelStride",
                        AImage_getPlanePixelStride(image, index, &mut pixel),
                    )?;
                    status(
                        "AImage_getPlaneData",
                        AImage_getPlaneData(image, index, &mut bytes, &mut len),
                    )?;
                }
                let len = usize::try_from(len).map_err(|_| YuvPlaneError::Truncated)?;
                if bytes.is_null() || len == 0 || len > isize::MAX as usize {
                    return Err(YuvPlaneError::Truncated);
                }
                // SAFETY: Android reports an accessible immutable region of
                // exactly this length. Unlike samples, padding may be uninitialized.
                let bytes =
                    unsafe { core::slice::from_raw_parts(bytes.cast::<MaybeUninit<u8>>(), len) };
                Ok(PlaneStorage {
                    bytes,
                    row_stride: usize::try_from(row).map_err(|_| YuvPlaneError::InvalidStride)?,
                    pixel_stride: usize::try_from(pixel)
                        .map_err(|_| YuvPlaneError::InvalidStride)?,
                })
            };
            // SAFETY: NDK image's active samples are initialized; coverage of
            // the reported storage and the exact crop is validated before access.
            unsafe {
                Self::from_storage(
                    right.max(crop.right),
                    bottom.max(crop.bottom),
                    crop,
                    get_plane(0)?,
                    get_plane(1)?,
                    get_plane(2)?,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(bytes: &[u8], row: usize, pixel: usize) -> YuvPlaneBytes<'_> {
        YuvPlaneBytes {
            bytes,
            row_stride: row,
            pixel_stride: pixel,
        }
    }

    #[test]
    fn borrowed_interleaved_chroma_keeps_odd_crop_phase_and_excludes_padding() {
        let y = [
            10, 11, 12, 13, 255, 20, 21, 22, 23, 255, 30, 31, 32, 33, 255, 40, 41, 42, 43,
        ];
        let uv = [80, 90, 81, 91, 255, 255, 82, 92, 83, 93];
        let crop = YuvCrop {
            left: 1,
            top: 1,
            right: 4,
            bottom: 4,
        };
        let frame = Yuv420View::new(
            4,
            4,
            crop,
            data(&y, 5, 1),
            data(&uv, 6, 2),
            data(&uv[1..], 6, 2),
        )
        .unwrap();
        assert_eq!(frame.sample(0, 0), Some([21, 80, 90]));
        assert_eq!(frame.sample(1, 0), Some([22, 81, 91]));
        assert_eq!(frame.sample(0, 1), Some([31, 82, 92]));
        assert_eq!(frame.sample(2, 2), Some([43, 83, 93]));
        assert_eq!(frame.sample(3, 0), None);
        let (luma, _, cr) = frame.planes();
        assert_eq!(luma.row(0).unwrap().collect::<Vec<_>>(), [21, 22, 23]);
        assert_eq!(cr.row(1).unwrap().collect::<Vec<_>>(), [92, 93]);
        assert!(cr.row(2).is_none());
    }

    #[test]
    fn never_reads_uninitialized_padding() {
        let sample = MaybeUninit::new(42);
        let padding = MaybeUninit::uninit();
        let raw = [sample, sample, padding, sample, sample];
        let chroma = [sample];
        let y = PlaneStorage {
            bytes: &raw,
            row_stride: 3,
            pixel_stride: 1,
        };
        let c = PlaneStorage {
            bytes: &chroma,
            row_stride: 1,
            pixel_stride: 1,
        };
        let crop = YuvCrop {
            left: 0,
            top: 0,
            right: 2,
            bottom: 2,
        };
        // SAFETY: all visible samples are initialized; only row padding is not.
        let image = unsafe { Yuv420View::from_storage(2, 2, crop, y, c, c) }.unwrap();
        assert_eq!(
            image.planes().0.row(0).unwrap().collect::<Vec<_>>(),
            [42, 42]
        );
        assert_eq!(image.sample(1, 1), Some([42, 42, 42]));
    }

    #[test]
    fn rejects_overlap_truncation_bad_crop_and_overflow_before_projection() {
        let bytes = [0; 16];
        let r = YuvCrop {
            left: 0,
            top: 0,
            right: 4,
            bottom: 4,
        };
        let chroma = data(&bytes[..4], 2, 1);
        assert!(matches!(
            Yuv420View::new(4, 4, r, data(&bytes[..15], 4, 1), chroma, chroma),
            Err(YuvPlaneError::Truncated)
        ));
        assert!(matches!(
            Yuv420View::new(4, 4, r, data(&bytes, 3, 1), chroma, chroma),
            Err(YuvPlaneError::InvalidStride)
        ));
        assert!(matches!(
            Yuv420View::new(3, 4, r, data(&bytes, 4, 1), chroma, chroma),
            Err(YuvPlaneError::InvalidCrop)
        ));
        assert!(matches!(
            Yuv420View::new(4, 4, r, data(&bytes, usize::MAX, 1), chroma, chroma),
            Err(YuvPlaneError::LayoutOverflow)
        ));
    }
}

#[cfg(test)]
#[test]
fn nested_yuv_subcrop_preserves_absolute_odd_phase_for_nonuniform_strided_chroma() {
    let y = core::array::from_fn::<_, 54, _>(|i| 30 + i as u8);
    let cb = core::array::from_fn::<_, 30, _>(|i| 65 + (i * 3) as u8);
    let cr = core::array::from_fn::<_, 30, _>(|i| 210 - (i * 4) as u8);
    let parent_crop = YuvCrop { left: 1, top: 1, right: 7, bottom: 6 };
    let parent = Yuv420View::new(
        7, 6, parent_crop,
        YuvPlaneBytes { bytes: &y, row_stride: 9, pixel_stride: 1 },
        YuvPlaneBytes { bytes: &cb, row_stride: 10, pixel_stride: 2 },
        YuvPlaneBytes { bytes: &cr, row_stride: 10, pixel_stride: 2 },
    ).unwrap();
    let middle = parent.subcrop(YuvCrop { left: 2, top: 2, right: 7, bottom: 6 }).unwrap();
    let target = YuvCrop { left: 3, top: 3, right: 7, bottom: 6 };
    let tile = middle.subcrop(target).unwrap();
    assert_eq!(tile.crop(), target);
    assert!(matches!(middle.subcrop(parent_crop), Err(YuvPlaneError::InvalidCrop)));
    assert!(matches!(
        middle.subcrop(YuvCrop { left: 4, right: 4, ..target }),
        Err(YuvPlaneError::InvalidCrop)
    ));
    for y in 0..3 {
        for x in 0..4 {
            assert_eq!(tile.sample(x, y), parent.sample(x + 2, y + 2));
        }
    }
    assert_eq!(tile.sample(4, 0), None);
    assert_eq!(tile.sample(0, 3), None);
    let mut whole = [0_u8; 6 * 5 * 4];
    parent.convert_rgba_into(YuvRgbaMatrix::Bt709Limited, &mut whole, 24).unwrap();
    let mut output = [0xa5; 60];
    assert_eq!(tile.convert_rgba_into(YuvRgbaMatrix::Bt709Limited, &mut output, 20), Ok(56));
    for row in 0..3 {
        let start = (row + 2) * 24 + 8;
        assert_eq!(&output[row * 20..row * 20 + 16], &whole[start..start + 16]);
        assert_eq!(&output[row * 20 + 16..row * 20 + 20], &[0xa5; 4]);
    }
}

#[cfg(test)]
#[test]
fn full_range_yuv_preserves_endpoints_and_matches_reference_chroma() {
    use YuvRgbaMatrix::{Bt601Full, Bt709Full};
    for (matrix, kr, kb) in [(Bt601Full, 0.299_f64, 0.114_f64), (Bt709Full, 0.2126, 0.0722)] {
        let (scale, bias) = matrix.luma_scale_bias();
        let kg = 1.0 - kr - kb;
        for y in [0_u8, 1, 16, 120, 235, 254, 255] {
            for cb in [0_u8, 16, 96, 128, 239, 255] {
                for cr in [0_u8, 16, 128, 176, 239, 255] {
                    let u = f64::from(cb) - 128.0;
                    let v = f64::from(cr) - 128.0;
                    let expected = [
                        2.0 * (1.0 - kr) * v,
                        -(2.0 * kb * (1.0 - kb) * u + 2.0 * kr * (1.0 - kr) * v) / kg,
                        2.0 * (1.0 - kb) * u,
                    ].map(|delta| (f64::from(y) + delta).round().clamp(0.0, 255.0) as i32);
                    let produced = matrix.offsets(cb, cr).map(|delta| {
                        ((scale * i32::from(y) + bias + delta) >> 8).clamp(0, 255)
                    });
                    for (actual, reference) in produced.into_iter().zip(expected) {
                        assert!((actual - reference).abs() <= 1, "{matrix:?} {y}/{cb}/{cr}: {actual} vs {reference}");
                    }
                    if cb == 128 && cr == 128 {
                        assert_eq!(produced, [i32::from(y); 3]);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn paired_rgba_rows_match_independent_pixels_with_crop_phase_and_padding() {
    let y: Vec<u8> = (0..12 * 10).map(|n| (n * 37) as u8).collect();
    let cb: Vec<u8> = (0..12 * 5).map(|n| (n * 61) as u8).collect();
    let cr: Vec<u8> = (0..12 * 5).map(|n| (n * 107) as u8).collect();
    for matrix in [
        YuvRgbaMatrix::Bt601Limited,
        YuvRgbaMatrix::Bt709Limited,
        YuvRgbaMatrix::Bt601Full,
        YuvRgbaMatrix::Bt709Full,
    ] {
        let (scale, bias) = matrix.luma_scale_bias();
        for left in 0..=3 {
            for top in 0..=3 {
                for width in 1..=7 {
                    for height in 1..=7 {
                        let view = Yuv420View::new(
                            10, 10, YuvCrop { left, top, right: left + width, bottom: top + height },
                            YuvPlaneBytes { bytes: &y, row_stride: 12, pixel_stride: 1 },
                            YuvPlaneBytes { bytes: &cb, row_stride: 12, pixel_stride: 2 },
                            YuvPlaneBytes { bytes: &cr, row_stride: 12, pixel_stride: 2 },
                        ).unwrap();
                        let stride = width * 4 + 3;
                        let mut output = vec![0x5a; stride * height];
                        let mut reference = output.clone();
                        let span = view.convert_rgba_into(matrix, &mut output, stride).unwrap();
                        assert_eq!(span, (height - 1) * stride + width * 4);
                        for row in 0..height {
                            for col in 0..width {
                                let [y, cb, cr] = view.sample(col, row).unwrap();
                                let luma = scale * i32::from(y) + bias;
                                let [r, g, b] = matrix.offsets(cb, cr).map(|offset| {
                                    ((luma + offset) >> 8).clamp(0, 255) as u8
                                });
                                let at = row * stride + col * 4;
                                reference[at..at+4].copy_from_slice(&[r, g, b, 255]);
                            }
                        }
                        assert_eq!(output, reference);
                    }
                }
            }
        }
    }
}


#[cfg(test)]
#[test]
fn specialized_row_strides_match_reference_for_all_crop_phases() {
    let (width, height) = (12, 10);
    for pixel_stride in [1, 2, 3, 5] {
        let (py, pcb, pcr) = (1, pixel_stride, pixel_stride);
        let (sy, scb, scr) = (width + 3, width / 2 * pixel_stride + 5, width / 2 * pixel_stride + 5);
        let y: Vec<u8> = (0..(height - 1) * sy + (width - 1) * py + 1).map(|n| (n * 37) as u8).collect();
        let cb: Vec<u8> = (0..(height / 2 - 1) * scb + (width / 2 - 1) * pcb + 1).map(|n| (n * 61) as u8).collect();
        let cr: Vec<u8> = (0..(height / 2 - 1) * scr + (width / 2 - 1) * pcr + 1).map(|n| (n * 107) as u8).collect();
        for matrix in [
            YuvRgbaMatrix::Bt601Limited, YuvRgbaMatrix::Bt709Limited,
            YuvRgbaMatrix::Bt601Full, YuvRgbaMatrix::Bt709Full,
        ] {
            for left in 0..4 {
                for top in 0..4 {
                    for right in [left + 1, left + 2, width - 1, width] {
                        for bottom in [top + 1, top + 2, height - 1, height] {
                            let crop = YuvCrop { left, top, right, bottom };
                            let view = Yuv420View::new(width, height, crop,
                                YuvPlaneBytes { bytes: &y, row_stride: sy, pixel_stride: py },
                                YuvPlaneBytes { bytes: &cb, row_stride: scb, pixel_stride: pcb },
                                YuvPlaneBytes { bytes: &cr, row_stride: scr, pixel_stride: pcr },
                            ).unwrap();
                            let stride = (right - left) * 4 + 3;
                            let mut actual = vec![0x5a; stride * (bottom - top)];
                            let mut expected = actual.clone();
                            let span = view.convert_rgba_into(matrix, &mut actual, stride).unwrap();
                            assert_eq!(span, (bottom - top - 1) * stride + (right - left) * 4);
                            let (scale, bias) = matrix.luma_scale_bias();
                            for row in 0..bottom - top {
                                for col in 0..right - left {
                                    let [y, cb, cr] = view.sample(col, row).unwrap();
                                    let luma = scale * i32::from(y) + bias;
                                    let [r, g, b] = matrix.offsets(cb, cr).map(|offset| {
                                        ((luma + offset) >> 8).clamp(0, 255) as u8
                                    });
                                    let at = row * stride + col * 4;
                                    expected[at..at + 4].copy_from_slice(&[r, g, b, 255]);
                                }
                            }
                            assert_eq!(actual, expected);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn direct_sample_matches_strided_rows_without_accessing_padding() {
    for pixel_stride in [1,2,3,5] {
        for left in 0..4 {
            for top in 0..3 {
                let (width,height) = (17,9);
                let row_stride = (left + width) * pixel_stride + 11;
                // Only selected sample bytes are initialized. Interleaved
                // neighbors, row padding and the left/top margin are not.
                let mut bytes = vec![MaybeUninit::uninit(); (top+height)*row_stride];
                for y in 0..height {
                    for x in 0..width {
                        bytes[(top+y)*row_stride + (left+x)*pixel_stride]
                            .write(((y*width+x)%251) as u8);
                    }
                }
                let view = plane(YuvCrop {left, top, right:left+width,bottom:top+height},
                    PlaneStorage {bytes:&bytes,row_stride,pixel_stride}).unwrap();
                for y in (0..=height).chain([usize::MAX]) {
                    for x in (0..=width).chain([usize::MAX]) {
                        assert_eq!(view.sample(x,y), view.row(y).and_then(|mut row| row.nth(x)));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn active_row_skip_preserves_remaining_length_and_initialized_stride() {
    for pixel_stride in [1,2,3,5] {
        for left in 0..4 {
            for top in 0..3 {
                let (width,height) = (17,9);
                let row_stride = (left + width) * pixel_stride + 11;
                let mut bytes = vec![MaybeUninit::uninit(); (top+height)*row_stride];
                for y in 0..height {
                    for x in 0..width {
                        bytes[(top+y)*row_stride + (left+x)*pixel_stride].write(((y*width+x)%251) as u8);
                    }
                }
                let view = plane(YuvCrop {left,top,right:left+width,bottom:top+height},
                    PlaneStorage {bytes:&bytes,row_stride,pixel_stride}).unwrap();
                assert!(view.row(height).is_none());
                for y in 0..height {
                    let reference: Vec<_> = view.row_with_stride::<0>(y).unwrap().collect();
                    assert_eq!(view.row(y).unwrap().collect::<Vec<_>>(), reference);
                    for skip in (0..=width).chain([usize::MAX]) {
                        let expected = reference.get(skip).copied();
                        let remaining = &reference[skip.saturating_add(1).min(width)..];
                        let after_skip = || {
                            let mut it = view.row(y).unwrap();
                            assert_eq!(it.len(), width);
                            assert_eq!(it.nth(skip), expected);
                            assert_eq!(it.len(), remaining.len());
                            assert_eq!(it.size_hint(), (remaining.len(),Some(remaining.len())));
                            it
                        };
                        assert_eq!(after_skip().collect::<Vec<_>>(), remaining);
                        assert_eq!(after_skip().count(), remaining.len());
                        assert_eq!(after_skip().last(), remaining.last().copied());
                        assert_eq!(after_skip().map(usize::from).sum::<usize>(), remaining.iter().map(|&x|usize::from(x)).sum::<usize>());
                    }
                    let mut exhausted = view.row(y).unwrap();
                    assert_eq!(exhausted.nth(usize::MAX),None);
                    assert_eq!(exhausted.next(),None);
                    assert_eq!(exhausted.nth(1),None);
                }
            }
        }
    }
}
