//! Parametric surface authoring. Source comparison: Three.js r188
//! examples/jsm/geometries/{ParametricGeometry,ParametricFunctions}.js.
//! Original grid construction and checked f64 derivatives.
use crate::{BufferGeometry,GeometryError,Vector2,Vector3};
use std::ops::Deref;
pub type ParametricPoint=[f64;3];
type P=ParametricPoint;
const MAX_VERTICES:usize=1_000_000;
const MAX_INDICES:usize=6_000_000;
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ParametricOptions{pub slices:usize,pub stacks:usize,pub derivative_step:f64}
impl Default for ParametricOptions{fn default()->Self{Self{slices:8,stacks:8,derivative_step:1e-5}}}
fn finite(v:P)->Result<P,GeometryError>{if v.iter().all(|x|x.is_finite()){Ok(v)}else{Err(GeometryError::NonFinite)}}
fn vec3(v:P)->Result<Vector3,GeometryError>{let v=Vector3::new(v[0]as f32,v[1]as f32,v[2]as f32);if !v.is_finite(){return Err(GeometryError::NonFinite);}Ok(v)}
fn sub(a:P,b:P)->Result<P,GeometryError>{finite(std::array::from_fn(|i|a[i]-b[i]))}
fn unit(v:P)->Result<P,GeometryError>{
    finite(v)?;let scale=v.iter().fold(0.0f64,|m,&x|m.max(x.abs()));if scale==0.0{return Err(GeometryError::InvalidParameter);}
    let q=v.map(|x|x/scale);let n=q.iter().map(|x|x*x).sum::<f64>().sqrt();Ok(q.map(|x|x/n))
}
fn cross(a:P,b:P)->Result<P,GeometryError>{let a=unit(a)?;let b=unit(b)?;unit([a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]])}
/// Authored callback is not retained: the result is an ordinary static mesh.
/// Rebuilding with a modified function is explicit.
#[derive(Clone,Debug,PartialEq)]
pub struct ParametricGeometry{geometry:BufferGeometry,pub options:ParametricOptions}
impl ParametricGeometry{
    pub fn new(func:impl Fn(f64,f64)->ParametricPoint,slices:usize,stacks:usize)->Result<Self,GeometryError>{Self::with_options(func,ParametricOptions{slices,stacks,..Default::default()})}
    pub fn with_options(func:impl Fn(f64,f64)->ParametricPoint,options:ParametricOptions)->Result<Self,GeometryError>{
        let step=options.derivative_step;
        if !step.is_finite()||step<=0.0||step>0.25{return Err(GeometryError::InvalidParameter);}
        // Central finite differences in the interior, bounded one-sided
        // differences at endpoints. All callback arguments stay in [0,1].
        let derivative=|u:f64,v:f64|->Result<P,GeometryError>{
            let a=(u-step).max(0.0);let b=(u+step).min(1.0);
            let c=(v-step).max(0.0);let d=(v+step).min(1.0);
            cross(sub(finite(func(b,v))?,finite(func(a,v))?)?,sub(finite(func(u,d))?,finite(func(u,c))?)?)
        };
        Self::build(&func,derivative,options)
    }
    /// Analytic tangent pair for surfaces where numeric differentiation is
    /// undesirable. Singular parameterizations may supply explicit normals.
    pub fn with_derivatives(func:impl Fn(f64,f64)->ParametricPoint,derivatives:impl Fn(f64,f64)->(ParametricPoint,ParametricPoint),options:ParametricOptions)->Result<Self,GeometryError>{
        Self::build(&func,|u,v|{let(a,b)=derivatives(u,v);cross(a,b)},options)
    }
    pub fn with_normals(func:impl Fn(f64,f64)->ParametricPoint,normal:impl Fn(f64,f64)->ParametricPoint,options:ParametricOptions)->Result<Self,GeometryError>{
        Self::build(&func,|u,v|unit(normal(u,v)),options)
    }
    fn build(func:&impl Fn(f64,f64)->P,normal:impl Fn(f64,f64)->Result<P,GeometryError>,options:ParametricOptions)->Result<Self,GeometryError>{
        let (slices,stacks)=(options.slices,options.stacks);
        if slices==0||stacks==0||!options.derivative_step.is_finite()||options.derivative_step<=0.0||options.derivative_step>0.25{return Err(GeometryError::InvalidParameter);}
        let row=slices.checked_add(1).ok_or(GeometryError::TooManyVertices)?;
        let count=row.checked_mul(stacks.checked_add(1).ok_or(GeometryError::TooManyVertices)?).filter(|&n|n<=MAX_VERTICES).ok_or(GeometryError::TooManyVertices)?;
        let index_count=slices.checked_mul(stacks).and_then(|n|n.checked_mul(6)).filter(|&n|n<=MAX_INDICES).ok_or(GeometryError::TooManyVertices)?;
        let mut g=BufferGeometry::new();
        g.positions.reserve_exact(count);g.normals.reserve_exact(count);g.uvs.reserve_exact(count);g.indices.reserve_exact(index_count);
        for i in 0..=stacks{
            let v=i as f64/stacks as f64;
            for j in 0..=slices{
                let u=j as f64/slices as f64;
                g.positions.push(vec3(finite(func(u,v))?)?);g.normals.push(vec3(normal(u,v)?)?);g.uvs.push(Vector2::new(u as f32,v as f32));
            }
        }
        for i in 0..stacks{for j in 0..slices{
            let a=(i*row+j)as u32;let b=a+1;let d=a+row as u32;let c=d+1;
            g.indices.extend_from_slice(&[a,b,d,b,c,d]);
        }}
        g.validate()?;Ok(Self{geometry:g,options})
    }
    pub fn into_geometry(self)->BufferGeometry{self.geometry}
}
impl Deref for ParametricGeometry{type Target=BufferGeometry;fn deref(&self)->&Self::Target{&self.geometry}}
impl From<ParametricGeometry> for BufferGeometry{fn from(g:ParametricGeometry)->Self{g.geometry}}
/// Ordinary analytic surface functions, numerically authored rather than
/// any bundled assets. They follow the pinned addon parameter conventions.
pub struct ParametricFunctions;
impl ParametricFunctions{
    pub fn curved_plane(u:f64,v:f64)->ParametricPoint{[u,v,u.cos()*v.sin()]}
    pub fn plane(u:f64,v:f64)->ParametricPoint{[u,0.0,v]}
    pub fn mobius(u:f64,v:f64)->ParametricPoint{
        let width=u-0.5;let phase=v*std::f64::consts::TAU;let (s,c)=phase.sin_cos();let (half_s,half_c)=(phase*0.5).sin_cos();
        let radius=2.0+width*half_c;[radius*c,radius*s,width*half_s]
    }
    pub fn mobius3d(u:f64,v:f64)->ParametricPoint{
        let theta=u*std::f64::consts::TAU;let phi=v*std::f64::consts::TAU;
        let (s,c)=theta.sin_cos();let (twist_s,twist_c)=(theta*0.5).sin_cos();let (ell_s,ell_c)=phi.sin_cos();
        let a=0.125*ell_c;let b=0.65*ell_s;let radius=2.25+a*twist_c-b*twist_s;
        [radius*c,radius*s,a*twist_s+b*twist_c]
    }
    /// Klein bottle immersion with the addon's tube-first parameter order.
    /// Self-intersection/nonorientability are properties of the immersion,
    /// not a closed convex solid or Boolean-ready mesh.
    pub fn klein(v:f64,u:f64)->ParametricPoint{
        let around=u*std::f64::consts::TAU;let tube=v*std::f64::consts::TAU;
        let (s,c)=around.sin_cos();let (ts,tc)=tube.sin_cos();
        let center=3.0*c*(1.0+s);let radial=2.0-c;
        let (x,z)=if around<std::f64::consts::PI{(center+radial*c*tc,-8.0*s-radial*s*tc)}else{(center-radial*tc,-8.0*s)};
        [x,-radial*ts,z]
    }
}
