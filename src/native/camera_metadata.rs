//! Typed read-only access to caller-owned NDK camera metadata.
//! This module cannot open a camera, start capture, or access images.

use core::{
    ffi::{c_char, c_int, c_void},
    mem::{align_of, size_of},
    ptr::NonNull,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraRational {
    pub numerator: i32,
    pub denominator: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EntryAbi {
    tag: u32,
    kind: u8,
    count: u32,
    // Every C union member is a data pointer with the same layout. The
    // documented discriminator chooses the pointee type, not its representation.
    data: *const c_void,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<CameraRational>() == 8);
    assert!(align_of::<CameraRational>() == align_of::<i32>());
    assert!(offset_of!(CameraRational, denominator) == 4);
    assert!(offset_of!(EntryAbi, tag) == 0);
    assert!(offset_of!(EntryAbi, kind) == 4);
    assert!(offset_of!(EntryAbi, count) == 8);
    if size_of::<usize>() == 8 {
        assert!(offset_of!(EntryAbi, data) == 16);
        assert!(size_of::<EntryAbi>() == 24);
    } else {
        assert!(offset_of!(EntryAbi, data) == 12);
        assert!(size_of::<EntryAbi>() == 16);
    }
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraMetadataError {
    Platform(i32),
    CopyFailed,
    ManagerUnavailable,
    MissingOutput,
    InvalidCameraId,
    MalformedIdList,
    MalformedStreamCatalog,
    MalformedOutputTiming,
    MalformedAeRates,
    MalformedAeCompensation,
    MalformedAutoLockAvailability,
    MalformedStabilizationModes,
    MalformedOutputCapacity,
    MalformedDynamicRangeProfiles,
    MalformedPipelineMetadata,
    MalformedPlacement,
    MalformedSensorArrays,
    MalformedManualSensorLimits,
    MalformedRequestCapabilities,
    MalformedOrientationMap,
    MalformedTimestampSource,
    MalformedLensIntrinsics,
    MalformedLensPose,
    MalformedFocusLimits,
    MalformedRawStaticLevels,
    MalformedTestPatternModes,
    MalformedLegacyLensDistortion,
    MalformedZoomCapabilities,
    MalformedMeteringLimits,
    InconsistentTag,
    UnknownType(u8),
    InvalidStorage,
}

impl core::fmt::Display for CameraMetadataError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Platform(status) => write!(f, "The camera service returned status {status}; check the CAMERA grant and that the camera ID exists, then retry"),
            Self::CopyFailed => f.write_str("Android could not copy the camera characteristics; retry, and free memory if it keeps failing"),
            Self::ManagerUnavailable => f.write_str("Android returned no camera manager; the camera service is not running, so retry later"),
            Self::MissingOutput => f.write_str("The camera service returned no data; retry"),
            Self::InvalidCameraId => f.write_str("Pass a camera ID from camera_ids, as a nonempty string with no NUL"),
            Self::MalformedIdList => f.write_str("The camera reported malformed camera ID list metadata; treat this value as unreported for this camera"),
            Self::MalformedStreamCatalog => f.write_str("The camera reported malformed stream configuration metadata; treat this value as unreported for this camera"),
            Self::MalformedOutputTiming => f.write_str("The camera reported malformed output frame duration metadata; treat this value as unreported for this camera"),
            Self::MalformedAeRates => f.write_str("The camera reported malformed auto-exposure frame rate metadata; treat this value as unreported for this camera"),
            Self::MalformedAeCompensation => f.write_str("The camera reported malformed exposure compensation metadata; treat this value as unreported for this camera"),
            Self::MalformedAutoLockAvailability => f.write_str("The camera reported malformed auto-lock availability metadata; treat this value as unreported for this camera"),
            Self::MalformedStabilizationModes => f.write_str("The camera reported malformed stabilization mode metadata; treat this value as unreported for this camera"),
            Self::MalformedOutputCapacity => f.write_str("The camera reported malformed maximum output stream metadata; treat this value as unreported for this camera"),
            Self::MalformedDynamicRangeProfiles => f.write_str("The camera reported malformed dynamic range profile metadata; treat this value as unreported for this camera"),
            Self::MalformedPipelineMetadata => f.write_str("The camera reported malformed pipeline depth metadata; treat this value as unreported for this camera"),
            Self::MalformedPlacement => f.write_str("The camera reported malformed lens facing or sensor orientation metadata; treat this value as unreported for this camera"),
            Self::MalformedSensorArrays => f.write_str("The camera reported malformed sensor array size metadata; treat this value as unreported for this camera"),
            Self::MalformedManualSensorLimits => f.write_str("The camera reported malformed manual sensor limit metadata; treat this value as unreported for this camera"),
            Self::MalformedRequestCapabilities => f.write_str("The camera reported malformed request capability metadata; treat this value as unreported for this camera"),
            Self::MalformedOrientationMap => f.write_str("The camera reported malformed device-state orientation metadata; treat this value as unreported for this camera"),
            Self::MalformedTimestampSource => f.write_str("The camera reported malformed timestamp source metadata; treat this value as unreported for this camera"),
            Self::MalformedLensIntrinsics => f.write_str("The camera reported malformed lens intrinsic calibration metadata; treat this value as unreported for this camera"),
            Self::MalformedLensPose => f.write_str("The camera reported malformed lens pose metadata; treat this value as unreported for this camera"),
            Self::MalformedFocusLimits => f.write_str("The camera reported malformed focus distance metadata; treat this value as unreported for this camera"),
            Self::MalformedRawStaticLevels => f.write_str("The camera reported malformed RAW black and white level metadata; treat this value as unreported for this camera"),
            Self::MalformedTestPatternModes => f.write_str("The camera reported malformed test pattern metadata; treat this value as unreported for this camera"),
            Self::MalformedLegacyLensDistortion => f.write_str("The camera reported malformed lens distortion metadata; treat this value as unreported for this camera"),
            Self::MalformedZoomCapabilities => f.write_str("The camera reported malformed zoom metadata; treat this value as unreported for this camera"),
            Self::MalformedMeteringLimits => f.write_str("The camera reported malformed metering region limit metadata; treat this value as unreported for this camera"),
            Self::InconsistentTag => f.write_str("The camera returned a value whose type does not match its tag; treat this value as unreported"),
            Self::UnknownType(kind) => write!(f, "The camera returned metadata type {kind}, which this library does not read; treat this value as unreported"),
            Self::InvalidStorage => f.write_str("The camera returned a misaligned or oversized buffer; treat this value as unreported"),
        }
    }
}
impl std::error::Error for CameraMetadataError {}

#[derive(Debug, PartialEq)]
pub enum CameraMetadataValues<'a> {
    Bytes(&'a [u8]),
    Int32(&'a [i32]),
    Float(&'a [f32]),
    Int64(&'a [i64]),
    Double(&'a [f64]),
    Rational(&'a [CameraRational]),
}

/// Origin of Android's reported camera optical center. Unknown values
/// remain explicit and must not be used as a known coordinate origin.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CameraPoseReference {
    PrimaryCamera,
    PrimaryGyroscope,
    Undefined,
    Automotive,
    Other(u8),
}

impl CameraPoseReference {
    /// Original NDK pose-reference byte.
    pub const fn raw(self) -> u8 {
        match self {
            Self::PrimaryCamera => 0,
            Self::PrimaryGyroscope => 1,
            Self::Undefined => 2,
            Self::Automotive => 3,
            Self::Other(raw) => raw,
        }
    }

    const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::PrimaryCamera,
            1 => Self::PrimaryGyroscope,
            2 => Self::Undefined,
            3 => Self::Automotive,
            raw => Self::Other(raw),
        }
    }
}

/// Optional static camera extrinsics. These fields are independent:
/// absence or an undefined origin must not imply identity calibration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraLensPose {
    /// Android sensor axes to camera-aligned axes, in [x, y, z, w] order.
    /// The coefficients are reported as-is; no normalization is applied.
    pub rotation_xyzw: Option<[f32; 4]>,
    /// Lens optical center in meters relative to the reported reference.
    /// This is a position, not an affine transform's translation term.
    pub optical_center_meters: Option<[f32; 3]>,
    /// Origin for the position and the accuracy status of the pose.
    pub reference: Option<CameraPoseReference>,
}

/// Fixed-size transform with an explicitly named Android sensor-axis origin.
/// A primary-camera origin need not identify the same lens on another camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraSensorPoseTransform {
    reference: CameraPoseReference,
    optical_center: [f64; 3],
    rotation: [[f64; 3]; 3],
}

impl CameraLensPose {
    /// Prepare a camera extrinsics transform for a known sensor-axis origin.
    /// An absent, undefined, automotive, or future origin is not interpreted
    /// here. Neither missing rotation nor missing center becomes an identity.
    pub fn sensor_pose_transform(self) -> Option<CameraSensorPoseTransform> {
        let reference = self.reference?;
        if !matches!(reference, CameraPoseReference::PrimaryCamera | CameraPoseReference::PrimaryGyroscope) {
            return None;
        }
        let optical_center = self.optical_center_meters?.map(f64::from);
        let q = self.rotation_xyzw?.map(f64::from);
        if !optical_center.iter().chain(q.iter()).all(|v| v.is_finite()) {
            return None;
        }
        // The values originate as finite f32: their squares, sum and
        // normalization fit in f64 even for a subnormal nonzero f32.
        let norm = q.iter().map(|v| v * v).sum::<f64>().sqrt();
        if norm == 0.0 {
            return None;
        }
        let [x, y, z, w] = q.map(|v| v / norm);
        let rotation = [
            [1.0 - 2.0 * (y*y + z*z), 2.0 * (x*y - z*w), 2.0 * (x*z + y*w)],
            [2.0 * (x*y + z*w), 1.0 - 2.0 * (x*x + z*z), 2.0 * (y*z - x*w)],
            [2.0 * (x*z - y*w), 2.0 * (y*z + x*w), 1.0 - 2.0 * (x*x + y*y)],
        ];
        Some(CameraSensorPoseTransform { reference, optical_center, rotation })
    }
}

impl CameraSensorPoseTransform {
    pub const fn reference(self) -> CameraPoseReference {
        self.reference
    }

    /// Transform a point (meters) in this exact reference to the camera's
    /// optical-center coordinate system. No distortion or projection.
    pub fn reference_to_camera(&self, point: [f64; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = std::array::from_fn(|i| point[i] - self.optical_center[i]);
        let result = self.rotation.map(|[a, b, c]| a*x + b*y + c*z);
        result.iter().all(|v| v.is_finite()).then_some(result)
    }

    /// Transform a point (meters) back to the explicitly selected origin.
    pub fn camera_to_reference(&self, [x, y, z]: [f64; 3]) -> Option<[f64; 3]> {
        let result = std::array::from_fn(|i| {
            self.rotation[0][i]*x + self.rotation[1][i]*y + self.rotation[2][i]*z + self.optical_center[i]
        });
        result.iter().all(|v| v.is_finite()).then_some(result)
    }
}

fn decode_pose_floats<const N: usize>(
    entry: Option<CameraMetadataValues<'_>>,
) -> Result<Option<[f32; N]>, CameraMetadataError> {
    match entry {
        None => Ok(None),
        Some(CameraMetadataValues::Float(values)) => {
            let fields = <[f32; N]>::try_from(values)
                .map_err(|_| CameraMetadataError::MalformedLensPose)?;
            if !fields.iter().all(|value| value.is_finite()) {
                return Err(CameraMetadataError::MalformedLensPose);
            }
            Ok(Some(fields))
        }
        _ => Err(CameraMetadataError::MalformedLensPose),
    }
}

fn decode_pose_rotation(
    entry: Option<CameraMetadataValues<'_>>,
) -> Result<Option<[f32; 4]>, CameraMetadataError> {
    let rotation = decode_pose_floats(entry)?;
    if rotation.is_some_and(|terms| terms == [0.0; 4]) {
        return Err(CameraMetadataError::MalformedLensPose);
    }
    Ok(rotation)
}

fn decode_pose_reference(
    entry: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraPoseReference>, CameraMetadataError> {
    match entry {
        None => Ok(None),
        Some(CameraMetadataValues::Bytes(&[raw])) => Ok(Some(CameraPoseReference::from_raw(raw))),
        _ => Err(CameraMetadataError::MalformedLensPose),
    }
}

/// A camera's advertised sensor test pattern. Unknown values are
/// preserved but not interpreted or enabled by this read-only API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraSensorTestPattern {
    Off,
    SolidColor,
    ColorBars,
    FadingColorBars,
    Pn9,
    Custom1,
    Other(i32),
}
impl CameraSensorTestPattern {
    pub const fn raw(self) -> i32 {
        match self {
            Self::Off => 0, Self::SolidColor => 1, Self::ColorBars => 2,
            Self::FadingColorBars => 3, Self::Pn9 => 4, Self::Custom1 => 256,
            Self::Other(n) => n,
        }
    }
    const fn from_raw(n: i32) -> Self {
        match n {
            0 => Self::Off, 1 => Self::SolidColor, 2 => Self::ColorBars,
            3 => Self::FadingColorBars, 4 => Self::Pn9, 256 => Self::Custom1,
            other => Self::Other(other),
        }
    }
}

/// Errors preparing the SDK's one solid-color test pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraSolidColorError {
    NotAdvertised,
    InvalidSensorBits,
    ChannelOutOfRange { index: usize },
}
impl core::fmt::Display for CameraSolidColorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotAdvertised => f.write_str("This camera does not offer the solid-color test pattern; choose another camera or another pattern"),
            Self::InvalidSensorBits => f.write_str("Pass the sensor's bit depth as 1..=32"),
            Self::ChannelOutOfRange { index } => write!(f, "Channel {index} is larger than the sensor bit depth allows; use a value below 2^bits"),
        }
    }
}
impl std::error::Error for CameraSolidColorError {}

/// Sensor-ordered [R, G_even, G_odd, B] metadata words. Calling this
/// encoder never writes a camera request or enables a sensor pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraSolidColorTestPixel([i32; 4]);

impl CameraSolidColorTestPixel {
    /// Pack four raw sensor codes into Android's unsigned high bits of
    /// each signed int32 metadata word. Supply the actual Bayer code
    /// width independently; it is not inferred from the white level or
    /// output container. Channel order is not the Bayer mosaic order.
    pub fn encode(sensor_bits: u8, channels: [u32; 4]) -> Result<Self, CameraSolidColorError> {
        if !(1..=32).contains(&sensor_bits) {
            return Err(CameraSolidColorError::InvalidSensorBits);
        }
        let shift = 32 - u32::from(sensor_bits);
        let maximum = u32::MAX >> shift;
        if let Some(index) = channels.iter().position(|&value| value > maximum) {
            return Err(CameraSolidColorError::ChannelOutOfRange { index });
        }
        Ok(Self(channels.map(|value| (value << shift) as i32)))
    }

    pub const fn metadata_words(self) -> [i32; 4] { self.0 }
}

/// A validated, borrowed list in device order. No allocation is needed.
pub struct CameraSensorTestPatterns<'a>(&'a [i32]);
impl CameraSensorTestPatterns<'_> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = CameraSensorTestPattern> + '_ {
        self.0.iter().copied().map(CameraSensorTestPattern::from_raw)
    }

    pub fn contains(&self, pattern: CameraSensorTestPattern) -> bool {
        self.0.contains(&pattern.raw())
    }

    /// Check the device's advertised solid-color mode before encoding.
    /// Success neither applies a request nor proves the camera accepted it.
    pub fn encode_solid_color(
        &self, sensor_bits: u8, channels: [u32; 4],
    ) -> Result<CameraSolidColorTestPixel, CameraSolidColorError> {
        if !self.contains(CameraSensorTestPattern::SolidColor) {
            return Err(CameraSolidColorError::NotAdvertised);
        }
        CameraSolidColorTestPixel::encode(sensor_bits, channels)
    }
}

fn available_test_patterns(
    value: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraSensorTestPatterns<'_>>, CameraMetadataError> {
    let Some(value) = value else { return Ok(None) };
    let CameraMetadataValues::Int32(modes) = value else {
        return Err(CameraMetadataError::MalformedTestPatternModes);
    };
    if modes.len() > 64 || !modes.contains(&0) || modes.iter().any(|&mode| mode < 0) {
        return Err(CameraMetadataError::MalformedTestPatternModes);
    }
    Ok(Some(CameraSensorTestPatterns(modes)))
}

/// Static RAW sensor codes. This does not establish RAW capture support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraRawStaticLevels {
    /// Android's raw color-filter arrangement code; future values are retained.
    pub color_filter_arrangement: Option<u8>,
    /// Four black offsets in Android's CFA order. On Bayer sensors this
    /// is the 2×2 mosaic in reading order, not a reordered RGB list.
    pub black_offsets: Option<[u32; 4]>,
    /// Nominal largest raw sensor code; not a pixel-format bit depth.
    pub white_level: Option<u32>,
}

/// Static nominal code bounds for each position of a Bayer mosaic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraBayerStaticCodeRange {
    black: [u32; 4],
    white: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraBayerRangeError {
    MissingMetadata,
    NotBayer,
    EmptyChannelRange,
}
impl core::fmt::Display for CameraBayerRangeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::MissingMetadata => f.write_str("This camera does not report its color filter, black levels and white level; read RAW from another camera"),
            Self::NotBayer => f.write_str("This camera's sensor is not a Bayer sensor; use a per-pixel path instead of Bayer channel ranges"),
            Self::EmptyChannelRange => f.write_str("The camera reports a black level at or above its white level; read dynamic levels from the capture result instead"),
        }
    }
}
impl std::error::Error for CameraBayerRangeError {}

impl CameraRawStaticLevels {
    /// Prepare ranges once, rejecting non-Bayer patterns and metadata
    /// whose white code is not strictly greater than every black code. This does not
    /// replace capture-specific dynamic black or white levels.
    pub fn bayer_code_range(self) -> Result<CameraBayerStaticCodeRange, CameraBayerRangeError> {
        let filter = self.color_filter_arrangement.ok_or(CameraBayerRangeError::MissingMetadata)?;
        if filter > 3 {
            return Err(CameraBayerRangeError::NotBayer);
        }
        let black = self.black_offsets.ok_or(CameraBayerRangeError::MissingMetadata)?;
        let white = self.white_level.ok_or(CameraBayerRangeError::MissingMetadata)?;
        if black.into_iter().any(|offset| offset >= white) {
            return Err(CameraBayerRangeError::EmptyChannelRange);
        }
        Ok(CameraBayerStaticCodeRange { black, white })
    }
}

impl CameraBayerStaticCodeRange {
    /// Inclusive nominal black and white codes at one RAW array coordinate.
    /// Pass the original RAW column and row, including any subcrop offset,
    /// not a processed preview coordinate.
    pub const fn at(self, column: u32, row: u32) -> (u32, u32) {
        let parity = (((row & 1) << 1) | (column & 1)) as usize;
        (self.black[parity], self.white)
    }
}

fn static_raw_filter(value: Option<CameraMetadataValues<'_>>) -> Result<Option<u8>, CameraMetadataError> {
    match value {
        None => Ok(None),
        Some(CameraMetadataValues::Bytes([filter])) => Ok(Some(*filter)),
        _ => Err(CameraMetadataError::MalformedRawStaticLevels),
    }
}

fn static_raw_black(value: Option<CameraMetadataValues<'_>>) -> Result<Option<[u32; 4]>, CameraMetadataError> {
    match value {
        None => Ok(None),
        Some(CameraMetadataValues::Int32([a, b, c, d])) => {
            let convert = |value| u32::try_from(value).map_err(|_| CameraMetadataError::MalformedRawStaticLevels);
            Ok(Some([convert(*a)?, convert(*b)?, convert(*c)?, convert(*d)?]))
        }
        _ => Err(CameraMetadataError::MalformedRawStaticLevels),
    }
}

fn static_raw_white(value: Option<CameraMetadataValues<'_>>) -> Result<Option<u32>, CameraMetadataError> {
    match value {
        None => Ok(None),
        Some(CameraMetadataValues::Int32([white])) if *white > 0 => Ok(Some(*white as u32)),
        _ => Err(CameraMetadataError::MalformedRawStaticLevels),
    }
}

/// Android's standard-resolution pinhole calibration in the zero-based
/// pre-correction active-array coordinate system. This does not include
/// camera pose, lens distortion, pixel mode, crop, or display rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraLensIntrinsics([f32; 5]);

impl CameraLensIntrinsics {
    /// Parameters are [f_x, f_y, c_x, c_y, skew], in Android's order.
    pub fn from_parameters(parameters: [f32; 5]) -> Option<Self> {
        if parameters.iter().all(|n| n.is_finite()) && parameters[0] > 0.0 && parameters[1] > 0.0 {
            Some(Self(parameters))
        } else {
            None
        }
    }

    pub const fn parameters(self) -> [f32; 5] {
        self.0
    }

    /// Map normalized camera coordinates (X/Z, Y/Z) to continuous pixels
    /// before distortion correction. Pixel indices are not rounded or clamped.
    pub fn project_normalized(self, normalized: [f64; 2]) -> Option<[f64; 2]> {
        let [x, y] = normalized;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let [fx, fy, cx, cy, skew] = self.0.map(f64::from);
        let u = fx.mul_add(x, skew.mul_add(y, cx));
        let v = fy.mul_add(y, cy);
        (u.is_finite() && v.is_finite()).then_some([u, v])
    }

    /// Invert the pinhole matrix at a continuous pre-correction pixel.
    /// This returns normalized coordinates, not depth or a world-space ray.
    pub fn unproject_pixel(self, pixel: [f64; 2]) -> Option<[f64; 2]> {
        let [u, v] = pixel;
        if !u.is_finite() || !v.is_finite() {
            return None;
        }
        let [fx, fy, cx, cy, skew] = self.0.map(f64::from);
        let y = (v - cy) / fy;
        let x = (-skew).mul_add(y, u - cx) / fx;
        (x.is_finite() && y.is_finite()).then_some([x, y])
    }
}

fn lens_intrinsics(
    values: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraLensIntrinsics>, CameraMetadataError> {
    let Some(values) = values else { return Ok(None) };
    let CameraMetadataValues::Float(values) = values else {
        return Err(CameraMetadataError::MalformedLensIntrinsics);
    };
    let parameters = values.try_into().map_err(|_| CameraMetadataError::MalformedLensIntrinsics)?;
    CameraLensIntrinsics::from_parameters(parameters)
        .map(Some)
        .ok_or(CameraMetadataError::MalformedLensIntrinsics)
}

/// Historical Android `ACAMERA_LENS_DISTORTION` five-coefficient fit.
/// Its presence does not identify the lens's true model on newer devices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraLegacyBrownConrady([f32; 5]);

impl CameraLegacyBrownConrady {
    /// Three radial coefficients, then two tangential coefficients, in
    /// Android's order (not OpenCV's five-element parameter order).
    pub fn from_coefficients(coefficients: [f32; 5]) -> Option<Self> {
        coefficients.iter().all(|n| n.is_finite()).then_some(Self(coefficients))
    }

    pub const fn coefficients(self) -> [f32; 5] {
        self.0
    }

    /// Given a corrected point in the model's normalized optical domain,
    /// return the normalized point to sample from the source image.
    /// This is not the inverse map, a crop transform, or pixel sampling.
    pub fn corrected_to_source(self, corrected: [f64; 2]) -> Option<[f64; 2]> {
        let [x, y] = corrected;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let [k1, k2, k3, p1, p2] = self.0.map(f64::from);
        let x2 = x * x;
        let y2 = y * y;
        let r2 = x2 + y2;
        if !r2.is_finite() {
            return None;
        }
        let radial = k3.mul_add(r2, k2).mul_add(r2, k1).mul_add(r2, 1.0);
        let xy2 = (x * y) * 2.0;
        let source_x = x.mul_add(radial, p1.mul_add(xy2, p2 * (r2 + 2.0 * x2)));
        let source_y = y.mul_add(radial, p2.mul_add(xy2, p1 * (r2 + 2.0 * y2)));
        (source_x.is_finite() && source_y.is_finite()).then_some([source_x, source_y])
    }
}

fn legacy_lens_distortion(
    values: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraLegacyBrownConrady>, CameraMetadataError> {
    let Some(values) = values else { return Ok(None) };
    let CameraMetadataValues::Float(values) = values else {
        return Err(CameraMetadataError::MalformedLegacyLensDistortion);
    };
    let coefficients = values
        .try_into()
        .map_err(|_| CameraMetadataError::MalformedLegacyLensDistortion)?;
    CameraLegacyBrownConrady::from_coefficients(coefficients)
        .map(Some)
        .ok_or(CameraMetadataError::MalformedLegacyLensDistortion)
}

/// Half-open sensor rectangle in full-array pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraSensorRegion {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl CameraSensorRegion {
    fn from_tag(values: &[i32]) -> Result<Self, CameraMetadataError> {
        let &[left, top, width, height] = values else {
            return Err(CameraMetadataError::MalformedSensorArrays);
        };
        if left < 0 || top < 0 || width <= 0 || height <= 0 {
            return Err(CameraMetadataError::MalformedSensorArrays);
        }
        let right = left.checked_add(width).ok_or(CameraMetadataError::MalformedSensorArrays)?;
        let bottom = top.checked_add(height).ok_or(CameraMetadataError::MalformedSensorArrays)?;
        Ok(Self { left: left as u32, top: top as u32, right: right as u32, bottom: bottom as u32 })
    }

    pub fn origin(self) -> (u32, u32) {
        (self.left, self.top)
    }

    pub fn size(self) -> (u32, u32) {
        (self.right - self.left, self.bottom - self.top)
    }

    /// Translate a point already expressed in this region's coordinate
    /// domain. This is not the optical/raw-to-corrected transform.
    pub fn to_local(self, x: u32, y: u32) -> Option<(u32, u32)> {
        if x < self.right && y < self.bottom {
            Some((x.checked_sub(self.left)?, y.checked_sub(self.top)?))
        } else {
            None
        }
    }

    fn encloses(self, inner: Self) -> bool {
        self.left <= inner.left && self.top <= inner.top
            && self.right >= inner.right && self.bottom >= inner.bottom
    }
}

/// Camera controls reported by static characteristics, not actual capture results.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraZoomCapabilities {
    ratio: Option<[f32; 2]>,
    maximum_digital_crop: Option<f32>,
    crop_mode: Option<CameraCroppingType>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraCroppingType {
    CenterOnly,
    Freeform,
    Unknown(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraZoomPlan {
    /// Use CONTROL_ZOOM_RATIO; any crop is separate and only for aspect ratio.
    ZoomRatio(f32),
    /// Keep ratio at neutral/default. NDK crop tuple is left, top, width, height.
    CenteredDigitalCrop([u32; 4]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CameraZoomPlanError {
    InvalidRatio,
    OutsideRange,
    Unreported,
}
impl core::fmt::Display for CameraZoomPlanError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidRatio => f.write_str("Pass a finite zoom ratio greater than 0"),
            Self::OutsideRange => f.write_str("Pass a zoom ratio inside the range this camera reports (zoom_ratio_range, or 1.0..=maximum_digital_crop)"),
            Self::Unreported => f.write_str("This camera reports no zoom range; do not zoom it"),
        }
    }
}
impl std::error::Error for CameraZoomPlanError {}

impl CameraZoomCapabilities {
    pub fn zoom_ratio_range(self) -> Option<[f32; 2]> {
        self.ratio
    }

    pub fn maximum_digital_crop(self) -> Option<f32> {
        self.maximum_digital_crop
    }

    pub fn cropping_type(self) -> Option<CameraCroppingType> {
        self.crop_mode
    }

    /// Prefer the explicitly reported ratio control. Only fall back to a
    /// centered crop when ratio control is absent and a digital limit is
    /// present. For crop planning supply the active array for the selected
    /// distortion-correction mode; this helper does not select that domain.
    /// Only the basis size is used: `ACAMERA_SCALER_CROP_REGION` is
    /// expressed relative to the active array, whose top-left corner is
    /// (0, 0), so the active array's offset inside the pixel array is not
    /// added to the returned rectangle.
    /// The platform may adjust the suggested rectangle before capture.
    pub fn plan_centered(
        self,
        requested: f32,
        crop_basis: CameraSensorRegion,
    ) -> Result<CameraZoomPlan, CameraZoomPlanError> {
        if !requested.is_finite() || requested <= 0.0 {
            return Err(CameraZoomPlanError::InvalidRatio);
        }
        if let Some([min, max]) = self.ratio {
            return if (min..=max).contains(&requested) {
                Ok(CameraZoomPlan::ZoomRatio(requested))
            } else {
                Err(CameraZoomPlanError::OutsideRange)
            };
        }
        let max = self.maximum_digital_crop.ok_or(CameraZoomPlanError::Unreported)?;
        if !(1.0..=max).contains(&requested) {
            return Err(CameraZoomPlanError::OutsideRange);
        }
        // CROP_REGION coordinates start at the active array's own top-left.
        let (width, height) = crop_basis.size();
        // Round up to retain at least the dimensions requested; rounding
        // downward could request more magnification than the reported cap.
        let retained = |source: u32| (f64::from(source) / f64::from(requested)).ceil() as u32;
        let (w, h) = (retained(width), retained(height));
        Ok(CameraZoomPlan::CenteredDigitalCrop([
            (width - w) / 2,
            (height - h) / 2,
            w,
            h,
        ]))
    }
}

#[cfg(any(target_os = "android", test))]
fn zoom_capabilities(
    ratio: Option<CameraMetadataValues<'_>>,
    maximum_digital_crop: Option<CameraMetadataValues<'_>>,
    crop_mode: Option<CameraMetadataValues<'_>>,
) -> Result<CameraZoomCapabilities, CameraMetadataError> {
    use CameraMetadataError::MalformedZoomCapabilities;
    let ratio = match ratio {
        None => None,
        Some(CameraMetadataValues::Float(&[min, max]))
            if min.is_finite() && max.is_finite() && min > 0.0 && min <= 1.0 && max >= 1.0 =>
        {
            Some([min, max])
        }
        _ => return Err(MalformedZoomCapabilities),
    };
    let maximum_digital_crop = match maximum_digital_crop {
        None => None,
        Some(CameraMetadataValues::Float(&[max])) if max.is_finite() && max >= 1.0 => Some(max),
        _ => return Err(MalformedZoomCapabilities),
    };
    let crop_mode = match crop_mode {
        None => None,
        Some(CameraMetadataValues::Bytes(&[mode])) => Some(match mode {
            0 => CameraCroppingType::CenterOnly,
            1 => CameraCroppingType::Freeform,
            other => CameraCroppingType::Unknown(other),
        }),
        _ => return Err(MalformedZoomCapabilities),
    };
    Ok(CameraZoomCapabilities { ratio, maximum_digital_crop, crop_mode })
}

#[cfg(test)]
#[test]
fn zoom_planning_keeps_ratio_and_digital_crop_separate() {
    let active = CameraSensorRegion::from_tag(&[17, 19, 321, 241]).unwrap();
    let modern = zoom_capabilities(
        Some(CameraMetadataValues::Float(&[0.5, 3.0])),
        Some(CameraMetadataValues::Float(&[4.0])),
        Some(CameraMetadataValues::Bytes(&[1])),
    ).unwrap();
    assert_eq!(modern.plan_centered(0.5, active), Ok(CameraZoomPlan::ZoomRatio(0.5)));
    assert_eq!(modern.plan_centered(4.0, active), Err(CameraZoomPlanError::OutsideRange));
    let digital = zoom_capabilities(None, Some(CameraMetadataValues::Float(&[2.0])), None).unwrap();
    assert_eq!(digital.plan_centered(2.0, active), Ok(CameraZoomPlan::CenteredDigitalCrop([80, 60, 161, 121])));
    // The active array's own offset (17, 19) is not part of CROP_REGION.
    assert_eq!(digital.plan_centered(1.0, active), Ok(CameraZoomPlan::CenteredDigitalCrop([0, 0, 321, 241])));
    assert_eq!(digital.plan_centered(0.99, active), Err(CameraZoomPlanError::OutsideRange));
    assert_eq!(digital.plan_centered(f32::NAN, active), Err(CameraZoomPlanError::InvalidRatio));
    assert_eq!(
        zoom_capabilities(None, None, Some(CameraMetadataValues::Bytes(&[19]))).unwrap().cropping_type(),
        Some(CameraCroppingType::Unknown(19)),
    );
    assert_eq!(zoom_capabilities(None, None, None).unwrap().plan_centered(1.0, active), Err(CameraZoomPlanError::Unreported));
    for values in [&[0.0, 2.0][..], &[0.75], &[1.1, 2.0], &[0.9, f32::INFINITY], &[0.5, 0.9]] {
        assert_eq!(
            zoom_capabilities(Some(CameraMetadataValues::Float(values)), None, None),
            Err(CameraMetadataError::MalformedZoomCapabilities),
        );
    }
}

/// Standard-resolution sensor arrays. Missing tags are not fabricated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraSensorArrays {
    pub full_pixel_size: Option<(u32, u32)>,
    pub corrected_active: Option<CameraSensorRegion>,
    pub pre_correction_active: Option<CameraSensorRegion>,
}

impl CameraSensorArrays {
    /// Use the pre-correction rectangle, not the processed active array.
    /// Returns normalized coordinates for the center of the specified
    /// full-sensor pixel index, without assuming distortion or crop.
    pub fn unproject_pre_correction_pixel_center(
        self,
        calibration: CameraLensIntrinsics,
        sensor_pixel: (u32, u32),
    ) -> Option<[f64; 2]> {
        let region = self.pre_correction_active?;
        let (x, y) = region.to_local(sensor_pixel.0, sensor_pixel.1)?;
        calibration.unproject_pixel([f64::from(x) + 0.5, f64::from(y) + 0.5])
    }

    /// Project normalized pinhole coordinates into the full-sensor pixel
    /// coordinate system using the pre-correction origin. Results are
    /// continuous and must land in the half-open pre-correction bounds.
    /// This is not a coordinate in a processed frame or preview Surface.
    pub fn project_pre_correction_sensor(
        self,
        calibration: CameraLensIntrinsics,
        normalized: [f64; 2],
    ) -> Option<[f64; 2]> {
        let region = self.pre_correction_active?;
        let local = calibration.project_normalized(normalized)?;
        let (width, height) = region.size();
        if !(0.0..f64::from(width)).contains(&local[0])
            || !(0.0..f64::from(height)).contains(&local[1])
        {
            return None;
        }
        let (left, top) = region.origin();
        let x = local[0] + f64::from(left);
        let y = local[1] + f64::from(top);
        // Addition at a nonzero origin can round a near-edge fractional
        // coordinate up to the exclusive edge. Never publish that as inside.
        (x < f64::from(region.right) && y < f64::from(region.bottom)).then_some([x, y])
    }
}

fn sensor_arrays(
    pixels: Option<CameraMetadataValues<'_>>,
    corrected: Option<CameraMetadataValues<'_>>,
    pre_correction: Option<CameraMetadataValues<'_>>,
) -> Result<CameraSensorArrays, CameraMetadataError> {
    fn optional_region(
        values: Option<CameraMetadataValues<'_>>,
    ) -> Result<Option<CameraSensorRegion>, CameraMetadataError> {
        match values {
            Some(CameraMetadataValues::Int32(values)) => CameraSensorRegion::from_tag(values).map(Some),
            Some(_) => Err(CameraMetadataError::MalformedSensorArrays),
            None => Ok(None),
        }
    }
    let full_pixel_size = match pixels {
        Some(CameraMetadataValues::Int32([w, h])) if *w > 0 && *h > 0 => Some((*w as u32, *h as u32)),
        Some(_) => return Err(CameraMetadataError::MalformedSensorArrays),
        None => None,
    };
    sensor_array_geometry(full_pixel_size, optional_region(corrected)?, optional_region(pre_correction)?)
}

fn sensor_array_geometry(
    full_pixel_size: Option<(u32, u32)>,
    corrected_active: Option<CameraSensorRegion>,
    pre_correction_active: Option<CameraSensorRegion>,
) -> Result<CameraSensorArrays, CameraMetadataError> {
    if let Some((width, height)) = full_pixel_size {
        let full = CameraSensorRegion { left: 0, top: 0, right: width, bottom: height };
        if [corrected_active, pre_correction_active]
            .into_iter().flatten().any(|active| !full.encloses(active))
        {
            return Err(CameraMetadataError::MalformedSensorArrays);
        }
    }
    if let (Some(pre), Some(post)) = (pre_correction_active, corrected_active) {
        if !pre.encloses(post) {
            return Err(CameraMetadataError::MalformedSensorArrays);
        }
    }
    Ok(CameraSensorArrays { full_pixel_size, corrected_active, pre_correction_active })
}

/// Public static sensor limits. Presence alone does not prove that a
/// camera supports manual control on any particular stream or session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraManualSensorLimits {
    pub exposure: Option<(core::time::Duration, core::time::Duration)>,
    pub sensitivity_iso: Option<(u32, u32)>,
    pub maximum_frame_duration: Option<core::time::Duration>,
    pub maximum_analog_iso: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraManualSensorTarget {
    pub exposure: core::time::Duration,
    pub sensitivity_iso: u32,
    pub frame_duration: core::time::Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraManualSensorAssessment {
    WithinAdvertisedBounds,
    IncompleteLimits,
    ExposureOutsideRange,
    SensitivityOutsideRange,
    FrameDurationOutsideRange,
    ExposureLongerThanFrame,
    BelowSelectedStreamMinimum,
}

/// Distinguish static manual-control support and stream membership from
/// a numerical assessment. None of these values opens a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraManualPreflight {
    CapabilityNotReported,
    ManualControlNotAdvertised,
    OutputNotAdvertised,
    Assessed {
        limits: CameraManualSensorAssessment,
        has_stream_minimum: bool,
    },
}

fn manual_sensor_advertised(
    values: Option<CameraMetadataValues<'_>>,
) -> Result<Option<bool>, CameraMetadataError> {
    const MANUAL_SENSOR: u8 = 1;
    match values {
        Some(CameraMetadataValues::Bytes(codes)) if !codes.is_empty() && codes.len() <= 256 => {
            let mut seen = [0u64; 4];
            for &code in codes {
                let slot = &mut seen[(code / 64) as usize];
                let bit = 1u64 << (code % 64);
                if *slot & bit != 0 {
                    return Err(CameraMetadataError::MalformedRequestCapabilities);
                }
                *slot |= bit;
            }
            Ok(Some(seen[0] & (1 << MANUAL_SENSOR) != 0))
        }
        None => Ok(None),
        _ => Err(CameraMetadataError::MalformedRequestCapabilities),
    }
}

impl CameraManualSensorLimits {
    /// Check requested values without applying Android's possible clamping,
    /// enforcing exact settings, or claiming a capture combination works.
    /// When provided, the selected stream minimum is checked independently.
    pub fn assess(
        self,
        target: CameraManualSensorTarget,
        selected_stream_minimum: Option<core::time::Duration>,
    ) -> CameraManualSensorAssessment {
        use CameraManualSensorAssessment::*;
        if target.exposure.is_zero()
            || self.exposure.is_some_and(|(min, max)| !(min..=max).contains(&target.exposure))
        {
            return ExposureOutsideRange;
        }
        if target.sensitivity_iso == 0
            || self.sensitivity_iso.is_some_and(|(min, max)| !(min..=max).contains(&target.sensitivity_iso))
        {
            return SensitivityOutsideRange;
        }
        if target.frame_duration.is_zero()
            || self.maximum_frame_duration.is_some_and(|max| target.frame_duration > max)
        {
            return FrameDurationOutsideRange;
        }
        if target.exposure > target.frame_duration {
            return ExposureLongerThanFrame;
        }
        if selected_stream_minimum.is_some_and(|min| target.frame_duration < min) {
            return BelowSelectedStreamMinimum;
        }
        if self.exposure.is_none() || self.sensitivity_iso.is_none() || self.maximum_frame_duration.is_none() {
            return IncompleteLimits;
        }
        WithinAdvertisedBounds
    }
}

fn exposure_limits(
    values: Option<CameraMetadataValues<'_>>,
) -> Result<Option<(core::time::Duration, core::time::Duration)>, CameraMetadataError> {
    match values {
        Some(CameraMetadataValues::Int64([min, max])) if *min > 0 && min <= max =>
            Ok(Some((core::time::Duration::from_nanos(*min as u64), core::time::Duration::from_nanos(*max as u64)))),
        None => Ok(None),
        _ => Err(CameraMetadataError::MalformedManualSensorLimits),
    }
}

fn sensitivity_limits(
    values: Option<CameraMetadataValues<'_>>,
) -> Result<Option<(u32, u32)>, CameraMetadataError> {
    match values {
        Some(CameraMetadataValues::Int32([min, max])) if *min > 0 && min <= max =>
            Ok(Some((*min as u32, *max as u32))),
        None => Ok(None),
        _ => Err(CameraMetadataError::MalformedManualSensorLimits),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraLensFacing {
    Front,
    Back,
    External,
    Unrecognized(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraHardwareLevel {
    Limited,
    Full,
    Legacy,
    Level3,
    External,
    Unrecognized(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraSensorOrientation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}
impl CameraSensorOrientation {
    pub fn degrees(self) -> u16 {
        match self {
            Self::Deg0 => 0,
            Self::Deg90 => 90,
            Self::Deg180 => 180,
            Self::Deg270 => 270,
        }
    }

    /// Calculate the unmirrored clockwise buffer rotation for a front or
    /// back camera. The caller supplies the current counter-clockwise display
    /// angle and a sensor orientation already resolved for this device state.
    /// Unsupported facing or non-quarter-turn inputs return None rather
    /// than guessing how an external/unknown sensor is mounted.
    pub fn preview_buffer_rotation(
        self,
        facing: CameraLensFacing,
        display_ccw_degrees: u16,
    ) -> Option<super::BufferRotation> {
        super::BufferRotation::from_clockwise_degrees(display_ccw_degrees)?;
        let clockwise = match facing {
            CameraLensFacing::Front => 360 + display_ccw_degrees - self.degrees(),
            CameraLensFacing::Back => self.degrees() + display_ccw_degrees,
            _ => return None,
        };
        super::BufferRotation::from_clockwise_degrees(clockwise % 360)
    }

    fn decode(raw: i64) -> Option<Self> {
        match raw {
            0 => Some(Self::Deg0),
            90 => Some(Self::Deg90),
            180 => Some(Self::Deg180),
            270 => Some(Self::Deg270),
            _ => None,
        }
    }
}

/// Read-only static device metadata, not current display rotation, capture
/// orientation, or a promise that permission has been granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraPlacement {
    pub facing: Option<CameraLensFacing>,
    pub hardware_level: Option<CameraHardwareLevel>,
    pub sensor_orientation: Option<CameraSensorOrientation>,
}

/// Timestamp domain advertised for this camera's SENSOR_TIMESTAMP metadata.
/// Not an actual timestamp, offset measurement, or proof of frame delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraTimestampSource {
    /// Camera-local monotonic timestamps; do not assume a shared clock.
    CameraLocal,
    /// Android elapsedRealtimeNanos domain, i.e. CLOCK_BOOTTIME.
    BootTime,
    Unrecognized(u8),
}
impl CameraTimestampSource {
    fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::CameraLocal,
            1 => Self::BootTime,
            other => Self::Unrecognized(other),
        }
    }
}

fn orientation_for_state(
    values: &[i64],
    state_mask: u64,
) -> Result<Option<CameraSensorOrientation>, CameraMetadataError> {
    let (rows, tail) = values.as_chunks::<2>();
    if !tail.is_empty() {
        return Err(CameraMetadataError::MalformedOrientationMap);
    }
    let mut found = None;
    for &[mask, orientation] in rows {
        let orientation = CameraSensorOrientation::decode(orientation)
            .ok_or(CameraMetadataError::MalformedOrientationMap)?;
        if mask as u64 == state_mask && found.replace(orientation).is_some() {
            return Err(CameraMetadataError::MalformedOrientationMap);
        }
    }
    Ok(found)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraStreamDirection {
    Output,
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraStreamMode {
    pub format: i32,
    pub width: u32,
    pub height: u32,
    pub direction: CameraStreamDirection,
}

/// Validated view of the public static stream tuples. No copies and no
/// proposed session configuration or claim that tuples work simultaneously.
pub struct CameraStreamCatalog<'a>(core::slice::Iter<'a, [i32; 4]>);

fn stream_catalog(raw: &[i32]) -> Result<CameraStreamCatalog<'_>, CameraMetadataError> {
    let (chunks, remainder) = raw.as_chunks::<4>();
    if !remainder.is_empty()
        || chunks
            .iter()
            .any(|row| row[1] <= 0 || row[2] <= 0 || !matches!(row[3], 0 | 1))
    {
        return Err(CameraMetadataError::MalformedStreamCatalog);
    }
    Ok(CameraStreamCatalog(chunks.iter()))
}
impl Iterator for CameraStreamCatalog<'_> {
    type Item = CameraStreamMode;
    fn next(&mut self) -> Option<Self::Item> {
        // stream_catalog only admits complete, positive, documented tuples.
        let row = self.0.next()?;
        Some(CameraStreamMode {
            format: row[0],
            width: row[1] as u32,
            height: row[2] as u32,
            direction: if row[3] == 0 {
                CameraStreamDirection::Output
            } else {
                CameraStreamDirection::Input
            },
        })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl ExactSizeIterator for CameraStreamCatalog<'_> {}

/// Static maximum delay, in result frames, for new request controls to
/// synchronize. This is not pipeline depth or a duration in milliseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraControlSyncLatency {
    PerFrameControl,
    FrameBound(core::num::NonZeroU32),
    Unknown,
}

/// The sync value from one capture-result metadata snapshot. The frame
/// number is Android's correlation key, not a timestamp or request ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraCaptureSync {
    Frame(u64),
    Converging,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraRequestPipeline {
    pub maximum_depth: Option<core::num::NonZeroU8>,
    pub control_sync_latency: Option<CameraControlSyncLatency>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraCaptureProgress {
    pub pipeline_depth: Option<core::num::NonZeroU8>,
    pub sync: Option<CameraCaptureSync>,
}

#[cfg(any(target_os = "android", test))]
fn camera_depth(
    value: Option<CameraMetadataValues<'_>>,
) -> Result<Option<core::num::NonZeroU8>, CameraMetadataError> {
    match value {
        Some(CameraMetadataValues::Bytes([depth])) => core::num::NonZeroU8::new(*depth)
            .map(Some)
            .ok_or(CameraMetadataError::MalformedPipelineMetadata),
        Some(_) => Err(CameraMetadataError::MalformedPipelineMetadata),
        None => Ok(None),
    }
}

#[cfg(any(target_os = "android", test))]
fn control_sync_latency(
    value: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraControlSyncLatency>, CameraMetadataError> {
    use CameraControlSyncLatency::*;
    match value {
        Some(CameraMetadataValues::Int32([-1])) => Ok(Some(Unknown)),
        Some(CameraMetadataValues::Int32([0])) => Ok(Some(PerFrameControl)),
        Some(CameraMetadataValues::Int32([frames])) => u32::try_from(*frames)
            .ok()
            .and_then(core::num::NonZeroU32::new)
            .map(|frames| Some(FrameBound(frames)))
            .ok_or(CameraMetadataError::MalformedPipelineMetadata),
        Some(_) => Err(CameraMetadataError::MalformedPipelineMetadata),
        None => Ok(None),
    }
}

#[cfg(any(target_os = "android", test))]
fn capture_sync(
    value: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraCaptureSync>, CameraMetadataError> {
    use CameraCaptureSync::*;
    match value {
        Some(CameraMetadataValues::Int64([-2])) => Ok(Some(Unknown)),
        Some(CameraMetadataValues::Int64([-1])) => Ok(Some(Converging)),
        Some(CameraMetadataValues::Int64([frame])) => u64::try_from(*frame)
            .map(|frame| Some(Frame(frame)))
            .map_err(|_| CameraMetadataError::MalformedPipelineMetadata),
        Some(_) => Err(CameraMetadataError::MalformedPipelineMetadata),
        None => Ok(None),
    }
}

#[cfg(test)]
#[test]
fn camera_request_latency_and_result_sentinels_never_turn_into_frame_numbers() {
    use CameraMetadataValues::{Bytes, Int32, Int64};
    let invalid = Err(CameraMetadataError::MalformedPipelineMetadata);
    assert_eq!(camera_depth(None), Ok(None));
    assert_eq!(camera_depth(Some(Bytes(&[8]))).unwrap().unwrap().get(), 8);
    assert_eq!(camera_depth(Some(Bytes(&[0]))), invalid);
    assert_eq!(
        control_sync_latency(Some(Int32(&[-1]))),
        Ok(Some(CameraControlSyncLatency::Unknown))
    );
    assert_eq!(
        control_sync_latency(Some(Int32(&[0]))),
        Ok(Some(CameraControlSyncLatency::PerFrameControl))
    );
    assert_eq!(
        control_sync_latency(Some(Int32(&[4]))).unwrap(),
        core::num::NonZeroU32::new(4).map(CameraControlSyncLatency::FrameBound)
    );
    assert_eq!(
        control_sync_latency(Some(Int32(&[-2]))),
        Err(CameraMetadataError::MalformedPipelineMetadata)
    );
    assert_eq!(
        capture_sync(Some(Int64(&[-2]))),
        Ok(Some(CameraCaptureSync::Unknown))
    );
    assert_eq!(
        capture_sync(Some(Int64(&[-1]))),
        Ok(Some(CameraCaptureSync::Converging))
    );
    assert_eq!(
        capture_sync(Some(Int64(&[0]))),
        Ok(Some(CameraCaptureSync::Frame(0)))
    );
    assert_eq!(
        capture_sync(Some(Int64(&[-3]))),
        Err(CameraMetadataError::MalformedPipelineMetadata)
    );
    assert_eq!(
        capture_sync(Some(Int32(&[1]))),
        Err(CameraMetadataError::MalformedPipelineMetadata)
    );
}
/// Counts of camera outputs in the three categories defined by the NDK.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraOutputCounts {
    pub raw: u32,
    pub processed_nonstalling: u32,
    pub processed_stalling: u32,
}

#[cfg(any(target_os = "android", test))]
fn output_capacity(raw: &[i32]) -> Result<CameraOutputCounts, CameraMetadataError> {
    let &[raw, nonstalling, stalling] = raw else {
        return Err(CameraMetadataError::MalformedOutputCapacity);
    };
    let checked =
        |count| u32::try_from(count).map_err(|_| CameraMetadataError::MalformedOutputCapacity);
    Ok(CameraOutputCounts {
        raw: checked(raw)?,
        processed_nonstalling: checked(nonstalling)?,
        processed_stalling: checked(stalling)?,
    })
}

/// Necessary per-category capacity check. No session is configured and a
/// count fit does not guarantee that a concrete format/size combination works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraOutputCapacityCheck {
    pub available_after_request: CameraOutputCounts,
    pub over_capacity: CameraOutputCounts,
}

impl CameraOutputCounts {
    /// When `self` is the advertised capacity, compare a caller-classified
    /// set of outputs. Slack in one category cannot pay for another.
    pub fn check_output_counts(self, requested: Self) -> CameraOutputCapacityCheck {
        fn positive_difference(a: CameraOutputCounts, b: CameraOutputCounts) -> CameraOutputCounts {
            CameraOutputCounts {
                raw: a.raw.saturating_sub(b.raw),
                processed_nonstalling: a
                    .processed_nonstalling
                    .saturating_sub(b.processed_nonstalling),
                processed_stalling: a.processed_stalling.saturating_sub(b.processed_stalling),
            }
        }
        CameraOutputCapacityCheck {
            available_after_request: positive_difference(self, requested),
            over_capacity: positive_difference(requested, self),
        }
    }
}
impl CameraOutputCapacityCheck {
    pub fn within_counts(self) -> bool {
        self.over_capacity == CameraOutputCounts::default()
    }
}

#[cfg(test)]
#[test]
fn native_output_caps_preserve_zero_and_never_share_category_slack() {
    let cap = output_capacity(&[0, 3, 2]).unwrap();
    let check = cap.check_output_counts(output_capacity(&[1, 2, 4]).unwrap());
    assert!(!check.within_counts());
    assert_eq!(check.over_capacity, output_capacity(&[1, 0, 2]).unwrap());
    assert_eq!(
        check.available_after_request,
        output_capacity(&[0, 1, 0]).unwrap()
    );
    assert!(cap.check_output_counts(cap).within_counts());
    assert!(output_capacity(&[0, 0, 0]).is_ok());
    for invalid in [&[][..], &[1, 2], &[1, 2, 3, 4], &[0, -1, 1]] {
        assert_eq!(
            output_capacity(invalid),
            Err(CameraMetadataError::MalformedOutputCapacity)
        );
    }
}

/// A target capture-FPS range advertised for auto-exposure (AE).
/// Not an observed rate or a guarantee for any combination of streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraAeRateRange {
    pub minimum_fps: u32,
    pub maximum_fps: u32,
}

/// Borrowed, allocation-free static metadata, invalidated with the view.
#[derive(Clone, Debug)]
pub struct CameraAeRateRanges<'a>(core::slice::Iter<'a, [i32; 2]>);

#[cfg(any(target_os = "android", test))]
fn ae_rate_ranges(raw: &[i32]) -> Result<CameraAeRateRanges<'_>, CameraMetadataError> {
    let (pairs, remainder) = raw.as_chunks::<2>();
    if !remainder.is_empty()
        || pairs.is_empty()
        || pairs
            .iter()
            .any(|&[minimum, maximum]| minimum <= 0 || maximum < minimum)
    {
        return Err(CameraMetadataError::MalformedAeRates);
    }
    Ok(CameraAeRateRanges(pairs.iter()))
}

impl Iterator for CameraAeRateRanges<'_> {
    type Item = CameraAeRateRange;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|&[minimum, maximum]| CameraAeRateRange {
            minimum_fps: minimum as u32,
            maximum_fps: maximum as u32,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl ExactSizeIterator for CameraAeRateRanges<'_> {}

#[cfg(test)]
#[test]
fn ae_rate_ranges_validate_all_pairs_without_reordering() {
    let mut ranges = ae_rate_ranges(&[12, 30, 30, 30, 30, 60]).unwrap();
    assert_eq!(ranges.len(), 3);
    assert_eq!(
        ranges.next(),
        Some(CameraAeRateRange {
            minimum_fps: 12,
            maximum_fps: 30
        })
    );
    assert_eq!(
        ranges.next(),
        Some(CameraAeRateRange {
            minimum_fps: 30,
            maximum_fps: 30
        })
    );
    for invalid in [&[][..], &[30], &[0, 30], &[60, 30], &[12, 30, -1, 60]] {
        assert!(matches!(
            ae_rate_ranges(invalid),
            Err(CameraMetadataError::MalformedAeRates)
        ));
    }
}

/// Per-output static timing. This is not a measured frame rate or a
/// promise about concurrent streams or a device's current processing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraOutputTiming {
    /// A zero or absent minimum is not a usable duration.
    pub minimum_frame: Option<core::time::Duration>,
    /// Some(Duration::ZERO) means an explicit zero-stall entry.
    pub maximum_stall: Option<core::time::Duration>,
}

/// Static preflight for one desired integer FPS. None of these outcomes
/// reports a hardware measurement or certifies a stream combination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraAeTargetAssessment {
    OutsideAdvertisedRange,
    NoOutputs,
    ExceedsKnownOutputLimit {
        slowest_minimum: core::time::Duration,
    },
    MissingOutputTiming,
    WithinStaticBounds {
        slowest_minimum: core::time::Duration,
    },
}

impl CameraAeRateRange {
    /// Compare an integer rate against this advertised range and the longest
    /// documented output minimum-frame duration. A zero or missing native
    /// timing is unknown; a known violated bound is still conclusive.
    /// Uses a ceiling-rounded request period to tolerate one nanosecond of
    /// nominal frame-period quantization. Stall durations are intentionally
    /// not folded into this continuous-frame estimate.
    pub fn assess_target(
        self,
        fps: u32,
        outputs: &[CameraOutputTiming],
    ) -> CameraAeTargetAssessment {
        use CameraAeTargetAssessment::*;
        if fps == 0
            || self.minimum_fps == 0
            || !(self.minimum_fps..=self.maximum_fps).contains(&fps)
        {
            return OutsideAdvertisedRange;
        }
        if outputs.is_empty() {
            return NoOutputs;
        }
        let mut slowest_minimum = core::time::Duration::ZERO;
        let mut unknown = false;
        for output in outputs {
            match output.minimum_frame {
                Some(duration) if !duration.is_zero() => {
                    slowest_minimum = slowest_minimum.max(duration)
                }
                _ => unknown = true,
            }
        }
        let target_period =
            core::time::Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(fps)));
        if slowest_minimum > target_period {
            ExceedsKnownOutputLimit { slowest_minimum }
        } else if unknown {
            MissingOutputTiming
        } else {
            WithinStaticBounds { slowest_minimum }
        }
    }
}

#[cfg(test)]
#[test]
fn metadata_rate_preflight_uses_slowest_output_and_never_assumes_missing_timing() {
    use CameraAeTargetAssessment::*;
    use core::time::Duration;
    let range = CameraAeRateRange {
        minimum_fps: 15,
        maximum_fps: 60,
    };
    let timing = |ns: Option<u64>| CameraOutputTiming {
        minimum_frame: ns.map(Duration::from_nanos),
        maximum_stall: Some(Duration::from_secs(1)),
    };
    let quantized = 33_333_334;
    let slowest = Duration::from_nanos(quantized);
    assert_eq!(
        range.assess_target(30, &[timing(Some(10_000_000)), timing(Some(quantized))]),
        WithinStaticBounds {
            slowest_minimum: slowest
        }
    );
    assert_eq!(
        range.assess_target(60, &[timing(None), timing(Some(quantized))]),
        ExceedsKnownOutputLimit {
            slowest_minimum: slowest
        }
    );
    assert_eq!(
        range.assess_target(30, &[timing(Some(0))]),
        MissingOutputTiming
    );
    assert_eq!(range.assess_target(30, &[]), NoOutputs);
    assert_eq!(range.assess_target(0, &[]), OutsideAdvertisedRange);
    assert_eq!(
        range.assess_target(120, &[timing(Some(1))]),
        OutsideAdvertisedRange
    );
}

fn duration_for(
    rows: &[i64],
    mode: CameraStreamMode,
) -> Result<Option<core::time::Duration>, CameraMetadataError> {
    let (rows, remainder) = rows.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(CameraMetadataError::MalformedOutputTiming);
    }
    let mut result = None;
    for &[format, width, height, duration] in rows {
        let format =
            i32::try_from(format).map_err(|_| CameraMetadataError::MalformedOutputTiming)?;
        let width = u32::try_from(width).map_err(|_| CameraMetadataError::MalformedOutputTiming)?;
        let height =
            u32::try_from(height).map_err(|_| CameraMetadataError::MalformedOutputTiming)?;
        if width == 0 || height == 0 {
            return Err(CameraMetadataError::MalformedOutputTiming);
        }
        let duration =
            u64::try_from(duration).map_err(|_| CameraMetadataError::MalformedOutputTiming)?;
        if (format, width, height) == (mode.format, mode.width, mode.height) {
            let duration = core::time::Duration::from_nanos(duration);
            if result.is_some_and(|previous| previous != duration) {
                return Err(CameraMetadataError::MalformedOutputTiming);
            }
            result = Some(duration);
        }
    }
    Ok(result)
}

// Safety: actual allocation bounds, initialization and immutability across
// the returned borrow are supplied by the enclosing NDK API contract.
unsafe fn borrowed_values<'a, T>(
    pointer: *const T,
    len: usize,
) -> Result<&'a [T], CameraMetadataError> {
    if len == 0 {
        return Ok(&[]);
    }
    if pointer.is_null() || !pointer.is_aligned() || len > isize::MAX as usize / size_of::<T>() {
        return Err(CameraMetadataError::InvalidStorage);
    }
    // SAFETY: caller supplies the platform's reserved readable allocation;
    // null, alignment and Rust's object-size limit have also been checked.
    Ok(unsafe { core::slice::from_raw_parts(pointer, len) })
}

#[repr(C)]
struct CameraIdListAbi {
    count: c_int,
    ids: *mut *const c_char,
}

// Bound the untrusted vendor count before borrowing the short pointer table.
const MAX_LISTED_CAMERAS: usize = 256;

// SAFETY: list and its pointer table must be produced by the public NDK and
// remain alive/unchanged. String pointers are not dereferenced here.
unsafe fn camera_id_pointers(list: &CameraIdListAbi) -> Result<&[*const c_char], CameraMetadataError> {
    let count = usize::try_from(list.count).map_err(|_| CameraMetadataError::MalformedIdList)?;
    if count > MAX_LISTED_CAMERAS {
        return Err(CameraMetadataError::MalformedIdList);
    }
    let ids = unsafe { borrowed_values(list.ids.cast_const(), count) }
        .map_err(|_| CameraMetadataError::MalformedIdList)?;
    if ids.iter().any(|id| id.is_null()) {
        return Err(CameraMetadataError::MalformedIdList);
    }
    Ok(ids)
}

#[cfg(test)]
#[test]
fn native_camera_id_table_refuses_malformed_pointer_shapes() {
    let mut pointers = [c"rear".as_ptr(), c"front".as_ptr()];
    let list = CameraIdListAbi { count: 2, ids: pointers.as_mut_ptr() };
    assert_eq!(unsafe { camera_id_pointers(&list) }.unwrap(), &pointers);
    for count in [-1, 1, (MAX_LISTED_CAMERAS + 1) as c_int] {
        let invalid = CameraIdListAbi { count, ids: core::ptr::null_mut() };
        assert_eq!(unsafe { camera_id_pointers(&invalid) }, Err(CameraMetadataError::MalformedIdList));
    }
    let empty = CameraIdListAbi { count: 0, ids: core::ptr::null_mut() };
    assert!(unsafe { camera_id_pointers(&empty) }.unwrap().is_empty());
    let mut missing = [core::ptr::null()];
    let malformed = CameraIdListAbi { count: 1, ids: missing.as_mut_ptr() };
    assert_eq!(unsafe { camera_id_pointers(&malformed) }, Err(CameraMetadataError::MalformedIdList));
}

impl EntryAbi {
    // Safety: a successful NDK lookup provided storage for the result and
    // keeps those bytes alive and unchanged for 'a.
    unsafe fn decode<'a>(&self) -> Result<CameraMetadataValues<'a>, CameraMetadataError> {
        use CameraMetadataValues as V;
        let count = self.count as usize;
        macro_rules! values {
            ($tag:ident) => {{
                // SAFETY: the validated discriminator selects the exact type.
                unsafe { borrowed_values(self.data.cast(), count) }.map(V::$tag)
            }};
        }
        match self.kind {
            0 => values!(Bytes),
            1 => values!(Int32),
            2 => values!(Float),
            3 => values!(Int64),
            4 => values!(Double),
            5 => values!(Rational),
            kind => Err(CameraMetadataError::UnknownType(kind)),
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use core::{ffi::CStr, marker::PhantomData, mem::MaybeUninit};

    type LogicalMultiCamera = unsafe extern "C" fn(
        *const c_void, *mut usize, *mut *const *const c_char,
    ) -> bool;

    fn logical_multi_camera() -> Option<LogicalMultiCamera> {
        use std::sync::OnceLock;
        static SYMBOL: OnceLock<Option<LogicalMultiCamera>> = OnceLock::new();
        *SYMBOL.get_or_init(|| {
            super::super::ndk_symbols::resolve_ndk_table(c"libcamera2ndk.so", |lookup| {
                let symbol = lookup(c"ACameraMetadata_isLogicalMultiCamera")?;
                // SAFETY: public API 29 signature checked against NDK headers.
                Some(unsafe { core::mem::transmute::<*mut c_void, LogicalMultiCamera>(symbol.as_ptr()) })
            })
        })
    }

    const METADATA_NOT_FOUND: i32 = -10004;
    const CONTROL_MAX_REGIONS: u32 = 0x0001_001c;
    const CONTROL_ZOOM_RATIO_RANGE: u32 = 0x0001_002e;
    const MAX_DIGITAL_ZOOM: u32 = 0x000d_0004;
    const CROPPING_TYPE: u32 = 0x000d_000d;
    const STREAM_CONFIGURATIONS: u32 = 0x000d_000a;
    const MIN_FRAME_DURATIONS: u32 = 0x000d_000b;
    const STALL_DURATIONS: u32 = 0x000d_000c;
    const LENS_FACING: u32 = 0x0008_0005;
    const LENS_POSE_ROTATION: u32 = 0x0008_0006;
    const LENS_POSE_TRANSLATION: u32 = 0x0008_0007;
    const LENS_INTRINSIC_CALIBRATION: u32 = 0x0008_000a;
    const LENS_POSE_REFERENCE: u32 = 0x0008_000c;
    const LEGACY_LENS_DISTORTION: u32 = 0x0008_000d;
    const SENSOR_ORIENTATION: u32 = 0x000e_000e;
    const SENSOR_TIMESTAMP_SOURCE: u32 = 0x000f_0008;
    const HARDWARE_LEVEL: u32 = 0x0015_0000;
    const DEVICE_STATE_ORIENTATIONS: u32 = 0x0015_0003;

    #[allow(non_snake_case)]
    #[link(name = "camera2ndk")]
    extern "C" {
        fn ACameraManager_create() -> *mut c_void;
        fn ACameraManager_delete(manager: *mut c_void);
        fn ACameraManager_getCameraIdList(manager: *mut c_void, ids: *mut *mut CameraIdListAbi) -> i32;
        fn ACameraManager_deleteCameraIdList(ids: *mut CameraIdListAbi);
        fn ACameraManager_getCameraCharacteristics(
            manager: *mut c_void,
            camera_id: *const core::ffi::c_char,
            characteristics: *mut *mut c_void,
        ) -> i32;
        fn ACameraMetadata_getConstEntry(
            metadata: *const c_void,
            tag: u32,
            out: *mut EntryAbi,
        ) -> i32;
        fn ACameraMetadata_getAllTags(
            metadata: *const c_void,
            count: *mut i32,
            tags: *mut *const u32,
        ) -> i32;
        fn ACameraMetadata_copy(metadata: *const c_void) -> *mut c_void;
        fn ACameraMetadata_free(metadata: *mut c_void);
    }

    /// Live app-owned metadata or callback-borrowed metadata. Use only the
    /// NDK callback lifetime unless you explicitly make a snapshot.
    pub struct CameraMetadataRef<'a> {
        raw: NonNull<c_void>,
        _borrow: PhantomData<&'a c_void>,
    }

    /// Independent copy; frees only its own Android metadata on drop.
    pub struct CameraMetadataSnapshot(NonNull<c_void>);

    /// Snapshot of public camera IDs currently visible to this app.
    /// Strings borrow the NDK's native allocation. This does not open a camera,
    /// request permissions, report attributes, or observe subsequent changes.
    pub struct VisibleCameraIds {
        raw: NonNull<CameraIdListAbi>,
        count: usize,
    }
    impl VisibleCameraIds {
        pub fn len(&self) -> usize {
            self.count
        }

        pub fn is_empty(&self) -> bool {
            self.count == 0
        }

        /// Return an opaque ID suitable for this app's characteristics query.
        /// No inference about physical availability is made.
        pub fn get(&self, index: usize) -> Option<&CStr> {
            if index >= self.count {
                return None;
            }
            // SAFETY: successful NDK output stays alive until our Drop. The
            // table, all pointers and the bounded index have been checked.
            let id = unsafe { self.raw.as_ref().ids.add(index).read() };
            // SAFETY: the NDK defines each ID as a NUL-terminated C string
            // in the allocation. This borrow cannot outlive the owned list.
            Some(unsafe { CStr::from_ptr(id) })
        }

        pub fn iter(&self) -> impl ExactSizeIterator<Item = &CStr> + '_ {
            (0..self.count).map(|index| self.get(index).expect("validated camera ID index"))
        }
    }
    impl Drop for VisibleCameraIds {
        fn drop(&mut self) {
            // SAFETY: exactly one owned result of ACameraManager_getCameraIdList.
            unsafe { ACameraManager_deleteCameraIdList(self.raw.as_ptr()) }
        }
    }

    /// Read-only app camera manager. Does not open devices or create sessions.
    pub struct CameraCharacteristicsSource(NonNull<c_void>);

    impl CameraCharacteristicsSource {
        pub fn new() -> Result<Self, CameraMetadataError> {
            // SAFETY: no arguments. Null is checked before taking ownership.
            let manager = unsafe { ACameraManager_create() };
            NonNull::new(manager)
                .map(Self)
                .ok_or(CameraMetadataError::ManagerUnavailable)
        }

        /// Observe one explicitly selected camera's latest public readiness
        /// without opening it. This is not evidence of who uses the device.
        pub fn subscribe_availability(
            &self,
            id: &CStr,
        ) -> Result<super::super::CameraAvailability<'_>, super::super::CameraAvailabilityError> {
            // SAFETY: the subscription borrows this live NDK manager.
            unsafe { super::super::CameraAvailability::register(self, self.0, id, false) }
        }

        /// Observe one selected camera and additionally signal changes on
        /// a private nonblocking counter usable by an app-owned Looper.
        /// Initial readiness is included if Android reports it.
        pub fn subscribe_availability_with_events(
            &self,
            id: &CStr,
        ) -> Result<super::super::CameraAvailability<'_>, super::super::CameraAvailabilityError> {
            // SAFETY: the subscription borrows this live NDK manager.
            unsafe { super::super::CameraAvailability::register(self, self.0, id, true) }
        }

        /// Observe one selected ID plus Android's unscoped access-priority
        /// hint on the same private Looper wake channel. This does not open
        /// a camera, identify other clients, or try to preempt them.
        /// Returns None when the public API 29 functions are unavailable.
        pub fn subscribe_availability_with_priority_events(
            &self,
            id: &CStr,
        ) -> Result<Option<super::super::CameraAvailability<'_>>, super::super::CameraAvailabilityError> {
            // SAFETY: the subscription borrows this live public NDK manager.
            unsafe { super::super::CameraAvailability::register_with_priorities(self, self.0, id) }
        }

        /// Take one public, app-visible camera list snapshot without opening
        /// a device. It includes cameras already in use and can outlive this
        /// manager; refresh explicitly if current membership matters.
        pub fn visible_ids(&self) -> Result<VisibleCameraIds, CameraMetadataError> {
            let mut raw = core::ptr::null_mut();
            // SAFETY: self is a live app-owned manager and raw is a writable
            // out-parameter. Only a successful result transfers ownership.
            let status = unsafe { ACameraManager_getCameraIdList(self.0.as_ptr(), &mut raw) };
            if status != 0 {
                return Err(CameraMetadataError::Platform(status));
            }
            let raw = NonNull::new(raw).ok_or(CameraMetadataError::MissingOutput)?;
            let mut owned = VisibleCameraIds { raw, count: 0 };
            // SAFETY: ownership is acquired before validation so malformed
            // successful outputs still take the documented NDK deletion path.
            owned.count = unsafe { camera_id_pointers(raw.as_ref()) }?.len();
            Ok(owned)
        }

        /// Query this selected camera's reported logical multi-camera
        /// membership, without opening it. Copies just the opaque member IDs
        /// while the static metadata (and its native pointers) is live.
        pub fn logical_topology(
            &mut self,
            camera_id: &CStr,
        ) -> Result<super::super::CameraLogicalTopology, CameraMetadataError> {
            use super::super::{camera_topology::copy_physical_ids, CameraLogicalTopology as T};
            if camera_id.is_empty() {
                return Err(CameraMetadataError::InvalidCameraId);
            }
            let Some(query) = logical_multi_camera() else {
                return Ok(T::Unsupported);
            };
            let metadata = self.characteristics(camera_id)?;
            let mut count = 0;
            let mut pointers = core::ptr::null();
            // SAFETY: this is owned static metadata, not a capture result.
            // Both output slots are writable and used only on success.
            if !unsafe { query(metadata.0.as_ptr(), &mut count, &mut pointers) } {
                return Ok(T::NotLogical);
            }
            // SAFETY: the NDK owns and keeps the exact ID storage live as
            // long as the static metadata, which remains alive for this copy.
            unsafe { copy_physical_ids(pointers, count) }
                .map(T::Logical)
                .map_err(|_| CameraMetadataError::MalformedIdList)
        }

        /// Query one explicitly selected camera's static characteristics.
        /// The returned metadata owns its allocation independent of the manager.
        pub fn characteristics(
            &mut self,
            camera_id: &core::ffi::CStr,
        ) -> Result<CameraMetadataSnapshot, CameraMetadataError> {
            if camera_id.is_empty() {
                return Err(CameraMetadataError::InvalidCameraId);
            }
            let mut result = core::ptr::null_mut();
            // SAFETY: owned manager, live null-terminated ID, writable exact out slot.
            let status = unsafe {
                ACameraManager_getCameraCharacteristics(
                    self.0.as_ptr(),
                    camera_id.as_ptr(),
                    &mut result,
                )
            };
            if status != 0 {
                return Err(CameraMetadataError::Platform(status));
            }
            NonNull::new(result)
                .map(CameraMetadataSnapshot)
                .ok_or(CameraMetadataError::MissingOutput)
        }
    }
    impl Drop for CameraCharacteristicsSource {
        fn drop(&mut self) {
            // SAFETY: matching deletion of a uniquely owned manager.
            unsafe { ACameraManager_delete(self.0.as_ptr()) };
        }
    }

    impl<'a> CameraMetadataRef<'a> {
        /// Borrow metadata provided by a public Android NDK API. This does
        /// not transfer ownership and never frees the supplied object.
        ///
        /// # Safety
        /// Non-null `raw` must refer to valid `ACameraMetadata`, remain live
        /// and readable for `'a`, and not be freed concurrently. The caller
        /// must serialize access to this metadata, including through other
        /// aliases, and respect the producing NDK callback's thread/lifetime.
        pub unsafe fn from_raw(raw: *const c_void) -> Option<Self> {
            NonNull::new(raw.cast_mut()).map(|raw| Self {
                raw,
                _borrow: PhantomData,
            })
        }

        /// Read a value array without copying. Its storage belongs to the
        /// metadata. Unknown tags are not platform failures.
        pub fn entry(
            &mut self,
            tag: u32,
        ) -> Result<Option<CameraMetadataValues<'_>>, CameraMetadataError> {
            let mut out = MaybeUninit::<EntryAbi>::uninit();
            // SAFETY: live metadata and an aligned writable output struct.
            let status =
                unsafe { ACameraMetadata_getConstEntry(self.raw.as_ptr(), tag, out.as_mut_ptr()) };
            match status {
                METADATA_NOT_FOUND => Ok(None),
                0 => {
                    // SAFETY: only success initializes the complete entry.
                    let entry = unsafe { out.assume_init() };
                    if entry.tag != tag {
                        return Err(CameraMetadataError::InconsistentTag);
                    }
                    // SAFETY: the NDK owns the entry storage through this borrow.
                    unsafe { entry.decode() }.map(Some)
                }
                code => Err(CameraMetadataError::Platform(code)),
            }
        }

        /// Borrow the public tag list. Android retains ownership of its storage.
        pub fn tags(&mut self) -> Result<&[u32], CameraMetadataError> {
            let mut count = 0i32;
            let mut tags = core::ptr::null();
            // SAFETY: NDK receives live metadata and exact writable outputs.
            let status =
                unsafe { ACameraMetadata_getAllTags(self.raw.as_ptr(), &mut count, &mut tags) };
            if status != 0 {
                return Err(CameraMetadataError::Platform(status));
            }
            let count = usize::try_from(count).map_err(|_| CameraMetadataError::InvalidStorage)?;
            // SAFETY: Android guarantees valid storage until metadata is freed.
            unsafe { borrowed_values(tags, count) }
        }

        /// Read optional static camera placement metadata from this view.
        /// The static sensor rotation is not a fold-state or per-frame query.
        pub fn placement(&mut self) -> Result<CameraPlacement, CameraMetadataError> {
            let facing = self.placement_byte(LENS_FACING)?.map(|n| match n {
                0 => CameraLensFacing::Front,
                1 => CameraLensFacing::Back,
                2 => CameraLensFacing::External,
                n => CameraLensFacing::Unrecognized(n),
            });
            let hardware_level = self.placement_byte(HARDWARE_LEVEL)?.map(|n| match n {
                0 => CameraHardwareLevel::Limited,
                1 => CameraHardwareLevel::Full,
                2 => CameraHardwareLevel::Legacy,
                3 => CameraHardwareLevel::Level3,
                4 => CameraHardwareLevel::External,
                n => CameraHardwareLevel::Unrecognized(n),
            });
            let sensor_orientation = match self.entry(SENSOR_ORIENTATION)? {
                Some(CameraMetadataValues::Int32([n])) => Some(
                    CameraSensorOrientation::decode(i64::from(*n))
                        .ok_or(CameraMetadataError::MalformedPlacement)?,
                ),
                Some(_) => return Err(CameraMetadataError::MalformedPlacement),
                None => None,
            };
            Ok(CameraPlacement {
                facing,
                hardware_level,
                sensor_orientation,
            })
        }

        fn placement_byte(&mut self, tag: u32) -> Result<Option<u8>, CameraMetadataError> {
            match self.entry(tag)? {
                Some(CameraMetadataValues::Bytes([n])) => Ok(Some(*n)),
                Some(_) => Err(CameraMetadataError::MalformedPlacement),
                None => Ok(None),
            }
        }

        /// Read static advertised sensor test patterns. Neither opens the
        /// camera nor applies any pattern. None means the key is absent.
        pub fn sensor_test_patterns(&mut self) -> Result<Option<CameraSensorTestPatterns<'_>>, CameraMetadataError> {
            const MODES: u32 = 0x000e_0019;
            available_test_patterns(self.entry(MODES)?)
        }

        /// Read static RAW sensor metadata without opening the camera,
        /// requesting permission or taking a capture. Per-frame dynamic
        /// black and white levels remain distinct.
        pub fn raw_static_levels(&mut self) -> Result<CameraRawStaticLevels, CameraMetadataError> {
            const FILTER: u32 = 0x000f_0002;
            const BLACK: u32 = 0x000e_000c;
            const WHITE: u32 = 0x000f_0007;
            Ok(CameraRawStaticLevels {
                color_filter_arrangement: static_raw_filter(self.entry(FILTER)?)?,
                black_offsets: static_raw_black(self.entry(BLACK)?)?,
                white_level: static_raw_white(self.entry(WHITE)?)?,
            })
        }

        /// Read optional standard-resolution lens calibration from this
        /// app-owned native metadata snapshot. Missing is not malformed.
        pub fn lens_intrinsics(&mut self) -> Result<Option<CameraLensIntrinsics>, CameraMetadataError> {
            lens_intrinsics(self.entry(LENS_INTRINSIC_CALIBRATION)?)
        }

        /// Copy independently optional extrinsics from this native metadata
        /// snapshot. Does not open the camera or request CAMERA permission.
        pub fn lens_pose(&mut self) -> Result<CameraLensPose, CameraMetadataError> {
            Ok(CameraLensPose {
                rotation_xyzw: decode_pose_rotation(self.entry(LENS_POSE_ROTATION)?)?,
                optical_center_meters: decode_pose_floats(self.entry(LENS_POSE_TRANSLATION)?)?,
                reference: decode_pose_reference(self.entry(LENS_POSE_REFERENCE)?)?,
            })
        }

        /// Read only the older public five-coefficient fit, if reported.
        /// This never substitutes it for newer model-specific metadata.
        pub fn legacy_lens_distortion(
            &mut self,
        ) -> Result<Option<CameraLegacyBrownConrady>, CameraMetadataError> {
            legacy_lens_distortion(self.entry(LEGACY_LENS_DISTORTION)?)
        }

        /// Read the raw and corrected sensor coordinate bounds without
        /// opening a camera. NDK int32 extents are not right/bottom values.
        /// Read advertising metadata only. Missing tags stay absent and no
        /// camera, permission prompt, or capture session is created.
        pub fn zoom_capabilities(&mut self) -> Result<CameraZoomCapabilities, CameraMetadataError> {
            let ratio = match self.entry(CONTROL_ZOOM_RATIO_RANGE)? {
                None => None,
                Some(CameraMetadataValues::Float(values)) => Some(
                    <[f32; 2]>::try_from(values).map_err(|_| CameraMetadataError::MalformedZoomCapabilities)?
                ),
                Some(_) => return Err(CameraMetadataError::MalformedZoomCapabilities),
            };
            let maximum = match self.entry(MAX_DIGITAL_ZOOM)? {
                None => None,
                Some(CameraMetadataValues::Float(&[max])) => Some([max]),
                Some(_) => return Err(CameraMetadataError::MalformedZoomCapabilities),
            };
            zoom_capabilities(
                ratio.as_ref().map(|x| CameraMetadataValues::Float(x)),
                maximum.as_ref().map(|x| CameraMetadataValues::Float(x)),
                self.entry(CROPPING_TYPE)?,
            )
        }

        /// Read the independent static AE, AWB and AF region maxima.
        /// Missing metadata is not the same as reporting three zeroes.
        pub fn metering_limits(
            &mut self,
        ) -> Result<Option<super::super::CameraMeteringLimits>, CameraMetadataError> {
            super::super::CameraMeteringLimits::decode(self.entry(CONTROL_MAX_REGIONS)?)
        }

        /// Read advertised video and optical stabilization mode lists.
        /// Missing is not an implied OFF; unknown vendor bytes are kept.
        pub fn stabilization(&mut self) -> Result<super::super::CameraStabilization, CameraMetadataError> {
            use super::super::camera_stabilization::{
                decode_stabilization_modes, OPTICAL_STABILIZATION_MODES, VIDEO_STABILIZATION_MODES,
            };
            let video = decode_stabilization_modes(self.entry(VIDEO_STABILIZATION_MODES)?)?;
            let optical = decode_stabilization_modes(self.entry(OPTICAL_STABILIZATION_MODES)?)?;
            Ok(super::super::CameraStabilization { video, optical })
        }

        /// Read focus travel and calibration from the exact metadata object.
        pub fn focus_limits(&mut self) -> Result<super::super::CameraFocusLimits, CameraMetadataError> {
            use super::super::camera_focus::{
                decode_focus_calibration, decode_focus_scalar, CameraFocusLimits,
                FOCUS_DISTANCE_CALIBRATION, HYPERFOCAL_DISTANCE, MINIMUM_FOCUS_DISTANCE,
            };
            let minimum = decode_focus_scalar(self.entry(MINIMUM_FOCUS_DISTANCE)?)?;
            let hyperfocal = decode_focus_scalar(self.entry(HYPERFOCAL_DISTANCE)?)?;
            let calibration = decode_focus_calibration(self.entry(FOCUS_DISTANCE_CALIBRATION)?)?;
            Ok(CameraFocusLimits::from_decoded(minimum, hyperfocal, calibration))
        }

        /// Read separately advertised AE and AWB lock capabilities.
        /// Missing metadata and explicit unsupported remain distinct.
        pub fn auto_lock_capabilities(&mut self) -> Result<super::super::CameraAutoLockCapabilities, CameraMetadataError> {
            use super::super::camera_auto_lock::{decode_lock_availability, AE_LOCK_AVAILABLE, AWB_LOCK_AVAILABLE};
            let exposure = decode_lock_availability(self.entry(AE_LOCK_AVAILABLE)?)?;
            let white_balance = decode_lock_availability(self.entry(AWB_LOCK_AVAILABLE)?)?;
            Ok(super::super::CameraAutoLockCapabilities { exposure, white_balance })
        }

        /// Read static AE compensation bounds and exact rational EV step.
        /// None means no range was reported, unlike Android's fixed [0, 0].
        pub fn ae_compensation(&mut self) -> Result<Option<super::super::CameraAeCompensation>, CameraMetadataError> {
            use super::super::camera_ae_compensation::{
                CameraAeCompensation, AE_COMPENSATION_RANGE, AE_COMPENSATION_STEP,
            };
            let Some(range) = CameraAeCompensation::read_range(self.entry(AE_COMPENSATION_RANGE)?)? else {
                return Ok(None);
            };
            let step = if range == [0, 0] {
                None
            } else {
                self.entry(AE_COMPENSATION_STEP)?
            };
            CameraAeCompensation::from_range(range, step).map(Some)
        }

        pub fn sensor_arrays(&mut self) -> Result<CameraSensorArrays, CameraMetadataError> {
            const ACTIVE_ARRAY: u32 = 0x000f_0000;
            const PIXEL_ARRAY: u32 = 0x000f_0006;
            const PRE_CORRECTION_ARRAY: u32 = 0x000f_000a;
            fn copy<const N: usize>(
                values: Option<CameraMetadataValues<'_>>,
            ) -> Result<Option<[i32; N]>, CameraMetadataError> {
                match values {
                    Some(CameraMetadataValues::Int32(values)) => values.try_into().map(Some)
                        .map_err(|_| CameraMetadataError::MalformedSensorArrays),
                    Some(_) => Err(CameraMetadataError::MalformedSensorArrays),
                    None => Ok(None),
                }
            }
            let pixels = copy::<2>(self.entry(PIXEL_ARRAY)?)?;
            let corrected = copy::<4>(self.entry(ACTIVE_ARRAY)?)?;
            let pre = copy::<4>(self.entry(PRE_CORRECTION_ARRAY)?)?;
            sensor_arrays(
                pixels.as_ref().map(|v| CameraMetadataValues::Int32(v)),
                corrected.as_ref().map(|v| CameraMetadataValues::Int32(v)),
                pre.as_ref().map(|v| CameraMetadataValues::Int32(v)),
            )
        }

        /// Read documented sensor control bounds without opening a camera.
        /// Missing fields remain unknown instead of fabricated defaults.
        pub fn manual_sensor_limits(&mut self) -> Result<CameraManualSensorLimits, CameraMetadataError> {
            use core::time::Duration;
            const SENSITIVITY: u32 = 0x000f_0001;
            const EXPOSURE: u32 = 0x000f_0003;
            const MAX_FRAME: u32 = 0x000f_0004;
            const MAX_ANALOG: u32 = 0x000e_000d;
            let exposure = exposure_limits(self.entry(EXPOSURE)?)?;
            let sensitivity_iso = sensitivity_limits(self.entry(SENSITIVITY)?)?;
            let maximum_frame_duration = match self.entry(MAX_FRAME)? {
                Some(CameraMetadataValues::Int64([n])) if *n > 0 => Some(Duration::from_nanos(*n as u64)),
                None => None,
                _ => return Err(CameraMetadataError::MalformedManualSensorLimits),
            };
            let maximum_analog_iso = match self.entry(MAX_ANALOG)? {
                Some(CameraMetadataValues::Int32([iso])) if *iso > 0 => Some(*iso as u32),
                None => None,
                _ => return Err(CameraMetadataError::MalformedManualSensorLimits),
            };
            Ok(CameraManualSensorLimits { exposure, sensitivity_iso, maximum_frame_duration, maximum_analog_iso })
        }

        /// Read whether this metadata explicitly advertises MANUAL_SENSOR.
        /// Other capability values are not treated as evidence of support.
        pub fn has_manual_sensor_control(&mut self) -> Result<Option<bool>, CameraMetadataError> {
            const AVAILABLE_CAPABILITIES: u32 = 0x000c_000c;
            manual_sensor_advertised(self.entry(AVAILABLE_CAPABILITIES)?)
        }

        /// Combine the static manual capability, exact output catalog entry,
        /// and known numerical bounds. This makes no session support query,
        /// camera call, request submission, or claim about realized settings.
        pub fn preflight_manual_sensor(
            &mut self,
            output: CameraStreamMode,
            target: CameraManualSensorTarget,
        ) -> Result<CameraManualPreflight, CameraMetadataError> {
            match self.has_manual_sensor_control()? {
                None => return Ok(CameraManualPreflight::CapabilityNotReported),
                Some(false) => return Ok(CameraManualPreflight::ManualControlNotAdvertised),
                Some(true) => {}
            }
            let Some(timing) = self.output_timing(output)? else {
                return Ok(CameraManualPreflight::OutputNotAdvertised);
            };
            Ok(CameraManualPreflight::Assessed {
                limits: self.manual_sensor_limits()?.assess(target, timing.minimum_frame),
                has_stream_minimum: timing.minimum_frame.is_some(),
            })
        }

        /// Expose the static domain of future sensor timestamps. A missing
        /// field is not a camera-local value, and unrecognized values do not
        /// become boot time. No comparison to an audio/media clock is implied.
        pub fn timestamp_source(
            &mut self,
        ) -> Result<Option<CameraTimestampSource>, CameraMetadataError> {
            match self.entry(SENSOR_TIMESTAMP_SOURCE)? {
                Some(CameraMetadataValues::Bytes([raw])) => {
                    Ok(Some(CameraTimestampSource::from_raw(*raw)))
                }
                Some(_) => Err(CameraMetadataError::MalformedTimestampSource),
                None => Ok(None),
            }
        }

        /// Match the caller-supplied camera device-state combination exactly.
        /// This does not observe device folding or use a partial/default match.
        /// None means the platform has no map or no entry for the argument.
        pub fn orientation_for_device_state(
            &mut self,
            state_mask: u64,
        ) -> Result<Option<CameraSensorOrientation>, CameraMetadataError> {
            match self.entry(DEVICE_STATE_ORIENTATIONS)? {
                Some(CameraMetadataValues::Int64(rows)) => orientation_for_state(rows, state_mask),
                Some(_) => Err(CameraMetadataError::MalformedOrientationMap),
                None => Ok(None),
            }
        }

        /// Validate and iterate the camera's standard stream tuple list.
        /// Read static characteristic tags without opening a capture session.
        /// The two counts denote different quantities; do not add them.
        pub fn request_pipeline(&mut self) -> Result<CameraRequestPipeline, CameraMetadataError> {
            const REQUEST_PIPELINE_MAX_DEPTH: u32 = 0x000c_000a;
            const SYNC_MAX_LATENCY: u32 = 0x0017_0001;
            Ok(CameraRequestPipeline {
                maximum_depth: camera_depth(self.entry(REQUEST_PIPELINE_MAX_DEPTH)?)?,
                control_sync_latency: control_sync_latency(self.entry(SYNC_MAX_LATENCY)?)?,
            })
        }

        /// Decode result-only tags if supplied in app-owned capture metadata.
        /// Static characteristics or partial results may not include either.
        pub fn capture_progress(&mut self) -> Result<CameraCaptureProgress, CameraMetadataError> {
            const REQUEST_PIPELINE_DEPTH: u32 = 0x000c_0009;
            const SYNC_FRAME_NUMBER: u32 = 0x0017_0000;
            Ok(CameraCaptureProgress {
                pipeline_depth: camera_depth(self.entry(REQUEST_PIPELINE_DEPTH)?)?,
                sync: capture_sync(self.entry(SYNC_FRAME_NUMBER)?)?,
            })
        }

        /// Read native counts of simultaneous raw, processed non-stalling,
        /// and processed stalling outputs, in that order. No permission
        /// request or session operation is performed by this lookup.
        pub fn output_capacity(
            &mut self,
        ) -> Result<Option<CameraOutputCounts>, CameraMetadataError> {
            const REQUEST_MAX_NUM_OUTPUT_STREAMS: u32 = 0x000c_0006;
            match self.entry(REQUEST_MAX_NUM_OUTPUT_STREAMS)? {
                Some(CameraMetadataValues::Int32(raw)) => output_capacity(raw).map(Some),
                Some(_) => Err(CameraMetadataError::MalformedOutputCapacity),
                None => Ok(None),
            }
        }

        /// Advertised per-request HDR profile constraints of this camera.
        /// None means the characteristic was not reported; no capture or
        /// session configuration is performed.
        pub fn dynamic_range_profiles(
            &mut self,
        ) -> Result<Option<super::super::CameraDynamicRangeCatalog<'_>>, CameraMetadataError> {
            const AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP: u32 = 0x000c_0013;
            match self.entry(AVAILABLE_DYNAMIC_RANGE_PROFILES_MAP)? {
                Some(CameraMetadataValues::Int64(raw)) => {
                    super::super::CameraDynamicRangeCatalog::parse(raw)
                        .map(Some)
                        .ok_or(CameraMetadataError::MalformedDynamicRangeProfiles)
                }
                Some(_) => Err(CameraMetadataError::MalformedDynamicRangeProfiles),
                None => Ok(None),
            }
        }

        /// Static AE ranges; absence differs from malformed metadata.
        /// Available output streams can impose a stricter frame-duration cap.
        pub fn ae_rate_ranges(
            &mut self,
        ) -> Result<Option<CameraAeRateRanges<'_>>, CameraMetadataError> {
            const CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES: u32 = 0x0001_0014;
            match self.entry(CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)? {
                Some(CameraMetadataValues::Int32(raw)) => ae_rate_ranges(raw).map(Some),
                Some(_) => Err(CameraMetadataError::MalformedAeRates),
                None => Ok(None),
            }
        }

        pub fn stream_catalog(
            &mut self,
        ) -> Result<Option<CameraStreamCatalog<'_>>, CameraMetadataError> {
            match self.entry(STREAM_CONFIGURATIONS)? {
                Some(CameraMetadataValues::Int32(raw)) => stream_catalog(raw).map(Some),
                Some(_) => Err(CameraMetadataError::MalformedStreamCatalog),
                None => Ok(None),
            }
        }

        /// Look up timing for an exact advertised output format and size.
        /// Input modes and absent catalog entries return None. The nullable
        /// timing fields separately distinguish missing information.
        pub fn output_timing(
            &mut self,
            mode: CameraStreamMode,
        ) -> Result<Option<CameraOutputTiming>, CameraMetadataError> {
            if mode.direction != CameraStreamDirection::Output
                || !self
                    .stream_catalog()?
                    .is_some_and(|mut modes| modes.any(|candidate| candidate == mode))
            {
                return Ok(None);
            }
            let minimum_frame = self
                .output_duration(MIN_FRAME_DURATIONS, mode)?
                .filter(|duration| !duration.is_zero());
            let maximum_stall = self.output_duration(STALL_DURATIONS, mode)?;
            Ok(Some(CameraOutputTiming {
                minimum_frame,
                maximum_stall,
            }))
        }

        fn output_duration(
            &mut self,
            tag: u32,
            mode: CameraStreamMode,
        ) -> Result<Option<core::time::Duration>, CameraMetadataError> {
            match self.entry(tag)? {
                Some(CameraMetadataValues::Int64(rows)) => duration_for(rows, mode),
                Some(_) => Err(CameraMetadataError::MalformedOutputTiming),
                None => Ok(None),
            }
        }

        /// Copy metadata when it must outlive this callback; the result owns
        /// its independent allocation and does not retain the source pointer.
        pub fn try_snapshot(&mut self) -> Result<CameraMetadataSnapshot, CameraMetadataError> {
            // SAFETY: the input stays alive throughout this synchronous copy.
            let copied = unsafe { ACameraMetadata_copy(self.raw.as_ptr()) };
            NonNull::new(copied)
                .map(CameraMetadataSnapshot)
                .ok_or(CameraMetadataError::CopyFailed)
        }
    }

    impl CameraMetadataSnapshot {
        pub fn view(&mut self) -> CameraMetadataRef<'_> {
            CameraMetadataRef {
                raw: self.0,
                _borrow: PhantomData,
            }
        }
    }

    impl Drop for CameraMetadataSnapshot {
        fn drop(&mut self) {
            // SAFETY: this is the unique owner of an NDK-allocated copy.
            unsafe { ACameraMetadata_free(self.0.as_ptr()) };
        }
    }
}

#[cfg(target_os = "android")]
pub use android::{CameraCharacteristicsSource, CameraMetadataRef, CameraMetadataSnapshot, VisibleCameraIds};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_color_keeps_native_order_and_unsigned_most_significant_bits() {
        use CameraMetadataValues::Int32;
        let actual = CameraSolidColorTestPixel::encode(10, [1, 512, 1023, 0]).unwrap();
        assert_eq!(actual.metadata_words().map(|word| word as u32),
            [0x0040_0000, 0x8000_0000, 0xffc0_0000, 0]);
        assert_eq!(CameraSolidColorTestPixel::encode(32, [0, 1, 2, u32::MAX]).unwrap()
            .metadata_words(), [0, 1, 2, -1]);
        assert_eq!(CameraSolidColorTestPixel::encode(0, [0; 4]), Err(CameraSolidColorError::InvalidSensorBits));
        assert_eq!(CameraSolidColorTestPixel::encode(33, [0; 4]), Err(CameraSolidColorError::InvalidSensorBits));
        assert_eq!(CameraSolidColorTestPixel::encode(10, [0, 0, 1024, 0]),
            Err(CameraSolidColorError::ChannelOutOfRange { index: 2 }));
        let off = available_test_patterns(Some(Int32(&[0]))).unwrap().unwrap();
        let solid = available_test_patterns(Some(Int32(&[0, 1]))).unwrap().unwrap();
        assert_eq!(off.encode_solid_color(10, [0; 4]), Err(CameraSolidColorError::NotAdvertised));
        assert_eq!(solid.encode_solid_color(10, [0; 4]).unwrap().metadata_words(), [0; 4]);
    }

    #[test]
    fn test_pattern_catalog_is_bounded_and_preserves_device_order() {
        use CameraMetadataValues::Int32;
        let values = [4, 0, 256, 512, 2];
        let list = available_test_patterns(Some(Int32(&values))).unwrap().unwrap();
        assert!(list.contains(CameraSensorTestPattern::Off));
        assert!(list.contains(CameraSensorTestPattern::Custom1));
        assert!(!list.contains(CameraSensorTestPattern::SolidColor));
        assert!(list.iter().map(CameraSensorTestPattern::raw).eq(values));
        assert!(available_test_patterns(None).unwrap().is_none());
        assert!(available_test_patterns(Some(Int32(&[2, 4]))).is_err());
        assert!(available_test_patterns(Some(Int32(&[0, -1]))).is_err());
        assert!(available_test_patterns(Some(Int32(&[0; 65]))).is_err());
    }

    #[test]
    fn bayer_range_rejects_missing_or_non_bayer_data_and_preserves_parity() {
        let levels = CameraRawStaticLevels {
            color_filter_arrangement: Some(0), black_offsets: Some([2, 3, 5, 7]), white_level: Some(1023),
        };
        let range = levels.bayer_code_range().unwrap();
        assert_eq!(range.at(0, 0), (2, 1023));
        assert_eq!(range.at(7, 16), (3, 1023));
        assert_eq!(range.at(8, 17), (5, 1023));
        assert_eq!(range.at(u32::MAX, u32::MAX), (7, 1023));
        assert_eq!(CameraRawStaticLevels { color_filter_arrangement: Some(5), ..levels }.bayer_code_range(),
            Err(CameraBayerRangeError::NotBayer));
        assert_eq!(CameraRawStaticLevels { white_level: None, ..levels }.bayer_code_range(),
            Err(CameraBayerRangeError::MissingMetadata));
        assert_eq!(CameraRawStaticLevels { white_level: Some(7), ..levels }.bayer_code_range(),
            Err(CameraBayerRangeError::EmptyChannelRange));
    }

    #[test]
    fn raw_static_levels_keep_mosaic_order_and_reject_malformed_metadata() {
        use CameraMetadataValues::{Bytes, Int32};
        assert_eq!(static_raw_filter(Some(Bytes(&[221]))), Ok(Some(221)));
        assert_eq!(static_raw_filter(None), Ok(None));
        assert_eq!(static_raw_black(Some(Int32(&[64, 65, 66, 67]))), Ok(Some([64, 65, 66, 67])));
        assert_eq!(static_raw_black(None), Ok(None));
        assert_eq!(static_raw_white(Some(Int32(&[1023]))), Ok(Some(1023)));
        assert_eq!(static_raw_white(None), Ok(None));
        assert!(static_raw_black(Some(Int32(&[0, -1, 0, 0]))).is_err());
        assert!(static_raw_black(Some(Int32(&[0, 0, 0]))).is_err());
        assert!(static_raw_white(Some(Bytes(&[1]))).is_err());
        assert!(static_raw_white(Some(Int32(&[0]))).is_err());
    }

    #[test]
    fn pixel_centers_use_the_nonzero_pre_correction_origin_not_the_processed_crop() {
        use CameraMetadataValues::Int32;
        let arrays = sensor_arrays(
            Some(Int32(&[20, 20])), Some(Int32(&[3, 4, 4, 4])),
            Some(Int32(&[2, 3, 6, 6])),
        ).unwrap();
        let intrinsics = CameraLensIntrinsics::from_parameters([4.0, 4.0, 0.5, 0.5, 2.0]).unwrap();
        assert_eq!(arrays.unproject_pre_correction_pixel_center(intrinsics, (2, 3)), Some([0.0, 0.0]));
        assert_eq!(arrays.unproject_pre_correction_pixel_center(intrinsics, (3, 4)), Some([0.125, 0.25]));
        assert_eq!(arrays.project_pre_correction_sensor(intrinsics, [0.0, 0.0]), Some([2.5, 3.5]));
        assert_eq!(arrays.project_pre_correction_sensor(intrinsics, [0.125, 0.25]), Some([3.5, 4.5]));
        assert_eq!(arrays.unproject_pre_correction_pixel_center(intrinsics, (8, 3)), None);
        assert_eq!(arrays.unproject_pre_correction_pixel_center(intrinsics, (2, 9)), None);
        assert_eq!(arrays.project_pre_correction_sensor(intrinsics, [1.375, 0.0]), None);
        assert_eq!(arrays.project_pre_correction_sensor(intrinsics, [-0.25, 0.0]), None);
        let missing = CameraSensorArrays { pre_correction_active: None, ..arrays };
        assert_eq!(missing.project_pre_correction_sensor(intrinsics, [0.0, 0.0]), None);
        assert_eq!(missing.unproject_pre_correction_pixel_center(intrinsics, (3, 4)), None);
    }

    #[test]
    fn projection_rejects_rounding_up_to_the_full_sensor_exclusive_edge() {
        use CameraMetadataValues::Int32;
        let arrays = sensor_arrays(None, None, Some(Int32(&[1_000_000_000, 3, 8, 8]))).unwrap();
        let intrinsics = CameraLensIntrinsics::from_parameters([1.0, 1.0, 0.0, 0.0, 0.0]).unwrap();
        let just_inside = f64::from_bits(8.0_f64.to_bits() - 1);
        assert_eq!(arrays.project_pre_correction_sensor(intrinsics, [just_inside, 0.5]), None);
    }

    #[test]
    fn legacy_camera_lens_fit_samples_source_with_android_coefficient_order() {
        let coefficients = [0.125, 0.25, 0.5, 0.25, -0.125];
        let fit = legacy_lens_distortion(Some(CameraMetadataValues::Float(&coefficients)))
            .unwrap().unwrap();
        assert_eq!(fit.coefficients(), coefficients);
        assert_eq!(fit.corrected_to_source([0.5, -0.5]), Some([0.34375, -0.28125]));
        assert_eq!(fit.corrected_to_source([0.0, 0.0]), Some([0.0, 0.0]));
        let identity = CameraLegacyBrownConrady::from_coefficients([0.0; 5]).unwrap();
        assert_eq!(identity.corrected_to_source([0.75, -0.125]), Some([0.75, -0.125]));
        assert_eq!(fit.corrected_to_source([f64::MAX, 0.0]), None);
        assert_eq!(fit.corrected_to_source([f64::NAN, 0.0]), None);
    }

    #[test]
    fn legacy_camera_lens_fit_rejects_wrong_shape_type_and_nonfinite_parameters() {
        use CameraMetadataError::MalformedLegacyLensDistortion;
        assert_eq!(legacy_lens_distortion(None), Ok(None));
        assert_eq!(legacy_lens_distortion(Some(CameraMetadataValues::Int32(&[0; 5]))), Err(MalformedLegacyLensDistortion));
        assert_eq!(legacy_lens_distortion(Some(CameraMetadataValues::Float(&[0.0; 4]))), Err(MalformedLegacyLensDistortion));
        assert_eq!(legacy_lens_distortion(Some(CameraMetadataValues::Float(&[0.0, f32::INFINITY, 0.0, 0.0, 0.0]))), Err(MalformedLegacyLensDistortion));
    }

    #[test]
    fn lens_calibration_projects_and_inverts_with_skew_without_integer_rounding() {
        let params = [480.0, 512.0, 352.0, 260.0, 4.0];
        let calibration = lens_intrinsics(Some(CameraMetadataValues::Float(&params)))
            .unwrap().unwrap();
        assert_eq!(calibration.parameters(), params);
        assert_eq!(calibration.project_normalized([0.0, 0.0]), Some([352.0, 260.0]));
        assert_eq!(calibration.project_normalized([0.125, -0.25]), Some([411.0, 132.0]));
        assert_eq!(calibration.unproject_pixel([411.0, 132.0]), Some([0.125, -0.25]));
        assert_eq!(calibration.project_normalized([f64::NAN, 0.0]), None);
        assert_eq!(calibration.project_normalized([f64::MAX, 0.0]), None);
        assert_eq!(calibration.unproject_pixel([0.0, f64::INFINITY]), None);
    }

    #[test]
    fn lens_calibration_distinguishes_absent_bad_shape_and_bad_values() {
        use CameraMetadataError::MalformedLensIntrinsics;
        assert_eq!(lens_intrinsics(None), Ok(None));
        assert_eq!(lens_intrinsics(Some(CameraMetadataValues::Int32(&[1, 1, 0, 0, 0]))), Err(MalformedLensIntrinsics));
        for values in [
            &[1.0, 1.0, 0.0, 0.0][..],
            &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
            &[0.0, 1.0, 0.0, 0.0, 0.0],
            &[1.0, -1.0, 0.0, 0.0, 0.0],
            &[1.0, 1.0, 0.0, f32::NAN, 0.0],
            &[1.0, 1.0, 0.0, 0.0, f32::INFINITY],
        ] {
            assert_eq!(lens_intrinsics(Some(CameraMetadataValues::Float(values))), Err(MalformedLensIntrinsics));
        }
        let tiny = CameraLensIntrinsics::from_parameters([f32::MIN_POSITIVE, 1.0, 0.0, 0.0, 0.0]).unwrap();
        assert_eq!(tiny.unproject_pixel([f64::MAX, 0.0]), None);
    }

    #[test]
    fn manual_sensor_support_requires_the_explicit_capability() {
        use CameraMetadataValues::Bytes;
        assert_eq!(manual_sensor_advertised(None), Ok(None));
        assert_eq!(manual_sensor_advertised(Some(Bytes(&[0, 3, 197]))), Ok(Some(false)));
        assert_eq!(manual_sensor_advertised(Some(Bytes(&[197, 1, 0]))), Ok(Some(true)));
        assert!(manual_sensor_advertised(Some(Bytes(&[]))).is_err());
        assert!(manual_sensor_advertised(Some(Bytes(&[197, 1, 197]))).is_err());
        assert!(manual_sensor_advertised(Some(Bytes(&[0; 257]))).is_err());
    }

    #[test]
    fn manual_sensor_limits_distinguish_unknown_from_out_of_range_target() {
        use core::time::Duration;
        use CameraManualSensorAssessment::*;
        use CameraMetadataValues::{Int32, Int64};
        assert!(exposure_limits(Some(Int32(&[1, 20]))).is_err());
        assert!(exposure_limits(Some(Int64(&[20, 1]))).is_err());
        assert!(sensitivity_limits(Some(Int32(&[0, 800]))).is_err());
        assert_eq!(sensitivity_limits(None), Ok(None));
        let limits = CameraManualSensorLimits {
            exposure: exposure_limits(Some(Int64(&[10, 40]))).unwrap(),
            sensitivity_iso: sensitivity_limits(Some(Int32(&[100, 800]))).unwrap(),
            maximum_frame_duration: Some(Duration::from_nanos(80)),
            maximum_analog_iso: Some(400),
        };
        let target = CameraManualSensorTarget {
            exposure: Duration::from_nanos(40),
            sensitivity_iso: 800,
            frame_duration: Duration::from_nanos(40),
        };
        assert_eq!(limits.assess(target, Some(Duration::from_nanos(40))), WithinAdvertisedBounds);
        assert_eq!(limits.assess(target, Some(Duration::from_nanos(41))), BelowSelectedStreamMinimum);
        assert_eq!(limits.assess(CameraManualSensorTarget { frame_duration: Duration::from_nanos(39), ..target }, None), ExposureLongerThanFrame);
        assert_eq!(limits.assess(CameraManualSensorTarget { sensitivity_iso: 801, ..target }, None), SensitivityOutsideRange);
        let unknown = CameraManualSensorLimits { exposure: None, ..limits };
        assert_eq!(unknown.assess(target, None), IncompleteLimits);
        assert_eq!(unknown.assess(CameraManualSensorTarget { frame_duration: Duration::from_nanos(81), ..target }, None), FrameDurationOutsideRange);
    }

    #[test]
    fn sensor_array_tags_keep_extent_rules_and_half_open_coordinates() {
        use CameraMetadataValues::Int32;
        let arrays = sensor_arrays(
            Some(Int32(&[100, 80])),
            Some(Int32(&[8, 9, 80, 60])),
            Some(Int32(&[4, 5, 90, 70])),
        ).unwrap();
        let corrected = arrays.corrected_active.unwrap();
        assert_eq!(corrected.origin(), (8, 9));
        assert_eq!(corrected.size(), (80, 60));
        assert_eq!(corrected.to_local(87, 68), Some((79, 59)));
        assert_eq!(corrected.to_local(88, 68), None);
        assert_eq!(corrected.to_local(87, 69), None);
        assert_eq!(corrected.to_local(7, 9), None);
        assert_eq!(sensor_arrays(None, None, None).unwrap().full_pixel_size, None);
        assert!(sensor_arrays(None, Some(Int32(&[i32::MAX, 0, 1, 1])), None).is_err());
        assert!(sensor_arrays(Some(Int32(&[5, 6])), Some(Int32(&[4, 5, 2, 1])), None).is_err());
        assert!(sensor_arrays(None, Some(Int32(&[0, 0, 4, 4])), Some(Int32(&[1, 1, 4, 4]))).is_err());
        assert!(sensor_arrays(None, Some(CameraMetadataValues::Bytes(&[0, 0, 1, 1])), None).is_err());
    }


    #[test]
    fn output_timing_preserves_nanoseconds_and_matches_exact_mode() {
        use core::time::Duration;
        let mode = CameraStreamMode {
            format: 35,
            width: 1280,
            height: 720,
            direction: CameraStreamDirection::Output,
        };
        let data = [
            35,
            640,
            480,
            17,
            35,
            1280,
            720,
            9_000_000_001,
            36,
            1280,
            720,
            20,
        ];
        assert_eq!(
            duration_for(&data, mode),
            Ok(Some(Duration::from_nanos(9_000_000_001)))
        );
        assert_eq!(duration_for(&data[..4], mode), Ok(None));
        assert_eq!(
            duration_for(&[35, 1280, 720, 0], mode),
            Ok(Some(Duration::ZERO))
        );
        assert_eq!(
            duration_for(&[35, 1280, 720, 0, 35, 1280, 720, 0], mode),
            Ok(Some(Duration::ZERO))
        );
        for malformed in [
            &[35, 1280, 720][..],
            &[35, 1280, -720, 0],
            &[35, 1280, 720, -1],
            &[35, 1280, 720, 0, 35, 1280, 720, 1],
            &[i64::MAX, 1280, 720, 1],
        ] {
            assert_eq!(
                duration_for(malformed, mode),
                Err(CameraMetadataError::MalformedOutputTiming)
            );
        }
    }

    #[test]
    fn catalog_validates_complete_tuples_before_iteration() {
        let raw = [35, 640, 480, 0, 0x22, 1280, 720, 1];
        let mut modes = stream_catalog(&raw).unwrap();
        assert_eq!(modes.len(), 2);
        let first = modes.next().unwrap();
        assert_eq!((first.format, first.width, first.height), (35, 640, 480));
        assert_eq!(first.direction, CameraStreamDirection::Output);
        assert_eq!(
            modes.next().unwrap().direction,
            CameraStreamDirection::Input
        );
        assert_eq!(modes.len(), 0);
        for invalid in [&raw[..7], &[35, 0, 720, 0], &[35, 12, 30, 2]] {
            assert!(matches!(
                stream_catalog(invalid),
                Err(CameraMetadataError::MalformedStreamCatalog)
            ));
        }
    }

    #[test]
    fn validates_type_and_borrows_exact_element_count() {
        let rationals = [
            CameraRational {
                numerator: 1,
                denominator: 3,
            },
            CameraRational {
                numerator: 9,
                denominator: 7,
            },
        ];
        let fixture = EntryAbi {
            tag: 10,
            kind: 5,
            count: 1,
            data: rationals.as_ptr().cast(),
        };
        // SAFETY: the valid initialized test array outlives all reads.
        assert_eq!(
            unsafe { fixture.decode() },
            Ok(CameraMetadataValues::Rational(&rationals[..1]))
        );
        let bad = EntryAbi {
            kind: 255,
            ..fixture
        };
        // SAFETY: unknown discriminators never cause a pointer read.
        assert_eq!(
            unsafe { bad.decode() },
            Err(CameraMetadataError::UnknownType(255))
        );
    }

    #[test]
    fn rejects_invalid_native_slice_before_constructing_one() {
        // SAFETY: all nonempty pointers below are rejected before use.
        unsafe {
            assert!(
                borrowed_values::<u32>(core::ptr::null(), 0)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                borrowed_values::<u32>(core::ptr::null(), 1),
                Err(CameraMetadataError::InvalidStorage)
            );
            assert_eq!(
                borrowed_values::<u64>(core::ptr::without_provenance(1), 1),
                Err(CameraMetadataError::InvalidStorage)
            );
            assert_eq!(
                borrowed_values::<u64>(NonNull::dangling().as_ptr(), usize::MAX),
                Err(CameraMetadataError::InvalidStorage)
            );
        }
    }
}

#[cfg(test)]
#[test]
fn camera_orientation_only_matches_exact_states() {
    use CameraSensorOrientation::*;
    assert_eq!(orientation_for_state(&[0, 90, 7, 180], 7), Ok(Some(Deg180)));
    assert_eq!(orientation_for_state(&[0, 90, 7, 180], 1), Ok(None));
    assert_eq!(
        orientation_for_state(&[i64::MIN, 270], 1 << 63),
        Ok(Some(Deg270))
    );
    for raw in [&[7, 90, 7, 180][..], &[7][..], &[7, 15][..]] {
        assert_eq!(
            orientation_for_state(raw, 7),
            Err(CameraMetadataError::MalformedOrientationMap)
        );
    }
}

#[cfg(test)]
#[test]
fn only_documented_realtime_camera_source_is_boot_time() {
    assert_eq!(
        CameraTimestampSource::from_raw(0),
        CameraTimestampSource::CameraLocal
    );
    assert_eq!(
        CameraTimestampSource::from_raw(1),
        CameraTimestampSource::BootTime
    );
    assert_eq!(
        CameraTimestampSource::from_raw(2),
        CameraTimestampSource::Unrecognized(2)
    );
}

#[cfg(test)]
#[test]
fn preview_rotation_respects_facing_without_assuming_mirroring() {
    use super::BufferRotation::*;
    use CameraLensFacing::{Back, External, Front};
    assert_eq!(
        CameraSensorOrientation::Deg270.preview_buffer_rotation(Front, 0),
        Some(Clockwise90)
    );
    assert_eq!(
        CameraSensorOrientation::Deg270.preview_buffer_rotation(Front, 90),
        Some(Clockwise180)
    );
    assert_eq!(
        CameraSensorOrientation::Deg90.preview_buffer_rotation(Back, 270),
        Some(Identity)
    );
    assert_eq!(
        CameraSensorOrientation::Deg90.preview_buffer_rotation(Back, 90),
        Some(Clockwise180)
    );
    assert_eq!(
        CameraSensorOrientation::Deg90.preview_buffer_rotation(External, 90),
        None
    );
    assert_eq!(
        CameraSensorOrientation::Deg90.preview_buffer_rotation(Back, 360),
        None
    );
}

#[cfg(test)]
#[test]
fn lens_pose_preserves_explicit_origins_and_reports_malformed_values() {
    use CameraMetadataError::MalformedLensPose;
    use CameraMetadataValues::{Bytes, Float, Int32};
    assert_eq!(decode_pose_rotation(None), Ok(None));
    assert_eq!(decode_pose_rotation(Some(Float(&[0.0, 0.0, 0.5, 0.866]))),
               Ok(Some([0.0, 0.0, 0.5, 0.866])));
    assert_eq!(decode_pose_rotation(Some(Float(&[0.0; 4]))), Err(MalformedLensPose));
    assert_eq!(decode_pose_rotation(Some(Float(&[0.0, 1.0, f32::NAN, 0.0]))), Err(MalformedLensPose));
    assert_eq!(decode_pose_floats::<3>(Some(Float(&[-0.03, 0.0, 0.005]))),
               Ok(Some([-0.03, 0.0, 0.005])));
    assert_eq!(decode_pose_floats::<3>(Some(Float(&[0.0; 2]))), Err(MalformedLensPose));
    assert_eq!(decode_pose_reference(None), Ok(None));
    assert_eq!(decode_pose_reference(Some(Bytes(&[2]))), Ok(Some(CameraPoseReference::Undefined)));
    assert_eq!(decode_pose_reference(Some(Bytes(&[19]))), Ok(Some(CameraPoseReference::Other(19))));
    assert_eq!(decode_pose_reference(Some(Int32(&[1]))), Err(MalformedLensPose));
}

#[cfg(test)]
#[test]
fn lens_pose_transform_uses_the_documented_rotation_and_center_order() {
    let pose = CameraLensPose {
        rotation_xyzw: Some([0.0, 0.0, 0.5, 0.5]),
        optical_center_meters: Some([0.5, 0.25, -0.25]),
        reference: Some(CameraPoseReference::PrimaryGyroscope),
    };
    let transform = pose.sensor_pose_transform().unwrap();
    let camera = transform.reference_to_camera([1.5, 0.25, -0.25]).unwrap();
    assert!(camera[0].abs() < 1e-14);
    assert!((camera[1] - 1.0).abs() < 1e-14);
    assert_eq!(camera[2], 0.0);
    let result = transform.camera_to_reference(camera).unwrap();
    assert!((result[0] - 1.5).abs() < 1e-14);
    assert!((result[1] - 0.25).abs() < 1e-14);
    assert_eq!(result[2], -0.25);
    assert_eq!(transform.reference_to_camera([f64::NAN, 0.0, 0.0]), None);
    for reference in [None, Some(CameraPoseReference::Undefined), Some(CameraPoseReference::Automotive),
                      Some(CameraPoseReference::Other(9))] {
        assert!(CameraLensPose { reference, ..pose }.sensor_pose_transform().is_none());
    }
    assert!(CameraLensPose { rotation_xyzw: Some([0.0; 4]), ..pose }.sensor_pose_transform().is_none());
    assert!(CameraLensPose { optical_center_meters: None, ..pose }.sensor_pose_transform().is_none());
}
