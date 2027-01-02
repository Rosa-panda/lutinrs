//! Explicit, caller-supplied encoded image loading. The format is chosen by the
//! caller, neither inferred from paths nor fetched. Contracts: Three.js r188
//! src/loaders/{ImageLoader,ImageBitmapLoader,TextureLoader,CubeTextureLoader,
//! DataTextureLoader}.js. Browser async/bitmap/color conversions remain outside
//! this platform-neutral native binding.
use crate::{
    ColorSpace, CubeTexture, CubeTextureLoader, DataTexture, DataTextureLoader,
    ImageLoader, Loader, LoaderError, Source, SourceData, TexelData, Texture,
    TextureImage, TextureLoader,
};

const MAX_IMAGE_BYTES: usize = 256 * 1024 * 1024;

/// The supported native decoder subsets, not a promise of every codec profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodedImageFormat {
    Png,
    Jpeg,
    Tga,
    RadianceHdr,
    Exr,
}

/// A dimension-inferred local image loader. Unlike RawImageLayout, encoded
/// bytes carry their own dimensions and channel format.
#[derive(Clone, Copy, Debug)]
pub struct EncodedImageLoader {
    pub format: EncodedImageFormat,
}
impl EncodedImageLoader {
    pub const fn new(format: EncodedImageFormat) -> Self {
        Self { format }
    }

    pub fn parse(&self, bytes: &[u8]) -> Result<TextureImage, LoaderError> {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(LoaderError::Limit);
        }
        let image = match self.format {
            EncodedImageFormat::Png => crate::decode_png_texture(bytes)
                .map_err(|_| LoaderError::Malformed { line: 0 })?,
            EncodedImageFormat::Jpeg => crate::decode_jpeg_texture(bytes)
                .map_err(|_| LoaderError::Malformed { line: 0 })?,
            EncodedImageFormat::Tga => crate::TGALoader::new().parse(bytes)
                .map_err(|_| LoaderError::Malformed { line: 0 })?,
            EncodedImageFormat::RadianceHdr => crate::HDRLoader.parse(bytes)?,
            EncodedImageFormat::Exr => crate::decode_exr_texture(bytes)
                .map_err(|_| LoaderError::Malformed { line: 0 })?,
        };
        image.validate().map_err(|_| LoaderError::Malformed { line: 0 })?;
        if image.depth != 1 {
            return Err(LoaderError::Unsupported { line: 0 });
        }
        Ok(image)
    }
}
impl Loader for EncodedImageLoader {
    type Output = TextureImage;
    fn parse(&self, bytes: &[u8]) -> Result<Self::Output, LoaderError> {
        EncodedImageLoader::parse(self, bytes)
    }
}

impl ImageLoader {
    /// Decode without requiring a separately supplied RawImageLayout.
    pub fn decode_encoded(bytes: &[u8], format: EncodedImageFormat) -> Result<TextureImage, LoaderError> {
        EncodedImageLoader::new(format).parse(bytes)
    }
}

impl TextureLoader {
    /// Native image texture from encoded bytes, with an explicit color-space
    /// descriptor and ordinary Texture defaults. The decoder does not convert
    /// caller-selected color spaces or apply an ICC profile.
    pub fn from_encoded(bytes: &[u8], format: EncodedImageFormat, color_space: ColorSpace) -> Result<Texture, LoaderError> {
        let image = EncodedImageLoader::new(format).parse(bytes)?;
        let mut texture = Texture::new(Source::new(SourceData::Image(image)));
        texture.color_space = color_space;
        texture.mark_needs_update().map_err(|_| LoaderError::Limit)?;
        Ok(texture)
    }
}

impl DataTextureLoader {
    /// Encoded image brought into an owned DataTexture with explicit scalar
    /// storage and its native no-flip/no-mipmap sampling defaults.
    pub fn from_encoded(bytes: &[u8], format: EncodedImageFormat, color_space: ColorSpace) -> Result<DataTexture, LoaderError> {
        let image = EncodedImageLoader::new(format).parse(bytes)?;
        let mut texture = DataTexture::new(image).map_err(|_| LoaderError::Malformed { line: 0 })?;
        texture.color_space = color_space;
        texture.mark_needs_update().map_err(|_| LoaderError::Limit)?;
        Ok(texture)
    }
}

fn image_bytes(image: &TextureImage) -> Option<usize> {
    match &image.data {
        TexelData::U8(v) => Some(v.len()),
        TexelData::U16(v) => v.len().checked_mul(2),
        TexelData::F32(v) => v.len().checked_mul(4),
    }
}
impl CubeTextureLoader {
    /// Six explicit encoded faces in the usual +X,-X,+Y,-Y,+Z,-Z order.
    /// The decoded textures must have identical square size, channel layout
    /// and scalar storage. Mixed encodings are allowed without implicit color
    /// conversions. Both aggregate encoded and held decoded bytes are capped.
    pub fn from_encoded_faces(faces: [(&[u8], EncodedImageFormat); 6], color_space: ColorSpace) -> Result<CubeTexture, LoaderError> {
        faces.iter().try_fold(0usize, |n, (bytes, _)| n.checked_add(bytes.len()))
            .filter(|&n| n <= MAX_IMAGE_BYTES).ok_or(LoaderError::Limit)?;
        let mut images: Vec<TextureImage> = Vec::with_capacity(6);
        let mut held = 0usize;
        for (bytes, format) in faces {
            let image = EncodedImageLoader::new(format).parse(bytes)?;
            if image.width != image.height {
                return Err(LoaderError::Malformed { line: 0 });
            }
            if let Some(first) = images.first() {
                if image.width != first.width || image.format != first.format
                    || std::mem::discriminant(&image.data) != std::mem::discriminant(&first.data)
                {
                    return Err(LoaderError::Malformed { line: 0 });
                }
            }
            held = held.checked_add(image_bytes(&image).ok_or(LoaderError::Limit)?)
                .filter(|&n| n <= MAX_IMAGE_BYTES).ok_or(LoaderError::Limit)?;
            images.push(image);
        }
        let faces = images.try_into().map_err(|_| LoaderError::Malformed { line: 0 })?;
        let mut texture = CubeTexture::new(faces).map_err(|_| LoaderError::Malformed { line: 0 })?;
        texture.color_space = color_space;
        texture.mark_needs_update().map_err(|_| LoaderError::Limit)?;
        Ok(texture)
    }
}

/// Scalar representation request for HDRCubeTextureLoader. The current native
/// texture contract stores floating-point texels as f32, not normalized u16 or
/// binary16. A half-float request is reported unsupported rather than converted
/// to incompatible scalar storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HdrCubeDataType {
    #[default]
    Float32,
    HalfFloat,
}

/// Explicit six-face counterpart of Three.js r188 HDRCubeTextureLoader.
/// Unlike the browser loader's HalfFloatType default, the native default is
/// f32 so that radiance remains available without a GPU or half-float storage.
#[derive(Clone, Copy, Debug, Default)]
pub struct HDRCubeTextureLoader {
    data_type: HdrCubeDataType,
}
impl HDRCubeTextureLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn data_type(&self) -> HdrCubeDataType {
        self.data_type
    }

    #[doc(alias = "setDataType")]
    pub fn set_data_type(&mut self, data_type: HdrCubeDataType) -> Result<&mut Self, LoaderError> {
        if data_type != HdrCubeDataType::Float32 {
            return Err(LoaderError::Unsupported { line: 0 });
        }
        self.data_type = data_type;
        Ok(self)
    }

    /// Input order +X,-X,+Y,-Y,+Z,-Z. Native faces store decoded linear
    /// radiance; use exact dimensions and linear filtering without implicit
    /// mip generation. This does not generate an environment prefilter.
    pub fn parse_faces(&self, faces: [&[u8]; 6]) -> Result<CubeTexture, LoaderError> {
        let mut texture = CubeTextureLoader::from_encoded_faces(
            faces.map(|bytes| (bytes, EncodedImageFormat::RadianceHdr)),
            ColorSpace::LinearSrgb,
        )?;
        texture.mag_filter = crate::TextureFilter::Linear;
        texture.min_filter = crate::TextureFilter::Linear;
        texture.generate_mipmaps = false;
        Ok(texture)
    }
}
