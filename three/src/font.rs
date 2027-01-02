//! Original native outline font geometry, following r188 FontLoader and
//! TextGeometry typeface JSON contracts. No font assets or font shaping engine
//! are bundled. The caller owns the local JSON bytes.
use crate::{BufferGeometry,BufferGeometryData,CurveError,ExtrudeGeometry,ExtrudeOptions,GeometryError,Shape,ShapeFillRule,ShapePath};
use crate::json::{Json,parse};
use std::{collections::BTreeMap,error::Error,fmt,ops::{Deref,DerefMut}};

#[derive(Debug)]
pub enum FontError {
    InvalidJson, InvalidOutline, InvalidParameter, MissingGlyph(char), TooLarge, Unsupported(&'static str),
    Geometry(GeometryError), Curve(CurveError), Attribute(crate::AttributeError),
}
impl fmt::Display for FontError {fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"font geometry error: {self:?}")}}
impl Error for FontError{}
impl From<GeometryError> for FontError{fn from(v:GeometryError)->Self{Self::Geometry(v)}}
impl From<CurveError> for FontError{fn from(v:CurveError)->Self{Self::Curve(v)}}
impl From<crate::AttributeError> for FontError{fn from(v:crate::AttributeError)->Self{Self::Attribute(v)}}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum FontDirection { #[default] LeftToRight, RightToLeft, TopToBottom }

#[derive(Clone,Copy,Debug,PartialEq)]
enum Outline { Move([f64;2]), Line([f64;2]), Close, Quadratic{end:[f64;2],control:[f64;2]}, Cubic{end:[f64;2],first:[f64;2],second:[f64;2]} }
#[derive(Clone,Debug,PartialEq)]
pub struct TypefaceGlyph { pub advance:f64, outline:Vec<Outline> }
impl TypefaceGlyph {
    pub fn outline_commands(&self)->usize{self.outline.len()}
    pub fn has_outline(&self)->bool{!self.outline.is_empty()}
}
#[derive(Clone,Debug,PartialEq)]
pub struct Font {
    pub family_name:String,
    pub resolution:f64,
    pub ascender:Option<f64>,
    pub y_min:f64,
    pub y_max:f64,
    pub underline_thickness:f64,
    glyphs:BTreeMap<char,TypefaceGlyph>,
}
pub struct FontLoader;
fn field<'a>(object:&'a Json,key:&str)->Result<&'a Json,FontError>{object.get(key).ok_or(FontError::InvalidJson)}
fn number(object:&Json,key:&str)->Result<f64,FontError>{
    let x=field(object,key)?.number().map_err(|_|FontError::InvalidJson)?;
    if x.is_finite(){Ok(x)}else{Err(FontError::InvalidJson)}
}
fn outline(s:&str)->Result<Vec<Outline>,FontError>{
    let mut tokens=s.split_ascii_whitespace();
    fn pair<'a>(iter:&mut impl Iterator<Item=&'a str>)->Result<[f64;2],FontError>{
        let mut out=[0.0;2];
        for x in &mut out {
            *x=iter.next().ok_or(FontError::InvalidOutline)?.parse::<f64>().map_err(|_|FontError::InvalidOutline)?;
            if !x.is_finite(){return Err(FontError::InvalidOutline);}
        }
        Ok(out)
    }
    let mut commands=Vec::new();
    let mut active=false;
    while let Some(action)=tokens.next(){
        if commands.len()>=4096{return Err(FontError::TooLarge);}
        let c=match action {
            "m"=>{active=true;Outline::Move(pair(&mut tokens)?)},
            "l" if active=>Outline::Line(pair(&mut tokens)?),
            "z" if active=>{active=false;Outline::Close},
            "q" if active=>Outline::Quadratic{end:pair(&mut tokens)?,control:pair(&mut tokens)?},
            "b" if active=>Outline::Cubic{end:pair(&mut tokens)?,first:pair(&mut tokens)?,second:pair(&mut tokens)?},
            _=>return Err(FontError::InvalidOutline),
        };
        commands.push(c);
    }
    Ok(commands)
}
impl FontLoader {
    /// Parse a local typeface.json, including Unicode scalar glyph IDs and
    /// original endpoint-first q/b command order. Unknown metadata ignored.
    pub fn parse(bytes:&[u8])->Result<Font,FontError>{
        if bytes.len()>64*1024*1024{return Err(FontError::TooLarge);}
        let j=parse(bytes).map_err(|_|FontError::InvalidJson)?;
        let name=field(&j,"familyName")?.string().map_err(|_|FontError::InvalidJson)?;
        if name.len()>4096{return Err(FontError::TooLarge);}
        let resolution=number(&j,"resolution")?;
        let box_=field(&j,"boundingBox")?;
        let (y_min,y_max)=(number(box_,"yMin")?,number(box_,"yMax")?);
        let thickness=number(&j,"underlineThickness")?;
        let ascender=j.get("ascender").map(|_|number(&j,"ascender")).transpose()?;
        if resolution<=0.0||y_max<y_min||thickness<0.0{return Err(FontError::InvalidParameter);}
        let source=field(&j,"glyphs")?.object().map_err(|_|FontError::InvalidJson)?;
        if source.len()>100_000{return Err(FontError::TooLarge);}
        let mut glyphs=BTreeMap::new();
        let mut count=0usize;
        for(key,value) in source{
            let mut key=key.chars();
            let c=key.next().ok_or(FontError::InvalidJson)?;
            if key.next().is_some(){return Err(FontError::InvalidJson);}
            let advance=number(value,"ha")?;
            let commands=match value.get("o"){
                None|Some(Json::Null)=>Vec::new(),
                Some(v)=>outline(v.string().map_err(|_|FontError::InvalidOutline)?)?,
            };
            count=count.checked_add(commands.len()).filter(|&n|n<=1_000_000).ok_or(FontError::TooLarge)?;
            glyphs.insert(c,TypefaceGlyph{advance,outline:commands});
        }
        Ok(Font{family_name:name.to_owned(),resolution,ascender,y_min,y_max,underline_thickness:thickness,glyphs})
    }
}
impl Font {
    pub fn glyph(&self,c:char)->Option<&TypefaceGlyph>{self.glyphs.get(&c)}
    pub fn glyph_count(&self)->usize{self.glyphs.len()}
    #[doc(alias="generateShapes")]
    pub fn generate_shapes(&self,text:&str,size:f32,direction:FontDirection)->Result<Vec<Shape>,FontError>{
        self.generate_shapes_sampled(text,size,direction,12)
    }
    /// Maintains r188 scalar ordering, newline and '?' fallback behavior.
    /// No bidi/script shaping, ligature, kerning or fallback font resolution.
    pub fn generate_shapes_sampled(&self,text:&str,size:f32,direction:FontDirection,divisions:usize)->Result<Vec<Shape>,FontError>{
        if !size.is_finite()||size<=0.0||!(1..=256).contains(&divisions)||
            !self.resolution.is_finite()||self.resolution<=0.0||
            !self.y_min.is_finite()||!self.y_max.is_finite()||self.y_max<self.y_min||
            !self.underline_thickness.is_finite()||self.underline_thickness<0.0 {
            return Err(FontError::InvalidParameter);
        }
        let mut chars=text.chars().take(4097).collect::<Vec<_>>();
        if chars.len()>4096{return Err(FontError::TooLarge);}
        if direction!=FontDirection::LeftToRight{chars.reverse();}
        let scale=f64::from(size)/self.resolution;
        let line_height=(self.y_max-self.y_min+self.underline_thickness)*scale;
        let vertical=if direction==FontDirection::TopToBottom {
            self.ascender.filter(|v|v.is_finite()).ok_or(FontError::InvalidParameter)?*scale
        }else{0.0};
        if !line_height.is_finite()||!vertical.is_finite()||!scale.is_finite(){return Err(FontError::InvalidParameter);}
        let (mut x,mut y)=(0.0,0.0);let mut result=Vec::new();let mut work=0usize;
        for c in chars{
            if c=='\n'{ x=0.0;y-=line_height;if !y.is_finite(){return Err(FontError::InvalidParameter);}continue; }
            let glyph=self.glyph(c).or_else(||self.glyph('?')).ok_or(FontError::MissingGlyph(c))?;
            let mut samples=0usize;
            for command in &glyph.outline{
                samples=samples.checked_add(match command{Outline::Move(_)|Outline::Line(_)|Outline::Close=>1,_=>divisions}).ok_or(FontError::TooLarge)?;
            }
            if samples>4096{return Err(FontError::TooLarge);}
            work=work.checked_add(samples*samples).filter(|&n|n<=64_000_000).ok_or(FontError::TooLarge)?;
            let mut p=ShapePath::new();
            let point=|v:[f64;2]|->Result<[f32;2],FontError>{
                let q=[(v[0]*scale+x)as f32,(v[1]*scale+y)as f32];
                if q.iter().all(|v|v.is_finite()){Ok(q)}else{Err(FontError::InvalidParameter)}
            };
            for &command in &glyph.outline{match command{
                Outline::Move(v)=>{let[a,b]=point(v)?;p.move_to(a,b);}
                Outline::Line(v)=>{let[a,b]=point(v)?;p.line_to(a,b)?;}
                Outline::Close=>{p.sub_paths.last_mut().ok_or(FontError::InvalidOutline)?.close_path();}
                Outline::Quadratic{end,control}=>{let[a,b]=point(end)?;let[c,d]=point(control)?;p.quadratic_curve_to(c,d,a,b)?;}
                Outline::Cubic{end,first,second}=>{let[a,b]=point(end)?;let[c,d]=point(first)?;let[e,f]=point(second)?;p.bezier_curve_to(c,d,e,f,a,b)?;}
            }}
            let shapes=p.to_shapes_with_fill_rule(ShapeFillRule::NonZero,divisions)?;
            if result.len().checked_add(shapes.len()).is_none_or(|n|n>512){return Err(FontError::TooLarge);}
            result.extend(shapes);
            if direction==FontDirection::TopToBottom{x=0.0;y+=vertical;}else{x+=glyph.advance*scale;}
            if !x.is_finite()||!y.is_finite(){return Err(FontError::InvalidParameter);}
        }
        Ok(result)
    }
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct TextGeometryOptions{pub size:f32,pub direction:FontDirection,pub extrusion:ExtrudeOptions}
impl Default for TextGeometryOptions{
    fn default()->Self{Self{size:100.0,direction:FontDirection::LeftToRight,extrusion:ExtrudeOptions{
        depth:50.0,bevel_thickness:10.0,bevel_size:8.0,bevel_enabled:false,..ExtrudeOptions::default()
    }}}
}
#[derive(Clone,Debug,PartialEq)]
pub struct TextGeometry(BufferGeometry);
impl Deref for TextGeometry{type Target=BufferGeometry;fn deref(&self)->&BufferGeometry{&self.0}}
impl DerefMut for TextGeometry{fn deref_mut(&mut self)->&mut BufferGeometry{&mut self.0}}
impl From<TextGeometry> for BufferGeometry{fn from(v:TextGeometry)->Self{v.0}}
impl TextGeometry{
    pub fn new(text:&str,font:&Font,options:TextGeometryOptions)->Result<Self,FontError>{
        let shapes=font.generate_shapes_sampled(text,options.size,options.direction,options.extrusion.curve_segments)?;
        Ok(Self(ExtrudeGeometry::try_from_shapes(&shapes,options.extrusion)?.into()))
    }
    /// Retains cap/side material groups. Font with only empty outlines, like
    /// ordinary empty geometry, returns an explicit error.
    pub fn new_grouped(text:&str,font:&Font,options:TextGeometryOptions)->Result<BufferGeometryData,FontError>{
        let shapes=font.generate_shapes_sampled(text,options.size,options.direction,options.extrusion.curve_segments)?;
        Ok(ExtrudeGeometry::try_from_shapes_grouped(&shapes,options.extrusion)?)
    }
}

mod ttf;
pub use ttf::TTFLoader;

impl Font {
    /// Serialize native design-unit outlines into the local typeface JSON
    /// interchange subset. No invented glyph bounds or discarded hinting data
    /// are reconstructed. Floating-point authoring coordinates round-trip
    /// without the original JS TTF conversion's fixed 1000-unit rounding.
    pub fn to_typeface_json(&self)->Result<String,FontError>{
        use std::fmt::Write as _;
        let quote=crate::three_json::quote;
        let finite=|v:f64|if v.is_finite(){Ok(v)}else{Err(FontError::InvalidParameter)};
        if self.family_name.len()>4096||self.glyphs.len()>100_000||
            finite(self.resolution)?<=0.0||finite(self.y_max)?<finite(self.y_min)?||
            finite(self.underline_thickness)?<0.0{return Err(FontError::InvalidParameter);}
        let mut out=String::new();
        write!(out,"{{\"familyName\":{},\"resolution\":{:e},\"boundingBox\":{{\"yMin\":{:e},\"yMax\":{:e}}},\"underlineThickness\":{:e}",
            quote(&self.family_name),self.resolution,self.y_min,self.y_max,self.underline_thickness)
            .map_err(|_|FontError::TooLarge)?;
        if let Some(v)=self.ascender{write!(out,",\"ascender\":{:e}",finite(v)?).map_err(|_|FontError::TooLarge)?;}
        out.push_str(",\"glyphs\":{");
        let mut commands=0usize;
        for(i,(&c,g))in self.glyphs.iter().enumerate(){
            commands=commands.checked_add(g.outline.len()).filter(|&n|n<=1_000_000).ok_or(FontError::TooLarge)?;
            if i!=0{out.push(',');}
            write!(out,"{}:{{\"ha\":{:e},\"o\":\"",quote(&c.to_string()),finite(g.advance)?).map_err(|_|FontError::TooLarge)?;
            for (j,command) in g.outline.iter().enumerate(){
                if j!=0{out.push(' ');}
                let mut pair=|code:&str,p:[f64;2]|->Result<(),FontError>{
                    write!(out,"{code} {:e} {:e}",finite(p[0])?,finite(p[1])?).map_err(|_|FontError::TooLarge)
                };
                match *command{
                    Outline::Move(p)=>pair("m",p)?,
                    Outline::Line(p)=>pair("l",p)?,
                    Outline::Quadratic{end,control}=>{pair("q",end)?;pair("",control)?;}
                    Outline::Cubic{end,first,second}=>{pair("b",end)?;pair("",first)?;pair("",second)?;}
                    Outline::Close=>out.push('z'),
                }
                if out.len()>32*1024*1024{return Err(FontError::TooLarge);}
            }
            out.push_str("\"}");
        }
        out.push_str("}}");
        if out.len()>32*1024*1024{return Err(FontError::TooLarge);}
        Ok(out)
    }
}

impl TextGeometry {
    /// The r188 extrudePath analogue: use text outlines as the swept section.
    /// Bevel is incompatible with path extrusion and is explicitly rejected;
    /// depth is replaced by the supplied path. The closed-path variant is a
    /// native extension with no end caps and welded UV-seam normals.
    pub fn new_on_curve(
        text:&str,font:&Font,options:TextGeometryOptions,path:&impl crate::Curve3,closed:bool,
    )->Result<Self,FontError>{
        let extrusion=options.extrusion;
        if extrusion.bevel_enabled||extrusion.bevel_offset!=0.0{
            return Err(FontError::Unsupported("bevel path extrusion"));
        }
        let shapes=font.generate_shapes_sampled(text,options.size,options.direction,extrusion.curve_segments)?;
        let g=if closed{ExtrudeGeometry::try_from_shapes_closed_curve(&shapes,path,extrusion.steps,extrusion.curve_segments)?}
            else{ExtrudeGeometry::try_from_shapes_curve(&shapes,path,extrusion.steps,extrusion.curve_segments)?};
        Ok(Self(g.into()))
    }
    pub fn new_grouped_on_curve(
        text:&str,font:&Font,options:TextGeometryOptions,path:&impl crate::Curve3,closed:bool,
    )->Result<BufferGeometryData,FontError>{
        let extrusion=options.extrusion;
        if extrusion.bevel_enabled||extrusion.bevel_offset!=0.0{
            return Err(FontError::Unsupported("bevel path extrusion"));
        }
        let shapes=font.generate_shapes_sampled(text,options.size,options.direction,extrusion.curve_segments)?;
        Ok(if closed{ExtrudeGeometry::try_from_shapes_closed_curve_grouped(&shapes,path,extrusion.steps,extrusion.curve_segments)?}
            else{ExtrudeGeometry::try_from_shapes_curve_grouped(&shapes,path,extrusion.steps,extrusion.curve_segments)?})
    }
}

mod typeface_json;
