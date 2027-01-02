//! Ordinary r188 MathUtils foundations not covered by the native
//! Tait-Bryan EulerOrder and SplitMix64 SeededRandom. This module is
//! independent of Matrix4/view/projection changes.
use crate::{MathError,MathUtils,Quaternion};

/// Intrinsic proper Euler angles repeat the first axis as the third.
/// These are not the XYZ-style Tait-Bryan orders in EulerOrder.
#[allow(clippy::upper_case_acronyms)]
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ProperEulerOrder{XYX,XZX,YXY,YZY,ZXZ,ZYZ}
impl MathUtils{
    pub const DEG2RAD:f64=std::f64::consts::PI/180.0;
    pub const RAD2DEG:f64=180.0/std::f64::consts::PI;
    /// r188 MathUtils.setQuaternionFromProperEuler half-angle formula.
    /// Inputs are finite radians; the order is typed rather than a string.
    #[doc(alias="setQuaternionFromProperEuler")]
    pub fn quaternion_from_proper_euler(a:f32,b:f32,c:f32,order:ProperEulerOrder)->Result<Quaternion,MathError>{
        if ![a,b,c].into_iter().all(f32::is_finite){return Err(MathError::NonFinite);}
        let(a,b,c)=(f64::from(a),f64::from(b),f64::from(c));
        let(s2,c2)=(b*0.5).sin_cos();
        let(s13,c13)=((a+c)*0.5).sin_cos();
        let(s1_3,c1_3)=((a-c)*0.5).sin_cos();
        let(s3_1,c3_1)=((c-a)*0.5).sin_cos();
        let [x,y,z,w]=match order{
            ProperEulerOrder::XYX=>[c2*s13,s2*c1_3,s2*s1_3,c2*c13],
            ProperEulerOrder::YZY=>[s2*s1_3,c2*s13,s2*c1_3,c2*c13],
            ProperEulerOrder::ZXZ=>[s2*c1_3,s2*s1_3,c2*s13,c2*c13],
            ProperEulerOrder::XZX=>[c2*s13,s2*s3_1,s2*c3_1,c2*c13],
            ProperEulerOrder::YXY=>[s2*c3_1,c2*s13,s2*s3_1,c2*c13],
            ProperEulerOrder::ZYZ=>[s2*s3_1,s2*c3_1,c2*s13,c2*c13],
        };Ok(Quaternion::new(x as f32,y as f32,z as f32,w as f32))
    }
    pub fn set_quaternion_from_proper_euler(q:&mut Quaternion,a:f32,b:f32,c:f32,order:ProperEulerOrder)->Result<&mut Quaternion,MathError>{
        *q=Self::quaternion_from_proper_euler(a,b,c,order)?;Ok(q)
    }
}

/// Caller-owned Mulberry32 state from r188 seededRandom. Unlike JavaScript's
/// mutable module-global seed, independent native callers never affect one
/// another, and the existing SplitMix64 SeededRandom behavior is untouched.
/// Intended solely for procedural modeling/sampling, not cryptography.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct R188SeededRandom{seed:u32}
impl Default for R188SeededRandom{fn default()->Self{Self::new(1234567)}}
impl R188SeededRandom{
    pub const fn new(seed:u32)->Self{Self{seed}}
    pub fn reseed(&mut self,seed:u32){self.seed=seed;}
    pub fn next_u32(&mut self)->u32{
        self.seed=self.seed.wrapping_add(0x6d2b79f5);
        let mut t=self.seed;
        t=(t^(t>>15)).wrapping_mul(t|1);
        t^=t.wrapping_add((t^(t>>7)).wrapping_mul(t|61));
        t^(t>>14)
    }
    #[doc(alias="seededRandom")]
    pub fn next_f64(&mut self)->f64{f64::from(self.next_u32())/4294967296.0}
    /// Uniform selection over the inclusive signed integer interval.
    #[doc(alias="randInt")]
    pub fn rand_int(&mut self,low:i32,high:i32)->Result<i32,MathError>{
        if low>high{return Err(MathError::InvalidParameter);}
        let width=i64::from(high)-i64::from(low)+1;
        Ok((i64::from(low)+(self.next_f64()*width as f64).floor()as i64)as i32)
    }
    #[doc(alias="randFloat")]
    pub fn rand_float(&mut self,low:f64,high:f64)->Result<f64,MathError>{
        let span=high-low;
        if !low.is_finite()||!high.is_finite()||!span.is_finite()||low>high{return Err(MathError::InvalidParameter);}
        Ok(low+self.next_f64()*span)
    }
    #[doc(alias="randFloatSpread")]
    pub fn rand_float_spread(&mut self,range:f64)->Result<f64,MathError>{
        if !range.is_finite()||range<0.0{return Err(MathError::InvalidParameter);}
        Ok(range*(0.5-self.next_f64()))
    }
}
