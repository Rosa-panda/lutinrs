//! Local-buffer PLY 1.0 triangle mesh import/export.
//! Public contract references: Three.js r188 ef8cc6431ec0caea30aa9326dcf5d55d83f77391,
//! examples/jsm/loaders/PLYLoader.js and examples/jsm/exporters/PLYExporter.js.
//! This crate subset is geometry-only; no scene traversal, external resources,
//! point clouds, polygons with more than three vertices, or custom attributes.
use crate::{BufferGeometry,Color,ColorManagement,ColorSpace,GeometryError,Vector2,Vector3};
use std::{fmt,fmt::Write as _};

const MAX_BYTES:usize=128*1024*1024;
const MAX_HEADER:usize=64*1024;
const MAX_VERTICES:usize=1_000_000;
const MAX_TRIANGLES:usize=1_000_000;
const MAX_PROPERTIES:usize=12;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum PLYFormat{#[default] Ascii,BinaryLittleEndian,BinaryBigEndian}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum PLYError{Limit,Header,Unsupported,MissingPosition,IncompleteAttribute,InvalidValue,Truncated,TrailingData,IndexOutOfRange,Geometry(GeometryError)}
impl fmt::Display for PLYError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"PLY error: {self:?}")}}
impl std::error::Error for PLYError{}
impl From<GeometryError> for PLYError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Scalar{I8,U8,I16,U16,I32,U32,F32,F64}
impl Scalar{
    fn parse(s:&str)->Result<Self,PLYError>{match s{
        "char"|"int8"=>Ok(Self::I8),"uchar"|"uint8"=>Ok(Self::U8),
        "short"|"int16"=>Ok(Self::I16),"ushort"|"uint16"=>Ok(Self::U16),
        "int"|"int32"=>Ok(Self::I32),"uint"|"uint32"=>Ok(Self::U32),
        "float"|"float32"=>Ok(Self::F32),"double"|"float64"=>Ok(Self::F64),
        _=>Err(PLYError::Unsupported),
    }}
    fn size(self)->usize{match self{Self::I8|Self::U8=>1,Self::I16|Self::U16=>2,Self::I32|Self::U32|Self::F32=>4,Self::F64=>8}}
    fn is_integer(self)->bool{!matches!(self,Self::F32|Self::F64)}
    fn color_scale(self)->Result<f64,PLYError>{match self{
        Self::U8=>Ok(255.0),Self::U16=>Ok(65535.0),Self::F32|Self::F64=>Ok(1.0),
        _=>Err(PLYError::Unsupported),
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Channel{X,Y,Z,Nx,Ny,Nz,U,V,Red,Green,Blue,Alpha}
impl Channel{
    fn parse(s:&str)->Result<Self,PLYError>{match s{
        "x"=>Ok(Self::X),"y"=>Ok(Self::Y),"z"=>Ok(Self::Z),
        "nx"=>Ok(Self::Nx),"ny"=>Ok(Self::Ny),"nz"=>Ok(Self::Nz),
        "s"|"u"=>Ok(Self::U),"t"|"v"=>Ok(Self::V),
        "red"=>Ok(Self::Red),"green"=>Ok(Self::Green),"blue"=>Ok(Self::Blue),"alpha"=>Ok(Self::Alpha),
        _=>Err(PLYError::Unsupported),
    }}
}
#[derive(Clone,Copy)]
struct Property{channel:Channel,scalar:Scalar}
struct Header{
    format:PLYFormat,vertices:usize,faces:usize,properties:Vec<Property>,face: (Scalar,Scalar),
    normals:bool,uvs:bool,colors:bool,body_offset:usize,
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Element{None,Vertex,Face}

fn header_line<'a>(bytes:&'a[u8],offset:&mut usize)->Result<&'a str,PLYError>{
    let limit=bytes.len().min(MAX_HEADER);
    if *offset>=limit{return Err(if bytes.len()>MAX_HEADER{PLYError::Limit}else{PLYError::Header})}
    let rest=&bytes[*offset..limit];
    let end=rest.iter().position(|&b|b==b'\n').ok_or(if bytes.len()>MAX_HEADER{PLYError::Limit}else{PLYError::Header})?;
    let line=&rest[..end];*offset+=end+1;
    let line=line.strip_suffix(b"\r").unwrap_or(line);
    if !line.is_ascii(){return Err(PLYError::Header)}
    std::str::from_utf8(line).map_err(|_|PLYError::Header)
}
fn parse_count(s:Option<&str>,limit:usize)->Result<usize,PLYError>{
    let s=s.ok_or(PLYError::Header)?;
    let n=s.parse::<usize>().map_err(|_|PLYError::Header)?;
    if n==0{return Err(PLYError::Unsupported)}
    if n>limit{return Err(PLYError::Limit)}Ok(n)
}
fn parse_header(bytes:&[u8])->Result<Header,PLYError>{
    let mut offset=0;
    if header_line(bytes,&mut offset)?!="ply"{return Err(PLYError::Header)}
    let(mut format,mut vertices,mut faces,mut face)=(None,None,None,None);
    let mut current=Element::None;let mut properties:Vec<Property>=Vec::new();
    loop{
        let line=header_line(bytes,&mut offset)?;
        let mut words=line.split_ascii_whitespace();
        match words.next().ok_or(PLYError::Header)?{
            "comment"|"obj_info"=>continue,
            "format"=>{
                if format.is_some()||current!=Element::None{return Err(PLYError::Header)}
                let f=match words.next(){
                    Some("ascii")=>PLYFormat::Ascii,
                    Some("binary_little_endian")=>PLYFormat::BinaryLittleEndian,
                    Some("binary_big_endian")=>PLYFormat::BinaryBigEndian,
                    _=>return Err(PLYError::Unsupported),
                };
                if words.next()!=Some("1.0")||words.next().is_some(){return Err(PLYError::Header)}
                format=Some(f);
            }
            "element"=>{
                if format.is_none(){return Err(PLYError::Header)}
                current=match words.next(){
                    Some("vertex") if current==Element::None=>{vertices=Some(parse_count(words.next(),MAX_VERTICES)?);Element::Vertex}
                    Some("face") if current==Element::Vertex=>{faces=Some(parse_count(words.next(),MAX_TRIANGLES)?);Element::Face}
                    _=>return Err(PLYError::Unsupported),
                };
                if words.next().is_some(){return Err(PLYError::Header)}
            }
            "property"=>{
                match current{
                    Element::Vertex=>{
                        let scalar=Scalar::parse(words.next().ok_or(PLYError::Header)?)?;
                        let channel=Channel::parse(words.next().ok_or(PLYError::Header)?)?;
                        if words.next().is_some()||properties.iter().any(|p|p.channel==channel){return Err(PLYError::Header)}
                        if properties.len()>=MAX_PROPERTIES{return Err(PLYError::Limit)}
                        if matches!(channel,Channel::Red|Channel::Green|Channel::Blue|Channel::Alpha){scalar.color_scale()?;}
                        properties.push(Property{channel,scalar});
                    }
                    Element::Face=>{
                        if face.is_some()||words.next()!=Some("list"){return Err(PLYError::Unsupported)}
                        let count=Scalar::parse(words.next().ok_or(PLYError::Header)?)?;
                        let index=Scalar::parse(words.next().ok_or(PLYError::Header)?)?;
                        if !count.is_integer()||!index.is_integer(){return Err(PLYError::Unsupported)}
                        if !matches!(words.next(),Some("vertex_indices"|"vertex_index"))||words.next().is_some(){return Err(PLYError::Unsupported)}
                        face=Some((count,index));
                    }
                    Element::None=>return Err(PLYError::Header),
                }
            }
            "end_header"=>{
                if words.next().is_some(){return Err(PLYError::Header)}
                break
            }
            _=>return Err(PLYError::Unsupported),
        }
    }
    let has=|ch|properties.iter().any(|p|p.channel==ch);
    let all_or_none=|group:&[Channel]|->Result<bool,PLYError>{
        let found=group.iter().filter(|&&ch|has(ch)).count();
        if found==0{Ok(false)}else if found==group.len(){Ok(true)}else{Err(PLYError::IncompleteAttribute)}
    };
    if ![Channel::X,Channel::Y,Channel::Z].into_iter().all(|ch|has(ch)){return Err(PLYError::MissingPosition)}
    let normals=all_or_none(&[Channel::Nx,Channel::Ny,Channel::Nz])?;
    let uvs=all_or_none(&[Channel::U,Channel::V])?;
    let colors=all_or_none(&[Channel::Red,Channel::Green,Channel::Blue])?;
    if has(Channel::Alpha)&&!colors{return Err(PLYError::IncompleteAttribute)}
    Ok(Header{
        format:format.ok_or(PLYError::Header)?,vertices:vertices.ok_or(PLYError::Header)?,
        faces:faces.ok_or(PLYError::Unsupported)?,properties,face:face.ok_or(PLYError::Header)?,
        normals,uvs,colors,body_offset:offset,
    })
}
enum Body<'a>{
    Ascii(std::str::SplitAsciiWhitespace<'a>),
    Binary{data:&'a[u8],next:usize,little:bool},
}
impl<'a> Body<'a>{
    fn new(bytes:&'a[u8],format:PLYFormat)->Result<Self,PLYError>{Ok(match format{
        PLYFormat::Ascii=>Self::Ascii(std::str::from_utf8(bytes).map_err(|_|PLYError::InvalidValue)?.split_ascii_whitespace()),
        _=>Self::Binary{data:bytes,next:0,little:format==PLYFormat::BinaryLittleEndian},
    })}
    fn read(&mut self,scalar:Scalar)->Result<f64,PLYError>{
        let value=match self{
            Self::Ascii(tokens)=>{
                let token=tokens.next().ok_or(PLYError::Truncated)?;
                if token.len()>128{return Err(PLYError::InvalidValue)}
                macro_rules! read_as {($t:ty)=>{token.parse::<$t>().map_err(|_|PLYError::InvalidValue)? as f64};}
                match scalar{
                    Scalar::I8=>read_as!(i8),Scalar::U8=>read_as!(u8),
                    Scalar::I16=>read_as!(i16),Scalar::U16=>read_as!(u16),
                    Scalar::I32=>read_as!(i32),Scalar::U32=>read_as!(u32),
                    Scalar::F32=>read_as!(f32),Scalar::F64=>read_as!(f64),
                }
            }
            Self::Binary{data,next,little}=>{
                let end=next.checked_add(scalar.size()).ok_or(PLYError::Limit)?;
                let bytes=data.get(*next..end).ok_or(PLYError::Truncated)?;*next=end;
                macro_rules! read_as {($t:ty)=>{{
                    let a=bytes.try_into().map_err(|_|PLYError::Truncated)?;
                    (if *little{<$t>::from_le_bytes(a)}else{<$t>::from_be_bytes(a)}) as f64
                }};}
                match scalar{
                    Scalar::I8=>bytes[0] as i8 as f64,Scalar::U8=>bytes[0] as f64,
                    Scalar::I16=>read_as!(i16),Scalar::U16=>read_as!(u16),
                    Scalar::I32=>read_as!(i32),Scalar::U32=>read_as!(u32),
                    Scalar::F32=>read_as!(f32),Scalar::F64=>read_as!(f64),
                }
            }
        };
        if !value.is_finite(){return Err(PLYError::InvalidValue)}Ok(value)
    }
    fn exhausted(&mut self)->bool{match self{Self::Ascii(tokens)=>tokens.next().is_none(),Self::Binary{data,next,..}=>*next==data.len()}}
}
fn f32_checked(value:f64)->Result<f32,PLYError>{
    let out=value as f32;
    if !out.is_finite(){return Err(PLYError::InvalidValue)}Ok(out)
}
fn color_component(value:f64,scalar:Scalar)->Result<f32,PLYError>{
    let normalized=value/scalar.color_scale()?;
    if !(0.0..=1.0).contains(&normalized){return Err(PLYError::InvalidValue)}
    Ok(normalized as f32)
}
fn reserve<T>(v:&mut Vec<T>,n:usize)->Result<(),PLYError>{v.try_reserve_exact(n).map_err(|_|PLYError::Limit)}

/// Read PLY 1.0 ASCII or binary LE/BE triangles. Positions are required;
/// optional complete normals, UVs (s/t or u/v), and RGB(A). All standard
/// PLY vertex scalar types are checked, narrowed to f32 for geometric values.
/// RGB accepts uchar, ushort, or normalized float/double sRGB and is converted
/// to linear sRGB. An alpha property is accepted only if exactly opaque.
/// Unknown vertex/face elements or properties, point clouds, nontriangular faces,
/// partial channels and nonfinite data are rejected.
#[derive(Clone,Copy,Debug,Default)]
pub struct PLYLoader;
impl PLYLoader{
    pub fn new()->Self{Self}
    pub fn parse(&self,bytes:&[u8])->Result<BufferGeometry,PLYError>{
        if bytes.len()>MAX_BYTES{return Err(PLYError::Limit)}
        let h=parse_header(bytes)?;
        let body=&bytes[h.body_offset..];
        // Fixed-size minimum check before allocating output for an obviously
        // truncated binary body. Vertex records are fixed size; before
        // reading face arity use only the minimum count-field bytes.
        if h.format!=PLYFormat::Ascii{
            let stride=h.properties.iter().map(|p|p.scalar.size()).sum::<usize>();
            let expected=h.vertices.checked_mul(stride).and_then(|n|h.faces.checked_mul(h.face.0.size()).and_then(|m|n.checked_add(m))).ok_or(PLYError::Limit)?;
            if body.len()<expected{return Err(PLYError::Truncated)}
        }
        let mut body=Body::new(body,h.format)?;
        let mut g=BufferGeometry::new();
        reserve(&mut g.positions,h.vertices)?;
        reserve(&mut g.indices,h.faces*3)?;
        if h.normals{reserve(&mut g.normals,h.vertices)?}
        if h.uvs{reserve(&mut g.uvs,h.vertices)?}
        if h.colors{reserve(&mut g.colors,h.vertices)?}
        for _ in 0..h.vertices{
            let(mut p,mut n,mut uv,mut color)=([0.0;3],[0.0;3],[0.0;2],[0.0;3]);
            for prop in &h.properties{
                let v=body.read(prop.scalar)?;
                match prop.channel{
                    Channel::X=>p[0]=f32_checked(v)?,Channel::Y=>p[1]=f32_checked(v)?,Channel::Z=>p[2]=f32_checked(v)?,
                    Channel::Nx=>n[0]=f32_checked(v)?,Channel::Ny=>n[1]=f32_checked(v)?,Channel::Nz=>n[2]=f32_checked(v)?,
                    Channel::U=>uv[0]=f32_checked(v)?,Channel::V=>uv[1]=f32_checked(v)?,
                    Channel::Red=>color[0]=color_component(v,prop.scalar)?,
                    Channel::Green=>color[1]=color_component(v,prop.scalar)?,
                    Channel::Blue=>color[2]=color_component(v,prop.scalar)?,
                    Channel::Alpha=>if v!=prop.scalar.color_scale()?{return Err(PLYError::Unsupported)},
                }
            }
            g.positions.push(Vector3::new(p[0],p[1],p[2]));
            if h.normals{g.normals.push(Vector3::new(n[0],n[1],n[2]))}
            if h.uvs{g.uvs.push(Vector2::new(uv[0],uv[1]))}
            if h.colors{g.colors.push(ColorManagement::convert(Color::linear(color[0],color[1],color[2]),ColorSpace::Srgb,ColorSpace::LinearSrgb))}
        }
        for _ in 0..h.faces{
            if body.read(h.face.0)?!=3.0{return Err(PLYError::Unsupported)}
            for _ in 0..3{
                let i=body.read(h.face.1)?;
                if i<0.0||i>=h.vertices as f64{return Err(PLYError::IndexOutOfRange)}
                g.indices.push(i as u32);
            }
        }
        if !body.exhausted(){return Err(PLYError::TrailingData)}
        g.validate()?;Ok(g)
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct PLYExportOptions{pub format:PLYFormat,pub normals:bool,pub uvs:bool,pub colors:bool}
impl Default for PLYExportOptions{fn default()->Self{Self{format:PLYFormat::Ascii,normals:true,uvs:true,colors:true}}}
/// Export one local-coordinate triangle geometry, not a scene hierarchy. Exported
/// color is sRGB uchar (8-bit quantization). Out-of-gamut linear channels fail
/// instead of silently clipping authored color. Geometry positions/normals/UVs
/// are finite f32; no materials, textures or alpha are written.
#[derive(Clone,Copy,Debug,Default)]
pub struct PLYExporter;
impl PLYExporter{
    pub fn new()->Self{Self}
    pub fn parse(&self,g:&BufferGeometry,options:PLYExportOptions)->Result<Vec<u8>,PLYError>{
        if g.positions.len()>MAX_VERTICES||g.indices.len()/3>MAX_TRIANGLES{return Err(PLYError::Limit)}
        g.validate()?;
        let normals=options.normals&&!g.normals.is_empty();
        let uvs=options.uvs&&!g.uvs.is_empty();
        let colors=options.colors&&!g.colors.is_empty();
        fn encoded(c:Color)->Result<[u8;3],PLYError>{
            if c.to_array().iter().any(|&v|!v.is_finite()||!(0.0..=1.0).contains(&v)){return Err(PLYError::InvalidValue)}
            Ok(ColorManagement::convert(c,ColorSpace::LinearSrgb,ColorSpace::Srgb).to_array().map(|x|(x.clamp(0.0,1.0)*255.0).round() as u8))
        }
        
        let fmt=match options.format{PLYFormat::Ascii=>"ascii",PLYFormat::BinaryLittleEndian=>"binary_little_endian",PLYFormat::BinaryBigEndian=>"binary_big_endian"};
        let mut header=format!("ply\nformat {fmt} 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\n",g.positions.len());
        if normals{header.push_str("property float nx\nproperty float ny\nproperty float nz\n");}
        if uvs{header.push_str("property float s\nproperty float t\n");}
        if colors{header.push_str("property uchar red\nproperty uchar green\nproperty uchar blue\n");}
        write!(header,"element face {}\nproperty list uchar uint vertex_indices\nend_header\n",g.indices.len()/3).map_err(|_|PLYError::Limit)?;
        if options.format==PLYFormat::Ascii{
            let mut text=header;
            for (i,p) in g.positions.iter().enumerate(){
                write!(text,"{} {} {}",p.x,p.y,p.z).map_err(|_|PLYError::Limit)?;
                if normals{let n=g.normals[i];write!(text," {} {} {}",n.x,n.y,n.z).map_err(|_|PLYError::Limit)?;}
                if uvs{let uv=g.uvs[i];write!(text," {} {}",uv.x,uv.y).map_err(|_|PLYError::Limit)?;}
                if colors{let c=encoded(g.colors[i])?;write!(text," {} {} {}",c[0],c[1],c[2]).map_err(|_|PLYError::Limit)?;}
                text.push('\n');
                if text.len()>MAX_BYTES{return Err(PLYError::Limit)}
            }
            for t in g.indices.chunks_exact(3){
                writeln!(text,"3 {} {} {}",t[0],t[1],t[2]).map_err(|_|PLYError::Limit)?;
                if text.len()>MAX_BYTES{return Err(PLYError::Limit)}
            }
            Ok(text.into_bytes())
        }else{
            let little=options.format==PLYFormat::BinaryLittleEndian;
            let stride=12+(if normals{12}else{0})+(if uvs{8}else{0})+(if colors{3}else{0});
            let total=header.len().checked_add(g.positions.len().checked_mul(stride).ok_or(PLYError::Limit)?)
                .and_then(|n|(g.indices.len()/3).checked_mul(13).and_then(|m|n.checked_add(m))).filter(|&n|n<=MAX_BYTES).ok_or(PLYError::Limit)?;
            let mut out=Vec::new();reserve(&mut out,total)?;out.extend_from_slice(header.as_bytes());
            fn float(out:&mut Vec<u8>,x:f32,little:bool){
                out.extend_from_slice(&if little{x.to_le_bytes()}else{x.to_be_bytes()});
            }
            for (i,p) in g.positions.iter().enumerate(){
                for x in [p.x,p.y,p.z]{float(&mut out,x,little);}
                if normals{let n=g.normals[i];for x in [n.x,n.y,n.z]{float(&mut out,x,little);}}
                if uvs{let uv=g.uvs[i];for x in [uv.x,uv.y]{float(&mut out,x,little);}}
                if colors{out.extend_from_slice(&encoded(g.colors[i])?);}
            }
            for t in g.indices.chunks_exact(3){
                out.push(3);
                for &index in t{out.extend_from_slice(&if little{index.to_le_bytes()}else{index.to_be_bytes()});}
            }
            Ok(out)
        }
    }
}

/// Explicit property mapping for the native typed PLY path. Maps file names
/// to canonical names before resolving standard aliases; custom attributes
/// select scalar vertex properties in caller-chosen component order.
#[derive(Clone,Debug,Default,PartialEq,Eq)]
pub struct PlyReadOptions{
    pub property_name_mapping:std::collections::BTreeMap<String,String>,
    pub custom_property_mapping:std::collections::BTreeMap<String,Vec<String>>,
}
impl PlyReadOptions{
    pub fn set_property_name_mapping(&mut self,map:std::collections::BTreeMap<String,String>)->&mut Self{self.property_name_mapping=map;self}
    pub fn set_custom_property_name_mapping(&mut self,map:std::collections::BTreeMap<String,Vec<String>>)->&mut Self{self.custom_property_mapping=map;self}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum PlyPrimitive{Triangles,Points}
#[derive(Clone,Debug,PartialEq)]
pub struct PlyTypedData{
    pub geometry:crate::BufferGeometryData,pub primitive:PlyPrimitive,
    pub format:PLYFormat,pub comments:Vec<String>,pub object_info:Vec<String>,
}
#[derive(Clone,Copy)]
enum PropType{Scalar(Scalar),List(Scalar,Scalar)}
struct NamedProp{name:String,kind:PropType}
struct NamedElement{name:String,count:usize,props:Vec<NamedProp>}
struct TypedHeader{format:PLYFormat,elements:Vec<NamedElement>,comments:Vec<String>,object_info:Vec<String>,offset:usize}
fn typed_header(bytes:&[u8],opt:&PlyReadOptions)->Result<TypedHeader,PLYError>{
    let mut offset=0;if header_line(bytes,&mut offset)?!="ply"{return Err(PLYError::Header);}
    let valid_name=|n:&str|!n.is_empty()&&n.len()<=128&&n.bytes().all(|b|b.is_ascii_graphic());
    if opt.property_name_mapping.len()>256||opt.custom_property_mapping.len()>64||opt.property_name_mapping.iter().any(|(a,b)|!valid_name(a)||!valid_name(b)){return Err(PLYError::Limit);}
    let mut format=None;let mut elements=Vec::<NamedElement>::new();let mut comments=Vec::new();let mut object_info=Vec::new();
    let mut records=0usize;
    loop{
        let line=header_line(bytes,&mut offset)?;let mut w=line.split_ascii_whitespace();
        match w.next().ok_or(PLYError::Header)?{
            "comment"=>comments.push(line.trim_start()["comment".len()..].trim().to_owned()),
            "obj_info"=>object_info.push(line.trim_start()["obj_info".len()..].trim().to_owned()),
            "format"=>{
                if format.is_some()||!elements.is_empty(){return Err(PLYError::Header);}
                format=Some(match w.next(){Some("ascii")=>PLYFormat::Ascii,Some("binary_little_endian")=>PLYFormat::BinaryLittleEndian,Some("binary_big_endian")=>PLYFormat::BinaryBigEndian,_=>return Err(PLYError::Unsupported)});
                if w.next()!=Some("1.0")||w.next().is_some(){return Err(PLYError::Header);}
            },
            "element"=>{
                if format.is_none()||elements.len()>=32{return Err(PLYError::Header);}
                let name=w.next().ok_or(PLYError::Header)?;
                let count=w.next().ok_or(PLYError::Header)?.parse::<usize>().map_err(|_|PLYError::Header)?;
                records=records.checked_add(count).filter(|&n|n<=2_000_000).ok_or(PLYError::Limit)?;
                if w.next().is_some()||!valid_name(name)||elements.iter().any(|e|e.name==name){return Err(PLYError::Header);}
                if name=="vertex"&&count>MAX_VERTICES||name=="face"&&count>MAX_TRIANGLES{return Err(PLYError::Limit);}
                elements.push(NamedElement{name:name.to_owned(),count,props:Vec::new()});
            },
            "property"=>{
                let e=elements.last_mut().ok_or(PLYError::Header)?;if e.props.len()>=64{return Err(PLYError::Limit);}
                let ty=w.next().ok_or(PLYError::Header)?;
                let kind=if ty=="list"{let n=Scalar::parse(w.next().ok_or(PLYError::Header)?)?;let v=Scalar::parse(w.next().ok_or(PLYError::Header)?)?;if !n.is_integer(){return Err(PLYError::Header);}PropType::List(n,v)}else{PropType::Scalar(Scalar::parse(ty)?)};
                let raw=w.next().ok_or(PLYError::Header)?;let name=opt.property_name_mapping.get(raw).map_or(raw,String::as_str);
                if !valid_name(name)||w.next().is_some()||e.props.iter().any(|p|p.name==name){return Err(PLYError::Header);}
                e.props.push(NamedProp{name:name.to_owned(),kind});
            },
            "end_header"=>{if w.next().is_some(){return Err(PLYError::Header);}break;},
            _=>return Err(PLYError::Unsupported),
        }
    }
    if elements.iter().any(|e|e.count>0&&e.props.is_empty()){return Err(PLYError::Header);}
    Ok(TypedHeader{format:format.ok_or(PLYError::Header)?,elements,comments,object_info,offset})
}
struct VertexField{indices:Vec<usize>,types:Vec<Scalar>}
fn scalar_kind(p:&NamedProp)->Result<Scalar,PLYError>{match p.kind{PropType::Scalar(s)=>Ok(s),_=>Err(PLYError::Unsupported)}}
fn find(e:&NamedElement,names:&[&str])->Option<usize>{names.iter().find_map(|n|e.props.iter().position(|p|p.name==*n))}
fn field(e:&NamedElement,names:&[&[&str]])->Result<Option<VertexField>,PLYError>{
    let found:Vec<_>=names.iter().map(|name|find(e,name)).collect();
    if found.iter().all(Option::is_none){return Ok(None);}
    let indices=found.into_iter().collect::<Option<Vec<_>>>().ok_or(PLYError::IncompleteAttribute)?;
    let types=indices.iter().map(|&i|scalar_kind(&e.props[i])).collect::<Result<Vec<_>,_>>()?;Ok(Some(VertexField{indices,types}))
}
fn color_field(e:&NamedElement)->Result<Option<VertexField>,PLYError>{
    let base=field(e,&[&["red","diffuse_red","r","diffuse_r"],&["green","diffuse_green","g","diffuse_g"],&["blue","diffuse_blue","b","diffuse_b"]])?;
    let Some(mut rgb)=base else{if find(e,&["alpha","a","diffuse_alpha"]).is_some(){return Err(PLYError::IncompleteAttribute);}return Ok(None);};
    if let Some(i)=find(e,&["alpha","a","diffuse_alpha"]){rgb.indices.push(i);rgb.types.push(scalar_kind(&e.props[i])?);}
    for &s in &rgb.types{s.color_scale()?;}Ok(Some(rgb))
}
fn typed_error(e:crate::AttributeError)->PLYError{match e{crate::AttributeError::Limit=>PLYError::Limit,_=>PLYError::InvalidValue}}
fn raw_attribute(values:Vec<f64>,types:&[Scalar])->Result<crate::AttributeData,PLYError>{
    use crate::{AttributeData,AttributeScalar,BufferAttribute};
    let len=types.len();let first=*types.first().ok_or(PLYError::IncompleteAttribute)?;
    let kind=if types.iter().all(|&x|x==first){first}else{Scalar::F64};
    macro_rules! make{($ty:ty,$variant:ident)=>{{
        let data=values.into_iter().map(|x|<$ty as AttributeScalar>::encode(x,false).map_err(typed_error)).collect::<Result<Vec<_>,_>>()?;
        AttributeData::$variant(BufferAttribute::new(data,len,false).map_err(typed_error)?)
    }}}
    Ok(match kind{Scalar::I8=>make!(i8,I8),Scalar::U8=>make!(u8,U8),Scalar::I16=>make!(i16,I16),Scalar::U16=>make!(u16,U16),Scalar::I32=>make!(i32,I32),Scalar::U32=>make!(u32,U32),Scalar::F32=>make!(f32,F32),Scalar::F64=>make!(f64,F64)})
}
fn read_color(values:&[f64],f:&VertexField)->Result<[f32;4],PLYError>{
    let a=std::array::from_fn::<_,3,_>(|i|color_component(values[f.indices[i]],f.types[i]));
    let [r,g,b]=a;let c=ColorManagement::convert(Color::linear(r?,g?,b?),ColorSpace::Srgb,ColorSpace::LinearSrgb);
    let a=if f.indices.len()==4{color_component(values[f.indices[3]],f.types[3])?}else{1.0};
    Ok([c.r,c.g,c.b,a])
}
impl PLYLoader{
    /// Additional r188-style typed reader. Legacy parse remains the
    /// stricter triangle-only BufferGeometry adapter.
    pub fn parse_typed(&self,bytes:&[u8],opt:&PlyReadOptions)->Result<PlyTypedData,PLYError>{
        if bytes.len()>MAX_BYTES{return Err(PLYError::Limit);}
        let h=typed_header(bytes,opt)?;
        let vertex=h.elements.iter().find(|e|e.name=="vertex").ok_or(PLYError::MissingPosition)?;
        if vertex.count==0{return Err(PLYError::MissingPosition);}
        let position=field(vertex,&[&["x","px","posx"],&["y","py","posy"],&["z","pz","posz"]])?.ok_or(PLYError::MissingPosition)?;
        let normal=field(vertex,&[&["nx","normalx"],&["ny","normaly"],&["nz","normalz"]])?;
        let uv=field(vertex,&[&["s","u","texture_u","tx"],&["t","v","texture_v","ty"]])?;
        let color=color_field(vertex)?;
        let mut fields=Vec::<(String,VertexField)>::new();fields.push(("position".into(),position));
        if let Some(n)=normal{fields.push(("normal".into(),n));}if let Some(uv)=uv{fields.push(("uv".into(),uv));}
        for (name,props) in &opt.custom_property_mapping{
            if name.is_empty()||name.len()>128||!name.bytes().all(|b|b.is_ascii_graphic())||matches!(name.as_str(),"position"|"normal"|"uv"|"color")||props.is_empty()||props.len()>64{return Err(PLYError::Unsupported);}
            let indices=props.iter().map(|n|find(vertex,&[n.as_str()]).ok_or(PLYError::IncompleteAttribute)).collect::<Result<Vec<_>,_>>()?;
            let types=indices.iter().map(|&i|scalar_kind(&vertex.props[i])).collect::<Result<Vec<_>,_>>()?;
            fields.push((name.clone(),VertexField{indices,types}));
        }
        let stride=fields.iter().map(|(_,f)|f.indices.len()).sum::<usize>()+color.as_ref().map_or(0,|f|f.indices.len());
        if vertex.count.checked_mul(stride).is_none_or(|n|n>16_777_216){return Err(PLYError::Limit);}
        let mut collected:Vec<Vec<f64>>=fields.iter().map(|(_,f)|Vec::with_capacity(vertex.count*f.indices.len())).collect();
        let mut colors=Vec::<f32>::new();let mut face_colors=Vec::<f32>::new();let mut face_uv=Vec::<f32>::new();let mut indices=Vec::<u32>::new();
        let mut face_color_size=None;let mut body=Body::new(&bytes[h.offset..],h.format)?;let mut work=0usize;
        for e in &h.elements{
            let face=e.name=="face"&&e.count>0;
            let face_index=if face{Some(find(e,&["vertex_indices","vertex_index"]).ok_or(PLYError::IncompleteAttribute)?)}else{None};
            if let Some(i)=face_index{if !matches!(e.props[i].kind,PropType::List(_,t) if t.is_integer()){return Err(PLYError::Unsupported);}}
            let face_tex=if face{find(e,&["texcoord"])}else{None};
            if let Some(i)=face_tex{if !matches!(e.props[i].kind,PropType::List(_, _)){return Err(PLYError::Unsupported);}}
            let face_color=if face{color_field(e)?}else{None};
            if let Some(f)=&face_color{face_color_size=Some(f.indices.len());}
            let mut row=vec![0.0;e.props.len()];let mut corners=Vec::new();let mut tex=Vec::new();
            for _ in 0..e.count{
                corners.clear();tex.clear();
                for (i,p) in e.props.iter().enumerate(){
                    work=work.checked_add(1).filter(|&n|n<=32_000_000).ok_or(PLYError::Limit)?;
                    match p.kind{
                        PropType::Scalar(s)=>row[i]=body.read(s)?,
                        PropType::List(n,s)=>{
                            let count=body.read(n)?;if count<0.0||count>4096.0||count.fract()!=0.0{return Err(PLYError::Limit);}
                            let count=count as usize;work=work.checked_add(count).filter(|&n|n<=32_000_000).ok_or(PLYError::Limit)?;
                            if Some(i)==face_index&&!matches!(count,3|4){return Err(PLYError::Unsupported);}
                            if Some(i)==face_tex&&count>8{return Err(PLYError::Unsupported);}
                            for _ in 0..count{
                                let x=body.read(s)?;
                                if Some(i)==face_index{if x<0.0||x.fract()!=0.0||x>=vertex.count as f64{return Err(PLYError::IndexOutOfRange);}corners.push(x as u32);}
                                else if Some(i)==face_tex{tex.push(f32_checked(x)?);}
                            }
                        }
                    }
                }
                if e.name=="vertex"{
                    for ((_,f),dst) in fields.iter().zip(&mut collected){dst.extend(f.indices.iter().map(|&i|row[i]));}
                    if let Some(f)=&color{colors.extend_from_slice(&read_color(&row,f)?[..f.indices.len()]);}
                }else if face{
                    let order:&[usize]=match corners.len(){3=>&[0,1,2],4=>&[0,1,2,0,2,3],_=>return Err(PLYError::Unsupported)};
                    if face_tex.is_some()&&tex.len()!=corners.len()*2{return Err(PLYError::IncompleteAttribute);}
                    let fc=face_color.as_ref().map(|f|read_color(&row,f)).transpose()?;
                    if indices.len().checked_add(order.len()).is_none_or(|n|n>MAX_TRIANGLES*3){return Err(PLYError::Limit);}
                    for &i in order{
                        indices.push(corners[i]);
                        if face_tex.is_some(){face_uv.extend_from_slice(&tex[i*2..i*2+2]);}
                        if let (Some(fc),Some(size))=(&fc,face_color_size){face_colors.extend_from_slice(&fc[..size]);}
                    }
                }
            }
        }
        if !body.exhausted(){return Err(PLYError::TrailingData);}
        let mut g=crate::BufferGeometryData::new();
        for ((name,f),data) in fields.into_iter().zip(collected){g.set_attribute(name,raw_attribute(data,&f.types)?).map_err(typed_error)?;}
        if let Some(f)=color{g.set_attribute("color",crate::BufferAttribute::new(colors,f.indices.len(),false).map_err(typed_error)?).map_err(typed_error)?;}
        let primitive=if indices.is_empty(){PlyPrimitive::Points}else{g.set_index(Some(indices)).map_err(typed_error)?;PlyPrimitive::Triangles};
        if !face_uv.is_empty()||!face_colors.is_empty(){
            // Per-face data takes precedence, and requires corner expansion.
            g=g.to_non_indexed().map_err(typed_error)?;
            if !face_uv.is_empty(){g.set_attribute("uv",crate::BufferAttribute::new(face_uv,2,false).map_err(typed_error)?).map_err(typed_error)?;}
            if !face_colors.is_empty(){g.set_attribute("color",crate::BufferAttribute::new(face_colors,face_color_size.ok_or(PLYError::IncompleteAttribute)?,false).map_err(typed_error)?).map_err(typed_error)?;}
        }
        g.validate().map_err(typed_error)?;
        Ok(PlyTypedData{geometry:g,primitive,format:h.format,comments:h.comments,object_info:h.object_info})
    }
}

/// Scalar color storage policy for typed PLY export. RGB is encoded sRGB;
/// alpha is stored linearly. Inputs outside [0,1] are explicit errors.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum PlyColorEncoding{#[default]U8,U16,Float32}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct PlyTypedExportOptions{
    pub base:PLYExportOptions,pub color_encoding:PlyColorEncoding,
    /// Attribute name -> one PLY property name per component.
    pub custom_property_mapping:std::collections::BTreeMap<String,Vec<String>>,
    pub allow_unmapped_attributes:bool,pub allow_drop_groups:bool,
}
impl Default for PlyTypedExportOptions{fn default()->Self{Self{base:PLYExportOptions::default(),color_encoding:PlyColorEncoding::U8,custom_property_mapping:std::collections::BTreeMap::new(),allow_unmapped_attributes:false,allow_drop_groups:false}}}
fn scalar_name(s:Scalar)->&'static str{match s{Scalar::I8=>"char",Scalar::U8=>"uchar",Scalar::I16=>"short",Scalar::U16=>"ushort",Scalar::I32=>"int",Scalar::U32=>"uint",Scalar::F32=>"float",Scalar::F64=>"double"}}
fn export_scalar(a:&crate::AttributeData)->Scalar{
    use crate::AttributeData as A;
    if a.normalized(){return Scalar::F64;}
    match a{A::I8(_)=>Scalar::I8,A::U8(_)|A::U8Clamped(_)=>Scalar::U8,A::I16(_)=>Scalar::I16,A::U16(_)=>Scalar::U16,A::I32(_)=>Scalar::I32,A::U32(_)=>Scalar::U32,A::F16(_)|A::F32(_)=>Scalar::F32,A::F64(_)=>Scalar::F64}
}
fn write_binary_scalar(out:&mut Vec<u8>,v:f64,ty:Scalar,little:bool)->Result<(),PLYError>{
    use crate::AttributeScalar;
    macro_rules! write_num{($t:ty)=>{{
        let x=<$t as AttributeScalar>::encode(v,false).map_err(typed_error)?;
        out.extend_from_slice(&if little{x.to_le_bytes()}else{x.to_be_bytes()});
    }}}
    match ty{Scalar::I8=>out.push(i8::encode(v,false).map_err(typed_error)?as u8),Scalar::U8=>out.push(u8::encode(v,false).map_err(typed_error)?),
        Scalar::I16=>write_num!(i16),Scalar::U16=>write_num!(u16),Scalar::I32=>write_num!(i32),Scalar::U32=>write_num!(u32),Scalar::F32=>write_num!(f32),Scalar::F64=>write_num!(f64)}
    Ok(())
}
impl PLYExporter{
    /// Export typed triangle or point geometry with property-name mappings and
    /// selected scalar precision. Uses a caller-owned byte result, no file I/O.
    /// Group/morph/unmapped metadata must not be silently discarded.
    pub fn parse_typed(&self,data:&PlyTypedData,options:&PlyTypedExportOptions)->Result<Vec<u8>,PLYError>{
        use crate::AttributeData;
        let g=&data.geometry;g.validate().map_err(typed_error)?;
        if !g.morph_attributes.is_empty()||!options.allow_drop_groups&&!g.groups.is_empty(){return Err(PLYError::Unsupported);}
        let n=g.vertex_count().map_err(typed_error)?;if n==0||n>MAX_VERTICES{return Err(PLYError::Limit);}
        let elements=g.index.as_ref().map_or(n,Vec::len);
        if g.draw_range.start!=0||g.draw_range.count.is_some_and(|x|x!=elements){return Err(PLYError::Unsupported);}
        let points=data.primitive==PlyPrimitive::Points;
        if !points&&(elements==0||elements%3!=0||elements/3>MAX_TRIANGLES){return Err(PLYError::Unsupported);}
        // Point PLY has no vertex index element. Expand indexed points in
        // caller order; triangles retain the original vertex table.
        let order:Vec<usize>=if points{g.index.as_ref().map_or_else(||(0..n).collect(),|v|v.iter().map(|&i|i as usize).collect())}else{(0..n).collect()};
        if order.is_empty()||order.len()>MAX_VERTICES{return Err(PLYError::Limit);}
        struct OutField<'a>{attr:&'a AttributeData,names:Vec<String>,scalar:Scalar,color:bool}
        let position=g.get_attribute("position").ok_or(PLYError::MissingPosition)?;
        if position.item_size()!=3{return Err(PLYError::IncompleteAttribute);}
        let mut fields=vec![OutField{attr:position,names:vec!["x".into(),"y".into(),"z".into()],scalar:export_scalar(position),color:false}];
        for (key,names,enabled) in [("normal",&["nx","ny","nz"][..],options.base.normals),("uv",&["s","t"][..],options.base.uvs)]{
            if enabled{if let Some(a)=g.get_attribute(key){
                if a.item_size()!=names.len(){return Err(PLYError::IncompleteAttribute);}
                fields.push(OutField{attr:a,names:names.iter().map(|x|(*x).into()).collect(),scalar:export_scalar(a),color:false});
            }}
        }
        if options.base.colors{if let Some(a)=g.get_attribute("color"){
            let names=match a.item_size(){3=>vec!["red","green","blue"],4=>vec!["red","green","blue","alpha"],_=>return Err(PLYError::IncompleteAttribute)};
            let scalar=match options.color_encoding{PlyColorEncoding::U8=>Scalar::U8,PlyColorEncoding::U16=>Scalar::U16,PlyColorEncoding::Float32=>Scalar::F32};
            fields.push(OutField{attr:a,names:names.into_iter().map(str::to_owned).collect(),scalar,color:true});
        }}
        for (name,names) in &options.custom_property_mapping{
            if matches!(name.as_str(),"position"|"normal"|"uv"|"color"){return Err(PLYError::Unsupported);}
            let a=g.get_attribute(name).ok_or(PLYError::IncompleteAttribute)?;
            if names.is_empty()||names.len()!=a.item_size(){return Err(PLYError::IncompleteAttribute);}
            fields.push(OutField{attr:a,names:names.clone(),scalar:export_scalar(a),color:false});
        }
        if !options.allow_unmapped_attributes&&g.attributes.keys().any(|k|!matches!(k.as_str(),"position"|"normal"|"uv"|"color")&&!options.custom_property_mapping.contains_key(k)){return Err(PLYError::Unsupported);}
        let mut names=std::collections::HashSet::new();
        if fields.iter().flat_map(|f|&f.names).any(|n|n.is_empty()||n.len()>128||!n.bytes().all(|b|b.is_ascii_graphic())||!names.insert(n.as_str()))||names.len()>64{return Err(PLYError::Unsupported);}
        let fmt=match options.base.format{PLYFormat::Ascii=>"ascii",PLYFormat::BinaryLittleEndian=>"binary_little_endian",PLYFormat::BinaryBigEndian=>"binary_big_endian"};
        let mut header=format!("ply\nformat {fmt} 1.0\n");
        for (kind,comments) in [("comment",&data.comments),("obj_info",&data.object_info)]{
            for comment in comments{
                if !comment.is_ascii()||comment.bytes().any(|b|b.is_ascii_control()){return Err(PLYError::InvalidValue);}
                writeln!(header,"{kind} {comment}").map_err(|_|PLYError::Limit)?;
                if header.len()>MAX_HEADER{return Err(PLYError::Limit);}
            }
        }
        writeln!(header,"element vertex {}",order.len()).map_err(|_|PLYError::Limit)?;
        for f in &fields{for name in &f.names{writeln!(header,"property {} {name}",scalar_name(f.scalar)).map_err(|_|PLYError::Limit)?;}}
        if !points{writeln!(header,"element face {}\nproperty list uchar uint vertex_indices",elements/3).map_err(|_|PLYError::Limit)?;}
        header.push_str("end_header\n");if header.len()>MAX_HEADER{return Err(PLYError::Limit);}
        let binary=options.base.format!=PLYFormat::Ascii;let little=options.base.format==PLYFormat::BinaryLittleEndian;
        let stride=fields.iter().map(|f|f.names.len()*f.scalar.size()).sum::<usize>();
        let face_bytes=if points{0}else{elements/3*13};
        let capacity=header.len().checked_add(order.len().checked_mul(stride).ok_or(PLYError::Limit)?).and_then(|n|n.checked_add(face_bytes)).filter(|&n|n<=MAX_BYTES).ok_or(PLYError::Limit)?;
        let mut out=Vec::new();if binary{reserve(&mut out,capacity)?;}out.extend_from_slice(header.as_bytes());
        let mut text=String::new();
        for i in order{
            text.clear();let mut first=true;
            for f in &fields{
                let mut color=[0.0;4];
                if f.color{
                    for (j,x) in color.iter_mut().enumerate().take(f.names.len()){*x=f.attr.get_component(i,j).map_err(typed_error)?;if !(0.0..=1.0).contains(x){return Err(PLYError::InvalidValue);}}
                    let c=ColorManagement::convert(Color::linear(color[0]as f32,color[1]as f32,color[2]as f32),ColorSpace::LinearSrgb,ColorSpace::Srgb);
                    for j in 0..3{color[j]=f64::from(c.to_array()[j].clamp(0.0,1.0));}
                    let scale=match f.scalar{Scalar::U8=>Some(255.0),Scalar::U16=>Some(65535.0),_=>None};if let Some(s)=scale{for x in &mut color{*x=(*x*s).round();}}
                }
                for j in 0..f.names.len(){
                    let x=if f.color{color[j]}else{f.attr.get_component(i,j).map_err(typed_error)?};
                    if !x.is_finite(){return Err(PLYError::InvalidValue);}
                    if binary{write_binary_scalar(&mut out,x,f.scalar,little)?;}
                    else{if !first{text.push(' ');}first=false;write!(text,"{x}").map_err(|_|PLYError::Limit)?;}
                }
            }
            if !binary{text.push('\n');if out.len().checked_add(text.len()).is_none_or(|n|n>MAX_BYTES){return Err(PLYError::Limit);}out.extend_from_slice(text.as_bytes());}
        }
        if !points{
            for i in (0..elements).step_by(3){
                let t:[u32;3]=std::array::from_fn(|j|g.index.as_ref().map_or((i+j)as u32,|a|a[i+j]));
                if binary{out.push(3);for v in t{out.extend_from_slice(&if little{v.to_le_bytes()}else{v.to_be_bytes()});}}
                else{text.clear();writeln!(text,"3 {} {} {}",t[0],t[1],t[2]).map_err(|_|PLYError::Limit)?;if out.len().checked_add(text.len()).is_none_or(|n|n>MAX_BYTES){return Err(PLYError::Limit);}out.extend_from_slice(text.as_bytes());}
            }
        }
        Ok(out)
    }
}

/// Missing attribute policy when flattening parts of a static scene.
/// Custom properties always require a value on every included part.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum PlySceneAttributePolicy{#[default]RejectMissing,FillDefaults}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct PlySceneOptions{
    pub export:PlyTypedExportOptions,pub only_visible:bool,pub missing_attributes:PlySceneAttributePolicy,
}
impl Default for PlySceneOptions{fn default()->Self{Self{export:PlyTypedExportOptions::default(),only_visible:true,missing_attributes:PlySceneAttributePolicy::RejectMissing}}}
struct PlySceneCollector<'a>{
    parts:Vec<crate::BufferGeometryData>,triangles:usize,vertices:usize,scalars:usize,nodes:usize,
    options:&'a PlySceneOptions,
}
impl PlySceneCollector<'_>{
    fn attr64(a:&crate::AttributeData)->Result<crate::AttributeData,PLYError>{
        let mut v=Vec::with_capacity(a.count()*a.item_size());
        for i in 0..a.count(){for j in 0..a.item_size(){v.push(a.get_component(i,j).map_err(typed_error)?);}}
        Ok(crate::AttributeData::F64(crate::BufferAttribute::new(v,a.item_size(),false).map_err(typed_error)?))
    }
    fn legacy(g:&BufferGeometry)->Result<crate::BufferGeometryData,PLYError>{
        g.validate()?;let mut out=crate::BufferGeometryData::new();
        out.set_attribute("position",crate::BufferAttribute::new(g.positions.iter().flat_map(|p|p.to_array().map(f64::from)).collect(),3,false).map_err(typed_error)?).map_err(typed_error)?;
        if !g.normals.is_empty(){out.set_attribute("normal",crate::BufferAttribute::new(g.normals.iter().flat_map(|p|p.to_array().map(f64::from)).collect(),3,false).map_err(typed_error)?).map_err(typed_error)?;}
        if !g.uvs.is_empty(){out.set_attribute("uv",crate::BufferAttribute::new(g.uvs.iter().flat_map(|p|[f64::from(p.x),f64::from(p.y)]).collect(),2,false).map_err(typed_error)?).map_err(typed_error)?;}
        if !g.colors.is_empty(){out.set_attribute("color",crate::BufferAttribute::new(g.colors.iter().flat_map(|p|p.to_array().map(f64::from)).collect(),3,false).map_err(typed_error)?).map_err(typed_error)?;}
        out.index=Some(g.indices.clone());Ok(out)
    }
    fn append(&mut self,mut g:crate::BufferGeometryData,m:crate::Matrix4,points:bool,instance_color:Option<Color>)->Result<(),PLYError>{
        g.validate().map_err(typed_error)?;
        if !g.morph_attributes.is_empty()||!self.options.export.allow_drop_groups&&!g.groups.is_empty(){return Err(PLYError::Unsupported);}
        let vertex_count=g.vertex_count().map_err(typed_error)?;let count=g.index.as_ref().map_or(vertex_count,Vec::len);
        if g.draw_range.start!=0||g.draw_range.count.is_some_and(|n|n!=count){return Err(PLYError::Unsupported);}
        if vertex_count==0||points&&vertex_count!=count||!points&&count%3!=0{return Err(PLYError::Unsupported);}
        if self.parts.len()>=1024{return Err(PLYError::Limit);}
        self.vertices=self.vertices.checked_add(vertex_count).filter(|&n|n<=MAX_VERTICES).ok_or(PLYError::Limit)?;
        if !points{self.triangles=self.triangles.checked_add(count/3).filter(|&n|n<=MAX_TRIANGLES).ok_or(PLYError::Limit)?;}
        let base=&self.options.export.base;
        for name in g.attributes.keys(){
            if !matches!(name.as_str(),"position"|"normal"|"uv"|"color")&&!self.options.export.custom_property_mapping.contains_key(name)&&!self.options.export.allow_unmapped_attributes{return Err(PLYError::Unsupported);}
        }
        g.attributes.retain(|name,_|match name.as_str(){
            "position"=>true,"normal"=>base.normals,"uv"=>base.uvs,"color"=>base.colors,
            _=>self.options.export.custom_property_mapping.contains_key(name),
        });
        self.scalars=g.attributes.values().try_fold(self.scalars,|n,a|n.checked_add(a.count()*a.item_size()).filter(|&n|n<=16_777_216).ok_or(PLYError::Limit))?;
        for a in g.attributes.values_mut(){*a=Self::attr64(a)?;}
        let e=m.elements;if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0||e.iter().any(|v|!v.is_finite()){return Err(PLYError::Unsupported);}
        if let Some(c)=instance_color.filter(|c|*c!=Color::WHITE).filter(|_|base.colors){
            if !c.is_finite(){return Err(PLYError::InvalidValue);}
            let mut a=if let Some(a)=g.get_attribute("color"){a.clone()}else{
                self.scalars=self.scalars.checked_add(vertex_count*3).filter(|&n|n<=16_777_216).ok_or(PLYError::Limit)?;
                crate::AttributeData::F64(crate::BufferAttribute::new(vec![1.0;vertex_count*3],3,false).map_err(typed_error)?)
            };
            if !matches!(a.item_size(),3|4){return Err(PLYError::IncompleteAttribute);}
            for i in 0..a.count(){for (j,c) in c.to_array().into_iter().enumerate(){let x=a.get_component(i,j).map_err(typed_error)?*f64::from(c);a.set_component(i,j,x).map_err(typed_error)?;}}
            g.set_attribute("color",a).map_err(typed_error)?;
        }
        g.apply_matrix4(m).map_err(typed_error)?;g.groups.clear();g.draw_range=crate::DrawRange{start:0,count:None};
        if points{
            // In a mixed PLY, point vertices are retained without a face. If
            // there are no triangles the final output is a point-only PLY.
            if g.index.is_some(){g=g.to_non_indexed().map_err(typed_error)?;}
            g.index=Some(Vec::new());
        }else{
            let mut idx=g.index.take().unwrap_or_else(||(0..vertex_count as u32).collect());
            let det=m.determinant_affine().map_err(|_|PLYError::InvalidValue)?;
            if !det.is_finite()||det==0.0{return Err(PLYError::InvalidValue);}
            if det<0.0{for t in idx.chunks_exact_mut(3){t.swap(1,2);}}
            g.index=Some(idx);
        }
        g.validate().map_err(typed_error)?;self.parts.push(g);Ok(())
    }
    fn visit(&mut self,node:&crate::Node,parent:crate::Matrix4,depth:usize)->Result<(),PLYError>{
        use crate::{Node,AdditionalObject};
        self.nodes=self.nodes.checked_add(1).filter(|&n|n<=100_000).ok_or(PLYError::Limit)?;
        if depth>=128{return Err(PLYError::Limit);}
        if self.options.only_visible&&!node.object().visible{return Ok(());}
        let world=parent.multiplied(node.object().local_matrix().map_err(|_|PLYError::InvalidValue)?);
        match node{
            Node::Mesh(m)=>self.append(Self::legacy(&m.geometry)?,world,false,None)?,
            Node::Instanced(m)=>for(i,instance)in m.instances.iter().enumerate(){
                if self.options.only_visible&&!instance.visible{continue;}
                self.append(Self::legacy(&m.geometry)?,world.multiplied(instance.local_matrix().map_err(|_|PLYError::InvalidValue)?),false,m.instance_colors.get(&i).copied())?;
            },
            Node::Additional(a)=>match a.as_ref(){
                AdditionalObject::TypedInstanced(m)=>{
                    if m.instances.len()>100_000{return Err(PLYError::Limit);}
                    for(i,instance)in m.instances.iter().enumerate(){
                        if self.options.only_visible&&!instance.visible{continue;}
                        if self.parts.len()>=1024{return Err(PLYError::Limit);}
                        let weights=m.get_morph_at(i).map_err(|_|PLYError::InvalidValue)?;
                        let g=if m.geometry.morph_attributes.is_empty(){(*m.geometry).clone()}else{crate::compute_morphed_attributes(&m.geometry,&weights).map_err(typed_error)?};
                        self.append(g,world.multiplied(instance.local_matrix().map_err(|_|PLYError::InvalidValue)?),false,Some(m.get_color_at(i).map_err(|_|PLYError::InvalidValue)?))?;
                    }
                },
                AdditionalObject::TypedMesh(m)=>{let g=if m.geometry.morph_attributes.is_empty(){m.geometry.clone()}else{crate::compute_morphed_attributes(&m.geometry,&m.morph_weights).map_err(typed_error)?};self.append(g,world,false,None)?;},
                AdditionalObject::MultiMesh(m)=>for p in &m.primitives{self.append(Self::legacy(&p.geometry)?,world,false,None)?;},
                AdditionalObject::Batched(b)=>for instance in b.instances.iter().flatten(){
                    if self.options.only_visible&&!instance.object.visible{continue;}
                    let g=b.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(PLYError::InvalidValue)?;
                    self.append(Self::legacy(g)?,world.multiplied(instance.object.local_matrix().map_err(|_|PLYError::InvalidValue)?),false,Some(instance.color))?;
                },
                AdditionalObject::Points(p)=>{
                    p.geometry.validate().map_err(|_|PLYError::InvalidValue)?;let mut g=crate::BufferGeometryData::new();
                    g.set_attribute("position",crate::BufferAttribute::new(p.geometry.positions.iter().flat_map(|p|p.to_array().map(f64::from)).collect(),3,false).map_err(typed_error)?).map_err(typed_error)?;
                    p.validate_vertex_alpha().map_err(|_|PLYError::InvalidValue)?;p.validate_uvs().map_err(|_|PLYError::InvalidValue)?;
                    if !p.vertex_alpha.is_empty(){
                        let rgba=p.vertex_alpha.iter().enumerate().flat_map(|(i,&a)|{let [r,g,b]=p.geometry.colors.get(i).copied().unwrap_or(Color::WHITE).to_array();[r,g,b,a].map(f64::from)}).collect();
                        g.set_attribute("color",crate::BufferAttribute::new(rgba,4,false).map_err(typed_error)?).map_err(typed_error)?;
                    }else if !p.geometry.colors.is_empty(){g.set_attribute("color",crate::BufferAttribute::new(p.geometry.colors.iter().flat_map(|c|c.to_array().map(f64::from)).collect(),3,false).map_err(typed_error)?).map_err(typed_error)?;}
                    if !p.uvs.is_empty(){g.set_attribute("uv",crate::BufferAttribute::new(p.uvs.iter().flat_map(|uv|uv.to_array().map(f64::from)).collect(),2,false).map_err(typed_error)?).map_err(typed_error)?;}
                    self.append(g,world,true,None)?;
                },
                AdditionalObject::Lod(_)=>return Err(PLYError::Unsupported),
                // PLY supports points and meshes only. Lines, sprites and
                // camera/light metadata are intentionally not exported.
                _=>{}
            },_=>{}
        }
        for child in node.children(){self.visit(child,world,depth+1)?;}Ok(())
    }
    fn finish(mut self)->Result<PlyTypedData,PLYError>{
        if self.parts.is_empty(){return Err(PLYError::MissingPosition);}
        let mut shape=std::collections::BTreeMap::<String,usize>::new();
        for g in &self.parts{for (name,a) in &g.attributes{
            let size=a.item_size();
            if let Some(&old)=shape.get(name){
                if old!=size&&name!="color"{return Err(PLYError::IncompleteAttribute);}
                if name=="color"&&!matches!(size,3|4){return Err(PLYError::IncompleteAttribute);}
            }
            shape.entry(name.clone()).and_modify(|n|*n=(*n).max(size)).or_insert(size);
        }}
        let stride=shape.values().sum::<usize>();
        if self.vertices.checked_mul(stride).and_then(|n|n.checked_add(self.triangles*3)).is_none_or(|n|n>16_777_216){return Err(PLYError::Limit);}
        for g in &mut self.parts{
            let n=g.vertex_count().map_err(typed_error)?;
            for (name,&size) in &shape{
                if let Some(a)=g.get_attribute(name){
                    if name=="color"&&a.item_size()==3&&size==4{
                        let mut v=Vec::with_capacity(n*4);for i in 0..n{for j in 0..3{v.push(a.get_component(i,j).map_err(typed_error)?);}v.push(1.0);}
                        g.set_attribute(name.clone(),crate::BufferAttribute::new(v,4,false).map_err(typed_error)?).map_err(typed_error)?;
                    }else if a.item_size()!=size{return Err(PLYError::IncompleteAttribute);}
                    continue;
                }
                if self.options.missing_attributes==PlySceneAttributePolicy::RejectMissing||!matches!(name.as_str(),"normal"|"uv"|"color"){return Err(PLYError::IncompleteAttribute);}
                let v=if name=="color"{1.0}else{0.0};g.set_attribute(name.clone(),crate::BufferAttribute::new(vec![v;n*size],size,false).map_err(typed_error)?).map_err(typed_error)?;
            }
        }
        let refs:Vec<_>=self.parts.iter().collect();
        let mut geometry=crate::merge_geometry_data(&refs,crate::GeometryMergeGroups::None).map_err(typed_error)?;
        let primitive=if self.triangles==0{geometry.index=None;PlyPrimitive::Points}else{PlyPrimitive::Triangles};
        geometry.validate().map_err(typed_error)?;
        Ok(PlyTypedData{geometry,primitive,format:self.options.export.base.format,comments:Vec::new(),object_info:Vec::new()})
    }
}
impl PLYExporter{
    /// Static scene flattening in world coordinates. Mixed meshes and points
    /// are represented by a vertex table with mesh faces and unreferenced point
    /// vertices. PLY does not retain node hierarchy, materials or texture data.
    pub fn parse_scene(&self,scene:&crate::Scene,options:&PlySceneOptions)->Result<Vec<u8>,PLYError>{
        let mut c=PlySceneCollector{parts:Vec::new(),triangles:0,vertices:0,scalars:0,nodes:0,options};
        for n in &scene.children{c.visit(n,crate::Matrix4::new(),0)?;}
        self.parse_typed(&c.finish()?,&options.export)
    }
    pub fn parse_node(&self,node:&crate::Node,options:&PlySceneOptions)->Result<Vec<u8>,PLYError>{
        let mut c=PlySceneCollector{parts:Vec::new(),triangles:0,vertices:0,scalars:0,nodes:0,options};c.visit(node,crate::Matrix4::new(),0)?;
        self.parse_typed(&c.finish()?,&options.export)
    }
}
