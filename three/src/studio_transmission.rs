//! Bounded opaque-framebuffer screen-space refraction for the CPU preview.
//! Independently implements the optical relations used by r188's
//! transmission_pars_fragment and transmission_fragment (glTF viewer).
//! It is not a ray-traced thick dielectric, recursive transmission, or
//! a GPU render target. The opaque frame stays scene-linear.
use super::{budget_error,StudioBudgetKind,StudioError,MAX_PIXELS};
use crate::{Color,Vector3};
use std::cell::Cell;

const MAX_TRANSMISSION_TAPS:u64=150_000_000;
struct Level{width:usize,height:usize,rgb:Vec<[f32;3]>}
pub(super) struct TransmissionBuffer{levels:Vec<Level>,taps:Cell<u64>}
impl TransmissionBuffer{
    pub fn new(width:u32,height:u32,base:Vec<[f32;3]>)->Result<Self,StudioError>{
        let(w,h)=(width as usize,height as usize);
        if w.checked_mul(h).filter(|&n|n>0&&n<=MAX_PIXELS)!=Some(base.len())||
            base.iter().flatten().any(|v|!v.is_finite()){
            return Err(StudioError::InvalidScene);
        }
        let mut total=base.len();let mut levels=vec![Level{width:w,height:h,rgb:base}];
        while levels.last().is_some_and(|l|l.width>1||l.height>1){
            let prev=levels.last().ok_or(StudioError::InvalidScene)?;
            let(width,height)=((prev.width/2).max(1),(prev.height/2).max(1));
            let n=width.checked_mul(height).ok_or(StudioError::TooLarge)?;
            total=total.checked_add(n).filter(|&n|n<=MAX_PIXELS*2).ok_or(StudioError::TooLarge)?;
            let range=|i:usize,old:usize,new:usize|(i*old/new,(i+1)*old/new);
            let mut rgb=Vec::with_capacity(n);
            for y in 0..height{for x in 0..width{
                let (x0,x1)=range(x,prev.width,width);let(y0,y1)=range(y,prev.height,height);
                let mut sum=[0.0f64;3];
                for py in y0..y1{for px in x0..x1{
                    for(c,v)in prev.rgb[py*prev.width+px].into_iter().enumerate(){sum[c]+=f64::from(v);}
                }}
                let count=((x1-x0)*(y1-y0))as f64;rgb.push(sum.map(|v|(v/count)as f32));
            }}
            levels.push(Level{width,height,rgb});
        }
        Ok(Self{levels,taps:Cell::new(0)})
    }
    pub fn taps(&self)->u64{self.taps.get()}
    fn charge(&self,count:u64)->Result<(),StudioError>{
        let used=self.taps.get().checked_add(count).ok_or(StudioError::TooLarge)?;
        if used>MAX_TRANSMISSION_TAPS{return Err(budget_error(StudioBudgetKind::TransmissionSamples,used,MAX_TRANSMISSION_TAPS));}
        self.taps.set(used);Ok(())
    }
    fn cubic(&self,index:usize,uv:[f32;2])->Result<[f32;3],StudioError>{
        self.charge(16)?;
        let level=&self.levels[index];
        let axis=|u:f32,size:usize|{
            let pos=u.clamp(0.0,1.0)*size as f32-0.5;
            let base=pos.floor()as isize;let t=pos-pos.floor();let inv=1.0-t;
            // Standard cubic B-spline basis on four adjacent texel centers.
            let weights=[inv*inv*inv/6.0,(4.0-6.0*t*t+3.0*t*t*t)/6.0,
                (4.0-6.0*inv*inv+3.0*inv*inv*inv)/6.0,t*t*t/6.0];
            (std::array::from_fn::<_,4,_>(|k|(base+k as isize-1).clamp(0,size as isize-1)as usize),weights)
        };
        let (xs,wx)=axis(uv[0],level.width);let(ys,wy)=axis(uv[1],level.height);
        let mut color=[0.0;3];
        for y in 0..4{for x in 0..4{
            let weight=wx[x]*wy[y];
            for (c,v) in level.rgb[ys[y]*level.width+xs[x]].into_iter().enumerate(){color[c]+=v*weight;}
        }}
        Ok(color)
    }
    fn sample(&self,uv:[f32;2],roughness:f32,ior:f32)->Result<[f32;3],StudioError>{
        if uv.into_iter().any(|v|!v.is_finite())||!roughness.is_finite()||!ior.is_finite(){return Err(StudioError::InvalidScene);}
        let lod=((self.levels[0].width as f32).log2()*roughness*(2.0*ior-2.0).clamp(0.0,1.0)).clamp(0.0,(self.levels.len()-1)as f32);
        let lo=lod.floor()as usize;let hi=lod.ceil()as usize;
        let a=self.cubic(lo,uv)?;
        if lo==hi{return Ok(a);}
        let b=self.cubic(hi,uv)?;let t=lod.fract();
        Ok(std::array::from_fn(|i|a[i]+(b[i]-a[i])*t))
    }
}
/// Project the refracted exit coordinate onto the opaque view, sample its
/// roughness-selected pyramid and absorb along the actual local-thickness
/// ray. RGB dispersion independently evaluates the three refracted rays.
/// Interface Fresnel and the base diffuse tint are applied by the BRDF.
pub(super) fn volume_sample(
    buffer:&TransmissionBuffer,normal:Vector3,view:Vector3,point:Vector3,
    roughness:f32,ior:f32,thickness:f32,scale:Vector3,
    attenuation_color:Color,attenuation_distance:f32,dispersion:f32,
    mut project:impl FnMut(Vector3)->Result<[f32;2],StudioError>,
)->Result<[f32;3],StudioError>{
    let evaluate=|eta_ior:f32,project:&mut dyn FnMut(Vector3)->Result<[f32;2],StudioError>|->Result<([f32;3],f32),StudioError>{
        if !eta_ior.is_finite()||eta_ior<=0.0{return Err(StudioError::InvalidScene);}
        let eta=1.0/eta_ior;let incident=view*(-1.0);let cosine=normal.dot(incident).clamp(-1.0,1.0);
        let k=1.0-eta*eta*(1.0-cosine*cosine);
        if !eta.is_finite()||!k.is_finite(){return Err(StudioError::InvalidScene);}
        // A channel with total internal reflection carries no transmission.
        if k<0.0{return Ok(([0.0;3],0.0));}
        let d=(incident*eta-normal*(eta*cosine+k.sqrt())).normalized();
        if d==Vector3::ZERO||!d.is_finite(){return Err(StudioError::InvalidScene);}
        let ray=Vector3::new(d.x*scale.x,d.y*scale.y,d.z*scale.z)*thickness;
        if !ray.is_finite(){return Err(StudioError::InvalidScene);}
        let distance=ray.length();if !distance.is_finite(){return Err(StudioError::InvalidScene);}
        let uv=project(point+ray)?;
        Ok((buffer.sample(uv,roughness,eta_ior)?,distance))
    };
    let attenuate=|c:f32,length:f32|{
        if attenuation_distance.is_infinite()||length==0.0{1.0}
        else{c.clamp(0.0,1.0).powf(length/attenuation_distance)}
    };
    let color=attenuation_color.to_array();
    if dispersion==0.0{
        let (r,d)=evaluate(ior,&mut project)?;
        Ok(std::array::from_fn(|i|r[i]*attenuate(color[i],d)))
    }else{
        let spread=(ior-1.0)*0.025*dispersion;
        let mut result=[0.0;3];
        for (i,eta_ior) in [ior-spread,ior,ior+spread].into_iter().enumerate(){
            let (r,d)=evaluate(eta_ior,&mut project)?;
            result[i]=r[i]*attenuate(color[i],d);
        }
        Ok(result)
    }
}
