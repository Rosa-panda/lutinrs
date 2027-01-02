//! Static authored 2D curve records, from Three.js r188 Curve.toJSON,
//! CurvePath and concrete extras/curves files. Independent of local
//! Curve/Path/Shape geometry and numeric parity work.
use crate::{json::{self,Json},ArcCurve,CubicBezierCurve,Curve,CurveError,CurvePath2,EllipseCurve,LineCurve,QuadraticBezierCurve,SplineCurve,ThreeJsonError as E,Vector2};

const MAX_BYTES:usize=4*1024*1024;
const MAX_CURVES:usize=256;
const MAX_POINTS:usize=65_536;
const MAX_SPLINE_POINTS:usize=4096;
const META:&str=r#""metadata":{"version":4.7,"type":"Curve","generator":"Curve.toJSON"},"arcLengthDivisions":200"#;
fn required<'a>(j:&'a Json,key:&str)->Result<&'a Json,E>{j.get(key).ok_or(E::Invalid)}
fn string<'a>(j:&'a Json,key:&str)->Result<&'a str,E>{required(j,key)?.string().map_err(|_|E::Invalid)}
fn number(j:&Json)->Result<f32,E>{
    let n=j.number().map_err(|_|E::Invalid)? as f32;
    if n.is_finite(){Ok(n)}else{Err(E::Invalid)}
}
fn scalar(n:f32)->Result<String,E>{if n.is_finite(){Ok(format!("{:e}",f64::from(n)))}else{Err(E::Invalid)}}
fn point(j:&Json)->Result<Vector2,E>{
    let a=j.array().map_err(|_|E::Invalid)?;
    let [x,y]=a else{return Err(E::Invalid);};
    Ok(Vector2::new(number(x)?,number(y)?))
}
fn p(v:Vector2)->Result<String,E>{Ok(format!("[{},{}]",scalar(v.x)?,scalar(v.y)?))}
fn record(kind:&str,body:&str)->String{format!("{{{META},\"type\":\"{kind}\"{body}}}")}
fn check_divisions(j:&Json)->Result<(),E>{
    if let Some(v)=j.get("arcLengthDivisions"){
        if v.uint().map_err(|_|E::Invalid)?!=200{return Err(E::UnsupportedFeature("native 2D curve arcLengthDivisions"));}
    }
    Ok(())
}
fn parse(bytes:&[u8])->Result<Json,E>{
    if bytes.len()>MAX_BYTES{return Err(E::TooLarge);}
    json::parse(bytes).map_err(|_|E::Invalid)
}
fn ellipse_fields(c:&EllipseCurve)->Result<String,E>{
    if c.x_radius<0.0||c.y_radius<0.0{return Err(E::Invalid);}
    Ok(format!(
        ",\"aX\":{},\"aY\":{},\"xRadius\":{},\"yRadius\":{},\"aStartAngle\":{},\"aEndAngle\":{},\"aClockwise\":{},\"aRotation\":{}",
        scalar(c.center.x)?,scalar(c.center.y)?,scalar(c.x_radius)?,scalar(c.y_radius)?,scalar(c.start_angle)?,scalar(c.end_angle)?,c.clockwise,scalar(c.rotation)?
    ))
}
fn read_ellipse(j:&Json)->Result<EllipseCurve,E>{
    let n=|k|number(required(j,k)?);
    let x_radius=n("xRadius")?;let y_radius=n("yRadius")?;
    if x_radius<0.0||y_radius<0.0{return Err(E::Invalid);}
    Ok(EllipseCurve::new(n("aX")?,n("aY")?,x_radius,y_radius,n("aStartAngle")?,n("aEndAngle")?,
        required(j,"aClockwise")?.boolean().map_err(|_|E::Invalid)?,n("aRotation")?))
}
/// Explicit native record for the six ordinary r188 2D concrete curves.
/// Arbitrary user Curve implementations have no implicit JSON schema.
#[derive(Clone,Debug,PartialEq)]
pub enum CurveRecord2{
    Line(LineCurve),
    Quadratic(QuadraticBezierCurve),
    Cubic(CubicBezierCurve),
    Ellipse(EllipseCurve),
    Arc(ArcCurve),
    Spline(SplineCurve),
}
impl Curve for CurveRecord2{
    type Point=Vector2;
    fn get_point(&self,t:f32)->Result<Vector2,CurveError>{
        match self{
            Self::Line(v)=>v.get_point(t),Self::Quadratic(v)=>v.get_point(t),
            Self::Cubic(v)=>v.get_point(t),Self::Ellipse(v)=>v.get_point(t),
            Self::Arc(v)=>v.get_point(t),Self::Spline(v)=>v.get_point(t),
        }
    }
    fn get_length(&self)->Result<f32,CurveError>{
        match self{
            Self::Line(v)=>v.get_length(),Self::Quadratic(v)=>v.get_length(),
            Self::Cubic(v)=>v.get_length(),Self::Ellipse(v)=>v.get_length(),
            Self::Arc(v)=>v.get_length(),Self::Spline(v)=>v.get_length(),
        }
    }
    fn get_tangent(&self,t:f32)->Result<Vector2,CurveError>{
        match self{
            Self::Line(v)=>v.get_tangent(t),Self::Quadratic(v)=>v.get_tangent(t),
            Self::Cubic(v)=>v.get_tangent(t),Self::Ellipse(v)=>v.get_tangent(t),
            Self::Arc(v)=>v.get_tangent(t),Self::Spline(v)=>v.get_tangent(t),
        }
    }
}
impl CurveRecord2{
    fn control_count(&self)->usize{
        match self{Self::Line(_)=>2,Self::Quadratic(_)=>3,Self::Cubic(_)=>4,Self::Ellipse(_)|Self::Arc(_)=>1,Self::Spline(v)=>v.points.len()}
    }
    pub fn to_three_json(&self)->Result<String,E>{
        let out=match self{
            Self::Line(c)=>record("LineCurve",&format!(",\"v1\":{},\"v2\":{}",p(c.v0)?,p(c.v1)?)),
            Self::Quadratic(c)=>record("QuadraticBezierCurve",&format!(",\"v0\":{},\"v1\":{},\"v2\":{}",p(c.v0)?,p(c.v1)?,p(c.v2)?)),
            Self::Cubic(c)=>record("CubicBezierCurve",&format!(",\"v0\":{},\"v1\":{},\"v2\":{},\"v3\":{}",p(c.v0)?,p(c.v1)?,p(c.v2)?,p(c.v3)?)),
            Self::Ellipse(c)=>record("EllipseCurve",&ellipse_fields(c)?),
            Self::Arc(c)=>record("ArcCurve",&ellipse_fields(&c.0)?),
            Self::Spline(c)=>{
                if c.points.len()>MAX_SPLINE_POINTS{return Err(E::TooLarge);}
                if c.points.len()<2{return Err(E::Invalid);}
                let points=c.points.iter().copied().map(p).collect::<Result<Vec<_>,_>>()?;
                record("SplineCurve",&format!(",\"points\":[{}]",points.join(",")))
            }
        };
        if out.len()>MAX_BYTES{return Err(E::TooLarge);}
        Ok(out)
    }
    pub fn from_three_json(bytes:&[u8])->Result<Self,E>{
        Self::from_three_json_value(&parse(bytes)?)
    }
    fn from_three_json_value(j:&Json)->Result<Self,E>{
        check_divisions(j)?;
        let v=|key|point(required(j,key)?);
        match string(j,"type")?{
            "LineCurve"=>Ok(Self::Line(LineCurve::new(v("v1")?,v("v2")?))),
            "QuadraticBezierCurve"=>Ok(Self::Quadratic(QuadraticBezierCurve::new(v("v0")?,v("v1")?,v("v2")?))),
            "CubicBezierCurve"=>Ok(Self::Cubic(CubicBezierCurve::new(v("v0")?,v("v1")?,v("v2")?,v("v3")?))),
            "EllipseCurve"=>Ok(Self::Ellipse(read_ellipse(j)?)),
            // Arc inherits EllipseCurve.fromJSON; preserve all ellipse fields
            // even if an authored arc record was mutated to different radii.
            "ArcCurve"=>Ok(Self::Arc(ArcCurve(read_ellipse(j)?))),
            "SplineCurve"=>{
                let points=required(j,"points")?.array().map_err(|_|E::Invalid)?;
                if points.len()>MAX_SPLINE_POINTS{return Err(E::TooLarge);}
                if points.len()<2{return Err(E::Invalid);}
                Ok(Self::Spline(SplineCurve::new(points.iter().map(point).collect::<Result<Vec<_>,_>>()?)))
            }
            _=>Err(E::UnsupportedFeature("known standalone 2D curve record")),
        }
    }
}
/// Flat sequence of known concrete 2D curves, plus the r188 autoClose flag.
/// Distinct from Path command records and arbitrary dynamically typed curves.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct CurvePathRecord2{
    pub curves:Vec<CurveRecord2>,
    pub auto_close:bool,
}
impl CurvePathRecord2{
    fn validate(&self)->Result<(),E>{
        if self.curves.len()>MAX_CURVES{return Err(E::TooLarge);}
        self.curves.iter().try_fold(0usize,|n,c|n.checked_add(c.control_count()).filter(|&v|v<=MAX_POINTS).ok_or(E::TooLarge))?;
        Ok(())
    }
    pub fn to_three_json(&self)->Result<String,E>{
        self.validate()?;
        let parts=self.curves.iter().map(CurveRecord2::to_three_json).collect::<Result<Vec<_>,_>>()?;
        let out=record("CurvePath",&format!(",\"autoClose\":{},\"curves\":[{}]",self.auto_close,parts.join(",")));
        if out.len()>MAX_BYTES{return Err(E::TooLarge);}
        Ok(out)
    }
    pub fn from_three_json(bytes:&[u8])->Result<Self,E>{
        let j=parse(bytes)?;
        check_divisions(&j)?;
        if string(&j,"type")?!="CurvePath"{return Err(E::Invalid);}
        let items=required(&j,"curves")?.array().map_err(|_|E::Invalid)?;
        if items.len()>MAX_CURVES{return Err(E::TooLarge);}
        let auto_close=required(&j,"autoClose")?.boolean().map_err(|_|E::Invalid)?;
        let curves=items.iter().map(CurveRecord2::from_three_json_value).collect::<Result<Vec<_>,_>>()?;
        let out=Self{curves,auto_close};out.validate()?;Ok(out)
    }
    pub fn to_curve_path(&self)->Result<CurvePath2,E>{
        self.validate()?;
        let mut out=CurvePath2::new();
        for c in &self.curves{out.add(c.clone()).map_err(|_|E::Invalid)?;}
        out.auto_close=self.auto_close;Ok(out)
    }
}
