//! Bounded ordinary r188 authored 3D curve records. The explicit Rust enum
//! avoids runtime type-name reflection on arbitrary user-supplied Curve objects.
//! References pinned src/extras/curves/{LineCurve3,QuadraticBezierCurve3,
//! CubicBezierCurve3,CatmullRomCurve3}.js and extras/core/CurvePath.js.
use crate::{json::{self,Json},CatmullRomCurve3,CatmullRomType,CubicBezierCurve3,Curve,CurveError,CurvePath3,LineCurve3,QuadraticBezierCurve3,ThreeJsonError as E,Vector3,NURBSCurve,NurbsAxis,NurbsControlPoint};
use std::fmt::Write as _;
const MAX_BYTES:usize=4*1024*1024;
const MAX_CURVES:usize=256;
const MAX_POINTS:usize=65_536;
const META:&str=r#""metadata":{"version":4.7,"type":"Curve","generator":"Curve.toJSON"},"arcLengthDivisions":200"#;
fn required<'a>(j:&'a Json,k:&str)->Result<&'a Json,E>{j.get(k).ok_or(E::Invalid)}
fn string<'a>(j:&'a Json,k:&str)->Result<&'a str,E>{required(j,k)?.string().map_err(|_|E::Invalid)}
fn number(j:&Json)->Result<f32,E>{let n=j.number().map_err(|_|E::Invalid)? as f32;if n.is_finite(){Ok(n)}else{Err(E::Invalid)}}
fn point(j:&Json)->Result<Vector3,E>{let a=j.array().map_err(|_|E::Invalid)?;if a.len()!=3{return Err(E::Invalid);}Ok(Vector3::new(number(&a[0])?,number(&a[1])?,number(&a[2])?))}
fn p(v:Vector3)->Result<String,E>{if !v.is_finite(){return Err(E::Invalid);}Ok(format!("[{},{},{}]",v.x,v.y,v.z))}
fn record(kind:&str,body:&str)->String{format!("{{{META},\"type\":\"{kind}\"{body}}}")}
fn check_divisions(j:&Json)->Result<(),E>{if let Some(v)=j.get("arcLengthDivisions"){if v.uint().map_err(|_|E::Invalid)?!=200{return Err(E::UnsupportedFeature("native 3D curve arcLengthDivisions"));}}Ok(())}
fn parse(bytes:&[u8])->Result<Json,E>{if bytes.len()>MAX_BYTES{return Err(E::TooLarge);}json::parse(bytes).map_err(|_|E::Invalid)}
#[derive(Clone,Debug,PartialEq)]
pub enum CurveRecord3{
    Line(LineCurve3),Quadratic(QuadraticBezierCurve3),Cubic(CubicBezierCurve3),CatmullRom(CatmullRomCurve3),Nurbs(NURBSCurve),
}
impl Curve for CurveRecord3{
    type Point=Vector3;
    fn get_point(&self,t:f32)->Result<Vector3,CurveError>{
        match self{Self::Line(v)=>Curve::get_point(v,t),Self::Quadratic(v)=>Curve::get_point(v,t),Self::Cubic(v)=>Curve::get_point(v,t),Self::CatmullRom(v)=>Curve::get_point(v,t),Self::Nurbs(v)=>Curve::get_point(v,t)}
    }
    fn get_length(&self)->Result<f32,CurveError>{match self{Self::Line(v)=>v.get_length(),Self::Quadratic(v)=>v.get_length(),Self::Cubic(v)=>v.get_length(),Self::CatmullRom(v)=>v.get_length(),Self::Nurbs(v)=>v.get_length()}}
    fn get_tangent(&self,t:f32)->Result<Vector3,CurveError>{
        if let Self::Nurbs(v)=self{return Curve::get_tangent(v,t);}
        if !(0.0..=1.0).contains(&t){return Err(CurveError::InvalidParameter);}
        let a=self.get_point((t-0.0001).max(0.0))?;let b=self.get_point((t+0.0001).min(1.0))?;Ok((b-a).normalized())
    }
}
impl CurveRecord3{
    fn control_count(&self)->usize{match self{Self::Line(_)=>2,Self::Quadratic(_)=>3,Self::Cubic(_)=>4,Self::CatmullRom(c)=>c.points().len(),Self::Nurbs(c)=>c.control_points().len()}}
    pub fn to_three_json(&self)->Result<String,E>{
        Ok(match self{
            Self::Line(c)=>record("LineCurve3",&format!(",\"v1\":{},\"v2\":{}",p(c.v0)?,p(c.v1)?)),
            Self::Quadratic(c)=>record("QuadraticBezierCurve3",&format!(",\"v0\":{},\"v1\":{},\"v2\":{}",p(c.v0)?,p(c.v1)?,p(c.v2)?)),
            Self::Cubic(c)=>record("CubicBezierCurve3",&format!(",\"v0\":{},\"v1\":{},\"v2\":{},\"v3\":{}",p(c.v0)?,p(c.v1)?,p(c.v2)?,p(c.v3)?)),
            Self::Nurbs(c)=>c.to_three_json()?,
            Self::CatmullRom(c)=>{
                if !c.tension.is_finite()||c.tension<0.0{return Err(E::Invalid);}
                let points=c.points().iter().copied().map(p).collect::<Result<Vec<_>,_>>()?;
                let kind=match c.curve_type{CatmullRomType::Centripetal=>"centripetal",CatmullRomType::Chordal=>"chordal",CatmullRomType::CatmullRom=>"catmullrom"};
                record("CatmullRomCurve3",&format!(",\"points\":[{}],\"closed\":{},\"curveType\":\"{}\",\"tension\":{}",points.join(","),c.closed,kind,c.tension))
            }
        })
    }
    pub fn from_three_json(bytes:&[u8])->Result<Self,E>{let j=parse(bytes)?;Self::from_three_json_value(&j)}
    pub(crate) fn from_three_json_value(j:&Json)->Result<Self,E>{
        check_divisions(j)?;let v=|key|point(required(j,key)?);
        match string(j,"type")?{
            "LineCurve3"=>Ok(Self::Line(LineCurve3::new(v("v1")?,v("v2")?))),
            "QuadraticBezierCurve3"=>Ok(Self::Quadratic(QuadraticBezierCurve3::new(v("v0")?,v("v1")?,v("v2")?))),
            "CubicBezierCurve3"=>Ok(Self::Cubic(CubicBezierCurve3::new(v("v0")?,v("v1")?,v("v2")?,v("v3")?))),
            "NURBSCurve"=>Ok(Self::Nurbs(NURBSCurve::from_three_json_value(j)?)),
            "CatmullRomCurve3"=>{
                let a=required(j,"points")?.array().map_err(|_|E::Invalid)?;
                if a.len()>4096{return Err(E::TooLarge);}let points=a.iter().map(point).collect::<Result<Vec<_>,_>>()?;
                let closed=required(j,"closed")?.boolean().map_err(|_|E::Invalid)?;
                let ty=match string(j,"curveType")?{"centripetal"=>CatmullRomType::Centripetal,"chordal"=>CatmullRomType::Chordal,"catmullrom"=>CatmullRomType::CatmullRom,_=>return Err(E::UnsupportedFeature("CatmullRom curve type"))};
                let tension=number(required(j,"tension")?)?;Ok(Self::CatmullRom(CatmullRomCurve3::try_with_type(points,closed,ty,tension)?))
            }
            _=>Err(E::UnsupportedFeature("known standalone 3D curve record")),
        }
    }
}
/// Serializable flat path of known 3D curve types. Native CurvePath can
/// additionally own user Curve implementations, which lack a JSON schema.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct CurvePathRecord3{pub curves:Vec<CurveRecord3>,pub auto_close:bool}
impl CurvePathRecord3{
    fn validate(&self)->Result<(),E>{
        if self.curves.len()>MAX_CURVES{return Err(E::TooLarge);}
        self.curves.iter().try_fold(0usize,|n,c|n.checked_add(c.control_count()).filter(|&n|n<=MAX_POINTS).ok_or(E::TooLarge))?;Ok(())
    }
    pub fn to_three_json(&self)->Result<String,E>{
        self.validate()?;let parts=self.curves.iter().map(CurveRecord3::to_three_json).collect::<Result<Vec<_>,_>>()?;
        let j=record("CurvePath",&format!(",\"autoClose\":{},\"curves\":[{}]",self.auto_close,parts.join(",")));
        if j.len()>MAX_BYTES{return Err(E::TooLarge);}Ok(j)
    }
    pub fn from_three_json(bytes:&[u8])->Result<Self,E>{
        let j=parse(bytes)?;check_divisions(&j)?;if string(&j,"type")?!="CurvePath"{return Err(E::Invalid);}
        let items=required(&j,"curves")?.array().map_err(|_|E::Invalid)?;if items.len()>MAX_CURVES{return Err(E::TooLarge);}
        let auto_close=required(&j,"autoClose")?.boolean().map_err(|_|E::Invalid)?;
        let curves=items.iter().map(CurveRecord3::from_three_json_value).collect::<Result<Vec<_>,_>>()?;
        let result=Self{curves,auto_close};result.validate()?;Ok(result)
    }
    pub fn to_curve_path(&self)->Result<CurvePath3,E>{
        self.validate()?;let mut result=CurvePath3::new();for c in &self.curves{result.add(c.clone()).map_err(|_|E::Invalid)?;}
        result.auto_close=self.auto_close;Ok(result)
    }
}

/// Native NURBS standalone record, following r188 addon field names. Curve
/// settings other than the default 200 arc-length subdivisions are explicit
/// unsupported, as for the other known 3D curve records.
impl NURBSCurve{
    pub fn to_three_json(&self)->Result<String,E>{
        let axis=self.axis();let points=self.control_points();
        if points.len()>MAX_POINTS{return Err(E::TooLarge);}
        let [start,end]=self.knot_range();
        let mut out=format!("{{{META},\"type\":\"NURBSCurve\",\"degree\":{},\"knots\":[",axis.degree());
        for (i,v) in axis.knots().iter().enumerate(){if i>0{out.push(',');}write!(out,"{v}").map_err(|_|E::TooLarge)?;if out.len()>MAX_BYTES{return Err(E::TooLarge);}}
        out.push_str("],\"controlPoints\":[");
        for (i,p) in points.iter().enumerate(){
            if i>0{out.push(',');}write!(out,"[{},{},{},{}]",p.position[0],p.position[1],p.position[2],p.weight).map_err(|_|E::TooLarge)?;
            if out.len()>MAX_BYTES{return Err(E::TooLarge);}
        }
        write!(out,"],\"startKnot\":{start},\"endKnot\":{end}}}").map_err(|_|E::TooLarge)?;
        if out.len()>MAX_BYTES{return Err(E::TooLarge);}Ok(out)
    }
    pub fn from_three_json(bytes:&[u8])->Result<Self,E>{let j=parse(bytes)?;Self::from_three_json_value(&j)}
    pub(crate) fn from_three_json_value(j:&Json)->Result<Self,E>{
        check_divisions(j)?;if string(j,"type")?!="NURBSCurve"{return Err(E::Invalid);}
        let degree=required(j,"degree")?.uint().map_err(|_|E::Invalid)?;
        let knots=required(j,"knots")?.array().map_err(|_|E::Invalid)?;
        let points=required(j,"controlPoints")?.array().map_err(|_|E::Invalid)?;
        if points.len()>MAX_POINTS||knots.len()>MAX_POINTS+17{return Err(E::TooLarge);}
        let f64_number=|j:&Json|{let n=j.number().map_err(|_|E::Invalid)?;if n.is_finite(){Ok(n)}else{Err(E::Invalid)}};
        let k=knots.iter().map(f64_number).collect::<Result<Vec<_>,E>>()?;
        let mut p=Vec::with_capacity(points.len());
        for v in points{let a=v.array().map_err(|_|E::Invalid)?;if a.len()!=4{return Err(E::Invalid);}
            p.push(NurbsControlPoint::new([f64_number(&a[0])?,f64_number(&a[1])?,f64_number(&a[2])?],f64_number(&a[3])?).map_err(|_|E::Invalid)?);
        }
        let axis=NurbsAxis::new(degree,k).map_err(|_|E::Invalid)?;
        let curve=Self::from_axis(axis,p).map_err(|_|E::Invalid)?;let [a,b]=curve.knot_range();
        let start=j.get("startKnot").map(|v|v.uint().map_err(|_|E::Invalid)).transpose()?.unwrap_or(a);
        let end=j.get("endKnot").map(|v|v.uint().map_err(|_|E::Invalid)).transpose()?.unwrap_or(b);
        curve.with_knot_range(start,end).map_err(|_|E::Invalid)
    }
}
