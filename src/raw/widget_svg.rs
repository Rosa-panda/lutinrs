use std::sync::Arc;
type Point=(f32,f32);
#[derive(Clone,Debug,PartialEq)]
pub(crate) enum Verb { Move(Point),Line(Point),Quad(Point,Point),Cubic(Point,Point,Point),Close }
/// SVG path data in local coordinates. Cloning a parsed path shares its verbs.
#[derive(Clone,Debug,PartialEq)]
pub struct Path(pub(crate) Arc<[Verb]>);
struct Input<'a>{s:&'a [u8],i:usize}
impl Input<'_>{
    fn peek(&mut self)->Option<u8>{while self.s.get(self.i).is_some_and(|b|b.is_ascii_whitespace()||*b==b','){self.i+=1;} self.s.get(self.i).copied()}
    fn flag(&mut self)->Result<bool,String>{match self.peek(){Some(b'0'|b'1')=>{self.i+=1;Ok(self.s[self.i-1]==b'1')},_=>Err(format!("expected SVG arc flag 0 or 1 at byte {}",self.i))}}
    fn num(&mut self)->Result<f32,String>{
        let first=self.peek(); let start=self.i;
        if matches!(first,Some(b'-'|b'+')){self.i+=1;}
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
        if self.s.get(self.i)==Some(&b'.'){self.i+=1;while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}}
        if matches!(self.s.get(self.i),Some(b'e'|b'E')){self.i+=1;if matches!(self.s.get(self.i),Some(b'-'|b'+')){self.i+=1;}while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}}
        std::str::from_utf8(&self.s[start..self.i]).ok().and_then(|v|v.parse::<f32>().ok()).filter(|n|n.abs()<=1e9).ok_or_else(||format!("expected finite SVG coordinate at byte {start}"))
    }
    fn point(&mut self,o:Point)->Result<Point,String>{Ok((o.0+self.num()?,o.1+self.num()?))}
}
impl Path {
    pub(super) fn polygon(points:&[Point])->Option<Self>{let (&start,rest)=points.split_first()?;let mut v=vec![Verb::Move(start)];v.extend(rest.iter().copied().map(Verb::Line));v.push(Verb::Close);Some(Self(v.into()))}
    /// Parse the `d` attribute, not a full XML document. Supports absolute and
    /// relative M/L/H/V/C/S/Q/T/A/Z, repeated parameters and elliptical arcs.
    pub fn svg(data:&str)->Result<Self,String>{
        let mut input=Input{s:data.as_bytes(),i:0};
        let mut out=Vec::new();let mut cmd=0;let mut p=(0.,0.);let mut start=p;
        while let Some(b)=input.peek(){
            if out.len()>=65536{return Err("SVG path too long; split into smaller paths".into());}
            if b.is_ascii_alphabetic(){input.i+=1;cmd=b;}
            let op=cmd.to_ascii_uppercase();
            if out.is_empty()&&op!=b'M'{return Err("SVG path must start with M or m".into());}
            let o=if cmd.is_ascii_lowercase(){p}else{(0.,0.)};
            let reflect=|(x,y):Point|(2.*p.0-x,2.*p.1-y);
            let verb=match op {
                b'M'=>{start=input.point(o)?;cmd=if cmd==b'm'{b'l'}else{b'L'};Verb::Move(start)},
                b'L'=>Verb::Line(input.point(o)?),
                b'H'=>Verb::Line((o.0+input.num()?,p.1)),
                b'V'=>Verb::Line((p.0,o.1+input.num()?)),
                b'C'=>Verb::Cubic(input.point(o)?,input.point(o)?,input.point(o)?),
                b'S'=>Verb::Cubic(if let Some(Verb::Cubic(_,c,_))=out.last(){reflect(*c)}else{p},input.point(o)?,input.point(o)?),
                b'Q'=>Verb::Quad(input.point(o)?,input.point(o)?),
                b'T'=>Verb::Quad(if let Some(Verb::Quad(c,_))=out.last(){reflect(*c)}else{p},input.point(o)?),
                b'A'=>{let radii=input.point((0.,0.))?;let angle=input.num()?;let large=input.flag()?;let sweep=input.flag()?;let end=input.point(o)?;
                    arc(&mut out,p,end,radii,angle,large,sweep)?;
                    // An arc, even if approximated by cubics, resets smooth handles.
                    Verb::Line(end)},
                b'Z'=>{cmd=0;Verb::Close},
                _=>return Err(format!("expected SVG path command near byte {}",input.i)),
            };
            p=match verb {Verb::Line(v)|Verb::Move(v)|Verb::Quad(_,v)|Verb::Cubic(_,_,v)=>v,Verb::Close=>start};
            out.push(verb);
        }
        if out.is_empty(){return Err("empty SVG path; give the d attribute starting with M".into());}
        Ok(Self(out.into()))
    }
}
// SVG endpoint-to-center conversion in normalized ellipse space. Each cubic
// spans at most one quadrant, independent of the radii or coordinate magnitude.
fn arc(out:&mut Vec<Verb>,a:Point,b:Point,radii:Point,angle:f32,large:bool,sweep:bool)->Result<(),String>{
    let (mut rx,mut ry)=((radii.0 as f64).abs(),(radii.1 as f64).abs());
    if rx==0.||ry==0.||a==b{return Ok(());}
    let (sin,cos)=(angle as f64).to_radians().sin_cos();
    let dx=(a.0 as f64-b.0 as f64)/2.;let dy=(a.1 as f64-b.1 as f64)/2.;
    let mut x=(cos*dx+sin*dy)/rx;let mut y=(cos*dy-sin*dx)/ry;
    let k=x.hypot(y).max(1.);x/=k;y/=k;rx*=k;ry*=k;
    let sign=if large==sweep{-1.}else{1.};let d=(1./(x*x+y*y)-1.).max(0.).sqrt()*sign;
    let (cx,cy)=(y*d,-x*d);
    let start=(y-cy).atan2(x-cx);let mut delta=(-y-cy).atan2(-x-cx)-start;
    if sweep && delta<0.{delta+=std::f64::consts::TAU;}else if !sweep && delta>0.{delta-=std::f64::consts::TAU;}
    let n=(delta.abs()/std::f64::consts::FRAC_PI_2).ceil().clamp(1.,4.) as usize;
    let step=delta/n as f64;let t=4./3.*(step/4.).tan();
    let point=|u:f64,h:f64|->Result<Point,String>{let (s,c)=u.sin_cos();let x=rx*(cx+c-h*s);let y=ry*(cy+s+h*c);
        let p=((cos*x-sin*y+a.0 as f64-dx) as f32,(sin*x+cos*y+a.1 as f64-dy) as f32);
        if p.0.is_finite()&&p.1.is_finite(){Ok(p)}else{Err("SVG arc too large; reduce radii".into())}};
    for i in 0..n {let u=start+i as f64*step;out.push(Verb::Cubic(point(u,t)?,point(u+step,-t)?,if i+1==n{b}else{point(u+step,0.)?}));}Ok(())
}
