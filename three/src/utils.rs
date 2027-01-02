//! Portable CPU utility functions, not browser or GPU bindings.
//! Public reference contracts: Three.js r188 (ef8cc6431ec0caea30aa9326dcf5d55d83f77391),
//! src/extras/{DataUtils,ShapeUtils,ImageUtils,TextureUtils}.js and src/loaders/LoaderUtils.js.
use crate::{GeometryError,Path,Shape,ShapeGeometry,Vector2};
use std::{collections::BTreeMap,fmt};

const MAX_POLYGON_POINTS:usize=4096;
const MAX_IMAGE_COMPONENTS:usize=16_777_216;
const MAX_KEY_BYTES:usize=4096;
const MAX_TEXT_BYTES:usize=64*1024*1024;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum UtilsError{InvalidValue,InvalidLayout,InvalidKey,InvalidUtf8,Limit,Geometry(GeometryError)}
impl fmt::Display for UtilsError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"utility error: {self:?}")}}
impl std::error::Error for UtilsError{}
impl From<GeometryError> for UtilsError{fn from(e:GeometryError)->Self{Self::Geometry(e)}}

pub struct DataUtils;
impl DataUtils{
    /// Convert to IEEE binary16 bits, round-to-nearest ties-to-even. Preserves
    /// signed zero/infinity; finite overflow rounds to infinity. NaN becomes a
    /// quiet NaN with the input sign; payloads are not preserved by the encoder.
    pub fn to_half_float_ieee(value:f32)->u16{
        let bits=value.to_bits();
        let sign=((bits>>16)&0x8000) as u16;
        let exponent=((bits>>23)&0xff) as i32;
        let fraction=bits&0x007f_ffff;
        if exponent==255{return sign|if fraction==0{0x7c00}else{0x7e00}}
        // All f32 subnormals are below the half's rounding threshold.
        if exponent==0{return sign}
        let e=exponent-127;
        if e>15{return sign|0x7c00}
        fn shift_even(x:u32,k:u32)->u32{
            let q=x>>k;
            let r=x&((1u32<<k)-1);
            let halfway=1u32<<(k-1);
            q+(r>halfway||(r==halfway&&q&1!=0)) as u32
        }
        if e>=-14{
            // The rounded significand may carry into the next exponent.
            let magnitude=(((e+15) as u32)<<10)+shift_even(fraction,13);
            sign|magnitude as u16
        }else if e>=-25{
            let significand=0x0080_0000|fraction;
            sign|shift_even(significand,(-e-1) as u32) as u16
        }else{sign}
    }
    /// Saturating variant for ordinary half-float attribute values. It follows
    /// Three.js' finite-value clamp range, but uses ties-to-even instead of truncation.
    /// Infinity saturates to the largest finite value; NaN remains NaN.
    pub fn to_half_float(value:f32)->u16{
        if value.is_nan(){Self::to_half_float_ieee(value)}
        else{Self::to_half_float_ieee(value.clamp(-65504.0,65504.0))}
    }
    /// Decode every binary16 bit pattern to f32, including signed zero and subnormals.
    /// NaN payload bits are expanded into the f32 mantissa.
    pub fn from_half_float(bits:u16)->f32{
        let sign=((bits as u32)&0x8000)<<16;
        let exponent=(bits>>10)&0x1f;
        let fraction=(bits&0x03ff) as u32;
        if exponent==0{
            if fraction==0{return f32::from_bits(sign)}
            // All half subnormals are exactly representable in f32.
            let magnitude=(fraction as f32)*(1.0/16_777_216.0);
            return f32::from_bits(sign|magnitude.to_bits())
        }
        if exponent==31{return f32::from_bits(sign|0x7f80_0000|(fraction<<13))}
        f32::from_bits(sign|(((exponent as u32)+112)<<23)|(fraction<<13))
    }
}

pub struct ShapeUtils;
impl ShapeUtils{
    /// Signed XY polygon area. Counter-clockwise contours are positive.
    /// An explicitly repeated closing point is allowed. This is an algebraic
    /// area, not a simple-polygon validation.
    pub fn area(contour:&[Vector2])->Result<f64,UtilsError>{
        if contour.len()>MAX_POLYGON_POINTS{return Err(UtilsError::Limit)}
        if contour.iter().any(|p|!p.is_finite()){return Err(UtilsError::InvalidValue)}
        if contour.len()<3{return Ok(0.0)}
        // Evaluate triangles relative to the first vertex to reduce loss from
        // large translated coordinates. Accumulate in f64.
        let o=contour[0];
        let mut double_area=0.0;
        for w in contour[1..].windows(2){
            let ax=w[0].x as f64-o.x as f64;let ay=w[0].y as f64-o.y as f64;
            let bx=w[1].x as f64-o.x as f64;let by=w[1].y as f64-o.y as f64;
            double_area+=ax*by-ay*bx;
        }
        Ok(double_area*0.5)
    }
    pub fn is_clockwise(contour:&[Vector2])->Result<bool,UtilsError>{Ok(Self::area(contour)?<0.0)}
    /// Triangulates one simple outer contour and up to 32 separate non-touching
    /// holes, using the crate's existing validated ShapeGeometry cap algorithm.
    /// Input order is retained for indices: outer ring then each hole, omitting
    /// a repeated closing vertex from each ring. Collinear unused input vertices
    /// can remain unreferenced. Repeated nonclosing coordinates are rejected.
    /// Result faces are oriented +Z. Unsupported/intersecting rings fail explicitly.
    pub fn triangulate_shape(contour:&[Vector2],holes:&[Vec<Vector2>])->Result<Vec<[u32;3]>,UtilsError>{
        if holes.len()>32{return Err(UtilsError::Limit)}
        let mut total=contour.len();
        if total>MAX_POLYGON_POINTS{return Err(UtilsError::Limit)}
        for ring in holes{total=total.checked_add(ring.len()).filter(|&n|n<=MAX_POLYGON_POINTS).ok_or(UtilsError::Limit)?;}
        fn key(p:Vector2)->(u32,u32){(if p.x==0.0{0}else{p.x.to_bits()},if p.y==0.0{0}else{p.y.to_bits()})}
        fn path(ring:&[Vector2],map:&mut BTreeMap<(u32,u32),u32>,index:&mut u32)->Result<Path,UtilsError>{
            let points=if ring.len()>2&&ring.first()==ring.last(){&ring[..ring.len()-1]}else{ring};
            if points.len()<3||points.iter().any(|p|!p.is_finite()){return Err(UtilsError::InvalidValue)}
            let mut path=Path::new();
            path.move_to(points[0].x,points[0].y);
            for (i,&p) in points.iter().enumerate(){
                if map.insert(key(p),*index).is_some(){return Err(UtilsError::InvalidValue)}
                *index+=1;
                if i!=0{path.line_to(p.x,p.y);}
            }
            path.close_path();Ok(path)
        }
        let mut map=BTreeMap::new();let mut index=0;
        let mut shape=Shape::new();shape.contour=path(contour,&mut map,&mut index)?;
        for ring in holes{shape.holes.push(path(ring,&mut map,&mut index)?);}
        let geometry=ShapeGeometry::try_new(&shape,1)?;
        let g=geometry.as_geometry();
        let mut faces=Vec::new();
        faces.try_reserve_exact(g.indices.len()/3).map_err(|_|UtilsError::Limit)?;
        for tri in g.indices.chunks_exact(3){
            let mut out=[0;3];
            for i in 0..3{
                let p=g.positions[tri[i] as usize];
                out[i]=*map.get(&key(Vector2::new(p.x,p.y))).ok_or(UtilsError::InvalidValue)?;
            }
            faces.push(out);
        }
        Ok(faces)
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum PixelChannels{Rgb,Rgba}
impl PixelChannels{pub const fn count(self)->usize{match self{Self::Rgb=>3,Self::Rgba=>4}}}
fn image_len(width:usize,height:usize,channels:PixelChannels,len:usize)->Result<(),UtilsError>{
    if width==0||height==0{return Err(UtilsError::InvalidLayout)}
    let expected=width.checked_mul(height).and_then(|n|n.checked_mul(channels.count())).filter(|&n|n<=MAX_IMAGE_COMPONENTS).ok_or(UtilsError::Limit)?;
    if expected!=len{return Err(UtilsError::InvalidLayout)}Ok(())
}
fn check_unit(c:f32)->Result<(),UtilsError>{if c.is_finite()&&(0.0..=1.0).contains(&c){Ok(())}else{Err(UtilsError::InvalidValue)}}
fn decode_srgb(c:f32)->f32{if c<=0.04045{c/12.92}else{((c+0.055)/1.055).powf(2.4)}}
fn encode_srgb(c:f32)->f32{if c<=0.0031308{c*12.92}else{1.055*c.powf(1.0/2.4)-0.055}}
pub struct ImageUtils;
impl ImageUtils{
    pub fn srgb_to_linear(value:f32)->Result<f32,UtilsError>{check_unit(value)?;Ok(decode_srgb(value))}
    pub fn linear_to_srgb(value:f32)->Result<f32,UtilsError>{check_unit(value)?;Ok(encode_srgb(value).clamp(0.0,1.0))}
    /// Convert packed RGB/RGBA u8 sRGB pixels to linear f32. Alpha is a
    /// coverage channel and is normalized without applying the color transfer.
    /// No codecs, color profiles, row padding or browser image types.
    pub fn srgb8_to_linear(width:usize,height:usize,channels:PixelChannels,src:&[u8])->Result<Vec<f32>,UtilsError>{
        image_len(width,height,channels,src.len())?;
        let mut out=Vec::new();out.try_reserve_exact(src.len()).map_err(|_|UtilsError::Limit)?;
        let rgb_lut:[f32;256]=std::array::from_fn(|i|decode_srgb(i as f32/255.0));
        for pixel in src.chunks_exact(channels.count()){
            out.extend(pixel[..3].iter().map(|&v|rgb_lut[v as usize]));
            if channels==PixelChannels::Rgba{out.push(pixel[3] as f32/255.0)}
        }
        Ok(out)
    }
    /// Quantize packed linear f32 RGB/RGBA in [0,1] to sRGB u8. The alpha
    /// channel stays linear, and values outside the normalized range fail.
    pub fn linear_to_srgb8(width:usize,height:usize,channels:PixelChannels,src:&[f32])->Result<Vec<u8>,UtilsError>{
        image_len(width,height,channels,src.len())?;
        for &v in src{check_unit(v)?;}
        let mut out=Vec::new();out.try_reserve_exact(src.len()).map_err(|_|UtilsError::Limit)?;
        let quantize=|v:f32|(v.clamp(0.0,1.0)*255.0).round() as u8;
        for pixel in src.chunks_exact(channels.count()){
            out.extend(pixel[..3].iter().map(|&v|quantize(encode_srgb(v))));
            if channels==PixelChannels::Rgba{out.push(quantize(pixel[3]))}
        }
        Ok(out)
    }
}

/// The UV scaling and offset returned by a fit operation. A contain transform
/// can map parts of the destination outside [0,1]; consumers must provide their
/// own border/letterbox behavior rather than stretch a real texture at its edges.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct TextureFit{pub repeat:Vector2,pub offset:Vector2}
impl TextureFit{
    pub fn transform_uv(self,uv:Vector2)->Result<Vector2,UtilsError>{
        if !uv.is_finite()||!self.repeat.is_finite()||!self.offset.is_finite(){return Err(UtilsError::InvalidValue)}
        let out=Vector2::new(uv.x*self.repeat.x+self.offset.x,uv.y*self.repeat.y+self.offset.y);
        if !out.is_finite(){return Err(UtilsError::InvalidValue)}Ok(out)
    }
    pub fn contains_uv(self,uv:Vector2)->Result<bool,UtilsError>{
        let p=self.transform_uv(uv)?;Ok((0.0..=1.0).contains(&p.x)&&(0.0..=1.0).contains(&p.y))
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TextureLayout{
    /// Scalar components stored without row padding; 1..=4 channels and 1,2,4 bytes each.
    Uncompressed{channels:usize,bytes_per_component:usize},
    /// One packed pixel representation (1,2,4,8 bytes).
    Packed{bytes_per_pixel:usize},
    /// Rectangular compressed blocks with explicit dimensions and bytes per block.
    Blocks{block_width:usize,block_height:usize,bytes_per_block:usize},
}
pub struct TextureUtils;
impl TextureUtils{
    /// Default UV transform, stretching to fill the destination.
    pub fn fill()->TextureFit{TextureFit{repeat:Vector2::new(1.0,1.0),offset:Vector2::new(0.0,0.0)}}
    fn aspect_ratio(texture_aspect:f32,surface_aspect:f32)->Result<f64,UtilsError>{
        if !texture_aspect.is_finite()||!surface_aspect.is_finite()||texture_aspect<=0.0||surface_aspect<=0.0{return Err(UtilsError::InvalidValue)}
        Ok(surface_aspect as f64/texture_aspect as f64)
    }
    fn fit(x:f64,y:f64)->Result<TextureFit,UtilsError>{
        let repeat=Vector2::new(x as f32,y as f32);
        if !repeat.is_finite()||repeat.x<=0.0||repeat.y<=0.0{return Err(UtilsError::InvalidValue)}
        Ok(TextureFit{repeat,offset:Vector2::new((1.0-repeat.x)*0.5,(1.0-repeat.y)*0.5)})
    }
    /// Fit the entire source centered without cropping. Requires explicit border filling.
    pub fn contain(texture_aspect:f32,surface_aspect:f32)->Result<TextureFit,UtilsError>{
        let r=Self::aspect_ratio(texture_aspect,surface_aspect)?;
        Self::fit(r.max(1.0),(1.0/r).max(1.0))
    }
    /// Fill the destination centered without stretching, cropping the excess source.
    pub fn cover(texture_aspect:f32,surface_aspect:f32)->Result<TextureFit,UtilsError>{
        let r=Self::aspect_ratio(texture_aspect,surface_aspect)?;
        Self::fit(r.min(1.0),(1.0/r).min(1.0))
    }
    /// Exact byte count for one tightly packed 2D level. Block coverage rounds
    /// outward to whole blocks. No mip-chain, alignment padding, layers or
    /// backend-specific minimum block constraints.
    pub fn get_byte_length(width:usize,height:usize,layout:TextureLayout)->Result<usize,UtilsError>{
        if width==0||height==0{return Err(UtilsError::InvalidLayout)}
        let (w,h,bytes)=match layout{
            TextureLayout::Uncompressed{channels,bytes_per_component}=>{
                if !(1..=4).contains(&channels)||!matches!(bytes_per_component,1|2|4){return Err(UtilsError::InvalidLayout)}
                (width,height,channels*bytes_per_component)
            }
            TextureLayout::Packed{bytes_per_pixel}=>{
                if !matches!(bytes_per_pixel,1|2|4|8){return Err(UtilsError::InvalidLayout)}
                (width,height,bytes_per_pixel)
            }
            TextureLayout::Blocks{block_width,block_height,bytes_per_block}=>{
                if block_width==0||block_height==0||bytes_per_block==0{return Err(UtilsError::InvalidLayout)}
                let ceil=|n:usize,d:usize|n/d+(n%d!=0) as usize;
                (ceil(width,block_width),ceil(height,block_height),bytes_per_block)
            }
        };
        w.checked_mul(h).and_then(|n|n.checked_mul(bytes)).ok_or(UtilsError::Limit)
    }
}

pub struct LoaderUtils;
impl LoaderUtils{
    /// Decode handed-in bytes as UTF-8, removing an initial UTF-8 BOM.
    /// Does not replace malformed bytes, access files or perform network requests.
    pub fn decode_text(bytes:&[u8])->Result<&str,UtilsError>{
        if bytes.len()>MAX_TEXT_BYTES{return Err(UtilsError::Limit)}
        let bytes=bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes);
        std::str::from_utf8(bytes).map_err(|_|UtilsError::InvalidUtf8)
    }
    /// Restricted slash-separated relative asset keys for an in-memory lookup.
    /// No absolute paths, traversal components, percent escapes, URL schemes,
    /// query/fragment or platform separators. This is not a filesystem sandbox.
    pub fn validate_key(key:&str)->Result<(),UtilsError>{
        if key.is_empty()||key.len()>MAX_KEY_BYTES||key.chars().any(|c|c.is_control()||matches!(c,'\\'|':'|'%'|'?'|'#')){
            return Err(UtilsError::InvalidKey)
        }
        if key.split('/').any(|p|p.is_empty()||p=="."||p==".."){return Err(UtilsError::InvalidKey)}
        Ok(())
    }
    /// Prefix including the final slash, or empty for a root-level key.
    pub fn extract_key_base(key:&str)->Result<&str,UtilsError>{
        Self::validate_key(key)?;
        Ok(key.rfind('/').map_or("",|i|&key[..i+1]))
    }
    /// Join a previously extracted base with a relative asset key; no traversal
    /// is allowed even if it would stay inside the logical asset tree.
    pub fn resolve_key(base:&str,relative:&str)->Result<String,UtilsError>{
        Self::validate_key(relative)?;
        if !base.is_empty(){
            let prefix=base.strip_suffix('/').ok_or(UtilsError::InvalidKey)?;
            Self::validate_key(prefix)?;
        }
        let len=base.len().checked_add(relative.len()).filter(|&n|n<=MAX_KEY_BYTES).ok_or(UtilsError::Limit)?;
        let mut out=String::new();out.try_reserve_exact(len).map_err(|_|UtilsError::Limit)?;
        out.push_str(base);out.push_str(relative);Ok(out)
    }
}
