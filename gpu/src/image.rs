//! Portable image shape, format, view and copy contracts beyond the initial
//! fixed RGBA/depth 2D descriptors. Native format support is a separate query.
use crate::{BufferDescriptor, BufferUsage, GpuError};

fn invalid(text: &'static str) -> GpuError { GpuError::InvalidDescriptor(text) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent3d { width: u32, height: u32, depth: u32 }

impl Extent3d {
    pub fn new(width: u32, height: u32, depth: u32) -> Result<Self, GpuError> {
        if width == 0 || height == 0 || depth == 0 { return Err(invalid("empty image extent")); }
        Ok(Self { width, height, depth })
    }
    pub const fn width(self) -> u32 { self.width }
    pub const fn height(self) -> u32 { self.height }
    pub const fn depth(self) -> u32 { self.depth }
    pub fn maximum_mips(self) -> u32 {
        u32::BITS - self.width.max(self.height).max(self.depth).leading_zeros()
    }
    pub fn mip(self, level: u32) -> Result<Self, GpuError> {
        if level >= self.maximum_mips() { return Err(invalid("mip outside image extent")); }
        Self::new((self.width >> level).max(1), (self.height >> level).max(1), (self.depth >> level).max(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageShape {
    D1 { width: u32, layers: u32 },
    D2 { width: u32, height: u32, layers: u32 },
    D3(Extent3d),
    Cube { size: u32, cubes: u32 },
}

impl ImageShape {
    pub fn extent(self) -> Result<Extent3d, GpuError> {
        match self {
            Self::D1 { width, .. } => Extent3d::new(width, 1, 1),
            Self::D2 { width, height, .. } => Extent3d::new(width, height, 1),
            Self::D3(extent) => Ok(extent),
            Self::Cube { size, .. } => Extent3d::new(size, size, 1),
        }
    }

    pub fn layers(self) -> Result<u32, GpuError> {
        let layers = match self {
            Self::D1 { layers, .. } | Self::D2 { layers, .. } => layers,
            Self::D3(_) => 1,
            Self::Cube { cubes, .. } => cubes.checked_mul(6).ok_or(GpuError::SizeOverflow)?,
        };
        if layers == 0 { return Err(invalid("zero image layers")); }
        Ok(layers)
    }
}

/// Format vocabulary; backend feature queries must validate actual availability.
/// Compressed size accounts for whole blocks even on tiny mip levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    R8Unorm, R8Snorm, Rg8Unorm, Rg8Snorm, Rgb8Unorm, Rgb8Srgb, Rgba8Unorm, Rgba8Srgb, Rgba8Snorm, Bgra8Unorm, Bgra8Srgb,
    R16Unorm, R16Snorm, Rg16Unorm, Rg16Snorm, Rgba16Unorm, Rgba16Snorm,
    R16Float, Rg16Float, Rgba16Float, R32Float, Rg32Float, Rgba32Float,
    Rgb10a2Unorm, Rg11b10Float,
    Depth16Unorm, Depth24Stencil8, Depth32Float, Depth32Stencil8, Stencil8,
    /// BC1 RGBA (including one-bit alpha), distinct from opaque BC1 RGB.
    Bc1Unorm, Bc1Srgb, Bc1RgbUnorm, Bc1RgbSrgb,
    Bc2Unorm, Bc2Srgb, Bc3Unorm, Bc3Srgb, Bc4Unorm, Bc4Snorm, Bc5Unorm, Bc5Snorm, Bc6hUfloat, Bc6hSfloat, Bc7Unorm, Bc7Srgb,
    Etc2Rgb8Unorm, Etc2Rgb8Srgb, Etc2Rgb8A1Unorm, Etc2Rgb8A1Srgb, Etc2Rgba8Unorm, Etc2Rgba8Srgb,
    EacR11Unorm, EacR11Snorm, EacRg11Unorm, EacRg11Snorm,
    Astc4x4Unorm, Astc4x4Srgb,
    Astc5x4Unorm, Astc5x4Srgb,
    Astc5x5Unorm, Astc5x5Srgb,
    Astc6x5Unorm, Astc6x5Srgb,
    Astc6x6Unorm, Astc6x6Srgb,
    Astc8x5Unorm, Astc8x5Srgb,
    Astc8x6Unorm, Astc8x6Srgb,
    Astc8x8Unorm, Astc8x8Srgb,
    Astc10x5Unorm, Astc10x5Srgb,
    Astc10x6Unorm, Astc10x6Srgb,
    Astc10x8Unorm, Astc10x8Srgb,
    Astc10x10Unorm, Astc10x10Srgb,
    Astc12x10Unorm, Astc12x10Srgb,
    Astc12x12Unorm, Astc12x12Srgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockLayout { pub width: u32, pub height: u32, pub bytes: u32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompressionFamily { Bc, Etc2Eac, AstcLdr }

impl ImageFormat {
    // Exact same native texel layout as the ordinary 2D texture vocabulary.
    pub(crate) const fn depth_texture_format(self)->Option<crate::TextureFormat>{match self{Self::Depth16Unorm=>Some(crate::TextureFormat::Depth16Unorm),Self::Depth32Float=>Some(crate::TextureFormat::Depth32Float),_=>None}}
    pub(crate) const fn depth_attachment_texture_format(self)->Option<crate::TextureFormat>{
        match self{Self::Depth24Stencil8=>Some(crate::TextureFormat::Depth24Stencil8),Self::Depth32Stencil8=>Some(crate::TextureFormat::Depth32FloatStencil8),_=>self.depth_texture_format()}
    }
    pub(crate) const fn color_texture_format(self)->Option<crate::TextureFormat>{
        match self {
            Self::R8Unorm=>Some(crate::TextureFormat::R8Unorm),
            Self::R8Snorm=>Some(crate::TextureFormat::R8Snorm),
            Self::Rg8Unorm=>Some(crate::TextureFormat::Rg8Unorm),
            Self::Rg8Snorm=>Some(crate::TextureFormat::Rg8Snorm),
            Self::Rgba8Unorm=>Some(crate::TextureFormat::Rgba8Unorm),
            Self::Rgba8Srgb=>Some(crate::TextureFormat::Rgba8Srgb),
            Self::Rgba8Snorm=>Some(crate::TextureFormat::Rgba8Snorm),
            Self::Bgra8Unorm=>Some(crate::TextureFormat::Bgra8Unorm),
            Self::Bgra8Srgb=>Some(crate::TextureFormat::Bgra8Srgb),
            Self::R16Unorm=>Some(crate::TextureFormat::R16Unorm),
            Self::R16Snorm=>Some(crate::TextureFormat::R16Snorm),
            Self::Rg16Unorm=>Some(crate::TextureFormat::Rg16Unorm),
            Self::Rg16Snorm=>Some(crate::TextureFormat::Rg16Snorm),
            Self::Rgba16Unorm=>Some(crate::TextureFormat::Rgba16Unorm),
            Self::Rgba16Snorm=>Some(crate::TextureFormat::Rgba16Snorm),
            Self::R16Float=>Some(crate::TextureFormat::R16Float),
            Self::Rg16Float=>Some(crate::TextureFormat::Rg16Float),
            Self::Rgba16Float=>Some(crate::TextureFormat::Rgba16Float),
            Self::R32Float=>Some(crate::TextureFormat::R32Float),
            Self::Rg32Float=>Some(crate::TextureFormat::Rg32Float),
            Self::Rgba32Float=>Some(crate::TextureFormat::Rgba32Float),
            Self::Rgb10a2Unorm=>Some(crate::TextureFormat::Rgb10a2Unorm),
            Self::Rg11b10Float=>Some(crate::TextureFormat::Rg11b10Float),
            _=>None,
        }
    }
    pub const BC1_RGBA_UNORM: Self = Self::Bc1Unorm;
    pub const BC1_RGBA_SRGB: Self = Self::Bc1Srgb;

    pub const fn compression_family(self) -> Option<CompressionFamily> {
        use ImageFormat::*;
        match self {
            Bc1Unorm | Bc1Srgb | Bc1RgbUnorm | Bc1RgbSrgb | Bc2Unorm | Bc2Srgb | Bc3Unorm | Bc3Srgb | Bc4Unorm | Bc4Snorm | Bc5Unorm | Bc5Snorm | Bc6hUfloat | Bc6hSfloat | Bc7Unorm | Bc7Srgb => Some(CompressionFamily::Bc),
            Etc2Rgb8Unorm | Etc2Rgb8Srgb | Etc2Rgb8A1Unorm | Etc2Rgb8A1Srgb | Etc2Rgba8Unorm | Etc2Rgba8Srgb | EacR11Unorm | EacR11Snorm | EacRg11Unorm | EacRg11Snorm => Some(CompressionFamily::Etc2Eac),
            Astc4x4Unorm | Astc4x4Srgb
            | Astc5x4Unorm | Astc5x4Srgb
            | Astc5x5Unorm | Astc5x5Srgb
            | Astc6x5Unorm | Astc6x5Srgb
            | Astc6x6Unorm | Astc6x6Srgb
            | Astc8x5Unorm | Astc8x5Srgb
            | Astc8x6Unorm | Astc8x6Srgb
            | Astc8x8Unorm | Astc8x8Srgb
            | Astc10x5Unorm | Astc10x5Srgb
            | Astc10x6Unorm | Astc10x6Srgb
            | Astc10x8Unorm | Astc10x8Srgb
            | Astc10x10Unorm | Astc10x10Srgb
            | Astc12x10Unorm | Astc12x10Srgb
            | Astc12x12Unorm | Astc12x12Srgb => Some(CompressionFamily::AstcLdr),
            _ => None,
        }
    }

    /// Explicit paired color interpretation; same storage bytes, no conversion.
    pub const fn srgb_pair(self) -> Option<Self> {
        use ImageFormat::*;
        match self {
            Rgb8Unorm => Some(Rgb8Srgb), Rgb8Srgb => Some(Rgb8Unorm),
            Rgba8Unorm => Some(Rgba8Srgb), Rgba8Srgb => Some(Rgba8Unorm),
            Bgra8Unorm => Some(Bgra8Srgb), Bgra8Srgb => Some(Bgra8Unorm),
            Bc1Unorm => Some(Bc1Srgb), Bc1Srgb => Some(Bc1Unorm),
            Bc1RgbUnorm => Some(Bc1RgbSrgb), Bc1RgbSrgb => Some(Bc1RgbUnorm),
            Bc2Unorm => Some(Bc2Srgb), Bc2Srgb => Some(Bc2Unorm),
            Bc3Unorm => Some(Bc3Srgb), Bc3Srgb => Some(Bc3Unorm),
            Bc7Unorm => Some(Bc7Srgb), Bc7Srgb => Some(Bc7Unorm),
            Etc2Rgb8Unorm => Some(Etc2Rgb8Srgb), Etc2Rgb8Srgb => Some(Etc2Rgb8Unorm),
            Etc2Rgb8A1Unorm => Some(Etc2Rgb8A1Srgb), Etc2Rgb8A1Srgb => Some(Etc2Rgb8A1Unorm),
            Etc2Rgba8Unorm => Some(Etc2Rgba8Srgb), Etc2Rgba8Srgb => Some(Etc2Rgba8Unorm),
            Astc4x4Unorm => Some(Astc4x4Srgb), Astc4x4Srgb => Some(Astc4x4Unorm),
            Astc5x4Unorm => Some(Astc5x4Srgb), Astc5x4Srgb => Some(Astc5x4Unorm),
            Astc5x5Unorm => Some(Astc5x5Srgb), Astc5x5Srgb => Some(Astc5x5Unorm),
            Astc6x5Unorm => Some(Astc6x5Srgb), Astc6x5Srgb => Some(Astc6x5Unorm),
            Astc6x6Unorm => Some(Astc6x6Srgb), Astc6x6Srgb => Some(Astc6x6Unorm),
            Astc8x5Unorm => Some(Astc8x5Srgb), Astc8x5Srgb => Some(Astc8x5Unorm),
            Astc8x6Unorm => Some(Astc8x6Srgb), Astc8x6Srgb => Some(Astc8x6Unorm),
            Astc8x8Unorm => Some(Astc8x8Srgb), Astc8x8Srgb => Some(Astc8x8Unorm),
            Astc10x5Unorm => Some(Astc10x5Srgb), Astc10x5Srgb => Some(Astc10x5Unorm),
            Astc10x6Unorm => Some(Astc10x6Srgb), Astc10x6Srgb => Some(Astc10x6Unorm),
            Astc10x8Unorm => Some(Astc10x8Srgb), Astc10x8Srgb => Some(Astc10x8Unorm),
            Astc10x10Unorm => Some(Astc10x10Srgb), Astc10x10Srgb => Some(Astc10x10Unorm),
            Astc12x10Unorm => Some(Astc12x10Srgb), Astc12x10Srgb => Some(Astc12x10Unorm),
            Astc12x12Unorm => Some(Astc12x12Srgb), Astc12x12Srgb => Some(Astc12x12Unorm),
            _ => None,
        }
    }

    pub const fn block(self) -> BlockLayout {
        use ImageFormat::*;
        let (width, height, bytes) = match self {
            R8Unorm | R8Snorm | Stencil8 => (1, 1, 1),
            Rg8Unorm | Rg8Snorm | R16Unorm | R16Snorm | R16Float | Depth16Unorm => (1, 1, 2),
            Rgb8Unorm | Rgb8Srgb => (1, 1, 3),
            Rgba8Unorm | Rgba8Srgb | Rgba8Snorm | Bgra8Unorm | Bgra8Srgb | Rg16Unorm | Rg16Snorm | Rg16Float | R32Float
            | Rgb10a2Unorm | Rg11b10Float | Depth24Stencil8 | Depth32Float => (1, 1, 4),
            Rgba16Unorm | Rgba16Snorm | Rgba16Float | Rg32Float | Depth32Stencil8 => (1, 1, 8),
            Rgba32Float => (1, 1, 16),
            Bc1Unorm | Bc1Srgb | Bc1RgbUnorm | Bc1RgbSrgb | Bc4Unorm | Bc4Snorm | Etc2Rgb8Unorm | Etc2Rgb8Srgb | Etc2Rgb8A1Unorm | Etc2Rgb8A1Srgb | EacR11Unorm | EacR11Snorm => (4, 4, 8),
            Bc2Unorm | Bc2Srgb | Bc3Unorm | Bc3Srgb | Bc5Unorm | Bc5Snorm | Bc6hUfloat | Bc6hSfloat | Bc7Unorm | Bc7Srgb | Etc2Rgba8Unorm
            | Etc2Rgba8Srgb | EacRg11Unorm | EacRg11Snorm => (4, 4, 16),
            Astc4x4Unorm | Astc4x4Srgb => (4, 4, 16),
            Astc5x4Unorm | Astc5x4Srgb => (5, 4, 16),
            Astc5x5Unorm | Astc5x5Srgb => (5, 5, 16),
            Astc6x5Unorm | Astc6x5Srgb => (6, 5, 16),
            Astc6x6Unorm | Astc6x6Srgb => (6, 6, 16),
            Astc8x5Unorm | Astc8x5Srgb => (8, 5, 16),
            Astc8x6Unorm | Astc8x6Srgb => (8, 6, 16),
            Astc8x8Unorm | Astc8x8Srgb => (8, 8, 16),
            Astc10x5Unorm | Astc10x5Srgb => (10, 5, 16),
            Astc10x6Unorm | Astc10x6Srgb => (10, 6, 16),
            Astc10x8Unorm | Astc10x8Srgb => (10, 8, 16),
            Astc10x10Unorm | Astc10x10Srgb => (10, 10, 16),
            Astc12x10Unorm | Astc12x10Srgb => (12, 10, 16),
            Astc12x12Unorm | Astc12x12Srgb => (12, 12, 16),
        };
        BlockLayout { width, height, bytes }
    }

    pub const fn has_depth(self) -> bool {
        matches!(self, Self::Depth16Unorm | Self::Depth24Stencil8 | Self::Depth32Float | Self::Depth32Stencil8)
    }
    pub const fn has_stencil(self) -> bool {
        matches!(self, Self::Depth24Stencil8 | Self::Depth32Stencil8 | Self::Stencil8)
    }
    pub const fn compressed(self) -> bool { self.block().width > 1 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageUsage(u8);

impl ImageUsage {
    pub const SAMPLED: Self = Self(1);
    pub const STORAGE: Self = Self(2);
    pub const COLOR_ATTACHMENT: Self = Self(4);
    pub const DEPTH_STENCIL_ATTACHMENT: Self = Self(8);
    pub const COPY_SOURCE: Self = Self(16);
    pub const COPY_DESTINATION: Self = Self(32);
    pub const fn contains(self, other: Self) -> bool { self.0 & other.0 == other.0 }
    pub const fn is_empty(self) -> bool { self.0 == 0 }
}
impl std::ops::BitOr for ImageUsage {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self { Self(self.0 | rhs.0) }
}
impl std::ops::BitOrAssign for ImageUsage {
    fn bitor_assign(&mut self, rhs: Self) { self.0 |= rhs.0; }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageDescriptor {
    shape: ImageShape, extent: Extent3d, layers: u32, format: ImageFormat,
    mips: u32, samples: u32, usage: ImageUsage, srgb_views: bool,
}

impl ImageDescriptor {
    pub fn new(shape: ImageShape, format: ImageFormat, mips: u32, samples: u32, usage: ImageUsage) -> Result<Self, GpuError> {
        let extent = shape.extent()?;
        let layers = shape.layers()?;
        if mips == 0 || mips > extent.maximum_mips() || !matches!(samples, 1 | 2 | 4 | 8) || usage.is_empty() {
            return Err(invalid("invalid image mip/sample count or empty usage"));
        }
        let depth_stencil = format.has_depth() || format.has_stencil();
        if (depth_stencil && usage.contains(ImageUsage::COLOR_ATTACHMENT))
            || (!depth_stencil && usage.contains(ImageUsage::DEPTH_STENCIL_ATTACHMENT))
            || (depth_stencil && usage.contains(ImageUsage::STORAGE)) {
            return Err(invalid("image format and depth/color/storage usage mismatch"));
        }
        if format.compressed() && (matches!(shape, ImageShape::D1 { .. } | ImageShape::D3(_))
            || usage.contains(ImageUsage::STORAGE) || usage.contains(ImageUsage::COLOR_ATTACHMENT)
            || usage.contains(ImageUsage::DEPTH_STENCIL_ATTACHMENT) || samples != 1) {
            return Err(invalid("compressed image shape or usage outside portable subset"));
        }
        if samples > 1 && (!matches!(shape, ImageShape::D2 { .. }) || mips != 1
            || usage.contains(ImageUsage::COPY_SOURCE) || usage.contains(ImageUsage::COPY_DESTINATION)
            || usage.contains(ImageUsage::STORAGE)
            || !(usage.contains(ImageUsage::COLOR_ATTACHMENT) || usage.contains(ImageUsage::DEPTH_STENCIL_ATTACHMENT))) {
            return Err(invalid("multisample image requires one-mip 2D attachment without copies/storage"));
        }
        let descriptor = Self { shape, extent, layers, format, mips, samples, usage, srgb_views: false };
        descriptor.logical_bytes()?;
        Ok(descriptor)
    }

    pub const fn shape(self) -> ImageShape { self.shape }
    pub const fn extent(self) -> Extent3d { self.extent }
    pub const fn layers(self) -> u32 { self.layers }
    pub const fn format(self) -> ImageFormat { self.format }
    pub const fn mips(self) -> u32 { self.mips }
    pub const fn samples(self) -> u32 { self.samples }
    pub const fn usage(self) -> ImageUsage { self.usage }
    pub const fn srgb_views(self) -> bool { self.srgb_views }

    /// Opt in to native compatible linear/sRGB pairs, including supported compression families.
    /// The default keeps format-specific native storage optimizations enabled.
    pub fn with_srgb_views(mut self) -> Result<Self, GpuError> {
        if self.samples != 1 || !self.usage.contains(ImageUsage::SAMPLED) || self.format.srgb_pair().is_none() {
            return Err(invalid("paired sRGB views require a sampled single-sample exact format pair"));
        }
        self.srgb_views = true;
        Ok(self)
    }

    pub fn validate_view_format(self, format: ImageFormat) -> Result<(), GpuError> {
        if format != self.format && (!self.srgb_views || self.format.srgb_pair() != Some(format)) {
            return Err(invalid("view format is not an explicitly enabled compatible sRGB pair"));
        }
        Ok(())
    }

    /// Admitted native shaped-image baseline: ordinary single-sample, uncompressed color resources.
    pub fn validate_native_baseline(self) -> Result<(), GpuError> {
        if self.samples>1{
            let valid_color=self.format.color_texture_format().is_some()&&(self.usage==ImageUsage::COLOR_ATTACHMENT||self.usage==(ImageUsage::COLOR_ATTACHMENT|ImageUsage::SAMPLED));
            let valid_depth=self.format.depth_texture_format().is_some()&&(self.usage==ImageUsage::DEPTH_STENCIL_ATTACHMENT||self.usage==(ImageUsage::DEPTH_STENCIL_ATTACHMENT|ImageUsage::SAMPLED));
            if !matches!(self.shape,ImageShape::D2{..})||self.mips!=1||!(valid_color||valid_depth)||self.subresource_count()?>32768{return Err(invalid("multisampled shaped baseline requires one-mip 2D color or pure depth attachment (optional sampled usage)"));}
            return Ok(());
        }
        if self.format.has_depth()&&self.format.has_stencil(){
            if !matches!(self.shape,ImageShape::D2{..})||self.samples!=1||self.mips!=1||self.usage!=ImageUsage::DEPTH_STENCIL_ATTACHMENT||self.subresource_count()?>32768{return Err(invalid("combined depth/stencil arrays require single-mip single-sample attachment-only 2D shape"));}
            return Ok(());
        }
        if self.format.depth_texture_format().is_some(){
            if self.samples!=1||!matches!(self.shape,ImageShape::D2{..}|ImageShape::Cube{..})||self.usage.contains(ImageUsage::STORAGE)||self.usage.contains(ImageUsage::COLOR_ATTACHMENT)||self.subresource_count()?>32768{return Err(invalid("depth array/cube baseline requires single-sample depth images"));}
            return Ok(());
        }
        if self.usage.contains(ImageUsage::STORAGE)&&(!matches!(self.shape,ImageShape::D2{..}|ImageShape::Cube{..})||!self.format.color_texture_format().is_some_and(crate::TextureFormat::supports_graph_storage)){return Err(invalid("native shaped storage requires exact typed 2D color layers"));}
        if self.usage.contains(ImageUsage::COLOR_ATTACHMENT)&&(!matches!(self.shape,ImageShape::D2{..}|ImageShape::Cube{..})||self.format.color_texture_format().is_none()||self.format.compressed()){return Err(invalid("native shaped color attachments require exact uncompressed 2D/cube format"));}
        if self.samples != 1 || self.format.has_depth() || self.format.has_stencil()
            || !self.format.compressed() && !matches!(self.format, ImageFormat::R8Unorm | ImageFormat::R8Snorm | ImageFormat::Rg8Unorm | ImageFormat::Rg8Snorm | ImageFormat::Rgb8Unorm | ImageFormat::Rgb8Srgb | ImageFormat::Rgba8Unorm | ImageFormat::Rgba8Srgb
                | ImageFormat::Rgba8Snorm | ImageFormat::Bgra8Unorm | ImageFormat::Bgra8Srgb | ImageFormat::R16Unorm | ImageFormat::R16Snorm | ImageFormat::Rg16Unorm | ImageFormat::Rg16Snorm | ImageFormat::Rgba16Unorm | ImageFormat::Rgba16Snorm | ImageFormat::R16Float | ImageFormat::Rg16Float
                | ImageFormat::Rgba16Float | ImageFormat::R32Float | ImageFormat::Rg32Float | ImageFormat::Rgba32Float | ImageFormat::Rgb10a2Unorm | ImageFormat::Rg11b10Float) {
            return Err(crate::GpuError::InvalidDescriptor("native shaped-image baseline supports sampled and transfer color resources only"));
        }
        if self.format.compressed() && !matches!(self.shape, ImageShape::D2 { .. } | ImageShape::Cube { .. }) {
            return Err(invalid("native compressed images are limited to 2D arrays and cube faces"));
        }
        if self.subresource_count()? > 32768 { return Err(GpuError::InvalidDescriptor("native image state tracking limit exceeded")); }
        Ok(())
    }

    pub fn subresource_count(self) -> Result<usize, GpuError> {
        usize::try_from(self.mips.checked_mul(self.layers).ok_or(GpuError::SizeOverflow)?).map_err(|_| GpuError::SizeOverflow)
    }
    pub fn subresource_index(self, mip: u32, layer: u32) -> Result<usize, GpuError> {
        if mip >= self.mips || layer >= self.layers { return Err(invalid("image subresource outside mip/layer range")); }
        usize::try_from(layer.checked_mul(self.mips).and_then(|n| n.checked_add(mip)).ok_or(GpuError::SizeOverflow)?).map_err(|_| GpuError::SizeOverflow)
    }
    /// Tightly packed byte count of a complete mip in one array layer or the full 3D volume.
    pub fn subresource_bytes(self, mip: u32, layer: u32) -> Result<usize, GpuError> {
        self.subresource_index(mip, layer)?;
        self.validate_native_baseline()?;
        let extent = self.extent.mip(mip)?;
        let block = self.format.block();
        let size = u64::from(extent.width.div_ceil(block.width)).checked_mul(u64::from(extent.height.div_ceil(block.height)))
            .and_then(|n| n.checked_mul(u64::from(extent.depth)))
            .and_then(|n| n.checked_mul(u64::from(self.format.block().bytes))).ok_or(GpuError::SizeOverflow)?;
        let size = usize::try_from(size).map_err(|_| GpuError::SizeOverflow)?;
        if size > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        Ok(size)
    }

    /// Logical packed block bytes (not native allocation size or alignment).
    pub fn logical_bytes(self) -> Result<u64, GpuError> {
        let block = self.format.block();
        let mut total = 0u64;
        for level in 0..self.mips {
            let extent = self.extent.mip(level)?;
            let count = u64::from(extent.width.div_ceil(block.width))
                .checked_mul(u64::from(extent.height.div_ceil(block.height)))
                .and_then(|n| n.checked_mul(u64::from(extent.depth)))
                .and_then(|n| n.checked_mul(u64::from(self.layers)))
                .and_then(|n| n.checked_mul(u64::from(self.samples)))
                .and_then(|n| n.checked_mul(u64::from(block.bytes))).ok_or(GpuError::SizeOverflow)?;
            total = total.checked_add(count).ok_or(GpuError::SizeOverflow)?;
        }
        Ok(total)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageAspect { Color, Depth, Stencil, DepthStencil }

/// Source component placed in a sampled texture-view output channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewChannel { Zero, One, Red, Green, Blue, Alpha }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewSwizzle(pub [ViewChannel; 4]);
impl ViewSwizzle {
    pub const IDENTITY: Self = Self([ViewChannel::Red, ViewChannel::Green, ViewChannel::Blue, ViewChannel::Alpha]);
    pub fn is_identity(self) -> bool { self == Self::IDENTITY }
}
impl Default for ViewSwizzle { fn default() -> Self { Self::IDENTITY } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewDimension { D1, D1Array, D2, D2Array, D3, Cube, CubeArray }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageViewDescriptor {
    pub dimension: ViewDimension,
    pub aspect: ImageAspect,
    pub base_mip: u32,
    pub mip_count: u32,
    pub base_layer: u32,
    pub layer_count: u32,
}

impl ImageViewDescriptor {
    /// Whether a specific native mip/layer is covered by this view.
    pub fn contains_subresource(self,mip:u32,layer:u32)->bool {
        mip.checked_sub(self.base_mip).is_some_and(|offset|offset<self.mip_count)&&layer.checked_sub(self.base_layer).is_some_and(|offset|offset<self.layer_count)
    }
    pub fn validate(self, image: ImageDescriptor) -> Result<(), GpuError> {
        let mip_end = self.base_mip.checked_add(self.mip_count).ok_or(GpuError::SizeOverflow)?;
        let layer_end = self.base_layer.checked_add(self.layer_count).ok_or(GpuError::SizeOverflow)?;
        if self.mip_count == 0 || mip_end > image.mips || self.layer_count == 0 || layer_end > image.layers {
            return Err(invalid("image view range outside resource"));
        }
        let aspect = match self.aspect {
            ImageAspect::Color => !image.format.has_depth() && !image.format.has_stencil(),
            ImageAspect::Depth => image.format.has_depth(),
            ImageAspect::Stencil => image.format.has_stencil(),
            ImageAspect::DepthStencil => image.format.has_depth() && image.format.has_stencil(),
        };
        if !aspect { return Err(invalid("image view aspect mismatch")); }
        let dimension = match (image.shape, self.dimension) {
            (ImageShape::D1 { .. }, ViewDimension::D1) => self.layer_count == 1,
            (ImageShape::D1 { .. }, ViewDimension::D1Array) => true,
            (ImageShape::D2 { .. } | ImageShape::Cube { .. }, ViewDimension::D2) => self.layer_count == 1,
            (ImageShape::D2 { .. } | ImageShape::Cube { .. }, ViewDimension::D2Array) => true,
            (ImageShape::D3(_), ViewDimension::D3) => self.base_layer == 0 && self.layer_count == 1,
            (ImageShape::Cube { .. }, ViewDimension::Cube) => self.base_layer.is_multiple_of(6) && self.layer_count == 6,
            (ImageShape::Cube { .. }, ViewDimension::CubeArray) => self.base_layer.is_multiple_of(6) && self.layer_count.is_multiple_of(6),
            _ => false,
        };
        if !dimension { return Err(invalid("image view dimension mismatch")); }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Origin3d { pub x: u32, pub y: u32, pub z: u32 }

/// Copy a bounded block-aligned region of one mip across array layers or 3D
/// slices. Compressed edges may be partial blocks only at the image boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageRegion {
    pub mip: u32,
    pub base_layer: u32,
    pub layer_count: u32,
    pub origin: Origin3d,
    pub extent: Extent3d,
}

impl ImageRegion {
    /// Tight native baseline byte count for exactly one array layer.
    pub fn native_packed_bytes(self, image: ImageDescriptor) -> Result<usize, GpuError> {
        self.validate(image)?;
        image.validate_native_baseline()?;
        if image.format.has_depth(){return Err(invalid("native depth image initialization uses depth texture transfers, not host byte copies"));}
        if self.layer_count != 1 || [self.origin.x,self.origin.y,self.origin.z,self.extent.width,self.extent.height,self.extent.depth].into_iter().any(|n| n > i32::MAX as u32) {
            return Err(invalid("native shaped region requires one layer and bounded offsets/extent"));
        }
        let block = image.format.block();
        let bytes = u64::from(self.extent.width.div_ceil(block.width)).checked_mul(u64::from(self.extent.height.div_ceil(block.height)))
            .and_then(|n| n.checked_mul(u64::from(self.extent.depth))).and_then(|n| n.checked_mul(u64::from(image.format.block().bytes))).ok_or(GpuError::SizeOverflow)?;
        let bytes = usize::try_from(bytes).map_err(|_| GpuError::SizeOverflow)?;
        if bytes > isize::MAX as usize { return Err(GpuError::SizeOverflow); }
        Ok(bytes)
    }

    pub fn is_full_subresource(self, image: ImageDescriptor) -> Result<bool, GpuError> {
        self.validate(image)?;
        Ok(self.layer_count == 1 && self.origin == Origin3d::default() && self.extent == image.extent.mip(self.mip)?)
    }

    pub fn full(image: ImageDescriptor, mip: u32, base_layer: u32, layer_count: u32) -> Result<Self, GpuError> {
        let region = Self { mip, base_layer, layer_count, origin: Origin3d::default(), extent: image.extent.mip(mip)? };
        region.validate(image)?;
        Ok(region)
    }

    pub fn validate(self, image: ImageDescriptor) -> Result<(), GpuError> {
        if self.mip >= image.mips || self.layer_count == 0
            || self.base_layer.checked_add(self.layer_count).ok_or(GpuError::SizeOverflow)? > image.layers {
            return Err(invalid("image copy mip/layer range"));
        }
        let full = image.extent.mip(self.mip)?;
        let right = self.origin.x.checked_add(self.extent.width).ok_or(GpuError::SizeOverflow)?;
        let bottom = self.origin.y.checked_add(self.extent.height).ok_or(GpuError::SizeOverflow)?;
        let back = self.origin.z.checked_add(self.extent.depth).ok_or(GpuError::SizeOverflow)?;
        if right > full.width || bottom > full.height || back > full.depth {
            return Err(invalid("image copy region outside mip"));
        }
        let block = image.format.block();
        if !self.origin.x.is_multiple_of(block.width) || !self.origin.y.is_multiple_of(block.height)
            || (!self.extent.width.is_multiple_of(block.width) && right != full.width)
            || (!self.extent.height.is_multiple_of(block.height) && bottom != full.height) {
            return Err(invalid("compressed copy must align to blocks except mip edge"));
        }
        Ok(())
    }
}

/// Linear host/buffer layout checked against the exact image copy region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageCopyLayout {
    region: ImageRegion,
    image: ImageDescriptor,
    offset: u64,
    row_pitch: u64,
    slice_pitch: u64,
    end: u64,
    usage: ImageUsage,
}

impl ImageCopyLayout {
    pub fn new(image: ImageDescriptor, region: ImageRegion, offset: u64, row_pitch: u64, slice_pitch: u64) -> Result<Self, GpuError> {
        region.validate(image)?;
        if image.samples != 1 || (image.format.has_depth() && image.format.has_stencil())
            || !(image.usage.contains(ImageUsage::COPY_SOURCE) || image.usage.contains(ImageUsage::COPY_DESTINATION)) {
            return Err(invalid("image cannot use portable linear copy layout"));
        }
        let block = image.format.block();
        let row_count = u64::from(region.extent.height.div_ceil(block.height));
        let tight_row = u64::from(region.extent.width.div_ceil(block.width))
            .checked_mul(u64::from(block.bytes)).ok_or(GpuError::SizeOverflow)?;
        let block_bytes = u64::from(block.bytes);
        if row_pitch < tight_row || !row_pitch.is_multiple_of(block_bytes) || !offset.is_multiple_of(block_bytes) {
            return Err(invalid("invalid linear copy row pitch or offset"));
        }
        let minimum_slice = row_pitch.checked_mul(row_count).ok_or(GpuError::SizeOverflow)?;
        if slice_pitch < minimum_slice || !slice_pitch.is_multiple_of(row_pitch) {
            return Err(invalid("invalid linear copy slice pitch"));
        }
        let slices = u64::from(region.extent.depth).checked_mul(u64::from(region.layer_count)).ok_or(GpuError::SizeOverflow)?;
        let end = (slices - 1).checked_mul(slice_pitch)
            .and_then(|n| (row_count - 1).checked_mul(row_pitch).and_then(|rows| n.checked_add(rows)))
            .and_then(|n| n.checked_add(tight_row))
            .and_then(|n| offset.checked_add(n)).ok_or(GpuError::SizeOverflow)?;
        Ok(Self { region, image, offset, row_pitch, slice_pitch, end, usage: image.usage })
    }

    pub const fn region(self) -> ImageRegion { self.region }
    pub const fn image(self) -> ImageDescriptor { self.image }
    pub fn validate_image(self, actual: ImageDescriptor) -> Result<(), GpuError> {
        if actual != self.image { return Err(invalid("image copy layout descriptor mismatch")); }
        Ok(())
    }
    pub const fn offset(self) -> u64 { self.offset }
    pub const fn row_pitch(self) -> u64 { self.row_pitch }
    pub const fn slice_pitch(self) -> u64 { self.slice_pitch }
    pub const fn end_offset(self) -> u64 { self.end }

    pub fn validate_buffer(self, buffer: BufferDescriptor, required: BufferUsage) -> Result<(), GpuError> {
        let image_usage = if required == BufferUsage::COPY_SOURCE { ImageUsage::COPY_DESTINATION }
            else if required == BufferUsage::COPY_DESTINATION { ImageUsage::COPY_SOURCE }
            else { return Err(invalid("expected one buffer copy direction")); };
        if !buffer.usage().contains(required) || !self.usage.contains(image_usage) {
            return Err(invalid("image/buffer copy direction mismatch"));
        }
        buffer.validate_range(self.offset, self.end - self.offset)
    }
}

/// Additional image operations for backends with generic multidimensional,
/// array, cube or block-compressed support. Actual native bindings remain pending.
pub trait ImageEncoder: crate::api::CommandEncoder {
    type Image;
    fn copy_buffer_to_image(&mut self, buffer: &Self::Buffer, image: &Self::Image, layout: ImageCopyLayout) -> Result<(), GpuError>;
    fn copy_image_to_buffer(&mut self, image: &Self::Image, buffer: &Self::Buffer, layout: ImageCopyLayout) -> Result<(), GpuError>;
    fn copy_image(&mut self, source: &Self::Image, source_region: ImageRegion, destination: &Self::Image, destination_region: ImageRegion) -> Result<(), GpuError>;
    fn generate_mips(&mut self, image: &Self::Image) -> Result<(), GpuError>;
}

pub trait ImageDevice: crate::api::Device {
    type Image;
    type ImageView;
    type ImageEncoder: ImageEncoder<Image=Self::Image, Buffer=Self::Buffer, View=Self::View,
        Pipeline=Self::Pipeline, ComputePipeline=Self::ComputePipeline, BindGroup=Self::BindGroup,
        CommandBuffer=Self::CommandBuffer>;
    fn create_image(&self, descriptor: ImageDescriptor) -> Result<Self::Image, GpuError>;
    fn create_image_view(&self, image: &Self::Image, descriptor: ImageViewDescriptor) -> Result<Self::ImageView, GpuError>;
    fn create_image_encoder(&self) -> Result<Self::ImageEncoder, GpuError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_compressed_mips_and_cube_layers() {
        let cube = ImageDescriptor::new(ImageShape::Cube { size: 7, cubes: 2 }, ImageFormat::Bc1Unorm,
            3, 1, ImageUsage::SAMPLED | ImageUsage::COPY_SOURCE).unwrap();
        assert_eq!(cube.layers(), 12);
        assert_eq!(cube.logical_bytes().unwrap(), (32 + 8 + 8) * 12);
        let region = ImageRegion::full(cube, 0, 0, 2).unwrap();
        let layout = ImageCopyLayout::new(cube, region, 8, 24, 48).unwrap();
        assert_eq!(layout.end_offset(), 8 + 48 + 24 + 16);
        assert!(ImageViewDescriptor { dimension: ViewDimension::Cube, aspect: ImageAspect::Color,
            base_mip: 0, mip_count: 3, base_layer: 6, layer_count: 6 }.validate(cube).is_ok());
    }

    #[test]
    fn volume_and_invalid_depth_copy() {
        let volume = ImageDescriptor::new(ImageShape::D3(Extent3d::new(4, 2, 3).unwrap()),
            ImageFormat::Rgba8Unorm, 2, 1, ImageUsage::COPY_DESTINATION).unwrap();
        assert_eq!(volume.logical_bytes().unwrap(), (4 * 2 * 3 + 2) * 4);
        let depth = ImageDescriptor::new(ImageShape::D2 { width: 4, height: 4, layers: 1 },
            ImageFormat::Depth24Stencil8, 1, 1, ImageUsage::COPY_SOURCE).unwrap();
        let region = ImageRegion::full(depth, 0, 0, 1).unwrap();
        assert!(ImageCopyLayout::new(depth, region, 0, 16, 64).is_err());
    }
}
