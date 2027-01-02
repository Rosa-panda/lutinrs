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
