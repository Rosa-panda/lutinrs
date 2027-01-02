//! Bounded static SVG path/shape import for modeling; not a browser, XML
//! general-purpose engine, external-resource resolver or text/stroke renderer.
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
#[derive(Clone,Debug,PartialEq)]
pub struct SvgPath{pub path:ShapePath,pub transform:Matrix3,pub fill:Option<Color>,pub opacity:f32,pub fill_rule:SvgFillRule}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct SvgDocument{pub paths:Vec<SvgPath>,pub view_box:Option<[f32;4]>,pub width:Option<f32>,pub height:Option<f32>}
#[derive(Clone,Copy,Debug,Default)]
pub struct SVGLoader;
#[derive(Clone,Copy)]
struct State{matrix:Matrix3,fill:Option<Color>,opacity:f32,fill_opacity:f32,rule:SvgFillRule,visible:bool}
impl Default for State{fn default()->Self{Self{matrix:Matrix3::new(),fill:Some(Color::BLACK),opacity:1.0,fill_opacity:1.0,rule:SvgFillRule::NonZero,visible:true}}}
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
        "stroke" if value.trim()=="none"=>{},
        "stroke"=>return Err(SvgError::Unsupported("stroke geometry")),
        _=>return Err(SvgError::Unsupported("SVG style property")),
    }Ok(())
}
fn apply_state(parent:State,attrs:&BTreeMap<String,String>)->Result<State,SvgError>{
    let mut out=parent;
    if let Some(v)=attrs.get("transform"){out.matrix=parent.matrix.multiplied(transform(v)?);}
    // Presentation attributes are overridden by the inline style declaration.
    let mut styles=BTreeMap::new();
    for key in ["fill","fill-rule","opacity","fill-opacity","display","visibility","stroke"]{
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
        if matches!(key.as_str(),"id"|"fill"|"fill-rule"|"opacity"|"fill-opacity"|"display"|"visibility"|"stroke"|"style"|"transform"){continue;}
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
    /// polygon/polyline with solid fills and 2D transforms. XML declarations
    /// and comments may be skipped. External entities, scripts, stylesheets,
    /// fonts, gradients, use, masks, images, CSS classes and stroke meshes
    /// explicitly unsupported; viewBox metadata is retained, not applied.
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
                    if state.visible{result.paths.push(SvgPath{path,transform:state.matrix,fill:state.fill,opacity:state.opacity*state.fill_opacity,fill_rule:state.rule});}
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
