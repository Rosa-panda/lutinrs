//! glTF 2.0 binary export for static owned scenes, supported PBR maps and primitive modes.
use crate::{
    BufferGeometry, CameraNode, Color, Euler, GeometryError, Light, LightKind, MeshStandardMaterial, Node, Object3D, Quaternion, Scene,
};
use std::{collections::HashMap, error::Error, fmt};

const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_NODES: usize = 100_000;
const MAX_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    Geometry(GeometryError),
    InvalidTransform,
    InvalidMaterial,
    InvalidAttribute,
    InvalidLight,
    InvalidCamera,
    UnsupportedFeature(&'static str),
    TooLarge,
}
impl From<GeometryError> for ExportError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}
impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GLB export failed: {self:?}")
    }
}
impl Error for ExportError {}

fn quote(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c <= '\u{1f}' => {
                write!(&mut out, "\\u{:04x}", c as u32).expect("writing to String");
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
fn nums(v: &[f32]) -> String {
    format!(
        "[{}]",
        v.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn ids(v: &[usize]) -> String {
    format!(
        "[{}]",
        v.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn unit(v: f32) -> bool {
    v.is_finite() && (0.0..=1.0).contains(&v)
}
/// Lossy texture export is explicitly opt-in and applied only to encoded
/// sRGB maps with fully opaque output. Data/alpha-bearing maps remain PNG.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum GltfTextureEncoding{#[default]Png,CompressedPng,OpaqueSrgbJpeg(crate::JpegEncodeOptions)}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct GltfContainerOptions{pub gpu_instances:bool,pub texture_encoding:GltfTextureEncoding}
#[derive(Default)]
struct Writer {
    bin: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
    nodes: Vec<String>,
    meshes: Vec<String>,
    materials: Vec<String>,
    material_ids: HashMap<String, usize>,
    json_bytes: usize,
    emissive_strength: bool,
    clearcoat: bool,
    unlit: bool,
    physical_extensions:std::collections::BTreeSet<&'static str>,
    texture_transform:bool,r188_material_extensions:bool,
    gpu_instances:bool,gpu_instances_used:bool,texture_encoding:GltfTextureEncoding,
    lights: Vec<String>,
    cameras: Vec<String>,
    images:Vec<String>, textures:Vec<String>, samplers:Vec<String>, texture_ids:HashMap<(usize,bool),usize>,
}
impl Writer {
    fn check_bytes(&self, add: usize) -> Result<(), ExportError> {
        if self
            .bin
            .len()
            .checked_add(self.json_bytes)
            .and_then(|n| n.checked_add(add))
            .is_none_or(|n| n > MAX_BYTES)
        {
            Err(ExportError::TooLarge)
        } else {
            Ok(())
        }
    }
    fn account_json(&mut self, len: usize) -> Result<(), ExportError> {
        let add = len.checked_add(1).ok_or(ExportError::TooLarge)?;
        self.check_bytes(add)?;
        self.json_bytes += add;
        Ok(())
    }
    fn view(&mut self, start: usize, target: u32) -> Result<usize, ExportError> {
        let i = self.views.len();
        let json = format!(
            "{{\"buffer\":0,\"byteOffset\":{start},\"byteLength\":{},\"target\":{target}}}",
            self.bin.len() - start
        );
        self.account_json(json.len())?;
        self.views.push(json);
        Ok(i)
    }
    fn floats<const N: usize>(
        &mut self,
        values: impl Iterator<Item = [f32; N]>,
        count: usize,
        kind: &str,
        bounds: Option<([f32; 3], [f32; 3])>,
    ) -> Result<usize, ExportError> {
        let bytes = count
            .checked_mul(N)
            .and_then(|n| n.checked_mul(4))
            .ok_or(ExportError::TooLarge)?;
        self.check_bytes(bytes)?;
        let start = self.bin.len();
        for v in values {
            for x in v {
                self.bin.extend(x.to_le_bytes());
            }
        }
        let view = self.view(start, 34962)?;
        let extra = bounds.map_or_else(String::new, |(min, max)| {
            format!(",\"min\":{},\"max\":{}", nums(&min), nums(&max))
        });
        let i = self.accessors.len();
        let json=format!("{{\"bufferView\":{view},\"componentType\":5126,\"count\":{count},\"type\":\"{kind}\"{extra}}}");
        self.account_json(json.len())?;
        self.accessors.push(json);
        Ok(i)
    }
    fn indices(&mut self, values: &[u32]) -> Result<usize, ExportError> {
        self.check_bytes(values.len().checked_mul(4).ok_or(ExportError::TooLarge)?)?;
        let start = self.bin.len();
        for x in values {
            self.bin.extend(x.to_le_bytes());
        }
        let view = self.view(start, 34963)?;
        let i = self.accessors.len();
        let json = format!(
            "{{\"bufferView\":{view},\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}",
            values.len()
        );
        self.account_json(json.len())?;
        self.accessors.push(json);
        Ok(i)
    }
    fn map_texture(&mut self,texture:&std::sync::Arc<crate::Texture>,srgb:bool,cache:bool)->Result<usize,ExportError>{
        use crate::{TextureFilter as F,Wrapping as W,SourceData as S,TextureMapping as M,ColorManagement,ColorSpace};
        let key=(std::sync::Arc::as_ptr(texture)as usize,srgb);
        if cache{if let Some(&i)=self.texture_ids.get(&key){return Ok(i);}}
        if texture.mapping!=M::Uv||texture.premultiply_alpha{return Err(ExportError::UnsupportedFeature("GLB texture mapping/premultiplication"));}
        let S::Image(img)=&texture.source.data else{return Err(ExportError::UnsupportedFeature("GLB base texture must be 2D image"));};
        if img.depth!=1||img.width>4096||img.height>4096||(img.width as usize).checked_mul(img.height as usize).is_none_or(|n|n>4_194_304){return Err(ExportError::TooLarge);}
        img.validate().map_err(|_|ExportError::InvalidAttribute)?;
        let mut rgba=Vec::with_capacity(img.width as usize*img.height as usize*4);
        for y in 0..img.height{let y=if texture.flip_y{img.height-1-y}else{y};for x in 0..img.width{
            let pixel=img.texel(x,y,0).map_err(|_|ExportError::InvalidAttribute)?;
            let c=ColorManagement::convert(crate::Color::linear(pixel[0],pixel[1],pixel[2]),texture.color_space,if srgb{ColorSpace::Srgb}else{ColorSpace::LinearSrgb});
            if c.to_array().into_iter().chain([pixel[3]]).any(|v|!v.is_finite()||!(-1e-5..=1.00001).contains(&v)){return Err(ExportError::UnsupportedFeature("base texture color outside encoded 8-bit range"));}
            rgba.extend([c.r,c.g,c.b,pixel[3]].map(|v|(v.clamp(0.0,1.0)*255.0).round()as u8));
        }}
        let (encoded,mime)=match self.texture_encoding{
            GltfTextureEncoding::OpaqueSrgbJpeg(options) if srgb&&rgba.chunks_exact(4).all(|p|p[3]==255)=>{
                (crate::encode_jpeg_rgba8(img.width,img.height,&rgba,options).map_err(|e|if e==crate::TextureError::TooLarge{ExportError::TooLarge}else{ExportError::InvalidAttribute})?,"image/jpeg")
            }
            GltfTextureEncoding::CompressedPng=>(crate::encode_png_rgba8_compressed(img.width,img.height,&rgba,srgb).map_err(|_|ExportError::InvalidAttribute)?,"image/png"),
            _=>(crate::encode_png_rgba8(img.width,img.height,&rgba,srgb).map_err(|_|ExportError::InvalidAttribute)?,"image/png"),
        };
        self.check_bytes(encoded.len().checked_add(3).ok_or(ExportError::TooLarge)?)?;
        while !self.bin.len().is_multiple_of(4){self.bin.push(0);}
        let view=self.views.len();let json=format!("{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{}}}",self.bin.len(),encoded.len());
        self.account_json(json.len())?;self.views.push(json);self.bin.extend(encoded);while !self.bin.len().is_multiple_of(4){self.bin.push(0);}
        let image=self.images.len();let json=format!("{{\"bufferView\":{view},\"mimeType\":\"{mime}\"}}");self.account_json(json.len())?;self.images.push(json);
        let wrap=|w|match w{W::ClampToEdge=>33071,W::Repeat=>10497,W::MirroredRepeat=>33648};
        let filter=|f|match f{F::Nearest=>9728,F::Linear=>9729,F::NearestMipmapNearest=>9984,F::LinearMipmapNearest=>9985,F::NearestMipmapLinear=>9986,F::LinearMipmapLinear=>9987};
        if !matches!(texture.mag_filter,F::Nearest|F::Linear){return Err(ExportError::InvalidAttribute);}
        let sampler=self.samplers.len();let json=format!("{{\"magFilter\":{},\"minFilter\":{},\"wrapS\":{},\"wrapT\":{}}}",filter(texture.mag_filter),filter(texture.min_filter),wrap(texture.wrap_s),wrap(texture.wrap_t));
        self.account_json(json.len())?;self.samplers.push(json);
        let i=self.textures.len();let json=format!("{{\"source\":{image},\"sampler\":{sampler}}}");self.account_json(json.len())?;self.textures.push(json);if cache{self.texture_ids.insert(key,i);}Ok(i)
    }
    fn texture_info(&mut self,index:usize,t:&crate::Texture)->Result<String,ExportError>{
        if t.channel>3{return Err(ExportError::UnsupportedFeature("UV channel index"));}
        let m=t.uv_matrix().map_err(|_|ExportError::InvalidAttribute)?.elements;
        let(a,b,c,d)=(m[0],m[1],m[3],m[4]);let sx=a.hypot(b);let sy0=c.hypot(d);let det=a*d-b*c;
        let sy=if det<0.0{-sy0}else{sy0};
        if (a*c+b*d).abs()>1e-5*(sx*sy0).max(1.0){return Err(ExportError::UnsupportedFeature("UV shear not representable by KHR_texture_transform"));}
        let rotation=if sx>1e-8{b.atan2(a)}else if sy0>1e-8{(-c).atan2(d)}else{0.0};
        let (sin,cos)=rotation.sin_cos();
        if [a-sx*cos,b-sx*sin,c+sy*sin,d-sy*cos].into_iter().any(|v|v.abs()>1e-5*sx.max(sy0).max(1.0)){return Err(ExportError::UnsupportedFeature("texture transform decomposition"));}
        let coord=if t.channel==0{String::new()}else{format!(",\"texCoord\":{}",t.channel)};
        let ext=if m==crate::Matrix3::new().elements{String::new()}else{
            self.texture_transform=true;format!(",\"extensions\":{{\"KHR_texture_transform\":{{\"offset\":{},\"rotation\":{rotation},\"scale\":{}}}}}",nums(&[m[6],m[7]]),nums(&[sx,sy]))
        };
        Ok(format!("{{\"index\":{index}{coord}{ext}}}"))
    }
    fn metallic_roughness_texture(&mut self,roughness:Option<&std::sync::Arc<crate::Texture>>,metalness:Option<&std::sync::Arc<crate::Texture>>)->Result<Option<String>,ExportError>{
        use crate::{SourceData,TextureImage,TexelData,PixelFormat,ColorSpace,ColorManagement};
        let Some(base)=roughness.or(metalness)else{return Ok(None);};
        if let(Some(a),Some(b))=(roughness,metalness){if std::sync::Arc::ptr_eq(a,b){let index=self.map_texture(a,false,true)?;return self.texture_info(index,a).map(Some);}}
        let SourceData::Image(img)=&base.source.data else{return Err(ExportError::UnsupportedFeature("metal/rough 2D image"));};
        img.validate().map_err(|_|ExportError::InvalidAttribute)?;
        let count=(img.width as usize).checked_mul(img.height as usize).filter(|&n|n<=4_194_304).ok_or(ExportError::TooLarge)?;
        if img.depth!=1{return Err(ExportError::InvalidAttribute);}
        let compatible=|t:&crate::Texture|{
            t.mapping==base.mapping&&t.wrap_s==base.wrap_s&&t.wrap_t==base.wrap_t&&t.min_filter==base.min_filter&&t.mag_filter==base.mag_filter&&t.channel==base.channel&&t.uv_matrix().ok()==base.uv_matrix().ok()&&t.flip_y==base.flip_y&&!t.premultiply_alpha
        };
        for t in [roughness,metalness].into_iter().flatten(){let SourceData::Image(other)=&t.source.data else{return Err(ExportError::UnsupportedFeature("metal/rough 2D image"));};
            if other.width!=img.width||other.height!=img.height||other.depth!=1||!compatible(t){return Err(ExportError::UnsupportedFeature("metallic/roughness texture layout mismatch"));}other.validate().map_err(|_|ExportError::InvalidAttribute)?;
        }
        let channel=|map:Option<&std::sync::Arc<crate::Texture>>,x:u32,y:u32,c:usize|->Result<u8,ExportError>{
            let Some(map)=map else{return Ok(255);};let SourceData::Image(img)=&map.source.data else{return Err(ExportError::InvalidAttribute);};
            let p=img.texel(x,y,0).map_err(|_|ExportError::InvalidAttribute)?;let color=ColorManagement::convert(crate::Color::linear(p[0],p[1],p[2]),map.color_space,ColorSpace::LinearSrgb).to_array();
            if !unit(color[c]){return Err(ExportError::InvalidAttribute);}Ok((color[c]*255.0).round()as u8)
        };
        let mut data=Vec::with_capacity(count*4);for y in 0..img.height{for x in 0..img.width{data.extend([255,channel(roughness,x,y,1)?,channel(metalness,x,y,2)?,255]);}}
        let image=TextureImage::new(img.width,img.height,1,PixelFormat::Rgba,TexelData::U8(data)).map_err(|_|ExportError::InvalidAttribute)?;
        let mut packed=(**base).clone();packed.replace_source(crate::Source::new(SourceData::Image(image)));packed.color_space=ColorSpace::NoColorSpace;
        let packed=std::sync::Arc::new(packed);let index=self.map_texture(&packed,false,false)?;self.texture_info(index,&packed).map(Some)
    }
    fn material(&mut self, m: &MeshStandardMaterial) -> Result<usize, ExportError> {
        let mut other_maps=m.maps.clone();
        other_maps.map=None;other_maps.normal_map=None;other_maps.ao_map=None;other_maps.emissive_map=None;other_maps.roughness_map=None;other_maps.metalness_map=None;
        other_maps.clearcoat_map=None;other_maps.clearcoat_roughness_map=None;other_maps.clearcoat_normal_map=None;other_maps.transmission_map=None;other_maps.thickness_map=None;other_maps.sheen_color_map=None;other_maps.sheen_roughness_map=None;other_maps.iridescence_map=None;other_maps.iridescence_thickness_map=None;other_maps.anisotropy_map=None;other_maps.specular_intensity_map=None;other_maps.specular_color_map=None;
        if self.r188_material_extensions{other_maps.diffuse_roughness_map=None;other_maps.bump_map=None;}
        if other_maps.has_any(){return Err(ExportError::UnsupportedFeature("glTF advanced material textures"));}
        let base_texture=if let Some(map)=&m.maps.map{let index=self.map_texture(map,true,true)?;format!(",\"baseColorTexture\":{}",self.texture_info(index,map)?)}else{String::new()};
        let metal_rough_texture=if let Some(info)=self.metallic_roughness_texture(m.maps.roughness_map.as_ref(),m.maps.metalness_map.as_ref())?{format!(",\"metallicRoughnessTexture\":{info}")}else{String::new()};
        let mut additional_textures=String::new();
        for (name,map,srgb) in [("normalTexture",m.maps.normal_map.as_ref(),false),("occlusionTexture",m.maps.ao_map.as_ref(),false),("emissiveTexture",m.maps.emissive_map.as_ref(),true)]{
            if let Some(map)=map{
                let index=self.map_texture(map,srgb,true)?;let mut info=self.texture_info(index,map)?;
                if name=="normalTexture"{if !m.normal_scale.is_finite()||m.normal_scale.x!=m.normal_scale.y{return Err(ExportError::UnsupportedFeature("nonuniform normal scale in glTF"));}if m.normal_scale.x!=1.0{info.pop();info.push_str(&format!(",\"scale\":{}}}",m.normal_scale.x));}}
                if name=="occlusionTexture"{if !unit(m.ao_map_intensity){return Err(ExportError::InvalidMaterial);}if m.ao_map_intensity!=1.0{info.pop();info.push_str(&format!(",\"strength\":{}}}",m.ao_map_intensity));}}
                additional_textures.push_str(&format!(",\"{name}\":{info}"));
            }
        }
        m.physical.validate().map_err(|_|ExportError::InvalidMaterial)?;
        if matches!(&m.model,crate::MaterialModel::Basic)&&(m.physical!=crate::PhysicalParameters::default()||m.clearcoat!=0.0||m.clearcoat_roughness!=0.0||m.maps.has_advanced()){return Err(ExportError::UnsupportedFeature("unlit physical extension"));}
        if !matches!(&m.model,crate::MaterialModel::Standard|crate::MaterialModel::Physical|crate::MaterialModel::Basic){return Err(ExportError::UnsupportedFeature("non-glTF material model"));}
        if m.options.side==crate::MaterialSide::Back||m.options.wireframe||m.options.alpha_hash||m.options.stencil_write||!m.options.clipping_planes.is_empty()||m.options.blending!=crate::Blending::Normal{return Err(ExportError::UnsupportedFeature("renderer-specific glTF material state"));}
        if !m.color.to_array().into_iter().all(unit)
            || !m.emissive.to_array().into_iter().all(unit)
            || !unit(m.roughness)
            || !unit(m.metalness)
            || !unit(m.opacity)
            || !unit(m.options.alpha_test)
            || !unit(m.clearcoat)
            || !unit(m.clearcoat_roughness)
            || !m.emissive_intensity.is_finite()
            || m.emissive_intensity < 0.0
        {
            return Err(ExportError::InvalidMaterial);
        }
        if m.name.len() > 1024 * 1024 {
            return Err(ExportError::TooLarge);
        }
        // Extension-specific texture info is generated before temporarily
        // borrowing the extension-name set for the scalar JSON construction.
        let r188_material_extensions=self.r188_material_extensions;
        let mut slot=|name:&str,map:Option<&std::sync::Arc<crate::Texture>>,srgb:bool|->Result<String,ExportError>{
            if let Some(map)=map{
                let index=self.map_texture(map,srgb,true)?;let mut info=self.texture_info(index,map)?;
                if name=="clearcoatNormalTexture"{if !m.clearcoat_normal_scale.is_finite()||m.clearcoat_normal_scale.x!=m.clearcoat_normal_scale.y{return Err(ExportError::UnsupportedFeature("nonuniform clearcoat normal scale in glTF"));}if m.clearcoat_normal_scale.x!=1.0{info.pop();info.push_str(&format!(",\"scale\":{}}}",m.clearcoat_normal_scale.x));}}
                Ok(format!(",\"{name}\":{info}"))
            }else{Ok(String::new())}
        };
        let clearcoat_maps=format!("{}{}{}",slot("clearcoatTexture",m.maps.clearcoat_map.as_ref(),false)?,slot("clearcoatRoughnessTexture",m.maps.clearcoat_roughness_map.as_ref(),false)?,slot("clearcoatNormalTexture",m.maps.clearcoat_normal_map.as_ref(),false)?);
        let transmission_map=slot("transmissionTexture",m.maps.transmission_map.as_ref(),false)?;
        let thickness_map=slot("thicknessTexture",m.maps.thickness_map.as_ref(),false)?;
        let sheen_maps=format!("{}{}",slot("sheenColorTexture",m.maps.sheen_color_map.as_ref(),true)?,slot("sheenRoughnessTexture",m.maps.sheen_roughness_map.as_ref(),false)?);
        let specular_maps=format!("{}{}",slot("specularTexture",m.maps.specular_intensity_map.as_ref(),false)?,slot("specularColorTexture",m.maps.specular_color_map.as_ref(),true)?);
        let iridescence_maps=format!("{}{}",slot("iridescenceTexture",m.maps.iridescence_map.as_ref(),false)?,slot("iridescenceThicknessTexture",m.maps.iridescence_thickness_map.as_ref(),false)?);
        let anisotropy_map=slot("anisotropyTexture",m.maps.anisotropy_map.as_ref(),false)?;
        let (diffuse_roughness_map,bump_map)=if r188_material_extensions{
            (slot("diffuseRoughnessTexture",m.maps.diffuse_roughness_map.as_ref(),false)?,slot("bumpTexture",m.maps.bump_map.as_ref(),false)?)
        }else{(String::new(),String::new())};
        let mut emissive = m.emissive.to_array();
        let mut extensions = Vec::new();
        if matches!(&m.model,crate::MaterialModel::Basic){extensions.push("\"KHR_materials_unlit\":{}".into());self.unlit=true;}
        if m.emissive_intensity > 1.0 {
            extensions.push(format!(
                "\"KHR_materials_emissive_strength\":{{\"emissiveStrength\":{}}}",
                m.emissive_intensity
            ));
            self.emissive_strength = true;
        } else {
            for c in &mut emissive {
                *c *= m.emissive_intensity;
            }
        }
        if m.clearcoat > 0.0 || m.clearcoat_roughness > 0.0 || !clearcoat_maps.is_empty() {
            extensions.push(format!("\"KHR_materials_clearcoat\":{{\"clearcoatFactor\":{},\"clearcoatRoughnessFactor\":{}{clearcoat_maps}}}",m.clearcoat,m.clearcoat_roughness));
            self.clearcoat = true;
        }
        if m.maps.normal_map.is_some()&&m.normal_map_type!=crate::NormalMapType::TangentSpace{return Err(ExportError::UnsupportedFeature("non-tangent-space glTF normal map"));}
        let p=m.physical;let def=crate::PhysicalParameters::default();
        if p.retroreflectivity!=0.0||!r188_material_extensions&&(p.diffuse_roughness!=0.0||m.maps.diffuse_roughness_map.is_some()){return Err(ExportError::UnsupportedFeature("r188 rough diffuse/retroreflective material without enabled glTF extension"));}
        if r188_material_extensions&&(!m.bump_scale.is_finite()||matches!(&m.model,crate::MaterialModel::Basic)&&m.bump_scale!=1.0){return Err(ExportError::InvalidMaterial);}
        let mut physical=|name:&'static str,value:String|{self.physical_extensions.insert(name);extensions.push(format!("\"{name}\":{value}"));};
        if p.ior!=def.ior{physical("KHR_materials_ior",format!("{{\"ior\":{}}}",p.ior));}
        let volume=p.thickness!=def.thickness||p.attenuation_distance!=def.attenuation_distance||p.attenuation_color!=def.attenuation_color||!thickness_map.is_empty();
        if p.transmission!=def.transmission||volume||p.dispersion!=0.0||!transmission_map.is_empty(){physical("KHR_materials_transmission",format!("{{\"transmissionFactor\":{}{transmission_map}}}",p.transmission));}
        if volume {
            let distance=if p.attenuation_distance.is_finite(){format!(",\"attenuationDistance\":{}",p.attenuation_distance)}else{String::new()};
            physical("KHR_materials_volume",format!("{{\"thicknessFactor\":{},\"attenuationColor\":{}{distance}{thickness_map}}}",p.thickness,nums(&p.attenuation_color.to_array())));
        }
        let sheen=p.sheen!=def.sheen||p.sheen_color!=def.sheen_color||p.sheen_roughness!=def.sheen_roughness||!sheen_maps.is_empty();
        if sheen{let c=p.sheen_color.to_array().map(|v|v*p.sheen);physical("KHR_materials_sheen",format!("{{\"sheenColorFactor\":{},\"sheenRoughnessFactor\":{}{sheen_maps}}}",nums(&c),p.sheen_roughness));}
        if p.specular_intensity!=def.specular_intensity||p.specular_color!=def.specular_color||!specular_maps.is_empty(){physical("KHR_materials_specular",format!("{{\"specularFactor\":{},\"specularColorFactor\":{}{specular_maps}}}",p.specular_intensity,nums(&p.specular_color.to_array())));}
        if p.iridescence!=def.iridescence||p.iridescence_ior!=def.iridescence_ior||p.iridescence_thickness_range!=def.iridescence_thickness_range||!iridescence_maps.is_empty(){physical("KHR_materials_iridescence",format!("{{\"iridescenceFactor\":{},\"iridescenceIor\":{},\"iridescenceThicknessMinimum\":{},\"iridescenceThicknessMaximum\":{}{iridescence_maps}}}",p.iridescence,p.iridescence_ior,p.iridescence_thickness_range[0],p.iridescence_thickness_range[1]));}
        if p.anisotropy!=def.anisotropy||p.anisotropy_rotation!=def.anisotropy_rotation||!anisotropy_map.is_empty(){physical("KHR_materials_anisotropy",format!("{{\"anisotropyStrength\":{},\"anisotropyRotation\":{}{anisotropy_map}}}",p.anisotropy,p.anisotropy_rotation));}
        if p.dispersion!=0.0{physical("KHR_materials_dispersion",format!("{{\"dispersion\":{}}}",p.dispersion));}
        if r188_material_extensions&&(p.diffuse_roughness!=0.0||!diffuse_roughness_map.is_empty()){
            physical("KHR_materials_diffuse_roughness",format!("{{\"diffuseRoughnessFactor\":{}{diffuse_roughness_map}}}",p.diffuse_roughness));
        }
        if r188_material_extensions&&(m.bump_scale!=1.0||!bump_map.is_empty()){
            physical("EXT_materials_bump",format!("{{\"bumpFactor\":{}{bump_map}}}",m.bump_scale));
        }
        if m.options.user_data.contains_key("lutinrsPhysical"){return Err(ExportError::UnsupportedFeature("reserved material extras key"));}
        let mut extras=if m.options.user_data.is_empty(){String::from("{}")}else{
            crate::three_json_records::material_user_data_json(&m.options.user_data).map_err(|e|match e{
                crate::ThreeJsonError::TooLarge=>ExportError::TooLarge,_=>ExportError::InvalidMaterial,
            })?
        };
        if sheen{
            extras.pop();
            if extras.len()>1{extras.push(',');}
            extras.push_str(&format!("\"lutinrsPhysical\":{{\"sheen\":{},\"sheenColor\":{}}}}}",p.sheen,nums(&p.sheen_color.to_array())));
        }
        let physical_extra=if extras=="{}"{String::new()}else{format!(",\"extras\":{extras}")};
        let ext = if extensions.is_empty() {
            String::new()
        } else {
            format!(",\"extensions\":{{{}}}", extensions.join(","))
        };
        let mode = if m.transparent { "BLEND" } else if m.options.alpha_test>0.0 {"MASK"} else { "OPAQUE" };
        let alpha_cutoff=if mode=="MASK"{format!(",\"alphaCutoff\":{}",m.options.alpha_test)}else{String::new()};
        let c = m.color;
        let json=format!("{{\"name\":{},\"pbrMetallicRoughness\":{{\"baseColorFactor\":{},\"metallicFactor\":{},\"roughnessFactor\":{}{base_texture}{metal_rough_texture}}}{additional_textures},\"emissiveFactor\":{},\"alphaMode\":\"{mode}\"{alpha_cutoff},\"doubleSided\":{}{ext}{physical_extra}}}",quote(&m.name),nums(&[c.r,c.g,c.b,m.opacity]),m.metalness,m.roughness,nums(&emissive),(m.double_sided||m.options.side==crate::MaterialSide::Double));
        if let Some(&i) = self.material_ids.get(&json) {
            return Ok(i);
        }
        self.account_json(json.len())?;
        let i = self.materials.len();
        self.material_ids.insert(json.clone(), i);
        self.materials.push(json);
        Ok(i)
    }
    fn geometry(
        &mut self,
        g: &BufferGeometry,
        m: &MeshStandardMaterial,
    ) -> Result<(String, usize), ExportError> {
        g.validate()?;
        let count = g.positions.len();
        if m.maps.has_any()&&g.uvs.len()!=count{return Err(ExportError::InvalidAttribute);}
        if m.maps.standard_channels().any(|channel|channel!=0){return Err(ExportError::UnsupportedFeature("legacy mesh nonzero UV channel"));}
        let bounds = g
            .compute_bounding_box()
            .ok_or(ExportError::InvalidAttribute)?;
        let pos = self.floats(
            g.positions.iter().map(|v| v.to_array()),
            count,
            "VEC3",
            Some((bounds.min.to_array(), bounds.max.to_array())),
        )?;
        let mut attrs = format!("\"POSITION\":{pos}");
        if !g.normals.is_empty() {
            // glTF requires unit normals; reject unsupported custom values explicitly.
            if g.normals.iter().any(|n| (n.length() - 1.0).abs() > 0.001) {
                return Err(ExportError::InvalidAttribute);
            }
            let a = self.floats(g.normals.iter().map(|v| v.to_array()), count, "VEC3", None)?;
            attrs.push_str(&format!(",\"NORMAL\":{a}"));
        }
        if !g.uvs.is_empty() {
            // UVs are geometry's native coordinates. No image textures in this subset.
            let a = self.floats(g.uvs.iter().map(|v| [v.x, v.y]), count, "VEC2", None)?;
            attrs.push_str(&format!(",\"TEXCOORD_0\":{a}"));
        }
        if m.vertex_colors && !g.colors.is_empty() {
            if g.colors.iter().any(|c| !c.to_array().into_iter().all(unit)) {
                return Err(ExportError::InvalidAttribute);
            }
            let a = self.floats(g.colors.iter().map(|v| v.to_array()), count, "VEC3", None)?;
            attrs.push_str(&format!(",\"COLOR_0\":{a}"));
        }
        Ok((attrs, self.indices(&g.indices)?))
    }
    /// glTF native POINTS and LINES primitive modes, not thin triangles.
    fn linear_mesh(&mut self,name:&str,positions:&[crate::Vector3],indices:Option<&[u32]>,colors:&[crate::Color],alpha:&[f32],uvs:&[crate::Vector2],mat:&MeshStandardMaterial,mode:u32)->Result<usize,ExportError>{
        if positions.is_empty() || positions.iter().any(|p|!p.is_finite()) {return Err(ExportError::InvalidAttribute);}
        if let Some(indices)=indices{if indices.is_empty()||indices.iter().any(|&i|i as usize>=positions.len()){return Err(ExportError::InvalidAttribute);}}
        let mut lo=positions[0];let mut hi=lo;
        for p in positions{lo.x=lo.x.min(p.x);lo.y=lo.y.min(p.y);lo.z=lo.z.min(p.z);hi.x=hi.x.max(p.x);hi.y=hi.y.max(p.y);hi.z=hi.z.max(p.z);}
        let mut unsupported=mat.maps.clone();unsupported.map=None;
        if unsupported.has_any()||mat.maps.map.as_ref().is_some_and(|map|uvs.is_empty()||map.channel!=0){return Err(ExportError::UnsupportedFeature("line/point texture attributes"));}
        if !uvs.is_empty()&&(uvs.len()!=positions.len()||uvs.iter().any(|uv|!uv.is_finite())){return Err(ExportError::InvalidAttribute);}
        let mut material=mat.clone();
        match (&material.model,mode){
            (crate::MaterialModel::LineBasic{linewidth},1) if *linewidth==1.0 => {},
            (crate::MaterialModel::Points{size,..},0) if *size==1.0 => {},
            (crate::MaterialModel::Basic,_)=>{},
            _=>return Err(ExportError::UnsupportedFeature("nonstandard line/point material")),
        }
        material.model=crate::MaterialModel::Basic;
        let m=self.material(&material)?;
        let position=self.floats(positions.iter().map(|v|v.to_array()),positions.len(),"VEC3",Some((lo.to_array(),hi.to_array())))?;
        let mut attrs=format!("\"POSITION\":{position}");
        if material.vertex_colors&&(!colors.is_empty()||!alpha.is_empty()){
            if !colors.is_empty()&&colors.len()!=positions.len()||colors.iter().any(|c|!c.to_array().into_iter().all(unit))||
                !alpha.is_empty()&&alpha.len()!=positions.len()||alpha.iter().any(|v|!unit(*v)){return Err(ExportError::InvalidAttribute);}
            let col=if alpha.is_empty(){self.floats(colors.iter().map(|v|v.to_array()),positions.len(),"VEC3",None)?}
            else{self.floats(alpha.iter().enumerate().map(|(i,&a)|{let [r,g,b]=colors.get(i).copied().unwrap_or(Color::WHITE).to_array();[r,g,b,a]}),positions.len(),"VEC4",None)?};
            attrs.push_str(&format!(",\"COLOR_0\":{col}"));
        }
        if !uvs.is_empty(){let uv=self.floats(uvs.iter().map(|v|v.to_array()),positions.len(),"VEC2",None)?;attrs.push_str(&format!(",\"TEXCOORD_0\":{uv}"));}
        let index=if let Some(indices)=indices{format!(",\"indices\":{}",self.indices(indices)?)}else{String::new()};
        let i=self.meshes.len();
        let json=format!("{{\"name\":{},\"primitives\":[{{\"attributes\":{{{attrs}}}{index},\"material\":{m},\"mode\":{mode}}}]}}",quote(name));
        self.account_json(json.len())?;self.meshes.push(json);Ok(i)
    }
    fn mesh(
        &mut self,
        name: &str,
        geometry: &BufferGeometry,
        mat: &MeshStandardMaterial,
    ) -> Result<usize, ExportError> {
        if name.len() > 1024 * 1024 {
            return Err(ExportError::TooLarge);
        }
        let material = self.material(mat)?;
        let flat;
        let geometry = if mat.flat_shading {
            flat = geometry.to_flat_shaded()?;
            &flat
        } else {
            geometry
        };
        let (attrs, indices) = self.geometry(geometry, mat)?;
        let i = self.meshes.len();
        let json=format!("{{\"name\":{},\"primitives\":[{{\"attributes\":{{{attrs}}},\"indices\":{indices},\"material\":{material},\"mode\":4}}]}}",quote(name));
        self.account_json(json.len())?;
        self.meshes.push(json);
        Ok(i)
    }
    fn multi_mesh(&mut self,name:&str,mesh:&crate::MultiMesh)->Result<usize,ExportError>{
        if mesh.primitives.is_empty()||mesh.primitives.len()>4096||name.len()>1024*1024{return Err(ExportError::TooLarge);}
        let mut primitives=Vec::with_capacity(mesh.primitives.len());
        for primitive in &mesh.primitives{
            let mat=&primitive.material;let material=self.material(mat)?;
            let flat;let geometry=if mat.flat_shading{flat=primitive.geometry.to_flat_shaded()?;&flat}else{&primitive.geometry};
            let (attrs,indices)=self.geometry(geometry,mat)?;
            let json=format!("{{\"attributes\":{{{attrs}}},\"indices\":{indices},\"material\":{material},\"mode\":4}}");
            self.account_json(json.len())?;primitives.push(json);
        }
        // The primitive strings have already been budgeted.
        let i=self.meshes.len();let prefix=format!("{{\"name\":{},\"primitives\":[",quote(name));
        self.account_json(prefix.len()+primitives.len()+2)?;
        self.meshes.push(format!("{prefix}{}]}}",primitives.join(",")));Ok(i)
    }
    fn typed_mesh(&mut self,name:&str,mesh:&crate::TypedMesh)->Result<usize,ExportError>{
        self.typed_mesh_data(name,&mesh.geometry,&mesh.materials,&mesh.morph_weights,&mesh.morph_target_names)
    }
    fn typed_mesh_data(&mut self,name:&str,data:&crate::BufferGeometryData,materials:&[MeshStandardMaterial],morph_weights:&[f32],morph_target_names:&[String])->Result<usize,ExportError>{
        data.validate().map_err(|_|ExportError::InvalidAttribute)?;
        let target_count=data.morph_target_count();if morph_weights.len()!=target_count||morph_weights.iter().any(|w|!w.is_finite()){return Err(ExportError::InvalidAttribute);}
        let count=data.vertex_count().map_err(|_|ExportError::InvalidAttribute)?;
        if count==0||count>1_000_000{return Err(ExportError::TooLarge);}
        let mut attrs=Vec::<(String,usize)>::new();let mut seen=std::collections::BTreeSet::new();
        for (field,a) in &data.attributes{
            let semantic=match field.as_str(){
                "position"=>"POSITION".to_owned(),"normal"=>"NORMAL".to_owned(),"tangent"=>"TANGENT".to_owned(),
                "uv"=>"TEXCOORD_0".to_owned(),"uv1"=>"TEXCOORD_1".to_owned(),"uv2"=>"TEXCOORD_2".to_owned(),"uv3"=>"TEXCOORD_3".to_owned(),
                "color"=>"COLOR_0".to_owned(),name if name.starts_with('_')&&name.len()<=256=>name.to_owned(),
                _=>return Err(ExportError::UnsupportedFeature("typed mesh vertex attribute semantic")),
            };
            if !seen.insert(semantic.clone()){return Err(ExportError::InvalidAttribute);}
            let n=a.item_size();
            if (semantic=="POSITION"||semantic=="NORMAL")&&n!=3||semantic=="TANGENT"&&n!=4||semantic.starts_with("TEXCOORD_")&&n!=2||semantic=="COLOR_0"&&!matches!(n,3|4)||!(1..=4).contains(&n){return Err(ExportError::InvalidAttribute);}
            let mut flat=Vec::with_capacity(count*n);
            for row in 0..count{for c in 0..n{
                let v=a.get_component(row,c).map_err(|_|ExportError::InvalidAttribute)?;
                let q=v as f32;if !q.is_finite(){return Err(ExportError::InvalidAttribute);}flat.push(q);
            }}
            if semantic=="NORMAL"&&flat.chunks_exact(3).any(|v|((v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt()-1.0).abs()>0.001){return Err(ExportError::InvalidAttribute);}
            if semantic=="TANGENT"&&flat.chunks_exact(4).any(|v|((v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt()-1.0).abs()>0.001||v[3].abs()!=1.0){return Err(ExportError::InvalidAttribute);}
            if semantic=="COLOR_0"&&flat.iter().any(|&v|!unit(v)){return Err(ExportError::InvalidAttribute);}
            let bounds=if semantic=="POSITION"{
                let mut lo=[f32::INFINITY;3];let mut hi=[f32::NEG_INFINITY;3];for row in flat.chunks_exact(3){for i in 0..3{lo[i]=lo[i].min(row[i]);hi[i]=hi[i].max(row[i]);}}Some((lo,hi))
            }else{None};
            let accessor=match n{
                1=>self.floats(flat.into_iter().map(|v|[v]),count,"SCALAR",None)?,
                2=>self.floats(flat.as_chunks::<2>().0.iter().copied(),count,"VEC2",None)?,
                3=>self.floats(flat.as_chunks::<3>().0.iter().copied(),count,"VEC3",bounds)?,
                _=>self.floats(flat.as_chunks::<4>().0.iter().copied(),count,"VEC4",None)?,
            };attrs.push((semantic,accessor));
        }
        // glTF morph targets store FLOAT VEC3 deltas; native absolute
        // targets are converted against the original base components.
        let mut targets=vec![Vec::<String>::new();target_count];
        for(key,list)in &data.morph_attributes{
            let semantic=match key.as_str(){"position"=>"POSITION","normal"=>"NORMAL","tangent"=>"TANGENT",_=>return Err(ExportError::UnsupportedFeature("glTF custom morph semantic"))};
            let base=data.attributes.get(key).ok_or(ExportError::InvalidAttribute)?;
            for (i,target) in list.iter().enumerate(){
                let mut deltas=Vec::<[f32;3]>::with_capacity(count);
                let mut lo=[f32::INFINITY;3];let mut hi=[f32::NEG_INFINITY;3];
                for row in 0..count{
                    let mut value=[0.0;3];
                    for c in 0..3{
                        let x=target.get_component(row,c).map_err(|_|ExportError::InvalidAttribute)?;
                        let x=if data.morph_targets_relative{x}else{x-base.get_component(row,c).map_err(|_|ExportError::InvalidAttribute)?};
                        let x=x as f32;if !x.is_finite(){return Err(ExportError::InvalidAttribute);}
                        value[c]=x;lo[c]=lo[c].min(x);hi[c]=hi[c].max(x);
                    }
                    if semantic=="TANGENT" {
                        let w=target.get_component(row,3).map_err(|_|ExportError::InvalidAttribute)?;
                        if data.morph_targets_relative&&w!=0.0||!data.morph_targets_relative&&w!=base.get_component(row,3).map_err(|_|ExportError::InvalidAttribute)?{return Err(ExportError::UnsupportedFeature("morph tangent handedness change"));}
                    }
                    deltas.push(value);
                }
                let accessor=self.floats(deltas.into_iter(),count,"VEC3",if semantic=="POSITION"{Some((lo,hi))}else{None})?;
                targets[i].push(format!("{}:{accessor}",quote(semantic)));
            }
        }
        let targets_json=if target_count==0{String::new()}else{
            format!(",\"targets\":[{}]",targets.into_iter().map(|fields|format!("{{{}}}",fields.join(","))).collect::<Vec<_>>().join(","))
        };
        let index=data.index.clone().unwrap_or_else(||(0..count as u32).collect());
        let start=data.draw_range.start;let end=start+data.draw_range.count.unwrap_or(index.len()-start);
        if !start.is_multiple_of(3)||!end.is_multiple_of(3){return Err(ExportError::InvalidAttribute);}
        let all=[crate::GeometryGroup{start:0,count:index.len(),material_index:0}];let groups=if data.groups.is_empty(){&all[..]}else{&data.groups};
        let mut primitives=Vec::new();
        for group in groups{
            let lo=start.max(group.start);let hi=end.min(group.start+group.count);
            if hi<=lo{continue;}if !lo.is_multiple_of(3)||!hi.is_multiple_of(3){return Err(ExportError::InvalidAttribute);}
            let mat=materials.get(group.material_index).ok_or(ExportError::InvalidMaterial)?;
            if mat.flat_shading{return Err(ExportError::UnsupportedFeature("typed flat shading"));}
            for channel in mat.maps.standard_channels(){if !seen.contains(&format!("TEXCOORD_{channel}")){return Err(ExportError::InvalidAttribute);}}
            let material=self.material(mat)?;let indices=self.indices(&index[lo..hi])?;
            let attributes=attrs.iter().filter(|(field,_)|field!="COLOR_0"||mat.vertex_colors).map(|(name,index)|format!("{}:{index}",quote(name))).collect::<Vec<_>>().join(",");
            let json=format!("{{\"attributes\":{{{attributes}}},\"indices\":{indices},\"material\":{material},\"mode\":4{targets_json}}}");self.account_json(json.len())?;primitives.push(json);
        }
        if primitives.is_empty(){return Err(ExportError::InvalidAttribute);}
        let i=self.meshes.len();let prefix=format!("{{\"name\":{},\"primitives\":[",quote(name));let weights=if target_count==0{String::new()}else{
            if morph_target_names.len()!=target_count||morph_target_names.iter().any(|n|n.is_empty()||n.len()>4096)||morph_target_names.iter().collect::<std::collections::BTreeSet<_>>().len()!=target_count{return Err(ExportError::InvalidAttribute);}
            let names=morph_target_names.iter().map(|name|quote(name)).collect::<Vec<_>>().join(",");
            format!(",\"weights\":{},\"extras\":{{\"targetNames\":[{names}]}}",nums(morph_weights))
        };
        self.account_json(prefix.len()+primitives.len()+2+weights.len())?;self.meshes.push(format!("{prefix}{}]{weights}}}",primitives.join(",")));Ok(i)
    }
    fn reserve_node(&mut self, depth: usize) -> Result<usize, ExportError> {
        if depth > MAX_DEPTH || self.nodes.len() >= MAX_NODES {
            return Err(ExportError::TooLarge);
        }
        let i = self.nodes.len();
        self.nodes.push(String::new());
        Ok(i)
    }
    fn store_node(&mut self,i:usize,obj:&Object3D,extra:&str)->Result<(),ExportError>{
        if obj.name.len()>1024*1024||!obj.up.is_finite()||obj.pivot.is_some_and(|p|!p.is_finite()){return Err(ExportError::InvalidTransform);}
        let transform=if obj.matrix_auto_update {
            if !obj.position.is_finite()||!obj.rotation.is_finite()||!obj.scale.is_finite(){return Err(ExportError::InvalidTransform);}
            let rotation=Quaternion::from_euler(obj.rotation).to_array();
            if !rotation.into_iter().all(f32::is_finite){return Err(ExportError::InvalidTransform);}
            let translation=if obj.pivot.is_some(){obj.effective_position().map_err(|_|ExportError::InvalidTransform)?}else{obj.position};
            format!("\"translation\":{},\"rotation\":{},\"scale\":{}",nums(&translation.to_array()),nums(&rotation),nums(&obj.scale.to_array()))
        }else{
            let e=obj.matrix.elements;
            if e.iter().any(|v|!v.is_finite())||e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{return Err(ExportError::InvalidTransform);}
            format!("\"matrix\":{}",nums(&e))
        };
        let mut extra=extra.to_owned();
        if !obj.visible||obj.layers.mask!=1||obj.cast_shadow||obj.receive_shadow||obj.render_order!=0||obj.up!=crate::Vector3::Y||!obj.user_data.is_empty()||obj.pivot.is_some(){
            if obj.user_data.len()>128||obj.user_data.iter().any(|(k,v)|k.len()>4096||v.len()>4096){return Err(ExportError::TooLarge);}
            let data=obj.user_data.iter().map(|(k,v)|format!("{}:{}",quote(k),quote(v))).collect::<Vec<_>>().join(",");
            let pivot=obj.pivot.map_or_else(String::new,|p|format!(",\"pivot\":{}",nums(&p.to_array())));
            let meta=format!("\"lutinrsObject\":{{\"visible\":{},\"layers\":{},\"castShadow\":{},\"receiveShadow\":{},\"renderOrder\":{},\"up\":{}{pivot},\"userData\":{{{data}}}}}", obj.visible,obj.layers.mask,obj.cast_shadow,obj.receive_shadow,obj.render_order,nums(&obj.up.to_array()));
            // Standard glTF consumers can read the ordinary string map;
            // retain legacy namespaced userData for existing native readers.
            // Reserved keys remain only in the legacy map, never shadow the
            // actual native metadata objects.
            let mut members=meta;
            for(key,value)in &obj.user_data{
                if !matches!(key.as_str(),"lutinrsObject"|"lutinrsLight"){
                    members.push(',');members.push_str(&quote(key));members.push(':');members.push_str(&quote(value));
                }
            }
            if extra.contains(",\"extras\":{"){
                extra=extra.replacen(",\"extras\":{",&format!(",\"extras\":{{{members},"),1);
            }else{extra.push_str(&format!(",\"extras\":{{{members}}}"));}
        }
        let json=format!("{{\"name\":{},{transform}{extra}}}",quote(&obj.name));
        self.account_json(json.len())?;self.nodes[i]=json;Ok(())
    }
    fn light(&mut self, light: &Light) -> Result<(Object3D, String), ExportError> {
        light.validate_spot_projection().map_err(|_|ExportError::InvalidLight)?;
        if light.has_extended_spot()||light.shadow_camera.is_some(){return Err(ExportError::UnsupportedFeature("projected/IES spot or custom shadow camera in standard glTF"));}
        if !light.matrix_auto_update {
            return Err(ExportError::UnsupportedFeature("manual light matrix"));
        }
        let valid_color = |c: [f32; 3]| c.into_iter().all(unit);
        if !valid_color(light.color.to_array())
            || !valid_color(light.ground_color.to_array())
            || !light.intensity.is_finite() || light.intensity < 0.0
            || !light.target.is_finite()
            || !light.distance.is_finite() || light.distance < 0.0
            || !light.decay.is_finite() || light.decay < 0.0
            || !light.angle.is_finite()
            || !(0.0..=std::f32::consts::FRAC_PI_2).contains(&light.angle)
            || !(0.0..=1.0).contains(&light.penumbra)
        {
            return Err(ExportError::InvalidLight);
        }
        let kind = match light.kind {
            LightKind::Ambient => "ambient",
            LightKind::Hemisphere => "hemisphere",
            LightKind::Directional => "directional",
            LightKind::Point => "point",
            LightKind::Spot => "spot",
            LightKind::Environment => "environment",
            LightKind::RectArea => "rectArea",
            LightKind::Probe => "probe",
        };
        if light.kind==LightKind::RectArea&&(!light.area_size.is_finite()||light.area_size.x<=0.0||light.area_size.y<=0.0){return Err(ExportError::InvalidLight);}
        if light.kind==LightKind::Probe&&light.harmonics.is_none_or(|h|h.coefficients.iter().any(|v|!v.is_finite())){return Err(ExportError::InvalidLight);}
        let mut object = light.object.clone();
        if object.pivot.is_some(){object.position=object.effective_position().map_err(|_|ExportError::InvalidLight)?;object.pivot=None;}
        // Our local target-based orientation is represented by the glTF
        // convention that a punctual directional source points along -Z.
        if matches!(light.kind, LightKind::Directional | LightKind::Spot) {
            let d = (light.target - object.position).normalized();
            if d == crate::Vector3::ZERO {
                return Err(ExportError::InvalidLight);
            }
            object.rotation = Euler::new(d.y.atan2(-d.z), (-d.x).clamp(-1.0, 1.0).asin(), 0.0);
        }
        let mut extension = String::new();
        if matches!(light.kind, LightKind::Directional | LightKind::Point | LightKind::Spot) {
            let mut json = format!(
                "{{\"name\":{},\"type\":\"{kind}\",\"color\":{},\"intensity\":{}",
                quote(&light.name), nums(&light.color.to_array()), light.intensity
            );
            if light.distance > 0.0 && light.kind != LightKind::Directional {
                json.push_str(&format!(",\"range\":{}", light.distance));
            }
            if light.kind == LightKind::Spot {
                if light.angle <= 0.0 {
                    return Err(ExportError::InvalidLight);
                }
                json.push_str(&format!(",\"spot\":{{\"innerConeAngle\":{},\"outerConeAngle\":{}}}",
                    (light.angle * (1.0 - light.penumbra)).min(light.angle * (1.0 - 1.0e-6)), light.angle));
            }
            json.push('}');
            let index = self.lights.len();
            self.account_json(json.len())?;
            self.lights.push(json);
            extension = format!(",\"extensions\":{{\"KHR_lights_punctual\":{{\"light\":{index}}}}}");
        }
        // glTF has no ambient/hemisphere/environment light type. Preserve all
        // authored parameters in namespaced extras for our own round trip;
        // an external glTF renderer only consumes its standard punctual data.
        let r = light.rotation;
        let mut extra = format!(
            "{extension},\"extras\":{{\"lutinrsLight\":{{\"kind\":\"{kind}\",\"color\":{},\"intensity\":{},\"groundColor\":{},\"target\":{},\"distance\":{},\"decay\":{},\"angle\":{},\"penumbra\":{},\"castShadow\":{},\"rotation\":{}}}}}",
            nums(&light.color.to_array()), light.intensity,
            nums(&light.ground_color.to_array()), nums(&light.target.to_array()), light.distance,
            light.decay, light.angle, light.penumbra, light.cast_shadow, nums(&[r.x,r.y,r.z])
        );
        if light.kind==LightKind::RectArea||light.kind==LightKind::Probe{
            extra.truncate(extra.len()-2);
            if light.kind==LightKind::RectArea{extra.push_str(&format!(",\"areaSize\":{}",nums(&[light.area_size.x,light.area_size.y])));}
            if let Some(sh)=light.harmonics{let data:Vec<_>=sh.coefficients.into_iter().flat_map(|c|c.to_array()).collect();extra.push_str(&format!(",\"harmonics\":{}",nums(&data)));}
            extra.push_str("}}");
        }
        if light.shadow_parameters!=crate::ShadowParameters::default(){
            let p=light.shadow_parameters;extra.truncate(extra.len()-2);
            extra.push_str(&format!(",\"shadowParameters\":{{\"intensity\":{},\"bias\":{},\"normalBias\":{},\"radius\":{},\"mapSize\":[{},{}],\"blurSamples\":{},\"mapType\":{},\"autoUpdate\":{},\"needsUpdate\":{}}}}}}}",p.intensity,p.bias,p.normal_bias,p.radius,p.map_size[0],p.map_size[1],p.blur_samples,p.map_type.three_id(),p.auto_update,p.needs_update));
        }
        Ok((object, extra))
    }
    fn camera(&mut self, camera: &CameraNode) -> Result<usize, ExportError> {
        let json = match camera {
            CameraNode::Perspective(c) => {
                if c.view.is_some() || c.film_offset != 0.0 {
                    return Err(ExportError::UnsupportedFeature("off-axis glTF camera"));
                }
                let mut checked = c.clone();
                checked.update_projection_matrix().map_err(|_| ExportError::InvalidCamera)?;
                format!("{{\"name\":{},\"type\":\"perspective\",\"perspective\":{{\"yfov\":{},\"aspectRatio\":{},\"znear\":{},\"zfar\":{}}}}}",
                    quote(&c.name), c.effective_fov().to_radians(), c.aspect, c.near, c.far)
            }
            CameraNode::Orthographic(c) => {
                if c.view.is_some() || (c.left+c.right).abs()>1e-6 || (c.top+c.bottom).abs()>1e-6 {
                    return Err(ExportError::UnsupportedFeature("off-axis glTF camera"));
                }
                let mut checked = c.clone();
                checked.update_projection_matrix().map_err(|_| ExportError::InvalidCamera)?;
                format!("{{\"name\":{},\"type\":\"orthographic\",\"orthographic\":{{\"xmag\":{},\"ymag\":{},\"znear\":{},\"zfar\":{}}}}}",
                    quote(&c.name),(c.right-c.left)/(2.0*c.zoom),(c.top-c.bottom)/(2.0*c.zoom),c.near,c.far)
            }
        };
        let index=self.cameras.len();
        self.account_json(json.len())?;
        self.cameras.push(json);
        Ok(index)
    }
    /// Optional compact r188-compatible GLB instance record. Fall back to
    /// ordinary shared-mesh children whenever native instance metadata or a
    /// manual non-TRS matrix cannot be represented without loss.
    fn compact_instances(&mut self,m:&crate::InstancedMesh)->Result<Option<String>,ExportError>{
        if !self.gpu_instances||m.instances.is_empty(){return Ok(None);}
        if m.instances.len()>100_000{return Err(ExportError::TooLarge);}
        let mut translations=Vec::with_capacity(m.instances.len());let mut rotations=Vec::with_capacity(m.instances.len());let mut scales=Vec::with_capacity(m.instances.len());
        for (i,o) in m.instances.iter().enumerate(){
            if m.get_color_at(i).map_err(|_|ExportError::InvalidMaterial)?!=Color::WHITE||!o.name.is_empty()||!o.visible||
                o.render_order!=0||o.up!=crate::Vector3::Y||!o.user_data.is_empty()||o.cast_shadow&&!m.cast_shadow||o.receive_shadow&&!m.receive_shadow{return Ok(None);}
            let (p,q,scale)=if o.matrix_auto_update{
                (if o.pivot.is_some(){o.effective_position().map_err(|_|ExportError::InvalidTransform)?}else{o.position},Quaternion::from_euler(o.rotation),o.scale)
            }else{
                let matrix=o.local_matrix().map_err(|_|ExportError::InvalidTransform)?;
                let Ok((p,q,s))=matrix.decompose()else{return Ok(None);};
                let reconstructed=crate::Matrix4::from_trs(p,q,s);
                let e=matrix.elements;
                if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0||
                    e.iter().zip(reconstructed.elements).any(|(&a,b)|(a-b).abs()>1e-6*a.abs().max(b.abs()).max(1.0)){return Ok(None);}
                (p,q,s)
            };
            if !p.is_finite()||!scale.is_finite()||q.to_array().iter().any(|v|!v.is_finite()){return Err(ExportError::InvalidTransform);}
            translations.push(p.to_array());rotations.push(q.to_array());scales.push(scale.to_array());
        }
        let mesh=self.mesh(&m.name,&m.geometry,&m.material)?;let count=translations.len();
        let t=self.floats(translations.into_iter(),count,"VEC3",None)?;
        let r=self.floats(rotations.into_iter(),count,"VEC4",None)?;
        let s=self.floats(scales.into_iter(),count,"VEC3",None)?;
        self.gpu_instances_used=true;
        Ok(Some(format!(",\"mesh\":{mesh},\"extensions\":{{\"EXT_mesh_gpu_instancing\":{{\"attributes\":{{\"TRANSLATION\":{t},\"ROTATION\":{r},\"SCALE\":{s}}}}}}}")))
    }
    /// Compact typed instancing on one glTF mesh. No expansion or attribute
    /// clone; standard extension carries TRS only, not per-instance authoring
    /// metadata, colors, visibility or morph weights.
    fn typed_instanced_node(&mut self,m:&crate::TypedInstancedMesh)->Result<usize,ExportError>{
        let index=self.reserve_node(0)?;
        let extra=self.compact_typed_instances(m)?.ok_or(ExportError::UnsupportedFeature("typed compact instance pose/metadata"))?;
        self.store_node(index,&m.object,&extra)?;Ok(index)
    }
    fn compact_typed_instances(&mut self,m:&crate::TypedInstancedMesh)->Result<Option<String>,ExportError>{
        let count=m.instances.len();
        if count==0{return Ok(None);}if count>100_000||m.materials.is_empty()||m.materials.len()>4096{return Err(ExportError::TooLarge);}
        if !m.geometry.morph_attributes.is_empty()||!m.morph_weights.is_empty()||!m.instance_colors.is_empty(){
            return Ok(None);
        }
        let mut translations=Vec::with_capacity(count);let mut rotations=Vec::with_capacity(count);let mut scales=Vec::with_capacity(count);
        for o in &m.instances{
            if !o.name.is_empty()||!o.visible||o.render_order!=0||o.up!=crate::Vector3::Y||!o.user_data.is_empty()||
                (o.layers!=crate::Layers::default()&&o.layers!=m.layers)||o.cast_shadow&&!m.cast_shadow||o.receive_shadow&&!m.receive_shadow{
                return Ok(None);
            }
            let matrix=o.local_matrix().map_err(|_|ExportError::InvalidTransform)?;
            let (p,q,scale)=if o.matrix_auto_update{
                (if o.pivot.is_some(){o.effective_position().map_err(|_|ExportError::InvalidTransform)?}else{o.position},Quaternion::from_euler(o.rotation),o.scale)
            }else{
                let Ok((p,q,scale))=matrix.decompose()else{return Ok(None);};
                let reconstructed=crate::Matrix4::from_trs(p,q,scale);let e=matrix.elements;
                if e[3]!=0.0||e[7]!=0.0||e[11]!=0.0||e[15]!=1.0||
                    e.iter().zip(reconstructed.elements).any(|(&a,b)|(a-b).abs()>1e-6*a.abs().max(b.abs()).max(1.0)){
                    return Ok(None);
                }(p,q,scale)
            };
            if !p.is_finite()||!scale.is_finite()||q.to_array().iter().any(|v|!v.is_finite()){return Err(ExportError::InvalidTransform);}
            translations.push(p.to_array());rotations.push(q.to_array());scales.push(scale.to_array());
        }
        let mesh=self.typed_mesh_data(&m.name,&m.geometry,&m.materials,&[],&[])?;
        let t=self.floats(translations.into_iter(),count,"VEC3",None)?;
        let r=self.floats(rotations.into_iter(),count,"VEC4",None)?;
        let s=self.floats(scales.into_iter(),count,"VEC3",None)?;
        self.gpu_instances_used=true;
        let extra=format!(",\"mesh\":{mesh},\"extensions\":{{\"EXT_mesh_gpu_instancing\":{{\"attributes\":{{\"TRANSLATION\":{t},\"ROTATION\":{r},\"SCALE\":{s}}}}}}}");
        Ok(Some(extra))
    }
    /// Ordinary node expansion (when compact EXT is disabled or cannot
    /// represent authored per-instance state), with one mesh per shared
    /// material tint. Node-level morph weights avoid duplicating geometry
    /// for different poses. No TypedMesh or Group attribute clones.
    fn typed_instance_children(&mut self,m:&crate::TypedInstancedMesh,depth:usize)->Result<String,ExportError>{
        if m.instances.len()>100_000||m.materials.is_empty()||m.materials.len()>4096{return Err(ExportError::TooLarge);}
        if m.instances.is_empty(){return Ok(String::new());}
        let targets=m.geometry.morph_target_count();let base_weights=vec![0.0;targets];
        let mut meshes=std::collections::BTreeMap::<[u32;3],usize>::new();let mut children=Vec::with_capacity(m.instances.len());
        for(id,instance)in m.instances.iter().enumerate(){
            let tint=m.get_color_at(id).map_err(|_|ExportError::InvalidMaterial)?;let key=tint.to_array().map(f32::to_bits);
            let mesh=if let Some(&mesh)=meshes.get(&key){mesh}else{
                let mut materials=m.materials.clone();
                for mat in &mut materials{mat.color=Color::linear(mat.color.r*tint.r,mat.color.g*tint.g,mat.color.b*tint.b);}
                let mesh=self.typed_mesh_data(&m.name,&m.geometry,&materials,&base_weights,&m.morph_target_names)?;
                meshes.insert(key,mesh);mesh
            };
            let mut child=instance.clone();child.layers=m.layers;child.cast_shadow|=m.cast_shadow;child.receive_shadow|=m.receive_shadow;
            let weights=m.get_morph_at(id).map_err(|_|ExportError::InvalidAttribute)?;
            let mut extra=format!(",\"mesh\":{mesh}");
            if !weights.is_empty(){extra.push_str(&format!(",\"weights\":{}",nums(&weights)));}
            let index=self.reserve_node(depth+1)?;
            self.store_node(index,&child,&extra)?;children.push(index);
        }
        Ok(format!(",\"children\":{}",ids(&children)))
    }
    fn node(&mut self, n: &Node, depth: usize) -> Result<usize, ExportError> {
        let i = self.reserve_node(depth)?;
        if let Node::Light(light) = n {
            let (object, extra) = self.light(light)?;
            self.store_node(i, &object, &extra)?;
            return Ok(i);
        }
        let extra = match n {
            Node::Light(_) => unreachable!("handled above"),
            Node::Camera(camera) => format!(",\"camera\":{}", self.camera(camera)?),
            Node::Mesh(m) => format!(
                ",\"mesh\":{}",
                self.mesh(&m.name, &m.geometry, &m.material)?
            ),
            Node::Group(g) => {
                let children = g
                    .children
                    .iter()
                    .map(|child| self.node(child, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                if children.is_empty() {
                    String::new()
                } else {
                    format!(",\"children\":{}", ids(&children))
                }
            }
            Node::Additional(a) => match a.as_ref() {
                crate::AdditionalObject::TypedInstanced(m)=>{
                    let compact=if self.gpu_instances{self.compact_typed_instances(m)?}else{None};
                    if let Some(extra)=compact{extra}else{self.typed_instance_children(m,depth)?}
                },
                crate::AdditionalObject::TypedMesh(m)=>format!(",\"mesh\":{}",self.typed_mesh(&m.name,m)?),
                crate::AdditionalObject::MultiMesh(m)=>format!(",\"mesh\":{}",self.multi_mesh(&m.name,m)?),
                crate::AdditionalObject::Batched(batch) => {
                    let mut shared=HashMap::<usize,(String,usize)>::new();
                    let mut meshes=HashMap::<(usize,[u32;3]),usize>::new();
                    let mut children=Vec::new();
                    for instance in batch.instances.iter().flatten() {
                        if !instance.color.is_finite(){return Err(ExportError::InvalidMaterial);}
                        let geometry_id=instance.geometry_id;let key=(geometry_id,instance.color.to_array().map(f32::to_bits));
                        let mesh=if let Some(&mesh)=meshes.get(&key){mesh}else{
                            if !shared.contains_key(&geometry_id){
                                let g=batch.geometries.get(geometry_id).and_then(Option::as_ref).ok_or(ExportError::InvalidAttribute)?;
                                let flat;let g=if batch.material.flat_shading{flat=g.to_flat_shaded()?;&flat}else{g};
                                shared.insert(geometry_id,self.geometry(g,&batch.material)?);
                            }
                            let(attrs,indices)=shared.get(&geometry_id).ok_or(ExportError::InvalidAttribute)?;
                            let mut material=batch.material.clone();material.color=Color::linear(material.color.r*instance.color.r,material.color.g*instance.color.g,material.color.b*instance.color.b);
                            let material=self.material(&material)?;let mesh=self.meshes.len();
                            let json=format!("{{\"name\":{},\"primitives\":[{{\"attributes\":{{{attrs}}},\"indices\":{indices},\"material\":{material},\"mode\":4}}]}}",quote(&batch.name));
                            self.account_json(json.len())?;self.meshes.push(json);meshes.insert(key,mesh);mesh
                        };
                        let child=self.reserve_node(depth+1)?;
                        let mut o=instance.object.clone();o.layers=batch.layers;o.cast_shadow=batch.cast_shadow||o.cast_shadow;o.receive_shadow=batch.receive_shadow||o.receive_shadow;
                        self.store_node(child,&o,&format!(",\"mesh\":{mesh}"))?;
                        children.push(child);
                    }
                    if children.is_empty(){String::new()}else{format!(",\"children\":{}",ids(&children))}
                }
                crate::AdditionalObject::Clipping(group) if !group.enabled || group.clipping_planes.is_empty() => {
                    let children=group.children.iter().map(|child|self.node(child,depth+1)).collect::<Result<Vec<_>,_>>()?;
                    if children.is_empty(){String::new()}else{format!(",\"children\":{}",ids(&children))}
                }
                crate::AdditionalObject::Clipping(_) => return Err(ExportError::UnsupportedFeature("clipping group")),
                crate::AdditionalObject::Lod(_) => return Err(ExportError::UnsupportedFeature("LOD scene semantics")),
                crate::AdditionalObject::Sprite(_) => return Err(ExportError::UnsupportedFeature("sprite billboard")),
                crate::AdditionalObject::Line(l) | crate::AdditionalObject::LineLoop(l) | crate::AdditionalObject::LineSegments(l) => {
                    l.geometry.validate().map_err(|_|ExportError::InvalidAttribute)?;
                    l.validate_colors().map_err(|_|ExportError::InvalidAttribute)?;l.validate_uvs().map_err(|_|ExportError::InvalidAttribute)?;
                    format!(",\"mesh\":{}",self.linear_mesh(&l.name,&l.geometry.positions,Some(&l.geometry.indices),&l.colors,&l.vertex_alpha,&l.uvs,&l.material,1)?)
                }
                crate::AdditionalObject::Points(p) => {
                    p.geometry.validate().map_err(|_|ExportError::InvalidAttribute)?;
                    p.validate_vertex_alpha().map_err(|_|ExportError::InvalidAttribute)?;p.validate_uvs().map_err(|_|ExportError::InvalidAttribute)?;
                    format!(",\"mesh\":{}",self.linear_mesh(&p.name,&p.geometry.positions,None,&p.geometry.colors,&p.vertex_alpha,&p.uvs,&p.material,0)?)
                }
            },
            Node::Instanced(m) => {
                if let Some(extra)=self.compact_instances(m)?{extra}
                else if m.instances.is_empty() {
                    String::new()
                } else {
                    if m.instances.len() > MAX_NODES - self.nodes.len() {
                        return Err(ExportError::TooLarge);
                    }
                    if m.name.len() > 1024 * 1024 { return Err(ExportError::TooLarge); }
                    // Accessors are shared across every instance color; only the
                    // material and mesh descriptor differ.
                    let flat;
                    let geometry = if m.material.flat_shading {
                        flat = m.geometry.to_flat_shaded()?;
                        &flat
                    } else { &m.geometry };
                    let (attrs, indices) = self.geometry(geometry, &m.material)?;
                    let mut colors = std::collections::BTreeMap::<[u32;3],usize>::new();
                    let mut children = Vec::with_capacity(m.instances.len());
                    for (instance, transform) in m.instances.iter().enumerate() {
                        let factor = m.get_color_at(instance).map_err(|_|ExportError::InvalidMaterial)?;
                        let key = factor.to_array().map(f32::to_bits);
                        let mesh = if let Some(&mesh) = colors.get(&key) { mesh } else {
                            let mut mat = m.material.clone();
                            mat.color = Color::linear(mat.color.r*factor.r,mat.color.g*factor.g,mat.color.b*factor.b);
                            let material = self.material(&mat)?;
                            let mesh = self.meshes.len();
                            let json=format!("{{\"name\":{},\"primitives\":[{{\"attributes\":{{{attrs}}},\"indices\":{indices},\"material\":{material},\"mode\":4}}]}}", quote(&m.name));
                            self.account_json(json.len())?;
                            self.meshes.push(json);
                            colors.insert(key,mesh);
                            mesh
                        };
                        let child = self.reserve_node(depth + 1)?;
                        let mut object=transform.clone();object.layers=m.layers;object.cast_shadow=m.cast_shadow||object.cast_shadow;object.receive_shadow=m.receive_shadow||object.receive_shadow;
                        self.store_node(child, &object, &format!(",\"mesh\":{mesh}"))?;
                        children.push(child);
                    }
                    format!(",\"children\":{}", ids(&children))
                }
            }
        };
        self.store_node(i, n.object(), &extra)?;
        Ok(i)
    }
}
/// Export a static scene as GLB 2.0 bytes. No file system or external URI access.
/// Indexed triangles, points/lines, authored hierarchy, cameras/lights and embedded
/// PNG standard material map resources are retained.
/// Vertex colors are included when the mesh material enables them. Unsupported
/// custom normals and non-finite inputs produce errors rather than invalid JSON.
/// Maximum encoded buffer/document size is 256 MiB.
pub fn export_glb(scene: &Scene) -> Result<Vec<u8>, ExportError> {export_glb_with_options(scene,GltfContainerOptions::default())}
/// Opt-in compact instance extension; ordinary export remains the default
/// and ineligible colored/metadata/sheared instances retain normal children.
pub fn export_glb_with_gpu_instances(scene:&Scene)->Result<Vec<u8>,ExportError>{export_glb_with_options(scene,GltfContainerOptions{gpu_instances:true,..Default::default()})}
pub fn export_glb_with_options(scene:&Scene,options:GltfContainerOptions)->Result<Vec<u8>,ExportError>{
    export_glb_internal(scene,options,false)
}
/// Explicit opt-in to the pinned r188 diffuse-roughness and bump extension
/// conventions, not a claim these extensions are ratified glTF standards.
pub fn export_glb_with_r188_material_extensions(scene:&Scene,options:GltfContainerOptions)->Result<Vec<u8>,ExportError>{
    export_glb_internal(scene,options,true)
}
/// Export the typed static batch directly through EXT_mesh_gpu_instancing.
/// Unsupported instance-specific attributes reject instead of expanding;
/// callers wanting a fully expanded value scene use TypedInstancedMesh::to_group.
pub fn export_typed_instanced_glb(mesh:&crate::TypedInstancedMesh,mut options:GltfContainerOptions)->Result<Vec<u8>,ExportError>{
    options.gpu_instances=true;
    export_glb_roots(&Scene::new(),options,false,Some(mesh))
}
fn export_glb_internal(scene:&Scene,options:GltfContainerOptions,r188_material_extensions:bool)->Result<Vec<u8>,ExportError>{
    export_glb_roots(scene,options,r188_material_extensions,None)
}
fn export_glb_roots(scene:&Scene,options:GltfContainerOptions,r188_material_extensions:bool,typed_batch:Option<&crate::TypedInstancedMesh>)->Result<Vec<u8>,ExportError>{
    export_glb_scene_roots(&[GltfSceneInput{scene,name:None}],Some(0),options,r188_material_extensions,typed_batch)
}

/// A named owned-value scene reference for a multi-scene glTF document.
/// The borrowed name is independent of object/node names.
#[derive(Clone,Copy,Debug)]
pub struct GltfSceneInput<'a>{
    pub scene:&'a Scene,
    pub name:Option<&'a str>,
}

/// Static multi-scene GLB export with a single shared writer for all resource
/// tables and independent root lists. None omits the default-scene property;
/// Some(index) selects a valid scene by authored order. Unlike JavaScript
/// Object3D identity, independently owned Rust nodes are not shared across
/// scenes. The existing single-scene entry retains its default index zero.
pub fn export_glb_scenes(scenes:&[GltfSceneInput<'_>],default_scene:Option<usize>,options:GltfContainerOptions)->Result<Vec<u8>,ExportError>{
    export_glb_scene_roots(scenes,default_scene,options,false,None)
}
fn export_glb_scene_roots(scenes:&[GltfSceneInput<'_>],default_scene:Option<usize>,options:GltfContainerOptions,r188_material_extensions:bool,typed_batch:Option<&crate::TypedInstancedMesh>)->Result<Vec<u8>,ExportError>{
    export_glb_scene_roots_prepared(scenes,default_scene,options,r188_material_extensions,typed_batch,|scene|Ok(std::borrow::Cow::Borrowed(scene)))
}

/// Internal class-level scene preparation is evaluated exactly once per
/// scene; any owned temporary is dropped after its root records are written.
/// The current preparer only edits object transforms/visibility and retains
/// original texture Arcs (the shared writer caches those original identities).
pub(crate) fn export_glb_scenes_prepared<'a,E:From<ExportError>>(
    scenes:&[GltfSceneInput<'a>],default_scene:Option<usize>,options:GltfContainerOptions,
    prepare:impl FnMut(&'a Scene)->Result<std::borrow::Cow<'a,Scene>,E>,
)->Result<Vec<u8>,E>{
    export_glb_scene_roots_prepared(scenes,default_scene,options,false,None,prepare)
}
fn export_glb_scene_roots_prepared<'a,E:From<ExportError>>(
    scenes:&[GltfSceneInput<'a>],default_scene:Option<usize>,options:GltfContainerOptions,
    r188_material_extensions:bool,typed_batch:Option<&crate::TypedInstancedMesh>,
    mut prepare:impl FnMut(&'a Scene)->Result<std::borrow::Cow<'a,Scene>,E>,
)->Result<Vec<u8>,E>{
    if matches!(options.texture_encoding,GltfTextureEncoding::OpaqueSrgbJpeg(o) if !(1..=100).contains(&o.quality)){return Err(ExportError::InvalidAttribute.into());}
    if scenes.is_empty()||scenes.len()>1024||default_scene.is_some_and(|i|i>=scenes.len())||typed_batch.is_some()&&scenes.len()!=1{return Err(ExportError::InvalidAttribute.into());}
    if scenes.iter().filter_map(|s|s.name).any(|n|n.len()>4096){return Err(ExportError::InvalidAttribute.into());}
    let mut w = Writer{gpu_instances:options.gpu_instances,texture_encoding:options.texture_encoding,r188_material_extensions,..Default::default()};
    let mut json=String::from("{\"asset\":{\"version\":\"2.0\",\"generator\":\"lutinrs-three\"}");
    if let Some(index)=default_scene{json.push_str(&format!(",\"scene\":{index}"));}
    json.push_str(",\"scenes\":[");
    for (i,input) in scenes.iter().enumerate(){
    if i!=0{json.push(',');}
    let prepared=prepare(input.scene)?;
    let scene=prepared.as_ref();
    if scene.ambient_occlusion.is_some(){return Err(ExportError::UnsupportedFeature("studio ambient occlusion").into());}
    if scene.environment.is_some()||scene.background_texture.is_some()||scene.override_material.is_some(){return Err(ExportError::UnsupportedFeature("scene texture/override material").into());}
    if !scene.background_intensity.is_finite()||scene.background_intensity<0.0||!scene.environment_intensity.is_finite()||scene.environment_intensity<0.0||!scene.background_blurriness.is_finite()||!(0.0..=1.0).contains(&scene.background_blurriness)||!scene.background_rotation.is_finite()||!scene.environment_rotation.is_finite(){return Err(ExportError::InvalidTransform.into());}
    let mut roots = scene
        .children
        .iter()
        .map(|n| w.node(n, 0))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(m)=typed_batch{roots.push(w.typed_instanced_node(m)?);}
    json.push('{');
    if !roots.is_empty() {
        json.push_str(&format!("\"nodes\":{}", ids(&roots)));
    }
    let mut extras=Vec::new();
    if let Some(c)=scene.background{
        if !c.is_finite(){return Err(ExportError::InvalidAttribute.into());}
        extras.push(format!("\"background\":{}",nums(&c.to_array())));
    }
    if let Some(fog)=scene.fog {
        fog.factor(0.0).map_err(|_|ExportError::InvalidAttribute)?;
        let value=match fog{
            crate::FogMode::Linear(f)=>format!("{{\"kind\":\"linear\",\"color\":{},\"near\":{},\"far\":{}}}",nums(&f.color.to_array()),f.near,f.far),
            crate::FogMode::Exponential(f)=>format!("{{\"kind\":\"exponential\",\"color\":{},\"density\":{}}}",nums(&f.color.to_array()),f.density),
        };extras.push(format!("\"fog\":{value}"));
    }
    if scene.background_intensity!=1.0{extras.push(format!("\"backgroundIntensity\":{}",scene.background_intensity));}
    if scene.environment_intensity!=1.0{extras.push(format!("\"environmentIntensity\":{}",scene.environment_intensity));}
    if scene.background_blurriness!=0.0{extras.push(format!("\"backgroundBlurriness\":{}",scene.background_blurriness));}
    // Euler order is significant. Until serialized directly, reject different
    // rotation metadata rather than discarding it in this static GLB dialect.
    if scene.background_rotation!=Euler::default()||scene.environment_rotation!=Euler::default(){return Err(ExportError::UnsupportedFeature("scene environment/background rotation").into());}
    if !extras.is_empty(){
        if !roots.is_empty(){json.push(',');}
        json.push_str(&format!("\"extras\":{{\"lutinrsScene\":{{{}}}}}",extras.join(",")));
    }
    if let Some(name)=input.name{
        if !roots.is_empty()||!extras.is_empty(){json.push(',');}
        json.push_str(&format!("\"name\":{}",quote(name)));
    }
    json.push('}');
    }
    json.push(']');
    // Empty optional top-level arrays are not valid glTF, so omit them.
    for (key, array) in [
        ("nodes", &w.nodes),
        ("meshes", &w.meshes),
        ("cameras", &w.cameras),
        ("bufferViews", &w.views),
        ("accessors", &w.accessors),
        ("images", &w.images), ("textures", &w.textures), ("samplers", &w.samplers),
    ] {
        if !array.is_empty() {
            json.push_str(&format!(",\"{key}\":[{}]", array.join(",")));
        }
    }
    if !w.materials.is_empty() {
        json.push_str(&format!(",\"materials\":[{}]", w.materials.join(",")));
    }
    if !w.bin.is_empty() {
        json.push_str(&format!(
            ",\"buffers\":[{{\"byteLength\":{}}}]",
            w.bin.len()
        ));
    }
    let mut extensions = Vec::new();
    if w.emissive_strength {
        extensions.push("\"KHR_materials_emissive_strength\"");
    }
    if w.clearcoat {
        extensions.push("\"KHR_materials_clearcoat\"");
    }
    if w.unlit { extensions.push("\"KHR_materials_unlit\""); }
    if w.texture_transform{extensions.push("\"KHR_texture_transform\"");}
    if w.gpu_instances_used{extensions.push("\"EXT_mesh_gpu_instancing\"");json.push_str(",\"extensionsRequired\":[\"EXT_mesh_gpu_instancing\"]");}
    let physical_names:Vec<String>=w.physical_extensions.iter().map(|n|quote(n)).collect();extensions.extend(physical_names.iter().map(String::as_str));
    if !w.lights.is_empty() {
        extensions.push("\"KHR_lights_punctual\"");
        json.push_str(&format!(",\"extensions\":{{\"KHR_lights_punctual\":{{\"lights\":[{}]}}}}", w.lights.join(",")));
    }
    if !extensions.is_empty() {
        json.push_str(&format!(",\"extensionsUsed\":[{}]", extensions.join(",")));
    }
    json.push('}');
    let mut j = json.into_bytes();
    while !j.len().is_multiple_of(4) {
        j.push(b' ');
    }
    let bin_chunk = if w.bin.is_empty() { 0 } else { 8 + w.bin.len() };
    let total = 20usize
        .checked_add(j.len())
        .and_then(|n| n.checked_add(bin_chunk))
        .ok_or(ExportError::TooLarge)?;
    if total > MAX_BYTES || total > u32::MAX as usize {
        return Err(ExportError::TooLarge.into());
    }
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((j.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(j);
    if !w.bin.is_empty() {
        out.extend((w.bin.len() as u32).to_le_bytes());
        out.extend([b'B', b'I', b'N', 0]);
        out.extend(w.bin);
    }
    Ok(out)
}

/// JSON glTF plus explicit raw BIN bytes. URI is a caller-chosen local opaque
/// filename, not a path resolved or written by this crate.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct GltfDocument{pub json:String,pub bin:Vec<u8>}
pub fn export_gltf_json(scene:&Scene,uri:&str)->Result<GltfDocument,ExportError>{export_gltf_json_with_options(scene,uri,GltfContainerOptions::default())}
pub fn export_gltf_json_with_gpu_instances(scene:&Scene,uri:&str)->Result<GltfDocument,ExportError>{export_gltf_json_with_options(scene,uri,GltfContainerOptions{gpu_instances:true,..Default::default()})}
pub fn export_gltf_json_with_options(scene:&Scene,uri:&str,options:GltfContainerOptions)->Result<GltfDocument,ExportError>{
    export_gltf_json_internal(scene,uri,options,false)
}
/// JSON counterpart of export_glb_scenes, with a caller-supplied opaque BIN URI.
pub fn export_gltf_json_scenes(scenes:&[GltfSceneInput<'_>],default_scene:Option<usize>,uri:&str,options:GltfContainerOptions)->Result<GltfDocument,ExportError>{
    validate_buffer_uri(uri)?;
    glb_to_gltf_document(export_glb_scenes(scenes,default_scene,options)?,uri)
}
pub(crate) fn export_gltf_json_scenes_prepared<'a,E:From<ExportError>>(
    scenes:&[GltfSceneInput<'a>],default_scene:Option<usize>,uri:&str,options:GltfContainerOptions,
    prepare:impl FnMut(&'a Scene)->Result<std::borrow::Cow<'a,Scene>,E>,
)->Result<GltfDocument,E>{
    validate_buffer_uri(uri)?;
    let bytes=export_glb_scenes_prepared(scenes,default_scene,options,prepare)?;
    glb_to_gltf_document(bytes,uri).map_err(Into::into)
}
pub fn export_gltf_json_with_r188_material_extensions(scene:&Scene,uri:&str,options:GltfContainerOptions)->Result<GltfDocument,ExportError>{
    export_gltf_json_internal(scene,uri,options,true)
}
pub fn export_typed_instanced_gltf_json(mesh:&crate::TypedInstancedMesh,uri:&str,options:GltfContainerOptions)->Result<GltfDocument,ExportError>{
    validate_buffer_uri(uri)?;
    glb_to_gltf_document(export_typed_instanced_glb(mesh,options)?,uri)
}
fn validate_buffer_uri(uri:&str)->Result<(),ExportError>{
    if uri.is_empty()||uri.len()>4096||uri.chars().any(|c|c.is_control())||uri.contains("://")||uri.starts_with("data:"){return Err(ExportError::InvalidAttribute);}Ok(())
}
fn export_gltf_json_internal(scene:&Scene,uri:&str,options:GltfContainerOptions,r188_material_extensions:bool)->Result<GltfDocument,ExportError>{
    validate_buffer_uri(uri)?;
    glb_to_gltf_document(export_glb_internal(scene,options,r188_material_extensions)?,uri)
}
fn glb_to_gltf_document(bytes:Vec<u8>,uri:&str)->Result<GltfDocument,ExportError>{
    let n=u32::from_le_bytes(bytes[12..16].try_into().map_err(|_|ExportError::InvalidAttribute)?)as usize;
    let json_end=20+n;let text=std::str::from_utf8(&bytes[20..json_end]).map_err(|_|ExportError::InvalidAttribute)?.trim_end();
    let bin=if json_end==bytes.len(){Vec::new()}else{bytes[json_end+8..].to_vec()};
    let json=if bin.is_empty(){text.to_owned()}else{text.replacen("\"buffers\":[{\"byteLength\":",&format!("\"buffers\":[{{\"uri\":{},\"byteLength\":",quote(uri)),1)};
    Ok(GltfDocument{json,bin})
}
