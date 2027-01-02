//! Bounded static SVG path/shape import for modeling; not a browser, XML
//! general-purpose engine, external-resource resolver or text renderer.
//! References: SVG2 path/transform/fill-rule contracts and r188 SVGLoader.
use crate::{Color,CurveError,GeometryError,Loader,LoaderError,Matrix3,Path,Shape,ShapePath,Vector2,Vector3};
use std::{collections::BTreeMap,fmt};
const MAX_BYTES:usize=8*1024*1024;
const MAX_NODES:usize=4096;
const MAX_DEPTH:usize=64;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum SvgError{Malformed,Limit,Unsupported(&'static str),Geometry(GeometryError),Curve(CurveError)}
impl fmt::Display for SvgError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"SVG error: {self:?}")}}
impl std::error::Error for SvgError{}
impl From<GeometryError> for SvgError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}
impl From<CurveError> for SvgError{fn from(e:CurveError)->Self{Self::Curve(e)}}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum SvgFillRule{#[default] NonZero,EvenOdd}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum SvgLineJoin{#[default] Miter,Bevel,Round}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum SvgLineCap{#[default] Butt,Square,Round}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SvgStrokeStyle{pub color:Color,pub width:f32,pub opacity:f32,pub line_join:SvgLineJoin,pub line_cap:SvgLineCap,pub miter_limit:f32}
impl Default for SvgStrokeStyle{
    fn default()->Self{Self{color:Color::BLACK,width:1.0,opacity:1.0,line_join:SvgLineJoin::Miter,line_cap:SvgLineCap::Butt,miter_limit:4.0}}
}
impl SvgStrokeStyle{
    fn validate(self)->Result<(),SvgError>{
        if !self.color.is_finite()||!self.width.is_finite()||self.width<0.0||!(0.0..=1.0).contains(&self.opacity)||!self.miter_limit.is_finite()||self.miter_limit<1.0{return Err(SvgError::Malformed);}Ok(())
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct SvgPath{pub path:ShapePath,pub transform:Matrix3,pub fill:Option<Color>,pub opacity:f32,pub fill_rule:SvgFillRule,pub stroke:Option<SvgStrokeStyle>}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct SvgDocument{pub paths:Vec<SvgPath>,pub view_box:Option<[f32;4]>,pub width:Option<f32>,pub height:Option<f32>}
#[derive(Clone,Copy,Debug,Default)]
pub struct SVGLoader;
#[derive(Clone,Copy)]
struct State{matrix:Matrix3,fill:Option<Color>,opacity:f32,fill_opacity:f32,rule:SvgFillRule,visible:bool,stroke:Option<Color>,stroke_style:SvgStrokeStyle}
impl Default for State{fn default()->Self{Self{matrix:Matrix3::new(),fill:Some(Color::BLACK),opacity:1.0,fill_opacity:1.0,rule:SvgFillRule::NonZero,visible:true,stroke:None,stroke_style:SvgStrokeStyle::default()}}}
fn numbers(text:&str)->Result<Vec<f32>,SvgError>{
    let b=text.as_bytes();let mut at=0usize;let mut out=Vec::new();
    while at<b.len(){
        while at<b.len()&&(b[at].is_ascii_whitespace()||b[at]==b','){at+=1;}
        if at==b.len(){break;}let start=at;
        if matches!(b[at],b'+'|b'-'){at+=1;}
        let mut digits=0;
        while at<b.len()&&b[at].is_ascii_digit(){at+=1;digits+=1;}
        if b.get(at)==Some(&b'.'){at+=1;while at<b.len()&&b[at].is_ascii_digit(){at+=1;digits+=1;}}
        if digits==0{return Err(SvgError::Malformed);}
        if b.get(at).is_some_and(|v|matches!(*v,b'e'|b'E')){
            at+=1;if b.get(at).is_some_and(|v|matches!(*v,b'+'|b'-')){at+=1;}
            let exp=at;while at<b.len()&&b[at].is_ascii_digit(){at+=1;}if at==exp{return Err(SvgError::Malformed);}
        }
        let v=text[start..at].parse::<f32>().map_err(|_|SvgError::Malformed)?;if !v.is_finite(){return Err(SvgError::Malformed);}
        if out.len()>=8192{return Err(SvgError::Limit);}out.push(v);
    }
    Ok(out)
}
fn scalar(value:&str)->Result<f32,SvgError>{
    let value=value.trim();let value=value.strip_suffix("px").unwrap_or(value).trim();let n=numbers(value)?;
    if n.len()!=1{return Err(SvgError::Malformed);}Ok(n[0])
}
fn transform(text:&str)->Result<Matrix3,SvgError>{
    let mut remaining=text.trim();let mut out=Matrix3::new();let mut count=0;
    while !remaining.is_empty(){
        count+=1;if count>256{return Err(SvgError::Limit);}
        let open=remaining.find('(').ok_or(SvgError::Malformed)?;let name=remaining[..open].trim();
        let close=remaining[open+1..].find(')').ok_or(SvgError::Malformed)?+open+1;
        let v=numbers(&remaining[open+1..close])?;
        let next=match(name,v.as_slice()){
          ("matrix",[a,b,c,d,e,f])=>Matrix3::from_rows([[*a,*c,*e],[*b,*d,*f],[0.0,0.0,1.0]]),
          ("translate",[x])=>Matrix3::make_translation(*x,0.0),
          ("translate",[x,y])=>Matrix3::make_translation(*x,*y),
          ("scale",[x])=>Matrix3::make_scale(*x,*x),
          ("scale",[x,y])=>Matrix3::make_scale(*x,*y),
          ("rotate",[a])=>Matrix3::make_rotation(a.to_radians()),
          ("rotate",[a,x,y])=>Matrix3::make_translation(*x,*y).multiplied(Matrix3::make_rotation(a.to_radians())).multiplied(Matrix3::make_translation(-*x,-*y)),
          ("skewX",[a])=>Matrix3::from_rows([[1.0,a.to_radians().tan(),0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]]),
          ("skewY",[a])=>Matrix3::from_rows([[1.0,0.0,0.0],[a.to_radians().tan(),1.0,0.0],[0.0,0.0,1.0]]),
          _=>return Err(SvgError::Unsupported("SVG transform")),
        };
        out=out.multiplied(next);
        if !out.elements.iter().all(|x|x.is_finite()){return Err(SvgError::Malformed);}
        remaining=remaining[close+1..].trim_start_matches(|c:char|c.is_ascii_whitespace()||c==',');
    }Ok(out)
}
fn style(state:&mut State,key:&str,value:&str)->Result<(),SvgError>{
    match key{
        "fill"=>state.fill=if value.trim()=="none"{None}else{Some(Color::from_style(value).map_err(|_|SvgError::Unsupported("SVG fill color"))?)},
        "fill-rule"=>state.rule=match value.trim(){"nonzero"=>SvgFillRule::NonZero,"evenodd"=>SvgFillRule::EvenOdd,_=>return Err(SvgError::Malformed)},
        "opacity"=>{let a=scalar(value)?;if !(0.0..=1.0).contains(&a){return Err(SvgError::Malformed);}state.opacity*=a;}
        "fill-opacity"=>{let a=scalar(value)?;if !(0.0..=1.0).contains(&a){return Err(SvgError::Malformed);}state.fill_opacity=a;}
        "display"=>if value.trim()=="none"{state.visible=false;}else if value.trim()!="inline"{return Err(SvgError::Unsupported("SVG display"));},
        "visibility"=>if value.trim()=="hidden"{state.visible=false;}else if value.trim()!="visible"{return Err(SvgError::Unsupported("SVG visibility"));},
        "stroke"=>state.stroke=if value.trim()=="none"{None}else{Some(Color::from_style(value).map_err(|_|SvgError::Unsupported("SVG stroke color"))?)},
        "stroke-width"=>{let v=scalar(value)?;if v<0.0{return Err(SvgError::Malformed);}state.stroke_style.width=v;}
        "stroke-opacity"=>{let v=scalar(value)?;if !(0.0..=1.0).contains(&v){return Err(SvgError::Malformed);}state.stroke_style.opacity=v;}
        "stroke-linejoin"=>state.stroke_style.line_join=match value.trim(){"miter"=>SvgLineJoin::Miter,"bevel"=>SvgLineJoin::Bevel,"round"=>SvgLineJoin::Round,_=>return Err(SvgError::Unsupported("SVG stroke linejoin"))},
        "stroke-linecap"=>state.stroke_style.line_cap=match value.trim(){"butt"=>SvgLineCap::Butt,"square"=>SvgLineCap::Square,"round"=>SvgLineCap::Round,_=>return Err(SvgError::Malformed)},
        "stroke-miterlimit"=>{let v=scalar(value)?;if v<1.0{return Err(SvgError::Malformed);}state.stroke_style.miter_limit=v;}
        "stroke-dasharray"=>if value.trim()!="none"{return Err(SvgError::Unsupported("SVG dashed stroke"));},
        "stroke-dashoffset"=>if scalar(value)?!=0.0{return Err(SvgError::Unsupported("SVG stroke dash offset"));},
        "vector-effect"=>if value.trim()!="none"{return Err(SvgError::Unsupported("SVG non-scaling stroke"));},
        _=>return Err(SvgError::Unsupported("SVG style property")),
    }Ok(())
}
fn apply_state(parent:State,attrs:&BTreeMap<String,String>)->Result<State,SvgError>{
    let mut out=parent;
    if let Some(v)=attrs.get("transform"){out.matrix=parent.matrix.multiplied(transform(v)?);}
    // Presentation attributes are overridden by the inline style declaration.
    let mut styles=BTreeMap::new();
    for key in ["fill","fill-rule","opacity","fill-opacity","display","visibility","stroke","stroke-width","stroke-opacity","stroke-linejoin","stroke-linecap","stroke-miterlimit","stroke-dasharray","stroke-dashoffset","vector-effect"]{
        if let Some(v)=attrs.get(key){styles.insert(key.to_owned(),v.clone());}
    }
    if let Some(v)=attrs.get("style"){for declaration in v.split(';'){
        if declaration.trim().is_empty(){continue;}
        let(key,value)=declaration.split_once(':').ok_or(SvgError::Malformed)?;
        styles.insert(key.trim().to_owned(),value.trim().to_owned());
    }}
    for(k,v)in styles{style(&mut out,&k,&v)?;}
    Ok(out)
}
fn attribute_check(tag:&str,attrs:&BTreeMap<String,String>)->Result<(),SvgError>{
    for key in attrs.keys(){
        if matches!(key.as_str(),"id"|"fill"|"fill-rule"|"opacity"|"fill-opacity"|"display"|"visibility"|"stroke"|"stroke-width"|"stroke-opacity"|"stroke-linejoin"|"stroke-linecap"|"stroke-miterlimit"|"stroke-dasharray"|"stroke-dashoffset"|"vector-effect"|"style"|"transform"){continue;}
        let valid=match tag{
            "svg"=>matches!(key.as_str(),"xmlns"|"xmlns:xlink"|"version"|"viewBox"|"width"|"height"|"preserveAspectRatio"),
            "path"=>key=="d","rect"=>matches!(key.as_str(),"x"|"y"|"width"|"height"|"rx"|"ry"),
            "circle"=>matches!(key.as_str(),"cx"|"cy"|"r"),"ellipse"=>matches!(key.as_str(),"cx"|"cy"|"rx"|"ry"),
            "line"=>matches!(key.as_str(),"x1"|"y1"|"x2"|"y2"),"polygon"|"polyline"=>key=="points","g"=>false,_=>false,
        };
        if !valid{return Err(SvgError::Unsupported("SVG attribute"));}
    }Ok(())
}
fn primitive(tag:&str,attrs:&BTreeMap<String,String>)->Result<ShapePath,SvgError>{
    let num=|key:&str,default:f32|attrs.get(key).map_or(Ok(default),|v|scalar(v));
    if tag=="path"{return crate::svg_path_data::parse_path_data(attrs.get("d").ok_or(SvgError::Malformed)?);}
    let mut out=ShapePath::new();
    match tag{
        "rect"=>{
            let x=num("x",0.0)?;let y=num("y",0.0)?;let w=num("width",0.0)?;let h=num("height",0.0)?;
            if w<=0.0||h<=0.0{return Err(SvgError::Malformed);}
            let mut rx=num("rx",0.0)?;let mut ry=num("ry",0.0)?;
            if attrs.contains_key("rx")&&!attrs.contains_key("ry"){ry=rx;}else if attrs.contains_key("ry")&&!attrs.contains_key("rx"){rx=ry;}
            if rx<0.0||ry<0.0{return Err(SvgError::Malformed);}rx=rx.min(w*0.5);ry=ry.min(h*0.5);
            if rx==0.0||ry==0.0{out.move_to(x,y);out.line_to(x+w,y)?;out.line_to(x+w,y+h)?;out.line_to(x,y+h)?;}
            else{
                // Endpoint-preserving cubic quarter-ellipse approximation.
                let k=0.552_284_8f32;let kx=k*rx;let ky=k*ry;
                out.move_to(x+rx,y);out.line_to(x+w-rx,y)?;
                out.bezier_curve_to(x+w-rx+kx,y,x+w,y+ry-ky,x+w,y+ry)?;
                out.line_to(x+w,y+h-ry)?;
                out.bezier_curve_to(x+w,y+h-ry+ky,x+w-rx+kx,y+h,x+w-rx,y+h)?;
                out.line_to(x+rx,y+h)?;
                out.bezier_curve_to(x+rx-kx,y+h,x,y+h-ry+ky,x,y+h-ry)?;
                out.line_to(x,y+ry)?;
                out.bezier_curve_to(x,y+ry-ky,x+rx-kx,y,x+rx,y)?;
            }
            out.sub_paths.last_mut().ok_or(SvgError::Malformed)?.close_path();
        }
        "circle"|"ellipse"=>{
            let x=num("cx",0.0)?;let y=num("cy",0.0)?;
            let(rx,ry)=if tag=="circle"{let r=num("r",0.0)?;(r,r)}else{(num("rx",0.0)?,num("ry",0.0)?)};
            if rx<=0.0||ry<=0.0{return Err(SvgError::Malformed);}
            let mut p=Path::new();p.absellipse(x,y,rx,ry,0.0,std::f32::consts::TAU,false,0.0);out.sub_paths.push(p);
        }
        "line"=>{out.move_to(num("x1",0.0)?,num("y1",0.0)?);out.line_to(num("x2",0.0)?,num("y2",0.0)?)?;}
        "polygon"|"polyline"=>{
            let values=numbers(attrs.get("points").ok_or(SvgError::Malformed)?)?;
            if values.len()<4||values.len()%2!=0{return Err(SvgError::Malformed);}
            out.move_to(values[0],values[1]);for p in values[2..].chunks_exact(2){out.line_to(p[0],p[1])?;}
            if tag=="polygon"{out.sub_paths.last_mut().ok_or(SvgError::Malformed)?.close_path();}
        }
        _=>return Err(SvgError::Unsupported("SVG element")),
    }Ok(out)
}
struct Xml<'a>{text:&'a str,at:usize}
impl<'a> Xml<'a>{
    fn skip_space(&mut self){let b=self.text.as_bytes();while self.at<b.len()&&b[self.at].is_ascii_whitespace(){self.at+=1;}}
    fn eat(&mut self,prefix:&str)->bool{if self.text[self.at..].starts_with(prefix){self.at+=prefix.len();true}else{false}}
    fn name(&mut self)->Result<String,SvgError>{
        let start=self.at;let b=self.text.as_bytes();
        while self.at<b.len()&&(b[self.at].is_ascii_alphanumeric()||matches!(b[self.at],b'_'|b'-'|b':'|b'.')){self.at+=1;}
        if start==self.at||self.at-start>256{return Err(SvgError::Malformed);}Ok(self.text[start..self.at].to_owned())
    }
    fn attrs(&mut self)->Result<(BTreeMap<String,String>,bool),SvgError>{
        let mut attrs=BTreeMap::new();loop{
            self.skip_space();if self.eat("/>"){return Ok((attrs,true));}if self.eat(">"){return Ok((attrs,false));}
            let key=self.name()?;self.skip_space();if !self.eat("="){return Err(SvgError::Malformed);}self.skip_space();
            let quote=*self.text.as_bytes().get(self.at).ok_or(SvgError::Malformed)?;if !matches!(quote,b'\''|b'"'){return Err(SvgError::Malformed);}self.at+=1;
            let start=self.at;
            let length=self.text.as_bytes()[start..].iter().position(|&v|v==quote).ok_or(SvgError::Malformed)?;
            self.at=start+length+1;let value=&self.text[start..start+length];
            if value.contains('&')||value.contains('<'){return Err(SvgError::Unsupported("XML entity/markup in attribute"));}
            if attrs.len()>=128||attrs.insert(key,value.to_owned()).is_some(){return Err(SvgError::Limit);}
        }
    }
    fn skip_until(&mut self,end:&str)->Result<(),SvgError>{let n=self.text[self.at..].find(end).ok_or(SvgError::Malformed)?;self.at+=n+end.len();Ok(())}
}
impl SVGLoader{
    pub fn new()->Self{Self}
    pub fn parse_path_data(&self,text:&str)->Result<ShapePath,SvgError>{crate::svg_path_data::parse_path_data(text)}
    /// Supported static document subset: svg/g/path/rect/circle/ellipse/line/
    /// polygon/polyline with solid fill/stroke styles and 2D transforms.
    /// XML declarations and comments may be skipped. External entities,
    /// scripts, stylesheets, fonts, gradients, use, masks, images, CSS
    /// classes, dashed/non-scaling strokes remain unsupported; viewBox
    /// metadata is retained, not applied.
    pub fn parse(&self,bytes:&[u8])->Result<SvgDocument,SvgError>{
        if bytes.len()>MAX_BYTES{return Err(SvgError::Limit);}
        let text=std::str::from_utf8(bytes).map_err(|_|SvgError::Malformed)?;
        let text=text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut xml=Xml{text,at:0};let mut stack:Vec<(String,State)>=Vec::new();
        let mut result=SvgDocument::default();let mut seen_root=false;let mut closed=false;let mut nodes=0usize;
        while xml.at<text.len(){
            xml.skip_space();if xml.at==text.len(){break;}
            if xml.eat("<!--"){xml.skip_until("-->")?;continue;}
            if xml.eat("<?xml"){if seen_root{return Err(SvgError::Malformed);}xml.skip_until("?>")?;continue;}
            if xml.eat("</"){
                let tag=xml.name()?;xml.skip_space();if !xml.eat(">"){return Err(SvgError::Malformed);}
                let(open,_)=stack.pop().ok_or(SvgError::Malformed)?;if open!=tag{return Err(SvgError::Malformed);}if tag=="svg"{closed=true;}continue;
            }
            if !xml.eat("<"){return Err(SvgError::Unsupported("SVG text content"));}
            if closed||stack.last().is_some_and(|(tag,_)|tag!="svg"&&tag!="g"){return Err(SvgError::Malformed);}
            let tag=xml.name()?;let(attrs,self_closing)=xml.attrs()?;attribute_check(&tag,&attrs)?;
            nodes+=1;if nodes>MAX_NODES||stack.len()>=MAX_DEPTH{return Err(SvgError::Limit);}
            let parent=stack.last().map_or(State::default(),|(_,s)|*s);let state=apply_state(parent,&attrs)?;
            if tag=="svg"{
                if seen_root||!stack.is_empty(){return Err(SvgError::Unsupported("nested SVG viewport"));}seen_root=true;
                if let Some(v)=attrs.get("viewBox"){let v=numbers(v)?;if v.len()!=4||v[2]<=0.0||v[3]<=0.0{return Err(SvgError::Malformed);}result.view_box=Some([v[0],v[1],v[2],v[3]]);}
                result.width=attrs.get("width").map(|v|scalar(v)).transpose()?;
                result.height=attrs.get("height").map(|v|scalar(v)).transpose()?;
                if result.width.is_some_and(|v|v<=0.0)||result.height.is_some_and(|v|v<=0.0){return Err(SvgError::Malformed);}
                if attrs.get("preserveAspectRatio").is_some_and(|v|v!="xMidYMid meet"){return Err(SvgError::Unsupported("SVG viewport alignment"));}
                if self_closing{closed=true;}
            }else{
                if !seen_root||stack.is_empty(){return Err(SvgError::Malformed);}
                if tag!="g"{
                    let path=primitive(&tag,&attrs)?;
                    if state.visible{
                        let stroke=state.stroke.map(|color|SvgStrokeStyle{color,opacity:state.opacity*state.stroke_style.opacity,..state.stroke_style});
                        if let Some(style)=stroke{style.validate()?;}
                        result.paths.push(SvgPath{path,transform:state.matrix,fill:state.fill,opacity:state.opacity*state.fill_opacity,fill_rule:state.rule,stroke});
                    }
                }
            }
            if !self_closing{stack.push((tag,state));}
        }
        if !seen_root||!closed||!stack.is_empty(){return Err(SvgError::Malformed);}Ok(result)
    }
}
impl Loader for SVGLoader{
    type Output=SvgDocument;
    fn parse(&self,bytes:&[u8])->Result<SvgDocument,LoaderError>{SVGLoader::parse(self,bytes).map_err(|e|match e{SvgError::Limit=>LoaderError::Limit,SvgError::Unsupported(_)=>LoaderError::Unsupported{line:0},_=>LoaderError::Malformed{line:0}})}
}
fn signed_area(p:&[Vector2])->f64{
    p.iter().enumerate().map(|(i,a)|{let b=p[(i+1)%p.len()];a.x as f64*b.y as f64-a.y as f64*b.x as f64}).sum::<f64>()*0.5
}
fn turn(a:Vector2,b:Vector2,c:Vector2)->f64{(b.x as f64-a.x as f64)*(c.y as f64-a.y as f64)-(b.y as f64-a.y as f64)*(c.x as f64-a.x as f64)}
fn contains(ring:&[Vector2],p:Vector2)->bool{
    let mut inside=false;
    for(i,&a)in ring.iter().enumerate(){let b=ring[(i+1)%ring.len()];
        if (a.y>p.y)!=(b.y>p.y)&&(p.x as f64)<a.x as f64+(b.x as f64-a.x as f64)*(p.y as f64-a.y as f64)/(b.y as f64-a.y as f64){inside=!inside;}
    }inside
}
fn edge_hit(a:Vector2,b:Vector2,c:Vector2,d:Vector2)->bool{
    let t=[turn(a,b,c),turn(a,b,d),turn(c,d,a),turn(c,d,b)];
    let on=|a:Vector2,b:Vector2,p:Vector2|p.x>=a.x.min(b.x)&&p.x<=a.x.max(b.x)&&p.y>=a.y.min(b.y)&&p.y<=a.y.max(b.y);
    (t[0]==0.0&&on(a,b,c))||(t[1]==0.0&&on(a,b,d))||(t[2]==0.0&&on(c,d,a))||(t[3]==0.0&&on(c,d,b))
        ||(t[0]>0.0)!=(t[1]>0.0)&&(t[2]>0.0)!=(t[3]>0.0)
}
fn ring_path(points:&[Vector2])->Path{
    let mut path=Path::new();path.move_to(points[0].x,points[0].y);
    for p in &points[1..]{path.line_to(p.x,p.y);}path.close_path();path
}
impl SvgPath{
    /// Convert filled contours to normalized shape records after sampling
    /// authored curves and applying the SVG affine transform. Nonzero winding
    /// ignores contours that do not change filled state; even-odd alternates.
    /// Intersecting/touching contours explicitly reject rather than treating
    /// independent polygon fills as a Boolean union.
    pub fn to_shapes(&self,divisions:usize)->Result<Vec<Shape>,SvgError>{
        if self.fill.is_none(){return Ok(Vec::new());}
        if self.path.sub_paths.len()>256{return Err(SvgError::Limit);}
        let mut budget=0usize;let mut rings:Vec<Vec<Vector2>>=Vec::new();
        for path in &self.path.sub_paths{
            let mut p=path.get_points(divisions)?;
            budget=budget.checked_add(p.len()).filter(|&n|n<=4096).ok_or(SvgError::Limit)?;
            for v in &mut p{
                let q=self.transform.transform_vector(Vector3::new(v.x,v.y,1.0));
                if !q.is_finite()||q.z!=1.0{return Err(SvgError::Malformed);}*v=Vector2::new(q.x,q.y);
            }
            p.dedup();if p.first()==p.last(){let _=p.pop();}
            if p.len()<3{continue;}
            // A line/point has no fill. A noncollinear zero-area contour may
            // be self-intersecting and cannot be silently discarded.
            if signed_area(&p)==0.0{
                if p.iter().all(|q|turn(p[0],p[1],*q)==0.0){continue;}
                return Err(SvgError::Unsupported("zero-area noncollinear SVG contour"));
            }
            for i in 0..p.len(){for j in i+1..p.len(){
                if j==i+1||i==0&&j==p.len()-1{continue;}
                if edge_hit(p[i],p[(i+1)%p.len()],p[j],p[(j+1)%p.len()]){return Err(SvgError::Unsupported("self-intersecting SVG contour"));}
            }}
            for other in &rings{for (i,&a)in p.iter().enumerate(){for(j,&b)in other.iter().enumerate(){
                if edge_hit(a,p[(i+1)%p.len()],b,other[(j+1)%other.len()]){return Err(SvgError::Unsupported("touching or intersecting SVG contours"));}
            }}}
            rings.push(p);
        }
        let areas:Vec<_>=rings.iter().map(|p|signed_area(p)).collect();
        let mut order:Vec<_>=(0..rings.len()).collect();order.sort_by(|&a,&b|areas[b].abs().total_cmp(&areas[a].abs()));
        let mut outer=vec![None::<usize>;rings.len()];let mut winding=vec![0i32;rings.len()];let mut filled=vec![false;rings.len()];
        let mut result:Vec<Shape>=Vec::new();
        for (pos,&i)in order.iter().enumerate(){
            let parent=order[..pos].iter().copied().filter(|&j|contains(&rings[j],rings[i][0]))
                .min_by(|&a,&b|areas[a].abs().total_cmp(&areas[b].abs()));
            let before=parent.is_some_and(|j|filled[j]);let prior=parent.map_or(0,|j|winding[j]);
            winding[i]=prior+if areas[i]>0.0{1}else{-1};
            filled[i]=match self.fill_rule{SvgFillRule::NonZero=>winding[i]!=0,SvgFillRule::EvenOdd=>!before};
            match (before,filled[i]){
                (false,true)=>{outer[i]=Some(result.len());result.push(Shape{contour:ring_path(&rings[i]),holes:Vec::new()});}
                (true,false)=>{let target=parent.and_then(|j|outer[j]).ok_or(SvgError::Malformed)?;result[target].holes.push(ring_path(&rings[i]));}
                (true,true)=>{outer[i]=parent.and_then(|j|outer[j]);}
                (false,false)=>{},
            }
        }
        Ok(result)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct SvgFilledShape{pub shape:Shape,pub color:Color,pub opacity:f32}
impl SvgDocument{
    pub fn filled_shapes(&self,divisions:usize)->Result<Vec<SvgFilledShape>,SvgError>{
        let mut out=Vec::new();
        for path in &self.paths{if let Some(color)=path.fill{
            for shape in path.to_shapes(divisions)?{
                if out.len()>=MAX_NODES{return Err(SvgError::Limit);}
                out.push(SvgFilledShape{shape,color,opacity:path.opacity});
            }
        }}Ok(out)
    }
}

fn svg_material(color:Color,opacity:f32)->Result<crate::MeshStandardMaterial,SvgError>{
    if !color.is_finite()||!(0.0..=1.0).contains(&opacity){return Err(SvgError::Malformed);}
    Ok(crate::MeshStandardMaterial{
        color,opacity,transparent:true,double_sided:true,model:crate::MaterialModel::Basic,
        options:crate::MaterialOptions{side:crate::MaterialSide::Double,depth_write:false,..Default::default()},..Default::default()
    })
}
fn stroke_add(a:Vector2,b:Vector2)->Vector2{Vector2::new(a.x+b.x,a.y+b.y)}
fn stroke_sub(a:Vector2,b:Vector2)->Vector2{Vector2::new(a.x-b.x,a.y-b.y)}
fn stroke_scale(v:Vector2,s:f32)->Vector2{Vector2::new(v.x*s,v.y*s)}
fn stroke_cross(a:Vector2,b:Vector2)->f32{a.x*b.y-a.y*b.x}
#[derive(Clone,Copy)]
struct StrokeVertex{p:Vector2,uv:Vector2}
fn sv(p:Vector2,u:f32,v:f32)->StrokeVertex{StrokeVertex{p,uv:Vector2::new(u,v)}}
fn stroke_triangle(g:&mut crate::BufferGeometry,mut v:[StrokeVertex;3])->Result<(),SvgError>{
    if v.iter().any(|v|!v.p.is_finite()||!v.uv.is_finite()){return Err(SvgError::Malformed);}
    let a=turn(v[0].p,v[1].p,v[2].p);
    if !a.is_finite(){return Err(SvgError::Malformed);}
    if a==0.0{return Ok(());}
    if a<0.0{v.swap(1,2);}
    if g.positions.len()>1_000_000-3{return Err(SvgError::Limit);}
    for v in v{
        g.indices.push(g.positions.len() as u32);g.positions.push(Vector3::new(v.p.x,v.p.y,0.0));g.normals.push(Vector3::Z);g.uvs.push(v.uv);
    }Ok(())
}
fn stroke_fan(
    g:&mut crate::BufferGeometry,anchor:StrokeVertex,center:Vector2,a:StrokeVertex,b:StrokeVertex,sweep:f32,arc_divisions:usize,
)->Result<(),SvgError>{
    let start=stroke_sub(a.p,center);let radius=start.length();let angle=start.y.atan2(start.x);
    let count=((sweep.abs()/std::f32::consts::PI)*arc_divisions as f32).ceil().max(1.0) as usize;
    let mut prev=a;
    for j in 1..=count{
        let t=j as f32/count as f32;
        let next=if j==count{b}else{
            let (sin,cos)=(angle+sweep*t).sin_cos();
            StrokeVertex{p:stroke_add(center,Vector2::new(cos*radius,sin*radius)),uv:a.uv.lerp(b.uv,t)}
        };
        stroke_triangle(g,[anchor,prev,next])?;prev=next;
    }Ok(())
}
impl SVGLoader{
    /// Basic solid fill/stroke material helpers. These use the r188
    /// transparent double-sided, depth-write-disabled SVG material policy.
    pub fn create_fill_material(path:&SvgPath)->Result<Option<crate::MeshStandardMaterial>,SvgError>{
        path.fill.map(|color|svg_material(color,path.opacity)).transpose()
    }
    pub fn create_stroke_material(path:&SvgPath)->Result<Option<crate::MeshStandardMaterial>,SvgError>{
        path.stroke.map(|style|svg_material(style.color,style.opacity)).transpose()
    }
    pub fn get_stroke_style(width:f32,color:Color,line_join:SvgLineJoin,line_cap:SvgLineCap,miter_limit:f32)->Result<SvgStrokeStyle,SvgError>{
        let style=SvgStrokeStyle{width,color,line_join,line_cap,miter_limit,opacity:1.0};style.validate()?;Ok(style)
    }
    /// Ordinary non-self-crossing open/closed centerline stroke geometry.
    /// Supports miter (limited, bevel fallback), bevel and round joins;
    /// butt, square and round caps. UV0 follows centerline arclength and
    /// width. Tight/reversing segments and intersecting centerlines reject;
    /// no exact union of overlapping wide strokes, dashes, or gradients.
    pub fn points_to_stroke(points:&[Vector2],style:&SvgStrokeStyle,arc_divisions:usize,min_distance:f32)->Result<Option<crate::BufferGeometry>,SvgError>{
        style.validate()?;
        if points.len()>4096||!(1..=64).contains(&arc_divisions){return Err(SvgError::Limit);}
        if !min_distance.is_finite()||min_distance<0.0||points.iter().any(|p|!p.is_finite()){return Err(SvgError::Malformed);}
        if style.width==0.0{return Ok(None);}
        let mut p=Vec::<Vector2>::with_capacity(points.len());
        for &v in points{if p.last().is_none_or(|q|q.distance_to(v)>min_distance){p.push(v);}}
        let closed=p.len()>2&&p[0].distance_to(p[p.len()-1])<=min_distance;
        if closed{p.pop();}
        if p.len()<2||closed&&p.len()<3{return Ok(None);}
        let n=p.len();let segments=if closed{n}else{n-1};
        let mut dirs=Vec::with_capacity(segments);let mut normal=Vec::with_capacity(segments);let mut distance=vec![0.0f64];
        let mut begin=Vec::with_capacity(segments);let mut end=Vec::with_capacity(segments);let half=style.width*0.5;
        for i in 0..segments{
            let j=(i+1)%n;let delta=stroke_sub(p[j],p[i]);let len=delta.length();
            if !len.is_finite()||len<=0.0{return Err(SvgError::Malformed);}
            let direction=stroke_scale(delta,1.0/len);let left=Vector2::new(-direction.y,direction.x);let offset=stroke_scale(left,half);
            dirs.push(direction);normal.push(left);distance.push(distance[i]+f64::from(len));
            begin.push([stroke_add(p[i],offset),stroke_sub(p[i],offset)]);
            end.push([stroke_add(p[j],offset),stroke_sub(p[j],offset)]);
        }
        // Adjacent segments share endpoints; other contact is outside the
        // ordinary simple centerline stroke subset.
        for i in 0..segments{for j in i+1..segments{
            if j==i+1||closed&&i==0&&j+1==segments{continue;}
            if edge_hit(p[i],p[(i+1)%n],p[j],p[(j+1)%n]){return Err(SvgError::Unsupported("self-intersecting stroke centerline"));}
        }}
        let total=*distance.last().ok_or(SvgError::Malformed)?;if !total.is_finite()||total<=0.0{return Err(SvgError::Malformed);}
        let mut geometry=crate::BufferGeometry::new();
        for i in 0..n{
            if !closed&&(i==0||i+1==n){continue;}
            let prev=(i+segments-1)%segments;let next=i%segments;
            let dot=dirs[prev].dot(dirs[next]).clamp(-1.0,1.0);let t=stroke_cross(dirs[prev],dirs[next]);
            if dot<=-0.999999{return Err(SvgError::Unsupported("reversing SVG stroke"));}
            let miter=stroke_scale(stroke_add(normal[prev],normal[next]),half/(1.0+dot));
            let ratio=miter.length()/half;
            if !ratio.is_finite(){return Err(SvgError::Malformed);}
            if t.abs()<=1e-6||style.line_join==SvgLineJoin::Miter&&ratio<=style.miter_limit{
                let sides=[stroke_add(p[i],miter),stroke_sub(p[i],miter)];end[prev]=sides;begin[next]=sides;
            }else{
                let inner=if t>0.0{0}else{1};let outer=1-inner;
                let inside=if inner==0{stroke_add(p[i],miter)}else{stroke_sub(p[i],miter)};
                end[prev][inner]=inside;begin[next][inner]=inside;
                let u=(distance[i]/total) as f32;
                let anchor=sv(inside,u,inner as f32);let a=sv(end[prev][outer],u,outer as f32);let b=sv(begin[next][outer],u,outer as f32);
                if style.line_join==SvgLineJoin::Round{
                    stroke_fan(&mut geometry,anchor,p[i],a,b,t.atan2(dot),arc_divisions)?;
                }else{stroke_triangle(&mut geometry,[anchor,a,b])?;}
            }
        }
        if !closed{
            if style.line_cap==SvgLineCap::Square{
                for side in 0..2{begin[0][side]=stroke_sub(begin[0][side],stroke_scale(dirs[0],half));end[segments-1][side]=stroke_add(end[segments-1][side],stroke_scale(dirs[segments-1],half));}
            }else if style.line_cap==SvgLineCap::Round{
                stroke_fan(&mut geometry,sv(p[0],0.0,0.5),p[0],sv(begin[0][1],0.0,1.0),sv(begin[0][0],0.0,0.0),-std::f32::consts::PI,arc_divisions)?;
                let i=segments-1;
                stroke_fan(&mut geometry,sv(p[n-1],1.0,0.5),p[n-1],sv(end[i][0],1.0,0.0),sv(end[i][1],1.0,1.0),-std::f32::consts::PI,arc_divisions)?;
            }
        }
        for i in 0..segments{
            for side in 0..2{if stroke_sub(end[i][side],begin[i][side]).dot(dirs[i])<=0.0{return Err(SvgError::Unsupported("overlapping/tight SVG stroke join"));}}
            let u=(distance[i]/total) as f32;let v=(distance[i+1]/total) as f32;
            let a=sv(begin[i][0],u,0.0);let b=sv(begin[i][1],u,1.0);let c=sv(end[i][1],v,1.0);let d=sv(end[i][0],v,0.0);
            stroke_triangle(&mut geometry,[a,b,c])?;stroke_triangle(&mut geometry,[a,c,d])?;
        }
        if geometry.indices.is_empty(){return Ok(None);}
        geometry.validate()?;Ok(Some(geometry))
    }
    /// Adapter for authored positional/normal/UV buffers. The offset is in
    /// vertices, not scalar floats. A gap before the offset is rejected.
    pub fn points_to_stroke_with_buffers(
        points:&[Vector2],style:&SvgStrokeStyle,arc_divisions:usize,min_distance:f32,
        vertices:&mut Vec<f32>,normals:&mut Vec<f32>,uvs:&mut Vec<f32>,vertex_offset:usize,
    )->Result<usize,SvgError>{
        let Some(g)=Self::points_to_stroke(points,style,arc_divisions,min_distance)?else{return Ok(0);};
        let count=g.positions.len();let end=vertex_offset.checked_add(count).filter(|&n|n<=1_000_000).ok_or(SvgError::Limit)?;
        let a=vertex_offset*3;let b=vertex_offset*2;let a_end=end*3;let b_end=end*2;
        if a>vertices.len()||a>normals.len()||b>uvs.len(){return Err(SvgError::Malformed);}
        vertices.try_reserve(a_end.saturating_sub(vertices.len())).map_err(|_|SvgError::Limit)?;
        normals.try_reserve(a_end.saturating_sub(normals.len())).map_err(|_|SvgError::Limit)?;
        uvs.try_reserve(b_end.saturating_sub(uvs.len())).map_err(|_|SvgError::Limit)?;
        if vertices.len()<a_end{vertices.resize(a_end,0.0);}if normals.len()<a_end{normals.resize(a_end,0.0);}if uvs.len()<b_end{uvs.resize(b_end,0.0);}
        for i in 0..count{
            vertices[a+i*3..a+i*3+3].copy_from_slice(&g.positions[i].to_array());
            normals[a+i*3..a+i*3+3].copy_from_slice(&g.normals[i].to_array());
            uvs[b+i*2..b+i*2+2].copy_from_slice(&[g.uvs[i].x,g.uvs[i].y]);
        }
        Ok(count)
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct SvgStrokedGeometry{pub geometry:crate::BufferGeometry,pub color:Color,pub opacity:f32}
impl SvgPath{
    /// Stroke the authored local centerline first, then apply the SVG affine
    /// transform to the ribbon. A reflected transform restores +Z winding.
    pub fn stroked_geometries(&self,divisions:usize,arc_divisions:usize,min_distance:f32)->Result<Vec<SvgStrokedGeometry>,SvgError>{
        let Some(style)=self.stroke else{return Ok(Vec::new());};
        style.validate()?;if self.path.sub_paths.len()>256{return Err(SvgError::Limit);}
        let u=self.transform.transform_vector(Vector3::X);let v=self.transform.transform_vector(Vector3::Y);
        let det=u.x as f64*v.y as f64-u.y as f64*v.x as f64;
        if !det.is_finite()||det==0.0{return Err(SvgError::Unsupported("singular SVG stroke transform"));}
        let mut budget=0usize;let mut output=Vec::new();
        for path in &self.path.sub_paths{
            let points=path.get_points(divisions)?;
            let Some(mut geometry)=SVGLoader::points_to_stroke(&points,&style,arc_divisions,min_distance)?else{continue;};
            budget=budget.checked_add(geometry.positions.len()).filter(|&n|n<=1_000_000).ok_or(SvgError::Limit)?;
            for p in &mut geometry.positions{
                let q=self.transform.transform_vector(Vector3::new(p.x,p.y,1.0));
                if !q.is_finite()||q.z!=1.0{return Err(SvgError::Malformed);}*p=Vector3::new(q.x,q.y,0.0);
            }
            if det<0.0{for t in geometry.indices.chunks_exact_mut(3){t.swap(1,2);}}
            geometry.validate()?;output.push(SvgStrokedGeometry{geometry,color:style.color,opacity:style.opacity});
        }
        Ok(output)
    }
}
impl SvgDocument{
    pub fn stroked_geometries(&self,divisions:usize,arc_divisions:usize,min_distance:f32)->Result<Vec<SvgStrokedGeometry>,SvgError>{
        let mut out=Vec::new();let mut budget=0usize;
        for path in &self.paths{
            for stroke in path.stroked_geometries(divisions,arc_divisions,min_distance)?{
                budget=budget.checked_add(stroke.geometry.positions.len()).filter(|&n|n<=1_000_000).ok_or(SvgError::Limit)?;
                if out.len()>=MAX_NODES{return Err(SvgError::Limit);}out.push(stroke);
            }
        }Ok(out)
    }
}
