//! Independent CPU scene-linear RGB exposure and display tone mapping.
//! Compared against r188 shader chunk tonemapping_pars_fragment.glsl.js.
//! Output remains linear; sRGB transfer/quantization is a separate operation.
use crate::{Color,MathError};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum ToneMapping{
    /// Historic CPU studio curve, not a Three renderer tone mapping mode.
    LegacyStudio,
    #[default]
    NoToneMapping,
    Linear,
    Reinhard,
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ToneMappingSettings{pub mode:ToneMapping,pub exposure:f32}
impl Default for ToneMappingSettings{fn default()->Self{Self{mode:ToneMapping::NoToneMapping,exposure:1.0}}}
impl ToneMappingSettings{
    pub fn new(mode:ToneMapping,exposure:f32)->Result<Self,MathError>{let s=Self{mode,exposure};s.validate()?;Ok(s)}
    pub fn validate(self)->Result<(),MathError>{
        if !self.exposure.is_finite()||self.exposure<0.0{return Err(MathError::InvalidParameter);}Ok(())
    }
    /// Physically meaningful, nonnegative HDR RGB for active curves. No
    /// tone mapping is identity, including exposure bypass, as in r188.
    /// Intermediate products are f64 to avoid overflow of finite f32 radiance.
    pub fn apply(self,color:Color)->Result<Color,MathError>{
        self.validate()?;if !color.is_finite(){return Err(MathError::NonFinite);}
        if self.mode==ToneMapping::NoToneMapping{return Ok(color);}
        let values=color.to_array();if values.iter().any(|&v|v<0.0){return Err(MathError::InvalidParameter);}
        let exposed=values.map(|v|f64::from(v)*f64::from(self.exposure));
        let [r,g,b]=exposed.map(|v|(match self.mode{
            ToneMapping::LegacyStudio=>1.0-0.8/(0.8+v),
            ToneMapping::Linear=>v.clamp(0.0,1.0),
            ToneMapping::Reinhard=>(v/(1.0+v)).clamp(0.0,1.0),
            ToneMapping::NoToneMapping=>unreachable!(),
        })as f32);
        Ok(Color::linear(r,g,b))
    }
    /// Material toneMapped=false bypasses mapping *and* exposure, preserving
    /// scene-linear RGB until the caller chooses the actual output transform.
    pub fn apply_material(self,color:Color,tone_mapped:bool)->Result<Color,MathError>{
        if tone_mapped{self.apply(color)}else{self.validate()?;if !color.is_finite(){return Err(MathError::NonFinite);}Ok(color)}
    }
}
