//! Rust-owned CPU mapping of Android's public P010 allocation format.
use super::*;
use crate::native::{
    p010::{check_crop, convert_to_hardware_rgba10, convert_to_rgba10, valid_upload_codes},
    P010Error, P010RgbaMatrix, YuvCrop,
};

const FORMAT_P010: u32 = 0x36;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawPlane {
    data: *mut u8,
    pixel_stride: u32,
    row_stride: u32,
}
#[repr(C)]
struct RawPlanes {
    count: u32,
    planes: [RawPlane; 4],
}
const _: () = {
    let ptr = core::mem::size_of::<*mut u8>();
    assert!(core::mem::size_of::<RawPlane>() == ptr + 8);
    assert!(core::mem::offset_of!(RawPlane, pixel_stride) == ptr);
    assert!(core::mem::offset_of!(RawPlane, row_stride) == ptr + 4);
    assert!(core::mem::offset_of!(RawPlanes, planes) == ptr);
    assert!(core::mem::size_of::<RawPlanes>() == ptr + 4 * (ptr + 8));
};
type LockPlanes = unsafe extern "C" fn(*mut Buffer, u64, i32, *const PixelRect, *mut RawPlanes) -> i32;

fn lock_planes_api() -> Option<LockPlanes> {
    static API: OnceLock<Option<LockPlanes>> = OnceLock::new();
    *API.get_or_init(|| {
        crate::native::image_reader::lookup_optional(
            c"libandroid.so",
            c"AHardwareBuffer_lockPlanes",
        )
        // SAFETY: fixed Android NDK API and verified C structure ABI.
        .map(|symbol| unsafe { core::mem::transmute::<*mut c_void, LockPlanes>(symbol.as_ptr()) })
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum P010HardwareError {
    InvalidDimensions,
    InvalidSamples,
    NotInitialized,
    DeviceUnsupported { requires: &'static str },
    InvalidNativeLayout,
    LockOutstanding,
    UnlockFailed,
    Native { call: &'static str, status: i32 },
}

impl core::fmt::Display for P010HardwareError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidDimensions => f.write_str("Pass an even width and height greater than zero for a P010 buffer"),
            Self::InvalidSamples => f.write_str("Pass P010 samples whose low 6 bits are zero (10-bit values stored in the high bits)"),
            Self::NotInitialized => f.write_str("Write the buffer's contents before reading or submitting it"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::InvalidNativeLayout => f.write_str("Android mapped the P010 planes in an unexpected layout; treat P010 as unsupported for this size"),
            Self::LockOutstanding => f.write_str("Drop the current plane lock before locking this buffer again"),
            Self::UnlockFailed => f.write_str("Unlocking the buffer failed; drop it and allocate a new one"),
            Self::Native { call, status } => write!(f, "{call} failed with status {status}; this size or usage is not supported on this device"),
        }
    }
}
impl std::error::Error for P010HardwareError {}

/// A CPU-only, single-layer P010 allocation owned by this Rust instance.
/// It never imports handles or exposes an alias to the native allocation.
pub struct P010HardwareBuffer {
    raw: NonNull<Buffer>,
    width: usize,
    height: usize,
    read_ready: bool,
    poisoned: bool,
    locked: bool,
    _owner_thread: PhantomData<Rc<()>>,
}

fn p010_description(width: u32, height: u32) -> Result<Description, P010HardwareError> {
    if width == 0
        || height == 0
        || !width.is_multiple_of(2)
        || !height.is_multiple_of(2)
        || width > i32::MAX as u32
        || height > i32::MAX as u32
        || (width as usize)
            .checked_mul(height as usize)
            .and_then(|count| count.checked_mul(2))
            .is_none_or(|bytes| bytes > isize::MAX as usize)
    {
        return Err(P010HardwareError::InvalidDimensions);
    }
    Ok(Description {
        width,
        height,
        layers: 1,
        format: FORMAT_P010,
        usage: CPU_READ_OFTEN | CPU_WRITE_OFTEN,
        stride: 0,
        rfu0: 0,
        rfu1: 0,
    })
}

fn p010_status(call: &'static str, status: i32) -> Result<(), P010HardwareError> {
    if status == 0 {
        Ok(())
    } else {
        Err(P010HardwareError::Native { call, status })
    }
}

impl P010HardwareBuffer {
    /// Probe only the exact width, height and this API's CPU allocation flags.
    /// A positive probe does not promise allocation under resource pressure.
    pub fn is_supported(width: u32, height: u32) -> Result<bool, P010HardwareError> {
        let desc = p010_description(width, height)?;
        let probe = is_supported_api().ok_or(P010HardwareError::DeviceUnsupported {
            requires: "AHardwareBuffer_isSupported (Android 10, API 29)",
        })?;
        if lock_planes_api().is_none() {
            return Err(P010HardwareError::DeviceUnsupported {
                requires: "AHardwareBuffer_lockPlanes (Android 10, API 29)",
            });
        }
        // SAFETY: exact public API and valid initialized descriptor.
        match unsafe { probe(&desc) } {
            0 => Ok(false),
            1 => Ok(true),
            status => Err(P010HardwareError::Native {
                call: "AHardwareBuffer_isSupported",
                status,
            }),
        }
    }

    pub fn allocate(width: u32, height: u32) -> Result<Self, P010HardwareError> {
        let desc = p010_description(width, height)?;
        if lock_planes_api().is_none() {
            return Err(P010HardwareError::DeviceUnsupported {
                requires: "AHardwareBuffer_lockPlanes (Android 10, API 29)",
            });
        }
        let mut raw = ptr::null_mut();
        // SAFETY: valid initialized descriptor and writable pointer output.
        p010_status("AHardwareBuffer_allocate", unsafe {
            AHardwareBuffer_allocate(&desc, &mut raw)
        })?;
        let raw = NonNull::new(raw).ok_or(P010HardwareError::InvalidNativeLayout)?;
        let mut actual = MaybeUninit::<Description>::zeroed();
        // SAFETY: successful allocation owns this live native reference.
        unsafe { AHardwareBuffer_describe(raw.as_ptr(), actual.as_mut_ptr()) };
        // SAFETY: zero initialization and all descriptor fields are valid.
        let actual = unsafe { actual.assume_init() };
        if actual.width != desc.width
            || actual.height != desc.height
            || actual.layers != 1
            || actual.format != desc.format
            || actual.usage & desc.usage != desc.usage
        {
            // SAFETY: the sole reference has not been locked or published.
            unsafe { AHardwareBuffer_release(raw.as_ptr()) };
            return Err(P010HardwareError::InvalidNativeLayout);
        }

        Ok(Self {
            raw,
            width: width as usize,
            height: height as usize,
            read_ready: false,
            poisoned: false,
            locked: false,
            _owner_thread: PhantomData,
        })
    }

    /// Initialize every active sample. Inputs are tightly packed ten-bit
    /// numerical codes; invalid dimensions or samples fail before locking.
    pub fn upload(&mut self, y: &[u16], uv: &[[u16; 2]]) -> Result<(), P010HardwareError> {
        let (w, h) = (self.width, self.height);
        if y.len() != w * h
            || uv.len() != (w / 2) * (h / 2)
            || !valid_upload_codes(y)
            || !valid_upload_codes(uv.as_flattened())
        {
            return Err(P010HardwareError::InvalidSamples);
        }
        let (mut lock, [luma, cb, _]) = self.lock(CPU_WRITE_OFTEN)?;
        lock.owner.read_ready = false;
        for (row, codes) in y.chunks_exact(w).enumerate() {
            let (pairs, tail) = codes.as_chunks::<2>();
            // P010 allocation dimensions are even.
            debug_assert!(tail.is_empty());
            // SAFETY: checked_planes requires a two-byte luma pixel stride and
            // the exclusive lock covers the complete visible row.
            unsafe { luma.write_pair_row(row, pairs) };
        }
        for (row, codes) in uv.chunks_exact(w / 2).enumerate() {
            // SAFETY: checked_planes requires interleaved P010 chroma,
            // equal row stride, four-byte pixel stride and Cr at Cb + 2.
            // The exclusive lock covers every complete Cb/Cr pair, and
            // all input codes were validated before the lock.
            unsafe { cb.write_pair_row(row, codes) };
        }
        lock.finish()?;
        lock.owner.read_ready = true;
        Ok(())
    }

    /// Borrow mapped samples after a successful complete upload.
    pub fn read(&mut self) -> Result<P010HardwareRead<'_>, P010HardwareError> {
        if self.poisoned {
            return Err(P010HardwareError::UnlockFailed);
        }
        if !self.read_ready {
            return Err(P010HardwareError::NotInitialized);
        }
        let (lock, planes) = self.lock(CPU_READ_OFTEN)?;
        Ok(P010HardwareRead { lock, planes })
    }

    fn lock(
        &mut self,
        usage: u64,
    ) -> Result<(PlaneLock<'_>, [CheckedPlane; 3]), P010HardwareError> {
        if self.poisoned {
            return Err(P010HardwareError::UnlockFailed);
        }
        if self.locked {
            return Err(P010HardwareError::LockOutstanding);
        }
        let api = lock_planes_api().ok_or(P010HardwareError::DeviceUnsupported {
            requires: "AHardwareBuffer_lockPlanes (Android 10, API 29)",
        })?;
        let mut native = MaybeUninit::<RawPlanes>::zeroed();
        // SAFETY: our live allocation has no external aliases. Whole image,
        // no fence dependency, valid usage, and writable output structure.
        p010_status("AHardwareBuffer_lockPlanes", unsafe {
            api(
                self.raw.as_ptr(),
                usage,
                -1,
                ptr::null(),
                native.as_mut_ptr(),
            )
        })?;
        self.locked = true;
        let lock = PlaneLock {
            owner: self,
            active: true,
        };
        // SAFETY: zero initialization is valid for all fields and success
        // fills the reported descriptors under this native lock.
        let planes = checked_planes(
            unsafe { native.assume_init() },
            lock.owner.width,
            lock.owner.height,
        )?;
        Ok((lock, planes))
    }
}

impl Drop for P010HardwareBuffer {
    fn drop(&mut self) {
        if self.locked {
            // A safe caller may forget a guard. Recover its one native lock.
            // SAFETY: owner tracks the successful lock and no view is live.
            let _ = unsafe { AHardwareBuffer_unlock(self.raw.as_ptr(), ptr::null_mut()) };
        }
        // SAFETY: one native ownership reference, no live safe lock borrows.
        unsafe { AHardwareBuffer_release(self.raw.as_ptr()) };
    }
}

struct PlaneLock<'a> {
    owner: &'a mut P010HardwareBuffer,
    active: bool,
}
impl PlaneLock<'_> {
    fn finish(&mut self) -> Result<(), P010HardwareError> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        self.owner.locked = false;
        // SAFETY: paired with one successful whole-buffer native lock.
        // A null fence pointer requests completion before this call returns.
        let result = p010_status("AHardwareBuffer_unlock", unsafe {
            AHardwareBuffer_unlock(self.owner.raw.as_ptr(), ptr::null_mut())
        });
        if result.is_err() {
            self.owner.poisoned = true;
        }
        result
    }
}
impl Drop for PlaneLock<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(Clone, Copy)]
struct CheckedPlane {
    data: NonNull<u8>,
    pixel: usize,
    row: usize,
    end: usize,
}
impl CheckedPlane {
    // Not represented by a Rust slice: row padding may be uninitialized.
    unsafe fn read(self, x: usize, y: usize) -> u16 {
        let offset = y * self.row + x * self.pixel;
        // SAFETY: callers bound coordinates to the NDK-guaranteed active
        // samples of this mapped plane. Both bytes were written in upload.
        let word = unsafe {
            self.data
                .as_ptr()
                .add(offset)
                .cast::<u16>()
                .read_unaligned()
        };
        u16::from_le(word) >> 6
    }
    #[cfg(test)]
    unsafe fn write(self, x: usize, y: usize, code: u16) {
        let offset = y * self.row + x * self.pixel;
        // SAFETY: callers bound coordinates to a writable active word.
        unsafe {
            self.data
                .as_ptr()
                .add(offset)
                .cast::<u16>()
                .write_unaligned((code << 6).to_le())
        };
    }

    /// Write pairs of adjacent 16-bit P010 words with one unaligned
    /// store per pair. No row padding is initialized or exposed.
    ///
    /// # Safety
    /// The plane is checked, tightly adjacent luma words or the Cb half
    /// of the checked semiplanar P010 mapping with adjacent Cr, and this
    /// whole row of pairs is exclusively writable. Each input is ten-bit.
    unsafe fn write_pair_row(self, y: usize, codes: &[[u16; 2]]) {
        let row = unsafe { self.data.as_ptr().add(y * self.row) };
        for (x, &[u, v]) in codes.iter().enumerate() {
            let pair = (u32::from(u) << 6) | (u32::from(v) << 22);
            // SAFETY: exactly the two adjacent active words of the
            // checked pair. The mapping need not have u32 alignment.
            unsafe { row.add(x * 4).cast::<u32>().write_unaligned(pair.to_le()) };
        }
    }
}

fn checked_planes(
    raw: RawPlanes,
    width: usize,
    height: usize,
) -> Result<[CheckedPlane; 3], P010HardwareError> {
    let bad = P010HardwareError::InvalidNativeLayout;
    if raw.count != 3 {
        return Err(bad);
    }
    let make = |plane: RawPlane, w: usize, h: usize, pixel: usize| {
        let data = NonNull::new(plane.data).ok_or(bad)?;
        let row = plane.row_stride as usize;
        let visible = (w - 1)
            .checked_mul(pixel)
            .and_then(|n| n.checked_add(2))
            .ok_or(bad)?;
        let end = (h - 1)
            .checked_mul(row)
            .and_then(|n| n.checked_add(visible))
            .ok_or(bad)?;
        if plane.pixel_stride as usize != pixel
            || row < visible
            || !row.is_multiple_of(2)
            || end > isize::MAX as usize
        {
            return Err(bad);
        }
        let end = data.as_ptr().addr().checked_add(end).ok_or(bad)?;
        Ok(CheckedPlane {
            data,
            pixel,
            row,
            end,
        })
    };
    let y = make(raw.planes[0], width, height, 2)?;
    let cb = make(raw.planes[1], width / 2, height / 2, 4)?;
    let cr = make(raw.planes[2], width / 2, height / 2, 4)?;
    if cb.row != cr.row
        || cb.row < width * 2
        || y.data.as_ptr().addr() < cr.end && cb.data.as_ptr().addr() < y.end
        || cb.data.as_ptr().addr().checked_add(2) != Some(cr.data.as_ptr().addr())
    {
        return Err(bad);
    }
    Ok([y, cb, cr])
}

/// A synchronous CPU read lock; Drop releases it exactly once.
pub struct P010HardwareRead<'a> {
    lock: PlaneLock<'a>,
    planes: [CheckedPlane; 3],
}
impl P010HardwareRead<'_> {
    pub fn sample(&self, x: usize, y: usize) -> Option<[u16; 3]> {
        if x >= self.lock.owner.width || y >= self.lock.owner.height {
            return None;
        }
        let [luma, cb, cr] = self.planes;
        // SAFETY: coordinates are in active samples, initialized by upload.
        Some(unsafe {
            [
                luma.read(x, y),
                cb.read(x / 2, y / 2),
                cr.read(x / 2, y / 2),
            ]
        })
    }
    /// Convert straight from mapped P010 into packed R10G10B10A2 words.
    /// No staging copy, platform compositor, or transfer correction is used.
    pub fn to_rgba10(
        &self,
        crop: YuvCrop,
        matrix: P010RgbaMatrix,
        output: &mut [u32],
        stride_words: usize,
    ) -> Result<usize, P010Error> {
        check_crop(crop, self.lock.owner.width, self.lock.owner.height)?;
        let [luma, cb, cr] = self.planes;
        convert_to_rgba10(
            crop,
            matrix,
            output,
            stride_words,
            // SAFETY: the validated crop and shared conversion bound every
            // coordinate to active words initialized before acquiring this lock.
            |x, y| unsafe { luma.read(x, y) },
            // SAFETY: half-resolution coordinates of that same checked crop.
            |x, y| unsafe { [cb.read(x, y), cr.read(x, y)] },
        )
    }

    /// Write a distinct Rust-owned packed hardware allocation directly
    /// while both buffers are CPU locked. No implicit import or fence wait.
    pub fn to_hardware_rgba10(
        &self,
        crop: YuvCrop,
        matrix: P010RgbaMatrix,
        target: &mut HardwareWrite<'_>,
    ) -> Result<(), P010Error> {
        check_crop(crop, self.lock.owner.width, self.lock.owner.height)?;
        let [luma, cb, cr] = self.planes;
        convert_to_hardware_rgba10(
            crop,
            matrix,
            target,
            // SAFETY: the checked crop bounds active initialized words.
            |x, y| unsafe { luma.read(x, y) },
            // SAFETY: the kernel uses matching bounded chroma coordinates.
            |x, y| unsafe { [cb.read(x, y), cr.read(x, y)] },
        )
    }

    pub fn unlock(mut self) -> Result<(), P010HardwareError> {
        self.lock.finish()
    }
}

#[cfg(test)]
#[test]
fn paired_p010_writes_preserve_both_words_and_untouched_padding() {
    for width in [2, 8, 32] {
        for height in [2, 6] {
            for padding in [0, 2, 16] {
                for base in 0..4 {
                    let stride = width * 2 + padding;
                    let mut y = vec![0xaa; stride * height + base + 4];
                    let mut y_paired = y.clone();
                    let mut previous = vec![0xbb; base + stride * (height / 2) + 4];
                    let mut paired = previous.clone();
                    let planes = |y: &mut [u8], uv: &mut [u8]| {
                        let y = unsafe { y.as_mut_ptr().add(base) };
                        let uv = uv.as_mut_ptr();
                        let plane = |data, pixel_stride| RawPlane {
                            data, pixel_stride, row_stride: stride as u32,
                        };
                        checked_planes(RawPlanes { count: 3, planes: [
                            plane(y, 2),
                            plane(unsafe { uv.add(base) }, 4),
                            plane(unsafe { uv.add(base + 2) }, 4),
                            plane(core::ptr::null_mut(), 0),
                        ] }, width, height).unwrap()
                    };
                    let [luma, cb, cr] = planes(&mut y, &mut previous);
                    let [packed_luma, packed, other] = planes(&mut y_paired, &mut paired);
                    for row in 0..height {
                        let codes: Vec<_> = (0..width).map(|x| ((x * 47 + row * 19) % 1024) as u16).collect();
                        for (x, &code) in codes.iter().enumerate() {
                            unsafe { luma.write(x, row, code) };
                        }
                        unsafe { packed_luma.write_pair_row(row, codes.as_chunks::<2>().0) };
                        for (x, &code) in codes.iter().enumerate() {
                            assert_eq!(unsafe { packed_luma.read(x, row) }, code);
                        }
                    }
                    assert_eq!(y_paired, y);
                    for row in 0..height / 2 {
                        let codes: Vec<_> = (0..width / 2)
                            .map(|x| [((x * 17 + row * 23) % 1024) as u16,
                                      ((x * 71 + row * 31) % 1024) as u16])
                            .collect();
                        for (x, &[u, v]) in codes.iter().enumerate() {
                            unsafe { cb.write(x, row, u); cr.write(x, row, v) };
                        }
                        unsafe { packed.write_pair_row(row, &codes) };
                        for (x, &[u, v]) in codes.iter().enumerate() {
                            assert_eq!(unsafe { packed.read(x, row) }, u);
                            assert_eq!(unsafe { other.read(x, row) }, v);
                        }
                    }
                    assert_eq!(paired, previous);
                }
            }
        }
    }
}
