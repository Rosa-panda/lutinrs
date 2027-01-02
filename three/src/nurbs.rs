//! Native NURBS curve, surface and volume evaluation.
//! Compare r188 NURBSUtils/NURBSCurve/NURBSSurface/NURBSVolume.
//! Cox-de Boor recursion and homogeneous quotient derivatives are expressed
//! independently with explicit knots, errors and bounded local support.
use crate::{BufferGeometry,Curve,CurveError,GeometryError,Vector2,Vector3,Vector4};
use std::fmt;
const MAX_DEGREE:usize=16;
const MAX_POINTS:usize=1_000_000;
pub type NurbsPoint=[f64;3];
pub type NurbsHomogeneousPoint=[f64;4];
type P=NurbsPoint;
type H=NurbsHomogeneousPoint;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum NurbsError{InvalidKnots,InvalidControl,InvalidParameter,SingularWeight,Limit,NonFinite,Geometry(GeometryError)}
impl fmt::Display for NurbsError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"NURBS: {self:?}")}}
impl std::error::Error for NurbsError{}
impl From<GeometryError> for NurbsError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
fn curve_error(e:NurbsError)->CurveError{match e{NurbsError::Limit=>CurveError::TooLarge,NurbsError::Geometry(e)=>CurveError::Geometry(e),_=>CurveError::InvalidParameter}}
fn vec3(p:P)->Result<Vector3,NurbsError>{let v=Vector3::new(p[0]as f32,p[1]as f32,p[2]as f32);if v.is_finite(){Ok(v)}else{Err(NurbsError::NonFinite)}}
fn finite<const N:usize>(p:[f64;N])->Result<[f64;N],NurbsError>{if p.iter().all(|x|x.is_finite()){Ok(p)}else{Err(NurbsError::NonFinite)}}
fn normalize(v:P)->Result<P,NurbsError>{
    let n=v[0].hypot(v[1]).hypot(v[2]);if !n.is_finite()||n==0.0{return Err(NurbsError::InvalidParameter);}Ok(v.map(|x|x/n))
}
fn cross(a:P,b:P)->P{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct NurbsControlPoint{pub position:[f64;3],pub weight:f64}
impl NurbsControlPoint{
    pub fn new(position:[f64;3],weight:f64)->Result<Self,NurbsError>{let p=Self{position,weight};p.homogeneous()?;Ok(p)}
    fn homogeneous(self)->Result<H,NurbsError>{
        if !self.weight.is_finite()||self.position.iter().any(|x|!x.is_finite()){return Err(NurbsError::InvalidControl);}
        finite([self.position[0]*self.weight,self.position[1]*self.weight,self.position[2]*self.weight,self.weight])
    }
}
impl From<Vector4> for NurbsControlPoint{fn from(v:Vector4)->Self{Self{position:[f64::from(v.x),f64::from(v.y),f64::from(v.z)],weight:f64::from(v.w)}}}
impl From<Vector3> for NurbsControlPoint{fn from(v:Vector3)->Self{Self{position:v.to_array().map(f64::from),weight:1.0}}}
impl From<Vector2> for NurbsControlPoint{fn from(v:Vector2)->Self{Self{position:[f64::from(v.x),f64::from(v.y),0.0],weight:1.0}}}
#[derive(Clone,Debug,PartialEq)]
pub struct NurbsAxis{degree:usize,knots:Vec<f64>,count:usize}
#[derive(Clone,Debug,PartialEq)]
pub struct NurbsBasis{
    pub first_control:usize,
    /// derivative order -> local basis values for first_control..=span.
    pub derivatives:Vec<Vec<f64>>,
}
impl NurbsAxis{
    pub fn new(degree:usize,knots:Vec<f64>)->Result<Self,NurbsError>{
        if degree>MAX_DEGREE||knots.len()>MAX_POINTS+MAX_DEGREE+1{return Err(NurbsError::Limit);}
        let count=knots.len().checked_sub(degree+1).filter(|&n|n>degree).ok_or(NurbsError::InvalidKnots)?;
        if count>MAX_POINTS{return Err(NurbsError::Limit);}
        if knots.iter().any(|v|!v.is_finite())||knots.windows(2).any(|v|v[0]>v[1]){return Err(NurbsError::InvalidKnots);}
        if !(knots[count]-knots[degree]).is_finite()||!(knots[knots.len()-1]-knots[0]).is_finite()||knots[count]<=knots[degree]{return Err(NurbsError::InvalidKnots);}
        // A zero-length support can arise with excessive knot multiplicity.
        // Reject it up front rather than returning an arbitrary zero basis.
        if (0..count).any(|i|knots[i+degree+1]<=knots[i]){return Err(NurbsError::InvalidKnots);}
        Ok(Self{degree,knots,count})
    }
    pub fn degree(&self)->usize{self.degree}
    pub fn knots(&self)->&[f64]{&self.knots}
    pub fn control_count(&self)->usize{self.count}
    pub fn domain(&self)->[f64;2]{[self.knots[self.degree],self.knots[self.count]]}
    pub fn parameter(&self,t:f64)->Result<f64,NurbsError>{
        if !(0.0..=1.0).contains(&t){return Err(NurbsError::InvalidParameter);}
        let [a,b]=self.domain();Ok(if t==0.0{a}else if t==1.0{b}else{(a+(b-a)*t).clamp(a,b)})
    }
    pub fn find_span(&self,u:f64)->Result<usize,NurbsError>{
        let [a,b]=self.domain();if !u.is_finite()||u<a||u>b{return Err(NurbsError::InvalidParameter);}
        if u==b{return Ok(self.knots.partition_point(|&x|x<b).saturating_sub(1).clamp(self.degree,self.count-1));}
        Ok(self.knots.partition_point(|&x|x<=u).saturating_sub(1).clamp(self.degree,self.count-1))
    }
    pub fn basis(&self,u:f64,derivative_order:usize)->Result<NurbsBasis,NurbsError>{
        if derivative_order>MAX_DEGREE{return Err(NurbsError::Limit);}
        let span=self.find_span(u)?;let p=self.degree;let first=span-p;let order=derivative_order.min(p);
        // Fixed small support table: degree q, derivative k, local index i.
        // At an exact interior knot use the right-hand span; at the active
        // domain end use the left-hand span of the preceding limit.
        const WIDTH:usize=MAX_DEGREE+2;
        let mut previous=[[0.0f64;WIDTH];MAX_DEGREE+1];previous[0][p]=1.0;
        let ratio=|a:f64,b:f64|if b==0.0{0.0}else{a/b};
        for q in 1..=p{
            let mut next=[[0.0f64;WIDTH];MAX_DEGREE+1];
            for i in p-q..=p{
                let j=first+i;
                let dl=self.knots[j+q]-self.knots[j];let dr=self.knots[j+q+1]-self.knots[j+1];
                next[0][i]=ratio(u-self.knots[j],dl)*previous[0][i]+ratio(self.knots[j+q+1]-u,dr)*previous[0][i+1];
                for k in 1..=order.min(q){
                    next[k][i]=ratio(q as f64,dl)*previous[k-1][i]-ratio(q as f64,dr)*previous[k-1][i+1];
                }
            }
            previous=next;
        }
        let derivatives=(0..=derivative_order).map(|k|previous[k][..=p].to_vec()).collect::<Vec<_>>();
        if derivatives.iter().flatten().any(|v|!v.is_finite()){return Err(NurbsError::NonFinite);}
        Ok(NurbsBasis{first_control:first,derivatives})
    }
}
fn validate_controls(points:&[NurbsControlPoint],n:usize)->Result<(),NurbsError>{
    if n==0||n>MAX_POINTS{return Err(NurbsError::Limit);}
    if points.len()!=n{return Err(NurbsError::InvalidControl);}
    for p in points{p.homogeneous()?;}Ok(())
}
fn homogeneous_derivatives(axis:&NurbsAxis,points:&[NurbsControlPoint],u:f64,order:usize)->Result<Vec<H>,NurbsError>{
    if points.len()!=axis.count{return Err(NurbsError::InvalidControl);}
    let b=axis.basis(u,order)?;let mut out=vec![[0.0;4];order+1];
    for (i,p) in points[b.first_control..b.first_control+axis.degree+1].iter().enumerate(){
        let h=p.homogeneous()?;
        for (k,dst) in out.iter_mut().enumerate(){for j in 0..4{dst[j]+=b.derivatives[k][i]*h[j];}}
    }
    if out.iter().flatten().any(|v|!v.is_finite()){return Err(NurbsError::NonFinite);}Ok(out)
}
fn binomial(n:usize,k:usize)->f64{if k>n{return 0.0;}let k=k.min(n-k);(0..k).fold(1.0,|c,i|c*(n-i)as f64/(i+1)as f64)}
fn rational_derivatives(h:&[H])->Result<Vec<P>,NurbsError>{
    if h.is_empty()||h.len()>MAX_DEGREE+1||h.iter().flatten().any(|v|!v.is_finite()){return Err(NurbsError::InvalidParameter);}
    let w=h[0][3];if w==0.0{return Err(NurbsError::SingularWeight);}
    let mut out:Vec<P>=Vec::with_capacity(h.len());
    for k in 0..h.len(){
        let mut v=[h[k][0],h[k][1],h[k][2]];
        for i in 1..=k{let s=binomial(k,i)*h[i][3];for j in 0..3{v[j]-=s*out[k-i][j];}}
        out.push(finite(v.map(|v|v/w))?);
    }Ok(out)
}
#[derive(Clone,Debug,PartialEq)]
pub struct NURBSCurve{axis:NurbsAxis,control_points:Vec<NurbsControlPoint>,knot_range:[usize;2]}
impl NURBSCurve{
    pub fn new(degree:usize,knots:Vec<f64>,control_points:Vec<Vector4>)->Result<Self,NurbsError>{
        let axis=NurbsAxis::new(degree,knots)?;if control_points.len()!=axis.count{return Err(NurbsError::InvalidControl);}
        Self::from_axis(axis,control_points.into_iter().map(Into::into).collect())
    }
    pub fn from_axis(axis:NurbsAxis,control_points:Vec<NurbsControlPoint>)->Result<Self,NurbsError>{
        validate_controls(&control_points,axis.count)?;
        let knot_range=[axis.degree,axis.count];Ok(Self{axis,control_points,knot_range})
    }
    /// Default normalized range is the active knot domain, even for
    /// unclamped knots. Explicit indices may use equivalent repeated endpoint
    /// knots (including the source's first/last indices for clamped knots),
    /// but their parameter values must lie within the active domain.
    pub fn with_knot_range(mut self,start:usize,end:usize)->Result<Self,NurbsError>{
        let [lo,hi]=self.axis.domain();
        if start>=end||end>=self.axis.knots.len()||self.axis.knots[start]<lo||self.axis.knots[end]>hi||self.axis.knots[start]>=self.axis.knots[end]{return Err(NurbsError::InvalidParameter);}
        self.knot_range=[start,end];Ok(self)
    }
    pub fn axis(&self)->&NurbsAxis{&self.axis}
    pub fn control_points(&self)->&[NurbsControlPoint]{&self.control_points}
    pub fn knot_range(&self)->[usize;2]{self.knot_range}
    fn parameter(&self,t:f64)->Result<(f64,f64),NurbsError>{
        if !(0.0..=1.0).contains(&t){return Err(NurbsError::InvalidParameter);}
        let [a,b]=self.knot_range.map(|i|self.axis.knots[i]);let range=b-a;
        Ok((if t==1.0{b}else{(a+range*t).clamp(a,b)},range))
    }
    pub fn derivatives_at_knot(&self,u:f64,order:usize)->Result<Vec<NurbsPoint>,NurbsError>{rational_derivatives(&homogeneous_derivatives(&self.axis,&self.control_points,u,order)?)}
    pub fn derivatives64(&self,t:f64,order:usize)->Result<Vec<NurbsPoint>,NurbsError>{
        let (u,range)=self.parameter(t)?;let mut d=self.derivatives_at_knot(u,order)?;
        for (k,v) in d.iter_mut().enumerate(){let scale=range.powi(k as i32);*v=finite(v.map(|x|x*scale))?;}Ok(d)
    }
    pub fn point64(&self,t:f64)->Result<NurbsPoint,NurbsError>{Ok(self.derivatives64(t,0)?[0])}
}
impl Curve for NURBSCurve{
    type Point=Vector3;
    fn get_point(&self,t:f32)->Result<Vector3,CurveError>{vec3(self.point64(f64::from(t)).map_err(curve_error)?).map_err(curve_error)}
    fn get_tangent(&self,t:f32)->Result<Vector3,CurveError>{let d=self.derivatives64(f64::from(t),1).map_err(curve_error)?;vec3(normalize(d[1]).map_err(curve_error)?).map_err(curve_error)}
}
/// Point and normalized-parameter partial derivatives of a rational tensor
/// product patch. D=2 is a surface; D=3 is a volume map.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct NurbsEvaluation<const D:usize>{pub point:[f64;3],pub partials:[[f64;3];D]}
fn tensor<const D:usize>(axes:&[NurbsAxis;D],points:&[NurbsControlPoint],t:[f64;D],normalized:bool,partials:bool)->Result<NurbsEvaluation<D>,NurbsError>{
    let mut basis=Vec::with_capacity(D);let mut scales=[0.0;D];
    let mut count=1usize;let mut local=1usize;
    for (i,axis) in axes.iter().enumerate(){let u=if normalized{axis.parameter(t[i])?}else{t[i]};basis.push(axis.basis(u,usize::from(partials))?);let[a,b]=axis.domain();scales[i]=if normalized{b-a}else{1.0};count=count.checked_mul(axis.count).filter(|&n|n<=MAX_POINTS).ok_or(NurbsError::Limit)?;local=local.checked_mul(axis.degree+1).ok_or(NurbsError::Limit)?;}
    if points.len()!=count{return Err(NurbsError::InvalidControl);}
    let mut h=[0.0f64;4];let mut partial=[[0.0f64;4];D];
    for mut code in 0..local{
        let mut tuple=[0usize;D];
        for i in (0..D).rev(){let stride=axes[i].degree+1;tuple[i]=code%stride;code/=stride;}
        let mut index=0;let mut values=[0.0;D];let mut deriv=[0.0;D];
        for i in 0..D{
            index=index*axes[i].count+basis[i].first_control+tuple[i];
            values[i]=basis[i].derivatives[0][tuple[i]];if partials{deriv[i]=basis[i].derivatives[1][tuple[i]]*scales[i];}
        }
        let p=points[index].homogeneous()?;let b=values.iter().product::<f64>();
        for k in 0..4{h[k]+=b*p[k];}
        if partials{for i in 0..D{let b=(0..D).map(|j|if j==i{deriv[j]}else{values[j]}).product::<f64>();for k in 0..4{partial[i][k]+=b*p[k];}}}
    }
    let h=finite(h)?;
    let w=h[3];if w==0.0{return Err(NurbsError::SingularWeight);}
    let point=finite([h[0]/w,h[1]/w,h[2]/w])?;
    let mut result=[[0.0;3];D];
    if partials{for i in 0..D{let d=finite(partial[i])?;result[i]=finite(std::array::from_fn(|j|(d[j]-point[j]*d[3])/w))?;}}
    Ok(NurbsEvaluation{point,partials:result})
}
#[derive(Clone,Debug,PartialEq)]
pub struct NURBSSurface{axes:[NurbsAxis;2],control_points:Vec<NurbsControlPoint>}
impl NURBSSurface{
    pub fn new(degree1:usize,degree2:usize,knots1:Vec<f64>,knots2:Vec<f64>,control_points:Vec<Vec<Vector4>>)->Result<Self,NurbsError>{
        let a=NurbsAxis::new(degree1,knots1)?;let b=NurbsAxis::new(degree2,knots2)?;
        if a.count.checked_mul(b.count).is_none_or(|n|n>MAX_POINTS){return Err(NurbsError::Limit);}
        if control_points.len()!=a.count||control_points.iter().any(|p|p.len()!=b.count){return Err(NurbsError::InvalidControl);}
        Self::from_axes([a,b],control_points.into_iter().flatten().map(Into::into).collect())
    }
    pub fn from_axes(axes:[NurbsAxis;2],control_points:Vec<NurbsControlPoint>)->Result<Self,NurbsError>{
        let n=axes[0].count.checked_mul(axes[1].count).ok_or(NurbsError::Limit)?;validate_controls(&control_points,n)?;Ok(Self{axes,control_points})
    }
    pub fn axes(&self)->&[NurbsAxis;2]{&self.axes}
    pub fn control_points(&self)->&[NurbsControlPoint]{&self.control_points}
    pub fn evaluate(&self,u:f64,v:f64)->Result<NurbsEvaluation<2>,NurbsError>{tensor(&self.axes,&self.control_points,[u,v],true,true)}
    pub fn evaluate_at_knots(&self,u:f64,v:f64)->Result<NurbsEvaluation<2>,NurbsError>{tensor(&self.axes,&self.control_points,[u,v],false,true)}
    pub fn get_point(&self,u:f64,v:f64)->Result<Vector3,NurbsError>{vec3(tensor(&self.axes,&self.control_points,[u,v],true,false)?.point)}
    pub fn point_at_knots(&self,u:f64,v:f64)->Result<NurbsPoint,NurbsError>{Ok(tensor(&self.axes,&self.control_points,[u,v],false,false)?.point)}
    /// Sample analytic tangents into a static authoring mesh. Degenerate
    /// parameter points (no well-defined surface normal) are explicit errors.
    pub fn to_geometry(&self,slices:usize,stacks:usize)->Result<BufferGeometry,NurbsError>{
        if slices==0||stacks==0{return Err(NurbsError::InvalidParameter);}
        let columns=slices.checked_add(1).ok_or(NurbsError::Limit)?;let rows=stacks.checked_add(1).ok_or(NurbsError::Limit)?;
        let count=columns.checked_mul(rows).filter(|&n|n<=MAX_POINTS).ok_or(NurbsError::Limit)?;
        let per_sample=(self.axes[0].degree+1)*(self.axes[1].degree+1);
        if count.checked_mul(per_sample).is_none_or(|n|n>32_000_000){return Err(NurbsError::Limit);}
        let mut g=BufferGeometry::new();g.positions.reserve(count);g.normals.reserve(count);g.uvs.reserve(count);
        for j in 0..rows{let v=j as f64/stacks as f64;for i in 0..columns{let u=i as f64/slices as f64;
            let p=self.evaluate(u,v)?;g.positions.push(vec3(p.point)?);
            let normal=normalize(cross(normalize(p.partials[0])?,normalize(p.partials[1])?))?;g.normals.push(vec3(normal)?);g.uvs.push(Vector2::new(u as f32,v as f32));
        }}
        for j in 0..stacks{for i in 0..slices{let a=(j*columns+i)as u32;let b=a+1;let c=a+columns as u32+1;let d=c-1;g.indices.extend([a,b,c,a,c,d]);}}
        g.validate()?;Ok(g)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct NURBSVolume{axes:[NurbsAxis;3],control_points:Vec<NurbsControlPoint>}
impl NURBSVolume{
    #[allow(clippy::too_many_arguments)]
    pub fn new(degree1:usize,degree2:usize,degree3:usize,knots1:Vec<f64>,knots2:Vec<f64>,knots3:Vec<f64>,control_points:Vec<Vec<Vec<Vector4>>>)->Result<Self,NurbsError>{
        let a=NurbsAxis::new(degree1,knots1)?;let b=NurbsAxis::new(degree2,knots2)?;let c=NurbsAxis::new(degree3,knots3)?;
        if a.count.checked_mul(b.count).and_then(|n|n.checked_mul(c.count)).is_none_or(|n|n>MAX_POINTS){return Err(NurbsError::Limit);}
        if control_points.len()!=a.count||control_points.iter().any(|p|p.len()!=b.count||p.iter().any(|q|q.len()!=c.count)){return Err(NurbsError::InvalidControl);}
        Self::from_axes([a,b,c],control_points.into_iter().flatten().flatten().map(Into::into).collect())
    }
    pub fn from_axes(axes:[NurbsAxis;3],control_points:Vec<NurbsControlPoint>)->Result<Self,NurbsError>{
        let n=axes.iter().try_fold(1usize,|n,a|n.checked_mul(a.count).ok_or(NurbsError::Limit))?;validate_controls(&control_points,n)?;Ok(Self{axes,control_points})
    }
    pub fn axes(&self)->&[NurbsAxis;3]{&self.axes}
    pub fn control_points(&self)->&[NurbsControlPoint]{&self.control_points}
    pub fn evaluate(&self,u:f64,v:f64,w:f64)->Result<NurbsEvaluation<3>,NurbsError>{tensor(&self.axes,&self.control_points,[u,v,w],true,true)}
    pub fn evaluate_at_knots(&self,u:f64,v:f64,w:f64)->Result<NurbsEvaluation<3>,NurbsError>{tensor(&self.axes,&self.control_points,[u,v,w],false,true)}
    pub fn get_point(&self,u:f64,v:f64,w:f64)->Result<Vector3,NurbsError>{vec3(tensor(&self.axes,&self.control_points,[u,v,w],true,false)?.point)}
    pub fn point_at_knots(&self,u:f64,v:f64,w:f64)->Result<NurbsPoint,NurbsError>{Ok(tensor(&self.axes,&self.control_points,[u,v,w],false,false)?.point)}
}
/// Source utility names with native validated axis/control ownership.
pub struct NURBSUtils;
impl NURBSUtils{
    pub fn find_span(axis:&NurbsAxis,u:f64)->Result<usize,NurbsError>{axis.find_span(u)}
    pub fn calc_basis_functions(axis:&NurbsAxis,u:f64)->Result<NurbsBasis,NurbsError>{axis.basis(u,0)}
    pub fn calc_basis_function_derivatives(axis:&NurbsAxis,u:f64,order:usize)->Result<NurbsBasis,NurbsError>{axis.basis(u,order)}
    pub fn calc_bspline_point(axis:&NurbsAxis,points:&[NurbsControlPoint],u:f64)->Result<NurbsHomogeneousPoint,NurbsError>{Ok(homogeneous_derivatives(axis,points,u,0)?[0])}
    pub fn calc_bspline_derivatives(axis:&NurbsAxis,points:&[NurbsControlPoint],u:f64,order:usize)->Result<Vec<NurbsHomogeneousPoint>,NurbsError>{homogeneous_derivatives(axis,points,u,order)}
    pub fn calc_k_over_i(k:usize,i:usize)->Result<f64,NurbsError>{if k>MAX_DEGREE||i>k{Err(NurbsError::InvalidParameter)}else{Ok(binomial(k,i))}}
    pub fn calc_rational_curve_derivatives(h:&[NurbsHomogeneousPoint])->Result<Vec<NurbsPoint>,NurbsError>{rational_derivatives(h)}
    pub fn calc_nurbs_derivatives(axis:&NurbsAxis,points:&[NurbsControlPoint],u:f64,order:usize)->Result<Vec<NurbsPoint>,NurbsError>{rational_derivatives(&homogeneous_derivatives(axis,points,u,order)?)}
    pub fn calc_surface_point(surface:&NURBSSurface,u:f64,v:f64)->Result<Vector3,NurbsError>{vec3(surface.point_at_knots(u,v)?)}
    pub fn calc_volume_point(volume:&NURBSVolume,u:f64,v:f64,w:f64)->Result<Vector3,NurbsError>{vec3(volume.point_at_knots(u,v,w)?)}
}
