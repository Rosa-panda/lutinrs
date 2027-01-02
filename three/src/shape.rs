//! Planar paths and closed linear extrusion, including simple polygon holes.
//! Bounded simple contours/holes support r188 outward bevels when topology survives.
use crate::{BufferGeometry, GeometryError, Vector2, Vector3};
#[path = "shape_earcut_r188.rs"]
mod earcut_r188;
use std::{
    f32::consts::TAU,
    ops::{Deref, DerefMut},
};

#[derive(Clone, Debug, PartialEq)]
enum Command {
    Line(Vector2),
    Quadratic(Vector2, Vector2),
    Cubic(Vector2, Vector2, Vector2),
    Ellipse(crate::EllipseCurve),
    Spline(Vec<Vector2>),
    Arc {
        center: Vector2,
        radius: f32,
        start: f32,
        end: f32,
        clockwise: bool,
    },
}
/// One contour. `move_to` starts a new contour and discards the previous one;
/// use a separate Path for each hole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    start: Option<Vector2>,
    commands: Vec<Command>,
}
fn add(a: Vector2, b: Vector2) -> Vector2 {
    Vector2::new(a.x + b.x, a.y + b.y)
}
fn sub(a: Vector2, b: Vector2) -> Vector2 {
    Vector2::new(a.x - b.x, a.y - b.y)
}
fn scale(a: Vector2, t: f32) -> Vector2 {
    Vector2::new(a.x * t, a.y * t)
}
fn lerp(a: Vector2, b: Vector2, t: f32) -> Vector2 {
    add(a, scale(sub(b, a), t))
}
fn cross(a: Vector2, b: Vector2) -> f64 {
    f64::from(a.x) * f64::from(b.y) - f64::from(a.y) * f64::from(b.x)
}
fn turn(a: Vector2, b: Vector2, c: Vector2) -> f64 {
    cross(sub(b, a), sub(c, a))
}
fn dot(a: Vector2, b: Vector2) -> f32 {
    a.x * b.x + a.y * b.y
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }
    /// Replaces the contour from finite points, preserving the original path on error.
    #[doc(alias = "setFromPoints")]
    pub fn set_from_points(&mut self, points: &[Vector2]) -> Result<&mut Self, GeometryError> {
        if points.is_empty() || points.len()>4096 || points.iter().any(|p| !p.is_finite()) {
            return Err(GeometryError::InvalidParameter);
        }
        self.start=Some(points[0]);
        self.commands=points[1..].iter().copied().map(Command::Line).collect();
        Ok(self)
    }
    pub fn from_points(points: &[Vector2]) -> Result<Self, GeometryError> {
        let mut result=Self::new();result.set_from_points(points)?;Ok(result)
    }
    #[doc(alias = "moveTo")]
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.start = Some(Vector2::new(x, y));
        self.commands.clear();
        self
    }
    #[doc(alias = "lineTo")]
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.commands.push(Command::Line(Vector2::new(x, y)));
        self
    }
    #[doc(alias = "quadraticCurveTo")]
    pub fn quadratic_curve_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.commands
            .push(Command::Quadratic(Vector2::new(cx, cy), Vector2::new(x, y)));
        self
    }
    #[doc(alias = "bezierCurveTo")]
    pub fn bezier_curve_to(
        &mut self,
        cx1: f32,
        cy1: f32,
        cx2: f32,
        cy2: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.commands.push(Command::Cubic(
            Vector2::new(cx1, cy1),
            Vector2::new(cx2, cy2),
            Vector2::new(x, y),
        ));
        self
    }
    /// Circular path segment with absolute center and angles in radians.
    /// Joins to the preceding endpoint by a line if needed.
    pub fn absarc(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        start: f32,
        end: f32,
        clockwise: bool,
    ) -> &mut Self {
        self.commands.push(Command::Arc {
            center: Vector2::new(x, y),
            radius,
            start,
            end,
            clockwise,
        });
        self
    }
    pub fn absellipse(&mut self,x:f32,y:f32,x_radius:f32,y_radius:f32,start:f32,end:f32,clockwise:bool,rotation:f32)->&mut Self{
        self.commands.push(Command::Ellipse(crate::EllipseCurve::new(x,y,x_radius,y_radius,start,end,clockwise,rotation)));self
    }
    pub fn current_point(&self)->Result<Vector2,GeometryError>{self.get_points(1)?.last().copied().ok_or(GeometryError::InvalidParameter)}
    pub fn arc(&mut self,x:f32,y:f32,radius:f32,start:f32,end:f32,clockwise:bool)->Result<&mut Self,GeometryError>{let p=self.current_point()?;Ok(self.absarc(p.x+x,p.y+y,radius,start,end,clockwise))}
    pub fn ellipse(&mut self,x:f32,y:f32,x_radius:f32,y_radius:f32,start:f32,end:f32,clockwise:bool,rotation:f32)->Result<&mut Self,GeometryError>{let p=self.current_point()?;Ok(self.absellipse(p.x+x,p.y+y,x_radius,y_radius,start,end,clockwise,rotation))}
    pub fn spline_thru(&mut self,points:&[Vector2])->Result<&mut Self,GeometryError>{if points.is_empty()||points.len()>4096||points.iter().any(|p|!p.is_finite()){return Err(GeometryError::InvalidParameter);}self.commands.push(Command::Spline(points.to_vec()));Ok(self)}
    /// Close the contour explicitly; extrusion also closes an open path.
    #[doc(alias = "closePath")]
    pub fn close_path(&mut self) -> &mut Self {
        if let Some(p) = self.start {
            self.commands.push(Command::Line(p));
        }
        self
    }
    #[doc(alias = "getPoints")]
    pub fn get_points(&self, divisions: usize) -> Result<Vec<Vector2>, GeometryError> {
        if !(1..=256).contains(&divisions) || self.commands.len() > 4096 {
            return Err(GeometryError::InvalidParameter);
        }
        let mut points = Vec::new();
        let mut p = self.start.unwrap_or_default();
        points.push(p);
        for c in &self.commands {
            match *c {
                Command::Line(q) => {
                    points.push(q);
                    p = q;
                }
                Command::Quadratic(c, q) => {
                    for i in 1..=divisions {
                        let t = i as f32 / divisions as f32;
                        points.push(if i == divisions {
                            q
                        } else {
                            lerp(lerp(p, c, t), lerp(c, q, t), t)
                        });
                    }
                    p = q;
                }
                Command::Cubic(a, b, q) => {
                    for i in 1..=divisions {
                        let t = i as f32 / divisions as f32;
                        points.push(if i == divisions {
                            q
                        } else {
                            lerp(
                                lerp(lerp(p, a, t), lerp(a, b, t), t),
                                lerp(lerp(a, b, t), lerp(b, q, t), t),
                                t,
                            )
                        });
                    }
                    p = q;
                }
                Command::Ellipse(curve)=>{
                    let begin=crate::Curve::get_point(&curve,0.0).map_err(|_|GeometryError::InvalidParameter)?;
                    if points.len()==1&&self.start.is_none(){points[0]=begin;}else if p!=begin{points.push(begin);}
                    for i in 1..=divisions*2{p=crate::Curve::get_point(&curve,i as f32/(divisions*2)as f32).map_err(|_|GeometryError::InvalidParameter)?;points.push(p);}
                }
                Command::Spline(ref controls)=>{
                    let n=controls.len().checked_mul(divisions).filter(|&n|n<=4096).ok_or(GeometryError::TooManyVertices)?;
                    let mut cp=Vec::with_capacity(controls.len()+1);cp.push(p);cp.extend_from_slice(controls);let curve=crate::SplineCurve::new(cp);
                    for i in 1..=n{p=crate::Curve::get_point(&curve,i as f32/n as f32).map_err(|_|GeometryError::InvalidParameter)?;points.push(p);}
                }
                Command::Arc {
                    center,
                    radius,
                    start,
                    end,
                    clockwise,
                } => {
                    if !center.is_finite()
                        || !radius.is_finite()
                        || radius <= 0.0
                        || !start.is_finite()
                        || !end.is_finite()
                    {
                        return Err(GeometryError::InvalidParameter);
                    }
                    let raw = end - start;
                    if !raw.is_finite() {
                        return Err(GeometryError::NonFinite);
                    }
                    let full = raw.abs() >= TAU - 1e-6;
                    let delta = if full {
                        if clockwise {
                            -TAU
                        } else {
                            TAU
                        }
                    } else if clockwise {
                        -(-raw).rem_euclid(TAU)
                    } else {
                        raw.rem_euclid(TAU)
                    };
                    let n = ((divisions as f32 * 2.0 * (delta.abs() / TAU)).ceil() as usize).max(1);
                    let begin = Vector2::new(
                        center.x + radius * start.cos(),
                        center.y + radius * start.sin(),
                    );
                    if points.len() == 1 && self.start.is_none() {
                        points[0] = begin;
                    } else if p != begin {
                        points.push(begin);
                    }
                    for i in 1..=n {
                        let angle = start + delta * i as f32 / n as f32;
                        p = if full && i == n {
                            begin
                        } else {
                            Vector2::new(
                                center.x + radius * angle.cos(),
                                center.y + radius * angle.sin(),
                            )
                        };
                        points.push(p);
                    }
                }
            }
            if points.len() > 4096 {
                return Err(GeometryError::TooManyVertices);
            }
        }
        if points.iter().any(|p| !p.is_finite()) {
            return Err(GeometryError::NonFinite);
        }
        Ok(points)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub contour: Path,
    pub holes: Vec<Path>,
}
/// Sampled contour points; holes are kept separate and preserve authoring winding.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapePoints {
    pub shape: Vec<Vector2>,
    pub holes: Vec<Vec<Vector2>>,
}
impl Shape {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn from_points(points:&[Vector2])->Result<Self,GeometryError>{
        Ok(Self{contour:Path::from_points(points)?,holes:Vec::new()})
    }
    #[doc(alias = "getPointsHoles")]
    pub fn get_points_holes(&self,divisions:usize)->Result<Vec<Vec<Vector2>>,GeometryError>{
        if self.holes.len()>256{return Err(GeometryError::TooManyVertices);}
        let mut result=Vec::with_capacity(self.holes.len());let mut total=0usize;
        for hole in &self.holes{
            let points=hole.get_points(divisions)?;
            total=total.checked_add(points.len()).filter(|&n|n<=65_536).ok_or(GeometryError::TooManyVertices)?;
            result.push(points);
        }Ok(result)
    }
    #[doc(alias = "extractPoints")]
    pub fn extract_points(&self,divisions:usize)->Result<ShapePoints,GeometryError>{
        Ok(ShapePoints{shape:self.contour.get_points(divisions)?,holes:self.get_points_holes(divisions)?})
    }
}
impl Deref for Shape {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.contour
    }
}
impl DerefMut for Shape {
    fn deref_mut(&mut self) -> &mut Path {
        &mut self.contour
    }
}

mod path_json {
    //! Static local 2D curve records. Unsupported custom curves, discontinuous
    //! subpaths, nondefault arc-length sampling and invalid metadata are errors.
    use super::*;
    use crate::{json::{self,Json},ThreeJsonError as E};
    const MAX_RECORDS:usize=4096;
    const MAX_BYTES:usize=4*1024*1024;
    const META:&str=r#""metadata":{"version":4.7,"type":"Curve","generator":"Curve.toJSON"},"arcLengthDivisions":200"#;
    fn required<'a>(v:&'a Json,k:&str)->Result<&'a Json,E>{v.get(k).ok_or(E::Invalid)}
    fn kind(v:&Json)->Result<&str,E>{required(v,"type")?.string().map_err(|_|E::Invalid)}
    fn number(v:&Json)->Result<f32,E>{let n=v.number().map_err(|_|E::Invalid)? as f32;if n.is_finite(){Ok(n)}else{Err(E::Invalid)}}
    fn point(v:&Json)->Result<Vector2,E>{let v=v.array().map_err(|_|E::Invalid)?;if v.len()!=2{return Err(E::Invalid);}Ok(Vector2::new(number(&v[0])?,number(&v[1])?))}
    fn p(v:Vector2)->Result<String,E>{if !v.is_finite(){return Err(E::Invalid);}Ok(format!("[{},{}]",v.x,v.y))}
    fn record(kind:&str,body:&str)->String{format!("{{{META},\"type\":\"{kind}\"{body}}}")}
    fn line(a:Vector2,b:Vector2)->Result<String,E>{Ok(record("LineCurve",&format!(",\"v1\":{},\"v2\":{}",p(a)?,p(b)?)))}
    fn sample(e:&crate::EllipseCurve,t:f32)->Result<Vector2,E>{crate::Curve::get_point(e,t).map_err(|_|E::Invalid)}
    fn check_divisions(j:&Json)->Result<(),E>{
        if let Some(v)=j.get("arcLengthDivisions"){if v.uint().map_err(|_|E::Invalid)?!=200{return Err(E::UnsupportedFeature("nondefault curve arcLengthDivisions"));}}Ok(())
    }
    fn append_ellipse(out:&mut Vec<String>,current:&mut Vector2,explicit:bool,e:crate::EllipseCurve,is_arc:bool)->Result<(),E>{
        let begin=sample(&e,0.0)?;let end=sample(&e,1.0)?;
        if explicit&&*current!=begin{out.push(line(*current,begin)?);}
        let body=format!(",\"aX\":{},\"aY\":{},\"xRadius\":{},\"yRadius\":{},\"aStartAngle\":{},\"aEndAngle\":{},\"aClockwise\":{},\"aRotation\":{}",e.center.x,e.center.y,e.x_radius,e.y_radius,e.start_angle,e.end_angle,e.clockwise,e.rotation);
        out.push(record(if is_arc{"ArcCurve"}else{"EllipseCurve"},&body));*current=end;Ok(())
    }
    pub(super) fn encode(path:&Path,shape:Option<(&str,&[Path])>)->Result<String,E>{
        if path.commands.len()>MAX_RECORDS{return Err(E::TooLarge);}
        let mut current=path.start.unwrap_or_default();
        let mut records=Vec::with_capacity(path.commands.len());let mut explicit=path.start.is_some();let mut bytes=0usize;let mut total_controls=0usize;
        for c in &path.commands{
            let previous_count=records.len();
            match c{
                Command::Line(b)=>{records.push(line(current,*b)?);current=*b;}
                Command::Quadratic(a,b)=>{records.push(record("QuadraticBezierCurve",&format!(",\"v0\":{},\"v1\":{},\"v2\":{}",p(current)?,p(*a)?,p(*b)?)));current=*b;}
                Command::Cubic(a,b,d)=>{records.push(record("CubicBezierCurve",&format!(",\"v0\":{},\"v1\":{},\"v2\":{},\"v3\":{}",p(current)?,p(*a)?,p(*b)?,p(*d)?)));current=*d;}
                Command::Ellipse(e)=>append_ellipse(&mut records,&mut current,explicit,*e,false)?,
                Command::Arc{center,radius,start,end,clockwise}=>{
                    if *radius<=0.0{return Err(E::Invalid);}
                    append_ellipse(&mut records,&mut current,explicit,crate::EllipseCurve::new(center.x,center.y,*radius,*radius,*start,*end,*clockwise,0.0),true)?;
                }
                Command::Spline(controls)=>{
                    if controls.is_empty()||controls.len()>=MAX_RECORDS{return Err(E::TooLarge);}
                    total_controls=total_controls.checked_add(controls.len()+1).filter(|&n|n<=65_536).ok_or(E::TooLarge)?;
                    let points=std::iter::once(current).chain(controls.iter().copied()).map(p).collect::<Result<Vec<_>,_>>()?;
                    records.push(record("SplineCurve",&format!(",\"points\":[{}]",points.join(","))));current=*controls.last().ok_or(E::Invalid)?;
                }
            }
            for r in &records[previous_count..]{bytes=bytes.checked_add(r.len()+1).filter(|&n|n<=MAX_BYTES).ok_or(E::TooLarge)?;}
            explicit=true;if records.len()>MAX_RECORDS{return Err(E::TooLarge);}
        }
        let extra=if let Some((uuid,holes))=shape{
            if uuid.is_empty()||uuid.len()>4096||holes.len()>256{return Err(E::Invalid);}
            let mut hs=Vec::new();let mut size=0usize;
            for hole in holes{let j=encode(hole,None)?;size=size.checked_add(j.len()).filter(|&n|n<=MAX_BYTES).ok_or(E::TooLarge)?;hs.push(j);}
            format!(",\"uuid\":{},\"holes\":[{}]",crate::three_json::quote(uuid),hs.join(","))
        }else{String::new()};
        let result=record(if shape.is_some(){"Shape"}else{"Path"},&format!(",\"autoClose\":false,\"curves\":[{}],\"currentPoint\":{}{}",records.join(","),p(current)?,extra));
        if result.len()>MAX_BYTES{return Err(E::TooLarge);}
        Ok(result)
    }
    fn connect(path:&mut Path,current:&mut Option<Vector2>,a:Vector2)->Result<(),E>{
        if let Some(previous)=*current{if previous!=a{return Err(E::UnsupportedFeature("disconnected curves in one planar path"));}}else{path.move_to(a.x,a.y);*current=Some(a);}Ok(())
    }
    pub(super) fn decode(j:&Json,expected:&str)->Result<Path,E>{
        if kind(j)?!=expected{return Err(E::Invalid);}check_divisions(j)?;
        let records=required(j,"curves")?.array().map_err(|_|E::Invalid)?;
        if records.len()>MAX_RECORDS{return Err(E::TooLarge);}
        let mut path=Path::new();let mut current=None;
        let mut total_controls=0usize;
        for c in records{
            check_divisions(c)?;let v=|key|point(required(c,key)?);let n=|key|number(required(c,key)?);
            match kind(c)?{
                "LineCurve"=>{let(a,b)=(v("v1")?,v("v2")?);connect(&mut path,&mut current,a)?;path.line_to(b.x,b.y);current=Some(b);}
                "QuadraticBezierCurve"=>{let(a,b,d)=(v("v0")?,v("v1")?,v("v2")?);connect(&mut path,&mut current,a)?;path.quadratic_curve_to(b.x,b.y,d.x,d.y);current=Some(d);}
                "CubicBezierCurve"=>{let(a,b,d,e)=(v("v0")?,v("v1")?,v("v2")?,v("v3")?);connect(&mut path,&mut current,a)?;path.bezier_curve_to(b.x,b.y,d.x,d.y,e.x,e.y);current=Some(e);}
                "SplineCurve"=>{
                    let pts=required(c,"points")?.array().map_err(|_|E::Invalid)?;
                    if pts.len()<2||pts.len()>4096{return Err(E::Invalid);}
                    total_controls=total_controls.checked_add(pts.len()).filter(|&n|n<=65_536).ok_or(E::TooLarge)?;
                    let points=pts.iter().map(point).collect::<Result<Vec<_>,_>>()?;
                    connect(&mut path,&mut current,points[0])?;path.spline_thru(&points[1..])?;current=points.last().copied();
                }
                "EllipseCurve"|"ArcCurve"=>{
                    let clockwise=required(c,"aClockwise")?.boolean().map_err(|_|E::Invalid)?;
                    let e=crate::EllipseCurve::new(n("aX")?,n("aY")?,n("xRadius")?,n("yRadius")?,n("aStartAngle")?,n("aEndAngle")?,clockwise,n("aRotation")?);
                    let a=sample(&e,0.0)?;let b=sample(&e,1.0)?;connect(&mut path,&mut current,a)?;
                    if kind(c)?=="ArcCurve"&&e.x_radius==e.y_radius&&e.rotation==0.0&&e.x_radius>0.0{path.absarc(e.center.x,e.center.y,e.x_radius,e.start_angle,e.end_angle,e.clockwise);}else{path.commands.push(Command::Ellipse(e));}current=Some(b);
                }
                _=>return Err(E::UnsupportedFeature("2D curve type in local Path record")),
            }
        }
        let declared=point(required(j,"currentPoint")?)?;
        if current.is_none(){path.move_to(declared.x,declared.y);}else{
            // Three.js serialized doubles become native f32 before evaluation.
            // A tiny endpoint rounding difference must not invent a new segment.
            let actual=current.ok_or(E::Invalid)?;let scale=1.0f32.max(actual.x.abs()).max(actual.y.abs()).max(declared.x.abs()).max(declared.y.abs());
            if actual.distance_to(declared)>scale*8.0*f32::EPSILON{return Err(E::Invalid);}
        }
        if j.get("autoClose").map(|v|v.boolean().map_err(|_|E::Invalid)).transpose()?.unwrap_or(false){path.close_path();}
        Ok(path)
    }
    pub(super) fn parse(bytes:&[u8])->Result<Json,E>{if bytes.len()>MAX_BYTES{return Err(E::TooLarge);}json::parse(bytes).map_err(|_|E::Invalid)}
}
impl Path{
    /// Static r188-compatible local curve record (bounded known 2D curve types).
    pub fn to_three_json(&self)->Result<String,crate::ThreeJsonError>{path_json::encode(self,None)}
    pub fn from_three_json(bytes:&[u8])->Result<Self,crate::ThreeJsonError>{let j=path_json::parse(bytes)?;path_json::decode(&j,"Path")}
}
impl Shape{
    /// Caller supplies the stable UUID; native Shape has no implicit global UUID.
    pub fn to_three_json(&self,uuid:&str)->Result<String,crate::ThreeJsonError>{path_json::encode(&self.contour,Some((uuid,&self.holes)))}
    pub fn from_three_json(bytes:&[u8])->Result<(Self,String),crate::ThreeJsonError>{
        let j=path_json::parse(bytes)?;Self::from_three_json_value(&j)
    }
    pub(crate) fn from_three_json_value(j:&crate::json::Json)->Result<(Self,String),crate::ThreeJsonError>{
        use crate::ThreeJsonError as E;let contour=path_json::decode(j,"Shape")?;
        let uuid=j.get("uuid").ok_or(E::Invalid)?.string().map_err(|_|E::Invalid)?;
        if uuid.is_empty()||uuid.len()>4096{return Err(E::Invalid);}
        let values=j.get("holes").ok_or(E::Invalid)?.array().map_err(|_|E::Invalid)?;
        if values.len()>256{return Err(E::TooLarge);}
        let holes=values.iter().map(|v|path_json::decode(v,"Path")).collect::<Result<Vec<_>,_>>()?;
        Ok((Self{contour,holes},uuid.to_owned()))
    }
}

fn area(points: &[Vector2]) -> f64 {
    points
        .iter()
        .enumerate()
        .map(|(i, &p)| cross(p, points[(i + 1) % points.len()]))
        .sum::<f64>()
        * 0.5
}
fn on_segment(a: Vector2, b: Vector2, p: Vector2) -> bool {
    turn(a, b, p).abs() <= 1e-10
        && p.x >= a.x.min(b.x)
        && p.x <= a.x.max(b.x)
        && p.y >= a.y.min(b.y)
        && p.y <= a.y.max(b.y)
}
fn intersects(a: Vector2, b: Vector2, c: Vector2, d: Vector2) -> bool {
    let (u, v, w, x) = (turn(a, b, c), turn(a, b, d), turn(c, d, a), turn(c, d, b));
    (u.signum() != v.signum()
        && w.signum() != x.signum()
        && u != 0.0
        && v != 0.0
        && w != 0.0
        && x != 0.0)
        || on_segment(a, b, c)
        || on_segment(a, b, d)
        || on_segment(c, d, a)
        || on_segment(c, d, b)
}
fn inside(p: Vector2, ring: &[Vector2]) -> bool {
    let mut inside = false;
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if on_segment(a, b, p) {
            return false;
        }
        if (a.y > p.y) != (b.y > p.y)
            && f64::from(p.x)
                < (f64::from(b.x) - f64::from(a.x)) * (f64::from(p.y) - f64::from(a.y))
                    / (f64::from(b.y) - f64::from(a.y))
                    + f64::from(a.x)
        {
            inside = !inside;
        }
    }
    inside
}
fn normalize_ring(mut p: Vec<Vector2>, ccw: bool) -> Result<Vec<Vector2>, GeometryError> {
    p.dedup();
    if p.first() == p.last() {
        p.pop();
    }
    // Remove true collinear intermediate points to stabilize the cap triangulator.
    loop {
        if p.len() < 3 {
            return Err(GeometryError::InvalidParameter);
        }
        let mut remove = None;
        for i in 0..p.len() {
            let a = p[(i + p.len() - 1) % p.len()];
            let b = p[i];
            let c = p[(i + 1) % p.len()];
            if turn(a, b, c).abs() <= 1e-10 && on_segment(a, c, b) {
                remove = Some(i);
                break;
            }
        }
        if let Some(i) = remove {
            p.remove(i);
        } else {
            break;
        }
    }
    for i in 0..p.len() {
        for j in i + 1..p.len() {
            if j == i + 1 || (i == 0 && j == p.len() - 1) {
                continue;
            }
            if intersects(p[i], p[(i + 1) % p.len()], p[j], p[(j + 1) % p.len()]) {
                return Err(GeometryError::InvalidParameter);
            }
        }
    }
    let a = area(&p);
    if a.abs() < 1e-10 {
        return Err(GeometryError::InvalidParameter);
    }
    if (a > 0.0) != ccw {
        p.reverse();
    }
    Ok(p)
}
fn no_ring_crossing(a: &[Vector2], b: &[Vector2]) -> bool {
    !a.iter().enumerate().any(|(i, &p)| {
        b.iter()
            .enumerate()
            .any(|(j, &q)| intersects(p, a[(i + 1) % a.len()], q, b[(j + 1) % b.len()]))
    })
}
fn bridge_holes(
    rings: &[Vec<Vector2>],
    points: &[Vector2],
    starts: &[usize],
) -> Result<Vec<usize>, GeometryError> {
    let mut polygon: Vec<usize> = (0..rings[0].len()).collect();
    let mut bridges: Vec<(Vector2, Vector2)> = Vec::new();
    for (ri, hole) in rings.iter().enumerate().skip(1) {
        let h = hole
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)))
            .expect("nonempty")
            .0;
        let hp = hole[h];
        let mut best = None;
        for (pos, &oi) in polygon.iter().enumerate() {
            let op = points[oi];
            if op == hp {
                continue;
            }
            let mid = lerp(op, hp, 0.5);
            if !inside(mid, &rings[0]) || rings.iter().skip(1).any(|r| inside(mid, r)) {
                continue;
            }
            let blocked = rings.iter().any(|r| {
                r.iter().enumerate().any(|(i, &a)| {
                    let b = r[(i + 1) % r.len()];
                    if a == op || b == op || a == hp || b == hp {
                        false
                    } else {
                        intersects(op, hp, a, b)
                    }
                })
            }) || bridges
                .iter()
                .any(|&(a, b)| a != op && b != op && intersects(op, hp, a, b));
            if blocked {
                continue;
            }
            let d = dot(sub(op, hp), sub(op, hp));
            if best.is_none_or(|(_, old)| d < old) {
                best = Some((pos, d));
            }
        }
        let (pos, _) = best.ok_or(GeometryError::InvalidParameter)?;
        let anchor = polygon[pos];
        let start = starts[ri];
        let mut insert = Vec::with_capacity(hole.len() + 2);
        for i in 0..=hole.len() {
            insert.push(start + (h + i) % hole.len());
        }
        insert.push(anchor);
        polygon.splice(pos + 1..pos + 1, insert);
        bridges.push((points[anchor], hp));
    }
    Ok(polygon)
}
fn triangulate(
    points: &[Vector2],
    mut polygon: Vec<usize>,
) -> Result<Vec<[usize; 3]>, GeometryError> {
    let mut triangles = Vec::new();
    while polygon.len() > 3 {
        let n = polygon.len();
        let mut ear = None;
        for i in 0..n {
            let ia = polygon[(i + n - 1) % n];
            let ib = polygon[i];
            let ic = polygon[(i + 1) % n];
            let (a, b, c) = (points[ia], points[ib], points[ic]);
            if turn(a, b, c) <= 1e-10 {
                continue;
            }
            let blocked = polygon.iter().any(|&j| {
                let p = points[j];
                p != a
                    && p != b
                    && p != c
                    && turn(a, b, p) >= -1e-10
                    && turn(b, c, p) >= -1e-10
                    && turn(c, a, p) >= -1e-10
            });
            if !blocked {
                ear = Some((i, [ia, ib, ic]));
                break;
            }
        }
        let (i, tri) = ear.ok_or(GeometryError::InvalidParameter)?;
        triangles.push(tri);
        polygon.remove(i);
    }
    let tri = [polygon[0], polygon[1], polygon[2]];
    if turn(points[tri[0]], points[tri[1]], points[tri[2]]) <= 1e-10 {
        return Err(GeometryError::InvalidParameter);
    }
    triangles.push(tri);
    Ok(triangles)
}

/// Shared checked contour preparation for direct planar caps and extrusion.
/// Bound total sampled points before quadratic crossing/normalization work.
fn prepare_shape(shape:&Shape,segments:usize)->Result<(Vec<Vec<Vector2>>,Vec<Vector2>,Vec<usize>),GeometryError>{
    if shape.holes.len()>32{return Err(GeometryError::InvalidParameter);}
    let outer=shape.get_points(segments)?;let mut budget=outer.len();
    let mut rings=vec![normalize_ring(outer,true)?];
    for hole in &shape.holes{
        let samples=hole.get_points(segments)?;
        budget=budget.checked_add(samples.len()).filter(|&n|n<=4096).ok_or(GeometryError::TooManyVertices)?;
        let ring=normalize_ring(samples,false)?;
        if !inside(ring[0],&rings[0])||!no_ring_crossing(&ring,&rings[0])
            ||rings.iter().skip(1).any(|r|!no_ring_crossing(&ring,r)||inside(ring[0],r)||inside(r[0],&ring)){
            return Err(GeometryError::InvalidParameter);
        }
        rings.push(ring);
    }
    let mut points=Vec::new();let mut starts=Vec::new();
    for ring in &rings{starts.push(points.len());points.extend(ring);}
    if points.len()>4096{return Err(GeometryError::TooManyVertices);}
    Ok((rings,points,starts))
}
pub(crate) fn triangulate_shape_cap(shape:&Shape,segments:usize)->Result<(Vec<Vector2>,Vec<[usize;3]>),GeometryError>{
    let(rings,points,starts)=prepare_shape(shape,segments)?;
    let cap=triangulate(&points,bridge_holes(&rings,&points,&starts)?)?;
    Ok((points,cap))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtrudeOptions {
    pub depth: f32,
    pub curve_segments: usize,
    pub bevel_enabled: bool,
    pub bevel_size: f32,
    pub bevel_thickness: f32,
    pub bevel_segments: usize,
    pub steps:usize,
    pub bevel_offset:f32,
}
impl Default for ExtrudeOptions {
    fn default() -> Self {
        Self {
            depth: 1.0,
            curve_segments: 12,
            bevel_enabled: true,
            bevel_size: 0.1,
            bevel_thickness: 0.2,
            bevel_segments: 3,
            steps:1,
            bevel_offset:0.0,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct ExtrudeGeometry(BufferGeometry);
impl Deref for ExtrudeGeometry {
    type Target = BufferGeometry;
    fn deref(&self) -> &BufferGeometry {
        &self.0
    }
}
impl DerefMut for ExtrudeGeometry {
    fn deref_mut(&mut self) -> &mut BufferGeometry {
        &mut self.0
    }
}
impl From<ExtrudeGeometry> for BufferGeometry {
    fn from(g: ExtrudeGeometry) -> Self {
        g.0
    }
}
// r188 ExtrudeGeometry.getBevelVec: intersect unit-left-offset edge lines,
// limiting a sharp miter to sqrt(2). Use f64 until emitting Float32 attributes.
fn bevel_vector(p: [f64;2], prev: [f64;2], next: [f64;2]) -> [f64;2] {
    let u=[p[0]-prev[0],p[1]-prev[1]];
    let v=[next[0]-p[0],next[1]-p[1]];
    let uu=u[0]*u[0]+u[1]*u[1];
    let cross=u[0]*v[1]-u[1]*v[0];
    if cross.abs()>f64::EPSILON {
        let ul=uu.sqrt();
        let vl=(v[0]*v[0]+v[1]*v[1]).sqrt();
        let a=[prev[0]-u[1]/ul,prev[1]+u[0]/ul];
        let b=[next[0]-v[1]/vl,next[1]+v[0]/vl];
        let t=((b[0]-a[0])*v[1]-(b[1]-a[1])*v[0])/cross;
        let m=[a[0]+u[0]*t-p[0],a[1]+u[1]*t-p[1]];
        let m2=m[0]*m[0]+m[1]*m[1];
        if m2<=2.0 {m} else {let k=(m2/2.0).sqrt();[m[0]/k,m[1]/k]}
    } else {
        let same=if u[0]>f64::EPSILON {v[0]>f64::EPSILON}
            else if u[0] < -f64::EPSILON {v[0] < -f64::EPSILON}
            else {u[1].partial_cmp(&0.0)==v[1].partial_cmp(&0.0)};
        if same {let k=uu.sqrt();[-u[1]/k,u[0]/k]}
        else {let k=(uu/2.0).sqrt();[u[0]/k,u[1]/k]}
    }
}

fn extrusion_r188_rings(shape:&Shape,segments:usize)->Result<(Vec<Vec<Vector2>>,Vec<usize>),GeometryError>{
    // Reuse the bounded simple-ring validation, but do not replace authored
    // order with a validation triangulator's collinear-point simplification.
    let _=prepare_shape(shape,segments)?;
    let mut rings=vec![shape.get_points(segments)?];
    for hole in &shape.holes {rings.push(hole.get_points(segments)?);}
    let mut starts=Vec::with_capacity(rings.len());
    let mut total=0usize;
    for (i,ring) in rings.iter_mut().enumerate(){
        let clockwise=area(ring)<0.0;
        if clockwise!=(i==0){ring.reverse();}
        let mut previous=ring[0];
        let mut at=1usize;
        while at<=ring.len(){
            let index=at%ring.len();
            let current=ring[index];
            let dx=f64::from(current.x)-f64::from(previous.x);
            let dy=f64::from(current.y)-f64::from(previous.y);
            let scale=f64::from(current.x.abs().max(current.y.abs()).max(previous.x.abs()).max(previous.y.abs()));
            if dx*dx+dy*dy<=1e-20*scale*scale{
                ring.remove(index);
                if ring.len()<3{return Err(GeometryError::InvalidParameter);}
            }else{
                previous=current;at+=1;
            }
        }
        starts.push(total);
        total=total.checked_add(ring.len()).filter(|&n|n<=4096).ok_or(GeometryError::TooManyVertices)?;
    }
    Ok((rings,starts))
}

impl ExtrudeGeometry {
    /// Straight XY contour extrusion with the r188 world-space UV convention,
    /// outward bevel and independent face corners. The legacy mesh keeps
    /// explicit sequential indices; grouped output uses nonindexed attributes.
    /// Simple non-touching, bounded contours are validated before construction.
    /// Bevel/path options that collapse a valid closed solid return an error.
    pub fn new(shape: &Shape, options: ExtrudeOptions) -> Self {
        Self::try_new(shape, options).expect("valid extrusion")
    }

    pub fn try_new(shape: &Shape, opt: ExtrudeOptions) -> Result<Self, GeometryError> {
        if !opt.depth.is_finite() || opt.depth<=0.0 || shape.holes.len()>32
            || !(1..=4096).contains(&opt.steps)
            || (opt.bevel_enabled && (!opt.bevel_size.is_finite()
                || !opt.bevel_thickness.is_finite() || opt.bevel_thickness<0.0
                || !opt.bevel_offset.is_finite() || opt.bevel_segments>64))
        {return Err(GeometryError::InvalidParameter);}
        // Validate with the existing simple-polygon admission policy, then
        // choose r188's clockwise contour and counterclockwise hole winding.
        let (rings,starts)=extrusion_r188_rings(shape,opt.curve_segments)?;
        let points:Vec<[f64;2]>=rings.iter().flatten().map(|p|[f64::from(p.x),f64::from(p.y)]).collect();
        let n=points.len();
        let bevel=if opt.bevel_enabled {opt.bevel_segments}else{0};
        let size=if opt.bevel_enabled {f64::from(opt.bevel_size)}else{0.0};
        let thickness=f64::from(opt.bevel_thickness);
        let offset=if opt.bevel_enabled {f64::from(opt.bevel_offset)}else{0.0};
        let depth=f64::from(opt.depth);
        let mut movement=vec![[0.0,0.0];n];
        if opt.bevel_enabled {
            for (ring,&start) in rings.iter().zip(&starts) {
                for i in 0..ring.len() {
                    movement[start+i]=bevel_vector(points[start+i],points[start+(i+ring.len()-1)%ring.len()],
                        points[start+(i+1)%ring.len()]);
                }
            }
        }
        // Upstream layers: negative-z front bevel, entire authored depth
        // at constant side offset, then the mirrored positive-z bevel.
        let mut layers=Vec::with_capacity(opt.steps+1+2*bevel);
        for b in 0..bevel {
            let angle=b as f64/bevel as f64*std::f64::consts::FRAC_PI_2;
            layers.push((-thickness*angle.cos(),size*angle.sin()+offset));
        }
        for i in 0..=opt.steps {
            layers.push((depth/opt.steps as f64*i as f64,size+offset));
        }
        for b in (0..bevel).rev() {
            let angle=b as f64/bevel as f64*std::f64::consts::FRAC_PI_2;
            layers.push((depth+thickness*angle.cos(),size*angle.sin()+offset));
        }
        let at=|i:usize,bs:f64|[points[i][0]+movement[i][0]*bs,points[i][1]+movement[i][1]*bs];
        // r188 triangulates the first bevel cap (bevelOffset only); with
        // bevelSegments=0 it triangulates the authored contour.
        let cap_points:Vec<_>=(0..n).map(|i|if bevel==0 {points[i]}else{at(i,layers[0].1)}).collect();
        // Keep the earlier bounded validation of topology-preserving offset
        // rings. No new self-intersecting solids are admitted implicitly.
        if opt.bevel_enabled {
            let factors:std::collections::BTreeSet<_>=layers.iter().map(|&(_,bs)|bs.to_bits()).collect();
            let work=n.checked_mul(n).and_then(|v|v.checked_mul(factors.len())).ok_or(GeometryError::TooManyVertices)?;
            if work>25_000_000{return Err(GeometryError::TooManyVertices);}
            for factor in factors {
                let bs=f64::from_bits(factor);
                let mut moved_rings:Vec<Vec<Vector2>>=Vec::new();
                for (ring,&start) in rings.iter().zip(&starts) {
                    let moved:Vec<_>=(0..ring.len()).map(|i| {
                        let p=at(start+i,bs);Vector2::new(p[0]as f32,p[1]as f32)
                    }).collect();
                    if moved.iter().any(|p|!p.is_finite()) || area(&moved).abs()<=1e-10
                        || (area(&moved)>0.0)!=(area(ring)>0.0) {return Err(GeometryError::InvalidParameter);}
                    let _=normalize_ring(moved.clone(),area(ring)>0.0)?;
                    if !moved_rings.is_empty() && (!inside(moved[0],&moved_rings[0])
                        || !no_ring_crossing(&moved,&moved_rings[0])
                        || moved_rings.iter().skip(1).any(|r|!no_ring_crossing(&moved,r)||inside(moved[0],r)||inside(r[0],&moved)))
                    {return Err(GeometryError::InvalidParameter);}
                    moved_rings.push(moved);
                }
            }
        }
        let cap=earcut_r188::triangulate(&cap_points,&starts)?;
        let count=cap.len().checked_mul(6).and_then(|v|n.checked_mul(layers.len()-1)
            .and_then(|s|s.checked_mul(6)).and_then(|s|v.checked_add(s)))
            .filter(|&v|v<=1_000_000).ok_or(GeometryError::TooManyVertices)?;
        let mut placeholder=Vec::with_capacity(n*layers.len());
        for &(z,bs) in &layers {
            for i in 0..n {
                let p=at(i,bs);placeholder.push([p[0],p[1],z]);
            }
        }
        let mut g=BufferGeometry::new();
        g.positions.reserve(count);g.uvs.reserve(count);g.indices.reserve(count);
        let mut push=|i:usize,uv:[f64;2]|{
            let p=placeholder[i];
            g.indices.push(g.positions.len()as u32);
            g.positions.push(Vector3::new(p[0]as f32,p[1]as f32,p[2]as f32));
            g.uvs.push(Vector2::new(uv[0]as f32,uv[1]as f32));
        };
        // Bottom and top faces are separate contiguous groups, using the
        // same face order as the pinned upstream cap triangulation.
        for &[a,b,c] in &cap {
            for i in [c,b,a] {let p=placeholder[i];push(i,[p[0],p[1]]);}
        }
        let top=(layers.len()-1)*n;
        for &[a,b,c] in &cap {
            for i in [a+top,b+top,c+top] {let p=placeholder[i];push(i,[p[0],p[1]]);}
        }
        // Edge-major, reverse contour traversal, then each consecutive
        // layer pair, with r188's f4 diagonal and WorldUVGenerator.
        for (ring,&start) in rings.iter().zip(&starts) {
            for j in (0..ring.len()).rev() {
                let k=(j+ring.len()-1)%ring.len();
                for layer in 0..layers.len()-1 {
                    let a=layer*n+start+j;
                    let b=layer*n+start+k;
                    let c=b+n;
                    let d=a+n;
                    let pa=placeholder[a];let pb=placeholder[b];
                    let axis=if (pa[1]-pb[1]).abs()<(pa[0]-pb[0]).abs(){0}else{1};
                    for i in [a,b,d,b,c,d] {let p=placeholder[i];push(i,[p[axis],1.0-p[2]]);}
                }
            }
        }
        g.compute_vertex_normals()?;
        if !g.topology_report()?.is_closed(){return Err(GeometryError::InvalidParameter);}
        Ok(Self(g))
    }
}
impl ExtrudeGeometry{
    /// Multiple disjoint authored shapes. Overlap/self-intersection between
    /// shapes is not interpreted as a solid Boolean; use a field/CSG stage.
    pub fn try_from_shapes(shapes:&[Shape],options:ExtrudeOptions)->Result<Self,GeometryError>{
        if shapes.is_empty()||shapes.len()>4096{return Err(GeometryError::InvalidParameter);}
        let mut out=Self::try_new(&shapes[0],options)?.0;for shape in &shapes[1..]{let next=Self::try_new(shape,options)?.0;if out.positions.len().checked_add(next.positions.len()).is_none_or(|n|n>1_000_000){return Err(GeometryError::TooManyVertices);}out.merge(&next)?;}Ok(Self(out))
    }
    /// Straight section swept along an open 3D path with approximately
    /// uniform arc-length rings and transported frames. Path bevel is not
    /// supported, matching the r188 path restriction. XY shape lies in the
    /// transported plane and the cap orientation follows path tangent.
    pub fn try_from_curve(shape:&Shape,path:&impl crate::Curve3,steps:usize,curve_segments:usize)->Result<Self,GeometryError>{
        Self::try_sweep_with_cap(shape,path,steps,curve_segments).map(|(mesh,_)|mesh)
    }
    fn try_sweep_with_cap(shape:&Shape,path:&impl crate::Curve3,steps:usize,curve_segments:usize)->Result<(Self,usize),GeometryError>{
        if !(1..=4096).contains(&steps){return Err(GeometryError::InvalidParameter);}
        let points=path.get_spaced_points(steps).map_err(|_|GeometryError::InvalidParameter)?;
        if points.len()!=steps+1||points.iter().any(|v|!v.is_finite())||points[0].distance_to(points[steps])<=1e-7{return Err(GeometryError::InvalidParameter);}
        let mut tangents=Vec::with_capacity(points.len());
        for i in 0..=steps{
            let before=points[i.saturating_sub(1)];let after=points[(i+1).min(steps)];
            let t=(after-before).normalized();if t==Vector3::ZERO{return Err(GeometryError::InvalidParameter);}tangents.push(t);
        }
        let t=tangents[0];let axis=if t.y.abs()<0.9{Vector3::Y}else{Vector3::X};
        let mut normal=axis.cross(t).normalized();let mut frames=Vec::with_capacity(points.len());
        for i in 0..=steps{
            if i>0{
                if tangents[i-1].dot(tangents[i])<=-0.999999{return Err(GeometryError::InvalidParameter);}
                let q=crate::Quaternion::from_unit_vectors(tangents[i-1],tangents[i]).map_err(|_|GeometryError::InvalidParameter)?;
                normal=q.rotate(normal);normal=(normal-tangents[i]*normal.dot(tangents[i])).normalized();
            }
            if normal==Vector3::ZERO{return Err(GeometryError::InvalidParameter);}
            frames.push((normal,tangents[i].cross(normal).normalized()));
        }
        let mut out=Self::try_new(shape,ExtrudeOptions{depth:1.0,steps,curve_segments,bevel_enabled:false,..Default::default()})?.0;
        let cap=extrusion_cap_indices(&out,0.0,1.0).map_err(|_|GeometryError::InvalidParameter)?;
        for p in &mut out.positions{
            let i=(p.z*steps as f32).round().clamp(0.0,steps as f32)as usize;let (u,v)=frames[i];*p=points[i]+u*p.x+v*p.y;
        }
        out.compute_vertex_normals()?;
        if !out.topology_report()?.is_closed(){return Err(GeometryError::InvalidParameter);}
        Ok((Self(out),cap))
    }
}

fn extrusion_cap_planes(opt:ExtrudeOptions)->(f32,f32){
    if opt.bevel_enabled && opt.bevel_segments>0 {(-opt.bevel_thickness,(f64::from(opt.depth)+f64::from(opt.bevel_thickness))as f32)}
    else {(0.0,opt.depth)}
}

fn extrusion_cap_indices(g:&BufferGeometry,front:f32,back:f32)->Result<usize,crate::AttributeError>{
    let mut count=0usize;
    for triangle in g.indices.chunks_exact(3){
        let z=g.positions[triangle[0]as usize].z;
        if (z==front||z==back)&&triangle.iter().all(|&i|g.positions[i as usize].z==z){count+=3;}else{break;}
    }
    if count==0||count>=g.indices.len(){return Err(crate::AttributeError::InvalidLayout);}Ok(count)
}
impl ExtrudeGeometry{
    /// r188-like two-slot material partition: cap triangles (slot 0), then
    /// side/bevel triangles (slot 1). Numeric attributes/index order unchanged.
    pub fn try_new_grouped(shape:&Shape,options:ExtrudeOptions)->Result<crate::BufferGeometryData,crate::AttributeError>{
        let g=Self::try_new(shape,options)?.0;let (front,back)=extrusion_cap_planes(options);let cap=extrusion_cap_indices(&g,front,back)?;
        let mut out=g.to_typed()?.to_non_indexed()?;out.add_group(0,cap,0)?;out.add_group(cap,g.indices.len()-cap,1)?;out.validate()?;Ok(out)
    }
    pub fn try_from_shapes_grouped(shapes:&[Shape],options:ExtrudeOptions)->Result<crate::BufferGeometryData,crate::AttributeError>{
        if shapes.is_empty()||shapes.len()>512{return Err(crate::AttributeError::Limit);}
        let mut geometry=BufferGeometry::new();let mut groups=Vec::new();
        for shape in shapes{
            let g=Self::try_new(shape,options)?.0;let (front,back)=extrusion_cap_planes(options);let cap=extrusion_cap_indices(&g,front,back)?;
            let start=geometry.indices.len();
            groups.push(crate::GeometryGroup{start,count:cap,material_index:0});
            groups.push(crate::GeometryGroup{start:start+cap,count:g.indices.len()-cap,material_index:1});
            if geometry.positions.len().checked_add(g.positions.len()).is_none_or(|n|n>1_000_000){return Err(crate::AttributeError::Limit);}
            if geometry.positions.is_empty(){geometry=g;}else{geometry.merge(&g)?;}
        }
        let mut out=geometry.to_typed()?.to_non_indexed()?;out.groups=groups;out.validate()?;Ok(out)
    }
}

impl ExtrudeGeometry{
    /// Two material slots, retaining cap/side partition after sweeping.
    pub fn try_from_curve_grouped(shape:&Shape,path:&impl crate::Curve3,steps:usize,curve_segments:usize)->Result<crate::BufferGeometryData,crate::AttributeError>{
        Self::try_from_shapes_curve_grouped(std::slice::from_ref(shape),path,steps,curve_segments)
    }
    pub fn try_from_shapes_curve_grouped(shapes:&[Shape],path:&impl crate::Curve3,steps:usize,curve_segments:usize)->Result<crate::BufferGeometryData,crate::AttributeError>{
        if shapes.is_empty()||shapes.len()>256{return Err(crate::AttributeError::Limit);}
        let mut geometry=BufferGeometry::new();let mut groups=Vec::with_capacity(shapes.len()*2);
        for shape in shapes{
            // Count the already-built straight cap once, before bending. A
            // spatial z test would be invalid after the sweep.
            let (mesh,cap)=Self::try_sweep_with_cap(shape,path,steps,curve_segments)?;
            let g=mesh.0;
            if cap==0||cap>=g.indices.len(){return Err(crate::AttributeError::InvalidLayout);}
            if geometry.positions.len().checked_add(g.positions.len()).is_none_or(|n|n>1_000_000){return Err(crate::AttributeError::Limit);}
            let start=geometry.indices.len();
            groups.push(crate::GeometryGroup{start,count:cap,material_index:0});
            groups.push(crate::GeometryGroup{start:start+cap,count:g.indices.len()-cap,material_index:1});
            if geometry.positions.is_empty(){geometry=g;}else{geometry.merge(&g)?;}
        }
        let mut data=geometry.to_typed()?;data.groups=groups;data.validate()?;Ok(data)
    }
}

impl ExtrudeGeometry {
    /// Sweep a validated planar section around a closed, sampled Curve3. The
    /// section may have holes. No end caps are emitted; UV seams duplicate
    /// precisely matching positions and the welded, area-weighted normals.
    /// Native extension: this does not prove non-self-intersection of the sweep.
    pub fn try_from_closed_curve(
        shape: &Shape,
        path: &impl crate::Curve3,
        steps: usize,
        curve_segments: usize,
    ) -> Result<Self, GeometryError> {
        if !(3..=4096).contains(&steps) {
            return Err(GeometryError::InvalidParameter);
        }
        let (rings, section, starts) = prepare_shape(shape, curve_segments)?;
        let n = section.len();
        let stride = n + rings.len();
        let count = stride.checked_mul(steps + 1).filter(|&v| v <= 1_000_000)
            .ok_or(GeometryError::TooManyVertices)?;
        if n * steps > 500_000 { return Err(GeometryError::TooManyVertices); }
        let mut points = path.get_spaced_points(steps)
            .map_err(|_| GeometryError::InvalidParameter)?;
        if points.len() != steps + 1 || points.iter().any(|p| !p.is_finite()) {
            return Err(GeometryError::InvalidParameter);
        }
        // The closed frame implementation also checks absolute endpoint
        // agreement. Copy its closing sample exactly for the geometry seam.
        let frames = crate::curves::frenet_frames_from_points(&points, true)
            .map_err(|_| GeometryError::InvalidParameter)?;
        points[steps] = points[0];
        if points.windows(2).any(|w| w[0] == w[1]) {
            return Err(GeometryError::InvalidParameter);
        }

        // Form a canonical welded mesh first; calculate normals there rather
        // than averaging already-normalized UV seam normals.
        let mut welded = BufferGeometry::new();
        welded.positions.reserve(n * steps);
        welded.indices.reserve(6 * n * steps);
        for j in 0..steps {
            let (u, v) = (frames.normals[j], frames.binormals[j]);
            for p in &section {
                welded.positions.push(points[j] + u * p.x + v * p.y);
            }
            for (ring, &start) in rings.iter().zip(&starts) {
                for i in 0..ring.len() {
                    let k = start + i;
                    let l = start + (i + 1) % ring.len();
                    let next = (j + 1) % steps;
                    welded.indices.extend([
                        (j*n+k) as u32, (j*n+l) as u32, (next*n+k) as u32,
                        (j*n+l) as u32, (next*n+l) as u32, (next*n+k) as u32,
                    ]);
                }
            }
        }
        welded.compute_vertex_normals()?;
        if !welded.topology_report()?.is_closed() ||
            welded.normals.iter().any(|&v| v == Vector3::ZERO) {
            return Err(GeometryError::InvalidParameter);
        }

        let mut out = BufferGeometry::new();
        out.positions.reserve(count);
        out.normals.reserve(count);
        out.uvs.reserve(count);
        out.indices.reserve(welded.indices.len());
        // Arc length around each individual contour, not around the combined
        // list of all section points and holes.
        let mut perimeter = Vec::with_capacity(rings.len());
        for ring in &rings {
            let mut cumulative = Vec::with_capacity(ring.len()+1);
            cumulative.push(0.0f64);
            for i in 0..ring.len() {
                let (a,b) = (ring[i], ring[(i+1)%ring.len()]);
                let length = (f64::from(b.x)-f64::from(a.x)).hypot(f64::from(b.y)-f64::from(a.y));
                cumulative.push(cumulative[i]+length);
            }
            let length = cumulative[ring.len()];
            if !length.is_finite() || length <= 0.0 {
                return Err(GeometryError::InvalidParameter);
            }
            for d in &mut cumulative { *d /= length; }
            perimeter.push(cumulative);
        }
        for j in 0..=steps {
            let canonical = (j % steps) * n;
            let mut ring_offset = 0;
            for ((ring, &start), u) in rings.iter().zip(&starts).zip(&perimeter) {
                for (i, &u) in u.iter().enumerate() {
                    let k = canonical + start + i % ring.len();
                    out.positions.push(welded.positions[k]);
                    out.normals.push(welded.normals[k]);
                    out.uvs.push(Vector2::new(u as f32, j as f32 / steps as f32));
                }
                if j < steps {
                    for i in 0..ring.len() {
                        let a = (j*stride+ring_offset+i) as u32;
                        let b = a+1;
                        let d = a+stride as u32;
                        let c = d+1;
                        out.indices.extend([a,b,d,b,c,d]);
                    }
                }
                ring_offset += ring.len()+1;
            }
        }
        out.validate()?;
        Ok(Self(out))
    }

    /// A closed sweep has only the side-material slot (1).
    pub fn try_from_closed_curve_grouped(
        shape: &Shape,
        path: &impl crate::Curve3,
        steps: usize,
        curve_segments: usize,
    ) -> Result<crate::BufferGeometryData, crate::AttributeError> {
        let mesh = Self::try_from_closed_curve(shape, path, steps, curve_segments)?.0;
        let mut out = mesh.to_typed()?;
        out.add_group(0, mesh.indices.len(), 1)?;
        out.validate()?;
        Ok(out)
    }
}

/// SVG/Typeface fill rule for nested, simple, non-touching authored contours.
/// Both outer winding orientations are admitted.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum ShapeFillRule { #[default] NonZero, EvenOdd }

impl crate::ShapePath {
    /// r188-style nested contour fill classification. Curved Path objects are
    /// retained on the output shapes; only the containment predicates sample
    /// them. Crossing/touching contour Boolean arrangements are not solved.
    /// The previous explicit winding-only to_shapes method is unchanged.
    pub fn to_shapes_with_fill_rule(&self, rule:ShapeFillRule, divisions:usize)
        ->Result<Vec<Shape>,GeometryError> {
        if !(1..=256).contains(&divisions) || self.sub_paths.len()>256 {
            return Err(GeometryError::InvalidParameter);
        }
        struct Entry<'a> {
            path:&'a Path, points:Vec<Vector2>, area:f64,
        }
        let mut entries:Vec<Entry<'_>>=Vec::with_capacity(self.sub_paths.len());
        let mut budget=0usize;
        for path in &self.sub_paths {
            if path.start.is_none() { continue; }
            let mut points=path.get_points(divisions)?;
            budget=budget.checked_add(points.len()).filter(|&n|n<=4096)
                .ok_or(GeometryError::TooManyVertices)?;
            if points.iter().any(|p|!p.is_finite()) { return Err(GeometryError::NonFinite); }
            points.dedup();
            if points.first()==points.last() { points.pop(); }
            if points.len()<3 {continue;}
            let a=area(&points);
            if a==0.0 && points.iter().all(|&p|turn(points[0],points[1],p)==0.0) {continue;}
            // Includes validation of nonadjacent segment intersections and
            // removes samples collinear at the polygon predicate tolerance.
            let points=normalize_ring(points,a>0.0)?;
            if entries.iter().any(|e|!no_ring_crossing(&points,&e.points)) {
                return Err(GeometryError::InvalidParameter);
            }
            entries.push(Entry{path,points,area:a});
        }
        entries.sort_by(|a,b|b.area.abs().total_cmp(&a.area.abs()));
        let mut result:Vec<Shape>=Vec::new();
        let mut winding:Vec<i32>=Vec::with_capacity(entries.len());
        let mut owner:Vec<Option<usize>>=Vec::with_capacity(entries.len());
        let filled=|w:i32|match rule{ShapeFillRule::NonZero=>w!=0,ShapeFillRule::EvenOdd=>w%2!=0};
        for (i,entry) in entries.iter().enumerate() {
            // With validated disjoint/nested boundaries, one boundary point
            // determines strict containment; the closest container is last.
            let parent=(0..i).rev().find(|&j|inside(entry.points[0],&entries[j].points));
            let old=parent.map_or(0,|j|winding[j]);
            let new=old+if entry.area>0.0{1}else{-1};
            winding.push(new);
            let parent_owner=parent.and_then(|j|owner[j]);
            owner.push(match (filled(old),filled(new)) {
                (false,true)=>{
                    let id=result.len();
                    result.push(Shape{contour:entry.path.clone(),holes:Vec::new()});
                    Some(id)
                },
                (true,false)=>{
                    let id=parent_owner.ok_or(GeometryError::InvalidParameter)?;
                    result[id].holes.push(entry.path.clone());None
                },
                (true,true)=>parent_owner,
                (false,false)=>None,
            });
        }
        Ok(result)
    }
}

impl ExtrudeGeometry {
    /// Merge disjoint authored sections along one path. Each section remains
    /// an independent closed mesh; overlap is not interpreted as CSG.
    pub fn try_from_shapes_curve(
        shapes: &[Shape], path: &impl crate::Curve3, steps: usize, curve_segments: usize,
    ) -> Result<Self, GeometryError> {
        if shapes.is_empty()||shapes.len()>256{return Err(GeometryError::InvalidParameter);}
        let mut geometry=BufferGeometry::new();
        for s in shapes{
            let g=Self::try_from_curve(s,path,steps,curve_segments)?.0;
            if geometry.positions.len().checked_add(g.positions.len()).is_none_or(|n|n>1_000_000){
                return Err(GeometryError::TooManyVertices);
            }
            if geometry.positions.is_empty(){geometry=g;}else{geometry.merge(&g)?;}
        }
        Ok(Self(geometry))
    }
    fn try_closed_shapes_with_groups(
        shapes: &[Shape], path: &impl crate::Curve3, steps: usize, curve_segments: usize,
    ) -> Result<(Self,Vec<crate::GeometryGroup>),GeometryError>{
        if shapes.is_empty()||shapes.len()>256{return Err(GeometryError::InvalidParameter);}
        let mut geometry=BufferGeometry::new();
        let mut groups=Vec::with_capacity(shapes.len());
        for s in shapes{
            let g=Self::try_from_closed_curve(s,path,steps,curve_segments)?.0;
            if geometry.positions.len().checked_add(g.positions.len()).is_none_or(|n|n>1_000_000){
                return Err(GeometryError::TooManyVertices);
            }
            groups.push(crate::GeometryGroup{start:geometry.indices.len(),count:g.indices.len(),material_index:1});
            if geometry.positions.is_empty(){geometry=g;}else{geometry.merge(&g)?;}
        }
        Ok((Self(geometry),groups))
    }
    pub fn try_from_shapes_closed_curve(
        shapes: &[Shape],path: &impl crate::Curve3,steps: usize,curve_segments: usize,
    ) -> Result<Self,GeometryError>{
        Self::try_closed_shapes_with_groups(shapes,path,steps,curve_segments).map(|(g,_)|g)
    }
    pub fn try_from_shapes_closed_curve_grouped(
        shapes: &[Shape],path: &impl crate::Curve3,steps: usize,curve_segments: usize,
    ) -> Result<crate::BufferGeometryData,crate::AttributeError>{
        let (g,groups)=Self::try_closed_shapes_with_groups(shapes,path,steps,curve_segments)?;
        let mut data=g.0.to_typed()?;data.groups=groups;data.validate()?;Ok(data)
    }
}
