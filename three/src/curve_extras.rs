//! Ordinary parametric curve addons at Three.js r188.
//! Numerical reference: examples/jsm/curves/CurveExtras.js.
//! Shared dual-number evaluation computes analytic tangents, rather than
//! repeating derivative formulas or finite-differencing every curve.
use crate::{Curve,CurveError,Vector3};
use std::ops::{Add,Sub,Mul};
#[derive(Clone,Copy)]
struct Jet{v:f64,d:f64}
impl Jet{
    fn param(v:f64)->Self{Self{v,d:1.0}}
    fn constant(v:f64)->Self{Self{v,d:0.0}}
    fn sin(self)->Self{let (s,c)=self.v.sin_cos();Self{v:s,d:c*self.d}}
    fn cos(self)->Self{let (s,c)=self.v.sin_cos();Self{v:c,d: -s*self.d}}
    fn pow(self,n:i32)->Self{Self{v:self.v.powi(n),d:if n==0{0.0}else{f64::from(n)*self.v.powi(n-1)*self.d}}}
}
impl Add for Jet{type Output=Self;fn add(self,b:Self)->Self{Self{v:self.v+b.v,d:self.d+b.d}}}
impl Sub for Jet{type Output=Self;fn sub(self,b:Self)->Self{Self{v:self.v-b.v,d:self.d-b.d}}}
impl Mul for Jet{type Output=Self;fn mul(self,b:Self)->Self{Self{v:self.v*b.v,d:self.d*b.v+self.v*b.d}}}
impl Mul<f64> for Jet{type Output=Self;fn mul(self,b:f64)->Self{Self{v:self.v*b,d:self.d*b}}}
impl Add<f64> for Jet{type Output=Self;fn add(self,b:f64)->Self{Self{v:self.v+b,d:self.d}}}
impl Sub<f64> for Jet{type Output=Self;fn sub(self,b:f64)->Self{Self{v:self.v-b,d:self.d}}}
type J=[Jet;3];
fn scale(v:J,s:f64)->J{v.map(|x|x*s)}
fn point(p:J)->Result<Vector3,CurveError>{
    let [x,y,z]=p.map(|x|x.v as f32);let v=Vector3::new(x,y,z);if !v.is_finite(){return Err(CurveError::InvalidParameter);}Ok(v)
}
fn evaluate(t:f32,fun:impl Fn(Jet)->J)->Result<J,CurveError>{
    if !(0.0..=1.0).contains(&t){return Err(CurveError::InvalidParameter);}
    let v=fun(Jet::param(f64::from(t)));if v.iter().any(|x|!x.v.is_finite()||!x.d.is_finite()){return Err(CurveError::InvalidParameter);}Ok(v)
}
fn tangent(t:f32,fun:impl Fn(Jet)->J)->Result<Vector3,CurveError>{
    let [x,y,z]=evaluate(t,&fun)?.map(|x|x.d);let len=x.hypot(y).hypot(z);
    if len.is_finite()&&len>0.0{
        let n=Vector3::new((x/len)as f32,(y/len)as f32,(z/len)as f32);return Ok(n);
    }
    // Cusps and stationary parameters can have no unique analytic tangent.
    // Match the generic Curve's bounded secant fallback rather than return a
    // normalized nonfinite derivative.
    let a=point(evaluate((t-0.0001).max(0.0),&fun)?)?;let b=point(evaluate((t+0.0001).min(1.0),&fun)?)?;
    Ok((b-a).normalized())
}
const TAU:f64=std::f64::consts::TAU;
fn granny(t:Jet)->J{
    let a=t*TAU;
    // Trigonometric Fourier curve with the r188 numerical coefficients.
    scale([
        a.cos()*(-0.22)+a.sin()*(-1.28)+(a*3.0).cos()*(-0.44)+(a*3.0).sin()*(-0.78),
        (a*2.0).cos()*(-0.1)+(a*2.0).sin()*(-0.27)+(a*4.0).cos()*0.38+(a*4.0).sin()*0.46,
        (a*3.0).cos()*0.7-(a*3.0).sin()*0.4,
    ],20.0)
}
fn knot(t:Jet)->J{let a=t*TAU;let r=a.cos()*50.0+10.0;[a.sin()*50.0,r*a.cos(),r*a.sin()]}
fn helix(t:Jet)->J{let a=t*(TAU*5.0);[a.cos()*30.0,a.sin()*30.0,t*150.0]}
fn heart(t:Jet)->J{let a=t*TAU;[
    a.sin().pow(3)*16.0,
    a.cos()*13.0-(a*2.0).cos()*5.0-(a*3.0).cos()*2.0-(a*4.0).cos(),
    Jet::constant(0.0),
]}
fn viviani(t:Jet)->J{let a=t*(2.0*TAU);[(a.cos()+1.0)*0.5,a.sin()*0.5,(a*0.5).sin()]}
fn torus(t:Jet,p:f64,q:f64)->J{
    let a=t*TAU;let r=(a*q).cos()+2.0;let th=a*p;
    [r*th.cos(),r*th.sin(),(a*q).sin()]
}
fn trefoil(t:Jet)->J{torus(t,2.0,3.0)}
fn torus_knot(t:Jet)->J{torus(t,3.0,4.0)}
fn cinquefoil(t:Jet)->J{torus(t,2.0,5.0)}
fn polynomial_trefoil(t:Jet)->J{
    let a=t*4.0-2.0;
    [a.pow(3)-a*3.0,a.pow(4)-a.pow(2)*4.0,a.pow(5)*0.2-a*2.0]
}
fn figure_eight(t:Jet)->J{
    let a=t*8.0-4.0;let a2=a.pow(2);
    [a*(a2-7.0)*(a2-10.0)*0.4,a.pow(4)-a2*13.0,a*(a2-4.0)*(a2-9.0)*(a2-12.0)*0.1]
}
fn decorated(t:Jet,p:f64,frequency:[f64;2],amp:[f64;2],z_freq:f64,z_amp:f64)->J{
    let a=t*TAU;let r=(a*frequency[0]).cos()*amp[0]+(a*frequency[1]).cos()*amp[1]+1.0;let th=a*p;
    [r*th.cos(),r*th.sin(),(a*z_freq).sin()*z_amp]
}
fn decorated4a(t:Jet)->J{decorated(t,2.0,[5.0,10.0],[0.6,0.45],5.0,0.35)}
fn decorated4b(t:Jet)->J{decorated(t,2.0,[3.0,9.0],[0.45,0.4],9.0,0.2)}
fn decorated5a(t:Jet)->J{decorated(t,3.0,[5.0,10.0],[0.3,0.5],20.0,0.2)}
fn decorated5c(t:Jet)->J{decorated(t,4.0,[5.0,20.0],[0.5,0.2],15.0,0.35)}

macro_rules! fixed_curve{($name:ident,$f:ident)=>{
    #[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
    pub struct $name;
    impl $name{pub fn new()->Self{Self}}
    impl Curve for $name{
        type Point=Vector3;
        fn get_point(&self,t:f32)->Result<Vector3,CurveError>{point(evaluate(t,$f)?)}
        fn get_tangent(&self,t:f32)->Result<Vector3,CurveError>{tangent(t,$f)}
    }
}}
macro_rules! scaled_curve{($name:ident,$f:ident,$default:expr)=>{
    #[derive(Clone,Copy,Debug,PartialEq)]
    pub struct $name{pub scale:f64}
    impl Default for $name{fn default()->Self{Self{scale:$default}}}
    impl $name{pub fn new(scale:f64)->Self{Self{scale}}}
    impl Curve for $name{
        type Point=Vector3;
        fn get_point(&self,t:f32)->Result<Vector3,CurveError>{point(evaluate(t,|t|scale($f(t),self.scale))?)}
        fn get_tangent(&self,t:f32)->Result<Vector3,CurveError>{tangent(t,|t|scale($f(t),self.scale))}
    }
}}
fixed_curve!(GrannyKnot,granny);
fixed_curve!(KnotCurve,knot);
fixed_curve!(HelixCurve,helix);
scaled_curve!(HeartCurve,heart,5.0);
scaled_curve!(VivianiCurve,viviani,70.0);
scaled_curve!(TrefoilKnot,trefoil,10.0);
scaled_curve!(TorusKnot,torus_knot,10.0);
scaled_curve!(CinquefoilKnot,cinquefoil,10.0);
scaled_curve!(TrefoilPolynomialKnot,polynomial_trefoil,10.0);
scaled_curve!(FigureEightPolynomialKnot,figure_eight,1.0);
scaled_curve!(DecoratedTorusKnot4a,decorated4a,40.0);
scaled_curve!(DecoratedTorusKnot4b,decorated4b,40.0);
scaled_curve!(DecoratedTorusKnot5a,decorated5a,40.0);
scaled_curve!(DecoratedTorusKnot5c,decorated5c,40.0);
