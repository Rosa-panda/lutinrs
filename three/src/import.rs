//! Bounded GLB 2.0 reader for static meshes, lines/points, cameras/lights and embedded PNG PBR maps.
use crate::{
    json::{self, Json},
    BufferGeometry, Color, Euler, GeometryError, Group, Light, LightKind, Mesh, MeshStandardMaterial, Node, Object3D, OrthographicCamera, PerspectiveCamera,
    Quaternion, Scene, Vector2, Vector3,
};
use std::{error::Error, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    InvalidContainer,
    InvalidJson,
    InvalidReference,
    InvalidAttribute,
    InvalidScene,
    Unsupported,
    /// Named field, extension or mode that is outside the supported subset.
    UnsupportedFeature(String),
    TooLarge,
    Geometry(GeometryError),
}
impl From<GeometryError> for ImportError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}
impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GLB import failed: {self:?}")
    }
}
impl Error for ImportError {}
const MAX_BYTES: usize = 256 * 1024 * 1024;
fn u32at(data: &[u8], offset: usize) -> Result<u32, ImportError> {
    let bytes = data
        .get(offset..offset.checked_add(4).ok_or(ImportError::TooLarge)?)
        .ok_or(ImportError::InvalidContainer)?;
    Ok(u32::from_le_bytes(
        bytes
            .try_into()
            .map_err(|_| ImportError::InvalidContainer)?,
    ))
}
fn required<'a>(j: &'a Json, key: &str) -> Result<&'a Json, ImportError> {
    j.get(key).ok_or(ImportError::InvalidJson)
}
fn uint(j: &Json, key: &str, default: usize) -> Result<usize, ImportError> {
    j.get(key).map_or(Ok(default), Json::uint)
}
fn float(j: &Json, key: &str, default: f32) -> Result<f32, ImportError> {
    j.get(key).map_or(Ok(default), number)
}
fn number(j: &Json) -> Result<f32, ImportError> {
    let n = j.number()? as f32;
    if n.is_finite() {
        Ok(n)
    } else {
        Err(ImportError::InvalidAttribute)
    }
}
fn array<'a>(j: &'a Json, key: &str) -> Result<&'a [Json], ImportError> {
    j.get(key).map_or(Ok(&[]), Json::array)
}
fn name(j: &Json) -> Result<String, ImportError> {
    j.get("name")
        .map_or(Ok(String::new()), |v| v.string().map(str::to_owned))
}
fn vector<const N: usize>(j: &Json, key: &str, default: [f32; N]) -> Result<[f32; N], ImportError> {
    let Some(v) = j.get(key) else {
        return Ok(default);
    };
    let a = v.array()?;
    if a.len() != N {
        return Err(ImportError::InvalidAttribute);
    }
    let mut out = [0.0; N];
    for (x, v) in out.iter_mut().zip(a) {
        *x = number(v)?;
    }
    Ok(out)
}
fn v3(a: [f32; 3]) -> Vector3 {
    Vector3::new(a[0], a[1], a[2])
}
fn color(a: [f32; 3]) -> Color {
    Color::linear(a[0], a[1], a[2])
}
fn require_absent(j: &Json, keys: &[&str]) -> Result<(), ImportError> {
    if let Some(key) = keys.iter().find(|k| j.get(k).is_some()) {
        Err(ImportError::UnsupportedFeature((*key).to_owned()))
    } else {
        Ok(())
    }
}
fn euler(rotation: [f32; 4]) -> Result<Euler, ImportError> {
    let len = rotation.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !len.is_finite() || (len - 1.0).abs() > 0.001 {
        return Err(ImportError::InvalidScene);
    }
    let q = Quaternion {
        x: rotation[0] / len,
        y: rotation[1] / len,
        z: rotation[2] / len,
        w: rotation[3] / len,
    };
    let x = q.rotate(Vector3::X);
    let y = q.rotate(Vector3::Y);
    let z = q.rotate(Vector3::Z);
    let ry = z.x.clamp(-1.0, 1.0).asin();
    // Intrinsic XYZ. At a singularity absorb both roll terms into X.
    let (rx, rz) = if z.x.abs() < 0.9999999 {
        ((-z.y).atan2(z.z), (-y.x).atan2(x.x))
    } else {
        (y.z.atan2(y.y), 0.0)
    };
    Ok(Euler::new(rx, ry, rz))
}
fn object(j: &Json) -> Result<Object3D, ImportError> {
    j.object()?;
    require_absent(j, &["skin"])?;if j.get("weights").is_some()&&j.get("mesh").is_none(){return Err(ImportError::InvalidAttribute);}
    let mut object = Object3D {
        name: name(j)?,
        position: v3(vector(j, "translation", [0.0; 3])?),
        rotation: euler(vector(j, "rotation", [0.0, 0.0, 0.0, 1.0])?)?,
        scale: v3(vector(j, "scale", [1.0; 3])?),
        ..Default::default()
    };
    if j.get("matrix").is_some(){
        if ["translation","rotation","scale"].iter().any(|k|j.get(k).is_some()){
            return Err(ImportError::InvalidAttribute);
        }
        let e=vector::<16>(j,"matrix",[0.0;16])?;
        if e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{
            return Err(ImportError::UnsupportedFeature("projective node matrix".into()));
        }
        object.matrix=crate::Matrix4::from_array(e);
        object.matrix_auto_update=false;
        if let Ok((p,q,s))=object.matrix.decompose(){
            object.position=p;object.rotation=Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);object.scale=s;
        }
    }
    if let Some(meta)=j.get("extras").and_then(|v|v.get("lutinrsObject")){
        object.visible=meta.get("visible").map_or(Ok(true),Json::boolean)?;
        let mask=uint(meta,"layers",1)?;
        object.layers.mask=u32::try_from(mask).map_err(|_|ImportError::InvalidAttribute)?;
        object.cast_shadow=meta.get("castShadow").map_or(Ok(false),Json::boolean)?;
        object.receive_shadow=meta.get("receiveShadow").map_or(Ok(false),Json::boolean)?;
        if let Some(order)=meta.get("renderOrder"){let n=order.number()?;if n.fract()!=0.0||n<i32::MIN as f64||n>i32::MAX as f64{return Err(ImportError::InvalidAttribute);}object.render_order=n as i32;}
        object.up=v3(vector(meta,"up",[0.0,1.0,0.0])?);
        if meta.get("pivot").is_some(){let matrix=object.local_matrix().map_err(|_|ImportError::InvalidAttribute)?;
            let pivot=v3(vector(meta,"pivot",[0.0;3])?);object.set_pivot(Some(pivot)).map_err(|_|ImportError::InvalidAttribute)?;
            object.position=object.authored_position_from_matrix(matrix,object.position).map_err(|_|ImportError::InvalidAttribute)?;
        }
        if let Some(data)=meta.get("userData"){
            if data.object()?.len()>128{return Err(ImportError::TooLarge);}
            for (key,value) in data.object()?{
                let value=value.string()?;
                if key.len()>4096||value.len()>4096{return Err(ImportError::TooLarge);}
                object.user_data.insert(key.clone(),value.to_owned());
            }
        }
    }
    // Standard glTF node extras are passive user data. Object3D currently
    // owns only a string map, so richer JSON members remain unrepresented.
    if let Some(Json::Object(extras))=j.get("extras"){
        for(key,value)in extras{
            if matches!(key.as_str(),"lutinrsObject"|"lutinrsLight"){continue;}
            let Json::String(value)=value else{continue;};
            if key.len()>4096||value.len()>4096{return Err(ImportError::TooLarge);}
            if let Some(existing)=object.user_data.get(key){
                if existing!=value{return Err(ImportError::InvalidAttribute);}
                continue;
            }
            if object.user_data.len()>=128{return Err(ImportError::TooLarge);}
            object.user_data.insert(key.clone(),value.clone());
        }
    }
    Ok(object)
}

fn read_light(node: &Json, doc: &Json, mut object: Object3D) -> Result<Option<Light>, ImportError> {
    let extras = node.get("extras").and_then(|j| j.get("lutinrsLight"));
    let extensions = node.get("extensions");
    let mut punctual = None;
    if let Some(extensions) = extensions {
        for (key, value) in extensions.object()? {
            if key != "KHR_lights_punctual" {
                return Err(ImportError::UnsupportedFeature(key.clone()));
            }
            let index = required(value, "light")?.uint()?;
            let root = required(required(doc, "extensions")?, "KHR_lights_punctual")?;
            punctual = Some(array(root, "lights")?.get(index).ok_or(ImportError::InvalidReference)?);
        }
    }
    let light = if let Some(j) = extras {
        let kind = match required(j, "kind")?.string()? {
            "ambient" => LightKind::Ambient,
            "hemisphere" => LightKind::Hemisphere,
            "directional" => LightKind::Directional,
            "point" => LightKind::Point,
            "spot" => LightKind::Spot,
            "environment" => LightKind::Environment,
            "rectArea" => LightKind::RectArea,
            "probe" => LightKind::Probe,
            kind => return Err(ImportError::UnsupportedFeature(kind.to_owned())),
        };
        let rgb = vector(j, "color", [1.0; 3])?;
        let mut l = Light::new(kind, color(rgb), float(j, "intensity", 1.0)?);
        l.ground_color = color(vector(j, "groundColor", [0.0; 3])?);
        l.target = v3(vector(j, "target", [0.0; 3])?);
        l.distance = float(j, "distance", 0.0)?;
        l.decay = float(j, "decay", 2.0)?;
        l.angle = float(j, "angle", std::f32::consts::FRAC_PI_3)?;
        l.penumbra = float(j, "penumbra", 0.0)?;
        l.cast_shadow = j.get("castShadow").map_or(Ok(false), Json::boolean)?;
        if let Some(shadow)=j.get("shadowParameters"){
            let p=&mut l.shadow_parameters;p.intensity=float(shadow,"intensity",p.intensity)?;p.bias=float(shadow,"bias",p.bias)?;p.normal_bias=float(shadow,"normalBias",p.normal_bias)?;p.radius=float(shadow,"radius",p.radius)?;
            p.auto_update=shadow.get("autoUpdate").map_or(Ok(true),Json::boolean)?;p.needs_update=shadow.get("needsUpdate").map_or(Ok(false),Json::boolean)?;
            p.blur_samples=u32::try_from(uint(shadow,"blurSamples",8)?).map_err(|_|ImportError::InvalidAttribute)?;
            p.map_type=crate::ShadowMapType::from_three_id(u32::try_from(uint(shadow,"mapType",1009)?).map_err(|_|ImportError::InvalidAttribute)?).map_err(|_|ImportError::InvalidAttribute)?;
            if let Some(size)=shadow.get("mapSize"){let a=size.array()?;if a.len()!=2{return Err(ImportError::InvalidAttribute);}p.map_size=[u32::try_from(a[0].uint()?).map_err(|_|ImportError::InvalidAttribute)?,u32::try_from(a[1].uint()?).map_err(|_|ImportError::InvalidAttribute)?];}
            p.validate().map_err(|_|ImportError::InvalidAttribute)?;
        }
        if kind==LightKind::RectArea{let [w,h]=vector(j,"areaSize",[1.0;2])?;if w<=0.0||h<=0.0{return Err(ImportError::InvalidAttribute);}l.area_size=Vector2::new(w,h);}
        if kind==LightKind::Probe{let a=vector(j,"harmonics",[0.0;27])?;l.harmonics=Some(crate::SphericalHarmonics3{coefficients:std::array::from_fn(|i|Vector3::new(a[i*3],a[i*3+1],a[i*3+2]))});}
        let [x, y, z] = vector(j, "rotation", [object.rotation.x, object.rotation.y, object.rotation.z])?;
        object.rotation = Euler::new(x, y, z);
        l
    } else if let Some(j) = punctual {
        let kind = match required(j, "type")?.string()? {
            "directional" => LightKind::Directional,
            "point" => LightKind::Point,
            "spot" => LightKind::Spot,
            kind => return Err(ImportError::UnsupportedFeature(kind.to_owned())),
        };
        let mut l = Light::new(kind, color(vector(j, "color", [1.0; 3])?), float(j, "intensity", 1.0)?);
        l.distance = float(j, "range", 0.0)?;
        l.target = object.position + Quaternion::from_euler(object.rotation).rotate(Vector3::Z * -1.0);
        if kind == LightKind::Spot {
            if let Some(spot) = j.get("spot") {
                l.angle = float(spot, "outerConeAngle", std::f32::consts::FRAC_PI_4)?;
                let inner = float(spot, "innerConeAngle", 0.0)?;
                if l.angle <= 0.0 || inner < 0.0 || inner > l.angle {
                    return Err(ImportError::InvalidAttribute);
                }
                l.penumbra = 1.0 - inner / l.angle;
            } else {
                l.angle = std::f32::consts::FRAC_PI_4;
                l.penumbra = 1.0;
            }
        }
        l
    } else {
        return Ok(None);
    };
    let mut light = light;
    if !light.color.to_array().into_iter().all(unit)
        || !light.ground_color.to_array().into_iter().all(unit)
        || light.intensity < 0.0 || light.distance < 0.0 || light.decay < 0.0
        || !(0.0..=std::f32::consts::FRAC_PI_2).contains(&light.angle)
        || !(0.0..=1.0).contains(&light.penumbra)
    {
        return Err(ImportError::InvalidAttribute);
    }
    light.object = object;
    Ok(Some(light))
}
fn unit(v: f32) -> bool {
    (0.0..=1.0).contains(&v)
}
fn material(j: &Json,r188_material_extensions:bool) -> Result<MeshStandardMaterial, ImportError> {
    j.object()?;

    let pbr = j.get("pbrMetallicRoughness");
    if let Some(p) = pbr {
        p.object()?;
        require_absent(
            p,
            &["extensions"],
        )?;
    }
    let base = pbr.map_or(Ok([1.0; 4]), |p| vector(p, "baseColorFactor", [1.0; 4]))?;
    let metal = pbr.map_or(Ok(1.0), |p| float(p, "metallicFactor", 1.0))?;
    let rough = pbr.map_or(Ok(1.0), |p| float(p, "roughnessFactor", 1.0))?;
    let emission = vector(j, "emissiveFactor", [0.0; 3])?;
    let mut intensity = 1.0;
    let mut unlit = false;
    let (mut clearcoat, mut clearcoat_roughness) = (0.0, 0.0);
    let mut physical=crate::PhysicalParameters::default();
    let mut bump_scale=1.0;let mut draft_physical=false;
    if let Some(e) = j.get("extensions") {
        for (k, v) in e.object()? {
            v.object()?;
            match k.as_str() {
                "KHR_materials_emissive_strength" => intensity = float(v, "emissiveStrength", 1.0)?,
                "KHR_materials_unlit" => unlit = true,
                "KHR_materials_clearcoat" => {
                    clearcoat = float(v, "clearcoatFactor", 0.0)?;
                    clearcoat_roughness = float(v, "clearcoatRoughnessFactor", 0.0)?;
                }
                "KHR_materials_ior"=>physical.ior=float(v,"ior",1.5)?,
                "KHR_materials_transmission"=>{physical.transmission=float(v,"transmissionFactor",0.0)?;}
                "KHR_materials_volume"=>{physical.thickness=float(v,"thicknessFactor",0.0)?;physical.attenuation_distance=float(v,"attenuationDistance",f32::INFINITY)?;physical.attenuation_color=color(vector(v,"attenuationColor",[1.0;3])?);}
                "KHR_materials_sheen"=>{physical.sheen_color=color(vector(v,"sheenColorFactor",[0.0;3])?);physical.sheen=if physical.sheen_color==Color::BLACK{0.0}else{1.0};physical.sheen_roughness=float(v,"sheenRoughnessFactor",0.0)?;}
                "KHR_materials_specular"=>{physical.specular_intensity=float(v,"specularFactor",1.0)?;physical.specular_color=color(vector(v,"specularColorFactor",[1.0;3])?);}
                "KHR_materials_iridescence"=>{physical.iridescence=float(v,"iridescenceFactor",0.0)?;physical.iridescence_ior=float(v,"iridescenceIor",1.3)?;physical.iridescence_thickness_range=[float(v,"iridescenceThicknessMinimum",100.0)?,float(v,"iridescenceThicknessMaximum",400.0)?];}
                "KHR_materials_anisotropy"=>{physical.anisotropy=float(v,"anisotropyStrength",0.0)?;physical.anisotropy_rotation=float(v,"anisotropyRotation",0.0)?;}
                "KHR_materials_dispersion"=>physical.dispersion=float(v,"dispersion",0.0)?,
                "KHR_materials_diffuse_roughness" if r188_material_extensions=>{
                    physical.diffuse_roughness=float(v,"diffuseRoughnessFactor",0.0)?;draft_physical=true;
                }
                "EXT_materials_bump" if r188_material_extensions=>{
                    bump_scale=float(v,"bumpFactor",1.0)?;draft_physical=true;
                }
                _ => return Err(ImportError::UnsupportedFeature(k.clone())),
            }
        }
    }
    if let Some(meta)=j.get("extras").and_then(|x|x.get("lutinrsPhysical")){
        let sheen=float(meta,"sheen",physical.sheen)?;let color=color(vector(meta,"sheenColor",physical.sheen_color.to_array())?);
        let encoded=color.to_array().map(|c|c*sheen);let original=physical.sheen_color.to_array();if encoded.into_iter().zip(original).any(|(a,b)|(a-b).abs()>1e-5){return Err(ImportError::InvalidAttribute);}physical.sheen=sheen;physical.sheen_color=color;
    }
    physical.validate().map_err(|_|ImportError::InvalidAttribute)?;
    if unlit&&(physical!=crate::PhysicalParameters::default()||clearcoat!=0.0||clearcoat_roughness!=0.0||draft_physical){return Err(ImportError::UnsupportedFeature("unlit physical extensions".into()));}
    if !base.into_iter().all(unit)
        || !emission.into_iter().all(unit)
        || !unit(metal)
        || !unit(rough)
        || intensity < 0.0
        || !unit(clearcoat)
        || !unit(clearcoat_roughness)
    {
        return Err(ImportError::InvalidAttribute);
    }
    let alpha_mode=j.get("alphaMode").map_or(Ok("OPAQUE"),Json::string)?;
    let alpha_cutoff=if alpha_mode=="MASK" {float(j,"alphaCutoff",0.5)?} else {0.0};
    if !unit(alpha_cutoff){return Err(ImportError::InvalidAttribute);}
    let transparent = match alpha_mode {
        "OPAQUE" => false,
        "BLEND" => true,
        "MASK" => false,
        mode => return Err(ImportError::UnsupportedFeature(format!("alphaMode {mode}"))),
    };
    let user_data=match j.get("extras"){
        Some(v @ Json::Object(_))=>crate::loaders::parse_material_user_data(v,Some("lutinrsPhysical")).map_err(|e|match e{
            crate::LoaderError::Limit=>ImportError::TooLarge,_=>ImportError::InvalidAttribute,
        })?,
        Some(Json::Array(_))=>return Err(ImportError::UnsupportedFeature("array material extras".into())),
        // Primitive extras are not userData members in r188.
        _=>Default::default(),
    };
    Ok(MeshStandardMaterial {
        name: name(j)?,
        color: color([base[0], base[1], base[2]]),
        roughness: rough,
        metalness: metal,
        emissive: color(emission),
        emissive_intensity: intensity,
        opacity: base[3],
        transparent,
        double_sided: j.get("doubleSided").map_or(Ok(false), Json::boolean)?,
        vertex_colors: false,
        clearcoat,
        clearcoat_roughness,
        flat_shading: false,
        physical,
        bump_scale,
        model: if unlit { crate::MaterialModel::Basic } else if draft_physical || clearcoat>0.0 || clearcoat_roughness>0.0 || physical!=crate::PhysicalParameters::default() { crate::MaterialModel::Physical } else { crate::MaterialModel::Standard },
        options: crate::MaterialOptions { alpha_test: alpha_cutoff,user_data,..Default::default() },
        ..Default::default()
    })
}
struct SparseAccessor<'a>{indices:&'a[u8],index_size:usize,values:&'a[u8],count:usize}
impl SparseAccessor<'_>{
    fn index_at(&self,i:usize)->usize{
        let a=&self.indices[i*self.index_size..(i+1)*self.index_size];
        match self.index_size{1=>a[0]as usize,2=>u16::from_le_bytes([a[0],a[1]])as usize,_=>u32::from_le_bytes([a[0],a[1],a[2],a[3]])as usize}
    }
}
struct Accessor<'a> {
    data: Option<&'a [u8]>,
    count: usize, stride: usize, component: usize, components: usize,
    size:usize,normalized:bool,sparse:Option<SparseAccessor<'a>>,vertex_aligned:bool,
}
impl Accessor<'_> {
    fn row(&self,i:usize,cursor:&mut usize)->&[u8]{
        let n=self.size*self.components;
        if let Some(s)=&self.sparse {if *cursor<s.count&&s.index_at(*cursor)==i{
            let offset=*cursor*n;*cursor+=1;return &s.values[offset..offset+n];
        }}
        static ZERO:[u8;16]=[0;16];if let Some(data)=self.data{&data[i*self.stride..i*self.stride+n]}else{&ZERO[..n]}
    }
    fn values<const N: usize>(&self) -> Result<Vec<[f32; N]>, ImportError> {
        if self.components != N || !matches!(self.component,5120|5121|5122|5123|5126){return Err(ImportError::Unsupported);}
        let mut out=Vec::with_capacity(self.count);let mut cursor=0;
        for i in 0..self.count{
            let row=self.row(i,&mut cursor);let mut v=[0.0;N];
            for (x,b) in v.iter_mut().zip(row.chunks_exact(self.size)){
                *x=match self.component{
                    5120=>{let x=f32::from(b[0] as i8);if self.normalized{(x/127.0).max(-1.0)}else{x}},
                    5121=>{let x=f32::from(b[0]);if self.normalized{x/255.0}else{x}},
                    5122=>{let x=f32::from(i16::from_le_bytes([b[0],b[1]]));if self.normalized{(x/32767.0).max(-1.0)}else{x}},
                    5123=>{let x=f32::from(u16::from_le_bytes([b[0],b[1]]));if self.normalized{x/65535.0}else{x}},
                    5126=>f32::from_le_bytes([b[0],b[1],b[2],b[3]]),
                    _=>return Err(ImportError::Unsupported),
                };
                if !x.is_finite(){return Err(ImportError::InvalidAttribute);}
            }
            out.push(v);
        }Ok(out)
    }
    fn indices(&self) -> Result<Vec<u32>, ImportError> {
        if self.components!=1||self.normalized{return Err(ImportError::InvalidAttribute);}
        let mut out=Vec::with_capacity(self.count);let mut cursor=0;
        for i in 0..self.count{
            let row=self.row(i,&mut cursor);
            out.push(match self.component{5121=>u32::from(row[0]),5123=>u32::from(u16::from_le_bytes([row[0],row[1]])),5125=>u32::from_le_bytes([row[0],row[1],row[2],row[3]]),_=>return Err(ImportError::Unsupported)});
        }Ok(out)
    }
}
/// Caller-owned local image resources. No filesystem/URI access is implied.
/// A decoded texture can come from a host codec without giving the crate any
/// external resource access; the native PNG and admitted JPEG paths remain dependency-free.
#[derive(Clone,Copy,Debug)]
pub enum GltfImageInput<'a>{Png(&'a[u8]),Jpeg(&'a[u8]),Decoded(&'a crate::TextureImage)}
struct Reader<'a> {
    doc: &'a Json,
    buffers:Vec<&'a[u8]>,
    image_inputs:&'a[Option<GltfImageInput<'a>>],
    quantized_mesh:bool,r188_material_extensions:bool,
    visited: Vec<bool>,
    bundle_nodes: Option<usize>,
    allocated: usize,
    texture_cache:std::collections::HashMap<(usize,bool),std::sync::Arc<crate::Texture>>,
}
impl<'a> Reader<'a> {
    fn account(&mut self, count: usize, element: usize) -> Result<(), ImportError> {
        self.allocated = self
            .allocated
            .checked_add(count.checked_mul(element).ok_or(ImportError::TooLarge)?)
            .ok_or(ImportError::TooLarge)?;
        if self.allocated > MAX_BYTES {
            return Err(ImportError::TooLarge);
        }
        Ok(())
    }
    fn buffer_view(&self,index:usize)->Result<(&'a Json,&'a[u8],usize),ImportError>{
        let view=array(self.doc,"bufferViews")?.get(index).ok_or(ImportError::InvalidReference)?;
        require_absent(view,&["extensions"])?;
        let buffer=*self.buffers.get(required(view,"buffer")?.uint()?).ok_or(ImportError::InvalidReference)?;
        let offset=uint(view,"byteOffset",0)?;let length=required(view,"byteLength")?.uint()?;
        let data=buffer.get(offset..offset.checked_add(length).ok_or(ImportError::TooLarge)?).ok_or(ImportError::InvalidReference)?;
        Ok((view,data,offset))
    }
    fn accessor(&self,index:usize)->Result<Accessor<'a>,ImportError>{
        let a=array(self.doc,"accessors")?.get(index).ok_or(ImportError::InvalidReference)?;
        require_absent(a,&["extensions"])?;
        let normalized=a.get("normalized").map_or(Ok(false),Json::boolean)?;
        let component=required(a,"componentType")?.uint()?;
        let size=match component{5120|5121=>1,5122|5123=>2,5125|5126=>4,_=>return Err(ImportError::Unsupported)};
        if normalized&&!matches!(component,5120|5121|5122|5123){return Err(ImportError::InvalidAttribute);}
        let components=match required(a,"type")?.string()?{"SCALAR"=>1,"VEC2"=>2,"VEC3"=>3,"VEC4"=>4,_=>return Err(ImportError::Unsupported)};
        let count=required(a,"count")?.uint()?;if count==0||count>16_000_000{return Err(ImportError::TooLarge);}
        let element=size*components;let start=uint(a,"byteOffset",0)?;
        let (data,stride,vertex_aligned)=if let Some(view)=a.get("bufferView"){
            let (view,bytes,offset)=self.buffer_view(view.uint()?)?;
            let stride=uint(view,"byteStride",element)?;
            if stride<element||!stride.is_multiple_of(size)||!start.is_multiple_of(size)||!offset.checked_add(start).ok_or(ImportError::TooLarge)?.is_multiple_of(size)||view.get("byteStride").is_some()&&(!(4..=252).contains(&stride)||!stride.is_multiple_of(4)){return Err(ImportError::InvalidAttribute);}
            let end=(count-1).checked_mul(stride).and_then(|n|n.checked_add(element)).and_then(|n|n.checked_add(start)).ok_or(ImportError::TooLarge)?;
            (Some(bytes.get(start..end).ok_or(ImportError::InvalidAttribute)?),stride,stride.is_multiple_of(4)&&start.is_multiple_of(4)&&offset.checked_add(start).ok_or(ImportError::TooLarge)?.is_multiple_of(4))
        }else{
            // glTF accessors without a bufferView have an all-zero
            // base, whether or not a sparse overlay is present.
            // Accessor::row supplies bounded zero rows without allocating
            // an extra base buffer.
            if start!=0{return Err(ImportError::InvalidAttribute);}(None,element,true)
        };
        let sparse=if let Some(s)=a.get("sparse"){
            let n=required(s,"count")?.uint()?;if n==0||n>count{return Err(ImportError::InvalidAttribute);}
            let indices=required(s,"indices")?;let values=required(s,"values")?;
            let index_size=match required(indices,"componentType")?.uint()?{5121=>1,5123=>2,5125=>4,_=>return Err(ImportError::InvalidAttribute)};
            let get=|j:&Json,len:usize,align:usize|->Result<&'a[u8],ImportError>{
                let(view,data,offset)=self.buffer_view(required(j,"bufferView")?.uint()?)?;
                require_absent(view,&["byteStride","target"])?;
                let start=uint(j,"byteOffset",0)?;
                if !start.is_multiple_of(align)||!offset.checked_add(start).ok_or(ImportError::TooLarge)?.is_multiple_of(align){return Err(ImportError::InvalidAttribute);}
                data.get(start..start.checked_add(len).ok_or(ImportError::TooLarge)?).ok_or(ImportError::InvalidAttribute)
            };
            let indices=get(indices,n.checked_mul(index_size).ok_or(ImportError::TooLarge)?,index_size)?;
            let values=get(values,n.checked_mul(element).ok_or(ImportError::TooLarge)?,size)?;
            let s=SparseAccessor{indices,index_size,values,count:n};let mut previous=None;
            for i in 0..n{let index=s.index_at(i);if index>=count||previous.is_some_and(|p|index<=p){return Err(ImportError::InvalidAttribute);}previous=Some(index);}
            Some(s)
        }else{None};
        Ok(Accessor{data,count,stride,component,components,size,normalized,sparse,vertex_aligned})
    }
    fn floats<const N: usize>(&mut self, index: usize) -> Result<Vec<[f32; N]>, ImportError> {
        let a = self.accessor(index)?;
        self.account(a.count, N * 4)?;
        a.values()
    }
    fn map_texture(&mut self,index:usize,srgb:bool)->Result<std::sync::Arc<crate::Texture>,ImportError>{
        use crate::{TextureFilter as F,Wrapping as W};
        if let Some(texture)=self.texture_cache.get(&(index,srgb)){return Ok(texture.clone());}
        let texture=array(self.doc,"textures")?.get(index).ok_or(ImportError::InvalidReference)?;
        require_absent(texture,&["extensions"])?;
        let source_index=required(texture,"source")?.uint()?;
        let image=array(self.doc,"images")?.get(source_index).ok_or(ImportError::InvalidReference)?;
        require_absent(image,&["extensions"])?;
        if image.get("uri").is_some()&&image.get("bufferView").is_some(){return Err(ImportError::InvalidAttribute);}
        let img=if let Some(input)=self.image_inputs.get(source_index).copied().flatten(){
            match input{
                GltfImageInput::Png(bytes)=>{
                    if bytes.len()>MAX_BYTES{return Err(ImportError::TooLarge);}
                    if image.get("mimeType").is_some_and(|m|m.string().ok()!=Some("image/png")){return Err(ImportError::InvalidAttribute);}
                    crate::decode_png_texture(bytes).map_err(|e|ImportError::UnsupportedFeature(format!("PNG texture: {e}")))?
                }
                GltfImageInput::Jpeg(bytes)=>{
                    if bytes.len()>MAX_BYTES{return Err(ImportError::TooLarge);}
                    if image.get("mimeType").is_some_and(|m|m.string().ok()!=Some("image/jpeg")){return Err(ImportError::InvalidAttribute);}
                    crate::decode_jpeg_texture(bytes).map_err(|e|ImportError::UnsupportedFeature(format!("JPEG texture: {e}")))?
                }
                GltfImageInput::Decoded(image)=>{
                    image.validate().map_err(|_|ImportError::InvalidAttribute)?;
                    if image.depth!=1{return Err(ImportError::InvalidAttribute);}
                    // Decoded data is copied only after validation and accounting.
                    let bytes=match &image.data{crate::TexelData::U8(_)=>1,crate::TexelData::U16(_)=>2,crate::TexelData::F32(_)=>4};
                    self.account(image.width as usize*image.height as usize,image.format.channels()*bytes)?;
                    image.clone()
                }
            }
        }else if let Some(uri)=image.get("uri"){
            if image.get("bufferView").is_some(){return Err(ImportError::InvalidAttribute);}
            let uri=uri.string()?;
            let(mime,prefix)=if uri.starts_with("data:image/png;base64,"){("image/png","data:image/png;base64,")}
                else if uri.starts_with("data:image/jpeg;base64,"){("image/jpeg","data:image/jpeg;base64,")}
                else{return Err(ImportError::UnsupportedFeature("external or unsupported texture URI".into()));};
            if image.get("mimeType").is_some_and(|m|m.string().ok()!=Some(mime)){return Err(ImportError::InvalidAttribute);}
            let data=decode_embedded(uri,prefix)?;
            decode_local_image(mime,&data)?
        }else{
            let mime=required(image,"mimeType")?.string()?;
            let(view,bytes,_)=self.buffer_view(required(image,"bufferView")?.uint()?)?;require_absent(view,&["byteStride"])?;
            decode_local_image(mime,bytes)?
        };
        let bytes_per_component=match &img.data{crate::TexelData::U8(_)=>1,crate::TexelData::U16(_)=>2,crate::TexelData::F32(_)=>4};
        self.account(img.width as usize*img.height as usize,img.format.channels()*bytes_per_component)?;
        let mut t=crate::Texture::new(crate::Source::new(crate::SourceData::Image(img)));
        t.color_space=if srgb{crate::ColorSpace::Srgb}else{crate::ColorSpace::NoColorSpace};t.flip_y=false;t.wrap_s=W::Repeat;t.wrap_t=W::Repeat;
        if let Some(sampler)=texture.get("sampler"){
            let sampler=array(self.doc,"samplers")?.get(sampler.uint()?).ok_or(ImportError::InvalidReference)?;
            require_absent(sampler,&["extensions"])?;
            let wrap=|v|match v{33071=>Ok(W::ClampToEdge),10497=>Ok(W::Repeat),33648=>Ok(W::MirroredRepeat),_=>Err(ImportError::InvalidAttribute)};
            let filter=|v|match v{9728=>Ok(F::Nearest),9729=>Ok(F::Linear),9984=>Ok(F::NearestMipmapNearest),9985=>Ok(F::LinearMipmapNearest),9986=>Ok(F::NearestMipmapLinear),9987=>Ok(F::LinearMipmapLinear),_=>Err(ImportError::InvalidAttribute)};
            t.mag_filter=filter(uint(sampler,"magFilter",9729)?)?;
            if !matches!(t.mag_filter,F::Nearest|F::Linear){return Err(ImportError::InvalidAttribute);}
            t.min_filter=filter(uint(sampler,"minFilter",9987)?)?;t.wrap_s=wrap(uint(sampler,"wrapS",10497)?)?;t.wrap_t=wrap(uint(sampler,"wrapT",10497)?)?;
        }
        let texture=std::sync::Arc::new(t);self.texture_cache.insert((index,srgb),texture.clone());Ok(texture)
    }
    fn material_at(&mut self,index:usize)->Result<MeshStandardMaterial,ImportError>{
        let doc=self.doc;
        let j=array(doc,"materials")?.get(index).ok_or(ImportError::InvalidReference)?;
        let mut m=material(j,self.r188_material_extensions)?;
        let mut resolve=|info:&Json,srgb:bool|->Result<std::sync::Arc<crate::Texture>,ImportError>{
            let base=self.map_texture(required(info,"index")?.uint()?,srgb)?;
            let mut t=(*base).clone();let mut channel=uint(info,"texCoord",0)?;
            if let Some(ext)=info.get("extensions"){for(key,value)in ext.object()?{
                if key!="KHR_texture_transform"{return Err(ImportError::UnsupportedFeature(key.clone()));}
                channel=uint(value,"texCoord",channel)?;
                let [x,y]=vector(value,"offset",[0.0;2])?;let [sx,sy]=vector(value,"scale",[1.0;2])?;let rotation=float(value,"rotation",0.0)?;let(s,c)=rotation.sin_cos();
                t.matrix=crate::Matrix3::from_rows([[c*sx,-s*sy,x],[s*sx,c*sy,y],[0.0,0.0,1.0]]);t.matrix_auto_update=false;
            }}
            if channel>3{return Err(ImportError::UnsupportedFeature("UV channel index".into()));}t.channel=channel as u8;
            if t.channel==0&&t.matrix_auto_update{return Ok(base);}
            Ok(std::sync::Arc::new(t))
        };
        if let Some(pbr)=j.get("pbrMetallicRoughness"){
            if let Some(info)=pbr.get("baseColorTexture"){m.maps.map=Some(resolve(info,true)?);}
            if let Some(info)=pbr.get("metallicRoughnessTexture"){let map=resolve(info,false)?;m.maps.roughness_map=Some(map.clone());m.maps.metalness_map=Some(map);}
        }
        if let Some(info)=j.get("normalTexture"){let scale=float(info,"scale",1.0)?;m.normal_scale=Vector2::new(scale,scale);m.maps.normal_map=Some(resolve(info,false)?);}
        if let Some(info)=j.get("occlusionTexture"){let strength=float(info,"strength",1.0)?;if !unit(strength){return Err(ImportError::InvalidAttribute);}m.ao_map_intensity=strength;m.maps.ao_map=Some(resolve(info,false)?);}
        if let Some(info)=j.get("emissiveTexture"){m.maps.emissive_map=Some(resolve(info,true)?);}
        if let Some(extensions)=j.get("extensions"){
            let find=|ext:&str,name:&str|extensions.get(ext).and_then(|e|e.get(name));
            for (ext,name,srgb,slot) in [
                ("KHR_materials_clearcoat","clearcoatTexture",false,&mut m.maps.clearcoat_map),
                ("KHR_materials_clearcoat","clearcoatRoughnessTexture",false,&mut m.maps.clearcoat_roughness_map),
                ("KHR_materials_clearcoat","clearcoatNormalTexture",false,&mut m.maps.clearcoat_normal_map),
                ("KHR_materials_transmission","transmissionTexture",false,&mut m.maps.transmission_map),
                ("KHR_materials_volume","thicknessTexture",false,&mut m.maps.thickness_map),
                ("KHR_materials_sheen","sheenColorTexture",true,&mut m.maps.sheen_color_map),
                ("KHR_materials_sheen","sheenRoughnessTexture",false,&mut m.maps.sheen_roughness_map),
                ("KHR_materials_specular","specularTexture",false,&mut m.maps.specular_intensity_map),
                ("KHR_materials_specular","specularColorTexture",true,&mut m.maps.specular_color_map),
                ("KHR_materials_iridescence","iridescenceTexture",false,&mut m.maps.iridescence_map),
                ("KHR_materials_iridescence","iridescenceThicknessTexture",false,&mut m.maps.iridescence_thickness_map),
                ("KHR_materials_anisotropy","anisotropyTexture",false,&mut m.maps.anisotropy_map),
                ("KHR_materials_diffuse_roughness","diffuseRoughnessTexture",false,&mut m.maps.diffuse_roughness_map),
                ("EXT_materials_bump","bumpTexture",false,&mut m.maps.bump_map),
            ]{
                if let Some(info)=find(ext,name){
                    if name=="clearcoatNormalTexture"{let scale=float(info,"scale",1.0)?;m.clearcoat_normal_scale=Vector2::new(scale,scale);}
                    *slot=Some(resolve(info,srgb)?);
                }
            }
        }
        if matches!(m.model,crate::MaterialModel::Basic)&&m.maps.has_advanced(){return Err(ImportError::UnsupportedFeature("unlit physical maps".into()));}
        if m.maps.clearcoat_map.is_some()||m.maps.clearcoat_roughness_map.is_some()||m.maps.clearcoat_normal_map.is_some()||m.maps.transmission_map.is_some()||m.maps.thickness_map.is_some()||m.maps.sheen_color_map.is_some()||m.maps.sheen_roughness_map.is_some()||m.maps.specular_intensity_map.is_some()||m.maps.specular_color_map.is_some()||m.maps.iridescence_map.is_some()||m.maps.iridescence_thickness_map.is_some()||m.maps.anisotropy_map.is_some()||m.maps.diffuse_roughness_map.is_some()||m.maps.bump_map.is_some(){m.model=crate::MaterialModel::Physical;}
        Ok(m)
    }
    fn colors(&mut self,index:usize)->Result<Vec<Color>,ImportError>{
        let a=self.accessor(index)?;
        if !matches!(a.component,5126|5121|5123)||a.component!=5126&&!a.normalized{return Err(ImportError::InvalidAttribute);}
        let components=a.components;self.account(a.count,components*4)?;
        match components{
            3=>Ok(a.values::<3>()?.into_iter().map(color).collect()),
            4=>a.values::<4>()?.into_iter().map(|[r,g,b,a]|{if a!=1.0{return Err(ImportError::UnsupportedFeature("vertex alpha".into()));}Ok(color([r,g,b]))}).collect(),
            _=>Err(ImportError::InvalidAttribute),
        }
    }
    fn linear_colors(&mut self,index:usize)->Result<(Vec<Color>,Vec<f32>),ImportError>{
        let a=self.accessor(index)?;
        if !matches!(a.component,5126|5121|5123)||a.component!=5126&&!a.normalized{return Err(ImportError::InvalidAttribute);}
        let components=a.components;self.account(a.count,components*4)?;
        match components{
            3=>Ok((a.values::<3>()?.into_iter().map(color).collect(),Vec::new())),
            4=>{let mut colors=Vec::with_capacity(a.count);let mut alpha=Vec::with_capacity(a.count);
                for [r,g,b,a] in a.values::<4>()?{
                    if !(0.0..=1.0).contains(&a){return Err(ImportError::InvalidAttribute);}
                    colors.push(color([r,g,b]));alpha.push(a);
                }Ok((colors,alpha))
            },
            _=>Err(ImportError::InvalidAttribute),
        }
    }
    fn geometry(
        &mut self,
        p: &Json,
    ) -> Result<(BufferGeometry, MeshStandardMaterial), ImportError> {
        require_absent(p, &["targets", "extensions"])?;
        let mode=uint(p,"mode",4)?;if !matches!(mode,4|5|6){return Err(ImportError::Unsupported);}
        let attrs = required(p, "attributes")?;
        for k in attrs.object()?.keys() {
            if !matches!(k.as_str(), "POSITION" | "NORMAL" | "TEXCOORD_0" | "COLOR_0") {
                return Err(ImportError::UnsupportedFeature(format!("attribute {k}")));
            }
        }
        let position_index=required(attrs,"POSITION")?.uint()?;
        if self.accessor(position_index)?.component!=5126{return Err(ImportError::UnsupportedFeature("quantized POSITION".into()));}
        let positions: Vec<Vector3> = self
            .floats::<3>(position_index)?
            .into_iter()
            .map(v3)
            .collect();
        let normals: Vec<Vector3> = if let Some(a) = attrs.get("NORMAL") {
            if self.accessor(a.uint()?)?.component!=5126{return Err(ImportError::UnsupportedFeature("quantized NORMAL".into()));}
            self.floats::<3>(a.uint()?)?.into_iter().map(v3).collect()
        } else {
            Vec::new()
        };
        let uvs: Vec<Vector2> = if let Some(a) = attrs.get("TEXCOORD_0") {
            let accessor=self.accessor(a.uint()?)?;
            if !matches!(accessor.component,5126|5121|5123)||accessor.component!=5126&&!accessor.normalized{return Err(ImportError::InvalidAttribute);}
            self.floats::<2>(a.uint()?)?
                .into_iter()
                .map(|[x, y]| Vector2::new(x, y))
                .collect()
        } else {
            Vec::new()
        };
        let colors: Vec<Color> = if let Some(a) = attrs.get("COLOR_0") {
            self.colors(a.uint()?)?
        } else {
            Vec::new()
        };
        let indices = if let Some(a) = p.get("indices") {
            let a = self.accessor(a.uint()?)?;
            self.account(a.count, 4)?;
            a.indices()?
        } else {
            let n: usize = positions.len();
            self.account(n, 4)?;
            (0..n as u32).collect()
        };
        let indices=if mode==4{indices}else{
            if indices.len()<3{return Err(ImportError::InvalidAttribute);}
            self.account(indices.len()-2,12)?;let mut triangles=Vec::with_capacity((indices.len()-2)*3);
            for i in 2..indices.len(){let [a,b,c]=if mode==6{[indices[0],indices[i-1],indices[i]]}else if i%2==0{[indices[i-2],indices[i-1],indices[i]]}else{[indices[i-1],indices[i-2],indices[i]]};if a!=b&&b!=c&&a!=c{triangles.extend([a,b,c]);}}
            triangles
        };
        let mut mat = p.get("material").map_or_else(
            || {
                Ok(MeshStandardMaterial {
                    metalness: 1.0,
                    ..Default::default()
                })
            },
            |i| {
                self.material_at(i.uint()?)
            },
        )?;
        mat.vertex_colors = !colors.is_empty();
        if mat.maps.has_any()&&uvs.len()!=positions.len(){return Err(ImportError::InvalidAttribute);}
        if mat.maps.standard_channels().any(|c|c!=0){return Err(ImportError::UnsupportedFeature("legacy mesh nonzero UV channel".into()));}
        let geometry = BufferGeometry {
            positions,
            normals,
            uvs,
            colors,
            indices,
        };
        geometry.validate()?;
        Ok((geometry, mat))
    }
    fn quantized_attribute(&self,semantic:&str,a:&Accessor<'_>,morph:bool)->Result<(),ImportError>{
        if a.component==5126&&!a.normalized{return Ok(());}
        if !self.quantized_mesh||!a.vertex_aligned{return Err(ImportError::UnsupportedFeature("missing required KHR_mesh_quantization or unaligned attribute".into()));}
        let signed=matches!(a.component,5120|5122);let small=matches!(a.component,5120|5121|5122|5123);
        let valid=match semantic{
            "POSITION"=>if morph{signed}else{small},
            "NORMAL"|"TANGENT"=>signed&&a.normalized,
            name if name.starts_with("TEXCOORD_")=>if morph{signed&&!a.normalized}else{small},
            _=>false,
        };
        if !valid{return Err(ImportError::InvalidAttribute);}Ok(())
    }
    fn needs_typed(&self,p:&Json)->Result<bool,ImportError>{
        if p.get("targets").is_some(){return Ok(true);}
        let attrs=required(p,"attributes")?;
        for(k,v)in attrs.object()?{
            if !matches!(k.as_str(),"POSITION"|"NORMAL"|"TEXCOORD_0"|"COLOR_0"){return Ok(true);}
            let a=self.accessor(v.uint()?)?;
            if k=="COLOR_0"&&a.components==4{return Ok(true);}
            if matches!(k.as_str(),"POSITION"|"NORMAL")&&a.component!=5126||k=="TEXCOORD_0"&&a.component!=5126&&(!matches!(a.component,5121|5123)||!a.normalized){return Ok(true);}
        }
        if let Some(i)=p.get("material"){let m=array(self.doc,"materials")?.get(i.uint()?).ok_or(ImportError::InvalidReference)?;let pbr=m.get("pbrMetallicRoughness");
            for info in [pbr.and_then(|p|p.get("baseColorTexture")),pbr.and_then(|p|p.get("metallicRoughnessTexture")),m.get("normalTexture"),m.get("occlusionTexture"),m.get("emissiveTexture")].into_iter().flatten(){
                let channel=uint(info,"texCoord",0)?;let channel=if let Some(transform)=info.get("extensions").and_then(|e|e.get("KHR_texture_transform")){uint(transform,"texCoord",channel)?}else{channel};if channel!=0{return Ok(true);}
            }
            if let Some(extensions)=m.get("extensions"){for(_,v)in extensions.object()?{for(k,info)in v.object()?{if !k.ends_with("Texture"){continue;}let channel=uint(info,"texCoord",0)?;let channel=if let Some(transform)=info.get("extensions").and_then(|e|e.get("KHR_texture_transform")){uint(transform,"texCoord",channel)?}else{channel};if channel!=0{return Ok(true);}}}}
        }Ok(false)
    }
    /// Preserve additional static vertex semantics through BufferGeometryData.
    /// Decoded numeric values are f32; this is not byte-identical accessor reuse.
    fn typed_geometry(&mut self,p:&Json)->Result<(crate::BufferGeometryData,MeshStandardMaterial),ImportError>{
        require_absent(p,&["extensions"])?;
        let mode=uint(p,"mode",4)?;if !matches!(mode,4|5|6){return Err(ImportError::Unsupported);}
        let attrs=required(p,"attributes")?;let mut out=crate::BufferGeometryData::new();
        for (name,a) in attrs.object()?{
            let field=match name.as_str(){
                "POSITION"=>"position".to_owned(),"NORMAL"=>"normal".to_owned(),"TANGENT"=>"tangent".to_owned(),"COLOR_0"=>"color".to_owned(),
                "TEXCOORD_0"=>"uv".to_owned(),"TEXCOORD_1"=>"uv1".to_owned(),"TEXCOORD_2"=>"uv2".to_owned(),"TEXCOORD_3"=>"uv3".to_owned(),
                n if n.starts_with('_')&&n.len()<=256=>n.to_owned(),
                _=>return Err(ImportError::UnsupportedFeature(format!("typed attribute {name}"))),
            };
            let idx=a.uint()?;let accessor=self.accessor(idx)?;let n=accessor.components;
            if (name=="POSITION"||name=="NORMAL")&&n!=3||name=="TANGENT"&&n!=4||name.starts_with("TEXCOORD_")&&n!=2||name=="COLOR_0"&&!matches!(n,3|4){return Err(ImportError::InvalidAttribute);}
            if matches!(name.as_str(),"POSITION"|"NORMAL"|"TANGENT"){self.quantized_attribute(name,&accessor,false)?;}
            if name.starts_with("TEXCOORD_")&&!(accessor.component==5126||matches!(accessor.component,5121|5123)&&accessor.normalized){self.quantized_attribute(name,&accessor,false)?;}
            if name=="COLOR_0"&&(!matches!(accessor.component,5126|5121|5123)||accessor.component!=5126&&!accessor.normalized){return Err(ImportError::InvalidAttribute);}
            self.account(accessor.count,n*4)?;
            let mut values:Vec<f32>=match n{
                1=>accessor.values::<1>()?.into_iter().flatten().collect(),
                2=>accessor.values::<2>()?.into_iter().flatten().collect(),
                3=>accessor.values::<3>()?.into_iter().flatten().collect(),
                4=>accessor.values::<4>()?.into_iter().flatten().collect(),
                _=>return Err(ImportError::Unsupported),
            };
            if name=="COLOR_0"&&values.iter().any(|&v|!unit(v)){return Err(ImportError::InvalidAttribute);}
            if matches!(name.as_str(),"NORMAL"|"TANGENT"){
                for row in values.chunks_exact_mut(n){
                    let direction=Vector3::new(row[0],row[1],row[2]);let len=direction.length();
                    if len<=0.0||!len.is_finite()||n==4&&row[3].abs()!=1.0{return Err(ImportError::InvalidAttribute);}
                    if accessor.component==5126{if (len-1.0).abs()>0.001{return Err(ImportError::InvalidAttribute);}}
                    else{row[..3].copy_from_slice(&(direction*(1.0/len)).to_array());}
                }
            }
            out.set_attribute(field,crate::BufferAttribute::<f32>::new(values,n,false).map_err(|_|ImportError::InvalidAttribute)?).map_err(|_|ImportError::InvalidAttribute)?;
        }
        let count=out.vertex_count().map_err(|_|ImportError::InvalidAttribute)?;
        if let Some(value)=p.get("targets"){
            let targets=value.array()?;if targets.is_empty()||targets.len()>256{return Err(ImportError::InvalidAttribute);}
            let mut semantics=std::collections::BTreeSet::new();
            for target in targets{
                for key in target.object()?.keys(){
                    if !matches!(key.as_str(),"POSITION"|"NORMAL"|"TANGENT"){return Err(ImportError::UnsupportedFeature(format!("morph target semantic {key}")));}
                    semantics.insert(key.clone());
                }
                if target.object()?.is_empty(){return Err(ImportError::InvalidAttribute);}
            }
            for semantic in semantics{
                let field=match semantic.as_str(){"POSITION"=>"position","NORMAL"=>"normal",_=>"tangent"};
                let size=if field=="tangent"{4}else{3};
                if !out.has_attribute(field){return Err(ImportError::InvalidAttribute);}
                let mut list=Vec::with_capacity(targets.len());
                for target in targets{
                    self.account(count,size*4)?;
                    let mut values=Vec::with_capacity(count*size);
                    if let Some(value)=target.get(&semantic){
                        let idx=value.uint()?;let a=self.accessor(idx)?;
                        if a.count!=count||a.components!=3{return Err(ImportError::InvalidAttribute);}self.quantized_attribute(&semantic,&a,true)?;
                        for delta in a.values::<3>()?{values.extend(delta);if size==4{values.push(0.0);}}
                    }else{values.resize(count*size,0.0);}
                    list.push(crate::BufferAttribute::<f32>::new(values,size,false).map_err(|_|ImportError::InvalidAttribute)?.into());
                }
                out.morph_attributes.insert(field.to_owned(),list);
            }
            out.morph_targets_relative=true;
        }
        let index=if let Some(i)=p.get("indices"){let a=self.accessor(i.uint()?)?;self.account(a.count,4)?;a.indices()?}else{self.account(count,4)?;(0..count as u32).collect()};
        let index=if mode==4{index}else{
            if index.len()<3{return Err(ImportError::InvalidAttribute);}
            self.account(index.len()-2,12)?;let mut tris=Vec::with_capacity((index.len()-2)*3);
            for i in 2..index.len(){let[a,b,c]=if mode==6{[index[0],index[i-1],index[i]]}else if i%2==0{[index[i-2],index[i-1],index[i]]}else{[index[i-1],index[i-2],index[i]]};if a!=b&&b!=c&&a!=c{tris.extend([a,b,c]);}}tris
        };
        if index.is_empty()||!index.len().is_multiple_of(3){return Err(ImportError::InvalidAttribute);}
        out.set_index(Some(index)).map_err(|_|ImportError::InvalidAttribute)?;
        out.validate().map_err(|_|ImportError::InvalidAttribute)?;
        let mut m=p.get("material").map_or_else(||Ok(MeshStandardMaterial{metalness:1.0,..Default::default()}),|j|self.material_at(j.uint()?))?;
        m.vertex_colors=out.has_attribute("color");
        for channel in m.maps.standard_channels(){let name=match channel{0=>"uv",1=>"uv1",2=>"uv2",_=>"uv3"};if !out.has_attribute(name){return Err(ImportError::InvalidAttribute);}}
        Ok((out,m))
    }
    /// Compact static mesh sharing an identical accessor layout across all
    /// primitives. COLOR_0 may be omitted per material, as in our exporter.
    /// Distinct vertex layouts require ordinary bounded expansion.
    fn shared_typed_batch_geometry(&mut self,primitives:&[Json])->Result<(crate::BufferGeometryData,Vec<MeshStandardMaterial>),ImportError>{
        if primitives.is_empty()||primitives.len()>256{return Err(ImportError::InvalidAttribute);}
        let mut common=None;let mut color_accessor=None;let mut base_index=0;
        for (i,p) in primitives.iter().enumerate(){
            require_absent(p,&["targets","extensions"])?;
            if uint(p,"mode",4)?!=4{return Err(ImportError::UnsupportedFeature("compact typed instance non-triangle-list primitive".into()));}
            let attrs=required(p,"attributes")?.object()?;
            let mut layout=std::collections::BTreeMap::new();
            for (name,value) in attrs{let accessor=value.uint()?;
                if name=="COLOR_0"{
                    if color_accessor.is_some_and(|old|old!=accessor){return Err(ImportError::UnsupportedFeature("compact typed instance different color accessors".into()));}
                    color_accessor=Some(accessor);base_index=i;
                }else{layout.insert(name.clone(),accessor);}
            }
            if let Some(previous)=&common{if previous!=&layout{return Err(ImportError::UnsupportedFeature("compact typed instance distinct vertex layouts".into()));}}else{common=Some(layout);}
        }
        let (mut geometry,base_material)=self.typed_geometry(&primitives[base_index])?;
        let mut base_indices=geometry.index.take().ok_or(ImportError::InvalidAttribute)?;
        let count=geometry.vertex_count().map_err(|_|ImportError::InvalidAttribute)?;
        let mut indices=Vec::new();let mut materials=Vec::with_capacity(primitives.len());
        for(i,p)in primitives.iter().enumerate(){
            let ids=if i==base_index{std::mem::take(&mut base_indices)}else if let Some(a)=p.get("indices"){
                let accessor=self.accessor(a.uint()?)?;self.account(accessor.count,4)?;accessor.indices()?
            }else{self.account(count,4)?;(0..u32::try_from(count).map_err(|_|ImportError::TooLarge)?).collect()};
            if ids.is_empty()||!ids.len().is_multiple_of(3)||ids.iter().any(|&v|v as usize>=count){return Err(ImportError::InvalidAttribute);}
            let mut material=if i==base_index{base_material.clone()}else{p.get("material").map_or_else(||Ok(MeshStandardMaterial{metalness:1.0,..Default::default()}),|v|self.material_at(v.uint()?))?};
            material.vertex_colors=required(p,"attributes")?.get("COLOR_0").is_some();
            for channel in material.maps.standard_channels(){let field=match channel{0=>"uv",1=>"uv1",2=>"uv2",_=>"uv3"};if !geometry.has_attribute(field){return Err(ImportError::InvalidAttribute);}}
            let start=indices.len();let len=ids.len();
            if start.checked_add(len).is_none_or(|v|v>16_777_216){return Err(ImportError::TooLarge);}
            self.account(len,4)?;indices.extend(ids);
            geometry.groups.push(crate::GeometryGroup{start,count:len,material_index:materials.len()});materials.push(material);
        }
        geometry.set_index(Some(indices)).map_err(|_|ImportError::InvalidAttribute)?;
        geometry.validate().map_err(|_|ImportError::InvalidAttribute)?;
        Ok((geometry,materials))
    }
    fn combine_typed(&mut self,parts:Vec<(crate::BufferGeometryData,MeshStandardMaterial)>)->Result<Option<crate::TypedMesh>,ImportError>{
        if parts.is_empty(){return Err(ImportError::InvalidAttribute);}
        let layout:Vec<_>=parts[0].0.attributes.iter().map(|(k,a)|(k.clone(),a.item_size())).collect();
        if parts.iter().any(|(g,_)|g.attributes.len()!=layout.len()||layout.iter().any(|(k,n)|g.attributes.get(k).is_none_or(|a|a.item_size()!=*n))){return Ok(None);}
        let morph_layout:Vec<_>=parts[0].0.morph_attributes.iter().map(|(k,list)|(k.clone(),list.len(),list.first().map_or(0,|a|a.item_size()))).collect();
        if parts.iter().any(|(g,_)|g.morph_attributes.len()!=morph_layout.len()||morph_layout.iter().any(|(k,n,size)|g.morph_attributes.get(k).is_none_or(|list|list.len()!=*n||list.iter().any(|a|a.item_size()!=*size)))){return Ok(None);}
        let mut geometry=crate::BufferGeometryData::new();geometry.morph_targets_relative=!morph_layout.is_empty();let mut materials=Vec::new();
        let mut raw_morph:std::collections::BTreeMap<String,Vec<Vec<f32>>>=morph_layout.iter().map(|(k,n,_)|(k.clone(),vec![Vec::new();*n])).collect();
        let mut vertices=0usize;let mut indices=Vec::new();let mut raw:std::collections::BTreeMap<String,Vec<f32>>=layout.iter().map(|(k,_)|(k.clone(),Vec::new())).collect();
        for (g,m) in parts{
            let n=g.vertex_count().map_err(|_|ImportError::InvalidAttribute)?;
            let index=g.index.ok_or(ImportError::InvalidAttribute)?;let start=indices.len();
            self.account(n,layout.iter().map(|(_,n)|*n).sum::<usize>()*4)?;
            for (k,a) in g.attributes{let crate::AttributeData::F32(a)=a else{return Err(ImportError::InvalidAttribute);};raw.get_mut(&k).ok_or(ImportError::InvalidAttribute)?.extend_from_slice(a.array());}
            for(k,list)in g.morph_attributes{
                let dst=raw_morph.get_mut(&k).ok_or(ImportError::InvalidAttribute)?;
                for(a,dst)in list.into_iter().zip(dst.iter_mut()){
                    let crate::AttributeData::F32(a)=a else{return Err(ImportError::InvalidAttribute);};self.account(n,a.item_size()*4)?;dst.extend_from_slice(a.array());
                }
            }
            for i in index{indices.push(i.checked_add(u32::try_from(vertices).map_err(|_|ImportError::TooLarge)?).ok_or(ImportError::TooLarge)?);}
            geometry.groups.push(crate::GeometryGroup{start,count:indices.len()-start,material_index:materials.len()});materials.push(m);vertices=vertices.checked_add(n).filter(|&n|n<=1_000_000).ok_or(ImportError::TooLarge)?;
        }
        for(k,n)in layout{geometry.set_attribute(k.clone(),crate::BufferAttribute::<f32>::new(raw.remove(&k).ok_or(ImportError::InvalidAttribute)?,n,false).map_err(|_|ImportError::InvalidAttribute)?).map_err(|_|ImportError::InvalidAttribute)?;}
        for(k,_,size)in morph_layout{
            let list=raw_morph.remove(&k).ok_or(ImportError::InvalidAttribute)?.into_iter().map(|v|crate::BufferAttribute::<f32>::new(v,size,false).map(Into::into).map_err(|_|ImportError::InvalidAttribute)).collect::<Result<Vec<crate::AttributeData>,_>>()?;
            geometry.morph_attributes.insert(k,list);
        }
        geometry.set_index(Some(indices)).map_err(|_|ImportError::InvalidAttribute)?;
        crate::TypedMesh::new(geometry,materials).map(Some).map_err(|_|ImportError::InvalidAttribute)
    }
    fn apply_morph_weights(node:&mut Node,weights:Option<&[f32]>,names:Option<&[String]>)->Result<(),ImportError>{
        if let Node::Additional(a)=node{if let crate::AdditionalObject::TypedMesh(mesh)=a.as_mut(){
            if let Some(weights)=weights{mesh.set_morph_weights(weights).map_err(|_|ImportError::InvalidAttribute)?;}
            if let Some(names)=names{mesh.set_morph_target_names(names).map_err(|_|ImportError::InvalidAttribute)?;}
            return Ok(());
        }}
        if weights.is_some_and(|v|!v.is_empty())||names.is_some_and(|v|!v.is_empty()){return Err(ImportError::InvalidAttribute);}Ok(())
    }
    fn primitive(&mut self,p:&Json)->Result<Node,ImportError>{
        let mode=uint(p,"mode",4)?;
        if matches!(mode,4|5|6){
            if self.needs_typed(p)?{let(g,m)=self.typed_geometry(p)?;return crate::TypedMesh::new(g,vec![m]).map(Into::into).map_err(|_|ImportError::InvalidAttribute);}
            let(g,m)=self.geometry(p)?;return Ok(Mesh::new(g,m).into());
        }
        if mode>3{return Err(ImportError::UnsupportedFeature(format!("primitive mode {mode}")));}
        require_absent(p,&["targets","extensions"])?;
        let attrs=required(p,"attributes")?;
        for k in attrs.object()?.keys(){if k!="POSITION"&&k!="COLOR_0"&&k!="TEXCOORD_0"{return Err(ImportError::UnsupportedFeature(format!("attribute {k}")));}}
        let position_index=required(attrs,"POSITION")?.uint()?;
        let position_accessor=self.accessor(position_index)?;self.quantized_attribute("POSITION",&position_accessor,false)?;
        let positions:Vec<_>=self.floats::<3>(position_index)?.into_iter().map(v3).collect();
        let (colors,alpha)=if let Some(c)=attrs.get("COLOR_0"){self.linear_colors(c.uint()?)?}else{(Vec::new(),Vec::new())};
        if !colors.is_empty()&&colors.len()!=positions.len(){return Err(ImportError::InvalidAttribute);}
        let indices=if let Some(a)=p.get("indices"){let a=self.accessor(a.uint()?)?;self.account(a.count,4)?;a.indices()?}else{self.account(positions.len(),4)?;(0..positions.len() as u32).collect()};
        if indices.is_empty()||indices.iter().any(|&i|i as usize>=positions.len()){return Err(ImportError::InvalidAttribute);}
        let mut mat=p.get("material").map_or_else(||Ok(MeshStandardMaterial::default()),|i|self.material_at(i.uint()?))?;
        let mut unsupported=mat.maps.clone();unsupported.map=None;
        if unsupported.has_any(){return Err(ImportError::UnsupportedFeature("line/point textures".into()));}
        let uv=if let Some(a)=attrs.get("TEXCOORD_0"){
                let accessor=self.accessor(a.uint()?)?;
                if !matches!(accessor.component,5126|5121|5123)||accessor.component!=5126&&!accessor.normalized||accessor.count!=positions.len(){return Err(ImportError::InvalidAttribute);}
                self.floats::<2>(a.uint()?)?.into_iter().map(|[x,y]|Vector2::new(x,y)).collect::<Vec<_>>()
            }else{Vec::new()};
            if mat.maps.map.as_ref().is_some_and(|map|map.channel!=0||uv.is_empty()){return Err(ImportError::UnsupportedFeature("line/point baseColorTexture requires TEXCOORD_0".into()));}
        if mode==0{
            self.account(indices.len(),24+(if alpha.is_empty(){0}else{4})+(if uv.is_empty(){0}else{8}))?;
            mat.model=crate::MaterialModel::Points{size:1.0,size_attenuation:false};mat.vertex_colors=!colors.is_empty();
            let geometry=crate::PointsGeometry{positions:indices.iter().map(|&i|positions[i as usize]).collect(),colors:if colors.is_empty(){Vec::new()}else{indices.iter().map(|&i|colors[i as usize]).collect()}};
            let mut points=crate::Points::new(geometry,mat).map_err(|_|ImportError::InvalidAttribute)?;
            if !alpha.is_empty(){points.set_vertex_alpha(indices.iter().map(|&i|alpha[i as usize]).collect()).map_err(|_|ImportError::InvalidAttribute)?;}
            if !uv.is_empty(){points.set_uvs(indices.iter().map(|&i|uv[i as usize]).collect()).map_err(|_|ImportError::InvalidAttribute)?;}
            return Ok(points.into());
        }
        mat.model=crate::MaterialModel::LineBasic{linewidth:1.0};mat.vertex_colors=!colors.is_empty();
        let pairs=if mode==1{if !indices.len().is_multiple_of(2){return Err(ImportError::InvalidAttribute);}indices}else{
            if indices.len()<2 || mode==2&&indices.len()<3{return Err(ImportError::InvalidAttribute);}
            self.account(indices.len(),8)?;
            let mut pairs=Vec::with_capacity(indices.len()*2);
            for edge in indices.windows(2){pairs.extend_from_slice(edge);}
            if mode==2{pairs.extend([indices[indices.len()-1],indices[0]]);}pairs
        };
        let mut line=crate::LineSegments::new(crate::LineGeometry{positions,indices:pairs},mat).map_err(|_|ImportError::InvalidAttribute)?;
        line.set_colors(colors).map_err(|_|ImportError::InvalidAttribute)?;line.set_vertex_alpha(alpha).map_err(|_|ImportError::InvalidAttribute)?;line.set_uvs(uv).map_err(|_|ImportError::InvalidAttribute)?;Ok(line.into())
    }
    /// Static EXT_mesh_gpu_instancing transforms. No GPU submission is
    /// implied; ordinary primitives retain one geometry with matrix instances.
    fn instance_matrices(&mut self,extension:&Json)->Result<Vec<crate::Matrix4>,ImportError>{
        for key in extension.object()?.keys(){if key!="attributes"{return Err(ImportError::UnsupportedFeature(key.clone()));}}
        let attrs=required(extension,"attributes")?.object()?;
        if attrs.is_empty(){return Err(ImportError::InvalidAttribute);}
        let mut count=None;
        for (name,index) in attrs{
            let a=self.accessor(index.uint()?)?;
            let accepted=match name.as_str(){
                "TRANSLATION"|"SCALE"=>a.components==3&&a.component==5126&&!a.normalized,
                "ROTATION"=>a.components==4&&(a.component==5126&&!a.normalized||matches!(a.component,5120|5122)&&a.normalized),
                _=>return Err(ImportError::UnsupportedFeature(format!("instance attribute {name}"))),
            };
            if !accepted||a.count==0||a.count>100_000||count.is_some_and(|v|v!=a.count){return Err(ImportError::InvalidAttribute);}
            count=Some(a.count);
        }
        let n=count.ok_or(ImportError::InvalidAttribute)?;
        self.account(n,std::mem::size_of::<crate::Matrix4>()+std::mem::size_of::<[f32;10]>())?;
        let values3=|key:&str|->Result<Option<Vec<[f32;3]>>,ImportError>{
            attrs.get(key).map(|v|self.accessor(v.uint()?)?.values::<3>()).transpose()
        };
        let translations=values3("TRANSLATION")?;let scales=values3("SCALE")?;
        let rotations=attrs.get("ROTATION").map(|v|->Result<_,ImportError>{let a=self.accessor(v.uint()?)?;let tolerance=if a.component==5120{0.02}else{0.001};Ok((a.values::<4>()?,tolerance))}).transpose()?;
        let mut result=Vec::with_capacity(n);
        for i in 0..n{
            let translation=translations.as_ref().map_or(Vector3::ZERO,|v|v3(v[i]));
            let scale=scales.as_ref().map_or(Vector3::ONE,|v|v3(v[i]));
            let q=if let Some((values,tolerance))=&rotations{
                let [x,y,z,w]=values[i];let q=Quaternion{x,y,z,w};let norm=q.dot(q).sqrt();
                if !norm.is_finite()||norm<=0.0||(norm-1.0).abs()>*tolerance{return Err(ImportError::InvalidAttribute);}
                q.normalized()
            }else{Quaternion::default()};
            let m=crate::Matrix4::from_trs(translation,q,scale);
            if m.elements.iter().any(|x|!x.is_finite()){return Err(ImportError::InvalidAttribute);}
            result.push(m);
        }
        Ok(result)
    }
    fn instanced_node(&mut self,node:&Json,extension:&Json,obj:Object3D,children:&[Json],depth:u8)->Result<Node,ImportError>{
        if node.get("camera").is_some()||node.get("extras").and_then(|v|v.get("lutinrsLight")).is_some(){return Err(ImportError::UnsupportedFeature("instancing on camera/light".into()));}
        if node.get("extensions").ok_or(ImportError::InvalidAttribute)?.object()?.len()!=1{return Err(ImportError::UnsupportedFeature("combined instanced node extensions".into()));}
        let matrices=self.instance_matrices(extension)?;
        let mesh=array(self.doc,"meshes")?.get(required(node,"mesh")?.uint()?).ok_or(ImportError::InvalidReference)?;
        require_absent(mesh,&["extensions"])?;
        let primitives=required(mesh,"primitives")?.array()?;
        if primitives.is_empty()||primitives.len()>256{return Err(ImportError::InvalidScene);}
        let weights=node.get("weights").or_else(||mesh.get("weights")).map(|v|->Result<Vec<f32>,ImportError>{
            let a=v.array()?;if a.len()>256{return Err(ImportError::TooLarge);}a.iter().map(number).collect()
        }).transpose()?;
        let names=mesh.get("extras").and_then(|v|v.get("targetNames")).map(|v|->Result<Vec<String>,ImportError>{
            let a=v.array()?;if a.len()>256{return Err(ImportError::TooLarge);}
            a.iter().map(|v|{let s=v.string()?;if s.is_empty()||s.len()>4096{return Err(ImportError::InvalidAttribute);}Ok(s.to_owned())}).collect()
        }).transpose()?;
        let mut typed=false;for p in primitives{typed|=self.needs_typed(p)?;}
        if children.is_empty()&&(typed||primitives.len()>1)&&weights.is_none()&&names.is_none()&&primitives.iter().all(|p|p.get("targets").is_none()){
            match self.shared_typed_batch_geometry(primitives){
                Ok((geometry,materials))=>{
                    self.account(matrices.len(),std::mem::size_of::<Object3D>())?;
                    let mut batch=crate::TypedInstancedMesh::new(std::sync::Arc::new(geometry),materials,matrices.len()).map_err(|_|ImportError::InvalidAttribute)?;
                    batch.object=obj;for(i,m)in matrices.into_iter().enumerate(){batch.set_matrix_at(i,m).map_err(|_|ImportError::InvalidAttribute)?;}return Ok(batch.into());
                },
                Err(ImportError::UnsupportedFeature(reason)) if matches!(reason.as_str(),"compact typed instance non-triangle-list primitive"|"compact typed instance different color accessors"|"compact typed instance distinct vertex layouts")=>{},
                Err(e)=>return Err(e),
            }
        }
        let mut group=Group::new();
        for primitive in primitives{
            if !matches!(uint(primitive,"mode",4)?,4|5|6){return Err(ImportError::UnsupportedFeature("instanced nontriangle primitive".into()));}
            if self.needs_typed(primitive)?{
                // Retain each distinct typed primitive as a native shared
                // batch rather than cloning its vertex attributes per instance.
                let (geometry,material)=self.typed_geometry(primitive)?;
                self.account(matrices.len(),std::mem::size_of::<Object3D>())?;
                if let Some(w)=&weights{self.account(matrices.len(),w.len().checked_mul(4).ok_or(ImportError::TooLarge)?)?;}
                let mut batch=crate::TypedInstancedMesh::new(std::sync::Arc::new(geometry),vec![material],matrices.len()).map_err(|_|ImportError::InvalidAttribute)?;
                if let Some(names)=&names{
                    if names.len()!=batch.geometry.morph_target_count()||names.iter().collect::<std::collections::BTreeSet<_>>().len()!=names.len(){return Err(ImportError::InvalidAttribute);}
                    batch.morph_target_names=names.clone();
                }
                for (i,m) in matrices.iter().copied().enumerate(){
                    batch.set_matrix_at(i,m).map_err(|_|ImportError::InvalidAttribute)?;
                    if let Some(weights)=&weights{batch.set_morph_at(i,weights).map_err(|_|ImportError::InvalidAttribute)?;}
                }
                if primitives.len()==1&&children.is_empty(){batch.object=obj;return Ok(batch.into());}
                batch.name=name(mesh)?;group.add(batch);
            }else{
                if weights.as_ref().is_some_and(|v|!v.is_empty())||names.as_ref().is_some_and(|v|!v.is_empty()){return Err(ImportError::InvalidAttribute);}
                let (geometry,material)=self.geometry(primitive)?;
                self.account(matrices.len(),std::mem::size_of::<Object3D>())?;
                let mut batch=crate::InstancedMesh::try_new(geometry,material,matrices.len())?;
                for (i,m) in matrices.iter().copied().enumerate(){batch.set_matrix_at(i,m).map_err(|_|ImportError::InvalidAttribute)?;}
                if primitives.len()==1&&children.is_empty(){batch.object=obj;return Ok(batch.into());}
                batch.name=name(mesh)?;group.add(batch);
            }
        }
        group.object=obj;
        for child in children{group.add(self.node(child.uint()?,depth+1)?);}
        Ok(group.into())
    }
    fn node(&mut self, index: usize, depth: u8) -> Result<Node, ImportError> {
        if depth >= 128 {
            return Err(ImportError::TooLarge);
        }
        let visited = self
            .visited
            .get_mut(index)
            .ok_or(ImportError::InvalidReference)?;
        if *visited {
            return Err(ImportError::InvalidScene);
        }
        *visited = true;
        let doc = self.doc;
        let node = array(doc, "nodes")?
            .get(index)
            .ok_or(ImportError::InvalidReference)?;
        if let Some(count)=self.bundle_nodes{
            let next=count.checked_add(1).filter(|&n|n<=100_000).ok_or(ImportError::TooLarge)?;
            self.bundle_nodes=Some(next);
            self.account(1,std::mem::size_of::<Node>())?;
            if let Some(name)=node.get("name"){self.account(name.string()?.len(),1)?;}
        }
        let obj = object(node)?;
        if self.bundle_nodes.is_some(){
            for(key,value)in &obj.user_data{self.account(key.len(),1)?;self.account(value.len(),1)?;}
        }
        let children = array(node, "children")?;
        if let Some(extension)=node.get("extensions").and_then(|v|v.get("EXT_mesh_gpu_instancing")){
            return self.instanced_node(node,extension,obj,children,depth);
        }
        if let Some(light) = read_light(node, doc, obj.clone())? {
            if !children.is_empty() || node.get("mesh").is_some() {
                return Err(ImportError::UnsupportedFeature("light with children or mesh".into()));
            }
            return Ok(Node::Light(light));
        }
        if let Some(index) = node.get("camera") {
            if !children.is_empty() || node.get("mesh").is_some() {
                return Err(ImportError::UnsupportedFeature("camera with children or mesh".into()));
            }
            let c = array(doc, "cameras")?.get(index.uint()?).ok_or(ImportError::InvalidReference)?;
            return match required(c, "type")?.string()? {
                "perspective" => {
                    let p = required(c, "perspective")?;
                    let yfov = number(required(p, "yfov")?)?;
                    let near = number(required(p, "znear")?)?;
                    let far = p.get("zfar").ok_or_else(|| ImportError::UnsupportedFeature("infinite camera far plane".into())).and_then(number)?;
                    let mut camera = PerspectiveCamera::try_new(yfov.to_degrees(), float(p,"aspectRatio",1.0)?, near, far).map_err(|_|ImportError::InvalidAttribute)?;
                    camera.camera.object=obj;Ok(camera.into())
                }
                "orthographic" => {
                    let p=required(c,"orthographic")?;
                    let x=number(required(p,"xmag")?)?;let y=number(required(p,"ymag")?)?;
                    let near=number(required(p,"znear")?)?;let far=number(required(p,"zfar")?)?;
                    let mut camera=OrthographicCamera::try_new(-x,x,y,-y,near,far).map_err(|_|ImportError::InvalidAttribute)?;
                    camera.camera.object=obj;Ok(camera.into())
                }
                kind=>Err(ImportError::UnsupportedFeature(kind.to_owned())),
            };
        }
        let mut group = Group::new();
        if let Some(m) = node.get("mesh") {
            let mesh = array(doc, "meshes")?
                .get(m.uint()?)
                .ok_or(ImportError::InvalidReference)?;
            require_absent(mesh, &["extensions"])?;
            let weights=node.get("weights").or_else(||mesh.get("weights")).map(|v|->Result<Vec<f32>,ImportError>{
                let a=v.array()?;if a.len()>256{return Err(ImportError::TooLarge);}a.iter().map(number).collect()
            }).transpose()?;
            let target_names=mesh.get("extras").and_then(|v|v.get("targetNames")).map(|v|->Result<Vec<String>,ImportError>{
                let a=v.array()?;if a.len()>256{return Err(ImportError::TooLarge);}
                a.iter().map(|v|{let name=v.string()?;if name.is_empty()||name.len()>4096{return Err(ImportError::InvalidAttribute);}Ok(name.to_owned())}).collect()
            }).transpose()?;
            let primitives = required(mesh, "primitives")?.array()?;
            if primitives.is_empty() {
                return Err(ImportError::InvalidScene);
            }
            let triangle_modes=primitives.iter().all(|p|uint(p,"mode",4).is_ok_and(|m|matches!(m,4|5|6)));
            let mut any_typed=false;for p in primitives{if self.needs_typed(p)?{any_typed=true;}}
            if primitives.len()>1&&triangle_modes&&any_typed{
                let mut parts=Vec::with_capacity(primitives.len());for p in primitives{parts.push(self.typed_geometry(p)?);}
                if let Some(mut multi)=self.combine_typed(parts)?{
                    if let Some(w)=weights.as_deref(){multi.set_morph_weights(w).map_err(|_|ImportError::InvalidAttribute)?;}
                    if let Some(names)=target_names.as_deref(){multi.set_morph_target_names(names).map_err(|_|ImportError::InvalidAttribute)?;}
                    if children.is_empty(){multi.object=obj;return Ok(multi.into());}multi.name=name(mesh)?;group.add(multi);
                }else{
                    // Incompatible attribute layouts cannot share one typed
                    // indexed mesh, retain separate authored primitive nodes.
                    for p in primitives{let mut child=self.primitive(p)?;Self::apply_morph_weights(&mut child,weights.as_deref(),target_names.as_deref())?;child.object_mut().name=name(mesh)?;group.add(child);}
                }
            }else if primitives.len()>1&&triangle_modes{
                if weights.as_ref().is_some_and(|w|!w.is_empty())||target_names.as_ref().is_some_and(|w|!w.is_empty()){return Err(ImportError::InvalidAttribute);}
                let mut parts=Vec::with_capacity(primitives.len());
                for p in primitives{let(g,m)=self.geometry(p)?;parts.push(crate::MeshPrimitive::new(g,m));}
                let mut multi=crate::MultiMesh::new(parts).map_err(|_|ImportError::InvalidAttribute)?;
                if children.is_empty(){multi.object=obj;return Ok(multi.into());}
                // A mesh with child nodes is represented as a transform group
                // containing one identity-local mesh plus the original children.
                multi.name=name(mesh)?;group.add(multi);
            }else if primitives.len() == 1 && children.is_empty() {
                let mut primitive=self.primitive(&primitives[0])?;
                Self::apply_morph_weights(&mut primitive,weights.as_deref(),target_names.as_deref())?;
                *primitive.object_mut()=obj;
                return Ok(primitive);
            }
            else {
                let mesh_name = name(mesh)?;
                for p in primitives {
                    let mut primitive=self.primitive(p)?;
                    Self::apply_morph_weights(&mut primitive,weights.as_deref(),target_names.as_deref())?;
                    primitive.object_mut().name=mesh_name.clone();
                    group.add(primitive);
                }
            }
        }
        group.object = obj;
        for c in children {
            group.add(self.node(c.uint()?, depth + 1)?);
        }
        Ok(group.into())
    }
}

/// Read bounded embedded static GLB 2.0 scenes. Indexed triangles, line and
/// point modes, f32 vertex data, checked affine transforms, cameras/punctual
/// lights, and embedded RGB/RGBA8 PNG PBR resources are supported. Shared
/// nodes become independent owned meshes; textures share immutable Arc data.
/// Sparse overlays and normalized UV/color are supported; quantized positions,
/// nonopaque vertex alpha, external URIs, skins/animation and unsupported
/// material modes/resources return explicit errors. Rotations use XYZ Euler.
const MESHOPT:&str="EXT_meshopt_compression";
fn meshopt_flags(doc:&Json)->Result<(bool,bool),ImportError>{
    let required=array(doc,"extensionsRequired")?.iter().any(|v|v.string().ok()==Some(MESHOPT));
    let used=array(doc,"extensionsUsed")?.iter().any(|v|v.string().ok()==Some(MESHOPT));
    Ok((required||used,required))
}
fn meshopt_fallback(buffer:&Json,enabled:bool)->Result<bool,ImportError>{
    let Some(ext)=buffer.get("extensions")else{return Ok(false);};
    if !enabled{return Err(ImportError::UnsupportedFeature("buffer extensions".into()));}
    let mut fallback=false;
    for (key,e) in ext.object()?{
        if key!=MESHOPT{return Err(ImportError::UnsupportedFeature(key.clone()));}
        fallback=e.get("fallback").map_or(Ok(false),Json::boolean)?;
    }
    Ok(fallback)
}
/// Expand compressed local views into independent owned byte buffers. Parent
/// offsets are retained modulo 4 so the ordinary accessor alignment checks
/// do not accidentally admit an invalid original vertex/component layout.
fn resolve_meshopt(
    doc:&mut Json,raw:&[Option<&[u8]>],enabled:bool,required_compression:bool,
)->Result<Vec<Vec<u8>>,ImportError>{
    if !enabled{return Ok(Vec::new());}
    let definitions=array(doc,"buffers")?;
    if definitions.len()!=raw.len()||definitions.len()>4096{return Err(ImportError::InvalidReference);}
    let mut lengths=Vec::with_capacity(raw.len());let mut fallback=Vec::with_capacity(raw.len());
    let mut total=0usize;
    for (i,b) in definitions.iter().enumerate(){
        let n=required(b,"byteLength")?.uint()?;
        lengths.push(n);fallback.push(meshopt_fallback(b,true)?);
        if let Some(data)=raw[i]{
            if data.len()!=n{return Err(ImportError::InvalidContainer);}
            total=total.checked_add(n).filter(|&n|n<=MAX_BYTES).ok_or(ImportError::TooLarge)?;
        }else if !required_compression&&!fallback[i]{return Err(ImportError::InvalidReference);}
    }
    let Json::Object(root)=doc else{return Err(ImportError::InvalidJson);};
    let mut decoded=Vec::<Vec<u8>>::new();
    if let Some(views)=root.get_mut("bufferViews"){
        let Json::Array(views)=views else{return Err(ImportError::InvalidJson);};
        if views.len()>100_000{return Err(ImportError::TooLarge);}
        for view in views{
            let parent_index=required(view,"buffer")?.uint()?;
            let parent_offset=uint(view,"byteOffset",0)?;
            let parent_length=required(view,"byteLength")?.uint()?;
            if parent_offset.checked_add(parent_length).is_none_or(|end|lengths.get(parent_index).is_none_or(|&n|end>n)){
                return Err(ImportError::InvalidReference);
            }
            let parent_stride=view.get("byteStride").map(Json::uint).transpose()?;
            let Json::Object(view)=view else{return Err(ImportError::InvalidJson);};
            let (compression,empty)=if let Some(ext)=view.get_mut("extensions"){
                let Json::Object(ext)=ext else{return Err(ImportError::InvalidJson);};
                let c=ext.remove(MESHOPT);(c,ext.is_empty())
            }else{(None,false)};
            let Some(c)=compression else{
                if fallback[parent_index]||raw[parent_index].is_none(){return Err(ImportError::InvalidReference);}
                continue;
            };
            let index=required(&c,"buffer")?.uint()?;
            if fallback.get(index).copied()!=Some(false){return Err(ImportError::InvalidReference);}
            let input=raw.get(index).copied().flatten().ok_or(ImportError::InvalidReference)?;
            let offset=uint(&c,"byteOffset",0)?;let length=required(&c,"byteLength")?.uint()?;
            let bytes=input.get(offset..offset.checked_add(length).ok_or(ImportError::TooLarge)?).ok_or(ImportError::InvalidReference)?;
            let stride=required(&c,"byteStride")?.uint()?;let count=required(&c,"count")?.uint()?;
            if stride.checked_mul(count)!=Some(parent_length)||parent_stride.is_some_and(|s|s!=stride){
                return Err(ImportError::InvalidAttribute);
            }
            let mode=match required(&c,"mode")?.string()?{
                "ATTRIBUTES"=>crate::MeshoptMode::Attributes,
                "TRIANGLES"=>crate::MeshoptMode::Triangles,
                "INDICES"=>crate::MeshoptMode::Indices,
                _=>return Err(ImportError::UnsupportedFeature("meshopt compression mode".into())),
            };
            let filter=match c.get("filter").map_or(Ok("NONE"),Json::string)?{
                "NONE"=>crate::MeshoptFilter::None,
                "OCTAHEDRAL"=>crate::MeshoptFilter::Octahedral,
                "QUATERNION"=>crate::MeshoptFilter::Quaternion,
                "EXPONENTIAL"=>crate::MeshoptFilter::Exponential,
                _=>return Err(ImportError::UnsupportedFeature("meshopt compression filter".into())),
            };
            let pad=parent_offset%4;
            total=total.checked_add(parent_length).and_then(|n|n.checked_add(pad)).filter(|&n|n<=MAX_BYTES).ok_or(ImportError::TooLarge)?;
            if decoded.len()+raw.len()>=4096{return Err(ImportError::TooLarge);}
            let bytes=crate::decode_meshopt(bytes,count,stride,mode,filter).map_err(|e|match e{
                crate::MeshoptError::TooLarge=>ImportError::TooLarge,
                crate::MeshoptError::UnsupportedVersion(v)=>ImportError::UnsupportedFeature(format!("meshopt bitstream version {v}")),
                _=>ImportError::InvalidAttribute,
            })?;
            let index=raw.len()+decoded.len();
            let bytes=if pad==0{bytes}else{
                let mut target=Vec::new();target.try_reserve_exact(pad+bytes.len()).map_err(|_|ImportError::TooLarge)?;
                target.resize(pad,0);target.extend(bytes);target
            };
            decoded.push(bytes);
            view.insert("buffer".into(),Json::Number(index as f64));
            view.insert("byteOffset".into(),Json::Number(pad as f64));
            if empty{view.remove("extensions");}
        }
    }
    // These private buffers belong to the already-parsed document only.
    // Original parent lengths remain valid for any ordinary fallback views.
    if !decoded.is_empty(){
        let Some(Json::Array(buffers))=root.get_mut("buffers")else{return Err(ImportError::InvalidJson);};
        for bytes in &decoded{
            let mut b=std::collections::BTreeMap::new();b.insert("byteLength".into(),Json::Number(bytes.len() as f64));
            buffers.push(Json::Object(b));
        }
    }
    for key in ["extensionsUsed","extensionsRequired"]{
        if let Some(value)=root.get_mut(key){
            let Json::Array(entries)=value else{return Err(ImportError::InvalidJson);};
            if entries.iter().any(|e|e.string().is_err()){return Err(ImportError::InvalidJson);}
            entries.retain(|e|e.string().ok()!=Some(MESHOPT));
        }
    }
    Ok(decoded)
}
const MATERIAL_VARIANTS:&str="KHR_materials_variants";

fn variant_names(doc:&Json)->Result<Vec<String>,ImportError>{
    if required(required(doc,"asset")?,"version")?.string()? != "2.0"{return Err(ImportError::Unsupported);}
    let Some(ext)=doc.get("extensions").and_then(|e|e.get(MATERIAL_VARIANTS))else{return Ok(Vec::new());};
    let values=required(ext,"variants")?.array()?;
    if values.is_empty()||values.len()>4096{return Err(ImportError::InvalidAttribute);}
    let mut result=Vec::with_capacity(values.len());
    for v in values{
        let name=required(v,"name")?.string()?;
        if name.len()>4096{return Err(ImportError::TooLarge);}
        result.push(name.to_owned());
    }
    Ok(result)
}

/// Resolve one authored material variant at import time, or retain the
/// primitive default if unmapped. Validate all mapping indices first and
/// remove this handled extension from the private parsed document so the
/// normal strict geometry/material path remains the only importer.
fn resolve_material_variant(doc:&mut Json,active:Option<usize>)->Result<(),ImportError>{
    let names=variant_names(doc)?;
    if active.is_some_and(|n|n>=names.len()){return Err(ImportError::InvalidReference);}
    if names.is_empty(){return Ok(());}
    let count=array(doc,"materials")?.len();
    let Json::Object(root)=doc else{return Err(ImportError::InvalidJson);};
    let mut work=0usize;
    if let Some(meshes)=root.get_mut("meshes"){
        let Json::Array(meshes)=meshes else{return Err(ImportError::InvalidJson);};
        for mesh in meshes{
            let Json::Object(mesh)=mesh else{return Err(ImportError::InvalidJson);};
            let Some(Json::Array(primitives))=mesh.get_mut("primitives") else{return Err(ImportError::InvalidJson);};
            for p in primitives{
                let Json::Object(p)=p else{return Err(ImportError::InvalidJson);};
                let mut material=None;
                let mut empty=false;
                if let Some(extensions)=p.get_mut("extensions"){
                    let Json::Object(extensions)=extensions else{return Err(ImportError::InvalidJson);};
                    if let Some(ext)=extensions.remove(MATERIAL_VARIANTS){
                        if names.is_empty(){return Err(ImportError::InvalidReference);}
                        let maps=required(&ext,"mappings")?.array()?;
                        if maps.is_empty()||maps.len()>names.len(){return Err(ImportError::InvalidAttribute);}
                        let mut seen=vec![false;names.len()];
                        work=work.checked_add(names.len()).filter(|&n|n<=16_000_000).ok_or(ImportError::TooLarge)?;
                        for mapping in maps{
                            let index=required(mapping,"material")?.uint()?;
                            if index>=count{return Err(ImportError::InvalidReference);}
                            let variants=required(mapping,"variants")?.array()?;
                            if variants.is_empty()||variants.len()>names.len(){return Err(ImportError::InvalidAttribute);}
                            work=work.checked_add(variants.len()).filter(|&n|n<=16_000_000).ok_or(ImportError::TooLarge)?;
                            for v in variants{
                                let index_variant=v.uint()?;
                                let value=seen.get_mut(index_variant).ok_or(ImportError::InvalidReference)?;
                                if *value{return Err(ImportError::InvalidAttribute);}
                                *value=true;
                                if active==Some(index_variant){material=Some(index);}
                            }
                        }
                        empty=extensions.is_empty();
                    }
                }
                if empty{p.remove("extensions");}
                if let Some(index)=material{p.insert("material".into(),Json::Number(index as f64));}
            }
        }
    }
    // Leave all additional extensions intact for the existing strict parser.
    let mut empty=false;
    if let Some(e)=root.get_mut("extensions"){
        let Json::Object(e)=e else{return Err(ImportError::InvalidJson);};
        if e.remove(MATERIAL_VARIANTS).is_some(){empty=e.is_empty();}
    }
    if empty{root.remove("extensions");}
    for key in ["extensionsUsed","extensionsRequired"]{
        if let Some(value)=root.get_mut(key){
            let Json::Array(entries)=value else{return Err(ImportError::InvalidJson);};
            if entries.iter().any(|e|e.string().is_err()){return Err(ImportError::InvalidJson);}
            if names.is_empty()&&entries.iter().any(|e|e.string().ok()==Some(MATERIAL_VARIANTS)){
                return Err(ImportError::InvalidReference);
            }
            entries.retain(|e|e.string().ok()!=Some(MATERIAL_VARIANTS));
        }
    }
    Ok(())
}

/// Selection for the static loader. None uses the document's default
/// scene (or index zero); material variants remain explicitly opt-in.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct GltfImportOptions{
    pub scene_index:Option<usize>,
    pub material_variant:Option<usize>,
    pub r188_material_extensions:bool,
}
/// Original authored asset metadata; no resource loading is performed.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct GltfAssetInfo{
    pub version:String,pub min_version:Option<String>,
    pub generator:Option<String>,pub copyright:Option<String>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct GltfSceneInfo{
    pub name:Option<String>,pub root_nodes:Vec<usize>,
}
/// Scene declarations in original index order. The static loader imports
/// one selected scene; unused declarations are not instantiated.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct GltfSceneCatalog{
    pub asset:GltfAssetInfo,pub default_scene:Option<usize>,pub scenes:Vec<GltfSceneInfo>,
}
/// All supported static scenes in authored document order, with original
/// metadata. Shared textures retain their native Arcs; scene node values are
/// independent, even when the same authored node is a root in multiple scenes.
#[derive(Clone,Debug,PartialEq)]
pub struct GltfSceneBundle{
    pub catalog:GltfSceneCatalog,
    pub scenes:Vec<Scene>,
}
impl GltfSceneBundle{
    pub fn default_scene(&self)->Option<&Scene>{self.catalog.effective_default().and_then(|i|self.scenes.get(i))}
}
enum StaticSceneOutput{Single(Scene),Bundle(GltfSceneBundle)}
impl GltfSceneCatalog{
    pub fn effective_default(&self)->Option<usize>{
        self.default_scene.or_else(||(!self.scenes.is_empty()).then_some(0))
    }
}
fn checked_asset(doc:&Json)->Result<&Json,ImportError>{
    let asset=required(doc,"asset")?;asset.object()?;
    if required(asset,"version")?.string()? != "2.0"{return Err(ImportError::Unsupported);}
    if let Some(version)=asset.get("minVersion"){
        let version=version.string()?;
        let (a,b)=version.split_once('.').ok_or(ImportError::InvalidJson)?;
        if a.is_empty()||b.is_empty()||!a.bytes().all(|c|c.is_ascii_digit())||!b.bytes().all(|c|c.is_ascii_digit()){return Err(ImportError::InvalidJson);}
        let major=a.parse::<u32>().map_err(|_|ImportError::InvalidJson)?;
        let minor=b.parse::<u32>().map_err(|_|ImportError::InvalidJson)?;
        if (major,minor)>(2,0){return Err(ImportError::UnsupportedFeature(format!("glTF minVersion {version}")));}
    }
    Ok(asset)
}
fn optional_metadata(j:&Json,key:&str)->Result<Option<String>,ImportError>{
    let Some(v)=j.get(key)else{return Ok(None);};let value=v.string()?;
    if value.len()>1024*1024{return Err(ImportError::TooLarge);}
    Ok(Some(value.to_owned()))
}
fn scene_catalog(doc:&Json)->Result<GltfSceneCatalog,ImportError>{
    let asset=checked_asset(doc)?;
    let info=GltfAssetInfo{
        version:required(asset,"version")?.string()?.to_owned(),
        min_version:optional_metadata(asset,"minVersion")?,
        generator:optional_metadata(asset,"generator")?,
        copyright:optional_metadata(asset,"copyright")?,
    };
    let definitions=array(doc,"scenes")?;let nodes=array(doc,"nodes")?;
    if definitions.len()>100_000||nodes.len()>100_000{return Err(ImportError::TooLarge);}
    let default_scene=doc.get("scene").map(Json::uint).transpose()?;
    if default_scene.is_some_and(|i|i>=definitions.len()){return Err(ImportError::InvalidReference);}
    let mut scenes=Vec::with_capacity(definitions.len());let mut root_count=0usize;
    for definition in definitions{
        definition.object()?;
        let roots=array(definition,"nodes")?;
        root_count=root_count.checked_add(roots.len()).filter(|&n|n<=1_000_000).ok_or(ImportError::TooLarge)?;
        let mut unique=std::collections::BTreeSet::new();let mut root_nodes=Vec::with_capacity(roots.len());
        for root in roots{
            let id=root.uint()?;
            if id>=nodes.len(){return Err(ImportError::InvalidReference);}
            if !unique.insert(id){return Err(ImportError::InvalidScene);}
            root_nodes.push(id);
        }
        scenes.push(GltfSceneInfo{name:optional_metadata(definition,"name")?,root_nodes});
    }
    Ok(GltfSceneCatalog{asset:info,default_scene,scenes})
}
/// Inspect scene metadata without instantiating mesh or texture resources.
pub fn glb_scene_catalog(bytes:&[u8])->Result<GltfSceneCatalog,ImportError>{
    let (doc,_)=split_glb(bytes)?;scene_catalog(&doc)
}
pub fn gltf_json_scene_catalog(bytes:&[u8])->Result<GltfSceneCatalog,ImportError>{
    if bytes.len()>MAX_BYTES{return Err(ImportError::TooLarge);}
    scene_catalog(&json::parse(bytes)?)
}
fn split_glb(bytes:&[u8])->Result<(Json,Option<&[u8]>),ImportError>{
    if bytes.len()>MAX_BYTES{return Err(ImportError::TooLarge);}
    if bytes.get(..4)!=Some(b"glTF")||u32at(bytes,4)?!=2||u32at(bytes,8)? as usize!=bytes.len(){
        return Err(ImportError::InvalidContainer);
    }
    let json_n=u32at(bytes,12)? as usize;
    let json_end=20usize.checked_add(json_n).ok_or(ImportError::TooLarge)?;
    if !json_n.is_multiple_of(4)||bytes.get(16..20)!=Some(b"JSON"){return Err(ImportError::InvalidContainer);}
    let doc=json::parse(bytes.get(20..json_end).ok_or(ImportError::InvalidContainer)?)?;
    let mut bin=None;let mut offset=json_end;let mut chunks=0usize;
    while offset<bytes.len(){
        chunks+=1;if chunks>4096{return Err(ImportError::TooLarge);}
        let n=u32at(bytes,offset)? as usize;
        let start=offset.checked_add(8).ok_or(ImportError::TooLarge)?;
        let end=start.checked_add(n).ok_or(ImportError::TooLarge)?;
        if !n.is_multiple_of(4)||end>bytes.len(){return Err(ImportError::InvalidContainer);}
        let kind=bytes.get(offset+4..start).ok_or(ImportError::InvalidContainer)?;
        if kind==b"JSON"{return Err(ImportError::InvalidContainer);}
        if kind==b"BIN\0"{
            if chunks!=1||bin.is_some(){return Err(ImportError::InvalidContainer);}
            bin=Some(&bytes[start..end]);
        }
        // The GLB specification permits additional chunk types after the
        // known chunks; unsupported required extensions are still rejected
        // by the static reader. Never interpret unknown chunk payloads.
        offset=end;
    }
    Ok((doc,bin))
}
/// Names in original root extension order; choose by index, not assumed name
/// uniqueness. Metadata only, not a claim all scene resources are supported.
pub fn glb_material_variant_names(bytes:&[u8])->Result<Vec<String>,ImportError>{
    let(doc,_)=split_glb(bytes)?;variant_names(&doc)
}
pub fn gltf_json_material_variant_names(bytes:&[u8])->Result<Vec<String>,ImportError>{
    if bytes.len()>MAX_BYTES{return Err(ImportError::TooLarge);}variant_names(&json::parse(bytes)?)
}
/// Read one standalone compact typed instanced GLB without duplicating
/// vertex arrays per instance or primitive. Only the standard one-buffer
/// static subset is admitted; arbitrary scenes use import_glb as before.
pub fn import_typed_instanced_glb(bytes:&[u8])->Result<crate::TypedInstancedMesh,ImportError>{
    let (doc,bin)=split_glb(bytes)?;let bin=bin.ok_or(ImportError::InvalidContainer)?;
    let definitions=array(&doc,"buffers")?;
    if definitions.len()!=1{return Err(ImportError::UnsupportedFeature("compact typed instancing requires one embedded buffer".into()));}
    require_absent(&definitions[0],&["uri","extensions"])?;
    let n=required(&definitions[0],"byteLength")?.uint()?;
    if n>bin.len()||bin.len()-n>3{return Err(ImportError::InvalidContainer);}
    compact_typed_document(&doc,vec![&bin[..n]])
}
/// One caller-supplied binary buffer, never resolves the JSON URI.
pub fn import_typed_instanced_gltf_json(bytes:&[u8],buffer:&[u8])->Result<crate::TypedInstancedMesh,ImportError>{
    if bytes.len()>MAX_BYTES||buffer.len()>MAX_BYTES{return Err(ImportError::TooLarge);}
    let doc=json::parse(bytes)?;let definitions=array(&doc,"buffers")?;
    if definitions.len()!=1{return Err(ImportError::UnsupportedFeature("compact typed instancing requires one supplied buffer".into()));}
    require_absent(&definitions[0],&["extensions"])?;
    if required(&definitions[0],"byteLength")?.uint()?!=buffer.len(){return Err(ImportError::InvalidContainer);}
    compact_typed_document(&doc,vec![buffer])
}
fn compact_typed_document<'a>(doc:&'a Json,buffers:Vec<&'a[u8]>)->Result<crate::TypedInstancedMesh,ImportError>{
    if array(doc,"images")?.len()>4096{return Err(ImportError::TooLarge);}
    let (mut reader,root)=static_document_reader(doc,buffers,&[],GltfImportOptions::default())?;
    if root.get("extras").is_some(){return Err(ImportError::UnsupportedFeature("compact typed batch scene extras".into()));}
    let roots=array(root,"nodes")?;if roots.len()!=1{return Err(ImportError::UnsupportedFeature("compact typed batch requires one scene root".into()));}
    let node=array(doc,"nodes")?.get(roots[0].uint()?).ok_or(ImportError::InvalidReference)?;
    require_absent(node,&["camera","skin","weights"])?;
    if !array(node,"children")?.is_empty()||node.get("extras").and_then(|v|v.get("lutinrsLight")).is_some(){return Err(ImportError::UnsupportedFeature("compact typed batch children/light".into()));}
    let extensions=required(node,"extensions")?;
    if extensions.object()?.len()!=1{return Err(ImportError::UnsupportedFeature("compact typed batch combined node extensions".into()));}
    let matrices=reader.instance_matrices(required(extensions,"EXT_mesh_gpu_instancing")?)?;
    let mesh=array(doc,"meshes")?.get(required(node,"mesh")?.uint()?).ok_or(ImportError::InvalidReference)?;
    require_absent(mesh,&["extensions","weights"])?;
    if mesh.get("extras").and_then(|v|v.get("targetNames")).is_some(){return Err(ImportError::UnsupportedFeature("compact typed batch morph targets".into()));}
    let (geometry,materials)=reader.shared_typed_batch_geometry(required(mesh,"primitives")?.array()?)?;
    reader.account(matrices.len(),std::mem::size_of::<Object3D>())?;
    let mut batch=crate::TypedInstancedMesh::new(std::sync::Arc::new(geometry),materials,matrices.len()).map_err(|_|ImportError::InvalidAttribute)?;
    batch.object=object(node)?;
    for(i,matrix)in matrices.into_iter().enumerate(){batch.set_matrix_at(i,matrix).map_err(|_|ImportError::InvalidAttribute)?;}
    Ok(batch)
}
pub fn import_glb(bytes:&[u8])->Result<Scene,ImportError>{
    import_glb_with_images(bytes,&[])
}
pub fn import_glb_with_images(bytes:&[u8],images:&[Option<GltfImageInput<'_>>])->Result<Scene,ImportError>{
    import_glb_with_options(bytes,&[],images,GltfImportOptions::default())
}
/// Instantiate an ordinary static scene with one authored material variant.
pub fn import_glb_with_material_variant(bytes:&[u8],variant:usize)->Result<Scene,ImportError>{
    import_glb_with_options(bytes,&[],&[],GltfImportOptions{material_variant:Some(variant),..Default::default()})
}
pub fn import_glb_with_material_variant_and_images(bytes:&[u8],variant:usize,images:&[Option<GltfImageInput<'_>>])->Result<Scene,ImportError>{
    import_glb_with_options(bytes,&[],images,GltfImportOptions{material_variant:Some(variant),..Default::default()})
}
/// Explicit opt-in to the material extensions implemented by pinned Three.js
/// r188 whose specification status is not asserted here.
pub fn import_glb_with_r188_material_extensions(bytes:&[u8],images:&[Option<GltfImageInput<'_>>],variant:Option<usize>)->Result<Scene,ImportError>{
    import_glb_with_options(bytes,&[],images,GltfImportOptions{material_variant:variant,r188_material_extensions:true,..Default::default()})
}
/// Static GLB scene selection and index-addressed caller-supplied resources.
/// The standard embedded BIN is authoritative and may not be overridden.
/// External URI strings are identifiers only: no filesystem/network lookup.
/// An empty resource list permits embedded BIN and supported data URIs.
pub fn import_glb_with_options(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<Scene,ImportError>{
    match import_glb_scene_output(bytes,supplied,images,options,false)?{
        StaticSceneOutput::Single(scene)=>Ok(scene),_=>Err(ImportError::InvalidScene)
    }
}
/// Import every declared static GLB scene, sharing decoded resource state.
/// A per-scene selector is invalid for this bundle API.
pub fn import_glb_scene_bundle(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<GltfSceneBundle,ImportError>{
    if options.scene_index.is_some(){return Err(ImportError::InvalidReference);}
    match import_glb_scene_output(bytes,supplied,images,options,true)?{
        StaticSceneOutput::Bundle(bundle)=>Ok(bundle),_=>Err(ImportError::InvalidScene)
    }
}
fn import_glb_scene_output(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions,all:bool)->Result<StaticSceneOutput,ImportError>{
    let (mut doc,bin)=split_glb(bytes)?;
    resolve_material_variant(&mut doc,options.material_variant)?;
    let (meshopt,required_compression)=meshopt_flags(&doc)?;
    let definitions=array(&doc,"buffers")?;let image_defs=array(&doc,"images")?;
    if definitions.len()>4096||(!supplied.is_empty()&&supplied.len()!=definitions.len())||
        image_defs.len()>4096||(!images.is_empty()&&images.len()!=image_defs.len()){return Err(ImportError::InvalidReference);}
    if definitions.is_empty()&&bin.is_some(){return Err(ImportError::InvalidContainer);}
    let mut owned=Vec::<Option<Vec<u8>>>::with_capacity(definitions.len());
    let mut borrowed=Vec::with_capacity(definitions.len());let mut total=0usize;
    for(i,b)in definitions.iter().enumerate(){
        let fallback=meshopt_fallback(b,meshopt)?;let length=required(b,"byteLength")?.uint()?;
        total=total.checked_add(length).filter(|&n|n<=MAX_BYTES).ok_or(ImportError::TooLarge)?;
        let supplied=supplied.get(i).copied().flatten();
        let uri=b.get("uri").map(Json::string).transpose()?;
        if i==0&&uri.is_none()&&bin.is_some(){
            let data=bin.ok_or(ImportError::InvalidContainer)?;
            if supplied.is_some()||length>data.len()||data.len()-length>3{return Err(ImportError::InvalidContainer);}
            owned.push(None);borrowed.push(Some(&data[..length]));
        }else if i==0&&uri.is_some()&&bin.is_some(){
            return Err(ImportError::InvalidContainer);
        }else if let Some(uri)=uri{
            if let Some(data)=supplied{
                if data.len()!=length{return Err(ImportError::InvalidContainer);}
                owned.push(None);borrowed.push(Some(data));
            }else if let Some(prefix)=embedded_buffer_prefix(uri){
                let data=decode_embedded(uri,prefix)?;
                if data.len()!=length{return Err(ImportError::InvalidContainer);}
                owned.push(Some(data));borrowed.push(None);
            }else if fallback{
                owned.push(None);borrowed.push(None);
            }else{
                return Err(ImportError::UnsupportedFeature((if i==0{"uri"}else{"external GLB buffer"}).into()));
            }
        }else if required_compression{
            if let Some(data)=supplied{if data.len()!=length{return Err(ImportError::InvalidContainer);}}
            owned.push(None);borrowed.push(supplied);
        }else{return Err(ImportError::InvalidContainer);}
    }
    let raw=owned.iter().zip(borrowed).map(|(owned,borrowed)|owned.as_deref().or(borrowed)).collect::<Vec<_>>();
    let decoded=resolve_meshopt(&mut doc,&raw,meshopt,required_compression)?;
    let buffers=raw.iter().map(|v|v.unwrap_or(&[])).chain(decoded.iter().map(Vec::as_slice)).collect::<Vec<_>>();
    if all{import_document_bundle(&doc,buffers,images,options).map(StaticSceneOutput::Bundle)}
    else{import_document(&doc,buffers,images,options).map(StaticSceneOutput::Single)}
}

/// Local JSON glTF with caller-supplied raw buffers indexed by the document.
/// Empty supplied list permits embedded data URI buffers only. Supplying data
/// never resolves a filename, URI or network request.
pub fn import_gltf_json(bytes:&[u8],supplied:&[Option<&[u8]>])->Result<Scene,ImportError>{
    import_gltf_json_with_resources(bytes,supplied,&[])
}
/// Load glTF JSON using indexed local, caller-supplied buffers and images.
/// Missing resources may be embedded data URIs; external URI resolution is
/// deliberately not performed by the library.
pub fn import_gltf_json_with_resources(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>])->Result<Scene,ImportError>{
    import_gltf_json_with_options(bytes,supplied,images,GltfImportOptions::default())
}
pub fn import_gltf_json_with_material_variant(bytes:&[u8],variant:usize,supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>])->Result<Scene,ImportError>{
    import_gltf_json_with_options(bytes,supplied,images,GltfImportOptions{material_variant:Some(variant),..Default::default()})
}
pub fn import_gltf_json_with_r188_material_extensions(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],variant:Option<usize>)->Result<Scene,ImportError>{
    import_gltf_json_with_options(bytes,supplied,images,GltfImportOptions{material_variant:variant,r188_material_extensions:true,..Default::default()})
}
/// Explicit selection of a static scene and indexed local resources.
pub fn import_gltf_json_with_options(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<Scene,ImportError>{
    match import_gltf_json_scene_output(bytes,supplied,images,options,false)?{
        StaticSceneOutput::Single(scene)=>Ok(scene),_=>Err(ImportError::InvalidScene)
    }
}
/// Import every declared static JSON glTF scene from explicit local resources.
pub fn import_gltf_json_scene_bundle(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<GltfSceneBundle,ImportError>{
    if options.scene_index.is_some(){return Err(ImportError::InvalidReference);}
    match import_gltf_json_scene_output(bytes,supplied,images,options,true)?{
        StaticSceneOutput::Bundle(bundle)=>Ok(bundle),_=>Err(ImportError::InvalidScene)
    }
}
fn import_gltf_json_scene_output(bytes:&[u8],supplied:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions,all:bool)->Result<StaticSceneOutput,ImportError>{
    if bytes.len()>MAX_BYTES{return Err(ImportError::TooLarge);}
    let mut doc=json::parse(bytes)?;resolve_material_variant(&mut doc,options.material_variant)?;
    let (meshopt,required_compression)=meshopt_flags(&doc)?;
    let definitions=array(&doc,"buffers")?;
    let image_defs=array(&doc,"images")?;
    if image_defs.len()>4096||!images.is_empty()&&images.len()!=image_defs.len(){return Err(ImportError::InvalidReference);}
    if definitions.len()>4096||(!supplied.is_empty()&&supplied.len()!=definitions.len()){return Err(ImportError::InvalidReference);}
    let mut owned=Vec::<Option<Vec<u8>>>::with_capacity(definitions.len());let mut total=0usize;
    for(i,b)in definitions.iter().enumerate(){
        let fallback=meshopt_fallback(b,meshopt)?;let n=required(b,"byteLength")?.uint()?;
        total=total.checked_add(n).filter(|&n|n<=MAX_BYTES).ok_or(ImportError::TooLarge)?;
        if let Some(data)=supplied.get(i).copied().flatten(){if data.len()!=n{return Err(ImportError::InvalidContainer);}owned.push(None);}
        else if fallback&&b.get("uri").is_some(){required(b,"uri")?.string()?;owned.push(None);}
        else if let Some(uri)=b.get("uri"){
            let uri=uri.string()?;
            let prefix=embedded_buffer_prefix(uri).ok_or_else(||ImportError::UnsupportedFeature("buffer not provided; external URI resolution is not supported".into()))?;
            let data=decode_embedded(uri,prefix)?;if data.len()!=n{return Err(ImportError::InvalidContainer);}owned.push(Some(data));
        }else if required_compression{owned.push(None);}
        else{return Err(ImportError::InvalidReference);}
    }
    let raw=owned.iter().enumerate().map(|(i,v)|v.as_deref().or_else(||supplied.get(i).copied().flatten())).collect::<Vec<_>>();
    let decoded=resolve_meshopt(&mut doc,&raw,meshopt,required_compression)?;
    let buffers=raw.iter().map(|v|v.unwrap_or(&[])).chain(decoded.iter().map(Vec::as_slice)).collect::<Vec<_>>();
    if all{import_document_bundle(&doc,buffers,images,options).map(StaticSceneOutput::Bundle)}
    else{import_document(&doc,buffers,images,options).map(StaticSceneOutput::Single)}
}
fn embedded_buffer_prefix(uri:&str)->Option<&'static str>{
    ["data:application/octet-stream;base64,","data:application/gltf-buffer;base64,"].into_iter().find(|prefix|uri.starts_with(*prefix))
}
fn decode_local_image(mime:&str,bytes:&[u8])->Result<crate::TextureImage,ImportError>{
    match mime{
        "image/png"=>crate::decode_png_texture(bytes).map_err(|e|ImportError::UnsupportedFeature(format!("PNG texture: {e}"))),
        "image/jpeg"=>crate::decode_jpeg_texture(bytes).map_err(|e|ImportError::UnsupportedFeature(format!("JPEG texture: {e}"))),
        _=>Err(ImportError::UnsupportedFeature("non-PNG/JPEG embedded texture".into())),
    }
}
pub(crate) fn decode_embedded(uri:&str,prefix:&str)->Result<Vec<u8>,ImportError>{
    let text=uri.strip_prefix(prefix).ok_or_else(||ImportError::UnsupportedFeature("external resource URI".into()))?;
    if !text.len().is_multiple_of(4)||text.len()>MAX_BYTES/3*4+4{return Err(ImportError::TooLarge);}
    let mut out=Vec::with_capacity(text.len()/4*3);let chunks=text.as_bytes().chunks_exact(4);
    let count=chunks.len();
    let value=|c:u8|match c{b'A'..=b'Z'=>Some(c-b'A'),b'a'..=b'z'=>Some(c-b'a'+26),b'0'..=b'9'=>Some(c-b'0'+52),b'+'=>Some(62),b'/'=>Some(63),_=>None};
    for(i,q)in chunks.enumerate(){
        let a=value(q[0]).ok_or(ImportError::InvalidAttribute)?;let b=value(q[1]).ok_or(ImportError::InvalidAttribute)?;
        out.push((a<<2)|(b>>4));
        if q[2]==b'='{if i+1!=count||q[3]!=b'='||b&15!=0{return Err(ImportError::InvalidAttribute);}continue;}
        let c=value(q[2]).ok_or(ImportError::InvalidAttribute)?;out.push((b<<4)|(c>>2));
        if q[3]==b'='{if i+1!=count||c&3!=0{return Err(ImportError::InvalidAttribute);}continue;}
        let d=value(q[3]).ok_or(ImportError::InvalidAttribute)?;out.push((c<<6)|d);
    }
    if out.len()>MAX_BYTES{return Err(ImportError::TooLarge);}Ok(out)
}
fn static_document_reader<'a>(doc:&'a Json,buffers:Vec<&'a[u8]>,image_inputs:&'a[Option<GltfImageInput<'a>>],options:GltfImportOptions)->Result<(Reader<'a>,&'a Json),ImportError>{
    checked_asset(doc)?;
    let r188_material_extensions=options.r188_material_extensions;
    require_absent(
        doc,
        &[
            "animations",
            "skins",
        ],
    )?;
    if let Some(extensions) = doc.get("extensions") {
        for key in extensions.object()?.keys() {
            if key != "KHR_lights_punctual" {
                return Err(ImportError::UnsupportedFeature(key.clone()));
            }
        }
    }
    for e in array(doc, "extensionsRequired")?
        .iter()
        .chain(array(doc, "extensionsUsed")?)
    {
        if r188_material_extensions&&matches!(e.string()?,"KHR_materials_diffuse_roughness"|"EXT_materials_bump"){continue;}
        if !matches!(
            e.string()?,
            "KHR_materials_emissive_strength" | "KHR_materials_clearcoat" | "KHR_materials_unlit" | "KHR_lights_punctual" | "KHR_materials_ior" | "KHR_materials_transmission" | "KHR_materials_volume" | "KHR_materials_sheen" | "KHR_materials_specular" | "KHR_materials_iridescence" | "KHR_materials_anisotropy" | "KHR_materials_dispersion" | "KHR_texture_transform" | "KHR_mesh_quantization" | "EXT_mesh_gpu_instancing"
        ) {
            return Err(ImportError::UnsupportedFeature(e.string()?.to_owned()));
        }
    }
    let nodes = array(doc, "nodes")?;
    if nodes.len() > 100_000 {
        return Err(ImportError::TooLarge);
    }
    let scenes=array(doc,"scenes")?;
    if scenes.len()>100_000{return Err(ImportError::TooLarge);}
    let default=doc.get("scene").map(Json::uint).transpose()?;
    if default.is_some_and(|i|i>=scenes.len()){return Err(ImportError::InvalidReference);}
    let root=scenes.get(options.scene_index.or(default).unwrap_or(0)).ok_or(ImportError::InvalidReference)?;
    root.object()?;
    let quantized_mesh=array(doc,"extensionsRequired")?.iter().any(|e|e.string().ok()==Some("KHR_mesh_quantization"));
    let reader = Reader {
        doc,
        buffers,
        image_inputs,
        quantized_mesh,r188_material_extensions,
        visited: vec![false; nodes.len()],
        bundle_nodes: None,
        allocated: 0,
        texture_cache:std::collections::HashMap::new(),
    };
    Ok((reader,root))
}
fn import_document<'a>(doc:&'a Json,buffers:Vec<&'a[u8]>,image_inputs:&'a[Option<GltfImageInput<'a>>],options:GltfImportOptions)->Result<Scene,ImportError>{
    let (mut reader,root)=static_document_reader(doc,buffers,image_inputs,options)?;
    read_scene(&mut reader,root)
}
fn import_document_bundle<'a>(doc:&'a Json,buffers:Vec<&'a[u8]>,image_inputs:&'a[Option<GltfImageInput<'a>>],options:GltfImportOptions)->Result<GltfSceneBundle,ImportError>{
    let definitions=array(doc,"scenes")?;
    if definitions.is_empty(){return Err(ImportError::InvalidReference);}
    if definitions.len()>1024{return Err(ImportError::TooLarge);}
    let catalog=scene_catalog(doc)?;
    let (mut reader,_)=static_document_reader(doc,buffers,image_inputs,options)?;
    reader.bundle_nodes=Some(0);
    reader.account(definitions.len(),std::mem::size_of::<Scene>())?;
    let mut scenes=Vec::with_capacity(definitions.len());
    for definition in definitions{
        reader.visited.fill(false);
        scenes.push(read_scene(&mut reader,definition)?);
    }
    Ok(GltfSceneBundle{catalog,scenes})
}
fn read_scene<'a>(reader:&mut Reader<'a>,root:&'a Json)->Result<Scene,ImportError>{
    let mut scene = Scene::new();
    if let Some(meta)=root.get("extras").and_then(|e|e.get("lutinrsScene")){
        if meta.get("background").is_some(){scene.background=Some(color(vector(meta,"background",[0.0;3])?));}
        scene.background_intensity=float(meta,"backgroundIntensity",1.0)?;
        scene.environment_intensity=float(meta,"environmentIntensity",1.0)?;
        scene.background_blurriness=float(meta,"backgroundBlurriness",0.0)?;
        if scene.background_intensity<0.0||scene.environment_intensity<0.0||!(0.0..=1.0).contains(&scene.background_blurriness){return Err(ImportError::InvalidAttribute);}
        if let Some(fog)=meta.get("fog"){
            let c=color(vector(fog,"color",[1.0;3])?);
            let mode=match required(fog,"kind")?.string()?{
                "linear"=>crate::FogMode::Linear(crate::Fog::new(c,number(required(fog,"near")?)?,number(required(fog,"far")?)?)),
                "exponential"=>crate::FogMode::Exponential(crate::FogExp2::new(c,number(required(fog,"density")?)?)),
                _=>return Err(ImportError::UnsupportedFeature("scene fog kind".into())),
            };
            mode.factor(0.0).map_err(|_|ImportError::InvalidAttribute)?;scene.fog=Some(mode);
        }
    }
    for n in array(root, "nodes")? {
        scene.add(reader.node(n.uint()?, 0)?);
    }
    Ok(scene)
}

impl crate::GLTFLoader{
    /// Scene/index selection using explicit local resource bytes. No URI I/O.
    pub fn parse_glb_with_options(&self,bytes:&[u8],buffers:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<Scene,crate::LoaderError>{
        import_glb_with_options(bytes,buffers,images,options).map_err(Into::into)
    }
    pub fn parse_json_with_options(&self,bytes:&[u8],buffers:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<Scene,crate::LoaderError>{
        import_gltf_json_with_options(bytes,buffers,images,options).map_err(Into::into)
    }
    pub fn parse_glb_scene_bundle(&self,bytes:&[u8],buffers:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<GltfSceneBundle,crate::LoaderError>{
        import_glb_scene_bundle(bytes,buffers,images,options).map_err(Into::into)
    }
    pub fn parse_json_scene_bundle(&self,bytes:&[u8],buffers:&[Option<&[u8]>],images:&[Option<GltfImageInput<'_>>],options:GltfImportOptions)->Result<GltfSceneBundle,crate::LoaderError>{
        import_gltf_json_scene_bundle(bytes,buffers,images,options).map_err(Into::into)
    }
    pub fn glb_scene_catalog(&self,bytes:&[u8])->Result<GltfSceneCatalog,crate::LoaderError>{glb_scene_catalog(bytes).map_err(Into::into)}
    pub fn json_scene_catalog(&self,bytes:&[u8])->Result<GltfSceneCatalog,crate::LoaderError>{gltf_json_scene_catalog(bytes).map_err(Into::into)}
}
