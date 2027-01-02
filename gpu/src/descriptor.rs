use crate::GpuError;

macro_rules! usage {
    ($name:ident { $($flag:ident = $value:expr),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct $name(u8);

        impl $name {
            $(pub const $flag: Self = Self($value);)+

            pub const fn is_empty(self) -> bool { self.0 == 0 }
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }
        }

        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, rhs: Self) -> Self { Self(self.0 | rhs.0) }
        }

        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, rhs: Self) { self.0 |= rhs.0; }
        }
    };
}

usage!(BufferUsage {
    VERTEX = 1,
    INDEX = 2,
    UNIFORM = 4,
    STORAGE = 8,
    COPY_SOURCE = 16,
    COPY_DESTINATION = 32,
    INDIRECT = 64,
});

usage!(TextureUsage {
    SAMPLED = 1,
    RENDER_ATTACHMENT = 2,
    COPY_SOURCE = 4,
    COPY_DESTINATION = 8,
    STORAGE = 16,
});

/// Validated, nonempty graphics buffer descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferDescriptor {
    size: u64,
    usage: BufferUsage,
}

impl BufferDescriptor {
    pub fn new(size: u64, usage: BufferUsage) -> Result<Self, GpuError> {
        if size == 0 {
            return Err(GpuError::InvalidDescriptor("zero-sized buffer"));
        }
        if usage.is_empty() {
            return Err(GpuError::InvalidDescriptor("buffer usage must be nonempty"));
        }
        Ok(Self { size, usage })
    }

    pub const fn size(self) -> u64 { self.size }
    pub const fn usage(self) -> BufferUsage { self.usage }

    /// Check a nonempty byte range before a future upload or readback.
    pub fn validate_range(self, offset: u64, length: u64) -> Result<(), GpuError> {
        if length == 0 {
            return Err(GpuError::InvalidDescriptor("empty buffer range"));
        }
        let end = offset.checked_add(length).ok_or(GpuError::SizeOverflow)?;
        if end > self.size {
            return Err(GpuError::InvalidDescriptor("buffer range exceeds descriptor"));
        }
        Ok(())
    }
}

/// Nonempty size of a 2D texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent2d {
    width: u32,
    height: u32,
}

impl Extent2d {
    pub fn new(width: u32, height: u32) -> Result<Self, GpuError> {
        if width == 0 || height == 0 {
            return Err(GpuError::InvalidDescriptor("texture dimensions must be nonzero"));
        }
        Ok(Self { width, height })
    }

    pub const fn width(self) -> u32 { self.width }
    pub const fn height(self) -> u32 { self.height }

    pub const fn maximum_mip_levels(self) -> u32 {
        let max = if self.width > self.height { self.width } else { self.height };
        u32::BITS - max.leading_zeros()
    }

    /// Size of a mip level, clamped to at least one texel per dimension.
    pub fn mip(self, level: u32) -> Result<Self, GpuError> {
        if level >= self.maximum_mip_levels() {
            return Err(GpuError::InvalidDescriptor("invalid mip level"));
        }
        Self::new((self.width >> level).max(1), (self.height >> level).max(1))
    }
}

/// Initial uncompressed, single-plane format vocabulary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    R8Unorm,
    Rg8Unorm,
    R16Float,
    Rg16Float,
    R32Float,
    Rg32Float,
    Rgba32Float,
    Rgba8Unorm,
    Rgba8Srgb,
    Bgra8Unorm,
    Bgra8Srgb,
    Rgba16Float,
    Rgb10a2Unorm,
    Rg11b10Float,
    Depth16Unorm,
    Depth24Stencil8,
    Depth32Float,
    Depth32FloatStencil8,
    R8Snorm, Rg8Snorm, Rgba8Snorm,
    R16Unorm, R16Snorm,Rg16Unorm,Rg16Snorm,Rgba16Unorm,Rgba16Snorm,
}

impl TextureFormat {
    pub const fn bytes_per_texel(self) -> u64 {
        match self {
            Self::R8Unorm|Self::R8Snorm => 1,
            Self::Rg8Unorm|Self::Rg8Snorm|Self::R16Unorm|Self::R16Snorm|Self::R16Float|Self::Depth16Unorm=>2,
            Self::Rgba16Float|Self::Rgba16Unorm|Self::Rgba16Snorm|Self::Rg32Float|Self::Depth32FloatStencil8=>8,
            Self::Rgba32Float => 16,
            _ => 4,
        }
    }

    pub const fn is_depth(self) -> bool {
        matches!(self, Self::Depth16Unorm | Self::Depth24Stencil8 | Self::Depth32Float | Self::Depth32FloatStencil8)
    }
    /// Typed ordinary graphics storage image subset; actual device format support is checked.
    pub const fn supports_graph_storage(self) -> bool { self.storage_channels() != 0 }
    pub(crate) const fn storage_channels(self) -> u8 {
        match self {
            Self::R8Unorm|Self::R8Snorm|Self::R16Unorm|Self::R16Snorm|Self::R16Float|Self::R32Float=>1,
            Self::Rg8Unorm|Self::Rg8Snorm|Self::Rg16Unorm|Self::Rg16Snorm|Self::Rg16Float|Self::Rg32Float=>2,
            Self::Rg11b10Float=>3,
            Self::Rgba8Unorm|Self::Rgba8Snorm|Self::Rgba16Unorm|Self::Rgba16Snorm|Self::Rgba16Float|Self::Rgba32Float|Self::Rgb10a2Unorm=>4,
            _=>0,
        }
    }
    pub const fn srgb_pair(self)->Option<Self>{match self{Self::Rgba8Unorm=>Some(Self::Rgba8Srgb),Self::Rgba8Srgb=>Some(Self::Rgba8Unorm),Self::Bgra8Unorm=>Some(Self::Bgra8Srgb),Self::Bgra8Srgb=>Some(Self::Bgra8Unorm),_=>None}}
    pub const fn has_stencil(self) -> bool { matches!(self, Self::Depth24Stencil8 | Self::Depth32FloatStencil8) }
}

/// Validated backend-independent 2D texture descriptor.
///
/// Backend-specific limits and format features still need to be checked before
/// future native creation. This is not a GPU allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureDescriptor {
    extent: Extent2d,
    format: TextureFormat,
    mip_levels: u32,
    samples: u32,
    usage: TextureUsage,
    srgb_views:bool,
}

impl TextureDescriptor {
    pub fn new(
        extent: Extent2d,
        format: TextureFormat,
        mip_levels: u32,
        samples: u32,
        usage: TextureUsage,
    ) -> Result<Self, GpuError> {
        if mip_levels == 0 || mip_levels > extent.maximum_mip_levels() {
            return Err(GpuError::InvalidDescriptor("invalid texture mip count"));
        }
        if !matches!(samples, 1 | 2 | 4 | 8) {
            return Err(GpuError::InvalidDescriptor("unsupported descriptor sample count"));
        }
        if usage.is_empty() {
            return Err(GpuError::InvalidDescriptor("texture usage must be nonempty"));
        }
        if usage.contains(TextureUsage::STORAGE) && (!format.supports_graph_storage() || samples != 1) {
            return Err(GpuError::InvalidDescriptor("storage textures require a supported single-sample typed color format"));
        }
        if format.has_stencil() && (usage != TextureUsage::RENDER_ATTACHMENT || samples != 1 || mip_levels != 1) {
            return Err(GpuError::InvalidDescriptor("initial depth-stencil texture supports one-mip single-sample attachment usage only"));
        }
        if samples > 1 && (mip_levels != 1
            || !usage.contains(TextureUsage::RENDER_ATTACHMENT)
            || usage.contains(TextureUsage::COPY_SOURCE)
            || usage.contains(TextureUsage::COPY_DESTINATION))
        {
            return Err(GpuError::InvalidDescriptor(
                "multisample textures require one mip, attachment usage and no direct copies",
            ));
        }
        let descriptor = Self { extent, format, mip_levels, samples, usage,srgb_views:false };
        descriptor.logical_texel_bytes()?;
        Ok(descriptor)
    }

    /// Opt-in same-byte linear/sRGB views for a sampled transfer-only texture.
    /// Not for storage or attachment images (their native usages differ).
    pub fn with_srgb_views(mut self)->Result<Self,GpuError>{
        if self.format.srgb_pair().is_none()||self.samples!=1||!self.usage.contains(TextureUsage::SAMPLED)||self.usage.contains(TextureUsage::STORAGE)||self.usage.contains(TextureUsage::RENDER_ATTACHMENT){return Err(GpuError::InvalidDescriptor("mutable sRGB views require sampled transfer-only RGBA8/BGRA8 texture"));}
        self.srgb_views=true;Ok(self)
    }
    pub const fn allows_srgb_views(self)->bool{self.srgb_views}
    pub fn validate_view_format(self,format:TextureFormat)->Result<(),GpuError>{
        if self.format==format||(self.srgb_views&&self.format.srgb_pair()==Some(format)){Ok(())}else{Err(GpuError::InvalidDescriptor("texture view format is not the storage format or enabled sRGB pair"))}
    }
    pub const fn extent(self) -> Extent2d { self.extent }
    pub const fn format(self) -> TextureFormat { self.format }
    pub const fn mip_levels(self) -> u32 { self.mip_levels }
    pub const fn samples(self) -> u32 { self.samples }
    pub const fn usage(self) -> TextureUsage { self.usage }

    /// Sum of logical texel bytes, including mip levels and samples.
    /// Actual device memory allocation size depends on alignment and tiling.
    pub fn logical_texel_bytes(self) -> Result<u64, GpuError> {
        let mut total = 0u64;
        for level in 0..self.mip_levels {
            let e = self.extent.mip(level)?;
            let bytes = u64::from(e.width)
                .checked_mul(u64::from(e.height))
                .and_then(|n| n.checked_mul(self.format.bytes_per_texel()))
                .and_then(|n| n.checked_mul(u64::from(self.samples)))
                .ok_or(GpuError::SizeOverflow)?;
            total = total.checked_add(bytes).ok_or(GpuError::SizeOverflow)?;
        }
        Ok(total)
    }
}

/// Checked linear byte layout for copying one complete, single-sample mip.
///
/// Only counts bytes actually referenced (last row need not have trailing
/// padding). Native alignment limits must be checked separately by the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureCopyLayout {
    offset: u64,
    bytes_per_row: u64,
    end_offset: u64,
    texture_usage: TextureUsage,
}

impl TextureCopyLayout {
    pub fn new(
        texture: TextureDescriptor,
        mip_level: u32,
        offset: u64,
        bytes_per_row: u64,
    ) -> Result<Self, GpuError> {
        if texture.samples != 1 {
            return Err(GpuError::InvalidDescriptor("multisample texture needs resolve before copy"));
        }
        if !(texture.usage.contains(TextureUsage::COPY_SOURCE)
            || texture.usage.contains(TextureUsage::COPY_DESTINATION))
        {
            return Err(GpuError::InvalidDescriptor("texture has no copy usage"));
        }
        if mip_level >= texture.mip_levels {
            return Err(GpuError::InvalidDescriptor("mip not present in texture"));
        }
        let e = texture.extent.mip(mip_level)?;
        let texel_bytes = texture.format.bytes_per_texel();
        let tight = u64::from(e.width).checked_mul(texel_bytes).ok_or(GpuError::SizeOverflow)?;
        if bytes_per_row < tight || !bytes_per_row.is_multiple_of(texel_bytes) || !offset.is_multiple_of(texel_bytes) {
            return Err(GpuError::InvalidDescriptor("invalid linear texture row pitch or offset"));
        }
        let end_offset = u64::from(e.height - 1)
            .checked_mul(bytes_per_row)
            .and_then(|n| n.checked_add(tight))
            .and_then(|n| offset.checked_add(n))
            .ok_or(GpuError::SizeOverflow)?;
        Ok(Self { offset, bytes_per_row, end_offset, texture_usage: texture.usage })
    }

    pub const fn offset(self) -> u64 { self.offset }
    pub const fn bytes_per_row(self) -> u64 { self.bytes_per_row }
    pub const fn end_offset(self) -> u64 { self.end_offset }

    /// Check the destination/source buffer and the required transfer direction.
    pub fn validate_buffer(self, buffer: BufferDescriptor, required: BufferUsage) -> Result<(), GpuError> {
        if required != BufferUsage::COPY_SOURCE && required != BufferUsage::COPY_DESTINATION {
            return Err(GpuError::InvalidDescriptor("expected one buffer copy direction"));
        }
        if !buffer.usage.contains(required) {
            return Err(GpuError::InvalidDescriptor("buffer lacks required copy usage"));
        }
        let texture_required = if required == BufferUsage::COPY_SOURCE {
            TextureUsage::COPY_DESTINATION
        } else {
            TextureUsage::COPY_SOURCE
        };
        if !self.texture_usage.contains(texture_required) {
            return Err(GpuError::InvalidDescriptor("texture lacks required copy usage"));
        }
        buffer.validate_range(self.offset, self.end_offset - self.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_ranges_are_checked() {
        let buffer = BufferDescriptor::new(64, BufferUsage::VERTEX | BufferUsage::COPY_DESTINATION).unwrap();
        assert!(buffer.usage().contains(BufferUsage::VERTEX));
        assert!(buffer.validate_range(48, 16).is_ok());
        assert!(buffer.validate_range(49, 16).is_err());
        assert_eq!(buffer.validate_range(u64::MAX, 2), Err(GpuError::SizeOverflow));
        assert!(BufferDescriptor::new(0, BufferUsage::INDEX).is_err());
        assert!(BufferDescriptor::new(4, BufferUsage::default()).is_err());
    }

    #[test]
    fn mip_sizes_and_overflow() {
        let extent = Extent2d::new(8, 3).unwrap();
        assert_eq!(extent.maximum_mip_levels(), 4);
        assert_eq!(extent.mip(3).unwrap(), Extent2d::new(1, 1).unwrap());
        assert!(extent.mip(4).is_err());
        let texture = TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 4, 1, TextureUsage::SAMPLED).unwrap();
        assert_eq!(texture.logical_texel_bytes().unwrap(), (24 + 4 + 2 + 1) * 4);
        assert_eq!(
            TextureDescriptor::new(
                Extent2d::new(u32::MAX, u32::MAX).unwrap(),
                TextureFormat::Rgba16Float, 1, 1, TextureUsage::RENDER_ATTACHMENT,
            ),
            Err(GpuError::SizeOverflow)
        );
        assert!(Extent2d::new(0, 1).is_err());
    }

    #[test]
    fn multisample_and_copy_layout() {
        let extent = Extent2d::new(3, 2).unwrap();
        assert!(TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 2, 4, TextureUsage::RENDER_ATTACHMENT).is_err());
        let msaa = TextureDescriptor::new(extent, TextureFormat::Depth32Float, 1, 4, TextureUsage::RENDER_ATTACHMENT).unwrap();
        assert_eq!(msaa.logical_texel_bytes().unwrap(), 96);
        assert!(TextureCopyLayout::new(msaa, 0, 0, 12).is_err());
        let tex = TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::COPY_SOURCE).unwrap();
        let layout = TextureCopyLayout::new(tex, 0, 4, 16).unwrap();
        assert_eq!(layout.end_offset(), 32);
        let dst = BufferDescriptor::new(32, BufferUsage::COPY_DESTINATION).unwrap();
        assert!(layout.validate_buffer(dst, BufferUsage::COPY_DESTINATION).is_ok());
        assert!(layout.validate_buffer(dst, BufferUsage::COPY_SOURCE).is_err());
        let src = BufferDescriptor::new(32, BufferUsage::COPY_SOURCE).unwrap();
        assert!(layout.validate_buffer(src, BufferUsage::COPY_SOURCE).is_err());
        let upload = TextureDescriptor::new(extent, TextureFormat::Rgba8Unorm, 1, 1, TextureUsage::COPY_DESTINATION).unwrap();
        let upload_layout = TextureCopyLayout::new(upload, 0, 4, 16).unwrap();
        assert!(upload_layout.validate_buffer(src, BufferUsage::COPY_SOURCE).is_ok());
        assert!(upload_layout.validate_buffer(dst, BufferUsage::COPY_DESTINATION).is_err());
        assert!(TextureCopyLayout::new(tex, 0, 0, 11).is_err());
        assert!(TextureCopyLayout::new(tex, 0, 1, 16).is_err());
        assert_eq!(TextureCopyLayout::new(tex, 0, u64::MAX - 3, 16), Err(GpuError::SizeOverflow));
    }
}
