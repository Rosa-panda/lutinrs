//! Borrow a locked app-owned P010 AImage without conflating it with YUV4208.
use super::{
    image_reader::{
        AImage_getCropRect, AImage_getFormat, AImage_getHeight, AImage_getNumberOfPlanes,
        AImage_getPlaneData, AImage_getPlanePixelStride, AImage_getPlaneRowStride, AImage_getWidth,
        Crop, Image,
    },
    p010::{check_crop, convert_to_hardware_rgba10, convert_to_rgba10},
    yuv_reader::YUV_P010,
    HardwareWrite, P010Error, P010RgbaMatrix, YuvCrop,
};
use core::{marker::PhantomData, ptr::NonNull};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum P010ImageError {
    WrongFormat,
    InvalidCrop,
    InvalidPlane,
    Platform { call: &'static str, status: i32 },
}
impl core::fmt::Display for P010ImageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongFormat => f.write_str("Use an image in YCBCR_P010 format for this call"),
            Self::InvalidCrop => f.write_str("The image reported a crop outside its planes; skip this frame"),
            Self::InvalidPlane => f.write_str("The image reported a P010 plane with the wrong pixel stride or length; skip this frame"),
            Self::Platform { call, status } => write!(f, "{call} failed with media status {status}; skip this frame"),
        }
    }
}
impl std::error::Error for P010ImageError {}

#[derive(Clone, Copy)]
struct Plane {
    ptr: NonNull<u8>,
    row: usize,
    step: usize,
}
impl Plane {
    fn get(self, x: usize, y: usize) -> u16 {
        // SAFETY: private caller supplies only validated active coordinates;
        // the enclosing live image owns all readable sample words.
        let word = unsafe {
            self.ptr
                .as_ptr()
                .add(y * self.row + x * self.step)
                .cast::<u16>()
                .read_unaligned()
        };
        u16::from_le(word) >> 6
    }
}

/// An acquired image's visible P010 plane view. Padding is never read.
/// The image cannot be released or mapped again while this view is used.
pub struct P010ImageView<'frame> {
    crop: YuvCrop,
    planes: [Plane; 3],
    _frame: PhantomData<&'frame mut NonNull<Image>>,
}
impl P010ImageView<'_> {
    pub fn dimensions(&self) -> (usize, usize) {
        (
            self.crop.right - self.crop.left,
            self.crop.bottom - self.crop.top,
        )
    }

    pub fn crop(&self) -> YuvCrop {
        self.crop
    }

    /// Borrow an absolute subrectangle from this acquired image. Active
    /// samples remain inside the validated parent; no second mapping occurs.
    pub fn subcrop(&self, crop: YuvCrop) -> Result<P010ImageView<'_>, P010ImageError> {
        if !self.crop.contains_nonempty(crop) {
            return Err(P010ImageError::InvalidCrop);
        }
        Ok(P010ImageView { crop, planes: self.planes, _frame: PhantomData })
    }

    pub fn sample(&self, x: usize, y: usize) -> Option<[u16; 3]> {
        let (w, h) = self.dimensions();
        if x >= w || y >= h {
            return None;
        }
        let (x, y) = (self.crop.left + x, self.crop.top + y);
        let [luma, cb, cr] = self.planes;
        Some([luma.get(x, y), cb.get(x / 2, y / 2), cr.get(x / 2, y / 2)])
    }

    pub fn to_rgba10(
        &self,
        matrix: P010RgbaMatrix,
        output: &mut [u32],
        stride_words: usize,
    ) -> Result<usize, P010Error> {
        let [luma, cb, cr] = self.planes;
        convert_to_rgba10(
            self.crop,
            matrix,
            output,
            stride_words,
            |x, y| luma.get(x, y),
            |x, y| [cb.get(x, y), cr.get(x, y)],
        )
    }

    pub fn to_hardware_rgba10(
        &self,
        matrix: P010RgbaMatrix,
        target: &mut HardwareWrite<'_>,
    ) -> Result<(), P010Error> {
        let [luma, cb, cr] = self.planes;
        convert_to_hardware_rgba10(
            self.crop,
            matrix,
            target,
            |x, y| luma.get(x, y),
            |x, y| [cb.get(x, y), cr.get(x, y)],
        )
    }
}

fn status(call: &'static str, status: i32) -> Result<(), P010ImageError> {
    if status == 0 {
        Ok(())
    } else {
        Err(P010ImageError::Platform { call, status })
    }
}

/// SAFETY: one live acquired image with its producer dependency resolved
/// and no aliased mapper, held for the return lifetime by the caller.
pub(super) unsafe fn from_image(
    image: &mut NonNull<Image>,
) -> Result<P010ImageView<'_>, P010ImageError> {
    let raw = image.as_ptr();
    let (mut format, mut count, mut width, mut height) = (0, 0, 0, 0);
    let mut rect = Crop::default();
    // SAFETY: caller guarantees a live acquired image; stack outputs use NDK ABI.
    unsafe {
        status("AImage_getFormat", AImage_getFormat(raw, &mut format))?;
        status(
            "AImage_getNumberOfPlanes",
            AImage_getNumberOfPlanes(raw, &mut count),
        )?;
        if format != YUV_P010 as i32 || count != 3 {
            return Err(P010ImageError::WrongFormat);
        }
        status("AImage_getWidth", AImage_getWidth(raw, &mut width))?;
        status("AImage_getHeight", AImage_getHeight(raw, &mut height))?;
        status("AImage_getCropRect", AImage_getCropRect(raw, &mut rect))?;
    }
    let dimension = |v: i32| usize::try_from(v).map_err(|_| P010ImageError::InvalidCrop);
    let crop = YuvCrop {
        left: dimension(rect.left)?,
        top: dimension(rect.top)?,
        right: dimension(rect.right)?,
        bottom: dimension(rect.bottom)?,
    };
    let (w, h) = (dimension(width)?, dimension(height)?);
    // Some native images report crop extent, yet plane lengths still
    // address the original allocation. In either case cap all plane reads
    // to independently reported accessible lengths below.
    if w == 0
        || h == 0
        || (crop.right > w && crop.right.checked_sub(crop.left) != Some(w))
        || (crop.bottom > h && crop.bottom.checked_sub(crop.top) != Some(h))
        || check_crop(crop, w.max(crop.right), h.max(crop.bottom)).is_err()
    {
        return Err(P010ImageError::InvalidCrop);
    }
    let read = |index: i32, step: usize, right: usize, bottom: usize| {
        let (mut row, mut pixel, mut len) = (0, 0, 0);
        let mut data = core::ptr::null_mut();
        // SAFETY: known valid plane indices after format/count validation.
        // AImage retains the native CPU mapping until the image is released.
        unsafe {
            status(
                "AImage_getPlaneData",
                AImage_getPlaneData(raw, index, &mut data, &mut len),
            )?;
            status(
                "AImage_getPlanePixelStride",
                AImage_getPlanePixelStride(raw, index, &mut pixel),
            )?;
            status(
                "AImage_getPlaneRowStride",
                AImage_getPlaneRowStride(raw, index, &mut row),
            )?;
        }
        let invalid = P010ImageError::InvalidPlane;
        let row = usize::try_from(row).map_err(|_| invalid)?;
        let len = usize::try_from(len).map_err(|_| invalid)?;
        let ptr = NonNull::new(data).ok_or(invalid)?;
        let visible = (right - 1)
            .checked_mul(step)
            .and_then(|n| n.checked_add(2))
            .ok_or(invalid)?;
        let end = (bottom - 1)
            .checked_mul(row)
            .and_then(|n| n.checked_add(visible))
            .ok_or(invalid)?;
        if pixel != step as i32
            || !row.is_multiple_of(2)
            || row < visible
            || end > len
            || len > isize::MAX as usize
            || ptr.as_ptr().addr().checked_add(end).is_none()
        {
            return Err(invalid);
        }
        Ok(Plane { ptr, row, step })
    };
    Ok(P010ImageView {
        crop,
        planes: [
            read(0, 2, crop.right, crop.bottom)?,
            read(1, 4, crop.right.div_ceil(2), crop.bottom.div_ceil(2))?,
            read(2, 4, crop.right.div_ceil(2), crop.bottom.div_ceil(2))?,
        ],
        _frame: PhantomData,
    })
}
