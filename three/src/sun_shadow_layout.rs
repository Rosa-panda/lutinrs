//! Static two-cascade split/atlas data from Three.js r188
//! examples/jsm/lights/SunLightShadow.js, ef8cc6431ec0caea30aa9326dcf5d55d83f77391.
//! This module intentionally does not fit, snap, render or sample shadows.
use crate::MathError;

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SunShadowCascade{
    /// Near/far view depths used to fit this cascade; the second overlaps
    /// the first's fade band.
    pub fit_near:f64,
    pub fit_far:f64,
    /// Renderer admission interval start and fade start in view-depth units.
    /// r188 gives the first cascade a -1e10 selection sentinel.
    pub selection_begin:f64,
    pub fade_start:f64,
    /// In tile units [x,y,width,height], not normalized atlas UVs.
    pub viewport:[f64;4],
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SunShadowCascadeLayout{
    /// Full packed atlas width, height in pixels (two horizontal tiles).
    pub atlas_size:[u32;2],
    pub tile_size:[u32;2],
    pub inset:[f64;2],
    /// Minimum usable tile dimension after removing both guard insets.
    pub effective_resolution:f64,
    /// Unoverlapped view-depth partition: [near, middle, far].
    pub splits:[f64;3],
    pub cascades:[SunShadowCascade;2],
}
impl SunShadowCascadeLayout{
    /// Practical split scheme, averaging a uniform and logarithmic split.
    /// An orthographic view may have a nonpositive near plane: in that case
    /// the logarithmic term is the uniform term, exactly as r188.
    pub fn new(view_near:f64,view_far:f64,shadow_far:f64,tile_size:[u32;2],filter_radius:f64)->Result<Self,MathError>{
        if !view_near.is_finite()||view_far.is_nan()||!shadow_far.is_finite()||!filter_radius.is_finite(){
            return Err(MathError::NonFinite);
        }
        if view_far<=view_near||shadow_far<=0.0||tile_size.contains(&0)||filter_radius<0.0{
            return Err(MathError::InvalidParameter);
        }
        let atlas_width=tile_size[0].checked_mul(2).ok_or(MathError::InvalidParameter)?;
        let atlas_size=[atlas_width,tile_size[1]];
        let inset=tile_size.map(|n|((filter_radius.ceil()+1.0)/f64::from(n)).min(0.25));
        let eff=[f64::from(tile_size[0])*(1.0-2.0*inset[0]),f64::from(tile_size[1])*(1.0-2.0*inset[1])];
        let effective_resolution=eff[0].min(eff[1]);
        let near=view_near;
        // Limit shadow range by the configured shadow camera far plane.
        // A finite shadow_far also allows a positive infinite view_far.
        let far=(near+1e-6).max(shadow_far.min(view_far));
        if !far.is_finite()||far<=near{return Err(MathError::InvalidParameter);}
        let uniform=near+(far-near)*0.5;
        let logarithmic=if near>0.0{near*(far/near).sqrt()}else{uniform};
        let middle=(uniform+logarithmic)*0.5;
        if !middle.is_finite()||middle<=near||middle>=far{return Err(MathError::InvalidParameter);}
        let splits=[near,middle,far];
        let fades=[middle-0.1*(middle-near),far-0.1*(far-middle)];
        let cascades=std::array::from_fn(|i|SunShadowCascade{
            fit_near:if i==0{near}else{fades[0]},
            fit_far:splits[i+1],
            selection_begin:if i==0{-1e10}else{fades[0]},
            fade_start:fades[i],
            viewport:[i as f64+inset[0],inset[1],1.0-2.0*inset[0],1.0-2.0*inset[1]],
        });
        Ok(Self{atlas_size,tile_size,inset,effective_resolution,splits,cascades})
    }
    /// r188 SunLightShadow defaults: 500 far, 1024x1024 per cascade,
    /// LightShadow radius 1. The camera's view near/far remain explicit.
    pub fn r188_default(view_near:f64,view_far:f64)->Result<Self,MathError>{
        Self::new(view_near,view_far,500.0,[1024,1024],1.0)
    }
}
