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
    Cineon,
    #[doc(alias="ACESFilmicToneMapping")]
    AcesFilmic,
    AgX,
    Neutral,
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
        let mapped=match self.mode{
            ToneMapping::LegacyStudio=>exposed.map(|v|1.0-0.8/(0.8+v)),
            ToneMapping::Linear=>saturate(exposed),
            ToneMapping::Reinhard=>saturate(exposed.map(|v|v/(1.0+v))),
            ToneMapping::Cineon=>cineon(exposed),
            ToneMapping::AcesFilmic=>aces(exposed),
            ToneMapping::AgX=>agx(exposed),
            ToneMapping::Neutral=>neutral(exposed),
            ToneMapping::NoToneMapping=>unreachable!(),
        };
        if mapped.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
        let [r,g,b]=mapped.map(|v|v as f32);Ok(Color::linear(r,g,b))
    }
    /// Explicit custom native tone-curve adapter. Like a custom shader, the
    /// caller's curve decides how to apply the exposure and output gamut;
    /// there is no silent default identity or arbitrary shader execution.
    pub fn apply_custom(self,color:Color,tone_mapped:bool,curve:impl FnOnce(Color,f32)->Result<Color,MathError>)->Result<Color,MathError>{
        self.validate()?;if !color.is_finite(){return Err(MathError::NonFinite);}if !tone_mapped{return Ok(color);}
        let c=curve(color,self.exposure)?;if !c.is_finite(){return Err(MathError::NonFinite);}Ok(c)
    }
    /// Material toneMapped=false bypasses mapping *and* exposure, preserving
    /// scene-linear RGB until the caller chooses the actual output transform.
    pub fn apply_material(self,color:Color,tone_mapped:bool)->Result<Color,MathError>{
        if tone_mapped{self.apply(color)}else{self.validate()?;if !color.is_finite(){return Err(MathError::NonFinite);}Ok(color)}
    }
}

// Operators re-expressed in independent native math from numerical reference
// coefficients in r188 tonemapping_pars_fragment.glsl.js. Column matrices
// are intentional: GLSL mat3 constructors specify columns. All radiance
// products are f64 before contraction to linear f32 display colors.
type RGB=[f64;3];
fn matrix(columns:[RGB;3],v:RGB)->RGB{std::array::from_fn(|i|(0..3).map(|j|columns[j][i]*v[j]).sum())}
fn saturate(v:RGB)->RGB{v.map(|x|x.clamp(0.0,1.0))}
/// Hejl/Burgess-Dawson filmic curve with the inverse display gamma used by
/// Three. Returns a linear value rather than an already-sRGB byte.
fn cineon(v:RGB)->RGB{
    saturate(v.map(|x|{let x=(x-0.004).max(0.0);((6.2*x*x+0.5*x)/(6.2*x*x+1.7*x+0.06)).powf(2.2)}))
}
/// Stephen Hill's ACES RRT/ODT fit with Three's exposure adaptation.
/// Numerical reference https://github.com/selfshadow/ltc_code
fn aces(v:RGB)->RGB{
    const INPUT:[RGB;3]=[
        [0.59719,0.07600,0.02840],
        [0.35458,0.90834,0.13383],
        [0.04823,0.01566,0.83777],
    ];
    const OUTPUT:[RGB;3]=[
        [1.60475,-0.10208,-0.00327],
        [-0.53108,1.10813,-0.07276],
        [-0.07367,-0.00605,1.07602],
    ];
    let ap1=matrix(INPUT,v.map(|v|v/0.6));
    let fitted=ap1.map(|x|(x*x+0.0245786*x-0.000090537)/(0.983729*x*x+0.4329510*x+0.238081));
    saturate(matrix(OUTPUT,fitted))
}
/// AgX default contrast fit with Rec.2020 input/output primaries.
/// Reference: https://iolite-engine.com/blog_posts/minimal_agx_implementation
/// and https://github.com/google/filament/pull/7236 (Three r188 adaptation).
fn agx(v:RGB)->RGB{
    const TO_REC2020:[RGB;3]=[
        [0.6274,0.0691,0.0164],
        [0.3293,0.9195,0.0880],
        [0.0433,0.0113,0.8956],
    ];
    const FROM_REC2020:[RGB;3]=[
        [1.6605,-0.1246,-0.0182],
        [-0.5876,1.1329,-0.1006],
        [-0.0728,-0.0083,1.1187],
    ];
    const INSET:[RGB;3]=[
        [0.856627153315983,0.137318972929847,0.11189821299995],
        [0.0951212405381588,0.761241990602591,0.0767994186031903],
        [0.0482516061458583,0.101439036467562,0.811302368396859],
    ];
    const OUTSET:[RGB;3]=[
        [1.1271005818144368,-0.1413297634984383,-0.14132976349843826],
        [-0.11060664309660323,1.157823702216272,-0.11060664309660294],
        [-0.016493938717834573,-0.016493938717834257,1.2519364065950405],
    ];
    const MIN_EV:f64=-12.47393;const MAX_EV:f64=4.026069;
    let v=matrix(INSET,matrix(TO_REC2020,v));
    let log=v.map(|x|((x.max(1e-10).log2()-MIN_EV)/(MAX_EV-MIN_EV)).clamp(0.0,1.0));
    // Horner polynomial uses the default AgX sigmoid, no optional Look.
    let sigmoid=log.map(|x|((((((15.5*x-40.14)*x+31.96)*x-6.868)*x+0.4298)*x+0.1191)*x)-0.00232);
    let rec=matrix(OUTSET,sigmoid).map(|x|x.max(0.0).powf(2.2));
    saturate(matrix(FROM_REC2020,rec))
}
/// Khronos PBR Neutral highlight compression. Uses the shared channel
/// minimum and peak, preserving chroma in the shoulder before desaturation.
/// Reference: https://modelviewer.dev/examples/tone-mapping
fn neutral(v:RGB)->RGB{
    const START:f64=0.76;const DESATURATION:f64=0.15;
    let min=v.into_iter().fold(f64::INFINITY,f64::min);
    let offset=if min<0.08{min-6.25*min*min}else{0.04};
    let shifted=v.map(|x|x-offset);
    let peak=shifted.into_iter().fold(f64::NEG_INFINITY,f64::max);
    if peak<START{return shifted;}
    let d=1.0-START;let new_peak=1.0-d*d/(peak+d-START);
    let blend=1.0-1.0/(DESATURATION*(peak-new_peak)+1.0);
    shifted.map(|x|{let c=x*(new_peak/peak);c+(new_peak-c)*blend})
}
