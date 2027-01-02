//! Generic curve and path foundations following Three.js r188 extras/curves.
//! Parameter and arc-length evaluation are separate. Rust returns errors for
//! invalid inputs instead of propagating nonfinite control points.
use crate::{CatmullRomCurve3,GeometryError,Path,Shape,Vector2,Vector3};
use std::{error::Error,fmt,f32::consts::TAU};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum CurveError{InvalidParameter,Empty,TooLarge,Geometry(GeometryError)}
impl From<GeometryError> for CurveError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl fmt::Display for CurveError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"curve error: {self:?}")}}
impl Error for CurveError{}
pub trait CurvePoint:Copy+fmt::Debug+PartialEq{
    fn finite(self)->bool;
    fn distance(self,b:Self)->f32;
    fn interpolate(self,b:Self,t:f32)->Self;
    fn direction(self,to:Self)->Self;
}
impl CurvePoint for Vector2{
    fn finite(self)->bool{self.is_finite()}
    fn distance(self,b:Self)->f32{self.distance_to(b)}
    fn interpolate(self,b:Self,t:f32)->Self{self.lerp(b,t)}
    fn direction(self,to:Self)->Self{Vector2::new(to.x-self.x,to.y-self.y).normalized()}
}
impl CurvePoint for Vector3{
    fn finite(self)->bool{self.is_finite()}
    fn distance(self,b:Self)->f32{self.distance_to(b)}
    fn interpolate(self,b:Self,t:f32)->Self{self.lerp(b,t)}
    fn direction(self,to:Self)->Self{(to-self).normalized()}
}
fn parameter(t:f32)->Result<f32,CurveError>{if (0.0..=1.0).contains(&t){Ok(t)}else{Err(CurveError::InvalidParameter)}}
fn subdivisions(n:usize)->Result<(),CurveError>{if (1..=65_536).contains(&n){Ok(())}else{Err(CurveError::TooLarge)}}
pub trait Curve{
    type Point:CurvePoint;
    fn get_point(&self,t:f32)->Result<Self::Point,CurveError>;
    fn get_points(&self,divisions:usize)->Result<Vec<Self::Point>,CurveError>{
        subdivisions(divisions)?;(0..=divisions).map(|i|self.get_point(i as f32/divisions as f32)).collect()
    }
    fn arc_lengths(&self,divisions:usize)->Result<Vec<f32>,CurveError>{
        let points=self.get_points(divisions)?;let mut lengths=Vec::with_capacity(points.len());lengths.push(0.0);
        let mut total=0.0;for pair in points.windows(2){total+=f64::from(pair[0].distance(pair[1]));if !(total as f32).is_finite(){return Err(CurveError::InvalidParameter);}lengths.push(total as f32);}Ok(lengths)
    }
    /// Prepare a reusable arc-length table for this borrowed curve. Rebuild
    /// explicitly after interior-mutating custom curves; owned stock curves
    /// cannot be modified while the table borrows them.
    fn arc_length_table(&self,divisions:usize)->Result<ArcLengthTable<'_,Self>,CurveError> where Self:Sized {
        ArcLengthTable::new(self,divisions)
    }
    fn get_length(&self)->Result<f32,CurveError>{self.arc_lengths(200)?.last().copied().ok_or(CurveError::Empty)}
    fn get_u_to_t_mapping(&self,u:f32,divisions:usize)->Result<f32,CurveError>{
        parameter(u)?;let lengths=self.arc_lengths(divisions)?;let total=*lengths.last().ok_or(CurveError::Empty)?;
        if total<=0.0{return Ok(0.0);}if u==1.0{return Ok(1.0);}
        let target=u*total;let i=lengths.partition_point(|&l|l<=target).saturating_sub(1).min(divisions-1);
        let d=lengths[i+1]-lengths[i];let f=if d>0.0{(target-lengths[i])/d}else{0.0};Ok((i as f32+f)/divisions as f32)
    }
    fn get_point_at(&self,u:f32)->Result<Self::Point,CurveError>{self.get_point(self.get_u_to_t_mapping(u,200)?)}
    fn get_spaced_points(&self,divisions:usize)->Result<Vec<Self::Point>,CurveError>{
        subdivisions(divisions)?;let lengths=self.arc_lengths(200)?;let total=*lengths.last().ok_or(CurveError::Empty)?;
        let mut out=Vec::with_capacity(divisions+1);
        for j in 0..=divisions{
            let u=j as f32/divisions as f32;
            let t=if total<=0.0{0.0}else if j==divisions{1.0}else{let target=u*total;let i=lengths.partition_point(|&l|l<=target).saturating_sub(1).min(199);let d=lengths[i+1]-lengths[i];(i as f32+if d>0.0{(target-lengths[i])/d}else{0.0})/200.0};
            out.push(self.get_point(t)?);
        }Ok(out)
    }
    fn get_tangent_at(&self,u:f32)->Result<Self::Point,CurveError>{self.get_tangent(self.get_u_to_t_mapping(u,200)?)}
    fn get_tangent(&self,t:f32)->Result<Self::Point,CurveError>{
        parameter(t)?;let a=self.get_point((t-0.0001).max(0.0))?;let b=self.get_point((t+0.0001).min(1.0))?;Ok(a.direction(b))
    }
}
/// Explicit borrowed arc-length cache, instead of mutable implicit JS caches.
pub struct ArcLengthTable<'a,C:Curve+?Sized>{curve:&'a C,lengths:Vec<f32>}
impl<'a,C:Curve+?Sized> ArcLengthTable<'a,C>{
    pub fn new(curve:&'a C,divisions:usize)->Result<Self,CurveError>{
        subdivisions(divisions)?;
        let lengths=curve.arc_lengths(divisions)?;
        if lengths.len()!=divisions+1||lengths.first()!=Some(&0.0)||lengths.iter().any(|v|!v.is_finite()||*v<0.0)||lengths.windows(2).any(|p|p[0]>p[1]){return Err(CurveError::InvalidParameter);}
        Ok(Self{curve,lengths})
    }
    pub fn lengths(&self)->&[f32]{&self.lengths}
    pub fn length(&self)->f32{self.lengths[self.lengths.len()-1]}
    pub fn parameter_at_distance(&self,distance:f32)->Result<f32,CurveError>{
        let total=self.length();if !distance.is_finite()||distance<0.0||distance>total{return Err(CurveError::InvalidParameter);}
        if total==0.0{return Ok(0.0);}
        if distance==total{return Ok(1.0);}
        let divisions=self.lengths.len()-1;
        let i=self.lengths.partition_point(|&v|v<=distance).saturating_sub(1).min(divisions-1);
        let len=self.lengths[i+1]-self.lengths[i];let offset=if len>0.0{(distance-self.lengths[i])/len}else{0.0};
        Ok((i as f32+offset)/divisions as f32)
    }
    pub fn parameter_at(&self,u:f32)->Result<f32,CurveError>{parameter(u)?;self.parameter_at_distance(u*self.length())}
    pub fn point_at(&self,u:f32)->Result<C::Point,CurveError>{self.curve.get_point(self.parameter_at(u)?)}
    pub fn tangent_at(&self,u:f32)->Result<C::Point,CurveError>{self.curve.get_tangent(self.parameter_at(u)?)}
    pub fn spaced_points(&self,divisions:usize)->Result<Vec<C::Point>,CurveError>{
        subdivisions(divisions)?;(0..=divisions).map(|i|self.point_at(i as f32/divisions as f32)).collect()
    }
}
pub trait Curve2:Curve<Point=Vector2>{}
impl<T:Curve<Point=Vector2>+?Sized> Curve2 for T{}
pub trait Curve3:Curve<Point=Vector3>{}
impl<T:Curve<Point=Vector3>+?Sized> Curve3 for T{}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct LinearCurve<P:CurvePoint>{pub v0:P,pub v1:P}
impl<P:CurvePoint> LinearCurve<P>{pub const fn new(v0:P,v1:P)->Self{Self{v0,v1}}}
impl<P:CurvePoint> Curve for LinearCurve<P>{
    type Point=P;
    fn get_point(&self,t:f32)->Result<P,CurveError>{parameter(t)?;if !self.v0.finite()||!self.v1.finite(){return Err(CurveError::InvalidParameter);}Ok(self.v0.interpolate(self.v1,t))}
    fn get_length(&self)->Result<f32,CurveError>{let d=self.v0.distance(self.v1);if d.is_finite(){Ok(d)}else{Err(CurveError::InvalidParameter)}}
    fn get_point_at(&self,u:f32)->Result<P,CurveError>{self.get_point(u)}
    fn get_tangent(&self,t:f32)->Result<P,CurveError>{
        parameter(t)?;
        if !self.v0.finite()||!self.v1.finite(){return Err(CurveError::InvalidParameter);}
        Ok(self.v0.direction(self.v1))
    }
    fn get_tangent_at(&self,u:f32)->Result<P,CurveError>{self.get_tangent(u)}
}
pub type LineCurve=LinearCurve<Vector2>;
pub type LineCurve3=LinearCurve<Vector3>;

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct QuadraticCurve<P:CurvePoint>{pub v0:P,pub v1:P,pub v2:P}
impl<P:CurvePoint> QuadraticCurve<P>{pub const fn new(v0:P,v1:P,v2:P)->Self{Self{v0,v1,v2}}}
impl<P:CurvePoint> Curve for QuadraticCurve<P>{
    type Point=P;
    fn get_point(&self,t:f32)->Result<P,CurveError>{parameter(t)?;if ![self.v0,self.v1,self.v2].into_iter().all(|p|p.finite()){return Err(CurveError::InvalidParameter);}Ok(self.v0.interpolate(self.v1,t).interpolate(self.v1.interpolate(self.v2,t),t))}
    fn get_tangent(&self,t:f32)->Result<P,CurveError>{
        parameter(t)?;
        if ![self.v0,self.v1,self.v2].into_iter().all(CurvePoint::finite){return Err(CurveError::InvalidParameter);}
        // The secant of a quadratic is parallel to the derivative at its midpoint.
        let m=((t-0.0001).max(0.0)+(t+0.0001).min(1.0))*0.5;
        Ok(self.v0.interpolate(self.v1,m).direction(self.v1.interpolate(self.v2,m)))
    }
}
pub type QuadraticBezierCurve=QuadraticCurve<Vector2>;
pub type QuadraticBezierCurve3=QuadraticCurve<Vector3>;
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct CubicCurve<P:CurvePoint>{pub v0:P,pub v1:P,pub v2:P,pub v3:P}
impl<P:CurvePoint> CubicCurve<P>{pub const fn new(v0:P,v1:P,v2:P,v3:P)->Self{Self{v0,v1,v2,v3}}}
impl<P:CurvePoint> Curve for CubicCurve<P>{
    type Point=P;
    fn get_point(&self,t:f32)->Result<P,CurveError>{
        parameter(t)?;if ![self.v0,self.v1,self.v2,self.v3].into_iter().all(CurvePoint::finite){return Err(CurveError::InvalidParameter);}
        let a=self.v0.interpolate(self.v1,t);let b=self.v1.interpolate(self.v2,t);let c=self.v2.interpolate(self.v3,t);Ok(a.interpolate(b,t).interpolate(b.interpolate(c,t),t))
    }
    fn get_tangent(&self,t:f32)->Result<P,CurveError>{
        parameter(t)?;
        if ![self.v0,self.v1,self.v2,self.v3].into_iter().all(CurvePoint::finite){return Err(CurveError::InvalidParameter);}
        // Integrate the quadratic derivative over r188's clamped secant interval.
        // Simpson's rule is exact here and avoids subtracting nearby f32 positions.
        let a=(t-0.0001).max(0.0);
        let b=(t+0.0001).min(1.0);
        let mean=|p:P,q:P,r:P|{
            let at=|s|p.interpolate(q,s).interpolate(q.interpolate(r,s),s);
            at((a+b)*0.5).interpolate(at(a).interpolate(at(b),0.5),1.0/3.0)
        };
        Ok(mean(self.v0,self.v1,self.v2).direction(mean(self.v1,self.v2,self.v3)))
    }
}
pub type CubicBezierCurve=CubicCurve<Vector2>;
pub type CubicBezierCurve3=CubicCurve<Vector3>;

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct EllipseCurve{
    pub center:Vector2,pub x_radius:f32,pub y_radius:f32,pub start_angle:f32,pub end_angle:f32,pub clockwise:bool,pub rotation:f32,
}
impl EllipseCurve{
    #[allow(clippy::too_many_arguments)]
    pub fn new(x:f32,y:f32,x_radius:f32,y_radius:f32,start_angle:f32,end_angle:f32,clockwise:bool,rotation:f32)->Self{
        Self{center:Vector2::new(x,y),x_radius,y_radius,start_angle,end_angle,clockwise,rotation}
    }
}
impl Curve for EllipseCurve{
    type Point=Vector2;
    fn get_point(&self,t:f32)->Result<Vector2,CurveError>{
        parameter(t)?;if !self.center.is_finite()||![self.x_radius,self.y_radius,self.start_angle,self.end_angle,self.rotation].into_iter().all(f32::is_finite)||self.x_radius<0.0||self.y_radius<0.0{return Err(CurveError::InvalidParameter);}
        let raw=self.end_angle-self.start_angle;if !raw.is_finite(){return Err(CurveError::InvalidParameter);}
        let full=raw.abs()>=TAU-1e-6;let delta=if full{if self.clockwise{-TAU}else{TAU}}else if self.clockwise{-(-raw).rem_euclid(TAU)}else{raw.rem_euclid(TAU)};
        let angle=if full&&t==1.0{self.start_angle}else{self.start_angle+t*delta};
        let (s,c)=angle.sin_cos();let (sr,cr)=self.rotation.sin_cos();let x=self.x_radius*c;let y=self.y_radius*s;
        Ok(Vector2::new(self.center.x+x*cr-y*sr,self.center.y+x*sr+y*cr))
    }
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ArcCurve(pub EllipseCurve);
impl ArcCurve{pub fn new(x:f32,y:f32,radius:f32,start:f32,end:f32,clockwise:bool)->Self{Self(EllipseCurve::new(x,y,radius,radius,start,end,clockwise,0.0))}}
impl Curve for ArcCurve{type Point=Vector2;fn get_point(&self,t:f32)->Result<Vector2,CurveError>{self.0.get_point(t)}}

#[derive(Clone,Debug,PartialEq)]
pub struct SplineCurve{pub points:Vec<Vector2>}
impl SplineCurve{pub fn new(points:Vec<Vector2>)->Self{Self{points}}}
impl Curve for SplineCurve{
    type Point=Vector2;
    fn get_point(&self,t:f32)->Result<Vector2,CurveError>{
        parameter(t)?;let n=self.points.len();if n<2||n>4096||self.points.iter().any(|p|!p.is_finite()){return Err(CurveError::InvalidParameter);}
        if t==1.0{return Ok(self.points[n-1]);}
        let u=t*(n-1)as f32;let i=(u.floor()as usize).min(n-2);let t=u-i as f32;
        let a=self.points[i.saturating_sub(1)];let b=self.points[i];let c=self.points[i+1];let d=self.points[(i+2).min(n-1)];
        let component=|a:f32,b:f32,c:f32,d:f32|{
            let m0=(c-a)*0.5;let m1=(d-b)*0.5;let t2=t*t;let t3=t2*t;
            (2.0*t3-3.0*t2+1.0)*b+(t3-2.0*t2+t)*m0+(-2.0*t3+3.0*t2)*c+(t3-t2)*m1
        };
        Ok(Vector2::new(component(a.x,b.x,c.x,d.x),component(a.y,b.y,c.y,d.y)))
    }
}
impl Curve for CatmullRomCurve3 {
    type Point=Vector3;
    fn get_point(&self,t:f32)->Result<Vector3,CurveError>{Ok(CatmullRomCurve3::get_point(self,t)?)}
    fn get_tangent(&self,t:f32)->Result<Vector3,CurveError>{
        let t=f64::from(parameter(t)?);
        // Keep the two polynomial evaluations in double precision until after
        // subtraction, including when the secant straddles a control point.
        let a=catmull_sample(self,(t-0.0001).max(0.0))?;
        let b=catmull_sample(self,(t+0.0001).min(1.0))?;
        Ok(vector(unit(std::array::from_fn(|k|b[k]-a[k]))))
    }
}

fn catmull_sample(curve:&CatmullRomCurve3,t:f64)->Result<[f64;3],CurveError>{
    use crate::CatmullRomType::{CatmullRom,Chordal};
    let points=curve.points();
    let n=points.len();
    let p=t*if curve.closed{n}else{n-1} as f64;
    let i=(p as usize).min(if curve.closed{n}else{n-2});
    let w=p-i as f64;
    let at=|i:usize|points[i%n].to_array().map(f64::from);
    let (b,c)=(at(i),at(i+1));
    let a=if curve.closed||i>0{at(i+n-1)}else{std::array::from_fn(|k|2.0*b[k]-c[k])};
    let d=if curve.closed||i+2<n{at(i+2)}else{std::array::from_fn(|k|2.0*c[k]-b[k])};
    let dt=|x:[f64;3],y:[f64;3]|{
        let v=std::array::from_fn(|k|x[k]-y[k]);
        let len=dot(v,v).sqrt();
        if curve.curve_type==Chordal{len}else{len.sqrt()}
    };
    let (mut t0,mut t1,mut t2)=(dt(a,b),dt(b,c),dt(c,d));
    if t1<1e-4{t1=1.0;}
    if t0<1e-4{t0=t1;}
    if t2<1e-4{t2=t1;}
    if curve.curve_type==CatmullRom&&(!curve.tension.is_finite()||curve.tension<0.0){return Err(CurveError::InvalidParameter);}
    Ok(std::array::from_fn(|k|{
        let (a,b,c,d)=(a[k],b[k],c[k],d[k]);
        let (u,v)=if curve.curve_type==CatmullRom{
            let tension=f64::from(curve.tension);
            (tension*(c-a),tension*(d-b))
        }else{
            (((b-a)/t0-(c-a)/(t0+t1)+(c-b)/t1)*t1,
             ((c-b)/t1-(d-b)/(t1+t2)+(d-c)/t2)*t1)
        };
        b+u*w+(-3.0*b+3.0*c-2.0*u-v)*(w*w)+(2.0*b-2.0*c+u+v)*(w*w*w)
    }))
}

/// Owned heterogeneous connected curves, measured by approximate arc length.
pub struct CurvePath<P:CurvePoint>{pub curves:Vec<Box<dyn Curve<Point=P>+Send+Sync>>,pub auto_close:bool}
impl<P:CurvePoint> Default for CurvePath<P>{fn default()->Self{Self{curves:Vec::new(),auto_close:false}}}
impl<P:CurvePoint+'static> CurvePath<P>{
    pub fn new()->Self{Self::default()}
    pub fn add(&mut self,curve:impl Curve<Point=P>+Send+Sync+'static)->Result<&mut Self,CurveError>{
        if self.curves.len()>=4096{return Err(CurveError::TooLarge);}self.curves.push(Box::new(curve));Ok(self)
    }
    pub fn close_path(&mut self)->Result<&mut Self,CurveError> where P:Send+Sync{
        let a=self.curves.first().ok_or(CurveError::Empty)?.get_point(0.0)?;
        let b=self.curves.last().ok_or(CurveError::Empty)?.get_point(1.0)?;
        if a!=b{self.add(LinearCurve::new(b,a))?;}Ok(self)
    }
    pub fn curve_lengths(&self)->Result<Vec<f32>,CurveError>{
        if self.curves.len()>4096{return Err(CurveError::TooLarge);}
        let mut out=Vec::with_capacity(self.curves.len());let mut sum=0.0;
        for curve in &self.curves{sum+=curve.get_length()?;if !sum.is_finite(){return Err(CurveError::InvalidParameter);}out.push(sum);}Ok(out)
    }
}
impl<P:CurvePoint+'static> Curve for CurvePath<P>{
    type Point=P;
    fn get_point(&self,t:f32)->Result<P,CurveError>{
        parameter(t)?;let lengths=self.curve_lengths()?;let total=*lengths.last().ok_or(CurveError::Empty)?;
        if total<=0.0{return self.curves[0].get_point(0.0);}
        let d=t*total;let i=lengths.partition_point(|&v|v<d).min(lengths.len()-1);
        let start=if i==0{0.0}else{lengths[i-1]};let len=lengths[i]-start;
        self.curves[i].get_point_at(if len>0.0{((d-start)/len).clamp(0.0,1.0)}else{0.0})
    }
    fn get_length(&self)->Result<f32,CurveError>{self.curve_lengths()?.last().copied().ok_or(CurveError::Empty)}
    fn get_point_at(&self,u:f32)->Result<P,CurveError>{self.get_point(u)}
    fn get_tangent_at(&self,u:f32)->Result<P,CurveError>{self.get_tangent(u)}
    fn get_points(&self,divisions:usize)->Result<Vec<P>,CurveError>{
        subdivisions(divisions)?;
        let lengths=self.curve_lengths()?;
        let total=*lengths.last().ok_or(CurveError::Empty)?;
        let mut out=Vec::with_capacity(divisions+1);
        for j in 0..=divisions{
            if total<=0.0{out.push(self.curves[0].get_point(0.0)?);continue;}
            let d=total*j as f32/divisions as f32;
            let i=lengths.partition_point(|&v|v<d).min(lengths.len()-1);
            let start=if i==0{0.0}else{lengths[i-1]};let len=lengths[i]-start;
            out.push(self.curves[i].get_point_at(if len>0.0{((d-start)/len).clamp(0.0,1.0)}else{0.0})?);
        }
        if self.auto_close&&out.first()!=out.last(){if let Some(&first)=out.first(){out.push(first);}}
        Ok(out)
    }
    fn get_spaced_points(&self,divisions:usize)->Result<Vec<P>,CurveError>{self.get_points(divisions)}
}
pub type CurvePath2=CurvePath<Vector2>;
pub type CurvePath3=CurvePath<Vector3>;

/// Multiple contour paths used to create Shapes. The caller chooses whether
/// solid contours are CCW, because authoring coordinate conventions differ.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct ShapePath{pub sub_paths:Vec<Path>}
impl ShapePath{
    pub fn new()->Self{Self::default()}
    pub fn move_to(&mut self,x:f32,y:f32)->&mut Self{let mut p=Path::new();p.move_to(x,y);self.sub_paths.push(p);self}
    pub fn line_to(&mut self,x:f32,y:f32)->Result<&mut Self,CurveError>{self.sub_paths.last_mut().ok_or(CurveError::Empty)?.line_to(x,y);Ok(self)}
    pub fn quadratic_curve_to(&mut self,cx:f32,cy:f32,x:f32,y:f32)->Result<&mut Self,CurveError>{self.sub_paths.last_mut().ok_or(CurveError::Empty)?.quadratic_curve_to(cx,cy,x,y);Ok(self)}
    pub fn bezier_curve_to(&mut self,a:f32,b:f32,c:f32,d:f32,x:f32,y:f32)->Result<&mut Self,CurveError>{self.sub_paths.last_mut().ok_or(CurveError::Empty)?.bezier_curve_to(a,b,c,d,x,y);Ok(self)}
    #[doc(alias = "splineThru")]
    pub fn spline_thru(&mut self,points:&[Vector2])->Result<&mut Self,CurveError>{
        self.sub_paths.last_mut().ok_or(CurveError::Empty)?.spline_thru(points)?;Ok(self)
    }
    /// Source-level winding/containment classification. Self-intersecting
    /// contours are subsequently rejected by the shape/extrusion triangulator.
    pub fn to_shapes(&self,solids_ccw:bool)->Result<Vec<Shape>,CurveError>{
        if self.sub_paths.len()>256{return Err(CurveError::TooLarge);}
        fn area(p:&[Vector2])->f64{p.iter().enumerate().map(|(i,a)|{let b=p[(i+1)%p.len()];f64::from(a.x)*f64::from(b.y)-f64::from(a.y)*f64::from(b.x)}).sum()}
        fn inside(p:Vector2,poly:&[Vector2])->bool{let mut yes=false;for(i,&a)in poly.iter().enumerate(){let b=poly[(i+1)%poly.len()];if (a.y>p.y)!=(b.y>p.y)&&f64::from(p.x)<f64::from(a.x)+(f64::from(b.x)-f64::from(a.x))*(f64::from(p.y)-f64::from(a.y))/(f64::from(b.y)-f64::from(a.y)){yes = !yes;}}yes}
        let mut solids=Vec::new();let mut holes=Vec::new();
        for path in &self.sub_paths{
            let points=path.get_points(12)?;if points.len()<3{return Err(CurveError::InvalidParameter);}
            let a=area(&points);if a==0.0||!a.is_finite(){return Err(CurveError::InvalidParameter);}
            if (a>0.0)==solids_ccw{solids.push((Shape{contour:path.clone(),holes:Vec::new()},points,a.abs()));}else{holes.push((path.clone(),points[0]));}
        }
        for (hole,p) in holes{
            let i=solids.iter().enumerate().filter(|(_,(_,points,_))|inside(p,points)).min_by(|(_,a),(_,b)|a.2.total_cmp(&b.2)).map(|(i,_)|i).ok_or(CurveError::InvalidParameter)?;
            solids[i].0.holes.push(hole);
        }
        Ok(solids.into_iter().map(|(s,_,_)|s).collect())
    }
}

#[derive(Clone,Debug,PartialEq)]
pub struct FrenetFrames{pub tangents:Vec<Vector3>,pub normals:Vec<Vector3>,pub binormals:Vec<Vector3>}
pub trait Curve3Ext:Curve3{
    /// Arc-length tangent samples and transported orthonormal frames. Closed
    /// curves distribute end-to-start normal twist across the sampled path.
    fn compute_frenet_frames(&self,segments:usize,closed:bool)->Result<FrenetFrames,CurveError>{
        let min=if closed{3}else{1};if !(min..=4096).contains(&segments){return Err(CurveError::InvalidParameter);}
        let tangents=(0..=segments).map(|i|self.get_tangent_at(i as f32/segments as f32))
            .collect::<Result<Vec<_>,_>>()?;
        transport_frames(tangents,closed)
    }
}
impl<T:Curve3+?Sized> Curve3Ext for T{}

pub(crate) fn frenet_frames_from_points(points:&[Vector3],closed:bool)->Result<FrenetFrames,CurveError>{
        let segments=points.len().checked_sub(1).ok_or(CurveError::InvalidParameter)?;
        let min=if closed{3}else{1};
        if !(min..=4096).contains(&segments)||points.iter().any(|p|!p.is_finite()){return Err(CurveError::InvalidParameter);}
        let mut tangents=Vec::with_capacity(segments+1);
        for i in 0..=segments{let (a,b)=if closed&&i==0||closed&&i==segments{(points[segments-1],points[1])}else{(points[i.saturating_sub(1)],points[(i+1).min(segments)])};let t=(b-a).normalized();if t==Vector3::ZERO{return Err(CurveError::InvalidParameter);}tangents.push(t);}
        if closed&&points[0].distance_to(points[segments])>1e-5{return Err(CurveError::InvalidParameter);}
        transport_frames(tangents,closed)
}

// Use the same precision as JS for small cross products and accumulated rotations.
pub(crate) fn vector(v:[f64;3])->Vector3{Vector3::new(v[0] as f32,v[1] as f32,v[2] as f32)}
fn dot(a:[f64;3],b:[f64;3])->f64{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
pub(crate) fn cross(a:[f64;3],b:[f64;3])->[f64;3]{
    [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
}
pub(crate) fn unit(v:[f64;3])->[f64;3]{
    let len=dot(v,v).sqrt();
    if len==0.0{v}else{v.map(|x|x/len)}
}
fn rotate(v:[f64;3],axis:[f64;3],angle:f64)->[f64;3]{
    let (s,c)=angle.sin_cos();
    let perp=cross(axis,v);
    let along=dot(axis,v)*(1.0-c);
    std::array::from_fn(|k|v[k]*c+perp[k]*s+axis[k]*along)
}
fn transport_frames(tangents:Vec<Vector3>,closed:bool)->Result<FrenetFrames,CurveError>{
    if tangents.iter().any(|t|!t.is_finite()||*t==Vector3::ZERO){return Err(CurveError::InvalidParameter);}
    let segments=tangents.len()-1;
    let tangent=|i:usize|unit(tangents[i].to_array().map(f64::from));
    let first=tangent(0);
    let [x,y,z]=first.map(f64::abs);
    // r188 tests X, Y, Z with <=, so ties select the last axis.
    let axis=if z<=x&&z<=y{[0.,0.,1.]}else if y<=x{[0.,1.,0.]}else{[1.,0.,0.]};
    let mut normals=Vec::with_capacity(segments+1);
    let mut n=cross(first,unit(cross(first,axis)));
    normals.push(n);
    let mut prev=first;
    for i in 1..=segments{
        let next=tangent(i);
        let axis=cross(prev,next);
        if dot(axis,axis).sqrt()>f64::EPSILON{
            n=rotate(n,unit(axis),dot(prev,next).clamp(-1.0,1.0).acos());
        }
        normals.push(n);
        prev=next;
    }
    if closed{
        let mut step=dot(normals[0],n).clamp(-1.0,1.0).acos()/segments as f64;
        if dot(first,cross(normals[0],n))>0.0{step= -step;}
        for (i,n) in normals.iter_mut().enumerate().skip(1){
            *n=rotate(*n,tangent(i),step*i as f64);
        }
    }
    let binormals=normals.iter().enumerate().map(|(i,&n)|vector(cross(tangent(i),n))).collect();
    Ok(FrenetFrames{tangents,normals:normals.into_iter().map(vector).collect(),binormals})
}
impl ShapePath{
    pub fn to_shapes_with_options(&self,solids_ccw:bool,no_holes:bool)->Result<Vec<Shape>,CurveError>{
        if no_holes{if self.sub_paths.len()>256{return Err(CurveError::TooLarge);}return Ok(self.sub_paths.iter().cloned().map(|contour|Shape{contour,holes:Vec::new()}).collect());}
        self.to_shapes(solids_ccw)
    }
}
