//! Scene fog descriptions and depth-dependent factors.
use crate::{Color,MathError,MathUtils};

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Fog{pub color:Color,pub near:f32,pub far:f32}
impl Fog{
    pub fn new(color:impl Into<Color>,near:f32,far:f32)->Self{Self{color:color.into(),near,far}}
    pub fn factor(self,depth:f32)->Result<f32,MathError>{if !depth.is_finite()||!self.near.is_finite()||!self.far.is_finite()||self.near<0.0||self.far<=self.near||!self.color.is_finite(){return Err(MathError::InvalidParameter);}Ok(MathUtils::smoothstep(depth,self.near,self.far))}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct FogExp2{pub color:Color,pub density:f32}
impl FogExp2{
    pub fn new(color:impl Into<Color>,density:f32)->Self{Self{color:color.into(),density}}
    pub fn factor(self,depth:f32)->Result<f32,MathError>{if !depth.is_finite()||!self.density.is_finite()||self.density<0.0||!self.color.is_finite(){return Err(MathError::InvalidParameter);}Ok(1.0-(-(self.density*depth.max(0.0)).powi(2)).exp())}
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum FogMode{Linear(Fog),Exponential(FogExp2)}
impl From<Fog> for FogMode{fn from(v:Fog)->Self{Self::Linear(v)}}
impl From<FogExp2> for FogMode{fn from(v:FogExp2)->Self{Self::Exponential(v)}}
impl FogMode{
    pub fn factor(self,depth:f32)->Result<f32,MathError>{match self{Self::Linear(v)=>v.factor(depth),Self::Exponential(v)=>v.factor(depth)}}
    pub fn color(self)->Color{match self{Self::Linear(v)=>v.color,Self::Exponential(v)=>v.color}}
}
