//! Restricted local SVG path-data parser, not an XML/parser/renderer.
//! References: SVG 2 Paths, https://www.w3.org/TR/SVG2/paths.html;
//! SVG 2 elliptical arc conversion, https://www.w3.org/TR/SVG2/implnote.html;
//! Three.js r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391
//! examples/jsm/loaders/SVGLoader.js (public ShapePath behavior).
use crate::{ShapePath,SvgError};

const MAX_BYTES:usize=1024*1024;
const MAX_SUBPATHS:usize=256;
const MAX_COMMANDS:usize=4096;
const MAX_TOKENS:usize=32_768;
const MAX_NUMBER_BYTES:usize=128;
const MAX_COORD:f64=1.0e12;

type P=[f64;2];
fn plus(a:P,b:P)->P{[a[0]+b[0],a[1]+b[1]]}
fn sub(a:P,b:P)->P{[a[0]-b[0],a[1]-b[1]]}
fn scale(a:P,s:f64)->P{[a[0]*s,a[1]*s]}
fn cross(a:P,b:P)->f64{a[0]*b[1]-a[1]*b[0]}
fn dot(a:P,b:P)->f64{a[0]*b[0]+a[1]*b[1]}
fn magnitude(a:P)->f64{a[0].hypot(a[1])}
fn reflect(current:P,previous:Option<P>)->P{previous.map_or(current,|p|plus(current,sub(current,p)))}
fn checked(p:P)->Result<P,SvgError>{
    if p.iter().any(|x|!x.is_finite()){return Err(SvgError::Malformed)}
    if p.iter().any(|x|x.abs()>MAX_COORD){return Err(SvgError::Limit)}
    Ok(p)
}
fn fpoint(p:P)->Result<[f32;2],SvgError>{
    let p=checked(p)?;
    Ok([p[0] as f32,p[1] as f32])
}

fn is_space(b:u8)->bool{matches!(b,b' '|b'\t'|b'\r'|b'\n'|0x0c)}
fn number_start(b:u8)->bool{b.is_ascii_digit()||matches!(b,b'+'|b'-'|b'.')}
struct Scan<'a>{source:&'a[u8],at:usize,previous_parameter:bool,tokens:usize}
impl<'a> Scan<'a>{
    fn new(text:&'a str)->Self{Self{source:text.as_bytes(),at:0,previous_parameter:false,tokens:0}}
    fn peek(&self)->Option<u8>{self.source.get(self.at).copied()}
    fn wsp(&mut self)->bool{
        let start=self.at;while self.peek().is_some_and(is_space){self.at+=1;}self.at!=start
    }
    fn command(&mut self)->u8{
        // Caller has confirmed an ASCII alphabetic byte at this position.
        let b=self.source[self.at];self.at+=1;self.previous_parameter=false;b
    }
    /// Consume at most one optional comma with surrounding whitespace. The
    /// first argument after a command cannot begin with a comma. Arc rotation
    /// requires an actual comma/whitespace before the first flag.
    fn prefix(&mut self,require_separator:bool)->Result<(),SvgError>{
        let mut separated=self.wsp();
        if self.peek()==Some(b','){
            if !self.previous_parameter{return Err(SvgError::Malformed)}
            self.at+=1;self.wsp();separated=true;
        }
        if require_separator&&!separated{return Err(SvgError::Malformed)}
        self.tokens+=1;if self.tokens>MAX_TOKENS{return Err(SvgError::Limit)}
        Ok(())
    }
    fn digits(&mut self)->usize{
        let start=self.at;
        while self.peek().is_some_and(|b|b.is_ascii_digit()){self.at+=1;}
        self.at-start
    }
    /// Greedy SVG decimal token, including sign, exponent, leading point and
    /// unambiguous legacy trailing point. Adjacent signs or decimal points can
    /// delimit the next coordinate; no regex or unbounded token allocation.
    fn number(&mut self)->Result<f64,SvgError>{
        self.prefix(false)?;
        let start=self.at;
        if matches!(self.peek(),Some(b'+'|b'-')){self.at+=1;}
        let mut digits=self.digits();
        if self.peek()==Some(b'.'){
            self.at+=1;
            let fraction=self.digits();digits+=fraction;
            // SVG 2 disallows trailing dots; compatible old-style "23." is
            // accepted if the following byte is not a second decimal point.
            if fraction==0&&self.peek()==Some(b'.'){return Err(SvgError::Malformed)}
        }
        if digits==0{return Err(SvgError::Malformed)}
        if matches!(self.peek(),Some(b'e'|b'E')){
            self.at+=1;
            if matches!(self.peek(),Some(b'+'|b'-')){self.at+=1;}
            if self.digits()==0{return Err(SvgError::Malformed)}
        }
        if self.at-start>MAX_NUMBER_BYTES{return Err(SvgError::Limit)}
        let s=std::str::from_utf8(&self.source[start..self.at]).map_err(|_|SvgError::Malformed)?;
        let n=s.parse::<f64>().map_err(|_|SvgError::Malformed)?;
        if !n.is_finite(){return Err(SvgError::Malformed)}
        if n.abs()>MAX_COORD{return Err(SvgError::Limit)}
        self.previous_parameter=true;Ok(n)
    }
    /// Arc flags consume exactly one byte rather than a numeric token. This
    /// accepts compact "01" flag pairs followed immediately by a coordinate.
    fn flag(&mut self,require_separator:bool)->Result<bool,SvgError>{
        self.prefix(require_separator)?;
        let value=match self.peek(){Some(b'0')=>false,Some(b'1')=>true,_=>return Err(SvgError::Malformed)};
        self.at+=1;self.previous_parameter=true;Ok(value)
    }
    fn pair(&mut self,origin:P,relative:bool)->Result<P,SvgError>{
        let p=[self.number()?,self.number()?];
        checked(if relative{plus(origin,p)}else{p})
    }
}

struct Builder{
    path:ShapePath,current:P,start:P,closed:bool,
    last_cubic:Option<P>,last_quad:Option<P>,commands:usize,
}
impl Builder{
    fn new()->Self{Self{path:ShapePath::new(),current:[0.0;2],start:[0.0;2],closed:false,last_cubic:None,last_quad:None,commands:0}}
    fn reset_controls(&mut self){self.last_cubic=None;self.last_quad=None;}
    fn charge(&mut self)->Result<(),SvgError>{
        self.commands=self.commands.checked_add(1).filter(|&n|n<=MAX_COMMANDS).ok_or(SvgError::Limit)?;Ok(())
    }
    fn move_to(&mut self,p:P)->Result<(),SvgError>{
        if self.path.sub_paths.len()>=MAX_SUBPATHS{return Err(SvgError::Limit)}
        let[x,y]=fpoint(p)?;self.path.move_to(x,y);
        self.current=p;self.start=p;self.closed=false;self.reset_controls();Ok(())
    }
    fn begin_draw(&mut self)->Result<(),SvgError>{
        if self.path.sub_paths.is_empty(){return Err(SvgError::Malformed)}
        // After Z, a draw command starts a new subpath at the old initial
        // point. It is not appended to the already closed contour.
        if self.closed{self.move_to(self.current)?;}
        Ok(())
    }
    fn line_to(&mut self,p:P)->Result<(),SvgError>{
        self.begin_draw()?;self.charge()?;let[x,y]=fpoint(p)?;
        self.path.line_to(x,y).map_err(SvgError::Curve)?;
        self.current=p;self.reset_controls();Ok(())
    }
    fn quad_to(&mut self,c:P,p:P)->Result<(),SvgError>{
        self.begin_draw()?;self.charge()?;let[cx,cy]=fpoint(c)?;let[x,y]=fpoint(p)?;
        self.path.quadratic_curve_to(cx,cy,x,y).map_err(SvgError::Curve)?;
        self.current=p;self.last_cubic=None;self.last_quad=Some(c);Ok(())
    }
    fn cubic_to(&mut self,c1:P,c2:P,p:P)->Result<(),SvgError>{
        self.begin_draw()?;self.charge()?;
        let[a,b]=fpoint(c1)?;let[c,d]=fpoint(c2)?;let[x,y]=fpoint(p)?;
        self.path.bezier_curve_to(a,b,c,d,x,y).map_err(SvgError::Curve)?;
        self.current=p;self.last_cubic=Some(c2);self.last_quad=None;Ok(())
    }
    fn close(&mut self)->Result<(),SvgError>{
        if self.path.sub_paths.is_empty(){return Err(SvgError::Malformed)}
        if !self.closed{
            self.charge()?;
            self.path.sub_paths.last_mut().ok_or(SvgError::Malformed)?.close_path();
            self.current=self.start;self.closed=true;
        }
        self.reset_controls();Ok(())
    }
    fn arc_to(&mut self,rx:f64,ry:f64,rotation:f64,large:bool,sweep:bool,end:P)->Result<(),SvgError>{
        let start=self.current;
        self.reset_controls();
        // SVG 2 out-of-range conventions (identical endpoints omit the segment;
        // zero radius is a line; negative radii become positive).
        if start==end{return Ok(())}
        if rx==0.0||ry==0.0{return self.line_to(end)}
        if fpoint(start)?==fpoint(end)?{return Err(SvgError::Unsupported("arc endpoint precision"))}
        let(mut rx,mut ry)=(rx.abs(),ry.abs());
        let phi=rotation.rem_euclid(360.0).to_radians();
        let(sin_phi,cos_phi)=phi.sin_cos();
        let rotate=|p:P|[cos_phi*p[0]-sin_phi*p[1],sin_phi*p[0]+cos_phi*p[1]];
        let delta=scale(sub(start,end),0.5);
        let x=cos_phi*delta[0]+sin_phi*delta[1];
        let y=-sin_phi*delta[0]+cos_phi*delta[1];
        // Scale radii uniformly if the ellipse cannot span the endpoints.
        // Use dimensionless values rather than direct squared radius products.
        let correction=(x/rx).hypot(y/ry);
        if !correction.is_finite(){return Err(SvgError::Unsupported("arc radius precision"))}
        if correction>1.0{rx*=correction;ry*=correction;}
        if !rx.is_finite()||!ry.is_finite()||rx>MAX_COORD||ry>MAX_COORD{return Err(SvgError::Limit)}
        let u=x/rx;let v=y/ry;
        let lambda=u*u+v*v;
        // An arbitrarily close endpoint pair relative to its huge radius
        // can lose the sweep/center in floating arithmetic. Reject that
        // configuration explicitly rather than inventing a full circle.
        if !lambda.is_finite()||lambda<1e-24{return Err(SvgError::Unsupported("arc center precision"))}
        let sign=if large==sweep{-1.0}else{1.0};
        let k=sign*((1.0-lambda).max(0.0)/lambda).sqrt();
        let(cx_prime,cy_prime)=(rx*k*v,-ry*k*u);
        let center=checked(plus(scale(plus(start,end),0.5),rotate([cx_prime,cy_prime])))?;
        let a=[u-cx_prime/rx,v-cy_prime/ry];
        let b=[-u-cx_prime/rx,-v-cy_prime/ry];
        let theta=a[1].atan2(a[0]);
        let mut sweep_angle=cross(a,b).atan2(dot(a,b));
        let tau=std::f64::consts::TAU;
        if sweep&&sweep_angle<0.0{sweep_angle+=tau;}
        if !sweep&&sweep_angle>0.0{sweep_angle-=tau;}
        if !theta.is_finite()||!sweep_angle.is_finite()||sweep_angle==0.0{return Err(SvgError::Unsupported("arc sweep precision"))}
        let point=|angle:f64|{
            let(s,c)=angle.sin_cos();plus(center,rotate([rx*c,ry*s]))
        };
        let tangent=|angle:f64|{
            let(s,c)=angle.sin_cos();rotate([-rx*s,ry*c])
        };
        let tolerance=1e-9*1.0f64.max(rx).max(ry).max(magnitude(start)).max(magnitude(end));
        if magnitude(sub(point(theta),start))>tolerance||magnitude(sub(point(theta+sweep_angle),end))>tolerance{
            return Err(SvgError::Unsupported("arc center reconstruction precision"))
        }
        // At most 45 degrees per cubic. This is a geometric approximation,
        // not a rational/exact conic; stored endpoints equal authored f32
        // coordinates exactly and no implicit line is inserted by Path.
        let segments=(sweep_angle.abs()/std::f64::consts::FRAC_PI_4).ceil() as usize;
        if !(1..=8).contains(&segments){return Err(SvgError::Unsupported("arc subdivision precision"))}
        let step=sweep_angle/segments as f64;
        let weight=4.0/3.0*(step*0.25).tan();
        let mut previous=start;
        for i in 0..segments{
            let a=theta+step*i as f64;let b=theta+step*(i+1) as f64;
            let p=if i+1==segments{end}else{checked(point(b))?};
            let c1=checked(plus(previous,scale(tangent(a),weight)))?;
            let c2=checked(sub(p,scale(tangent(b),weight)))?;
            if fpoint(previous)?==fpoint(p)?{return Err(SvgError::Unsupported("arc segment precision"))}
            self.cubic_to(c1,c2,p)?;previous=p;
        }
        // Although represented by cubics internally, an A command must NOT
        // act like a preceding C/S for reflection of a subsequent S or T.
        self.reset_controls();Ok(())
    }
}

/// Parse SVG path data only. Accepts all SVG2 drawing commands M/L/H/V/C/S/Q/T/A/Z
/// and lowercase relative equivalents, implicit repeats, compact signed decimals,
/// exponents and arc flags. Maintains SVG coordinates (including +Y-down);
/// coordinate-system transforms belong to the caller. Empty path is valid.
/// Errors reject the whole record, not partially produced paths.
///
/// Limits: input <=1 MiB, <=256 subpaths, <=4096 stored drawing commands,
/// <=32768 numeric/flag tokens, coordinates/controls/arc radii <=1e12
/// model units, finite f64 arithmetic with final f32 storage. Extremely
/// ill-conditioned arcs fail explicitly. Arc conversion is endpoint-preserving
/// cubic approximation; no stroke/fill/XML/style/animation interpretation.
pub(crate) fn parse_path_data(text:&str)->Result<ShapePath,SvgError>{
    if text.len()>MAX_BYTES{return Err(SvgError::Limit)}
    let mut scan=Scan::new(text);let mut builder=Builder::new();
    let mut implicit=None::<u8>;let mut groups=0usize;
    loop{
        scan.wsp();
        let Some(next)=scan.peek()else{break};
        let command=if next.is_ascii_alphabetic(){scan.command()}
        else if number_start(next)||next==b','{implicit.ok_or(SvgError::Malformed)?}
        else{return Err(SvgError::Malformed)};
        groups+=1;if groups>MAX_COMMANDS{return Err(SvgError::Limit)}
        let relative=command.is_ascii_lowercase();
        let kind=command.to_ascii_uppercase();
        if builder.path.sub_paths.is_empty()&&kind!=b'M'{return Err(SvgError::Malformed)}
        let current=builder.current;
        match kind{
            b'M'=>{
                let p=scan.pair(current,relative)?;builder.move_to(p)?;
                implicit=Some(if relative{b'l'}else{b'L'});
            }
            b'L'=>{
                let p=scan.pair(current,relative)?;builder.line_to(p)?;implicit=Some(command);
            }
            b'H'=>{
                let x=scan.number()?;let p=[if relative{current[0]+x}else{x},current[1]];
                builder.line_to(checked(p)?)?;implicit=Some(command);
            }
            b'V'=>{
                let y=scan.number()?;let p=[current[0],if relative{current[1]+y}else{y}];
                builder.line_to(checked(p)?)?;implicit=Some(command);
            }
            b'C'=>{
                let c1=scan.pair(current,relative)?;let c2=scan.pair(current,relative)?;let p=scan.pair(current,relative)?;
                builder.cubic_to(c1,c2,p)?;implicit=Some(command);
            }
            b'S'=>{
                let c1=reflect(current,builder.last_cubic);let c2=scan.pair(current,relative)?;let p=scan.pair(current,relative)?;
                builder.cubic_to(checked(c1)?,c2,p)?;implicit=Some(command);
            }
            b'Q'=>{
                let c=scan.pair(current,relative)?;let p=scan.pair(current,relative)?;
                builder.quad_to(c,p)?;implicit=Some(command);
            }
            b'T'=>{
                let c=reflect(current,builder.last_quad);let p=scan.pair(current,relative)?;
                builder.quad_to(checked(c)?,p)?;implicit=Some(command);
            }
            b'A'=>{
                let rx=scan.number()?;let ry=scan.number()?;let rotate=scan.number()?;
                let large=scan.flag(true)?;let sweep=scan.flag(false)?;let p=scan.pair(current,relative)?;
                builder.arc_to(rx,ry,rotate,large,sweep,p)?;implicit=Some(command);
            }
            b'Z'=>{builder.close()?;implicit=None;}
            _=>return Err(SvgError::Unsupported("SVG path command")),
        }
    }
    Ok(builder.path)
}
