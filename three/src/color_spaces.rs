//! r188 examples/jsm/math/ColorSpaces.js, plus the string-keyed registry that
//! addon spaces plug into (r188 src/math/ColorManagement.js `define`/`convert`).
//! The crate's closed `ColorSpace` enum and `ColorManagement::convert` stay as
//! they are; this module is the open, r188-shaped registry for extra spaces.
use crate::{Color, ColorTransfer, Matrix3, Vector3};
use std::collections::BTreeMap;

pub const NO_COLOR_SPACE: &str = "";
pub const SRGB_COLOR_SPACE: &str = "srgb";
pub const LINEAR_SRGB_COLOR_SPACE: &str = "srgb-linear";
pub const DISPLAY_P3_COLOR_SPACE: &str = "display-p3";
pub const LINEAR_DISPLAY_P3_COLOR_SPACE: &str = "display-p3-linear";
pub const LINEAR_REC2020_COLOR_SPACE: &str = "rec2020-linear";
pub const EXTENDED_SRGB_COLOR_SPACE: &str = "extended-srgb";

const REC709_PRIMARIES: [f64; 6] = [0.640, 0.330, 0.300, 0.600, 0.150, 0.060];
const REC709_LUMINANCE_COEFFICIENTS: [f64; 3] = [0.2126, 0.7152, 0.0722];
const P3_PRIMARIES: [f64; 6] = [0.680, 0.320, 0.265, 0.690, 0.150, 0.060];
const P3_LUMINANCE_COEFFICIENTS: [f64; 3] = [0.2289, 0.6917, 0.0793];
const REC2020_PRIMARIES: [f64; 6] = [0.708, 0.292, 0.170, 0.797, 0.131, 0.046];
const REC2020_LUMINANCE_COEFFICIENTS: [f64; 3] = [0.2627, 0.6780, 0.0593];
const D65: [f64; 2] = [0.3127, 0.3290];
// Row-major, in Matrix3.set argument order.
const LINEAR_REC709_TO_XYZ: [f64; 9] = [
    0.4123908, 0.3575843, 0.1804808, 0.2126390, 0.7151687, 0.0721923, 0.0193308, 0.1191948,
    0.9505322,
];
const XYZ_TO_LINEAR_REC709: [f64; 9] = [
    3.2409699, -1.5373832, -0.4986108, -0.9692436, 1.8759675, 0.0415551, 0.0556301, -0.2039770,
    1.0569715,
];
const LINEAR_DISPLAY_P3_TO_XYZ: [f64; 9] = [
    0.4865709, 0.2656677, 0.1982173, 0.2289746, 0.6917385, 0.0792869, 0.0000000, 0.0451134,
    1.0439444,
];
const XYZ_TO_LINEAR_DISPLAY_P3: [f64; 9] = [
    2.4934969, -0.9313836, -0.4027108, -0.8294890, 1.7626641, 0.0236247, 0.0358458, -0.0761724,
    0.9568845,
];
const LINEAR_REC2020_TO_XYZ: [f64; 9] = [
    0.6369580, 0.1446169, 0.1688810, 0.2627002, 0.6779981, 0.0593017, 0.0000000, 0.0280727,
    1.0609851,
];
const XYZ_TO_LINEAR_REC2020: [f64; 9] = [
    1.7166512, -0.3556708, -0.2533663, -0.6666844, 1.6164812, 0.0157685, 0.0176399, -0.0427706,
    0.9421031,
];

/// r188 outputColorSpaceConfig.toneMappingMode; absent reads as Standard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneMappingMode {
    Standard,
    Extended,
}
impl ToneMappingMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Extended => "extended",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkingColorSpaceConfig {
    pub unpack_color_space: &'static str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputColorSpaceConfig {
    pub drawing_buffer_color_space: &'static str,
    pub tone_mapping_mode: Option<ToneMappingMode>,
}

/// r188 `ColorSpaceImpl` typedef. Values kept in f64 like the JS arrays;
/// `to_xyz`/`from_xyz` are row-major (Matrix3.set order).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSpaceImpl {
    pub primaries: [f64; 6],
    pub white_point: [f64; 2],
    pub transfer: ColorTransfer,
    pub to_xyz: [f64; 9],
    pub from_xyz: [f64; 9],
    pub luminance_coefficients: [f64; 3],
    pub working_color_space_config: Option<WorkingColorSpaceConfig>,
    pub output_color_space_config: Option<OutputColorSpaceConfig>,
}
fn matrix3(m: [f64; 9]) -> Matrix3 {
    Matrix3::from_rows([
        [m[0] as f32, m[1] as f32, m[2] as f32],
        [m[3] as f32, m[4] as f32, m[5] as f32],
        [m[6] as f32, m[7] as f32, m[8] as f32],
    ])
}
fn mul_rows(a: [f64; 9], b: [f64; 9]) -> [f64; 9] {
    let mut o = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            o[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    o
}
fn apply(m: [f64; 9], v: [f64; 3]) -> [f64; 3] {
    [
        m[0] * v[0] + m[1] * v[1] + m[2] * v[2],
        m[3] * v[0] + m[4] * v[1] + m[5] * v[2],
        m[6] * v[0] + m[7] * v[1] + m[8] * v[2],
    ]
}
impl ColorSpaceImpl {
    pub fn to_xyz_matrix(&self) -> Matrix3 {
        matrix3(self.to_xyz)
    }
    pub fn from_xyz_matrix(&self) -> Matrix3 {
        matrix3(self.from_xyz)
    }
    pub fn luminance_coefficients_vector(&self) -> Vector3 {
        Vector3::new(
            self.luminance_coefficients[0] as f32,
            self.luminance_coefficients[1] as f32,
            self.luminance_coefficients[2] as f32,
        )
    }
}

/// r188 core sRGB-Linear definition (ColorManagement.js), needed as the base
/// of ExtendedSRGB and as the registry's default working space.
pub const LINEAR_SRGB_COLOR_SPACE_IMPL: ColorSpaceImpl = ColorSpaceImpl {
    primaries: REC709_PRIMARIES,
    white_point: D65,
    transfer: ColorTransfer::Linear,
    to_xyz: LINEAR_REC709_TO_XYZ,
    from_xyz: XYZ_TO_LINEAR_REC709,
    luminance_coefficients: REC709_LUMINANCE_COEFFICIENTS,
    working_color_space_config: Some(WorkingColorSpaceConfig {
        unpack_color_space: SRGB_COLOR_SPACE,
    }),
    output_color_space_config: Some(OutputColorSpaceConfig {
        drawing_buffer_color_space: SRGB_COLOR_SPACE,
        tone_mapping_mode: None,
    }),
};
/// r188 core sRGB definition (ColorManagement.js).
pub const SRGB_COLOR_SPACE_IMPL: ColorSpaceImpl = ColorSpaceImpl {
    primaries: REC709_PRIMARIES,
    white_point: D65,
    transfer: ColorTransfer::Srgb,
    to_xyz: LINEAR_REC709_TO_XYZ,
    from_xyz: XYZ_TO_LINEAR_REC709,
    luminance_coefficients: REC709_LUMINANCE_COEFFICIENTS,
    working_color_space_config: None,
    output_color_space_config: Some(OutputColorSpaceConfig {
        drawing_buffer_color_space: SRGB_COLOR_SPACE,
        tone_mapping_mode: None,
    }),
};
pub const DISPLAY_P3_COLOR_SPACE_IMPL: ColorSpaceImpl = ColorSpaceImpl {
    primaries: P3_PRIMARIES,
    white_point: D65,
    transfer: ColorTransfer::Srgb,
    to_xyz: LINEAR_DISPLAY_P3_TO_XYZ,
    from_xyz: XYZ_TO_LINEAR_DISPLAY_P3,
    luminance_coefficients: P3_LUMINANCE_COEFFICIENTS,
    working_color_space_config: None,
    output_color_space_config: Some(OutputColorSpaceConfig {
        drawing_buffer_color_space: DISPLAY_P3_COLOR_SPACE,
        tone_mapping_mode: None,
    }),
};
pub const LINEAR_DISPLAY_P3_COLOR_SPACE_IMPL: ColorSpaceImpl = ColorSpaceImpl {
    primaries: P3_PRIMARIES,
    white_point: D65,
    transfer: ColorTransfer::Linear,
    to_xyz: LINEAR_DISPLAY_P3_TO_XYZ,
    from_xyz: XYZ_TO_LINEAR_DISPLAY_P3,
    luminance_coefficients: P3_LUMINANCE_COEFFICIENTS,
    working_color_space_config: Some(WorkingColorSpaceConfig {
        unpack_color_space: DISPLAY_P3_COLOR_SPACE,
    }),
    output_color_space_config: Some(OutputColorSpaceConfig {
        drawing_buffer_color_space: DISPLAY_P3_COLOR_SPACE,
        tone_mapping_mode: None,
    }),
};
/// r188 has neither working nor output config for Rec2020-Linear.
pub const LINEAR_REC2020_COLOR_SPACE_IMPL: ColorSpaceImpl = ColorSpaceImpl {
    primaries: REC2020_PRIMARIES,
    white_point: D65,
    transfer: ColorTransfer::Linear,
    to_xyz: LINEAR_REC2020_TO_XYZ,
    from_xyz: XYZ_TO_LINEAR_REC2020,
    luminance_coefficients: REC2020_LUMINANCE_COEFFICIENTS,
    working_color_space_config: None,
    output_color_space_config: None,
};
/// `{...spaces[SRGBColorSpace], outputColorSpaceConfig:{srgb, 'extended'}}`.
pub const EXTENDED_SRGB_COLOR_SPACE_IMPL: ColorSpaceImpl = ColorSpaceImpl {
    output_color_space_config: Some(OutputColorSpaceConfig {
        drawing_buffer_color_space: SRGB_COLOR_SPACE,
        tone_mapping_mode: Some(ToneMappingMode::Extended),
    }),
    ..SRGB_COLOR_SPACE_IMPL
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorSpaceError {
    /// JS would throw a TypeError reading a property of `undefined`.
    Unknown(String),
    /// The space exists but lacks the optional config this call reads.
    MissingConfig(String),
}

/// r188 SRGBToLinear (core ColorManagement.js constants, no clamping).
pub fn srgb_to_linear_r188(c: f64) -> f64 {
    if c < 0.04045 {
        c * 0.0773993808
    } else {
        (c * 0.9478672986 + 0.0521327014).powf(2.4)
    }
}
/// r188 LinearToSRGB (exponent 0.41666 as written in the source).
pub fn linear_to_srgb_r188(c: f64) -> f64 {
    if c < 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(0.41666) - 0.055
    }
}

/// String-keyed equivalent of r188's ColorManagement object: `enabled`,
/// `workingColorSpace`, `spaces`, `define`, `convert` and the getters.
/// Starts with the two core sRGB spaces, as r188 does; addon spaces are added
/// with `define`, e.g. `define([(LINEAR_REC2020_COLOR_SPACE,LINEAR_REC2020_COLOR_SPACE_IMPL)])`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorSpaceRegistry {
    pub enabled: bool,
    pub working_color_space: String,
    spaces: BTreeMap<String, ColorSpaceImpl>,
}
impl Default for ColorSpaceRegistry {
    fn default() -> Self {
        Self::new()
    }
}
impl ColorSpaceRegistry {
    pub fn new() -> Self {
        let mut spaces = BTreeMap::new();
        spaces.insert(
            LINEAR_SRGB_COLOR_SPACE.to_string(),
            LINEAR_SRGB_COLOR_SPACE_IMPL,
        );
        spaces.insert(SRGB_COLOR_SPACE.to_string(), SRGB_COLOR_SPACE_IMPL);
        Self {
            enabled: true,
            working_color_space: LINEAR_SRGB_COLOR_SPACE.to_string(),
            spaces,
        }
    }
    /// Registry with every space from examples/jsm/math/ColorSpaces.js defined.
    pub fn with_addon_spaces() -> Self {
        let mut r = Self::new();
        r.define([
            (DISPLAY_P3_COLOR_SPACE, DISPLAY_P3_COLOR_SPACE_IMPL),
            (
                LINEAR_DISPLAY_P3_COLOR_SPACE,
                LINEAR_DISPLAY_P3_COLOR_SPACE_IMPL,
            ),
            (LINEAR_REC2020_COLOR_SPACE, LINEAR_REC2020_COLOR_SPACE_IMPL),
            (EXTENDED_SRGB_COLOR_SPACE, EXTENDED_SRGB_COLOR_SPACE_IMPL),
        ]);
        r
    }
    /// `Object.assign(spaces, colorSpaces)`: later entries overwrite.
    pub fn define<'a, I: IntoIterator<Item = (&'a str, ColorSpaceImpl)>>(
        &mut self,
        color_spaces: I,
    ) -> &mut Self {
        for (k, v) in color_spaces {
            self.spaces.insert(k.to_string(), v);
        }
        self
    }
    pub fn space(&self, color_space: &str) -> Option<&ColorSpaceImpl> {
        self.spaces.get(color_space)
    }
    pub fn spaces(&self) -> impl Iterator<Item = (&str, &ColorSpaceImpl)> {
        self.spaces.iter().map(|(k, v)| (k.as_str(), v))
    }
    fn get(&self, color_space: &str) -> Result<&ColorSpaceImpl, ColorSpaceError> {
        self.spaces
            .get(color_space)
            .ok_or_else(|| ColorSpaceError::Unknown(color_space.to_string()))
    }
    /// r188 convert. An empty source or target (NoColorSpace) returns the
    /// color unchanged, as do `enabled=false` and equal names. Math in f64,
    /// stored back into the f32 `Color`.
    /// r188 compares `primaries` by array identity; built-in spaces that share
    /// an array also share values, so this compares values.
    pub fn convert(
        &self,
        color: Color,
        source: &str,
        target: &str,
    ) -> Result<Color, ColorSpaceError> {
        if !self.enabled || source == target || source.is_empty() || target.is_empty() {
            return Ok(color);
        }
        let src = self.get(source)?;
        let mut v = [color.r as f64, color.g as f64, color.b as f64];
        if src.transfer == ColorTransfer::Srgb {
            v = v.map(srgb_to_linear_r188);
        }
        let tgt = self.get(target)?;
        if src.primaries != tgt.primaries {
            v = apply(tgt.from_xyz, apply(src.to_xyz, v));
        }
        if tgt.transfer == ColorTransfer::Srgb {
            v = v.map(linear_to_srgb_r188);
        }
        Ok(Color::linear(v[0] as f32, v[1] as f32, v[2] as f32))
    }
    pub fn working_to_color_space(
        &self,
        color: Color,
        target: &str,
    ) -> Result<Color, ColorSpaceError> {
        self.convert(color, &self.working_color_space, target)
    }
    pub fn color_space_to_working(
        &self,
        color: Color,
        source: &str,
    ) -> Result<Color, ColorSpaceError> {
        self.convert(color, source, &self.working_color_space)
    }
    pub fn get_primaries(&self, color_space: &str) -> Result<[f64; 6], ColorSpaceError> {
        Ok(self.get(color_space)?.primaries)
    }
    /// NoColorSpace reads as Linear, as in r188.
    pub fn get_transfer(&self, color_space: &str) -> Result<ColorTransfer, ColorSpaceError> {
        if color_space.is_empty() {
            return Ok(ColorTransfer::Linear);
        }
        Ok(self.get(color_space)?.transfer)
    }
    /// r188 throws when the space has no outputColorSpaceConfig (Rec2020-Linear).
    pub fn get_tone_mapping_mode(
        &self,
        color_space: &str,
    ) -> Result<ToneMappingMode, ColorSpaceError> {
        let out = self
            .get(color_space)?
            .output_color_space_config
            .ok_or_else(|| ColorSpaceError::MissingConfig(color_space.to_string()))?;
        Ok(out.tone_mapping_mode.unwrap_or(ToneMappingMode::Standard))
    }
    /// Default space in r188 is the working space.
    pub fn get_luminance_coefficients(
        &self,
        color_space: Option<&str>,
    ) -> Result<Vector3, ColorSpaceError> {
        Ok(self
            .get(color_space.unwrap_or(&self.working_color_space))?
            .luminance_coefficients_vector())
    }
    /// r188 `_getMatrix`: `target.fromXYZ × source.toXYZ` (row-major).
    pub fn get_matrix(&self, source: &str, target: &str) -> Result<Matrix3, ColorSpaceError> {
        Ok(matrix3(mul_rows(
            self.get(target)?.from_xyz,
            self.get(source)?.to_xyz,
        )))
    }
    pub fn drawing_buffer_color_space(
        &self,
        color_space: &str,
    ) -> Result<&'static str, ColorSpaceError> {
        self.get(color_space)?
            .output_color_space_config
            .map(|c| c.drawing_buffer_color_space)
            .ok_or_else(|| ColorSpaceError::MissingConfig(color_space.to_string()))
    }
    pub fn unpack_color_space(
        &self,
        color_space: Option<&str>,
    ) -> Result<&'static str, ColorSpaceError> {
        let name = color_space.unwrap_or(&self.working_color_space);
        self.get(name)?
            .working_color_space_config
            .map(|c| c.unpack_color_space)
            .ok_or_else(|| ColorSpaceError::MissingConfig(name.to_string()))
    }
}
