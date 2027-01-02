//! Apply existing native UV fit calculations to a real 2D texture descriptor.
//! Ref: pinned r188 TextureUtils.js (592431dc) contain/cover/fill mutate
//! Texture.repeat and offset. No pixel copy, sampler/PMREM or renderer work.
use crate::{SourceData,Texture,TextureFit,TextureMapping,TextureUtils,UtilsError};

fn texture_aspect(texture:&Texture)->Result<f32,UtilsError>{
    if texture.mapping!=TextureMapping::Uv||!matches!(&texture.source.data,SourceData::Image(_)){
        return Err(UtilsError::InvalidLayout);
    }
    let [width,height,depth]=texture.source.get_size().map_err(|_|UtilsError::InvalidLayout)?;
    if width==0||height==0||depth!=1{return Err(UtilsError::InvalidLayout);}
    let aspect=width as f32/height as f32;
    if !aspect.is_finite()||aspect<=0.0{return Err(UtilsError::InvalidValue);}
    Ok(aspect)
}

impl TextureFit{
    /// Apply only repeat and offset to a validated native 2D UV descriptor.
    /// When matrix_auto_update is true, Texture's existing uv_matrix path
    /// uses these authored fields. A manually authored UV matrix remains
    /// untouched when false, exactly as the source field-level utilities.
    pub fn apply_to_texture(self,texture:&mut Texture)->Result<&mut Texture,UtilsError>{
        texture_aspect(texture)?;
        if !self.repeat.is_finite()||!self.offset.is_finite()
            ||self.repeat.x<=0.0||self.repeat.y<=0.0{
            return Err(UtilsError::InvalidValue);
        }
        texture.repeat=self.repeat;
        texture.offset=self.offset;
        Ok(texture)
    }
}

impl TextureUtils{
    /// Center the complete texture inside the target aspect ratio using the
    /// existing contain transform. Letterbox sampling still belongs to the
    /// native consuming material/renderer, not this descriptor mutation.
    pub fn contain_texture(texture:&mut Texture,surface_aspect:f32)->Result<&mut Texture,UtilsError>{
        let aspect=texture_aspect(texture)?;
        Self::contain(aspect,surface_aspect)?.apply_to_texture(texture)
    }

    /// Center-crop the native texture to fill the target aspect ratio.
    pub fn cover_texture(texture:&mut Texture,surface_aspect:f32)->Result<&mut Texture,UtilsError>{
        let aspect=texture_aspect(texture)?;
        Self::cover(aspect,surface_aspect)?.apply_to_texture(texture)
    }

    /// Reset the ordinary UV fit repeat/offset without touching rotation,
    /// center, explicit matrix, pixel storage, filtering or source version.
    pub fn fill_texture(texture:&mut Texture)->Result<&mut Texture,UtilsError>{
        Self::fill().apply_to_texture(texture)
    }
}
