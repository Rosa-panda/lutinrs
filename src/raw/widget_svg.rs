use std::sync::Arc;
type Point=(f32,f32);
const MAX_VERBS: usize = 65_536;
const TOO_LONG: &str = "SVG path too long; split into smaller paths";
#[derive(Clone,Debug,PartialEq)]
pub(crate) enum Verb { Move(Point),Line(Point),Quad(Point,Point),Cubic(Point,Point,Point),Close }
/// SVG path data in local coordinates. Cloning a parsed path shares its verbs.
#[derive(Clone)]
pub struct Path(Arc<PathData>);
struct PathData {
    verbs: Box<[Verb]>,
    reflexive: std::sync::OnceLock<bool>,
}
impl std::fmt::Debug for Path {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Path").field(&self.0.verbs).finish()
    }
}
impl PartialEq for Path {
    fn eq(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.0, &other.0) {
            // Float verbs may contain NaN, so shared storage alone does not
            // guarantee equality. Compute reflexivity only when needed and
            // share the result with all clones of this immutable path.
            *self.0.reflexive.get_or_init(|| self.0.verbs.iter().all(Verb::reflexive))
        } else {
            self.0.verbs == other.0.verbs
        }
    }
}
impl Verb {
    fn reflexive(&self) -> bool {
        let point = |p: &Point| !p.0.is_nan() && !p.1.is_nan();
        match self {
            Self::Move(p) | Self::Line(p) => point(p),
            Self::Quad(a, b) => point(a) && point(b),
            Self::Cubic(a, b, c) => point(a) && point(b) && point(c),
            Self::Close => true,
        }
    }
}
struct Input<'a>{s:&'a [u8],i:usize}
impl Input<'_>{
    fn peek(&mut self)->Option<u8>{while self.s.get(self.i).is_some_and(|b|b.is_ascii_whitespace()||*b==b','){self.i+=1;} self.s.get(self.i).copied()}
    fn flag(&mut self)->Result<bool,String>{match self.peek(){Some(b'0'|b'1')=>{self.i+=1;Ok(self.s[self.i-1]==b'1')},_=>Err(format!("expected SVG arc flag 0 or 1 at byte {}",self.i))}}
    fn exponent(&mut self) {
        self.i+=1;
        if matches!(self.s.get(self.i),Some(b'-'|b'+')){self.i+=1;}
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
    }
    fn num(&mut self)->Result<f32,String>{
        let first=self.peek(); let start=self.i;
        if matches!(first,Some(b'-'|b'+')){self.i+=1;}
        let digits=self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
        match self.s.get(self.i) {
            Some(b'.')=>{
                let dot=self.i;
                self.i+=1;
                let fraction=self.i;
                while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
                if matches!(self.s.get(self.i),Some(b'e'|b'E')){self.exponent();}
                else if let Some(value) = short_decimal(&self.s[digits..dot], &self.s[fraction..self.i]) {
                    return Ok(if first == Some(b'-') { -value } else { value });
                }
            },
            Some(b'e'|b'E')=>self.exponent(),
            // Ordinary integer coordinates are already ASCII-validated.
            // Up to ten digits fit in u64; keep the original rounded f32
            // boundary and the sign bit of "-0".
            _ if (1..=10).contains(&(self.i-digits))=>{
                let integer=self.s[digits..self.i].iter().fold(0u64,|value,&b|value*10+u64::from(b-b'0'));
                let value=if first==Some(b'-') {-(integer as f32)} else {integer as f32};
                return if value.abs()<=1e9 {Ok(value)} else {Err(format!("expected finite SVG coordinate at byte {start}"))};
            },
            _=>{}
        }
        std::str::from_utf8(&self.s[start..self.i]).ok().and_then(|v|v.parse::<f32>().ok()).filter(|n|n.abs()<=1e9).ok_or_else(||format!("expected finite SVG coordinate at byte {start}"))
    }
    fn point(&mut self,o:Point)->Result<Point,String>{Ok((o.0+self.num()?,o.1+self.num()?))}
}
// A bounded common SVG decimal can be cast through f64 without a
// second-rounding discrepancy. At most 9 digits gives exact integer
// N and denominator 10^k in f64. A non-midpoint N/10^k differs from
// a binary32 midpoint in binade e by at least 1/(5^k * 2^max(k,24-e)).
// For k <= 9 this is either > 2^(e-45), or >= 1/10^k. The latter is
// greater than the f64 relative-rounding bound N/10^k * 2^-53 since
// N < 2^30. Exact midpoints are representable in f64 and
// the cast rounds them to nearest-even. Other syntax
// or lengths use the original standard parser.
#[inline(never)]
fn short_decimal(integer: &[u8], fraction: &[u8]) -> Option<f32> {
    const POW10: [f64; 10] = [1.0, 10.0, 100.0, 1000.0, 10000.0,
        100000.0, 1000000.0, 10000000.0, 100000000.0, 1000000000.0];
    if !(1..=9).contains(&(integer.len() + fraction.len())) {
        return None;
    }
    let value = integer.iter().chain(fraction).fold(0u32, |n, &b| n * 10 + u32::from(b - b'0'));
    Some((f64::from(value) / POW10[fraction.len()]) as f32)
}

impl Path {
    fn from_verbs(verbs: Vec<Verb>) -> Self {
        Self(Arc::new(PathData { verbs: verbs.into_boxed_slice(), reflexive: std::sync::OnceLock::new() }))
    }
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn verbs(&self) -> &[Verb] { &self.0.verbs }
    pub(crate) fn shares_verbs(&self, other: &Self) -> bool { Arc::ptr_eq(&self.0, &other.0) }
    pub(super) fn polygon(points:&[Point])->Option<Self>{
        let (&start,rest)=points.split_first()?;
        // Every point produces exactly one verb, plus the closing verb.
        // Collect the exact-size chain directly into the final shared slice.
        let verbs=std::iter::once(Verb::Move(start))
            .chain(rest.iter().copied().map(Verb::Line))
            .chain(std::iter::once(Verb::Close))
            .collect();
        Some(Self::from_verbs(verbs))
    }
    /// Parse the `d` attribute, not a full XML document. Supports absolute and
    /// relative M/L/H/V/C/S/Q/T/A/Z, repeated parameters and elliptical arcs.
    pub fn svg(data:&str)->Result<Self,String>{
        let mut input=Input{s:data.as_bytes(),i:0};
        let mut out=Vec::new();let mut cmd=0;let mut p=(0.,0.);let mut start=p;
        let mut previous=0;
        while let Some(b)=input.peek(){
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
                b'S'=>Verb::Cubic(match (previous,out.last()){(b'C'|b'S',Some(Verb::Cubic(_,c,_)))=>reflect(*c),_=>p},input.point(o)?,input.point(o)?),
                b'Q'=>Verb::Quad(input.point(o)?,input.point(o)?),
                b'T'=>Verb::Quad(match (previous,out.last()){(b'Q'|b'T',Some(Verb::Quad(c,_)))=>reflect(*c),_=>p},input.point(o)?),
                b'A'=>{
                    let radii=input.point((0.,0.))?;
                    let angle=input.num()?;
                    let large=input.flag()?;
                    let sweep=input.flag()?;
                    let end=input.point(o)?;
                    // SVG 2 §9.5.1: coincident endpoints omit the segment;
                    // zero radii with distinct endpoints lower to a line.
                    if p==end || (radii.0!=0. && radii.1!=0.) {
                        if p!=end { arc(&mut out,p,end,radii,angle,large,sweep)?; }
                        p=end;
                        // Reflection follows SVG command type, not generated cubics.
                        previous=b'A';
                        continue;
                    }
                    Verb::Line(end)
                },
                b'Z'=>{cmd=0;Verb::Close},
                _=>return Err(format!("expected SVG path command near byte {}",input.i)),
            };
            p=match verb {Verb::Line(v)|Verb::Move(v)|Verb::Quad(_,v)|Verb::Cubic(_,_,v)=>v,Verb::Close=>start};
            if out.len() == MAX_VERBS { return Err(TOO_LONG.into()); }
            out.push(verb);
            previous=op;
        }
        if out.is_empty(){return Err("empty SVG path; give the d attribute starting with M".into());}
        Ok(Self::from_verbs(out))
    }
}
// SVG endpoint-to-center conversion in normalized ellipse space. Each cubic
// spans at most one quadrant, independent of the radii or coordinate magnitude.
fn arc(out:&mut Vec<Verb>,a:Point,b:Point,radii:Point,angle:f32,large:bool,sweep:bool)->Result<(),String>{
    let (mut rx,mut ry)=((radii.0 as f64).abs(),(radii.1 as f64).abs());
    let (sin,cos)=(angle as f64).to_radians().sin_cos();
    let dx=(a.0 as f64-b.0 as f64)/2.;let dy=(a.1 as f64-b.1 as f64)/2.;
    let mut x=(cos*dx+sin*dy)/rx;let mut y=(cos*dy-sin*dx)/ry;
    let k=x.hypot(y).max(1.);x/=k;y/=k;rx*=k;ry*=k;
    let sign=if large==sweep{-1.}else{1.};let d=(1./(x*x+y*y)-1.).max(0.).sqrt()*sign;
    let (cx,cy)=(y*d,-x*d);
    let start=(y-cy).atan2(x-cx);let mut delta=(-y-cy).atan2(-x-cx)-start;
    if sweep && delta<0.{delta+=std::f64::consts::TAU;}else if !sweep && delta>0.{delta-=std::f64::consts::TAU;}
    // For distinct endpoints with a tiny normalized chord, both atan2
    // values can round to the same angle. The requested large arc still
    // goes almost all the way around the ellipse, not zero degrees.
    // The missing angle is below the resolution of this subtraction.
    if large && delta == 0. {
        delta = if sweep { std::f64::consts::TAU } else { -std::f64::consts::TAU };
    }
    let n=(delta.abs()/std::f64::consts::FRAC_PI_2).ceil().clamp(1.,4.) as usize;
    if n > MAX_VERBS - out.len() { return Err(TOO_LONG.into()); }
    let step=delta/n as f64;let t=4./3.*(step/4.).tan();
    let point=|u:f64,h:f64|->Result<Point,String>{let (s,c)=u.sin_cos();let x=rx*(cx+c-h*s);let y=ry*(cy+s+h*c);
        let p=((cos*x-sin*y+a.0 as f64-dx) as f32,(sin*x+cos*y+a.1 as f64-dy) as f32);
        if p.0.is_finite()&&p.1.is_finite(){Ok(p)}else{Err("SVG arc too large; reduce radii".into())}};
    for i in 0..n {let u=start+i as f64*step;out.push(Verb::Cubic(point(u,t)?,point(u+step,-t)?,if i+1==n{b}else{point(u+step,0.)?}));}Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_path_equality_keeps_float_semantics_for_all_verb_shapes() {
        let parsed = Path::svg("M0 0 L1 2 Q3 4 5 6 C7 8 9 10 11 12 Z").unwrap();
        assert!(Arc::ptr_eq(&parsed.0, &parsed.clone().0));
        assert!(parsed.0.reflexive.get().is_none());
        assert_eq!(parsed, parsed.clone());
        assert_eq!(parsed.0.reflexive.get(), Some(&true));
        assert_eq!(parsed, Path::svg("M0 0 L1 2 Q3 4 5 6 C7 8 9 10 11 12 Z").unwrap());
        assert_ne!(parsed, Path::svg("M0 0 L1 2").unwrap());
        let polygon = Path::polygon(&[(0., -0.), (1., 2.), (f32::INFINITY, 3.)]).unwrap();
        assert_eq!(polygon, polygon.clone());
        assert_eq!(polygon, Path::polygon(&[(-0., 0.), (1., 2.), (f32::INFINITY, 3.)]).unwrap());
        for verb in [
            Verb::Move((f32::NAN, 0.)),
            Verb::Line((0., f32::NAN)),
            Verb::Quad((0., 0.), (f32::NAN, 1.)),
            Verb::Cubic((0., 0.), (1., 1.), (1., f32::NAN)),
        ] {
            let path = Path::from_verbs(vec![verb]);
            assert_ne!(path, path.clone());
            assert_eq!(path.0.reflexive.get(), Some(&false));
        }
        let nan = Path::polygon(&[(f32::NAN, 0.), (1., 2.)]).unwrap();
        assert_ne!(nan, nan.clone());
    }


    #[test]
    fn arcs_emit_curves_without_dummy_lines_and_reset_smooth_handles() {
        let path=Path::svg("M0 0 A10 10 0 0 1 20 0 S25 5 30 0 s5 5 10 0").unwrap();
        assert_eq!(path.verbs().len(),5);
        assert!(matches!(path.verbs()[1],Verb::Cubic(..)));
        assert!(matches!(path.verbs()[2],Verb::Cubic(_,_,p) if p==(20.,0.)));
        assert_eq!(path.verbs()[3],Verb::Cubic((20.,0.),(25.,5.),(30.,0.)));
        assert_eq!(path.verbs()[4],Verb::Cubic((35.,-5.),(35.,5.),(40.,0.)));
    }

    #[test]
    fn degenerate_arcs_omit_coincident_points_and_keep_distinct_zero_radius_lines() {
        let path=Path::svg("M0 0 Q5 3 10 0 A10 10 0 0 1 10 0 t5 0 a0 2 0 0 0 5 0").unwrap();
        assert_eq!(path.verbs(),&[
            Verb::Move((0.,0.)),Verb::Quad((5.,3.),(10.,0.)),
            Verb::Quad((10.,0.),(15.,0.)),Verb::Line((20.,0.)),
        ]);
        let path=Path::svg("M1 2 A0 0 0 0 1 1 2").unwrap();
        assert_eq!(path.verbs(),&[Verb::Move((1.,2.))]);
    }


    #[test]
    fn almost_coincident_distinct_endpoints_keep_the_requested_large_arc() {
        // Distinct f32 endpoints, but normalized angular separation is
        // smaller than one f64 ulp near pi/2. Both atan2 results coincide.
        for radius in [1e6_f32, 1e9] {
            for end in [1e-12_f32, 1e-10] {
                for sweep in [0, 1] {
                    let path = Path::svg(&format!("M0 0 A{radius} {radius} 0 1 {sweep} {end} 0")).unwrap();
                    let verbs = path.verbs();
                    assert_eq!(verbs.len(), 5, "four quadrants: radius={radius}, end={end}, sweep={sweep}");
                    assert!(matches!(verbs[4], Verb::Cubic(_, _, p) if p == (end, 0.)));
                    let Verb::Cubic(_, _, halfway) = verbs[2] else { panic!("missing midpoint") };
                    let side = if sweep == 1 { -1. } else { 1. };
                    assert!((halfway.1 * side - 2. * radius).abs() <= radius * 1e-5, "{halfway:?}");
                    let small = Path::svg(&format!("M0 0 A{radius} {radius} 0 0 {sweep} {end} 0")).unwrap();
                    assert_eq!(small.verbs().len(), 2);
                    assert!(matches!(small.verbs()[1], Verb::Cubic(_, _, p) if p == (end, 0.)));
                }
            }
        }
    }

    #[test]
    fn verb_budget_applies_to_all_generated_cubics() {
        let arc=" A10 10 0 0 1 20 0";
        let prefix=format!("M0 0{}", " L0 0".repeat(MAX_VERBS-3));
        assert_eq!(Path::svg(&format!("{prefix}{arc}")).unwrap().verbs().len(),MAX_VERBS);
        assert_eq!(Path::svg(&format!("{prefix} L0 0{arc}")).unwrap_err(),TOO_LONG);
        assert_eq!(Path::svg(&format!("{prefix}{arc} A1 1 0 0 1 20 0")).unwrap().verbs().len(),MAX_VERBS);
    }
}

#[cfg(test)]
#[test]
fn short_decimal_coordinates_match_standard_rounding_and_token_boundaries() {
    fn token(value: u32, fraction: usize) -> String {
        if fraction == 0 { return format!("{value}."); }
        let scale = 10u32.pow(fraction as u32);
        format!("{}.{:0width$}", value / scale, value % scale, width = fraction)
    }
    fn check(s: &str) {
        let expected = s.parse::<f32>().ok().filter(|v| v.abs() <= 1e9).map(f32::to_bits);
        let mut input = Input { s: s.as_bytes(), i: 0 };
        assert_eq!(input.num().ok().map(f32::to_bits), expected, "{s}");
        assert_eq!(input.i, s.len(), "{s}");
    }
    for value in 0..=20_000 {
        for fraction in 0..=9 {
            let s = token(value, fraction);
            check(&s);
            check(&format!("-{s}"));
            if fraction != 0 && value < 10u32.pow(fraction as u32) {
                let s = format!(".{:0width$}", value, width = fraction);
                check(&s);
                check(&format!("-{s}"));
            }
        }
    }
    let mut seed = 0x7d1a_0931u32;
    for _ in 0..250_000 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let s = token(seed % 1_000_000_000, (seed as usize >> 28) % 10);
        check(&s);
        if seed & 1 == 0 { check(&format!("-{s}")); }
    }
    // Approach every normal binary32 binade in the accepted range
    // from either side of selected exact rounding midpoints.
    for exponent in 97..=156u32 {
        for mantissa in [0,1,2,17,0x3f_ffff,0x7f_fffe,0x7f_ffff] {
            let bits = (exponent << 23) | mantissa;
            let middle = (f64::from(f32::from_bits(bits)) + f64::from(f32::from_bits(bits + 1))) / 2.0;
            for fraction in 0..=9 {
                let scaled = middle * 10f64.powi(fraction as i32);
                for n in [scaled.floor() - 1.0, scaled.floor(), scaled.ceil(), scaled.ceil() + 1.0] {
                    if (0.0..1_000_000_000.0).contains(&n) {
                        let s = token(n as u32, fraction);
                        check(&s);
                        check(&format!("-{s}"));
                    }
                }
            }
        }
    }
    for s in ["-.0", "-0.", "+.0000", "+0.0", ".5", "+1.2", "1.2e3", "-1.2E-2",
        "0.00001", ".000000001", "-.000000000", ".999999999", "0.123456789", "1000000000.0", "999999999.", "16777217.0", ".", "-.", "+.", "1.e",
        "000000000.0000"] { check(s); }
    // Adjacent number without a separator: the previous scanner's token
    // boundary is kept, not greedily claimed by the fast path.
    let mut input = Input { s: b"0.6.5-1.25", i: 0 };
    assert_eq!(input.num().unwrap().to_bits(), 0.6f32.to_bits());
    assert_eq!(input.num().unwrap().to_bits(), 0.5f32.to_bits());
    assert_eq!(input.num().unwrap().to_bits(), (-1.25f32).to_bits());
}

#[cfg(test)]
#[test]
fn integer_coordinates_keep_float_rounding_and_signed_zero() {
    let check=|token:&str|{
        let want=token.parse::<f32>().ok().filter(|n|n.abs()<=1e9).map(f32::to_bits);
        let mut input=Input{s:token.as_bytes(),i:0};
        assert_eq!(input.num().ok().map(f32::to_bits),want,"{token}");
        assert_eq!(input.i,token.len());
    };
    for v in 0..100_000 { check(&v.to_string()); check(&format!("-{v}")); }
    for v in 999_999_900..=1_000_000_100 { check(&v.to_string()); check(&format!("-{v}")); }
    for token in ["-0","+0","0000000000","-00000000000","9999999999","1.0","-.5","+1e2","12e-2","1e999","+","1e","-.","."] {check(token);}
}

#[cfg(test)]
#[test]
fn polygon_direct_shared_verbs_preserve_every_point_bit() {
    fn bits(p: Point) -> (u32, u32) { (p.0.to_bits(), p.1.to_bits()) }
    assert!(Path::polygon(&[]).is_none());
    let special = [(0., -0.), (f32::from_bits(0x7fc0_1234), f32::INFINITY), (-3.25, 1e20)];
    for len in [1, 2, 3, 4, 16, 127, 1024, 65_536] {
        let points: Vec<_> = (0..len).map(|i| special[i % special.len()]).collect();
        let path = Path::polygon(&points).unwrap();
        let verbs = path.verbs();
        assert_eq!(verbs.len(), len + 1);
        assert!(matches!(verbs[0], Verb::Move(p) if bits(p) == bits(points[0])));
        for (verb, &point) in verbs[1..len].iter().zip(&points[1..]) {
            assert!(matches!(*verb, Verb::Line(p) if bits(p) == bits(point)));
        }
        assert!(matches!(verbs[len], Verb::Close));
        assert!(path.shares_verbs(&path.clone()));
    }
}
