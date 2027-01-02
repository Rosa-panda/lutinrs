//! Deterministic CPU orthographic preview of opaque triangle scenes.
//! World-space transforms, depth testing and metallic-roughness direct lighting.
//! Reflected radiance comes from GGX-prefiltered direction textures or
//! the analytic studio rig. Reflections do not trace scene geometry.
use crate::{
    BufferGeometry, Color, GeometryError, Light, LightKind, MeshStandardMaterial, Node, Object3D, Scene,
    Vector3,
};
use std::{error::Error, fmt};
#[path="studio_environment.rs"]
mod environment;
#[path="studio_transmission.rs"]
mod transmission;
use transmission::{TransmissionBuffer,volume_sample};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioError {
    InvalidSize,
    InvalidScene,
    UnsupportedMaterial,
    UnsupportedFeature(&'static str),
    Geometry(GeometryError),
    TooLarge,
    BudgetExceeded { kind:StudioBudgetKind, used:u64, limit:u64 },
}
impl From<GeometryError> for StudioError {
    fn from(e: GeometryError) -> Self {
        Self::Geometry(e)
    }
}
impl fmt::Display for StudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Studio render failed: {self:?}")
    }
}
impl Error for StudioError {}

/// Distinct work guards; numbers count operations, not elapsed time.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum StudioBudgetKind { Rays, BvhWork, PerRayWork, RasterSamples, VisibilitySamples, TransmissionSamples }
/// Hard per-view caps. Existing render APIs compute a bounded resolution/
/// sampling-sensitive default; explicit limits are available via the
/// *_with_work_limits entry points.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct StudioWorkLimits{
    pub max_rays:u64,pub max_bvh_work:u64,pub max_work_per_ray:usize,
    pub max_raster_samples:u64,pub max_visibility_samples:u64,
}
impl Default for StudioWorkLimits{
    fn default()->Self{Self{max_rays:64_000_000,max_bvh_work:1_200_000_000,max_work_per_ray:131_072,
        max_raster_samples:MAX_SAMPLES,max_visibility_samples:MAX_SAMPLES}}
}
impl StudioWorkLimits{
    fn validate(self)->Result<(),StudioError>{
        let cap=Self::default();
        if self.max_rays==0||self.max_rays>cap.max_rays||self.max_bvh_work==0||self.max_bvh_work>cap.max_bvh_work||
            self.max_work_per_ray==0||self.max_work_per_ray>cap.max_work_per_ray||
            self.max_raster_samples==0||self.max_raster_samples>cap.max_raster_samples||
            self.max_visibility_samples==0||self.max_visibility_samples>cap.max_visibility_samples{
            return Err(StudioError::InvalidSize);
        }
        Ok(())
    }
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct StudioWorkReport{
    pub raster_pixels:usize,
    /// Conservative all-visible sampling demand, not the actual ray count.
    pub requested_rays_per_pixel:u64,
    pub rays:u64,pub bvh_work:u64,pub certified_clear_rays:u64,
    pub raster_samples:u64,pub visibility_samples:u64,pub transmission_samples:u64,
    pub limits:StudioWorkLimits,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct StudioRenderResult{
    pub image:StudioImage,
    /// One report per render view. Supersampling reports actual enlarged
    /// raster dimensions; four-view sheets report each view independently.
    pub views:Vec<StudioWorkReport>,
}
fn budget_error(kind:StudioBudgetKind,used:u64,limit:u64)->StudioError{
    StudioError::BudgetExceeded{kind,used,limit}
}
fn raster_charge(count:&mut u64,n:u64,limit:u64,kind:StudioBudgetKind)->Result<(),StudioError>{
    *count=count.checked_add(n).ok_or(StudioError::TooLarge)?;
    if *count>limit{return Err(budget_error(kind,*count,limit));}Ok(())
}

/// Which side to look at the object from (front looks from +Z towards -Z).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Isometric,
}

/// Studio-only visual settings. Contact grounding is a soft 2D footprint,
/// not a physical shadow cast by the lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StudioSettings {
    pub contact_shadow: bool,
    pub antialias: bool,
}
impl Default for StudioSettings {
    fn default() -> Self {
        Self {
            contact_shadow: true,
            antialias: false,
        }
    }
}

/// Independent display mapping for CPU previews. This is not a GPU
/// renderer mode; alpha fragments still blend in display-linear preview space.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct StudioDisplaySettings{
    pub tone_mapping:crate::ToneMappingSettings,
    pub tone_map_background:bool,
}
impl Default for StudioDisplaySettings{
    fn default()->Self{Self{tone_mapping:crate::ToneMappingSettings{mode:crate::ToneMapping::Neutral,exposure:1.0},tone_map_background:false}}
}
impl StudioDisplaySettings{
    /// Preserve the historic CPU studio tone curve and implicit light rig.
    /// Explicitly supplied scene lights and environments remain authoritative.
    pub fn legacy()->Self{Self{tone_mapping:crate::ToneMappingSettings{mode:crate::ToneMapping::LegacyStudio,exposure:1.0},tone_map_background:false}}
    /// r188-style no-tone-mapping/exposure-one starting point. The default
    /// modeling preview uses Neutral to protect highlights and base chroma.
    pub fn three_default()->Self{Self{tone_mapping:crate::ToneMappingSettings::default(),tone_map_background:false}}
}
/// A row-major sRGB RGB image (top-left origin).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudioImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}
impl StudioImage {
    /// Encode deterministic RGB PNG, using stored DEFLATE blocks (no compression).
    pub fn to_png(&self) -> Result<Vec<u8>, StudioError> {
        crate::png::encode_rgb(self)
    }
    /// Encode the Netpbm binary P6 format, with no external codec.
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.rgb);
        out
    }
}

#[derive(Clone, Copy)]
struct Affine {
    columns: [Vector3; 3],
    offset: Vector3,
}
impl Affine {
    const IDENTITY: Self = Self {
        columns: [Vector3::X, Vector3::Y, Vector3::Z],
        offset: Vector3::ZERO,
    };
    fn vector(self, v: Vector3) -> Vector3 {
        self.columns[0] * v.x + self.columns[1] * v.y + self.columns[2] * v.z
    }
    fn point(self, v: Vector3) -> Vector3 {
        self.vector(v) + self.offset
    }
    fn child(self, o: &Object3D) -> Result<Self, StudioError> {
        let matrix=o.local_matrix().map_err(|_|StudioError::InvalidScene)?;
        let e=matrix.elements;
        if e[3].abs()>1e-6||e[7].abs()>1e-6||e[11].abs()>1e-6||(e[15]-1.0).abs()>1e-6{
            return Err(StudioError::InvalidScene);
        }
        let world=Self{
            columns:[
                self.vector(Vector3::new(e[0],e[1],e[2])),
                self.vector(Vector3::new(e[4],e[5],e[6])),
                self.vector(Vector3::new(e[8],e[9],e[10])),
            ],
            offset:self.point(Vector3::new(e[12],e[13],e[14])),
        };
        if !world.offset.is_finite()||world.columns.iter().any(|c|!c.is_finite()){
            return Err(StudioError::InvalidScene);
        }
        Ok(world)
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    position: Vector3,
    normal: Vector3,
    color: Color,
    uv: [crate::Vector2;4],
    alpha:f32,
    tangent:Option<crate::Vector4>,
}
#[derive(Clone, Copy)]
enum StudioModel { Pbr, Basic, Shadow, Lambert, Phong { specular:Color, shininess:f32 }, Toon{steps:u8}, Matcap, Normal, Depth, Distance{reference:Vector3,near:f32,far:f32} }
#[derive(Clone)]
struct Triangle {
    vertices: [Vertex; 3],
    has_uv_maps:bool,
    transmission_map:Option<std::sync::Arc<crate::Texture>>,thickness_map:Option<std::sync::Arc<crate::Texture>>,
    model_scale:Vector3,
    emissive: Color,
    roughness: f32,
    metalness: f32,
    clearcoat: f32,
    clearcoat_roughness: f32,
    opacity: f32,
    transparent: bool,
    double_sided: bool,
    back_side: bool,
    model: StudioModel,
    map: Option<std::sync::Arc<crate::Texture>>,
    alpha_map: Option<std::sync::Arc<crate::Texture>>,
    roughness_map:Option<std::sync::Arc<crate::Texture>>,
    metalness_map:Option<std::sync::Arc<crate::Texture>>,
    normal_map:Option<std::sync::Arc<crate::Texture>>,
    ao_map:Option<std::sync::Arc<crate::Texture>>,
    emissive_map:Option<std::sync::Arc<crate::Texture>>,
    tangent_basis:[Option<(Vector3,Vector3)>;4],
    normal_scale:crate::Vector2,clearcoat_normal_scale:crate::Vector2,ao_map_intensity:f32,
    normal_map_type:crate::NormalMapType,normal_cofactor:[Vector3;3],
    bump_map:Option<std::sync::Arc<crate::Texture>>,bump_scale:f32,
    light_map:Option<std::sync::Arc<crate::Texture>>,light_map_intensity:f32,
    env_map:Option<std::sync::Arc<crate::Texture>>,env_map_intensity:f32,env_map_rotation:crate::Quaternion,
    physical:crate::PhysicalParameters,
    clearcoat_map:Option<std::sync::Arc<crate::Texture>>,clearcoat_roughness_map:Option<std::sync::Arc<crate::Texture>>,clearcoat_normal_map:Option<std::sync::Arc<crate::Texture>>,
    specular_intensity_map:Option<std::sync::Arc<crate::Texture>>,specular_color_map:Option<std::sync::Arc<crate::Texture>>,
    sheen_color_map:Option<std::sync::Arc<crate::Texture>>,sheen_roughness_map:Option<std::sync::Arc<crate::Texture>>,
    anisotropy_map:Option<std::sync::Arc<crate::Texture>>,
    diffuse_roughness_map:Option<std::sync::Arc<crate::Texture>>,
    iridescence_map:Option<std::sync::Arc<crate::Texture>>,iridescence_thickness_map:Option<std::sync::Arc<crate::Texture>>,
    matcap_map:Option<std::sync::Arc<crate::Texture>>,gradient_map:Option<std::sync::Arc<crate::Texture>>,
    alpha_test: f32,
    tone_mapped: bool,
    fog: bool,
    cast_shadow:bool,
    receive_shadow:bool,
    shadow_only:bool,
}
impl Triangle{
    fn transmissive(&self)->bool{self.physical.transmission>0.0}
    fn transparent_pass(&self)->bool{self.transparent||self.transmissive()}
    fn uv_textures(&self)->impl Iterator<Item=&crate::Texture>+'_ {
        [self.map.as_deref(),self.alpha_map.as_deref(),self.roughness_map.as_deref(),self.metalness_map.as_deref(),
         self.normal_map.as_deref(),self.ao_map.as_deref(),self.emissive_map.as_deref(),self.bump_map.as_deref(),
         self.light_map.as_deref(),self.clearcoat_map.as_deref(),self.clearcoat_roughness_map.as_deref(),self.clearcoat_normal_map.as_deref(),
         self.specular_intensity_map.as_deref(),self.specular_color_map.as_deref(),self.sheen_color_map.as_deref(),self.sheen_roughness_map.as_deref(),
         self.anisotropy_map.as_deref(),self.diffuse_roughness_map.as_deref(),self.iridescence_map.as_deref(),self.iridescence_thickness_map.as_deref(),self.transmission_map.as_deref(),self.thickness_map.as_deref()]
            .into_iter().flatten()
    }
}
const MAX_TRIANGLES: usize = 1_000_000;
const MAX_PIXELS: usize = 4_194_304;
const MAX_SAMPLES: u64 = 200_000_000;
fn material_color(m: &MeshStandardMaterial, c: Color) -> Color {
    Color::linear(m.color.r * c.r, m.color.g * c.g, m.color.b * c.b)
}
fn collect_mesh(
    g: &BufferGeometry,
    mat: &MeshStandardMaterial,
    world: Affine,
    triangles: &mut Vec<Triangle>,
    cast_shadow:bool,receive_shadow:bool,
) -> Result<(), StudioError> {
    collect_mesh_channels(g,mat,world,triangles,cast_shadow,receive_shadow,[Some(g.uvs.as_slice()),None,None,None],None,None)
}
fn collect_mesh_channels(
    g:&BufferGeometry,mat:&MeshStandardMaterial,world:Affine,triangles:&mut Vec<Triangle>,
    cast_shadow:bool,receive_shadow:bool,uv:[Option<&[crate::Vector2]>;4],alpha:Option<&[f32]>,tangent:Option<&[crate::Vector4]>,
)->Result<(),StudioError>{
    g.validate()?;
    if uv.iter().flatten().any(|c|!c.is_empty()&&c.len()!=g.positions.len())||alpha.is_some_and(|a|a.len()!=g.positions.len())||tangent.is_some_and(|a|a.len()!=g.positions.len()){return Err(StudioError::InvalidScene);}
    if !mat.options.visible {return Ok(());}
    let mut unsupported=mat.maps.clone();unsupported.map=None;unsupported.alpha_map=None;unsupported.roughness_map=None;unsupported.metalness_map=None;unsupported.normal_map=None;unsupported.bump_map=None;unsupported.displacement_map=None;unsupported.light_map=None;unsupported.env_map=None;unsupported.ao_map=None;unsupported.emissive_map=None;unsupported.clearcoat_map=None;unsupported.clearcoat_roughness_map=None;unsupported.clearcoat_normal_map=None;unsupported.specular_intensity_map=None;unsupported.specular_color_map=None;unsupported.sheen_color_map=None;unsupported.sheen_roughness_map=None;unsupported.anisotropy_map=None;unsupported.diffuse_roughness_map=None;unsupported.iridescence_map=None;unsupported.iridescence_thickness_map=None;unsupported.transmission_map=None;unsupported.thickness_map=None;if matches!(&mat.model,crate::MaterialModel::Matcap){unsupported.matcap=None;}if matches!(&mat.model,crate::MaterialModel::Toon{..}){unsupported.gradient_map=None;}
    mat.physical.validate().map_err(|_|StudioError::InvalidScene)?;
    let def=crate::PhysicalParameters::default();let mut remaining=mat.physical;remaining.ior=def.ior;remaining.specular_intensity=def.specular_intensity;remaining.specular_color=def.specular_color;remaining.sheen=def.sheen;remaining.sheen_color=def.sheen_color;remaining.sheen_roughness=def.sheen_roughness;remaining.anisotropy=def.anisotropy;remaining.anisotropy_rotation=def.anisotropy_rotation;remaining.iridescence=def.iridescence;remaining.iridescence_ior=def.iridescence_ior;remaining.iridescence_thickness_range=def.iridescence_thickness_range;remaining.diffuse_roughness=def.diffuse_roughness;remaining.retroreflectivity=def.retroreflectivity;remaining.transmission=def.transmission;remaining.thickness=def.thickness;remaining.attenuation_distance=def.attenuation_distance;remaining.attenuation_color=def.attenuation_color;remaining.dispersion=def.dispersion;
    if unsupported.has_any()||remaining!=def||mat.options.wireframe||mat.options.alpha_hash||mat.options.stencil_write||mat.options.blending!=crate::Blending::Normal||!mat.options.depth_test||!mat.options.depth_write||!mat.options.color_write||mat.options.depth_func!=crate::DepthFunction::LessEqual||mat.options.polygon_offset||mat.options.premultiplied_alpha{return Err(StudioError::UnsupportedMaterial);}
    if mat.physical.transmission>0.0&&(mat.physical.iridescence>0.0||!matches!(&mat.model,crate::MaterialModel::Standard|crate::MaterialModel::Physical)){
        return Err(StudioError::UnsupportedFeature("transmission requires a non-iridescent physical preview material"));
    }
    if !matches!(&mat.model,crate::MaterialModel::Standard|crate::MaterialModel::Physical)&&(mat.physical.diffuse_roughness>0.0||mat.physical.retroreflectivity>0.0||mat.maps.diffuse_roughness_map.is_some()||mat.maps.env_map.is_some()){return Err(StudioError::UnsupportedMaterial);}
    let has_uv_maps=mat.maps.standard_channels().next().is_some();
    if mat.maps.standard_channels().any(|channel|uv.get(channel as usize).and_then(|v|*v).is_none_or(|v|v.is_empty())){return Err(StudioError::UnsupportedFeature("material missing UV channel"));}
    if !(0.0..=1.0).contains(&mat.options.alpha_test){return Err(StudioError::InvalidScene);}
    let model=match &mat.model{
        crate::MaterialModel::Standard|crate::MaterialModel::Physical=>StudioModel::Pbr,
        crate::MaterialModel::Basic=>StudioModel::Basic,
        crate::MaterialModel::Shadow if mat.transparent&&!mat.maps.has_any()=>StudioModel::Shadow,
        crate::MaterialModel::Lambert=>StudioModel::Lambert,
        crate::MaterialModel::Phong{specular,shininess} if specular.is_finite()&&shininess.is_finite()&&*shininess>=0.0=>StudioModel::Phong{specular:*specular,shininess:*shininess},
        crate::MaterialModel::Toon{steps} if *steps>0=>StudioModel::Toon{steps:*steps},
        crate::MaterialModel::Matcap=>StudioModel::Matcap,
        crate::MaterialModel::Normal=>StudioModel::Normal,
        crate::MaterialModel::Depth{packing:crate::DepthPacking::Basic}=>StudioModel::Depth,
        crate::MaterialModel::Distance{reference,near,far} if reference.is_finite()&&near.is_finite()&&far.is_finite()&&*near>=0.0&&far>near=>StudioModel::Distance{reference:*reference,near:*near,far:*far},
        _=>return Err(StudioError::UnsupportedMaterial),
    };
    if !mat.color.is_finite()
        || !mat.emissive.is_finite()
        || !mat.emissive_intensity.is_finite()
        || mat.emissive_intensity < 0.0
        || !(0.0..=1.0).contains(&mat.roughness)
        || !(0.0..=1.0).contains(&mat.metalness)
        || !(0.0..=1.0).contains(&mat.clearcoat)
        || !(0.0..=1.0).contains(&mat.clearcoat_roughness)
        || !(0.0..=1.0).contains(&mat.opacity)||!mat.normal_scale.is_finite()||!mat.clearcoat_normal_scale.is_finite()||!(0.0..=1.0).contains(&mat.ao_map_intensity)
    {
        return Err(StudioError::InvalidScene);
    }
    if [mat.light_map_intensity,mat.env_map_intensity].iter().any(|x|!x.is_finite()||*x<0.0)||![mat.bump_scale,mat.displacement_scale,mat.displacement_bias].into_iter().all(f32::is_finite)||!mat.env_map_rotation.angles.is_finite(){return Err(StudioError::InvalidScene);}
    let env_rotation=mat.env_map_rotation.quaternion().map_err(|_|StudioError::InvalidScene)?.conjugated();
    if let Some(texture)=&mat.maps.env_map{
        if !matches!(texture.mapping,crate::TextureMapping::CubeReflection|crate::TextureMapping::EquirectangularReflection){return Err(StudioError::UnsupportedFeature("per-material environment reflection mapping"));}
        texture.sample_direction(Vector3::Y,crate::TextureFilter::Linear).map_err(|_|StudioError::UnsupportedMaterial)?;
    }
    if mat.transparent && mat.opacity == 0.0 {
        return Ok(());
    }
    if g.positions.len() > 1_000_000
        || triangles
            .len()
            .checked_add(g.indices.len() / 3)
            .is_none_or(|n| n > MAX_TRIANGLES)
    {
        return Err(StudioError::TooLarge);
    }
    let emissive = Color::linear(
        mat.emissive.r * mat.emissive_intensity,
        mat.emissive.g * mat.emissive_intensity,
        mat.emissive.b * mat.emissive_intensity,
    );
    if !emissive.is_finite() {
        return Err(StudioError::InvalidScene);
    }
    let [a, b, c] = world.columns;
    let cof = [b.cross(c), c.cross(a), a.cross(b)];
    let mirrored = a.dot(cof[0]) < 0.0;
    let norm = |n: Vector3| {
        let v = cof[0] * n.x + cof[1] * n.y + cof[2] * n.z;
        if mirrored {
            (v * (-1.0)).normalized()
        } else {
            v.normalized()
        }
    };
    // Vertex displacement is sampled in authored local geometry coordinates,
    // using original vertex normals as in the vertex shader. It does not
    // tessellate the mesh or reconstruct normals from the displaced surface.
    let displaced=if let Some(map)=&mat.maps.displacement_map{
        if g.normals.len()!=g.positions.len(){return Err(StudioError::UnsupportedFeature("displacement requires authored vertex normals"));}
        let coords=uv.get(map.channel as usize).and_then(|v|*v).ok_or(StudioError::InvalidScene)?;
        let mut positions=Vec::with_capacity(g.positions.len());
        for (i,&p) in g.positions.iter().enumerate(){
            let height=map.sample(coords[i],map.mag_filter).map_err(|_|StudioError::UnsupportedMaterial)?[0]*mat.displacement_scale+mat.displacement_bias;
            let v=p+g.normals[i]*height;if !v.is_finite(){return Err(StudioError::InvalidScene);}positions.push(v);
        }Some(positions)
    }else{None};
    // Transform each authored vertex once instead of once per indexed corner.
    let vertices: Vec<_> = displaced.as_deref().unwrap_or(&g.positions)
        .iter()
        .enumerate()
        .map(|(i, &p)| Vertex {
            position: world.point(p),
            normal: g.normals.get(i).map_or(Vector3::ZERO, |&n| norm(n)),
            uv: std::array::from_fn(|n|uv[n].and_then(|c|c.get(i)).copied().unwrap_or_default()),
            alpha: if mat.vertex_colors{alpha.and_then(|a|a.get(i)).copied().unwrap_or(1.0)}else{1.0},
            tangent:tangent.and_then(|a|a.get(i)).map(|q|{
                let d=world.columns[0]*q.x+world.columns[1]*q.y+world.columns[2]*q.z;
                crate::Vector4::new(d.x,d.y,d.z,if mirrored{-q.w}else{q.w})
            }),
            color: material_color(
                mat,
                if mat.vertex_colors {
                    g.colors.get(i).copied().unwrap_or(Color::WHITE)
                } else {
                    Color::WHITE
                },
            ),
        })
        .collect();
    if vertices
        .iter()
        .any(|v| !v.position.is_finite() || !v.color.is_finite()||!v.uv.iter().all(|uv|uv.is_finite())||!(0.0..=1.0).contains(&v.alpha)||v.tangent.is_some_and(|q|!q.is_finite()||q.w.abs()!=1.0||q.xyz()==Vector3::ZERO))
    {
        return Err(StudioError::InvalidScene);
    }
    let triangle_start=triangles.len();
    for &idx in g.indices.as_chunks::<3>().0 {
        let idx = if mirrored {
            [idx[0], idx[2], idx[1]]
        } else {
            idx
        };
        let mut v = idx.map(|i| vertices[i as usize]);
        let face = (v[1].position - v[0].position)
            .cross(v[2].position - v[0].position)
            .normalized();
        if face == Vector3::ZERO {
            continue;
        }
        for p in &mut v {
            if mat.flat_shading || p.normal == Vector3::ZERO {
                p.normal = face;
            }
        }
        let mut tangent_basis=[None;4];
        let bump_channel=if mat.maps.normal_map.is_none(){mat.maps.bump_map.as_ref().map(|m|m.channel)}else{None};
        let normal_channels=[if mat.normal_map_type==crate::NormalMapType::TangentSpace{mat.maps.normal_map.as_ref().map(|m|m.channel)}else{None},mat.maps.clearcoat_normal_map.as_ref().map(|m|m.channel),
            (mat.physical.anisotropy>0.0).then(||mat.maps.anisotropy_map.as_ref().map_or(0,|m|m.channel)),bump_channel];
        for channel in normal_channels.into_iter().flatten(){
            let channel=channel as usize;
            if channel==0&&tangent.is_some()&&bump_channel!=Some(0){continue;}
            if uv.get(channel).and_then(|v|*v).is_none_or(|v|v.is_empty()){return Err(StudioError::UnsupportedFeature("anisotropy requires UV tangent basis"));}
            if tangent_basis[channel].is_some(){continue;}
            let a=v[1].position-v[0].position;let b=v[2].position-v[0].position;
            let u1=v[1].uv[channel].x-v[0].uv[channel].x;let v1=v[1].uv[channel].y-v[0].uv[channel].y;
            let u2=v[2].uv[channel].x-v[0].uv[channel].x;let v2=v[2].uv[channel].y-v[0].uv[channel].y;
            let d=u1*v2-u2*v1;if !d.is_finite()||d.abs()<1e-12{return Err(StudioError::UnsupportedFeature("normal map degenerate UV"));}
            let tangent=(a*v2-b*v1)*(1.0/d);let bitangent=(b*u1-a*u2)*(1.0/d);
            if !tangent.is_finite()||!bitangent.is_finite(){return Err(StudioError::InvalidScene);}
            tangent_basis[channel]=Some((tangent,bitangent));
        }
        triangles.push(Triangle {
            vertices: v,
            has_uv_maps,transmission_map:mat.maps.transmission_map.clone(),thickness_map:mat.maps.thickness_map.clone(),
            model_scale:Vector3::new(a.length(),b.length(),c.length()),
            emissive,
            roughness: mat.roughness,
            metalness: mat.metalness,
            clearcoat: mat.clearcoat,
            clearcoat_roughness: mat.clearcoat_roughness,
            opacity: mat.opacity,
            transparent: mat.transparent,
            double_sided: mat.double_sided || mat.options.side==crate::MaterialSide::Double,
            back_side: mat.options.side==crate::MaterialSide::Back,
            model, map:mat.maps.map.clone(), alpha_map:mat.maps.alpha_map.clone(),
            roughness_map:mat.maps.roughness_map.clone(),metalness_map:mat.maps.metalness_map.clone(),normal_map:mat.maps.normal_map.clone(),ao_map:mat.maps.ao_map.clone(),emissive_map:mat.maps.emissive_map.clone(),tangent_basis,
            normal_scale:mat.normal_scale,clearcoat_normal_scale:mat.clearcoat_normal_scale,ao_map_intensity:mat.ao_map_intensity,
            normal_map_type:mat.normal_map_type,normal_cofactor:cof.map(|v|if mirrored{v*(-1.0)}else{v}),
            bump_map:mat.maps.bump_map.clone(),bump_scale:mat.bump_scale,light_map:mat.maps.light_map.clone(),light_map_intensity:mat.light_map_intensity,
            env_map:mat.maps.env_map.clone(),env_map_intensity:mat.env_map_intensity,env_map_rotation:env_rotation,physical:mat.physical,
            clearcoat_map:mat.maps.clearcoat_map.clone(),clearcoat_roughness_map:mat.maps.clearcoat_roughness_map.clone(),clearcoat_normal_map:mat.maps.clearcoat_normal_map.clone(),specular_intensity_map:mat.maps.specular_intensity_map.clone(),specular_color_map:mat.maps.specular_color_map.clone(),sheen_color_map:mat.maps.sheen_color_map.clone(),sheen_roughness_map:mat.maps.sheen_roughness_map.clone(),anisotropy_map:mat.maps.anisotropy_map.clone(),diffuse_roughness_map:mat.maps.diffuse_roughness_map.clone(),iridescence_map:mat.maps.iridescence_map.clone(),iridescence_thickness_map:mat.maps.iridescence_thickness_map.clone(),matcap_map:mat.maps.matcap.clone(),gradient_map:mat.maps.gradient_map.clone(),
            alpha_test:mat.options.alpha_test, tone_mapped:mat.options.tone_mapped, fog:mat.options.fog, cast_shadow, receive_shadow,shadow_only:false,
        });
    }
    if !mat.options.clipping_planes.is_empty(){
        // Material planes are authored in world coordinates, unlike
        // transformed ClippingGroup planes. Do not apply the mesh matrix.
        let input=triangles.split_off(triangle_start);
        clip_triangles(input,&mat.options.clipping_planes,mat.options.clip_intersection,mat.options.clip_shadows,triangles)?;
    }
    Ok(())
}
#[derive(Clone,Copy)]
struct LinearPrimitive { a:Vector3,b:Vector3,color:Color,color_b:Option<Color>,width:f32,alpha:f32,alpha_b:Option<f32>,transparent:bool,fog:bool,tone_mapped:bool,screen_point:bool,attenuation:bool,dash:Option<(f32,f32,f32,f32,f32)>,linear_material:Option<usize>,uv_a:Option<crate::Vector2>,uv_b:Option<crate::Vector2> }
#[derive(Default)]
struct StudioExtras{linear:Vec<LinearPrimitive>,sprites:Vec<(crate::Sprite,Affine)>,linear_materials:Vec<LinearMaterial>}
struct LinearMaterial{map:Option<std::sync::Arc<crate::Texture>>,alpha_map:Option<std::sync::Arc<crate::Texture>>,alpha_test:f32}
fn validate_linear(mat:&MeshStandardMaterial,point:bool)->Result<(),StudioError>{
    if !mat.color.is_finite()||!mat.opacity.is_finite()||!(0.0..=1.0).contains(&mat.opacity){return Err(StudioError::InvalidScene);}
    let mut unsupported=mat.maps.clone();unsupported.map=None;if point{unsupported.alpha_map=None;}
    if !(0.0..=1.0).contains(&mat.options.alpha_test){return Err(StudioError::InvalidScene);}
    if unsupported.has_any()||!mat.options.depth_test||!mat.options.depth_write||!mat.options.color_write||mat.options.blending!=crate::Blending::Normal||mat.options.alpha_hash||mat.options.stencil_write||mat.options.polygon_offset||mat.options.premultiplied_alpha||(!point&&mat.options.alpha_test!=0.0)||mat.options.depth_func!=crate::DepthFunction::LessEqual{return Err(StudioError::UnsupportedMaterial);}
    Ok(())
}
fn collect_line(line:&crate::LineObject,world:Affine,extra:&mut StudioExtras)->Result<(),StudioError>{
    let mat=&line.material;validate_linear(mat,false)?;if !mat.options.visible{return Ok(());}
    line.geometry.validate()?;line.validate_colors().map_err(|_|StudioError::InvalidScene)?;line.validate_uvs().map_err(|_|StudioError::InvalidScene)?;if line.line_distances.len()!=line.geometry.segment_count(){return Err(StudioError::InvalidScene);}
    let (width,dash)=match mat.model{crate::MaterialModel::LineBasic{linewidth}=>(linewidth,None),crate::MaterialModel::LineDashed{linewidth,scale,dash_size,gap_size}=>{
        if !scale.is_finite()||scale<=0.0||!dash_size.is_finite()||dash_size<=0.0||!gap_size.is_finite()||gap_size<0.0{return Err(StudioError::InvalidScene);}
        (linewidth,Some((scale,dash_size,gap_size)))
    },_=>return Err(StudioError::UnsupportedMaterial)};
    if !width.is_finite()||width<=0.0||width>128.0{return Err(StudioError::InvalidScene);}
    if extra.linear.len().checked_add(line.geometry.segment_count()).is_none_or(|n|n>1_000_000){return Err(StudioError::TooLarge);}
    let linear_start=extra.linear.len();
    let linear_material=if let Some(map)=&mat.maps.map{
        if map.mapping!=crate::TextureMapping::Uv||map.channel!=0||line.uvs.is_empty(){return Err(StudioError::UnsupportedFeature("line map requires UV0 coordinates"));}
        if extra.linear_materials.len()>=65_536{return Err(StudioError::TooLarge);}
        let i=extra.linear_materials.len();extra.linear_materials.push(LinearMaterial{map:Some(map.clone()),alpha_map:None,alpha_test:0.0});Some(i)
    }else{None};
    for (i,&[a,b]) in line.geometry.indices.as_chunks::<2>().0.iter().enumerate(){
        let color=|index:u32|material_color(mat,if mat.vertex_colors{line.colors.get(index as usize).copied().unwrap_or(Color::WHITE)}else{Color::WHITE});
        let c=color(a);let color_b=(!line.colors.is_empty()&&mat.vertex_colors).then(||color(b));
        let alpha=|index:u32|mat.opacity*if mat.vertex_colors{line.vertex_alpha.get(index as usize).copied().unwrap_or(1.0)}else{1.0};let (opacity,alpha_b)=(alpha(a),(!line.vertex_alpha.is_empty()&&mat.vertex_colors).then(||alpha(b)));
        let (uv_a,uv_b)=(line.uvs.get(a as usize).copied(),line.uvs.get(b as usize).copied());
        let a=world.point(line.geometry.positions[a as usize]);let b=world.point(line.geometry.positions[b as usize]);
        extra.linear.push(LinearPrimitive{a,b,color:c,color_b,width,alpha:opacity,alpha_b,transparent:mat.transparent,fog:mat.options.fog,tone_mapped:mat.options.tone_mapped,screen_point:false,attenuation:false,dash:dash.map(|(scale,on,off)|(scale,on,off,line.line_distances[i][0],line.line_distances[i][1])),linear_material,uv_a,uv_b});
    }
    if !mat.options.clipping_planes.is_empty(){
        let input=extra.linear.split_off(linear_start);
        clip_linear(input,&mat.options.clipping_planes,mat.options.clip_intersection,&mut extra.linear)?;
    }
    Ok(())
}
fn collect_points(points:&crate::Points,world:Affine,extra:&mut StudioExtras)->Result<(),StudioError>{
    let mat=&points.material;validate_linear(mat,true)?;if !mat.options.visible{return Ok(());}
    points.geometry.validate().map_err(|_|StudioError::InvalidScene)?;points.validate_vertex_alpha().map_err(|_|StudioError::InvalidScene)?;points.validate_uvs().map_err(|_|StudioError::InvalidScene)?;
    let (size,attenuation)=match mat.model{crate::MaterialModel::Points{size,size_attenuation}=>(size,size_attenuation),_=>return Err(StudioError::UnsupportedMaterial)};
    if !size.is_finite()||size<=0.0||size>128.0{return Err(StudioError::InvalidScene);}
    if extra.linear.len().checked_add(points.geometry.positions.len()).is_none_or(|n|n>1_000_000){return Err(StudioError::TooLarge);}
    let linear_start=extra.linear.len();
    let linear_material=if mat.maps.map.is_some()||mat.maps.alpha_map.is_some()||mat.options.alpha_test>0.0{
        if extra.linear_materials.len()>=65_536{return Err(StudioError::TooLarge);}
        if [mat.maps.map.as_deref(),mat.maps.alpha_map.as_deref()].into_iter().flatten().any(|t|t.mapping!=crate::TextureMapping::Uv||t.channel!=0){return Err(StudioError::UnsupportedFeature("point maps require UV0 coordinates"));}
        let i=extra.linear_materials.len();extra.linear_materials.push(LinearMaterial{map:mat.maps.map.clone(),alpha_map:mat.maps.alpha_map.clone(),alpha_test:mat.options.alpha_test});Some(i)
    }else{None};
    for (i,&p) in points.geometry.positions.iter().enumerate(){let p=world.point(p);let color=material_color(mat,if mat.vertex_colors{points.geometry.colors.get(i).copied().unwrap_or(Color::WHITE)}else{Color::WHITE});
        extra.linear.push(LinearPrimitive{a:p,b:p,color,color_b:None,width:size,alpha:mat.opacity*if mat.vertex_colors{points.vertex_alpha.get(i).copied().unwrap_or(1.0)}else{1.0},alpha_b:None,transparent:mat.transparent,fog:mat.options.fog,tone_mapped:mat.options.tone_mapped,screen_point:true,attenuation,dash:None,linear_material,uv_a:points.uvs.get(i).copied(),uv_b:None});
    }
    if !mat.options.clipping_planes.is_empty(){
        let input=extra.linear.split_off(linear_start);
        clip_linear(input,&mat.options.clipping_planes,mat.options.clip_intersection,&mut extra.linear)?;
    }
    Ok(())
}
fn linear_color(p:&LinearPrimitive,t:f32)->Color{if let Some(b)=p.color_b{let a=p.color;Color::linear(a.r+(b.r-a.r)*t,a.g+(b.g-a.g)*t,a.b+(b.b-a.b)*t)}else{p.color}}
fn linear_uv(p:&LinearPrimitive,t:f32)->Option<crate::Vector2>{let a=p.uv_a?;Some(p.uv_b.map_or(a,|b|a+(b-a)*t))}
fn line_uv_gradient(p:&LinearPrimitive,dx:f32,dy:f32,denom:f32,dt:f32)->Option<[crate::Vector2;2]>{
    if denom<=0.0||p.screen_point{return None;}
    let d=p.uv_b? - p.uv_a?;let x=d*(dx/denom*dt);let y=d*(dy/denom*dt);Some([x,y])
}
fn linear_alpha(p:&LinearPrimitive,t:f32)->f32{p.alpha_b.map_or(p.alpha,|b|p.alpha+(b-p.alpha)*t)}
fn linear_fragment(primitive:&LinearPrimitive,extras:&StudioExtras,prepared:&PreparedEnvironment,delta:crate::Vector2,radius:f32,world_t:f32,line_gradient:Option<[crate::Vector2;2]>,cached:&mut Option<([f32;3],f32)>)->Result<Option<([f32;3],f32)>,StudioError>{
    let mut color=linear_color(primitive,world_t).to_array();let mut alpha=linear_alpha(primitive,world_t);
    if let Some(index)=primitive.linear_material{
        let material=extras.linear_materials.get(index).ok_or(StudioError::InvalidScene)?;
        if material.map.is_some()||material.alpha_map.is_some(){
            if primitive.screen_point{if delta.x.abs()>radius||delta.y.abs()>radius{return Ok(None);}}else if delta.x*delta.x+delta.y*delta.y>radius*radius{return Ok(None);}
            if let Some((rgb,a))=*cached{color=rgb;alpha=a;}else{
                let inv=(2.0*radius).recip();let (uv,gradient)=if !primitive.screen_point{(linear_uv(primitive,world_t).ok_or(StudioError::InvalidScene)?,line_gradient)}else if let Some(uv)=primitive.uv_a{(uv,None)}else{(crate::Vector2::new(0.5+delta.x*inv,0.5-delta.y*inv),Some([crate::Vector2::new(inv,0.0),crate::Vector2::new(0.0,-inv)]))};
                if let Some(map)=&material.map{let tex=prepared.sample_uv(map,uv,gradient)?;for i in 0..3{color[i]*=tex[i];}alpha*=tex[3];}
                if let Some(map)=&material.alpha_map{alpha*=prepared.sample_uv(map,uv,gradient)?[1];}
                if primitive.screen_point&&primitive.uv_a.is_some(){*cached=Some((color,alpha));}
            }
        }else if delta.x*delta.x+delta.y*delta.y>radius*radius{return Ok(None);}
        alpha=alpha.clamp(0.0,1.0);if alpha<material.alpha_test||primitive.transparent&&alpha==0.0{return Ok(None);}
    }else if delta.x*delta.x+delta.y*delta.y>radius*radius{return Ok(None);}
    Ok(Some((color,alpha)))
}
fn clip_vertex(a:Vertex,b:Vertex,t:f32)->Vertex{
    let one=1.0-t;
    Vertex{position:a.position*one+b.position*t,normal:a.normal*one+b.normal*t,color:Color::linear(a.color.r*one+b.color.r*t,a.color.g*one+b.color.g*t,a.color.b*one+b.color.b*t),uv:std::array::from_fn(|n|a.uv[n]*one+b.uv[n]*t),alpha:a.alpha*one+b.alpha*t,tangent:a.tangent.zip(b.tangent).map(|(x,y)|x*one+y*t)}
}
fn clip_polygon(poly:&[Vertex],plane:crate::Plane,positive:bool)->Result<Vec<Vertex>,StudioError>{
    let mut out=Vec::with_capacity(poly.len()+1);let Some(&last)=poly.last()else{return Ok(out);};
    let distance=|p:Vector3|plane.distance_to_point(p)*if positive{1.0}else{-1.0};
    let inside=|d:f32|if positive{d>=0.0}else{d>0.0};
    let mut prev=last;let mut pd=distance(prev.position);
    for &curr in poly{
        let cd=distance(curr.position);if !pd.is_finite()||!cd.is_finite(){return Err(StudioError::InvalidScene);}
        if inside(pd)!=inside(cd){let d=pd-cd;if d==0.0||!d.is_finite(){return Err(StudioError::InvalidScene);}out.push(clip_vertex(prev,curr,(pd/d).clamp(0.0,1.0)));}
        if inside(cd){out.push(curr);}prev=curr;pd=cd;
    }Ok(out)
}
fn emit_polygon(template:&Triangle,p:&[Vertex],out:&mut Vec<Triangle>)->Result<(),StudioError>{
    if p.len()<3{return Ok(());}
    for i in 1..p.len()-1{
        let vertices=[p[0],p[i],p[i+1]];
        if (vertices[1].position-vertices[0].position).cross(vertices[2].position-vertices[0].position).normalized()==Vector3::ZERO{continue;}
        if out.len()>=MAX_TRIANGLES{return Err(StudioError::TooLarge);}
        let mut tri=template.clone();tri.vertices=vertices;out.push(tri);
    }Ok(())
}
fn validate_clip_planes(planes:&[crate::Plane])->Result<(),StudioError>{
    if planes.len()>64{return Err(StudioError::TooLarge);}
    if planes.iter().any(|p|!p.normal.is_finite()||p.normal==Vector3::ZERO||!p.constant.is_finite()){
        return Err(StudioError::InvalidScene);
    }
    Ok(())
}
fn clip_triangles(input:Vec<Triangle>,planes:&[crate::Plane],intersection:bool,clip_shadows:bool,out:&mut Vec<Triangle>)->Result<(),StudioError>{
    validate_clip_planes(planes)?;
    let push=|t:Triangle,out:&mut Vec<Triangle>|->Result<(),StudioError>{
        if out.len()>=MAX_TRIANGLES{return Err(StudioError::TooLarge);}out.push(t);Ok(())
    };
    for mut tri in input{
        if planes.is_empty()||tri.shadow_only&&!clip_shadows{push(tri,out)?;continue;}
        let(mut all_planes,mut any_plane)=(true,false);
        for &plane in planes{
            let mut full=true;
            for v in &tri.vertices{
                let d=plane.distance_to_point(v.position);if !d.is_finite(){return Err(StudioError::InvalidScene);}
                full&=d>=0.0;
            }
            all_planes&=full;any_plane|=full;
        }
        let fully_kept=if intersection{any_plane}else{all_planes};
        if fully_kept{push(tri,out)?;continue;}
        // Three material.clipShadows defaults false. Preserve a separate
        // original caster only when visible geometry actually needs clipping.
        // The visible partition is disabled for cast to avoid double-counting.
        // Outer group clipping may subsequently clip the hidden shadow
        // representation iff that group explicitly enables clipShadows.
        if !clip_shadows&&tri.cast_shadow&&!tri.shadow_only{
            let mut caster=tri.clone();caster.shadow_only=true;caster.receive_shadow=false;
            push(caster,out)?;tri.cast_shadow=false;
        }
        let mut residual=tri.vertices.to_vec();
        if intersection{
            // Keep the union of positive halfspaces. Emit disjoint pieces
            // by clipping the residual negative polygon at each plane.
            for &plane in planes{
                let kept=clip_polygon(&residual,plane,true)?;emit_polygon(&tri,&kept,out)?;
                residual=clip_polygon(&residual,plane,false)?;if residual.len()<3{break;}
            }
        }else{
            for &plane in planes{residual=clip_polygon(&residual,plane,true)?;if residual.len()<3{break;}}
            emit_polygon(&tri,&residual,out)?;
        }
    }Ok(())
}
fn clip_line(p:LinearPrimitive,plane:crate::Plane,positive:bool)->Result<Option<LinearPrimitive>,StudioError>{
    let sign=if positive{1.0}else{-1.0};let a=plane.distance_to_point(p.a)*sign;let b=plane.distance_to_point(p.b)*sign;
    if !a.is_finite()||!b.is_finite(){return Err(StudioError::InvalidScene);}
    let inside=|d:f32|if positive{d>=0.0}else{d>0.0};
    if inside(a)&&inside(b){return Ok(Some(p));}if !inside(a)&&!inside(b){return Ok(None);}
    let t=(a/(a-b)).clamp(0.0,1.0);let q=p.a+(p.b-p.a)*t;let mut out=p;
    if !inside(a){out.a=q;if p.color_b.is_some(){out.color=linear_color(&p,t);}if p.alpha_b.is_some(){out.alpha=linear_alpha(&p,t);}if p.uv_b.is_some(){out.uv_a=linear_uv(&p,t);}}else{out.b=q;if p.color_b.is_some(){out.color_b=Some(linear_color(&p,t));}if p.alpha_b.is_some(){out.alpha_b=Some(linear_alpha(&p,t));}if p.uv_b.is_some(){out.uv_b=linear_uv(&p,t);}}
    if let Some((s,on,off,start,end))=p.dash{let d=start+(end-start)*t;out.dash=Some((s,on,off,if !inside(a){d}else{start},if !inside(a){end}else{d}));}
    Ok(Some(out))
}
fn clip_linear(input:Vec<LinearPrimitive>,planes:&[crate::Plane],intersection:bool,out:&mut Vec<LinearPrimitive>)->Result<(),StudioError>{
    validate_clip_planes(planes)?;
    if planes.is_empty(){if out.len().checked_add(input.len()).is_none_or(|n|n>1_000_000){return Err(StudioError::TooLarge);}out.extend(input);return Ok(());}
    for p in input{
        let mut residual=Some(p);
        for &plane in planes{
            let Some(r)=residual else{break;};
            if intersection{
                if let Some(keep)=clip_line(r,plane,true)?{if out.len()>=1_000_000{return Err(StudioError::TooLarge);}out.push(keep);}
                residual=clip_line(r,plane,false)?;
            }else{residual=clip_line(r,plane,true)?;}
        }
        if !intersection{if let Some(r)=residual{if out.len()>=1_000_000{return Err(StudioError::TooLarge);}out.push(r);}}
    }Ok(())
}
fn lod_level(lod:&crate::Lod,world:Affine,eye:Option<(Vector3,f32)>)->Result<Option<&Node>,StudioError>{
    if lod.levels.is_empty()&&lod.children.is_empty(){return Ok(None);}
    if !lod.auto_update||eye.is_none(){
        if lod.levels.len()!=lod.children.len()||lod.current_level>=lod.children.len()||!(0.0..=1.0).contains(&lod.transition_progress){return Err(StudioError::InvalidScene);}
        if lod.transition&&lod.transition_progress>0.0{return Err(StudioError::UnsupportedFeature("active LOD transition blending"));}
        return Ok(lod.selected());
    }
    let (eye,zoom)=eye.ok_or(StudioError::InvalidScene)?;
    let (selected,progress)=lod.selection_for_distance(eye.distance_to(world.offset)/zoom).map_err(|_|StudioError::InvalidScene)?;
    if progress>0.0{return Err(StudioError::UnsupportedFeature("active LOD transition blending"));}
    Ok(lod.children.get(selected))
}
/// Derived CPU mesh view, retaining all sampled UV channels and alpha.
/// Material groups remap only referenced vertices; source typed data is unchanged.
struct PreparedTypedPrimitive{
    geometry:BufferGeometry,uvs:[Vec<crate::Vector2>;4],alpha:Vec<f32>,tangent:Vec<crate::Vector4>,material_index:usize,
}
fn prepare_typed_primitives(data:&crate::BufferGeometryData)->Result<Vec<PreparedTypedPrimitive>,StudioError>{
    data.validate().map_err(|_|StudioError::InvalidScene)?;
    let count=data.vertex_count().map_err(|_|StudioError::InvalidScene)?;
    if count>1_000_000{return Err(StudioError::TooLarge);}
    let generated;
    let index=if let Some(i)=&data.index{i.as_slice()}else{generated=(0..count as u32).collect::<Vec<_>>();generated.as_slice()};
    let start=data.draw_range.start;
    let end=start.checked_add(data.draw_range.count.unwrap_or(index.len().saturating_sub(start))).ok_or(StudioError::TooLarge)?;
    if start>end||end>index.len()||start%3!=0||end%3!=0{return Err(StudioError::InvalidScene);}
    let default=[crate::GeometryGroup{start:0,count:index.len(),material_index:0}];
    let groups=if data.groups.is_empty(){&default[..]}else{data.groups.as_slice()};
    fn read<const N:usize>(a:Option<&crate::AttributeData>,row:usize,default:[f32;N])->Result<[f32;N],StudioError>{
        let Some(a)=a else{return Ok(default);};
        if a.item_size()!=N{return Err(StudioError::InvalidScene);}
        let mut out=[0.0;N];
        for(i,v)in out.iter_mut().enumerate(){*v=a.get_component(row,i).map_err(|_|StudioError::InvalidScene)? as f32;if !v.is_finite(){return Err(StudioError::InvalidScene);}}
        Ok(out)
    }
    let uv_names=["uv","uv1","uv2","uv3"];
    let mut budget=0usize;let mut prepared=Vec::new();
    for group in groups{
        let lo=start.max(group.start);let hi=end.min(group.start.checked_add(group.count).ok_or(StudioError::TooLarge)?);
        if hi<=lo{continue;}if lo%3!=0||hi%3!=0{return Err(StudioError::InvalidScene);}
        budget=budget.checked_add(hi-lo).filter(|&n|n<=3*MAX_TRIANGLES).ok_or(StudioError::TooLarge)?;
        let mut remap=std::collections::HashMap::<u32,u32>::new();
        let mut g=BufferGeometry::default();
        let mut uvs:[Vec<crate::Vector2>;4]=std::array::from_fn(|_|Vec::new());
        let mut alpha=Vec::new();let mut tangent=Vec::new();
        let position=data.attributes.get("position");let normal=data.attributes.get("normal");let color=data.attributes.get("color");let authored_tangent=data.attributes.get("tangent");
        for &source in &index[lo..hi]{
            if let Some(&mapped)=remap.get(&source){g.indices.push(mapped);continue;}
            let row=source as usize;
            let mapped=u32::try_from(g.positions.len()).map_err(|_|StudioError::TooLarge)?;
            remap.insert(source,mapped);g.indices.push(mapped);
            let [x,y,z]=read(position,row,[0.0;3])?;g.positions.push(Vector3::new(x,y,z));
            if normal.is_some(){let [x,y,z]=read(normal,row,[0.0;3])?;g.normals.push(Vector3::new(x,y,z));}
            if let Some(c)=color{
                if c.item_size()==4{let [r,gc,b,a]=read(color,row,[1.0;4])?;g.colors.push(Color::linear(r,gc,b));alpha.push(a);}
                else{let [r,gc,b]=read(color,row,[1.0;3])?;g.colors.push(Color::linear(r,gc,b));}
            }
            if authored_tangent.is_some(){let[x,y,z,w]=read(authored_tangent,row,[0.0;4])?;tangent.push(crate::Vector4::new(x,y,z,w));}
            for(channel,name)in uv_names.into_iter().enumerate(){
                if let Some(uv)=data.attributes.get(name){let [u,v]=read(Some(uv),row,[0.0;2])?;uvs[channel].push(crate::Vector2::new(u,v));}
            }
        }
        prepared.push(PreparedTypedPrimitive{geometry:g,uvs,alpha,tangent,material_index:group.material_index});
    }
    Ok(prepared)
}
fn collect_prepared_typed(primitives:&[PreparedTypedPrimitive],materials:&[MeshStandardMaterial],override_material:Option<&MeshStandardMaterial>,tint:Color,world:Affine,triangles:&mut Vec<Triangle>,cast_shadow:bool,receive_shadow:bool)->Result<(),StudioError>{
    for p in primitives{
        let base=override_material.or_else(||materials.get(p.material_index)).ok_or(StudioError::InvalidScene)?;
        let tinted;let material=if tint==Color::WHITE{base}else{
            tinted={let mut m=base.clone();m.color=Color::linear(m.color.r*tint.r,m.color.g*tint.g,m.color.b*tint.b);m};&tinted
        };
        let channels=std::array::from_fn(|n|if p.uvs[n].is_empty(){None}else{Some(p.uvs[n].as_slice())});
        collect_mesh_channels(&p.geometry,material,world,triangles,cast_shadow,receive_shadow,channels,if p.alpha.is_empty(){None}else{Some(p.alpha.as_slice())},if p.tangent.is_empty(){None}else{Some(p.tangent.as_slice())})?;
    }
    Ok(())
}
fn collect_typed_mesh(mesh:&crate::TypedMesh,world:Affine,triangles:&mut Vec<Triangle>,override_material:Option<&MeshStandardMaterial>)->Result<(),StudioError>{
    let baked;
    let data=if mesh.geometry.morph_attributes.is_empty(){&mesh.geometry}else{baked=mesh.baked_geometry().map_err(|_|StudioError::InvalidScene)?;&baked};
    let primitives=prepare_typed_primitives(data)?;
    collect_prepared_typed(&primitives,&mesh.materials,override_material,Color::WHITE,world,triangles,mesh.cast_shadow,mesh.receive_shadow)
}
fn collect_typed_instanced(mesh:&crate::TypedInstancedMesh,world:Affine,triangles:&mut Vec<Triangle>,override_material:Option<&MeshStandardMaterial>)->Result<(),StudioError>{
    if mesh.instances.len()>100_000||mesh.materials.is_empty()||mesh.materials.len()>4096{return Err(StudioError::TooLarge);}
    let targets=mesh.geometry.morph_target_count();let mut rest=None;let mut morph_work=0usize;
    let mut pose_cost=mesh.geometry.index.as_ref().map_or(0,Vec::len);
    for a in mesh.geometry.attributes.values().chain(mesh.geometry.morph_attributes.values().flatten()){
        pose_cost=pose_cost.checked_add(a.count().checked_mul(a.item_size()).ok_or(StudioError::TooLarge)?).ok_or(StudioError::TooLarge)?;
    }
    for (id,instance) in mesh.instances.iter().enumerate(){
        if !instance.visible{continue;}
        let tint=mesh.get_color_at(id).map_err(|_|StudioError::InvalidScene)?;
        let transform=world.child(instance)?;let cast=mesh.cast_shadow||instance.cast_shadow;let receive=mesh.receive_shadow||instance.receive_shadow;
        let weights=mesh.morph_weights.get(&id);
        if weights.is_some_and(|w|w.len()!=targets||w.iter().any(|v|!v.is_finite())){return Err(StudioError::InvalidScene);}
        if let Some(weights)=weights.filter(|w|w.iter().any(|v|*v!=0.0)){
            morph_work=morph_work.checked_add(pose_cost).filter(|&n|n<=32_000_000).ok_or(StudioError::TooLarge)?;
            let baked=mesh.geometry.bake_morphs(weights).map_err(|_|StudioError::InvalidScene)?;
            let primitives=prepare_typed_primitives(&baked)?;
            collect_prepared_typed(&primitives,&mesh.materials,override_material,tint,transform,triangles,cast,receive)?;
        }else{
            if rest.is_none(){rest=Some(prepare_typed_primitives(&mesh.geometry)?);}
            collect_prepared_typed(rest.as_ref().ok_or(StudioError::InvalidScene)?,&mesh.materials,override_material,tint,transform,triangles,cast,receive)?;
        }
    }
    Ok(())
}
fn collect(
    node: &Node,
    parent: Affine,
    depth: u8,
    triangles: &mut Vec<Triangle>,
    override_material: Option<&MeshStandardMaterial>,
    extras:&mut StudioExtras,
    camera_layers:crate::Layers,
    eye:Option<(Vector3,f32)>,
) -> Result<(), StudioError> {
    if depth >= 128 {
        return Err(StudioError::TooLarge);
    }
    if !node.object().visible { return Ok(()); }
    let world = parent.child(node.object())?;
    match node {
        Node::Group(g) => {
            for child in &g.children {
                collect(child, world, depth + 1, triangles, override_material,extras,camera_layers,eye)?;
            }
        }
        Node::Mesh(m) => { if m.layers.test(camera_layers) { collect_mesh(&m.geometry, override_material.unwrap_or(&m.material), world, triangles,m.cast_shadow,m.receive_shadow)?; } },
        Node::Light(_) | Node::Camera(_) => {},
        Node::Instanced(m) => {
            if !m.layers.test(camera_layers) { return Ok(()); }
            if m.instances.len() > 100_000
                || m.instances
                    .len()
                    .checked_mul(m.geometry.indices.len() / 3)
                    .and_then(|n| n.checked_add(triangles.len()))
                    .is_none_or(|n| n > MAX_TRIANGLES)
            {
                return Err(StudioError::TooLarge);
            }
            for (index, i) in m.instances.iter().enumerate() {
                if !i.visible { continue; }
                let factor=m.get_color_at(index).map_err(|_|StudioError::InvalidScene)?;
                let base=override_material.unwrap_or(&m.material);
                let tinted;
                let material=if factor==Color::WHITE {base} else {
                    tinted={let mut mat=base.clone();mat.color=Color::linear(mat.color.r*factor.r,mat.color.g*factor.g,mat.color.b*factor.b);mat};
                    &tinted
                };
                collect_mesh(&m.geometry,material,world.child(i)?,triangles,m.cast_shadow||i.cast_shadow,m.receive_shadow||i.receive_shadow)?;
            }
        }
        Node::Additional(extra) => match extra.as_ref() {
            crate::AdditionalObject::TypedInstanced(m)=>{if m.layers.test(camera_layers){collect_typed_instanced(m,world,triangles,override_material)?;}},
            crate::AdditionalObject::TypedMesh(m)=>{if m.layers.test(camera_layers){
                collect_typed_mesh(m,world,triangles,override_material)?;
            }},
            crate::AdditionalObject::MultiMesh(m)=>{if m.layers.test(camera_layers){for p in &m.primitives{collect_mesh(&p.geometry,override_material.unwrap_or(&p.material),world,triangles,m.cast_shadow,m.receive_shadow)?;}}},
            crate::AdditionalObject::Lod(lod) => {
                
                // Auto-fit studio has no fixed world camera distance; use the
                // selected authored level. Explicit camera renderer will update LOD.
                if let Some(child)=lod_level(lod,world,eye)?{collect(child,world,depth+1,triangles,override_material,extras,camera_layers,eye)?;}
            }
            crate::AdditionalObject::Batched(batch) => {
                if !batch.layers.test(camera_layers){return Ok(());}
                for instance in batch.instances.iter().flatten(){
                    if !instance.object.visible{continue;}
                    let g=batch.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(StudioError::InvalidScene)?;
                    if !instance.color.is_finite(){return Err(StudioError::InvalidScene);}
                    let base=override_material.unwrap_or(&batch.material);
                    let tinted;let material=if instance.color==Color::WHITE{base}else{
                        tinted={let mut m=base.clone();m.color=Color::linear(m.color.r*instance.color.r,m.color.g*instance.color.g,m.color.b*instance.color.b);m};&tinted
                    };
                    collect_mesh(g,material,world.child(&instance.object)?,triangles,batch.cast_shadow||instance.object.cast_shadow,batch.receive_shadow||instance.object.receive_shadow)?;
                }
            }
            crate::AdditionalObject::Clipping(group) => {
                let triangle_start=triangles.len();let line_start=extras.linear.len();let sprite_start=extras.sprites.len();
                for child in &group.children{collect(child,world,depth+1,triangles,override_material,extras,camera_layers,eye)?;}
                if group.enabled&&!group.clipping_planes.is_empty(){
                    if group.clipping_planes.len()>64{return Err(StudioError::TooLarge);}
                    if extras.sprites.len()!=sprite_start{return Err(StudioError::UnsupportedFeature("clipped camera-facing sprite"));}
                    let [a,b,c]=world.columns;let p=world.offset;
                    let matrix=crate::Matrix4::from_array([a.x,a.y,a.z,0.0,b.x,b.y,b.z,0.0,c.x,c.y,c.z,0.0,p.x,p.y,p.z,1.0]);
                    let mut planes=group.clipping_planes.clone();for plane in &mut planes{plane.apply_matrix4(matrix).map_err(|_|StudioError::InvalidScene)?;}
                    let input=triangles.split_off(triangle_start);clip_triangles(input,&planes,group.clip_intersection,group.clip_shadows,triangles)?;
                    let input=extras.linear.split_off(line_start);clip_linear(input,&planes,group.clip_intersection,&mut extras.linear)?;
                }
            }
            crate::AdditionalObject::Line(line)|crate::AdditionalObject::LineLoop(line)|crate::AdditionalObject::LineSegments(line) => {if line.layers.test(camera_layers){collect_line(line,world,extras)?;}}
            crate::AdditionalObject::Points(points) => {if points.layers.test(camera_layers){collect_points(points,world,extras)?;}}
            crate::AdditionalObject::Sprite(sprite) => {
                if sprite.layers.test(camera_layers) {
                    if extras.sprites.len()>=100_000{return Err(StudioError::TooLarge);}
                    extras.sprites.push((sprite.clone(),world));
                }
            }
        }

    }
    Ok(())
}
fn collect_scene(scene: &Scene,camera_layers:crate::Layers,eye:Option<(Vector3,f32)>) -> Result<(Vec<Triangle>,StudioExtras), StudioError> {
    let mut triangles = Vec::new();let mut extras=StudioExtras::default();
    for node in &scene.children {
        collect(node, Affine::IDENTITY, 0, &mut triangles, scene.override_material.as_ref(),&mut extras,camera_layers,eye)?;
    }
    Ok((triangles,extras))
}
/// CPU analogue of r188's shadow-radius/map-texel Vogel filter. Kernels
/// are built once per authored light, never with per-fragment trigonometry.
#[derive(Clone)]
struct ShadowKernel{
    offsets:Vec<[f32;2]>,
    texel_radius:[f32;2],
    directional_footprint:Option<[f32;2]>,
}
impl ShadowKernel{
    fn new(light:&Light)->Result<Self,StudioError>{
        let p=light.shadow_parameters;
        if !light.cast_shadow{return Ok(Self{offsets:vec![[0.0;2]],texel_radius:[0.0;2],directional_footprint:None});}
        p.validate().map_err(|_|StudioError::InvalidScene)?;
        if p.radius==0.0||p.blur_samples==1{
            return Ok(Self{offsets:vec![[0.0;2]],texel_radius:[0.0;2],directional_footprint:None});
        }
        let map=if light.kind==LightKind::Point{[p.map_size[0];2]}else{p.map_size};
        let texels:[f32;2]=std::array::from_fn(|i|p.radius/map[i]as f32);
        let directional_footprint=if light.kind==LightKind::Directional{
            match light.shadow_camera.as_deref(){
                Some(crate::CameraNode::Orthographic(camera))=>{
                    let m=camera.projection_matrix.elements;
                    let size=[2.0/m[0].abs(),2.0/m[5].abs()];
                    if size.iter().any(|v|!v.is_finite()||*v<=0.0){return Err(StudioError::InvalidScene);}
                    Some([size[0]*texels[0],size[1]*texels[1]])
                },
                _=>None,
            }
        }else{None};
        let texel_radius=if light.kind==LightKind::Directional{texels}else{
            let plane_scale=if light.kind==LightKind::Spot{
                match light.shadow_camera.as_deref(){
                    Some(crate::CameraNode::Perspective(camera))=>{
                        let m=camera.projection_matrix.elements;
                        [2.0/m[0].abs(),2.0/m[5].abs()]
                    },
                    _=>{
                        let t=2.0*light.angle.min(std::f32::consts::FRAC_PI_2-1e-4).tan();
                        [t*light.spot_aspect.unwrap_or(1.0),t]
                    },
                }
            }else{[2.0,2.0]};
            [texels[0]*plane_scale[0],texels[1]*plane_scale[1]]
        };
        if texel_radius.iter().any(|v|!v.is_finite()||*v<0.0)||
            directional_footprint.is_some_and(|v|v.iter().any(|v|!v.is_finite()||*v<0.0)){
            return Err(StudioError::InvalidScene);
        }
        let mut offsets=Vec::with_capacity(p.blur_samples as usize);
        for i in 0..p.blur_samples{
            let distance=((i as f32+0.5)/p.blur_samples as f32).sqrt();
            let phi=i as f32*2.3999631;
            let (sin,cos)=phi.sin_cos();
            offsets.push([distance*cos,distance*sin]);
        }
        Ok(Self{offsets,texel_radius,directional_footprint})
    }
}
#[derive(Clone)]
struct WorldLight {
    light: Light,
    position: Vector3,
    direction: Vector3,
    area_axes:[Vector3;2],
    spot_axes:[Vector3;2],
    shadow_kernel:ShadowKernel,
}

fn collect_lights(scene: &Scene,camera_layers:crate::Layers,eye:Option<(Vector3,f32)>) -> Result<Vec<WorldLight>, StudioError> {
    fn visit(
        node: &Node,
        parent: Affine,
        depth: u8,
        out: &mut Vec<WorldLight>,
        camera_layers:crate::Layers,eye:Option<(Vector3,f32)>,
    ) -> Result<(), StudioError> {
        if depth >= 128 {
            return Err(StudioError::TooLarge);
        }
        if !node.object().visible { return Ok(()); }
        let world = parent.child(node.object())?;
        match node {
            Node::Group(g) => {
                for child in &g.children {
                    visit(child, world, depth + 1, out,camera_layers,eye)?;
                }
            }
            Node::Light(l) => {
                if !l.layers.test(camera_layers) { return Ok(()); }
                if out.len() >= 64 {
                    return Err(StudioError::TooLarge);
                }
                let valid_color = |color: Color| {
                    color.to_array().into_iter().all(|c| c.is_finite() && c >= 0.0)
                };
                if !valid_color(l.color)
                    || !valid_color(l.ground_color)
                    || !l.intensity.is_finite()
                    || l.intensity < 0.0
                    || !l.target.is_finite()
                    || !l.distance.is_finite()
                    || l.distance < 0.0
                    || !l.decay.is_finite()
                    || l.decay < 0.0
                    || !l.angle.is_finite()
                    || !(0.0..=std::f32::consts::FRAC_PI_2).contains(&l.angle)
                    || !(0.0..=1.0).contains(&l.penumbra)
                {
                    return Err(StudioError::InvalidScene);
                }
                let direction = match l.kind {
                    LightKind::Directional | LightKind::Spot => {
                        (world.offset - parent.point(l.target)).normalized()
                    }
                    LightKind::Hemisphere => world.offset.normalized(),
                    LightKind::RectArea=>world.columns[0].cross(world.columns[1]).normalized()*(-1.0),
                    _ => Vector3::Y,
                };
                l.validate_spot_projection().map_err(|_|StudioError::InvalidScene)?;
                if l.kind==LightKind::RectArea&&(!l.area_size.is_finite()||l.area_size.x<=0.0||l.area_size.y<=0.0){return Err(StudioError::InvalidScene);}
                if l.kind==LightKind::Probe&&l.harmonics.is_none_or(|h|h.coefficients.iter().any(|v|!v.is_finite())){return Err(StudioError::InvalidScene);}
                if direction == Vector3::ZERO {
                    return Err(StudioError::InvalidScene);
                }
                let mut right=parent.vector(l.up).cross(direction).normalized();
                if right==Vector3::ZERO{right=(if direction.y.abs()<0.9{Vector3::Y}else{Vector3::X}).cross(direction).normalized();}
                let spot_axes=[right,direction.cross(right).normalized()];
                out.push(WorldLight {
                    light: l.clone(),
                    position: world.offset,
                    direction,
                    area_axes:[world.columns[0]*l.area_size.x,world.columns[1]*l.area_size.y],spot_axes,
                    shadow_kernel:ShadowKernel::new(l)?,
                });
            }
            Node::Additional(extra) => match extra.as_ref(){
                crate::AdditionalObject::Lod(lod)=>{if let Some(child)=lod_level(lod,world,eye)?{visit(child,world,depth+1,out,camera_layers,eye)?;}}
                crate::AdditionalObject::Clipping(group)=>{for child in &group.children{visit(child,world,depth+1,out,camera_layers,eye)?;}}
                _=>{}
            },
            Node::Mesh(_) | Node::Instanced(_) | Node::Camera(_) => {}
        }
        Ok(())
    }
    let mut out = Vec::new();
    for node in &scene.children {
        visit(node, Affine::IDENTITY, 0, &mut out,camera_layers,eye)?;
    }
    Ok(out)
}

fn axes(view: StudioView) -> [Vector3; 3] {
    let camera = match view {
        StudioView::Front => Vector3::Z,
        StudioView::Back => Vector3::Z * -1.0,
        StudioView::Left => Vector3::X * -1.0,
        StudioView::Right => Vector3::X,
        StudioView::Top => Vector3::Y,
        StudioView::Isometric => Vector3::new(1.0, 0.65, 1.0).normalized(),
    };
    let up = if view == StudioView::Top {
        Vector3::Z * -1.0
    } else {
        Vector3::Y
    };
    let right = up.cross(camera).normalized();
    [right, camera.cross(right).normalized(), camera]
}
fn encode(x: f32) -> u8 {
    let v = x.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

#[derive(Clone, Copy)]
struct LightTerms {
    diffuse: f32,
    specular: f32,
    fresnel: f32,
}
/// GGX normal distribution, Smith masking-shadowing and Schlick Fresnel
/// approximation for a directional source. The terms are shared across RGB.
fn light_terms(n: Vector3, v: Vector3, l: Vector3, roughness: f32, intensity: f32) -> LightTerms {
    let nv = n.dot(v).max(0.0);
    let nl = n.dot(l).max(0.0);
    if nl <= 0.0 || nv <= 0.0 {
        return LightTerms {
            diffuse: 0.0,
            specular: 0.0,
            fresnel: 0.0,
        };
    }
    let h = (v + l).normalized();
    let nh = n.dot(h).clamp(0.0, 1.0);
    let vh = v.dot(h).clamp(0.0, 1.0);
    let a = roughness.max(0.045).powi(2);
    let a2 = a * a;
    let denominator = nh * nh * (a2 - 1.0) + 1.0;
    let distribution = a2 / (std::f32::consts::PI * denominator * denominator);
    let g1 = |cos: f32| 2.0 * cos / (cos + (a2 + (1.0 - a2) * cos * cos).sqrt());
    let gv_over_nv = 2.0 / (nv + (a2 + (1.0 - a2) * nv * nv).sqrt());
    let specular = distribution * gv_over_nv * g1(nl) * 0.25 * intensity;
    LightTerms {
        diffuse: nl * intensity / std::f32::consts::PI,
        specular,
        fresnel: (1.0 - vh).powi(5),
    }
}
/// The anisotropic GGX distribution and correlated Smith visibility use
/// independent roughness along the material tangent and bitangent.
/// The isotropic path remains unchanged for zero anisotropy.
fn anisotropic_terms(n:Vector3,v:Vector3,l:Vector3,roughness:f32,intensity:f32,basis:(Vector3,Vector3,f32))->LightTerms{
    let nv=n.dot(v).max(0.0);let nl=n.dot(l).max(0.0);
    if nv<=0.0||nl<=0.0{return LightTerms{diffuse:0.0,specular:0.0,fresnel:0.0};}
    let(t,b,strength)=basis;let half=(v+l).normalized();let nh=n.dot(half).clamp(0.0,1.0);
    let alpha=roughness.max(0.045).powi(2);let along=alpha+(1.0-alpha)*strength*strength;
    let q=(t.dot(half)/along).powi(2)+(b.dot(half)/alpha).powi(2)+nh*nh;
    let distribution=1.0/(std::f32::consts::PI*along*alpha*q*q).max(1e-12);
    let projected=|dir:Vector3,cos:f32|((along*t.dot(dir)).powi(2)+(alpha*b.dot(dir)).powi(2)+cos*cos).sqrt();
    let visibility=0.5/(nl*projected(v,nv)+nv*projected(l,nl)).max(1e-12);
    LightTerms{diffuse:nl*intensity/std::f32::consts::PI,specular:distribution*visibility*nl*intensity,fresnel:(1.0-v.dot(half).clamp(0.0,1.0)).powi(5)}
}
/// The studio has a broad overhead hemisphere and two emitting panels.
/// Treat each panel as a spherical Gaussian. Broadening its lobe by roughness
/// while reducing its peak approximates an energy-preserving prefilter;
/// it is not a sampled HDR cubemap or a full split-sum BRDF integration.
#[derive(Clone, Copy)]
struct EnvironmentTerms {
    diffuse: [f32; 3],
    reflected: [f32; 3],
    grazing: f32,
    roughness: f32,
}

fn legacy_environment_terms(
    normal: Vector3,
    view: Vector3,
    key: Vector3,
    fill: Vector3,
    roughness: f32,
) -> EnvironmentTerms {
    let nv = normal.dot(view).clamp(0.0, 1.0);
    let reflected = normal * (2.0 * nv) - view;
    let blur = roughness * roughness;
    // A product of Gaussian lobes on the tangent plane motivates the
    // width/peak tradeoff. Clamp the dot product at unit length for numerical
    // roundoff and avoid singular point emitters at zero roughness.
    let panel = |direction: Vector3, sharpness: f32, radiance: f32| {
        let width = 1.0 + sharpness * blur * 0.42;
        let cosine = reflected.dot(direction).clamp(-1.0, 1.0);
        (radiance / width) * ((cosine - 1.0) * sharpness / width).exp()
    };
    let upper = (normal.y * 0.5 + 0.5).clamp(0.0, 1.0);
    let reflected_upper = (reflected.y * 0.5 + 0.5).clamp(0.0, 1.0);
    let key = panel(key, 18.0, 5.0);
    let fill = panel(fill, 9.0, 2.2);
    let sky = 0.13 + 0.38 * reflected_upper;
    EnvironmentTerms {
        diffuse: [
            0.24 + 0.25 * upper,
            0.23 + 0.25 * upper,
            0.22 + 0.28 * upper,
        ],
        reflected: [
            sky + key + fill * 0.86,
            sky + key * 0.93 + fill * 0.95,
            sky * 1.08 + key * 0.80 + fill,
        ],
        grazing: (1.0 - nv).powi(5),
        roughness,
    }
}
/// Procedural HDR photo-studio environment: dark lower/side surroundings
/// and anisotropic softbox/strip highlights. Distinct diffuse irradiance and
/// reflected radiance avoid bathing the metal in a constant gray field.
/// Roughness broadens each lobe and lowers its peak (approximate GGX
/// prefilter, not a numerical PMREM convolution).
#[cfg(test)]
fn environment_terms(normal:Vector3,view:Vector3,key:Vector3,fill:Vector3,roughness:f32)->EnvironmentTerms{
    let nv=normal.dot(view).clamp(0.0,1.0);
    environment_terms_directed(normal,nv,key,fill,roughness,normal*(2.0*nv)-view)
}
fn environment_terms_directed(normal:Vector3,nv:f32,key:Vector3,fill:Vector3,roughness:f32,reflected:Vector3)->EnvironmentTerms{
    let sky=((normal.y+1.0)*0.5).clamp(0.0,1.0);
    EnvironmentTerms{
        diffuse:[0.12+0.31*sky,0.13+0.32*sky,0.145+0.345*sky],
        reflected:studio_reflection(reflected,key,fill,roughness),
        grazing:(1.0-nv).powi(5),roughness,
    }
}
fn studio_reflection(reflected:Vector3,key:Vector3,fill:Vector3,roughness:f32)->[f32;3]{
    let blur=roughness*roughness;
    let panel=|direction:Vector3,sharp:[f32;2],radiance:f32|{
        // Orthogonal emitter axes, using an alternate pole near vertical.
        let u=direction.cross(if direction.y.abs()<0.95{Vector3::Y}else{Vector3::X}).normalized();
        let v=direction.cross(u);
        let x=reflected.dot(u);let y=reflected.dot(v);
        let back=1.0-reflected.dot(direction).clamp(-1.0,1.0);
        let wx=1.0+sharp[0]*blur*0.48;let wy=1.0+sharp[1]*blur*0.48;
        let sx=sharp[0]/wx;let sy=sharp[1]/wy;
        // The extra longitudinal term prevents the opposite hemisphere
        // from reflecting an artificial duplicate of the panel.
        let exponent=-0.5*(sx*x*x+sy*y*y+sx.min(sy)*back*back);
        radiance/(wx*wy).sqrt()*exponent.exp()
    };
    let key_r=panel(key,[45.0,11.0],6.2);
    let fill_r=panel(fill,[16.0,28.0],2.6);
    let rim=((key+fill)*(-0.7)+Vector3::Y*0.8).normalized();
    let rim_r=if rim==Vector3::ZERO{0.0}else{panel(rim,[48.0,8.0],3.3)};
    let sky_r=((reflected.y+1.0)*0.5).clamp(0.0,1.0);
    let reflected_base=0.055+0.24*sky_r*sky_r+0.12*blur;
    [
        reflected_base+key_r+fill_r*0.82+rim_r*0.88,
        reflected_base*1.025+key_r*0.94+fill_r*0.91+rim_r*0.94,
        reflected_base*1.10+key_r*0.84+fill_r+rim_r,
    ]
}
/// r188's roughness-blended environment direction avoids gathering
/// excess radiance from below the tangent plane on very rough surfaces.
/// The anisotropic specular lobe uses a bitangent-constrained bent
/// normal (Filament IBL approximation), not the Lambert diffuse normal.
fn environment_direction(normal:Vector3,view:Vector3,roughness:f32,anisotropy:Option<(Vector3,Vector3,f32)>,retro:bool)->Vector3{
    let mut bent=normal;
    if let Some((_,b,strength))=anisotropy{
        let plane=(b.cross(view)).cross(b).normalized();
        if plane!=Vector3::ZERO{
            let factor=(1.0-strength*(1.0-roughness)).clamp(0.0,1.0).powi(4);
            let n=(plane*(1.0-factor)+normal*factor).normalized();
            if n!=Vector3::ZERO{bent=n;}
        }
    }
    let direction=if retro{view}else{bent*(2.0*bent.dot(view))-view};
    let mix=roughness.powi(4);
    let result=(direction*(1.0-mix)+bent*mix).normalized();
    if result==Vector3::ZERO{bent}else{result}
}
/// Directional GGX split-sum integration, following the physical integral
/// used by r188's generateDFGLUT.js and Karis's IBL derivation. Generate
/// native f32 coefficients once, rather than shipping upstream LUT bytes.
fn dfg_integral(nv:f32,roughness:f32)->[f32;2]{
    const N:usize=16;const SAMPLES:usize=4096;
    static LUT:std::sync::OnceLock<[[[f32;2];N];N]>=std::sync::OnceLock::new();
    let data=LUT.get_or_init(||{
        let mut lut=[[[0.0;2];N];N];
        // Reuse each roughness's stratified GGX half-vector sequence.
        // Equal-probability azimuth and reversed-bit polar samples.
        let azimuth:Vec<_>=(0..SAMPLES).map(|i|{
            let a=std::f64::consts::TAU*(i as f64+0.5)/SAMPLES as f64;a.cos()
        }).collect();
        for x in 0..N{
            let r=(x as f64+0.5)/N as f64;let a2=r.powi(4);
            let half:Vec<_>=(0..SAMPLES).map(|i|{
                let u=(i as u32).reverse_bits() as f64/4_294_967_296.0;
                let z=((1.0-u)/(1.0+(a2-1.0)*u)).clamp(0.0,1.0).sqrt();
                [azimuth[i]*(1.0-z*z).max(0.0).sqrt(),z]
            }).collect();
            for y in 0..N{
                let nv=(y as f64+0.5)/N as f64;let vx=(1.0-nv*nv).sqrt();
                let root_v=(a2+(1.0-a2)*nv*nv).sqrt();
                let mut sum=[0.0f64;2];
                for &[hx,hz] in &half{
                    let vh=(vx*hx+nv*hz).clamp(0.0,1.0);
                    let nl=2.0*vh*hz-nv;
                    if nl<=0.0||hz==0.0{continue;}
                    let root_l=(a2+(1.0-a2)*nl*nl).sqrt();
                    // Correlated Smith visibility times the reflected
                    // direction Jacobian for NDF half-vector sampling.
                    let denominator=nl*root_v+nv*root_l;
                    let weight=2.0*vh*nl/(denominator*hz);
                    let fresnel=(1.0-vh).powi(5);
                    sum[0]+=(1.0-fresnel)*weight;
                    sum[1]+=fresnel*weight;
                }
                // Numerical integration can very slightly overestimate
                // unit reflected energy. Normalize only the overshoot.
                let inv=1.0/(SAMPLES as f64).max(sum[0]+sum[1]);
                lut[y][x]=[(sum[0]*inv)as f32,(sum[1]*inv)as f32];
            }
        }
        lut
    });
    let coordinate=|v:f32|{let z=(v.clamp(0.0,1.0)*N as f32-0.5).clamp(0.0,(N-1)as f32);
        let i=z.floor()as usize;(i,(i+1).min(N-1),z-i as f32)};
    let (x0,x1,tx)=coordinate(roughness);let (y0,y1,ty)=coordinate(nv);
    std::array::from_fn(|k|{
        let a=data[y0][x0][k]+(data[y0][x1][k]-data[y0][x0][k])*tx;
        let b=data[y1][x0][k]+(data[y1][x1][k]-data[y1][x0][k])*tx;
        a+(b-a)*ty
    })
}
/// Fdez-Agüera energy closure for the lost single-scatter lobe. Use the
/// integrated DFG coefficients, not a roughness-only Schlick reduction.
fn dfg_scatter(f0:f32,f90:f32,[a,b]:[f32;2])->f32{
    let single=(f0*a+f90*b).clamp(0.0,1.0);
    let missing=(1.0-a-b).clamp(0.0,1.0);
    let average=f0+(1.0-f0)/21.0;
    let multiple=single*average*missing/(1.0-missing*average).max(1e-6);
    (single+multiple).clamp(0.0,1.0)
}
#[derive(Clone, Copy)]
struct SurfaceLighting {
    environment: EnvironmentTerms,
    dfg:Option<[f32;2]>,
    direct_diffuse: [f32; 3],
    direct_diffuse_grazing:[f32;3],direct_eon_multi_grazing:[f32;3],
    direct_eon_multi:[f32;3],eon_average:f32,eon_view:f32,
    direct_f0: [f32; 3],
    direct_grazing: [f32; 3],
    coat_specular: [f32; 3],
    coat_transmit: f32,
    sheen_direct:[f32;3],sheen_color:[f32;3],sheen_albedo:f32,
    film_amount:f32,film_ior:f32,film_thickness:f32,film_cos:f32,
    lambert: [f32;3],
    phong: [f32;3],
    toon: [f32;3],
}

impl SurfaceLighting {
    fn new(environment: EnvironmentTerms, coat_transmit: f32) -> Self {
        Self {
            environment,
            dfg:None,
            direct_diffuse: [0.0; 3],
            direct_diffuse_grazing:[0.0;3],direct_eon_multi_grazing:[0.0;3],
            direct_eon_multi:[0.0;3],eon_average:1.0,eon_view:1.0,
            direct_f0: [0.0; 3],
            direct_grazing: [0.0; 3],
            coat_specular: [0.0; 3],
            coat_transmit,
            sheen_direct:[0.0;3],sheen_color:[0.0;3],sheen_albedo:0.0,
            film_amount:0.0,film_ior:1.0,film_thickness:0.0,film_cos:1.0,
            lambert:[0.0;3],phong:[0.0;3],toon:[0.0;3],
        }
    }

    fn direct(&mut self, terms: LightTerms, coat: Option<LightTerms>, color: Color, clearcoat: f32, retro:Option<(LightTerms,f32)>, rough_diffuse:Option<[f32;2]>) {
        for (i, c) in color.to_array().into_iter().enumerate() {
            let (fresnel,f0,grazing)=if let Some((r,w))=retro{
                (terms.fresnel+(r.fresnel-terms.fresnel)*w,
                 (1.0-w)*terms.specular*(1.0-terms.fresnel)+w*r.specular*(1.0-r.fresnel),
                 (1.0-w)*terms.specular*terms.fresnel+w*r.specular*r.fresnel)
            }else{(terms.fresnel,terms.specular*(1.0-terms.fresnel),terms.specular*terms.fresnel)};
            if let Some([single,multiple])=rough_diffuse{
                let weighted=terms.diffuse*(1.0-fresnel)*c;
                self.direct_diffuse[i]+=weighted*single;
                self.direct_eon_multi[i]+=weighted*multiple;
                if self.dfg.is_some(){
                    let grazing=terms.diffuse*fresnel*c;
                    self.direct_diffuse_grazing[i]+=grazing*single;
                    self.direct_eon_multi_grazing[i]+=grazing*multiple;
                }
            }else{
                self.direct_diffuse[i]+=terms.diffuse*(1.0-fresnel)*c;
                if self.dfg.is_some(){self.direct_diffuse_grazing[i]+=terms.diffuse*fresnel*c;}
            }
            self.direct_f0[i]+=f0*c;
            self.direct_grazing[i]+=grazing*c;
            if let Some(coat) = coat {
                self.coat_specular[i] +=
                    (0.04 + 0.96 * coat.fresnel) * coat.specular * clearcoat * c;
            }
        }
    }
}

fn distance_attenuation(distance: f32, cutoff: f32, decay: f32) -> f32 {
    let falloff = 1.0 / distance.powf(decay).max(0.01);
    if cutoff > 0.0 {
        let remain = (1.0 - (distance / cutoff).powi(4)).clamp(0.0, 1.0);
        falloff * remain * remain
    } else {
        falloff
    }
}

fn spot_attenuation(cosine: f32, angle: f32, penumbra: f32) -> f32 {
    let outer = angle.cos();
    let inner = (angle * (1.0 - penumbra)).cos();
    if inner <= outer {
        return if cosine >= outer { 1.0 } else { 0.0 };
    }
    let t = ((cosine - outer) / (inner - outer)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn shadow_bvh(triangles:&[Triangle],lights:&[WorldLight],ambient_occlusion:Option<crate::AmbientOcclusion>)->Result<Option<crate::TriangleBvh>,StudioError>{
    let shadow=lights.iter().any(|l|l.light.cast_shadow&&matches!(l.light.kind,LightKind::Directional|LightKind::Point|LightKind::Spot|LightKind::RectArea));
    if !triangles.iter().any(|t|t.receive_shadow)||!shadow&&ambient_occlusion.is_none(){return Ok(None);}
    if triangles.iter().any(|t|t.cast_shadow&&(t.transparent_pass()||t.alpha_test>0.0)){return Err(StudioError::UnsupportedFeature("transparent/transmissive/alpha masked shadow caster"));}
    let geometry=triangles.iter().filter(|t|t.cast_shadow).filter_map(|t|{
        let [a,b,c]=t.vertices.map(|v|v.position);let tri=crate::Triangle::new(a,b,c);
        (tri.normal()!=Vector3::ZERO).then_some(tri)
    }).collect::<Vec<_>>();
    Ok(Some(crate::TriangleBvh::new(geometry).map_err(|_|StudioError::InvalidScene)?))
}
fn requested_ray_taps(lights:&[WorldLight],ao:Option<crate::AmbientOcclusion>)->u64{
    let direct=lights.iter().filter(|l|l.light.cast_shadow&&l.light.shadow_parameters.intensity>0.0&&
        matches!(l.light.kind,LightKind::Directional|LightKind::Point|LightKind::Spot|LightKind::RectArea))
        .map(|l|l.shadow_kernel.offsets.len()as u64*if l.light.kind==LightKind::RectArea{4}else{1}).sum::<u64>();
    direct+ao.filter(|a|a.strength>0.0).map_or(0,|a|u64::from(a.samples))
}
fn automatic_work_limits(pixels:usize,requested:u64,caster_count:usize)->StudioWorkLimits{
    let cap=StudioWorkLimits::default();
    let demand=(pixels as u64).saturating_mul(requested.max(1));
    let levels=u64::from(usize::BITS-caster_count.max(1).leading_zeros());
    let per_ray_estimate=24+6*levels;
    StudioWorkLimits{
        max_rays:demand.saturating_mul(2).clamp(1_000_000,cap.max_rays),
        max_bvh_work:demand.saturating_mul(per_ray_estimate).clamp(60_000_000,cap.max_bvh_work),
        max_work_per_ray:caster_count.saturating_mul(3).saturating_add(64).clamp(8192,cap.max_work_per_ray),
        ..cap
    }
}
struct ShadowContext<'a>{
    bvh:&'a crate::TriangleBvh,
    work:std::cell::Cell<u64>,rays:std::cell::Cell<u64>,clear:std::cell::Cell<u64>,
    limits:StudioWorkLimits,caster_span:f32,ao_kernel:Vec<[f32;3]>,
}
impl<'a> ShadowContext<'a>{
    fn new(bvh:&'a crate::TriangleBvh,limits:StudioWorkLimits,ao:Option<crate::AmbientOcclusion>)->Self{
        let caster_span=bvh.root_bounds().map_or(0.0,|b|{let d=b.max-b.min;d.x.max(d.y).max(d.z)});
        // Identical f32 Vogel hemisphere coefficients previously computed
        // for each fragment. The caller's basis and normalize remain intact.
        let ao_kernel=if let Some(ao)=ao{
            (0..ao.samples).map(|i|{
                let u=(f32::from(i)+0.5)/f32::from(ao.samples);
                let phi=f32::from(i)*2.3999631;let (sin,cos)=phi.sin_cos();
                let r=u.sqrt();[r*cos,r*sin,(1.0-u).sqrt()]
            }).collect()
        }else{Vec::new()};
        Self{bvh,work:std::cell::Cell::new(0),rays:std::cell::Cell::new(0),clear:std::cell::Cell::new(0),limits,caster_span,ao_kernel}
    }
    fn charge_work(&self,n:u64)->Result<(),StudioError>{
        let used=self.work.get().checked_add(n).ok_or(StudioError::TooLarge)?;
        if used>self.limits.max_bvh_work{return Err(budget_error(StudioBudgetKind::BvhWork,used,self.limits.max_bvh_work));}
        self.work.set(used);Ok(())
    }
    fn charge_ray(&self)->Result<(),StudioError>{
        let used=self.rays.get()+1;
        if used>self.limits.max_rays{return Err(budget_error(StudioBudgetKind::Rays,used,self.limits.max_rays));}
        self.rays.set(used);Ok(())
    }
    fn certified_clear(&self,n:usize)->Result<(),StudioError>{
        self.clear.set(self.clear.get().checked_add(n as u64).ok_or(StudioError::TooLarge)?);Ok(())
    }
}
fn work_report(context:Option<&ShadowContext<'_>>,pixels:usize,requested:u64,limits:StudioWorkLimits,samples:u64,visibility:u64,transmission_samples:u64)->StudioWorkReport{
    StudioWorkReport{raster_pixels:pixels,requested_rays_per_pixel:requested,
        rays:context.map_or(0,|c|c.rays.get()),bvh_work:context.map_or(0,|c|c.work.get()),
        certified_clear_rays:context.map_or(0,|c|c.clear.get()),raster_samples:samples,
        visibility_samples:visibility,transmission_samples,limits}
}
fn ray_occluded(bvh:Option<&ShadowContext<'_>>,point:Vector3,normal:Vector3,direction:Vector3,max:f32)->Result<bool,StudioError>{
    ray_occluded_with_bias(bvh,point,normal,direction,max,0.0)
}
fn ray_occluded_with_bias(bvh:Option<&ShadowContext<'_>>,point:Vector3,normal:Vector3,direction:Vector3,max:f32,normal_bias:f32)->Result<bool,StudioError>{
    let Some(bvh)=bvh else{return Ok(false);};
    let bias=1e-5_f32.max(point.length()*1e-7);
    if !bias.is_finite()||!normal.is_finite()||!normal_bias.is_finite(){return Err(StudioError::InvalidScene);}
    if max<=bias*2.0{return Ok(false);}
    bvh.charge_ray()?;
    let remaining=bvh.limits.max_bvh_work-bvh.work.get();
    if remaining==0{return Err(budget_error(StudioBudgetKind::BvhWork,bvh.work.get()+1,bvh.limits.max_bvh_work));}
    let limit=remaining.min(bvh.limits.max_work_per_ray as u64)as usize;
    let ray=crate::Ray::new(point+normal*(bias+normal_bias),direction);
    if !ray.origin.is_finite()||!ray.direction.is_finite()||(ray.direction.length()-1.0).abs()>0.001||max.is_nan(){
        return Err(StudioError::InvalidScene);
    }
    let (hit,work)=bvh.bvh.occluded_with_work(ray,bias,max-bias,limit).map_err(|_|{
        if remaining<=bvh.limits.max_work_per_ray as u64{budget_error(StudioBudgetKind::BvhWork,bvh.limits.max_bvh_work+1,bvh.limits.max_bvh_work)}
        else{budget_error(StudioBudgetKind::PerRayWork,limit as u64+1,bvh.limits.max_work_per_ray as u64)}
    })?;
    bvh.charge_work(work as u64)?;Ok(hit)
}
fn light_visibility(world:&WorldLight,bvh:Option<&ShadowContext<'_>>,point:Vector3,normal:Vector3,direction:Vector3,max:f32,receives:bool)->Result<f32,StudioError>{
    let light=&world.light;
    let p=light.shadow_parameters;
    if !light.cast_shadow||!receives||p.intensity<=0.0{return Ok(1.0);}
    let Some(context)=bvh else{return Ok(1.0);};
    if context.bvh.is_empty(){return Ok(1.0);}
    let kernel=&world.shadow_kernel;
    if kernel.offsets.len()==1||kernel.texel_radius==[0.0;2]&&kernel.directional_footprint.is_none(){
        let hit=ray_occluded_with_bias(bvh,point,normal,direction,max,p.normal_bias)?;
        return Ok(if hit{1.0-p.intensity}else{1.0});
    }
    let mut blocked=0usize;
    if light.kind==LightKind::Directional{
        // For a directional shadow the PCF-like footprint is measured in
        // projected world-space texels. The ray origins move on the local
        // receiver tangent plane, preserving its bias and parallel direction.
        // With no authored camera, use the caster bounds as the map extent.
        let footprint=kernel.directional_footprint.unwrap_or([
            kernel.texel_radius[0]*context.caster_span,kernel.texel_radius[1]*context.caster_span,
        ]);
        if footprint.iter().any(|v|!v.is_finite()){return Err(StudioError::InvalidScene);}
        let radius=footprint[0].hypot(footprint[1]);
        let margin=radius+1e-5_f32.max((point.length()+radius)*1e-7)+p.normal_bias.abs();
        context.charge_work(1)?;
        if context.bvh.bundle_misses_root(point,direction,max,margin){
            context.certified_clear(kernel.offsets.len())?;return Ok(1.0);
        }
        for &[x,y] in &kernel.offsets{
            let offset=world.spot_axes[0]*(x*footprint[0])+world.spot_axes[1]*(y*footprint[1]);
            let offset=offset-normal*normal.dot(offset);
            if ray_occluded_with_bias(bvh,point+offset,normal,direction,max,p.normal_bias)?{blocked+=1;}
        }
    }else{
        // Finite light: sample a disk perpendicular to the central ray at
        // the source distance. Use the actual sampled direction AND finite
        // endpoint distance, without treating blockers behind the light as
        // occlusion. BRDF evaluation remains at the central light direction.
        let u=direction.cross(if direction.y.abs()<0.9{Vector3::Y}else{Vector3::X}).normalized();
        if u==Vector3::ZERO{return Err(StudioError::InvalidScene);}
        let v=direction.cross(u);
        let radius=max*kernel.texel_radius[0].hypot(kernel.texel_radius[1]);
        let margin=radius+1e-5_f32.max(point.length()*1e-7)+p.normal_bias.abs();
        context.charge_work(1)?;
        if context.bvh.bundle_misses_root(point,direction,max,margin){
            context.certified_clear(kernel.offsets.len())?;return Ok(1.0);
        }
        for &[x,y] in &kernel.offsets{
            let sampled=direction+u*(x*kernel.texel_radius[0])+v*(y*kernel.texel_radius[1]);
            let length=sampled.length();let distance=max*length;
            if length<=0.0||!length.is_finite()||!distance.is_finite(){return Err(StudioError::InvalidScene);}
            if ray_occluded_with_bias(bvh,point,normal,sampled*(1.0/length),distance,p.normal_bias)?{blocked+=1;}
        }
    }
    Ok(1.0-p.intensity*blocked as f32/kernel.offsets.len()as f32)
}
fn spot_effect(world:&WorldLight,direction_to_light:Vector3)->Result<(f32,Color),StudioError>{
    let l=&world.light;
    if !l.has_extended_spot(){return Ok((spot_attenuation(direction_to_light.dot(world.direction),l.angle,l.penumbra),Color::WHITE));}
    let d=direction_to_light*(-1.0);
    let local=Vector3::new(d.dot(world.spot_axes[0]),d.dot(world.spot_axes[1]),direction_to_light.dot(world.direction));
    l.spot_modulation_prevalidated(local).map_err(|_|StudioError::UnsupportedMaterial)
}
/// Native shadow-only receiver mask, analogous to the product of light
/// visibility in r188 ShadowMaterial. The CPU uses its bounded geometric ray
/// queries rather than shadow maps; area lights use four deterministic taps.
fn shadow_receiver_alpha(point:Vector3,normal:Vector3,receives:bool,lights:&[WorldLight],bvh:Option<&ShadowContext<'_>>)->Result<f32,StudioError>{
    if !receives||bvh.is_none(){return Ok(0.0);}
    let mut visibility=1.0f32;
    for world in lights{
        let l=&world.light;if !l.cast_shadow||l.intensity<=0.0{continue;}
        match l.kind{
            LightKind::Directional=>{
                let d=world.direction;
                if normal.dot(d)>0.0{visibility*=light_visibility(world,bvh,point,normal,d,f32::INFINITY,true)?;}
            }
            LightKind::Point|LightKind::Spot=>{
                let offset=world.position-point;let distance=offset.length();if !distance.is_finite()||distance<=1e-6{continue;}
                if l.distance>0.0&&distance>=l.distance{continue;}
                let d=offset*(1.0/distance);
                if normal.dot(d)<=0.0{continue;}
                if l.kind==LightKind::Spot&&spot_effect(world,d)?.0<=0.0{continue;}
                visibility*=light_visibility(world,bvh,point,normal,d,distance,true)?;
            }
            LightKind::RectArea=>{
                let [u,v]=world.area_axes;let mut taps=0u32;let mut visible=0.0f32;
                for x in [-0.25,0.25]{for y in [-0.25,0.25]{
                    let target=world.position+u*x+v*y;let direction=target-point;let r=direction.length();
                    if !r.is_finite()||r<=1e-6{continue;}
                    let d=direction*(1.0/r);
                    if normal.dot(d)<=0.0||world.direction.dot(d*(-1.0))<=0.0{continue;}
                    taps+=1;visible+=light_visibility(world,bvh,point,normal,d,r,true)?;
                }}
                if taps>0{visibility*=visible/taps as f32;}
            }
            _=>{}
        }
        if visibility<=0.0{return Ok(1.0);}
    }
    Ok((1.0-visibility).clamp(0.0,1.0))
}
fn ambient_visibility(bvh:Option<&ShadowContext<'_>>,point:Vector3,normal:Vector3,ao:Option<crate::AmbientOcclusion>)->Result<f32,StudioError>{
    let Some(ao)=ao else{return Ok(1.0);};let Some(context)=bvh else{return Ok(1.0);};
    if context.bvh.is_empty()||ao.strength==0.0{return Ok(1.0);}
    let t=normal.cross(if normal.y.abs()<0.9{Vector3::Y}else{Vector3::X}).normalized();
    if t==Vector3::ZERO{return Ok(1.0);}
    let b=normal.cross(t);let mut blocked=0usize;
    if context.ao_kernel.len()!=usize::from(ao.samples){return Err(StudioError::InvalidScene);}
    let bias=1e-5_f32.max(point.length()*1e-7);
    context.charge_work(1)?;
    if context.bvh.ball_misses_root(point,ao.radius+bias){
        context.certified_clear(context.ao_kernel.len())?;
        return Ok(1.0);
    }
    for &[x,y,z] in &context.ao_kernel{
        let d=(t*x+b*y+normal*z).normalized();
        if ray_occluded(bvh,point,normal,d,ao.radius)?{blocked+=1;}
    }
    Ok(1.0-ao.strength*blocked as f32/f32::from(ao.samples))
}
/// Retain the historic five-tap approximation only for LegacyStudio.
fn legacy_environment_lobe(texture:&crate::Texture,rotation:crate::Quaternion,direction:Vector3,spread:f32)->Result<[f32;3],StudioError>{
    let direction=direction.normalized();let u=direction.cross(if direction.y.abs()<0.9{Vector3::Y}else{Vector3::X}).normalized();
    let v=direction.cross(u);let mut sum=[0.0;3];
    for (offset,weight) in [(Vector3::ZERO,0.4),(u*spread,0.15),(u*(-spread),0.15),(v*spread,0.15),(v*(-spread),0.15)]{
        let sample=texture.sample_direction(rotation.rotate((direction+offset).normalized()),crate::TextureFilter::Linear).map_err(|_|StudioError::UnsupportedFeature("environment sampling"))?;
        for i in 0..3{sum[i]+=sample[i]*weight;}
    }Ok(sum)
}
#[derive(Clone,Copy)]
struct ShadingMaps{normal:Vector3,geometric_normal:Vector3,light_map:[f32;3],roughness:f32,metalness:f32,diffuse_roughness:f32,retroreflectivity:f32,transmission:f32,thickness:f32,emissive:Color,ao:f32,coat_normal:Vector3,clearcoat:f32,clearcoat_roughness:f32,dielectric_f0:[f32;3],specular_intensity:f32,sheen_color:[f32;3],sheen_roughness:f32,anisotropy:Option<(Vector3,Vector3,f32)>,film_amount:f32,film_ior:f32,film_thickness:f32}
type UvGradients=[[crate::Vector2;2];4];
/// Quotient derivative of perspective-correct interpolation. In a fitted
/// orthographic view the denominator is constant one. For a clipped
/// projected triangle use its interpolated corners and actual reciprocal W.
struct UvPlane{numerator:UvGradients,denominator:[f32;2]}
impl UvPlane{
    fn new(p:[Vector3;3],area:f32,vertices:[Vertex;3],invw:[f32;3],perspective:bool)->Self{
        let inverse=1.0/area;
        let gradients:[[f32;3];2]=std::array::from_fn(|axis|{
            std::array::from_fn(|i|{
                let a=p[(i+1)%3];let b=p[(i+2)%3];
                let d=if axis==0{a.y-b.y}else{b.x-a.x};
                d*inverse*invw[i]
            })
        });
        let numerator=std::array::from_fn(|channel|std::array::from_fn(|axis|{
            vertices[0].uv[channel]*gradients[axis][0]+vertices[1].uv[channel]*gradients[axis][1]+vertices[2].uv[channel]*gradients[axis][2]
        }));
        let denominator=if perspective{gradients.map(|v|v[0]+v[1]+v[2])}else{[0.0;2]};
        Self{numerator,denominator}
    }
    fn at(&self,uv:[crate::Vector2;4],sum:f32)->UvGradients{
        std::array::from_fn(|channel|std::array::from_fn(|axis|{
            (self.numerator[channel][axis]-uv[channel]*self.denominator[axis])*(1.0/sum)
        }))
    }
}
fn shading_maps(tri:&Triangle,uv:[crate::Vector2;4],geometric_normal:Vector3,authored_tangent:Option<crate::Vector4>,face_sign:f32,gradients:Option<&UvGradients>,prepared:&PreparedEnvironment)->Result<ShadingMaps,StudioError>{
    let sample=|m:&crate::Texture|prepared.sample_uv(m,uv[m.channel as usize],gradients.map(|g|g[m.channel as usize]));
    let roughness=tri.roughness*if let Some(m)=&tri.roughness_map{sample(m)?[1].clamp(0.0,1.0)}else{1.0};
    let metalness=tri.metalness*if let Some(m)=&tri.metalness_map{sample(m)?[2].clamp(0.0,1.0)}else{1.0};
    let diffuse_roughness=(tri.physical.diffuse_roughness*if let Some(m)=&tri.diffuse_roughness_map{sample(m)?[0]}else{1.0}).clamp(0.0,1.0);
    let ao=if let Some(m)=&tri.ao_map{1.0+(sample(m)?[0].clamp(0.0,1.0)-1.0)*tri.ao_map_intensity}else{1.0};
    let emissive=if let Some(m)=&tri.emissive_map{let c=sample(m)?;Color::linear(tri.emissive.r*c[0],tri.emissive.g*c[1],tri.emissive.b*c[2])}else{tri.emissive};
    let frame=|channel:usize,n:Vector3|->Result<(Vector3,Vector3),StudioError>{
        let (raw_t,raw_b)=if channel==0{
            if let Some(q)=authored_tangent{(q.xyz(),n.cross(q.xyz())*if q.w<0.0{-1.0}else{1.0})}
            else{tri.tangent_basis[channel].ok_or(StudioError::InvalidScene)?}
        }else{tri.tangent_basis[channel].ok_or(StudioError::InvalidScene)?};
        let tangent=(raw_t-n*n.dot(raw_t)).normalized();
        if tangent==Vector3::ZERO{return Err(StudioError::InvalidScene);}
        let sign=if n.cross(tangent).dot(raw_b)<0.0{-1.0}else{1.0};
        Ok((tangent,n.cross(tangent)*sign))
    };
    let mapped_normal=|map:Option<&std::sync::Arc<crate::Texture>>,scale:crate::Vector2|->Result<Vector3,StudioError>{
        let Some(map)=map else{return Ok(geometric_normal);};
        let (tangent,bitangent)=frame(map.channel as usize,geometric_normal)?;let rgb=sample(map)?;
        let local=Vector3::new((rgb[0]*2.0-1.0)*scale.x,(rgb[1]*2.0-1.0)*scale.y,rgb[2]*2.0-1.0);
        let out=(tangent*local.x+bitangent*local.y+geometric_normal*local.z).normalized();Ok(if out==Vector3::ZERO{geometric_normal}else{out})
    };
    let normal=if let Some(map)=&tri.normal_map{
        if tri.normal_map_type==crate::NormalMapType::ObjectSpace{
            let rgb=sample(map)?;let n=Vector3::new(rgb[0]*2.0-1.0,rgb[1]*2.0-1.0,rgb[2]*2.0-1.0);
            let c=tri.normal_cofactor;let transformed=(c[0]*n.x+c[1]*n.y+c[2]*n.z).normalized()*face_sign;
            if transformed==Vector3::ZERO{geometric_normal}else{transformed}
        }else{mapped_normal(Some(map),tri.normal_scale)?}
    }else if let Some(map)=&tri.bump_map{
        // Finite differences in authored UV coordinates; convert slopes
        // using the triangle's UV metric. This is a bounded CPU approximation
        // to the derivative-based bump fragment shader.
        let channel=map.channel as usize;let coord=uv[channel];
        let size=map.source.get_size().map_err(|_|StudioError::UnsupportedMaterial)?;
        let du=1.0/size[0]as f32;let dv=1.0/size[1]as f32;
        let height=|p:crate::Vector2|prepared.sample_uv(map,p,gradients.map(|g|g[channel])).map(|c|c[0]);
        let h_u=(height(crate::Vector2::new(coord.x+du,coord.y))?-height(crate::Vector2::new(coord.x-du,coord.y))?)/(2.0*du);
        let h_v=(height(crate::Vector2::new(coord.x,coord.y+dv))?-height(crate::Vector2::new(coord.x,coord.y-dv))?)/(2.0*dv);
        let raw=tri.tangent_basis[channel].ok_or(StudioError::InvalidScene)?;
        let (t,b)=frame(channel,geometric_normal)?;
        let slope_u=h_u/raw.0.length().max(1e-6)*tri.bump_scale;let slope_v=h_v/raw.1.length().max(1e-6)*tri.bump_scale;
        let n=(geometric_normal-t*slope_u-b*slope_v).normalized();if n==Vector3::ZERO{geometric_normal}else{n}
    }else{geometric_normal};
    let light_map=if let Some(map)=&tri.light_map{let c=sample(map)?;[c[0]*tri.light_map_intensity,c[1]*tri.light_map_intensity,c[2]*tri.light_map_intensity]}else{[0.0;3]};
    if light_map.iter().any(|v|!v.is_finite()){return Err(StudioError::InvalidScene);}
    let coat_normal=mapped_normal(tri.clearcoat_normal_map.as_ref(),tri.clearcoat_normal_scale)?;
    let clearcoat=tri.clearcoat*if let Some(m)=&tri.clearcoat_map{sample(m)?[0].clamp(0.0,1.0)}else{1.0};
    let clearcoat_roughness=tri.clearcoat_roughness*if let Some(m)=&tri.clearcoat_roughness_map{sample(m)?[1].clamp(0.0,1.0)}else{1.0};
    let specular_intensity=tri.physical.specular_intensity*if let Some(m)=&tri.specular_intensity_map{sample(m)?[3].clamp(0.0,1.0)}else{1.0};
    let texture=if let Some(m)=&tri.specular_color_map{sample(m)?}else{[1.0;4]};
    let ior=tri.physical.ior;let f0=if ior==1.5{0.04}else{((ior-1.0)/(ior+1.0)).powi(2)};
    let specular=tri.physical.specular_color.to_array();
    let dielectric_f0=std::array::from_fn(|i|(f0*specular[i]*texture[i]).clamp(0.0,1.0)*specular_intensity);
    let sheen_map=if let Some(m)=&tri.sheen_color_map{sample(m)?}else{[1.0;4]};
    let authored=tri.physical.sheen_color.to_array();
    let sheen_color=std::array::from_fn(|i|(authored[i]*sheen_map[i]*tri.physical.sheen).clamp(0.0,1.0));
    let sheen_roughness=(tri.physical.sheen_roughness*if let Some(m)=&tri.sheen_roughness_map{sample(m)?[3]}else{1.0}).clamp(0.07,1.0);
    let anisotropy=if tri.physical.anisotropy>0.0{
        let channel=tri.anisotropy_map.as_ref().map_or(0,|m|m.channel)as usize;
        let (tangent,bitangent)=frame(channel,normal)?;
        let (sin,cos)=tri.physical.anisotropy_rotation.sin_cos();
        let(mut dx,mut dy,mut amount)=(cos,sin,tri.physical.anisotropy);
        if let Some(m)=&tri.anisotropy_map{
            let tex=sample(m)?;let x=2.0*tex[0]-1.0;let y=2.0*tex[1]-1.0;let length=x.hypot(y);
            amount*=tex[2].clamp(0.0,1.0);
            if length>1e-8{dx=(cos*x-sin*y)/length;dy=(sin*x+cos*y)/length;}else{amount=0.0;}
        }
        if amount>0.0{Some((tangent*dx+bitangent*dy,bitangent*dx-tangent*dy,amount.clamp(0.0,1.0)))}else{None}
    }else{None};
    let transmission=if tri.transmissive(){tri.physical.transmission*if let Some(map)=&tri.transmission_map{sample(map)?[0].clamp(0.0,1.0)}else{1.0}}else{0.0};
    let thickness=if transmission>0.0{tri.physical.thickness*if let Some(map)=&tri.thickness_map{sample(map)?[1].clamp(0.0,1.0)}else{1.0}}else{0.0};
    let film_amount=tri.physical.iridescence*if let Some(map)=&tri.iridescence_map{sample(map)?[0].clamp(0.0,1.0)}else{1.0};
    let [min,max]=tri.physical.iridescence_thickness_range;
    let film_thickness=if let Some(map)=&tri.iridescence_thickness_map{min+(max-min)*sample(map)?[1].clamp(0.0,1.0)}else{max};
    Ok(ShadingMaps{normal,geometric_normal,light_map,roughness,metalness,diffuse_roughness,retroreflectivity:tri.physical.retroreflectivity,transmission,thickness,emissive,ao,coat_normal,clearcoat,clearcoat_roughness,dielectric_f0,specular_intensity,sheen_color,sheen_roughness,anisotropy,film_amount,film_ior:tri.physical.iridescence_ior,film_thickness})
}
// Charlie microfacet distribution and Neubelt visibility (r188 physical
// material convention). Indirect sheen uses a bounded numerical hemisphere
// integral rather than a GPU preconvolved LUT/curve fit.
fn sheen_brdf(normal:Vector3,view:Vector3,light:Vector3,roughness:f32)->f32{
    let nv=normal.dot(view).clamp(0.0,1.0);let nl=normal.dot(light).clamp(0.0,1.0);
    if nv<=0.0||nl<=0.0{return 0.0;}
    let half=(view+light).normalized();if half==Vector3::ZERO{return 0.0;}
    let nh=normal.dot(half).clamp(0.0,1.0);
    let alpha=roughness.max(0.07).powi(2);let inv=1.0/alpha;
    let distribution=(2.0+inv)*(1.0-nh*nh).max(0.0).powf(inv*0.5)/(2.0*std::f32::consts::PI);
    distribution/(4.0*(nl+nv-nl*nv).max(1e-6))
}
fn sheen_hemisphere(normal:Vector3,view:Vector3,roughness:f32)->f32{
    let tangent=if normal.y.abs()<0.9{normal.cross(Vector3::Y)}else{normal.cross(Vector3::X)}.normalized();
    let bitangent=normal.cross(tangent);let mut sum=0.0;
    // Midpoint quadrature in cos(theta) and azimuth.
    for y in 0..4 {let z=(y as f32+0.5)/4.0;let r=(1.0-z*z).sqrt();
        for x in 0..8 {let az=(x as f32+0.5)*std::f32::consts::TAU/8.0;
            let light=normal*z+tangent*(r*az.cos())+bitangent*(r*az.sin());
            sum+=sheen_brdf(normal,view,light,roughness)*z;
        }
    }
    (sum*std::f32::consts::TAU/32.0).clamp(0.0,1.0)
}
/// EON rough diffuse BRDF, factored into a channel-independent single
/// scatter coefficient and multiple-scatter coefficient. See Portsmouth et
/// al. 2025, "EON: A Practical Energy-Preserving Rough Diffuse BRDF",
/// JCGT 14(1), and r188 physical shader parameter conventions. We retain
/// the native studio's existing Fresnel/lighting approximations.
#[derive(Clone,Copy)]
struct RoughDiffuse{roughness:f32,a:f32,average:f32,view_albedo:f32}
impl RoughDiffuse{
    fn directional(mu:f32,roughness:f32,a:f32)->f32{
        let t=1.0-mu.clamp(0.0,1.0);
        // Analytic directional-albedo polynomial approximation from EON.
        let g=t*(0.05710853+t*(0.49188187+t*(-0.33218145+t*0.071443)));
        (a*(1.0+roughness*g)).clamp(0.0,1.0)
    }
    fn new(roughness:f32,nv:f32)->Option<Self>{
        if roughness<=1e-7{return None;}
        let a=(1.0+(0.5-2.0/(3.0*std::f32::consts::PI))*roughness).recip();
        let average=a*(1.0+(2.0/3.0-28.0/(15.0*std::f32::consts::PI))*roughness);
        Some(Self{roughness,a,average:average.clamp(0.0,1.0),view_albedo:Self::directional(nv,roughness,a)})
    }
    fn light(self,n:Vector3,v:Vector3,l:Vector3)->[f32;2]{
        let nl=n.dot(l).clamp(0.0,1.0);let nv=n.dot(v).clamp(0.0,1.0);
        let azimuth=l.dot(v)-nl*nv;
        let angular=if azimuth>0.0{azimuth/nl.max(nv).max(1e-7)}else{azimuth};
        let single=self.a*(1.0+self.roughness*angular);
        let light_albedo=Self::directional(nl,self.roughness,self.a);
        let multiple=(1.0-self.view_albedo).max(1e-7)*(1.0-light_albedo).max(1e-7)/(1.0-self.average).max(1e-7);
        [single.max(0.0),multiple]
    }
}
fn surface_lighting(
    normal: Vector3,
    view: Vector3,
    point: Vector3,
    key: Vector3,
    fill: Vector3,
    tri: &Triangle,
    maps:ShadingMaps,
    scene_lights: &[WorldLight],
    bvh:Option<&ShadowContext<'_>>,
    ao:Option<crate::AmbientOcclusion>,
    environment:Option<(&crate::Texture,crate::Quaternion,f32)>,
    display:StudioDisplaySettings,
    prepared_environment:&PreparedEnvironment,
) -> Result<SurfaceLighting,StudioError> {
    let roughness=maps.roughness;let coat_normal=maps.coat_normal;let coat_nv=coat_normal.dot(view).clamp(0.0,1.0);let coat_grazing=(1.0-coat_nv).powi(5);let coat_reflection=coat_normal*(2.0*coat_nv)-view;
    let nv = normal.dot(view).clamp(0.0, 1.0);
    let grazing = (1.0 - nv).powi(5);
    let material_environment=tri.env_map.as_deref().map(|texture|(texture,tri.env_map_rotation,tri.env_map_intensity));
    let environment=material_environment.or(environment);
    let material_environment_intensity=if material_environment.is_some(){tri.env_map_intensity}else{1.0};
    let coat_transmit = 1.0 - maps.clearcoat * (0.04 + 0.96 * coat_grazing);
    let historical=display.tone_mapping.mode==crate::ToneMapping::LegacyStudio;
    let reflection=if historical{normal*(2.0*nv)-view}else{environment_direction(normal,view,roughness,maps.anisotropy,false)};
    let retro=if historical{0.0}else{maps.retroreflectivity};
    let retro_dir=if retro>0.0{environment_direction(normal,view,roughness,maps.anisotropy,true)}else{reflection};
    let coat_direction=if historical{coat_reflection}else{environment_direction(coat_normal,view,maps.clearcoat_roughness,None,false)};
    let blend=|a:[f32;3],b:[f32;3]|-> [f32;3]{std::array::from_fn(|i|a[i]+(b[i]-a[i])*retro)};
    let mut env = if scene_lights.is_empty() && environment.is_none() {
        if historical{legacy_environment_terms(normal,view,key,fill,roughness)}
        else{
            let mut e=environment_terms_directed(normal,nv,key,fill,roughness,reflection);
            if retro>0.0{e.reflected=blend(e.reflected,studio_reflection(retro_dir,key,fill,roughness));}
            e
        }
    } else {
        EnvironmentTerms {
            diffuse: [0.0; 3],
            reflected: [0.0; 3],
            grazing,
            roughness: roughness,
        }
    };
    if let Some((texture,rotation,_))=environment{
        let diffuse=if let Some(value)=prepared_environment.diffuse(texture,rotation,normal)?{value}
            else{legacy_environment_lobe(texture,rotation,normal,1.5)?};
        env.diffuse=diffuse.map(|v|v*material_environment_intensity);
        if matches!(tri.model,StudioModel::Pbr){
            let sample=|dir|prepared_environment.radiance(texture,rotation,dir,roughness);
            let mut reflected=sample(reflection)?;
            if retro>0.0{reflected=blend(reflected,sample(retro_dir)?);}
            env.reflected=reflected.map(|v|v*material_environment_intensity);
        }
    }
    let rough_diffuse=RoughDiffuse::new(maps.diffuse_roughness,nv);
    let mut out = SurfaceLighting::new(env, coat_transmit);
    if !historical&&matches!(tri.model,StudioModel::Pbr){out.dfg=Some(dfg_integral(nv,roughness));}
    let coat_indirect=if !historical&&matches!(tri.model,StudioModel::Pbr)&&maps.clearcoat>0.0{
        let [a,b]=dfg_integral(coat_nv,maps.clearcoat_roughness);
        (0.04*a+b).clamp(0.0,1.0)
    }else{0.04+0.96*coat_grazing};
    if let Some(eon)=rough_diffuse{out.eon_average=eon.average;out.eon_view=eon.view_albedo;}
    out.sheen_color=maps.sheen_color;
    out.film_amount=if maps.film_thickness>0.0{maps.film_amount}else{0.0};out.film_ior=maps.film_ior;out.film_thickness=maps.film_thickness;out.film_cos=nv;
    if maps.sheen_color.iter().any(|&v|v>0.0){out.sheen_albedo=sheen_hemisphere(normal,view,maps.sheen_roughness);}
    if let Some((texture,rotation,intensity))=environment{if maps.clearcoat>0.0{
        let coat=prepared_environment.radiance(texture,rotation,coat_direction,maps.clearcoat_roughness)?;
        // The coat is accumulated with direct light, outside the later
        // diffuse/reflected scene scale. Scale just this indirect term here.
        let scale=if historical{material_environment_intensity}else{intensity*maps.ao};
        for (i,r) in coat.into_iter().enumerate(){out.coat_specular[i]+=coat_indirect*r*maps.clearcoat*scale;}
    }}
    let direct = |out: &mut SurfaceLighting, direction:Vector3, intensity:f32, color:Color| -> Result<(),StudioError> {
        let terms = if let Some(basis)=maps.anisotropy{anisotropic_terms(normal,view,direction,roughness,intensity,basis)}else{light_terms(normal, view, direction, roughness, intensity)};
        let coat = (maps.clearcoat > 0.0).then(|| {
            light_terms(coat_normal, view, direction, maps.clearcoat_roughness, intensity)
        });
        let retro=if maps.retroreflectivity>0.0{
            let retro_view=normal*(2.0*nv)-view;
            let terms=if let Some(basis)=maps.anisotropy{anisotropic_terms(normal,retro_view,direction,roughness,intensity,basis)}else{light_terms(normal,retro_view,direction,roughness,intensity)};
            Some((terms,maps.retroreflectivity))
        }else{None};
        out.direct(terms, coat, color, maps.clearcoat,retro,rough_diffuse.map(|eon|eon.light(normal,view,direction)));
        let nl=normal.dot(direction).max(0.0);
        let diffuse=nl*intensity/std::f32::consts::PI;
        if maps.sheen_color.iter().any(|&v|v>0.0){
            let value=sheen_brdf(normal,view,direction,maps.sheen_roughness)*nl*intensity;
            for (i,c)in color.to_array().into_iter().enumerate(){out.sheen_direct[i]+=value*c*maps.sheen_color[i];}
        }
        let spec=if let StudioModel::Phong{shininess,..}=tri.model{normal.dot((direction+view).normalized()).max(0.0).powf(shininess)*diffuse}else{0.0};
        let toon=if let StudioModel::Toon{steps}=tri.model{
            let factor=if let Some(map)=&tri.gradient_map{map.sample(crate::Vector2::new(normal.dot(direction).clamp(-1.0,1.0)*0.5+0.5,0.0),map.mag_filter).map_err(|_|StudioError::UnsupportedMaterial)?[0].clamp(0.0,1.0)}
            else{let q=f32::from(steps);(nl*q).floor()/q};
            factor*intensity/std::f32::consts::PI
        }else{0.0};
        for (i,c) in color.to_array().into_iter().enumerate(){out.lambert[i]+=diffuse*c;out.phong[i]+=spec*c;out.toon[i]+=toon*c;}Ok(())
    };
    if scene_lights.is_empty() {
        let (key_color,fill_color)=if historical||environment.is_some(){(Color::WHITE,Color::WHITE)}else{(Color::linear(1.0,0.96,0.90),Color::linear(0.84,0.93,1.0))};
        direct(&mut out, key, 2.7, key_color)?;
        direct(&mut out, fill, 0.85, fill_color)?;
        if maps.clearcoat > 0.0 && environment.is_none() {
            let coat=if historical{legacy_environment_terms(coat_normal,view,key,fill,maps.clearcoat_roughness).reflected}
                else{studio_reflection(coat_direction,key,fill,maps.clearcoat_roughness)};
            for (i, radiance) in coat.into_iter().enumerate() {
                out.coat_specular[i] += coat_indirect * radiance * maps.clearcoat;
            }
        }
        if tri.receive_shadow {
            let visibility=ambient_visibility(bvh,point,maps.geometric_normal,ao)?;
            for v in out.environment.diffuse.iter_mut().chain(out.environment.reflected.iter_mut()){*v*=visibility;}
        }
        return Ok(out);
    }

    for world in scene_lights {
        let l = &world.light;
        match l.kind {
            LightKind::Ambient => {
                for (i, c) in l.color.to_array().into_iter().enumerate() {
                    out.environment.diffuse[i] += c * l.intensity;
                }
            }
            LightKind::Hemisphere | LightKind::Environment => {
                let direction = if l.kind == LightKind::Hemisphere {
                    world.direction
                } else {
                    Vector3::Y
                };
                let h = (normal.dot(direction) * 0.5 + 0.5).clamp(0.0, 1.0);
                let mut r = (reflection.dot(direction) * 0.5 + 0.5).clamp(0.0, 1.0);
                if retro>0.0{let q=(retro_dir.dot(direction)*0.5+0.5).clamp(0.0,1.0);r+=(q-r)*retro;}
                let coat_r=(coat_direction.dot(direction)*0.5+0.5).clamp(0.0,1.0);
                for (i, (sky, ground)) in l.color.to_array().into_iter()
                    .zip(l.ground_color.to_array()).enumerate()
                {
                    out.environment.diffuse[i] += (ground + (sky - ground) * h) * l.intensity;
                    if l.kind == LightKind::Environment {
                        let radiance = (ground + (sky - ground) * r) * l.intensity;
                        out.environment.reflected[i] += radiance;
                        out.coat_specular[i] +=
                            (ground+(sky-ground)*coat_r)*l.intensity*coat_indirect * maps.clearcoat;
                    }
                }
            }
            LightKind::Probe=>{
                let h=l.harmonics.ok_or(StudioError::InvalidScene)?;
                let irradiance=h.irradiance_at(normal)*l.intensity;
                for(i,c)in irradiance.to_array().into_iter().enumerate(){out.environment.diffuse[i]+=c.max(0.0)/std::f32::consts::PI;}
            }
            LightKind::RectArea=>{
                let [u,v]=world.area_axes;let area=u.cross(v).length()/4.0;
                for x in [-0.25,0.25]{for y in [-0.25,0.25]{
                    let sample=world.position+u*x+v*y;let d=sample-point;let r=d.length();
                    if r<=1e-6||!r.is_finite(){continue;}
                    let dir=d*(1.0/r);let emit=world.direction.dot(dir*(-1.0)).max(0.0);
                    let intensity=l.intensity*area*emit/(r*r);
                    if intensity>0.0&&intensity.is_finite(){let v=light_visibility(world,bvh,point,maps.geometric_normal,dir,r,tri.receive_shadow)?;if v>0.0{direct(&mut out,dir,intensity*v,l.color)?;}}
                }}
            }
            LightKind::Directional => {
                let v=light_visibility(world,bvh,point,maps.geometric_normal,world.direction,f32::INFINITY,tri.receive_shadow)?;
                if v>0.0{direct(&mut out,world.direction,l.intensity*v,l.color)?;}
            }
            LightKind::Point | LightKind::Spot => {
                let to_light = world.position - point;
                let length = to_light.length();
                if length <= 0.0 || !length.is_finite() {
                    continue;
                }
                let direction = to_light * (1.0 / length);
                let mut intensity = l.intensity * distance_attenuation(length, l.distance, l.decay);
                let mut tint=l.color;
                if l.kind == LightKind::Spot {
                    let (attenuation,color)=spot_effect(world,direction)?;intensity*=attenuation;
                    tint=Color::linear(tint.r*color.r,tint.g*color.g,tint.b*color.b);
                }
                if intensity.is_finite() && intensity > 0.0 {
                    let v=light_visibility(world,bvh,point,maps.geometric_normal,direction,length,tri.receive_shadow)?;
                    if v>0.0{direct(&mut out,direction,intensity*v,tint)?;}
                }
            }
        }
    }
    if tri.receive_shadow{
        let visibility=ambient_visibility(bvh,point,maps.geometric_normal,ao)?;
        for v in out.environment.diffuse.iter_mut().chain(out.environment.reflected.iter_mut()){*v*=visibility;}
    }
    Ok(out)
}

/// RGB three-wavelength thin-film interference using unpolarized Fresnel
/// amplitudes for an air/film/effective dielectric substrate. The substrate
/// index is recovered from scalar F0; metal complex IOR and CIE spectral
/// integration are not modeled in this bounded CPU approximation.
fn thin_film(f0:f32,cos0:f32,film_ior:f32,thickness:f32,channel:usize)->f32{
    let n0=1.0f64;let n1=(film_ior as f64).max(1.0);
    let root=(f0 as f64).clamp(0.0,0.9999).sqrt();let n2=(1.0+root)/(1.0-root);
    let c0=(cos0 as f64).clamp(0.0,1.0);let sin0=(1.0-c0*c0).max(0.0);
    let c1=(1.0-(n0/n1).powi(2)*sin0).max(0.0).sqrt();let c2=(1.0-(n0/n2).powi(2)*sin0).max(0.0).sqrt();
    let rs=|na:f64,ca:f64,nb:f64,cb:f64|(na*ca-nb*cb)/(na*ca+nb*cb).max(1e-12);
    let rp=|na:f64,ca:f64,nb:f64,cb:f64|(nb*ca-na*cb)/(nb*ca+na*cb).max(1e-12);
    let wavelength=[650.0,510.0,475.0][channel];
    let phase=(4.0*std::f64::consts::PI*n1*thickness as f64*c1/wavelength).cos();
    let r=|a:f64,b:f64|{let interference=2.0*a*b*phase;(a*a+b*b+interference)/(1.0+a*a*b*b+interference).max(1e-12)};
    let s=r(rs(n0,c0,n1,c1),rs(n1,c1,n2,c2));let p=r(rp(n0,c0,n1,c1),rp(n1,c1,n2,c2));
    ((s+p)*0.5).clamp(0.0,1.0)as f32
}
/// Material-capture projection from view-facing normal into the matcap disk.
fn matcap_color(tri:&Triangle,normal:Vector3,view:Vector3,camera_up:Vector3,camera_right:Vector3)->Result<[f32;3],StudioError>{
    let x=camera_up.cross(view).normalized();let x=if x==Vector3::ZERO{camera_right}else{x};
    let y=view.cross(x).normalized();
    let uv=crate::Vector2::new(normal.dot(x)*0.495+0.5,normal.dot(y)*0.495+0.5);
    if let Some(map)=&tri.matcap_map{let v=map.sample(uv,map.mag_filter).map_err(|_|StudioError::UnsupportedMaterial)?;Ok([v[0],v[1],v[2]])}
    else{Ok([0.2+0.6*uv.y.clamp(0.0,1.0);3])}
}
fn shade_radiance_channel(
    base: f32,
    emissive: f32,
    metal: f32,
    dielectric_f0:f32,
    specular_intensity:f32,
    channel: usize,
    lighting: SurfaceLighting,
    transmitted:Option<(f32,f32)>,
 ) -> f32 {
    let base = base.clamp(0.0, 1.0);
    let f0 = dielectric_f0 + (base - dielectric_f0) * metal;let f90=metal+(1.0-metal)*specular_intensity;
    let env = lighting.environment;
    let legacy_fresnel=f0+((f90-env.roughness).max(f0)-f0)*env.grazing;
    let (env_specular,env_diffuse,compensation)=if let Some(dfg)=lighting.dfg{
        // r188 computes dielectric and metallic indirect scatter separately,
        // since mixing F0 before a nonlinear multiscatter term is not
        // equivalent. The dielectric lobe also removes available diffuse.
        let dielectric=dfg_scatter(dielectric_f0,f90,dfg);
        let metallic=dfg_scatter(base,f90,dfg);
        let energy=(dfg[0]+dfg[1]).max(1e-6);
        (dielectric+(metallic-dielectric)*metal,1.0-dielectric,
            1.0+f0*(1.0/energy-1.0).max(0.0))
    }else{(legacy_fresnel,1.0-legacy_fresnel,1.0)};
    let direct_specular=(f0*lighting.direct_f0[channel]+lighting.direct_grazing[channel]*f90)*compensation;
    let mut radiance=if lighting.dfg.is_none(){
        // Preserve the old arithmetic order for local LegacyStudio
        // before/after comparisons, including EON's legacy approximation.
        let env_fresnel=legacy_fresnel;
        if lighting.eon_average<1.0{
            let multi=base*base*lighting.eon_average/(1.0-base*(1.0-lighting.eon_average)).max(1e-7);
            let diffuse_albedo=base*lighting.eon_view+multi*(1.0-lighting.eon_view);
            diffuse_albedo*(1.0-metal)*env.diffuse[channel]*(1.0-env_fresnel)+env_fresnel*env.reflected[channel]
                +(base*lighting.direct_diffuse[channel]+multi*lighting.direct_eon_multi[channel])*(1.0-metal)*(1.0-f0)
                +f0*lighting.direct_f0[channel]+lighting.direct_grazing[channel]*f90
        }else{
            let mut r=base*(1.0-metal)*env.diffuse[channel]*(1.0-env_fresnel)+env_fresnel*env.reflected[channel];
            r+=base*(1.0-metal)*(1.0-f0)*lighting.direct_diffuse[channel]+f0*lighting.direct_f0[channel]+lighting.direct_grazing[channel]*f90;r
        }
    }else{
        // Integrated direct irradiance retains the two Schlick basis
        // weights independently. This represents the actual 1-F term for
        // both authored F0 and non-unit F90, rather than assuming F90=1.
        let residual=|a:f32,b:f32|(1.0-dielectric_f0)*a+(1.0-f90)*b;
        let direct=residual(lighting.direct_diffuse[channel],lighting.direct_diffuse_grazing[channel]);
        let (diffuse_albedo,direct)=if lighting.eon_average<1.0{
            let multi=base*base*lighting.eon_average/(1.0-base*(1.0-lighting.eon_average)).max(1e-7);
            (base*lighting.eon_view+multi*(1.0-lighting.eon_view),
                base*direct+multi*residual(lighting.direct_eon_multi[channel],lighting.direct_eon_multi_grazing[channel]))
        }else{(base,base*direct)};
        if let Some((amount,radiance))=transmitted{
            let diffuse=(1.0-metal)*(diffuse_albedo*env.diffuse[channel]*env_diffuse+direct);
            let [a,b]=lighting.dfg.unwrap_or([0.0,0.0]);
            let interface=(f0*a+f90*b).clamp(0.0,1.0);
            let refracted=base*(1.0-metal)*(1.0-interface)*radiance;
            diffuse+(refracted-diffuse)*amount+env_specular*env.reflected[channel]+direct_specular
        }else{
            diffuse_albedo*(1.0-metal)*env.diffuse[channel]*env_diffuse+env_specular*env.reflected[channel]
                +(1.0-metal)*direct+direct_specular
        }
    };
    if lighting.film_amount>0.0{
        let f=thin_film(f0,lighting.film_cos,lighting.film_ior,lighting.film_thickness,channel);
        let diffuse=base*(1.0-metal)*(1.0-f)*(env.diffuse[channel]+lighting.lambert[channel]);
        let spec=f*(env.reflected[channel]+lighting.direct_f0[channel]+lighting.direct_grazing[channel]);
        radiance += (diffuse+spec-radiance)*lighting.film_amount;
    }
    let sheen_energy=1.0-lighting.sheen_color.into_iter().fold(0.0,f32::max)*lighting.sheen_albedo;
    let sheen_indirect=lighting.sheen_color[channel]*lighting.sheen_albedo*env.diffuse[channel];
    let radiance = (radiance * sheen_energy + sheen_indirect + lighting.sheen_direct[channel]) * lighting.coat_transmit
        + lighting.coat_specular[channel]
        + emissive.max(0.0);
    radiance
}
fn preview_tone(raw:[f32;3],model:StudioModel,material_tone:bool,display:StudioDisplaySettings)->Result<[f32;3],StudioError>{
    use crate::ToneMapping;
    let debug=matches!(model,StudioModel::Normal|StudioModel::Depth|StudioModel::Distance{..});
    if debug{return Ok(raw);}
    if display.tone_mapping.mode==ToneMapping::LegacyStudio{
        // Preserve historic studio formulas and operation order. Material
        // Basic/Shadow and debug rendering used no exposure/tone curve.
        if !material_tone||matches!(model,StudioModel::Basic|StudioModel::Shadow){return Ok(raw.map(|v|v.clamp(0.0,1.0)));}
        let exposure=display.tone_mapping.exposure;
        return Ok(raw.map(|v|{
            let v=if matches!(model,StudioModel::Pbr){v}else{v.max(0.0)};
            1.0-0.8/(0.8+v*exposure)
        }));
    }
    // The selected display curve runs once on the complete scene-linear RGB
    // vector. Debug and shadow receiver masks bypass it.
    if !material_tone||matches!(model,StudioModel::Shadow){return Ok(raw.map(|v|v.clamp(0.0,1.0)));}
    let [r,g,b]=raw;
    let color=Color::linear(r.max(0.0),g.max(0.0),b.max(0.0));
    if raw.iter().any(|v|!v.is_finite()){return Err(StudioError::InvalidScene);}
    let c=display.tone_mapping.apply(color).map_err(|_|StudioError::InvalidScene)?;
    Ok(c.to_array().map(|v|v.clamp(0.0,1.0)))
}
fn background_tone(raw:[f32;3],display:StudioDisplaySettings)->Result<[f32;3],StudioError>{
    if !display.tone_map_background{return Ok(raw);}
    if raw.iter().any(|v|!v.is_finite()){return Err(StudioError::InvalidScene);}
    let [r,g,b]=raw.map(|v|v.max(0.0));
    Ok(display.tone_mapping.apply(Color::linear(r,g,b)).map_err(|_|StudioError::InvalidScene)?.to_array())
}
fn linear_primitive_tone(raw:[f32;3],tone:bool,display:StudioDisplaySettings)->Result<[f32;3],StudioError>{
    // Existing preview lines/points did not clamp before fog or alpha blend.
    if display.tone_mapping.mode==crate::ToneMapping::LegacyStudio{return Ok(raw);}
    preview_tone(raw,StudioModel::Basic,tone,display)
}
fn edge(a: Vector3, b: Vector3, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}
fn half_open(w: f32, a: Vector3, b: Vector3, area: f32) -> bool {
    if w > 1e-6 {
        return true;
    }
    if w < -1e-6 {
        return false;
    }
    let (a, b) = if area > 0.0 { (a, b) } else { (b, a) };
    b.y > a.y || (b.y == a.y && b.x < a.x)
}
fn decode_srgb(byte: u8) -> f32 {
    let s = f32::from(byte) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}
#[derive(Clone, Copy)]
struct Fragment {
    pixel: usize,
    z: f32,
    color: [f32; 3],
    alpha: f32,
}
const MAX_FRAGMENTS: usize = 2_000_000;

/// Render a fitted orthographic image with an 8% margin using a camera-relative
/// key/fill and hemispheric illumination (GGX/Smith/Schlick), clearcoat and
/// sorted alpha blending and bounded screen-space physical transmission of
/// opaque scene radiance. Ordinary transparency still blends display-linear
/// preview colors. This is a
/// modeling preview, not complete Bevy rendering parity. Hard limits bound the
/// image, triangle count, recursive hierarchy and pixel samples.
pub fn render_studio(
    scene: &Scene,
    view: StudioView,
    width: u32,
    height: u32,
) -> Result<StudioImage, StudioError> {
    render_studio_with_settings(scene, view, width, height, StudioSettings::default())
}
/// Custom studio settings; set contact_shadow=false for a flat background.
pub fn render_studio_with_settings(
    scene: &Scene,
    view: StudioView,
    width: u32,
    height: u32,
    settings: StudioSettings,
) -> Result<StudioImage, StudioError> {
    render_studio_with_display(scene,view,width,height,settings,StudioDisplaySettings::default())
}
/// Fitted orthographic CPU preview with an explicit display transform.
pub fn render_studio_with_display(
    scene:&Scene,view:StudioView,width:u32,height:u32,settings:StudioSettings,display:StudioDisplaySettings,
)->Result<StudioImage,StudioError>{
    render_studio_internal(scene,view,width,height,settings,display,None).map(|r|r.image)
}
pub fn render_studio_with_work_limits(
    scene:&Scene,view:StudioView,width:u32,height:u32,settings:StudioSettings,display:StudioDisplaySettings,limits:StudioWorkLimits,
)->Result<StudioRenderResult,StudioError>{
    render_studio_internal(scene,view,width,height,settings,display,Some(limits))
}
fn render_studio_internal(
    scene:&Scene,view:StudioView,width:u32,height:u32,settings:StudioSettings,display:StudioDisplaySettings,limits:Option<StudioWorkLimits>,
)->Result<StudioRenderResult,StudioError>{
    let pixels = checked_pixels(width, height)?;
    let (triangles,extras) = collect_scene(scene,crate::Layers::default(),None)?;
    let lights = collect_lights(scene,crate::Layers::default(),None)?;
    let prepared=PreparedEnvironment::new(scene,&triangles,&extras,display)?;
    rasterize_with_settings(&triangles,&extras,&lights,view,width,height,pixels,settings,SceneStyle::from_scene(scene,display,limits,&prepared)?)
}
/// Per-render environment cache; key identifies the live Texture only
/// during this render. Shared material/scene maps and contact sheet views
/// reuse the same linear source and lazily initialized roughness levels.
struct PreparedEnvironment{
    probes:std::collections::BTreeMap<usize,crate::SphericalHarmonics3>,
    radiance_maps:std::collections::BTreeMap<usize,std::sync::OnceLock<Result<environment::Prefilter,StudioError>>>,
    radiance_budget:std::sync::atomic::AtomicUsize,
    mips:std::collections::BTreeMap<usize,std::sync::OnceLock<Result<crate::textures::MinifiedTextureChain,StudioError>>>,
    mip_budget:std::sync::atomic::AtomicUsize,
    legacy:bool,
}
impl PreparedEnvironment{
    fn key(texture:&crate::Texture)->usize{std::ptr::from_ref(texture)as usize}
    fn new(scene:&Scene,triangles:&[Triangle],extras:&StudioExtras,display:StudioDisplaySettings)->Result<Self,StudioError>{
        let legacy=display.tone_mapping.mode==crate::ToneMapping::LegacyStudio;
        let mut out=Self{probes:Default::default(),radiance_maps:Default::default(),radiance_budget:Default::default(),mips:Default::default(),mip_budget:Default::default(),legacy};
        if legacy{return Ok(out);}
        if let Some(t)=scene.background_texture.as_deref().filter(|t|scene.background_blurriness>0.0&&t.mapping!=crate::TextureMapping::Uv){
            out.radiance_maps.entry(Self::key(t)).or_default();
        }
        for texture in triangles.iter().filter(|t|t.has_uv_maps&&!t.shadow_only).flat_map(|t|t.uv_textures()).chain(
            extras.sprites.iter().flat_map(|(s,_)|[s.material.maps.map.as_deref(),s.material.maps.alpha_map.as_deref()].into_iter().flatten())).chain(extras.linear_materials.iter().flat_map(|p|[p.map.as_deref(),p.alpha_map.as_deref()].into_iter().flatten())){
            if texture.min_filter.is_mipmapped()&&texture.generate_mipmaps{
                let key=Self::key(texture);if !out.mips.contains_key(&key){
                    if out.mips.len()>=1024{return Err(StudioError::TooLarge);}
                    out.mips.insert(key,std::sync::OnceLock::new());
                }
            }
        }
        let mut total=0usize;
        for texture in scene.environment.as_deref().into_iter().chain(triangles.iter().filter(|t|!t.shadow_only).filter_map(|t|t.env_map.as_deref())){
            let key=Self::key(texture);if out.probes.contains_key(&key){continue;}
            let count=match &texture.source.data{
                crate::SourceData::Image(img)=>(img.width as usize).checked_mul(img.height as usize),
                crate::SourceData::Cube(faces)=>(faces[0].width as usize).checked_mul(faces[0].height as usize).and_then(|n|n.checked_mul(6)),
                _=>return Err(StudioError::UnsupportedFeature("diffuse environment projection")),
            }.ok_or(StudioError::TooLarge)?;
            if count==0{return Err(StudioError::InvalidScene);}
            let exact=count<=131_072;
            let cost=if exact{count}else{64*128};
            total=total.checked_add(cost).ok_or(StudioError::TooLarge)?;
            if total>4_194_304||out.probes.len()>=256{return Err(StudioError::TooLarge);}
            let projection=(if exact{
                crate::project_environment_sh(texture,crate::EnvironmentShOptions{max_texels:131_072,..Default::default()})
            }else{crate::environment_sh::project_environment_sh_stratified(texture,64,128)})
                .map_err(|_|StudioError::UnsupportedFeature("diffuse environment projection"))?;
            let mut sh=projection.coefficients;
            // Cosine convolution divided by PI: the diffuse BRDF's 1/pi
            // is already represented here, not duplicated by the shader.
            for (i,c) in sh.coefficients.iter_mut().enumerate(){
                *c=*c*if i==0{1.0}else if i<4{2.0/3.0}else{0.25};
            }
            out.probes.insert(key,sh);
            out.radiance_maps.entry(key).or_default();
        }
        Ok(out)
    }
    fn sample_uv(&self,texture:&crate::Texture,uv:crate::Vector2,gradient:Option<[crate::Vector2;2]>)->Result<[f32;4],StudioError>{
        let sample_error=|e:crate::TextureError|match e{
            crate::TextureError::TooLarge=>StudioError::TooLarge,
            crate::TextureError::UnsupportedFeature(reason)=>StudioError::UnsupportedFeature(reason),
            _=>StudioError::UnsupportedMaterial,
        };
        let Some([dx,dy])=gradient else{return texture.sample(uv,texture.mag_filter).map_err(sample_error);};
        if self.legacy{return texture.sample(uv,texture.mag_filter).map_err(sample_error);}
        let lod=texture.lod_from_gradients(dx,dy).map_err(sample_error)?;
        let filter=if lod<=0.0{
            if texture.mag_filter.is_mipmapped(){return Err(StudioError::InvalidScene);}
            texture.mag_filter
        }else{texture.min_filter};
        if !filter.is_mipmapped(){return texture.sample(uv,filter).map_err(sample_error);}
        let Some(entry)=self.mips.get(&Self::key(texture))else{
            return Err(StudioError::UnsupportedFeature("UV minification requires authored or generated mip levels"));
        };
        // Reserve exactly the lower-level linear RGBA texels before
        // allocation. Level 0 remains the original shared source texture.
        // Shared views never generate the same map twice.
        let chain=entry.get_or_init(||{
            let reserve=texture.minified_texels().map_err(sample_error)?;
            use std::sync::atomic::Ordering;
            self.mip_budget.try_update(Ordering::Relaxed,Ordering::Relaxed,|used|used.checked_add(reserve).filter(|&v|v<=16_777_216))
                .map_err(|_|StudioError::TooLarge)?;
            let result=texture.generate_minified_chain().map_err(sample_error);
            if result.is_err(){self.mip_budget.fetch_sub(reserve,Ordering::Relaxed);}
            result
        }).as_ref().map_err(|&e|e)?;
        chain.sample(uv,lod,filter).map_err(sample_error)
    }
    fn radiance(&self,texture:&crate::Texture,rotation:crate::Quaternion,direction:Vector3,roughness:f32)->Result<[f32;3],StudioError>{
        if self.legacy{return legacy_environment_lobe(texture,rotation,direction,roughness*roughness*2.0);}
        let entry=self.radiance_maps.get(&Self::key(texture)).ok_or(StudioError::InvalidScene)?;
        let map=entry.get_or_init(||environment::Prefilter::new(texture,&self.radiance_budget)).as_ref().map_err(|e|*e)?;
        map.sample(rotation.rotate(direction),roughness)
    }
    fn diffuse(&self,texture:&crate::Texture,rotation:crate::Quaternion,normal:Vector3)->Result<Option<[f32;3]>,StudioError>{
        let Some(sh)=self.probes.get(&Self::key(texture))else{return Ok(None);};
        let c=sh.get_at(rotation.rotate(normal));
        if !c.is_finite(){return Err(StudioError::InvalidScene);}
        Ok(Some(c.to_array().map(|x|x.max(0.0))))
    }
}
#[derive(Clone, Copy)]
struct SceneStyle<'a> { background:[u8;3],background_linear:[f32;3], fog:Option<crate::FogMode>, environment_intensity:f32, ambient_occlusion:Option<crate::AmbientOcclusion>, environment:Option<(&'a crate::Texture,crate::Quaternion,f32)>, background_texture:Option<(&'a crate::Texture,crate::Quaternion)>, background_intensity:f32, background_blurriness:f32, display:StudioDisplaySettings,work_limits:Option<StudioWorkLimits>,prepared_environment:&'a PreparedEnvironment }
impl<'a> SceneStyle<'a> {
    fn from_scene(scene:&'a Scene,display:StudioDisplaySettings,work_limits:Option<StudioWorkLimits>,prepared_environment:&'a PreparedEnvironment)->Result<Self,StudioError>{
        if let Some(limits)=work_limits{limits.validate()?;}
        display.tone_mapping.validate().map_err(|_|StudioError::InvalidScene)?;
        let environment=if let Some(texture)=scene.environment.as_deref(){
            if !scene.environment_rotation.is_finite(){return Err(StudioError::InvalidScene);}
            texture.sample_direction(Vector3::Y,crate::TextureFilter::Linear).map_err(|_|StudioError::UnsupportedFeature("environment texture mapping/format"))?;
            Some((texture,crate::Quaternion::from_euler(scene.environment_rotation).conjugated(),scene.environment_intensity))
        }else{None};
        if !scene.background_rotation.is_finite()||!(0.0..=1.0).contains(&scene.background_blurriness){return Err(StudioError::InvalidScene);}
        let background_texture=scene.background_texture.as_deref().map(|t|(t,crate::Quaternion::from_euler(scene.background_rotation).conjugated()));
        if !scene.background_intensity.is_finite()||scene.background_intensity<0.0||!scene.environment_intensity.is_finite()||scene.environment_intensity<0.0{return Err(StudioError::InvalidScene);}
        if let Some(fog)=scene.fog{fog.factor(0.0).map_err(|_|StudioError::InvalidScene)?;}
        let background_linear=if let Some(c)=scene.background{
            if !c.is_finite(){return Err(StudioError::InvalidScene);}
            c.to_array().map(|v|v*scene.background_intensity)
        }else{[decode_srgb(235);3]};
        let background=if scene.background.is_some(){background_tone(background_linear,display)?.map(encode)}else{[235;3]};
        if let Some(ao)=scene.ambient_occlusion{ao.validate().map_err(|_|StudioError::InvalidScene)?;}
        Ok(Self{background,background_linear,fog:scene.fog,environment_intensity:scene.environment_intensity,ambient_occlusion:scene.ambient_occlusion,environment,background_texture,background_intensity:scene.background_intensity,background_blurriness:scene.background_blurriness,display,work_limits,prepared_environment})
    }
}
fn background_pixels(style:SceneStyle<'_>,width:u32,height:u32,pixels:usize,capture:bool,mut direction:impl FnMut(f32,f32)->Result<Vector3,StudioError>)->Result<(Vec<u8>,Option<Vec<[f32;3]>>),StudioError>{
    let Some((texture,rotation))=style.background_texture else{return Ok((style.background.repeat(pixels),capture.then(||vec![style.background_linear;pixels])));};
    let mut raw=capture.then(||Vec::with_capacity(pixels));
    let mut rgb=Vec::with_capacity(pixels*3);
    for y in 0..height{for x in 0..width{
        let u=(x as f32+0.5)/width as f32;let v=1.0-(y as f32+0.5)/height as f32;
        let c=if texture.mapping==crate::TextureMapping::Uv{
            let c=texture.sample(crate::Vector2::new(u,v),texture.mag_filter).map_err(|_|StudioError::UnsupportedFeature("background texture"))?;[c[0],c[1],c[2]]
        }else{
            let d=direction(u*2.0-1.0,v*2.0-1.0)?;
            if style.background_blurriness==0.0{
                let c=texture.sample_direction(rotation.rotate(d),crate::TextureFilter::Linear).map_err(|_|StudioError::UnsupportedFeature("background direction texture"))?;[c[0],c[1],c[2]]
            }else{style.prepared_environment.radiance(texture,rotation,d,style.background_blurriness)?}
        };
        let c=c.map(|v|v*style.background_intensity);
        if let Some(raw)=&mut raw{raw.push(c);}
        rgb.extend(background_tone(c,style.display)?.map(encode));
    }}Ok((rgb,raw))
}
fn capture_fog(color:[f32;3],enabled:bool,fog:Option<crate::FogMode>,depth:f32)->Result<[f32;3],StudioError>{
    if enabled{if let Some(fog)=fog{
        let amount=fog.factor(depth).map_err(|_|StudioError::InvalidScene)?;
        let fc=fog.color().to_array();
        return Ok(std::array::from_fn(|i|color[i]*(1.0-amount)+fc[i]*amount));
    }}
    Ok(color)
}
fn checked_pixels(width: u32, height: u32) -> Result<usize, StudioError> {
    if width > 4096 || height > 4096 {
        return Err(StudioError::InvalidSize);
    }
    (width as usize)
        .checked_mul(height as usize)
        .filter(|&n| n > 0 && n <= MAX_PIXELS)
        .ok_or(StudioError::InvalidSize)
}
fn rasterize_with_settings(
    triangles: &[Triangle],
    extras:&StudioExtras,
    lights: &[WorldLight],
    view: StudioView,
    width: u32,
    height: u32,
    pixels: usize,
    settings: StudioSettings,
    style: SceneStyle<'_>,
) -> Result<StudioRenderResult, StudioError> {
    if !settings.antialias {
        return rasterize(triangles, extras, lights, view, width, height, pixels, settings, style,1.0);
    }
    let w = width.checked_mul(2).ok_or(StudioError::InvalidSize)?;
    let h = height.checked_mul(2).ok_or(StudioError::InvalidSize)?;
    let big = checked_pixels(w, h)?;
    let source = rasterize(triangles, extras, lights, view, w, h, big, settings, style,2.0)?;
    Ok(resolve_2x(source))
}

// Resolve after transparency and transmission, averaging display-linear light, not sRGB bytes.
fn resolve_2x(source: StudioRenderResult) -> StudioRenderResult {
    let w = source.image.width;
    let width = w / 2;
    let height = source.image.height / 2;
    let mut rgb = vec![0u8; width as usize * height as usize * 3];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let top = (2 * y * w as usize + 2 * x) * 3;
            let bottom = top + w as usize * 3;
            let dst = (y * width as usize + x) * 3;
            for c in 0..3 {
                let average = (decode_srgb(source.image.rgb[top + c])
                    + decode_srgb(source.image.rgb[top + 3 + c])
                    + decode_srgb(source.image.rgb[bottom + c])
                    + decode_srgb(source.image.rgb[bottom + 3 + c]))
                    * 0.25;
                rgb[dst + c] = encode(average);
            }
        }
    }
    StudioRenderResult { image: StudioImage { width, height, rgb }, views: source.views }
}
fn rasterize(
    triangles: &[Triangle],
    extras:&StudioExtras,
    lights: &[WorldLight],
    view: StudioView,
    width: u32,
    height: u32,
    pixels: usize,
    settings: StudioSettings,
    style: SceneStyle<'_>,
    pixel_scale:f32,
) -> Result<StudioRenderResult, StudioError> {
    let [right, up, camera] = axes(view);
    let sprite_triangles;
    let triangles=if extras.sprites.is_empty(){triangles}else{
        let mut all=triangles.to_vec();
        for (sprite,world) in &extras.sprites{
            let g=sprite.billboard_geometry(world.offset,right,up,crate::Vector2::new(world.columns[0].length(),world.columns[1].length())).map_err(|_|StudioError::InvalidScene)?;
            let mut mat=sprite.material.clone();
            if !matches!(mat.model,crate::MaterialModel::Sprite{..}){return Err(StudioError::UnsupportedMaterial);}
            mat.model=crate::MaterialModel::Basic;mat.double_sided=true;
            collect_mesh(&g,&mat,Affine::IDENTITY,&mut all,sprite.cast_shadow,sprite.receive_shadow)?;
        }
        sprite_triangles=all;&sprite_triangles
    };
    let project = |p: Vector3| Vector3::new(p.dot(right), p.dot(up), p.dot(camera));
    let mut lo = Vector3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut hi = Vector3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let visible_triangles=triangles.iter().any(|t|!t.shadow_only);
    for tri in triangles.iter().filter(|t|!t.shadow_only) {
        for v in tri.vertices {
            let p = project(v.position);
            if !p.is_finite() {
                return Err(StudioError::InvalidScene);
            }
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            lo.z = lo.z.min(p.z);
            hi.z = hi.z.max(p.z);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
        }
    }
    for primitive in &extras.linear{for point in [primitive.a,primitive.b]{let p=project(point);if !p.is_finite(){return Err(StudioError::InvalidScene);}lo.x=lo.x.min(p.x);lo.y=lo.y.min(p.y);lo.z=lo.z.min(p.z);hi.x=hi.x.max(p.x);hi.y=hi.y.max(p.y);hi.z=hi.z.max(p.z);}}
    let has_transmission=triangles.iter().any(|t|!t.shadow_only&&t.transmissive());
    if has_transmission&&style.display.tone_mapping.mode==crate::ToneMapping::LegacyStudio{return Err(StudioError::UnsupportedFeature("transmission in LegacyStudio"));}
    let (rgb,mut transmission_capture)=background_pixels(style,width,height,pixels,has_transmission,|_,_|Ok(camera*(-1.0)))?;
    let mut transmission_buffer=None;
    let mut image=StudioImage{width,height,rgb};
    if !visible_triangles && extras.linear.is_empty() {
        let requested=requested_ray_taps(lights,style.ambient_occlusion);
        let limits=style.work_limits.unwrap_or_else(||automatic_work_limits(pixels,requested,0));
        return Ok(StudioRenderResult{image,views:vec![work_report(None,pixels,requested,limits,0,0,0)]});
    }
    let extent = hi - lo;
    let center = lo * 0.5 + hi * 0.5;
    let scale =
        (width as f32 * 0.84 / extent.x.max(1e-10)).min(height as f32 * 0.84 / extent.y.max(1e-10));
    if !scale.is_finite() || scale <= 0.0 || !extent.is_finite() {
        return Err(StudioError::InvalidScene);
    }
    if settings.contact_shadow && view != StudioView::Top && visible_triangles {
        // Ground footprint from all transformed vertices flattened to the model's
        // lowest Y. It is a cheap studio compositional aid, not geometric occlusion.
        let lowest = triangles
            .iter().filter(|t|!t.shadow_only)
            .flat_map(|t| t.vertices.iter())
            .map(|v| v.position.y)
            .fold(f32::INFINITY, f32::min);
        let mut ground_lo = Vector3::new(f32::INFINITY, f32::INFINITY, 0.0);
        let mut ground_hi = Vector3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, 0.0);
        for t in triangles.iter().filter(|t|!t.shadow_only) {
            for v in t.vertices {
                let p = project(Vector3::new(v.position.x, lowest, v.position.z));
                ground_lo.x = ground_lo.x.min(p.x);
                ground_lo.y = ground_lo.y.min(p.y);
                ground_hi.x = ground_hi.x.max(p.x);
                ground_hi.y = ground_hi.y.max(p.y);
            }
        }
        let mid = (ground_lo + ground_hi) * 0.5;
        let gx = (mid.x - center.x) * scale + width as f32 * 0.5;
        let gy = (center.y - mid.y) * scale + height as f32 * 0.5;
        let rx = ((ground_hi.x - ground_lo.x) * scale * 0.56).max(3.0);
        let ry = ((ground_hi.y - ground_lo.y) * scale * 0.50).max(height as f32 * 0.017);
        let x0 = (gx - rx).floor().clamp(0.0, width as f32) as u32;
        let x1 = (gx + rx).ceil().clamp(0.0, width as f32) as u32;
        let y0 = (gy - ry).floor().clamp(0.0, height as f32) as u32;
        let y1 = (gy + ry).ceil().clamp(0.0, height as f32) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let dx = (x as f32 + 0.5 - gx) / rx;
                let dy = (y as f32 + 0.5 - gy) / ry;
                let d = (1.0 - dx * dx - dy * dy).max(0.0);
                let shade = (235.0 - 40.0 * d * d + 0.5) as u8;
                let i = (y as usize * width as usize + x as usize) * 3;
                for dst in image.rgb[i..i+3].iter_mut(){*dst=((u16::from(*dst)*u16::from(shade)+117)/235)as u8;}
                if let Some(base)=&mut transmission_capture{let c=&mut base[i/3];for v in c{*v*=f32::from(shade)/235.0;}}
            }
        }
    }
    let shadow=shadow_bvh(triangles,lights,style.ambient_occlusion)?;
    let requested=requested_ray_taps(lights,style.ambient_occlusion);
    let limits=style.work_limits.unwrap_or_else(||automatic_work_limits(pixels,requested,shadow.as_ref().map_or(0,|b|b.len())));
    let shadow_context=shadow.as_ref().map(|b|ShadowContext::new(b,limits,style.ambient_occlusion));
    let shadow=shadow_context.as_ref();
    let mut zbuffer = vec![f32::NEG_INFINITY; pixels];
    let light = (camera * 0.8 + up * 0.6 - right * 0.35).normalized();
    let fill = (camera * 0.5 + up * 0.15 + right * 0.85).normalized();
    let mut samples = 0u64;let mut visibility_samples=0u64;
    let mut fragments = Vec::new();
    // In ray-lit views, establish opaque winners once before expensive
    // visibility/BRDF work. Keep the original depth ties and alpha mask
    // coverage; transparent fragments still use depth sorted compositing.
    let deferred=shadow.is_some_and(|c|!c.bvh.is_empty());
    let mut winner=if deferred{vec![u32::MAX;pixels]}else{Vec::new()};
    for (transparent,prepass) in [(false,true),(false,false),(true,false)] {
        if prepass&&!deferred{continue;}
        if transparent{transmission_buffer=transmission_capture.take().map(|base|TransmissionBuffer::new(width,height,base)).transpose()?;}
        if !deferred||prepass||transparent{
        for primitive in extras.linear.iter().filter(|p|p.transparent==transparent){
            let mut point_sample=None;
            let to_screen=|p:Vector3|{let q=project(p);Vector3::new((q.x-center.x)*scale+width as f32*0.5,(center.y-q.y)*scale+height as f32*0.5,q.z)};
            let a=to_screen(primitive.a);let b=to_screen(primitive.b);let radius=(primitive.width*0.5*pixel_scale).max(0.5);
            if !a.is_finite()||!b.is_finite(){return Err(StudioError::InvalidScene);}
            let minx=(a.x.min(b.x)-radius).floor().clamp(0.0,width as f32)as u32;let maxx=(a.x.max(b.x)+radius).ceil().clamp(0.0,width as f32)as u32;
            let miny=(a.y.min(b.y)-radius).floor().clamp(0.0,height as f32)as u32;let maxy=(a.y.max(b.y)+radius).ceil().clamp(0.0,height as f32)as u32;
            raster_charge(&mut samples,u64::from(maxx-minx)*u64::from(maxy-miny),limits.max_raster_samples,StudioBudgetKind::RasterSamples)?;
            let dx=b.x-a.x;let dy=b.y-a.y;let denom=dx*dx+dy*dy;
            for y in miny..maxy{for x in minx..maxx{
                let px=x as f32+0.5;let py=y as f32+0.5;let t=if denom>0.0{((px-a.x)*dx+(py-a.y)*dy)/denom}else{0.0}.clamp(0.0,1.0);
                let delta=crate::Vector2::new(px-a.x-dx*t,py-a.y-dy*t);
                if let Some((scale,on,off,start,end))=primitive.dash{if ((start+(end-start)*t)*scale).rem_euclid(on+off)>on{continue;}}
                let z=a.z+(b.z-a.z)*t;let i=y as usize*width as usize+x as usize;
                if z<zbuffer[i]{continue;}
                let Some((raw,alpha))=linear_fragment(primitive,extras,style.prepared_environment,delta,radius,t,if primitive.linear_material.is_some()&&!primitive.screen_point{line_uv_gradient(primitive,dx,dy,denom,if t>0.0&&t<1.0{1.0}else{0.0})}else{None},&mut point_sample)? else{continue;};
                let mut color=linear_primitive_tone(raw,primitive.tone_mapped,style.display)?;
                if primitive.fog{if let Some(fog)=style.fog{let amount=fog.factor((hi.z-z).max(0.0)).map_err(|_|StudioError::InvalidScene)?;let fc=fog.color().to_array();color=std::array::from_fn(|i|color[i]*(1.0-amount)+fc[i]*amount);}}
                if transparent{
                    if fragments.len()>=MAX_FRAGMENTS{return Err(StudioError::TooLarge);}
                    if alpha>0.0{fragments.push(Fragment{pixel:i,z,color,alpha});}
                }else{
                    if let Some(base)=&mut transmission_capture{base[i]=capture_fog(raw,primitive.fog,style.fog,(hi.z-z).max(0.0))?;}
                    zbuffer[i]=z;image.rgb[i*3..i*3+3].copy_from_slice(&color.map(encode));
                }
            }}
        }
        } // opaque linear geometry is drawn before the depth-only pass
        for (tri_index,tri) in triangles.iter().enumerate() {
            if tri.shadow_only||tri.transparent_pass() != transparent {
                continue;
            }
            let p = tri.vertices.map(|v| {
                let q = project(v.position);
                Vector3::new(
                    (q.x - center.x) * scale + width as f32 * 0.5,
                    (center.y - q.y) * scale + height as f32 * 0.5,
                    q.z,
                )
            });
            let area = edge(p[0], p[1], p[2].x, p[2].y);
            if !area.is_finite() || area.abs() < 1e-10 || (!tri.double_sided && ((area > 0.0) != tri.back_side)) {
                continue;
            }
            let min_x = p
                .iter()
                .map(|p| p.x)
                .fold(f32::INFINITY, f32::min)
                .floor()
                .clamp(0.0, width as f32) as u32;
            let min_y = p
                .iter()
                .map(|p| p.y)
                .fold(f32::INFINITY, f32::min)
                .floor()
                .clamp(0.0, height as f32) as u32;
            let max_x = p
                .iter()
                .map(|p| p.x)
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .clamp(0.0, width as f32) as u32;
            let max_y = p
                .iter()
                .map(|p| p.y)
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .clamp(0.0, height as f32) as u32;
            let area_samples=u64::from(max_x-min_x)*u64::from(max_y-min_y);
            if prepass{raster_charge(&mut visibility_samples,area_samples,limits.max_visibility_samples,StudioBudgetKind::VisibilitySamples)?;}
            else{raster_charge(&mut samples,area_samples,limits.max_raster_samples,StudioBudgetKind::RasterSamples)?;}
            let inv = 1.0 / area;
            let gradients=if tri.has_uv_maps&&!style.prepared_environment.legacy{
                Some(UvPlane::new(p,area,tri.vertices,[1.0;3],false).numerator)
            }else{None};
            for y in min_y..max_y {
                for x in min_x..max_x {
                    let xx = x as f32 + 0.5;
                    let yy = y as f32 + 0.5;
                    let a = edge(p[1], p[2], xx, yy) * inv;
                    let b = edge(p[2], p[0], xx, yy) * inv;
                    let c = edge(p[0], p[1], xx, yy) * inv;
                    if transparent {
                        // Half-open shared edges avoid blending both adjacent triangles.
                        if !half_open(a, p[1], p[2], area)
                            || !half_open(b, p[2], p[0], area)
                            || !half_open(c, p[0], p[1], area)
                        {
                            continue;
                        }
                    } else if a < -1e-6 || b < -1e-6 || c < -1e-6 {
                        continue;
                    }
                    let z = p[0].z * a + p[1].z * b + p[2].z * c;
                    let i = y as usize * width as usize + x as usize;
                    if !z.is_finite(){continue;}
                    if deferred&&!transparent&&!prepass{
                        if winner[i]!=tri_index as u32{continue;}
                    }else if z<=zbuffer[i]{continue;}
                    // An opaque alphaTest=0 surface always writes depth in
                    // this preview, even if its stored alpha is zero.
                    if prepass&&tri.alpha_test==0.0{
                        zbuffer[i]=z;winner[i]=tri_index as u32;continue;
                    }
                    let [v0, v1, v2] = tri.vertices;
                    let sign = if area > 0.0 { -1.0 } else { 1.0 };
                    let normal =
                        (v0.normal * a + v1.normal * b + v2.normal * c).normalized() * sign;
                    let point = v0.position * a + v1.position * b + v2.position * c;
                    let uv=std::array::from_fn(|n|v0.uv[n]*a+v1.uv[n]*b+v2.uv[n]*c);
                    let tex=if let Some(map)=&tri.map{style.prepared_environment.sample_uv(map,uv[map.channel as usize],gradients.as_ref().map(|g|g[map.channel as usize]))?}else{[1.0;4]};
                    let alpha_tex=if let Some(map)=&tri.alpha_map{style.prepared_environment.sample_uv(map,uv[map.channel as usize],gradients.as_ref().map(|g|g[map.channel as usize]))?[1]}else{1.0};
                    let mut alpha=(tri.opacity*tex[3]*alpha_tex*(v0.alpha*a+v1.alpha*b+v2.alpha*c)).clamp(0.0,1.0);
                    if matches!(tri.model,StudioModel::Shadow){alpha*=shadow_receiver_alpha(point,normal,tri.receive_shadow,lights,shadow)?;}
                    if alpha<tri.alpha_test||(transparent&&alpha==0.0){continue;}
                    if prepass{zbuffer[i]=z;winner[i]=tri_index as u32;continue;}
                    if !transparent{zbuffer[i]=z;}
                    let base=[
                        (v0.color.r*a+v1.color.r*b+v2.color.r*c)*tex[0],
                        (v0.color.g*a+v1.color.g*b+v2.color.g*c)*tex[1],
                        (v0.color.b*a+v1.color.b*b+v2.color.b*c)*tex[2],
                    ];
                    let tangent=v0.tangent.zip(v1.tangent).zip(v2.tangent).map(|((x,y),z)|x*a+y*b+z*c);let maps=shading_maps(tri,uv,normal,tangent,if area>0.0{-1.0}else{1.0},gradients.as_ref(),style.prepared_environment)?;let normal=maps.normal;
                    let light_values=||{let mut l=surface_lighting(normal,camera,point,light,fill,tri,maps,lights,shadow,style.ambient_occlusion,style.environment,style.display,style.prepared_environment)?;let scale=if tri.env_map.is_some(){1.0}else{style.environment_intensity};for v in l.environment.diffuse.iter_mut().chain(l.environment.reflected.iter_mut()){*v*=scale*maps.ao;}for(i,v)in maps.light_map.into_iter().enumerate(){l.environment.diffuse[i]+=v*maps.ao;}Ok::<_,StudioError>(l)};
                    // Keep scene-linear radiance until the full RGB display stage.
                    let color=match tri.model{
                        StudioModel::Basic|StudioModel::Shadow=>base,
                        StudioModel::Matcap=>{let m=matcap_color(tri,normal,camera,up,right)?;std::array::from_fn(|i|base[i]*m[i])},
                        StudioModel::Normal=>[normal.dot(right)*0.5+0.5,normal.dot(up)*0.5+0.5,normal.dot(camera)*0.5+0.5],
                        StudioModel::Depth=>[(z-lo.z)/(hi.z-lo.z).max(1e-6);3],
                        StudioModel::Distance{reference,near,far}=>[((point.distance_to(reference)-near)/(far-near)).clamp(0.0,1.0);3],
                        StudioModel::Pbr=>{
                            let l=light_values()?;let emissive=maps.emissive.to_array();
                            let transmitted=if maps.transmission>0.0{
                                let buffer=transmission_buffer.as_ref().ok_or(StudioError::InvalidScene)?;
                                Some(volume_sample(buffer,normal,camera,point,maps.roughness,tri.physical.ior,maps.thickness,tri.model_scale,tri.physical.attenuation_color,tri.physical.attenuation_distance,tri.physical.dispersion,|p|{
                                    let q=project(p);Ok([(q.x-center.x)*scale/width as f32+0.5,(center.y-q.y)*scale/height as f32+0.5])
                                })?)
                            }else{None};
                            std::array::from_fn(|i|shade_radiance_channel(base[i],emissive[i],maps.metalness,maps.dielectric_f0[i],maps.specular_intensity,i,l,transmitted.map(|r|(maps.transmission,r[i]))))
                        },
                        StudioModel::Lambert|StudioModel::Phong{..}|StudioModel::Toon{..}=>{
                            let l=light_values()?;let emissive=maps.emissive.to_array();
                            std::array::from_fn(|i|{
                                let diffuse=if matches!(tri.model,StudioModel::Toon{..}){l.toon[i]}else{l.lambert[i]};
                                let spec=if let StudioModel::Phong{specular,..}=tri.model{specular.to_array()[i]*l.phong[i]}else{0.0};
                                base[i]*(l.environment.diffuse[i]+diffuse)+spec+emissive[i]
                            })
                        }
                    };
                    if !transparent{if let Some(base)=&mut transmission_capture{base[i]=capture_fog(color,tri.fog,style.fog,(hi.z-z).max(0.0))?;}}
                    let color=preview_tone(color,tri.model,tri.tone_mapped,style.display)?;
                    let color=if tri.fog {if let Some(fog)=style.fog {
                        // Auto-fit camera uses the front of the fitted scene as depth zero.
                        let amount=fog.factor((hi.z-z).max(0.0)).map_err(|_|StudioError::InvalidScene)?;
                        let fc=fog.color().to_array();
                        std::array::from_fn(|i|color[i]*(1.0-amount)+fc[i]*amount)
                    }else{color}}else{color};
                    if transparent {
                        if fragments.len() >= MAX_FRAGMENTS {
                            return Err(StudioError::TooLarge);
                        }
                        fragments.push(Fragment {
                            pixel: i,
                            z,
                            color,
                            alpha,
                        });
                    } else {
                        image.rgb[i * 3..i * 3 + 3].copy_from_slice(&color.map(encode));
                    }
                }
            }
        }
    }
    fragments.sort_by(|a, b| a.pixel.cmp(&b.pixel).then(a.z.total_cmp(&b.z)));
    for run in fragments.chunk_by(|a, b| a.pixel == b.pixel) {
        let start = run[0].pixel * 3;
        let mut dst = [
            decode_srgb(image.rgb[start]),
            decode_srgb(image.rgb[start + 1]),
            decode_srgb(image.rgb[start + 2]),
        ];
        for f in run {
            for (d, c) in dst.iter_mut().zip(f.color) {
                *d = *d * (1.0 - f.alpha) + c * f.alpha;
            }
        }
        image.rgb[start..start + 3].copy_from_slice(&dst.map(encode));
    }
    Ok(StudioRenderResult{image,views:vec![work_report(shadow,pixels,requested,limits,samples,visibility_samples,transmission_buffer.as_ref().map_or(0,TransmissionBuffer::taps))]})
}

/// Four-view contact sheet in a 2×2 layout (front, right, back, isometric).
/// Each view is rendered independently in a scoped thread. Pixel output is
/// identical to copying four independently rendered views in that order.
pub fn render_four_views(
    scene: &Scene,
    width: u32,
    height: u32,
) -> Result<StudioImage, StudioError> {
    render_four_views_with_settings(scene, width, height, StudioSettings::default())
}
/// Four-view contact sheet using explicit studio settings, including optional
/// 2×2 supersampling with linear-display downsampling.
pub fn render_four_views_with_settings(
    scene: &Scene,
    width: u32,
    height: u32,
    settings: StudioSettings,
) -> Result<StudioImage, StudioError> {
    render_four_views_with_display(scene,width,height,settings,StudioDisplaySettings::default())
}
pub fn render_four_views_with_display(scene:&Scene,width:u32,height:u32,settings:StudioSettings,display:StudioDisplaySettings)->Result<StudioImage,StudioError>{
    render_four_views_internal(scene,width,height,settings,display,None).map(|r|r.image)
}
pub fn render_four_views_with_work_limits(scene:&Scene,width:u32,height:u32,settings:StudioSettings,display:StudioDisplaySettings,limits:StudioWorkLimits)->Result<StudioRenderResult,StudioError>{
    render_four_views_internal(scene,width,height,settings,display,Some(limits))
}
fn render_four_views_internal(scene:&Scene,width:u32,height:u32,settings:StudioSettings,display:StudioDisplaySettings,limits:Option<StudioWorkLimits>)->Result<StudioRenderResult,StudioError>{
    let w = width.checked_mul(2).ok_or(StudioError::InvalidSize)?;
    let h = height.checked_mul(2).ok_or(StudioError::InvalidSize)?;
    let pixels = (w as usize)
        .checked_mul(h as usize)
        .filter(|&n| n > 0 && n <= MAX_PIXELS)
        .ok_or(StudioError::InvalidSize)?;
    if w > 4096 || h > 4096 {
        return Err(StudioError::InvalidSize);
    }
    let (triangles,extras) = collect_scene(scene,crate::Layers::default(),None)?;
    let lights = collect_lights(scene,crate::Layers::default(),None)?;
    let shared = &triangles;
    let shared_lights = &lights;
    let shared_extras=&extras;
    let prepared=PreparedEnvironment::new(scene,&triangles,&extras,display)?;
    let style=SceneStyle::from_scene(scene,display,limits,&prepared)?;
    let view_pixels = checked_pixels(width, height)?;
    let images = std::thread::scope(|scope| {
        let jobs = [
            StudioView::Front,
            StudioView::Right,
            StudioView::Back,
            StudioView::Isometric,
        ]
        .map(|view| {
            scope.spawn(move || {
                rasterize_with_settings(shared, shared_extras, shared_lights, view, width, height, view_pixels, settings, style)
            })
        });
        jobs.into_iter()
            .map(|j| j.join().map_err(|_| StudioError::InvalidScene)?)
            .collect::<Result<Vec<_>, _>>()
    })?;
    let mut rgb = vec![0u8; pixels * 3];
    let row = width as usize * 3;
    let full_row = w as usize * 3;
    for (i, image) in images.iter().enumerate() {
        let left = (i % 2) * row;
        let top = (i / 2) * height as usize;
        for (y, src) in image.image.rgb.chunks(row).enumerate() {
            let pos = (top + y) * full_row + left;
            rgb[pos..pos + row].copy_from_slice(src);
        }
    }
    let views=images.into_iter().flat_map(|r|r.views).collect();
    Ok(StudioRenderResult{image:StudioImage{width:w,height:h,rgb},views})
}

/// Sum of per-mesh topology reports and the transformed scene bounds.
/// Overlapping meshes are inspected independently, not treated as one union.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StudioReport {
    pub meshes: usize,
    pub closed_meshes: usize,
    pub topology: crate::GeometryReport,
    pub bounds: Option<crate::Bounds>,
}
pub fn inspect_studio(scene: &Scene) -> Result<StudioReport, StudioError> {
    fn mesh(
        geometry: &BufferGeometry,
        report: crate::GeometryReport,
        world: Affine,
        out: &mut StudioReport,
    ) -> Result<(), StudioError> {
        if out.meshes >= 100_000 {
            return Err(StudioError::TooLarge);
        }
        out.meshes += 1;
        out.closed_meshes += usize::from(report.is_closed());
        let t = &mut out.topology;
        t.triangles += report.triangles;
        if t.triangles > MAX_TRIANGLES {
            return Err(StudioError::TooLarge);
        }
        t.boundary_edges += report.boundary_edges;
        t.non_manifold_edges += report.non_manifold_edges;
        t.inconsistent_winding_edges += report.inconsistent_winding_edges;
        t.degenerate_triangles += report.degenerate_triangles;
        t.inverted_normal_triangles += report.inverted_normal_triangles;
        for &v in &geometry.positions {
            let p = world.point(v);
            if !p.is_finite() {
                return Err(StudioError::InvalidScene);
            }
            if let Some(b) = &mut out.bounds {
                b.min = Vector3::new(b.min.x.min(p.x), b.min.y.min(p.y), b.min.z.min(p.z));
                b.max = Vector3::new(b.max.x.max(p.x), b.max.y.max(p.y), b.max.z.max(p.z));
            } else {
                out.bounds = Some(crate::Bounds { min: p, max: p });
            }
        }
        Ok(())
    }
    fn visit(
        n: &Node,
        parent: Affine,
        depth: u8,
        out: &mut StudioReport,
    ) -> Result<(), StudioError> {
        if depth >= 128 {
            return Err(StudioError::TooLarge);
        }
        let world = parent.child(n.object())?;
        match n {
            Node::Group(g) => {
                for child in &g.children {
                    visit(child, world, depth + 1, out)?;
                }
            }
            Node::Mesh(m) => mesh(&m.geometry, m.geometry.topology_report()?, world, out)?,
            Node::Light(_) | Node::Camera(_) => {},
            Node::Instanced(m) => {
                let report = m.geometry.topology_report()?;
                for i in &m.instances {
                    mesh(&m.geometry, report, world.child(i)?, out)?;
                }
            }
            Node::Additional(extra)=>match extra.as_ref(){
                crate::AdditionalObject::TypedInstanced(m)=>{let group=m.to_group().map_err(|_|StudioError::UnsupportedFeature("typed instance topology expansion"))?;for child in &group.children{visit(child,world,depth+1,out)?;}},
                crate::AdditionalObject::TypedMesh(m)=>{let group=m.to_group().map_err(|_|StudioError::UnsupportedFeature("typed mesh legacy topology"))?;for child in &group.children{visit(child,world,depth+1,out)?;}}
                crate::AdditionalObject::MultiMesh(m)=>{for p in &m.primitives{mesh(&p.geometry,p.geometry.topology_report()?,world,out)?;}}
                crate::AdditionalObject::Lod(lod)=>{if let Some(child)=lod.selected(){visit(child,world,depth+1,out)?;}}
                crate::AdditionalObject::Clipping(g)=>{for child in &g.children{visit(child,world,depth+1,out)?;}}
                crate::AdditionalObject::Batched(batch)=>{
                    for instance in batch.instances.iter().flatten(){
                        let g=batch.geometries.get(instance.geometry_id).and_then(Option::as_ref).ok_or(StudioError::InvalidScene)?;
                        mesh(g,g.topology_report()?,world.child(&instance.object)?,out)?;
                    }
                }
                _=>{} // Triangle topology report excludes line/point/billboard geometry.
            }

        }
        Ok(())
    }
    let mut out = StudioReport::default();
    for n in &scene.children {
        visit(n, Affine::IDENTITY, 0, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod environment_tests {
    use super::*;

    #[test]
    fn studio_environment_reflects_direction_and_filters_roughness() {
        let view = Vector3::Z;
        let key = Vector3::new(1.0, 1.0, 1.0).normalized();
        let fill = Vector3::new(-1.0, 0.3, 0.5).normalized();
        let normal = (view + key).normalized();
        let smooth = environment_terms(normal, view, key, fill, 0.0);
        let rough = environment_terms(normal, view, key, fill, 1.0);
        let away = environment_terms(Vector3::Z, view, key, fill, 0.0);
        assert!(smooth.reflected[0] > rough.reflected[0] * 2.0);
        assert!(smooth.reflected[0] > away.reflected[0] * 2.0);
        assert!(rough.reflected.iter().all(|x| x.is_finite() && *x > 0.0));
    }
}

/// Explicit camera CPU rendering for triangle meshes. Homogeneous clipping
/// happens before perspective division, and interpolated UV/normal/world
/// position use reciprocal-W weights. The camera is caller-supplied and its
/// matrix is in world space (not an unresolved scene-relative child).
/// Lines/points use homogeneous segment clipping and depth, sprites are
/// generated as camera-facing quads. Static CPU preview, not GPU raster parity.
pub fn render_camera(scene:&Scene,camera:&crate::CameraNode,width:u32,height:u32)->Result<StudioImage,StudioError>{
    render_camera_with_display(scene,camera,width,height,StudioDisplaySettings::default())
}
/// Explicit projection camera with optional scene-linear display transform.
pub fn render_camera_with_display(scene:&Scene,camera:&crate::CameraNode,width:u32,height:u32,display:StudioDisplaySettings)->Result<StudioImage,StudioError>{
    let settings = CameraRenderSettings { display, ..Default::default() };
    render_camera_with_settings(scene, camera, width, height, settings).map(|r| r.image)
}
pub fn render_camera_with_work_limits(scene:&Scene,camera:&crate::CameraNode,width:u32,height:u32,display:StudioDisplaySettings,limits:StudioWorkLimits)->Result<StudioRenderResult,StudioError>{
    let settings = CameraRenderSettings { display, work_limits: Some(limits), antialias: false };
    render_camera_with_settings(scene, camera, width, height, settings)
}

/// Display and sampling options for a perspective or orthographic camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraRenderSettings {
    pub display: StudioDisplaySettings,
    /// Render four samples per output pixel (2×2 SSAA). Off by default.
    pub antialias: bool,
    /// Applied to the actual raster, including supersampling. None selects automatic limits.
    pub work_limits: Option<StudioWorkLimits>,
}

/// Render an explicit camera, returning the requested image size and actual work report.
/// With antialiasing the internal raster is twice as wide and high, so the existing
/// 4096 per-axis and 4,194,304 total pixel limits allow up to 1024×1024 square output.
pub fn render_camera_with_settings(
    scene: &Scene,
    camera: &crate::CameraNode,
    width: u32,
    height: u32,
    settings: CameraRenderSettings,
) -> Result<StudioRenderResult, StudioError> {
    let scale = if settings.antialias { 2 } else { 1 };
    let width = width.checked_mul(scale).ok_or(StudioError::InvalidSize)?;
    let height = height.checked_mul(scale).ok_or(StudioError::InvalidSize)?;
    let pixels = checked_pixels(width, height)?;
    let pixel_scale = scale as f32;
    let display = settings.display;
    let limits = settings.work_limits;
    let view=camera.camera().view_matrix().map_err(|_|StudioError::InvalidScene)?;
    let projection=camera.camera().projection_matrix;
    let world=camera.camera().world_matrix();
    let vp=projection.multiplied(view);
    let right=world.transform_direction(Vector3::X).normalized();
    let up=world.transform_direction(Vector3::Y).normalized();
    let back=world.transform_direction(Vector3::Z).normalized();
    let eye=world.transform_point(Vector3::ZERO).map_err(|_|StudioError::InvalidScene)?;
    let perspective=matches!(camera,crate::CameraNode::Perspective(_));
    let camera_layers=camera.camera().layers;
    let zoom=match camera{crate::CameraNode::Perspective(c)=>c.zoom,crate::CameraNode::Orthographic(c)=>c.zoom};
    if !zoom.is_finite()||zoom<=0.0{return Err(StudioError::InvalidScene);}
    let (mut triangles,extras)=collect_scene(scene,camera_layers,Some((eye,zoom)))?;
    let lights=collect_lights(scene,camera_layers,Some((eye,zoom)))?;
    for (sprite,world) in &extras.sprites{
        let mut mat=sprite.material.clone();let attenuation=match mat.model{crate::MaterialModel::Sprite{size_attenuation,..}=>size_attenuation,_=>return Err(StudioError::UnsupportedMaterial)};
        let scale=if perspective&&!attenuation{(-view.transform_point(world.offset).map_err(|_|StudioError::InvalidScene)?.z).max(0.0)}else{1.0};
        if scale==0.0{continue;}
        let size=crate::Vector2::new(world.columns[0].length()*scale,world.columns[1].length()*scale);
        let g=sprite.billboard_geometry(world.offset,right,up,size).map_err(|_|StudioError::InvalidScene)?;
        mat.model=crate::MaterialModel::Basic;mat.double_sided=true;
        collect_mesh(&g,&mat,Affine::IDENTITY,&mut triangles,sprite.cast_shadow,sprite.receive_shadow)?;
    }
    let prepared=PreparedEnvironment::new(scene,&triangles,&extras,display)?;
    let style=SceneStyle::from_scene(scene,display,limits,&prepared)?;
    let near_gl=camera.camera().clip_space==crate::ClipSpace::OpenGl;
    let reverse=camera.camera().reversed_depth;
    let key=(back*0.8+up*0.6-right*0.35).normalized();
    let fill=(back*0.5+up*0.15+right*0.85).normalized();
    let has_transmission=triangles.iter().any(|t|!t.shadow_only&&t.transmissive());
    if has_transmission&&style.display.tone_mapping.mode==crate::ToneMapping::LegacyStudio{return Err(StudioError::UnsupportedFeature("transmission in LegacyStudio"));}
    let(rgb,mut transmission_capture)=background_pixels(style,width,height,pixels,has_transmission,|x,y|Ok(camera.ray_from_ndc(crate::Vector2::new(x,y)).map_err(|_|StudioError::InvalidScene)?.direction))?;
    let mut transmission_buffer=None;
    let mut image=StudioImage{width,height,rgb};
    let shadow=shadow_bvh(&triangles,&lights,style.ambient_occlusion)?;
    let requested=requested_ray_taps(&lights,style.ambient_occlusion);
    let limits=style.work_limits.unwrap_or_else(||automatic_work_limits(pixels,requested,shadow.as_ref().map_or(0,|b|b.len())));
    let shadow_context=shadow.as_ref().map(|b|ShadowContext::new(b,limits,style.ambient_occlusion));
    let shadow=shadow_context.as_ref();
    let mut depths=vec![f32::NEG_INFINITY;pixels];
    let mut fragments=Vec::new();let mut samples=0u64;let mut visibility_samples=0u64;
    let deferred=shadow.is_some_and(|c|!c.bvh.is_empty());
    let mut winner=if deferred{vec![u32::MAX;pixels]}else{Vec::new()};
    #[derive(Clone,Copy)]
    struct ClipVertex{vertex:Vertex,clip:crate::Vector4}
    impl ClipVertex{
        fn lerp(self,other:Self,t:f32)->Self{
            let a=self.vertex;let b=other.vertex;let one=1.0-t;
            Self{clip:self.clip*one+other.clip*t,vertex:Vertex{
                position:a.position*one+b.position*t,normal:a.normal*one+b.normal*t,
                color:Color::linear(a.color.r*one+b.color.r*t,a.color.g*one+b.color.g*t,a.color.b*one+b.color.b*t),
                uv:std::array::from_fn(|n|a.uv[n]*one+b.uv[n]*t),alpha:a.alpha*one+b.alpha*t,tangent:a.tangent.zip(b.tangent).map(|(x,y)|x*one+y*t),
            }}
        }
    }
    let distance=|p:crate::Vector4,plane:usize|match plane{
        0=>p.w+p.x,1=>p.w-p.x,2=>p.w+p.y,3=>p.w-p.y,4=>if near_gl{p.w+p.z}else{p.z},_=>p.w-p.z,
    };
    for (transparent,prepass) in [(false,true),(false,false),(true,false)]{
        if prepass&&!deferred{continue;}
        if transparent{transmission_buffer=transmission_capture.take().map(|base|TransmissionBuffer::new(width,height,base)).transpose()?;}
        if !deferred||prepass||transparent{
        for primitive in extras.linear.iter().filter(|p|p.transparent==transparent){
            let mut point_sample=None;
            let homogeneous=|p:Vector3|vp.transform_vector4(crate::Vector4::new(p.x,p.y,p.z,1.0));
            let a=homogeneous(primitive.a);let b=homogeneous(primitive.b);
            if a.to_array().into_iter().chain(b.to_array()).any(|v|!v.is_finite()){return Err(StudioError::InvalidScene);}
            let(mut lo,mut hi)=(0.0f32,1.0f32);
            for plane in 0..6{
                let da=distance(a,plane);let db=distance(b,plane);
                if da<0.0&&db<0.0{lo=2.0;break;}
                if (da<0.0)!=(db<0.0){let t=da/(da-db);if da<0.0{lo=lo.max(t);}else{hi=hi.min(t);}}
            }
            if lo>hi{continue;}
            let aa=a+(b-a)*lo;let bb=a+(b-a)*hi;if aa.w<=1e-8||bb.w<=1e-8{continue;}
            let screen=|p:crate::Vector4|{let z=p.z/p.w;Vector3::new((p.x/p.w*0.5+0.5)*width as f32,(0.5-p.y/p.w*0.5)*height as f32,if reverse{z}else{-z})};
            let pa=screen(aa);let pb=screen(bb);let depth=if primitive.screen_point&&primitive.attenuation&&perspective{let v=view.transform_point(primitive.a).map_err(|_|StudioError::InvalidScene)?;(-v.z).max(1e-5)}else{1.0};
            let size = if primitive.screen_point && primitive.attenuation && perspective {
                (primitive.width * height as f32 * 0.5 / depth).clamp(0.5 * pixel_scale, 256.0 * pixel_scale)
            } else {
                primitive.width * pixel_scale
            };
            let radius = (size * 0.5).max(0.5 * pixel_scale);
            let minx=(pa.x.min(pb.x)-radius).floor().clamp(0.0,width as f32)as u32;let maxx=(pa.x.max(pb.x)+radius).ceil().clamp(0.0,width as f32)as u32;
            let miny=(pa.y.min(pb.y)-radius).floor().clamp(0.0,height as f32)as u32;let maxy=(pa.y.max(pb.y)+radius).ceil().clamp(0.0,height as f32)as u32;
            raster_charge(&mut samples,u64::from(maxx-minx)*u64::from(maxy-miny),limits.max_raster_samples,StudioBudgetKind::RasterSamples)?;
            let(dx,dy)=(pb.x-pa.x,pb.y-pa.y);let denom=dx*dx+dy*dy;
            for y in miny..maxy{for x in minx..maxx{
                let(px,py)=(x as f32+0.5,y as f32+0.5);let t=if denom>0.0{((px-pa.x)*dx+(py-pa.y)*dy)/denom}else{0.0}.clamp(0.0,1.0);
                let delta=crate::Vector2::new(px-pa.x-dx*t,py-pa.y-dy*t);
                let reciprocal=(1.0-t)/aa.w+t/bb.w;let linear=if reciprocal>0.0{t/bb.w/reciprocal}else{0.0};
                let world_t=lo+(hi-lo)*linear;let z=pa.z+(pb.z-pa.z)*t;let pixel=y as usize*width as usize+x as usize;
                if z<depths[pixel]{continue;}
                if let Some((scale,on,off,start,end))=primitive.dash{if ((start+(end-start)*world_t)*scale).rem_euclid(on+off)>on{continue;}}
                let Some((raw,alpha))=linear_fragment(primitive,&extras,style.prepared_environment,delta,radius,world_t,if primitive.linear_material.is_some()&&!primitive.screen_point{line_uv_gradient(primitive,dx,dy,denom,if t>0.0&&t<1.0{((hi-lo)as f64/(f64::from(aa.w)*f64::from(bb.w)*f64::from(reciprocal).powi(2)))as f32}else{0.0})}else{None},&mut point_sample)? else{continue;};
                let mut color=linear_primitive_tone(raw,primitive.tone_mapped,style.display)?;
                if primitive.fog{if let Some(fog)=style.fog{let point=primitive.a+(primitive.b-primitive.a)*world_t;let d=(-view.transform_point(point).map_err(|_|StudioError::InvalidScene)?.z).max(0.0);let amount=fog.factor(d).map_err(|_|StudioError::InvalidScene)?;let fc=fog.color().to_array();color=std::array::from_fn(|i|color[i]*(1.0-amount)+fc[i]*amount);}}
                if transparent{if fragments.len()>=MAX_FRAGMENTS{return Err(StudioError::TooLarge);}if alpha>0.0{fragments.push(Fragment{pixel,z,color,alpha});}}
                else{
                    if let Some(base)=&mut transmission_capture{let point=primitive.a+(primitive.b-primitive.a)*world_t;let depth=(-view.transform_point(point).map_err(|_|StudioError::InvalidScene)?.z).max(0.0);base[pixel]=capture_fog(raw,primitive.fog,style.fog,depth)?;}
                    depths[pixel]=z;image.rgb[pixel*3..pixel*3+3].copy_from_slice(&color.map(encode));
                }
            }}
        }
        } // linear primitive depth and color are established once
        for (tri_index,tri) in triangles.iter().enumerate().filter(|(_,t)|!t.shadow_only&&t.transparent_pass()==transparent){
            let mut poly=Vec::with_capacity(9);
            for vertex in tri.vertices{
                let p=vertex.position;let clip=vp.transform_vector4(crate::Vector4::new(p.x,p.y,p.z,1.0));
                if ![clip.x,clip.y,clip.z,clip.w].into_iter().all(f32::is_finite){return Err(StudioError::InvalidScene);}
                poly.push(ClipVertex{vertex,clip});
            }
            // Sutherland–Hodgman in homogeneous clip space. At most nine
            // corners from clipping a triangle against six clip planes.
            for plane in 0..6{
                if poly.is_empty(){break;}
                let mut out=Vec::with_capacity(10);let mut prev=poly[poly.len()-1];let mut pd=distance(prev.clip,plane);
                for &current in &poly{
                    let cd=distance(current.clip,plane);
                    if (pd>=0.0)!=(cd>=0.0){let denom=pd-cd;if denom==0.0||!denom.is_finite(){return Err(StudioError::InvalidScene);}out.push(prev.lerp(current,(pd/denom).clamp(0.0,1.0)));}
                    if cd>=0.0{out.push(current);}
                    prev=current;pd=cd;
                }
                poly=out;
            }
            if poly.len()<3{continue;}
            // Clip polygon triangulation with no new vertices beyond intersections.
            for i in 1..poly.len()-1{
                let corners=[poly[0],poly[i],poly[i+1]];
                if corners.iter().any(|c|c.clip.w<=1e-8){continue;}
                let invw=corners.map(|v|1.0/v.clip.w);
                let p=std::array::from_fn::<_,3,_>(|i|{
                    let q=corners[i].clip;let w=invw[i];
                    let z=q.z*w;Vector3::new((q.x*w*0.5+0.5)*width as f32,(0.5-q.y*w*0.5)*height as f32,if reverse{z}else{-z})
                });
                let area=edge(p[0],p[1],p[2].x,p[2].y);
                if !area.is_finite()||area.abs()<1e-10||(!tri.double_sided&&((area>0.0)!=tri.back_side)){continue;}
                let uv_plane=if tri.has_uv_maps&&!style.prepared_environment.legacy{
                    Some(UvPlane::new(p,area,corners.map(|c|c.vertex),invw,true))
                }else{None};
                let minx=p.iter().map(|p|p.x).fold(f32::INFINITY,f32::min).floor().clamp(0.0,width as f32)as u32;
                let maxx=p.iter().map(|p|p.x).fold(f32::NEG_INFINITY,f32::max).ceil().clamp(0.0,width as f32)as u32;
                let miny=p.iter().map(|p|p.y).fold(f32::INFINITY,f32::min).floor().clamp(0.0,height as f32)as u32;
                let maxy=p.iter().map(|p|p.y).fold(f32::NEG_INFINITY,f32::max).ceil().clamp(0.0,height as f32)as u32;
                let area_samples=u64::from(maxx-minx)*u64::from(maxy-miny);
                if prepass{raster_charge(&mut visibility_samples,area_samples,limits.max_visibility_samples,StudioBudgetKind::VisibilitySamples)?;}
                else{raster_charge(&mut samples,area_samples,limits.max_raster_samples,StudioBudgetKind::RasterSamples)?;}
                for y in miny..maxy{for x in minx..maxx{
                    let (xx,yy)=(x as f32+0.5,y as f32+0.5);
                    let a=edge(p[1],p[2],xx,yy)/area;let b=edge(p[2],p[0],xx,yy)/area;let c=edge(p[0],p[1],xx,yy)/area;
                    if !half_open(a,p[1],p[2],area)||!half_open(b,p[2],p[0],area)||!half_open(c,p[0],p[1],area){continue;}
                    let z=a*p[0].z+b*p[1].z+c*p[2].z;let pixel=y as usize*width as usize+x as usize;
                    // Up to seven clip-triangulated pieces per source triangle;
                    // the stable source index + piece index identifies a winner.
                    let token=(tri_index*16+i)as u32;
                    if !z.is_finite(){continue;}
                    if deferred&&!transparent&&!prepass{if winner[pixel]!=token{continue;}}
                    else if z<depths[pixel]{continue;}
                    let w=[a*invw[0],b*invw[1],c*invw[2]];let sum=w.iter().sum::<f32>();if sum<=0.0||!sum.is_finite(){continue;}
                    let [a,b,c]=w.map(|v|v/sum);let [a0,b0,c0]=corners.map(|p|p.vertex);
                    if prepass&&tri.alpha_test==0.0{depths[pixel]=z;winner[pixel]=token;continue;}
                    let point=a0.position*a+b0.position*b+c0.position*c;
                    let normal=(a0.normal*a+b0.normal*b+c0.normal*c).normalized()*if area>0.0{-1.0}else{1.0};
                    let viewer=if perspective{(eye-point).normalized()}else{back};
                    let uv=std::array::from_fn(|n|a0.uv[n]*a+b0.uv[n]*b+c0.uv[n]*c);
                    let gradients=uv_plane.as_ref().map(|plane|plane.at(uv,sum));
                    let tex=if let Some(map)=&tri.map{style.prepared_environment.sample_uv(map,uv[map.channel as usize],gradients.as_ref().map(|g|g[map.channel as usize]))?}else{[1.0;4]};
                    let alpha_tex=if let Some(map)=&tri.alpha_map{style.prepared_environment.sample_uv(map,uv[map.channel as usize],gradients.as_ref().map(|g|g[map.channel as usize]))?[1]}else{1.0};
                    let mut alpha=(tri.opacity*tex[3]*alpha_tex*(a0.alpha*a+b0.alpha*b+c0.alpha*c)).clamp(0.0,1.0);
                    if matches!(tri.model,StudioModel::Shadow){alpha*=shadow_receiver_alpha(point,normal,tri.receive_shadow,&lights,shadow)?;}
                    if alpha<tri.alpha_test||(transparent&&alpha==0.0){continue;}
                    if prepass{depths[pixel]=z;winner[pixel]=token;continue;}
                    let base=[(a0.color.r*a+b0.color.r*b+c0.color.r*c)*tex[0],(a0.color.g*a+b0.color.g*b+c0.color.g*c)*tex[1],(a0.color.b*a+b0.color.b*b+c0.color.b*c)*tex[2]];
                    let tangent=a0.tangent.zip(b0.tangent).zip(c0.tangent).map(|((x,y),z)|x*a+y*b+z*c);let maps=shading_maps(tri,uv,normal,tangent,if area>0.0{-1.0}else{1.0},gradients.as_ref(),style.prepared_environment)?;let normal=maps.normal;
                    let lit=||{let mut l=surface_lighting(normal,viewer,point,key,fill,tri,maps,&lights,shadow,style.ambient_occlusion,style.environment,style.display,style.prepared_environment)?;let scale=if tri.env_map.is_some(){1.0}else{style.environment_intensity};for v in l.environment.diffuse.iter_mut().chain(l.environment.reflected.iter_mut()){*v*=scale*maps.ao;}for(i,v)in maps.light_map.into_iter().enumerate(){l.environment.diffuse[i]+=v*maps.ao;}Ok::<_,StudioError>(l)};
                    // Keep scene-linear radiance until the full RGB display stage.
                    let mut color=match tri.model{
                        StudioModel::Basic|StudioModel::Shadow=>base,
                        StudioModel::Matcap=>{let m=matcap_color(tri,normal,viewer,up,right)?;std::array::from_fn(|i|base[i]*m[i])},
                        StudioModel::Normal=>[normal.dot(right)*0.5+0.5,normal.dot(up)*0.5+0.5,normal.dot(back)*0.5+0.5],
                        StudioModel::Depth=>[if reverse{z.clamp(0.0,1.0)}else if near_gl{(z*0.5+0.5).clamp(0.0,1.0)}else{(1.0+z).clamp(0.0,1.0)};3],
                        StudioModel::Distance{reference,near,far}=>[((point.distance_to(reference)-near)/(far-near)).clamp(0.0,1.0);3],
                        StudioModel::Pbr=>{
                            let l=lit()?;let e=maps.emissive.to_array();
                            let transmitted=if maps.transmission>0.0{
                                let buffer=transmission_buffer.as_ref().ok_or(StudioError::InvalidScene)?;
                                Some(volume_sample(buffer,normal,viewer,point,maps.roughness,tri.physical.ior,maps.thickness,tri.model_scale,tri.physical.attenuation_color,tri.physical.attenuation_distance,tri.physical.dispersion,|p|{
                                    let q=vp.transform_vector4(crate::Vector4::new(p.x,p.y,p.z,1.0));
                                    if !q.is_finite()||q.w<=1e-8{return Err(StudioError::UnsupportedFeature("transmission exit behind camera"));}
                                    Ok([q.x/q.w*0.5+0.5,0.5-q.y/q.w*0.5])
                                })?)
                            }else{None};
                            std::array::from_fn(|i|shade_radiance_channel(base[i],e[i],maps.metalness,maps.dielectric_f0[i],maps.specular_intensity,i,l,transmitted.map(|r|(maps.transmission,r[i]))))
                        },
                        StudioModel::Lambert|StudioModel::Phong{..}|StudioModel::Toon{..}=>{
                            let l=lit()?;let e=maps.emissive.to_array();std::array::from_fn(|i|{let diffuse=if matches!(tri.model,StudioModel::Toon{..}){l.toon[i]}else{l.lambert[i]};let spec=if let StudioModel::Phong{specular,..}=tri.model{specular.to_array()[i]*l.phong[i]}else{0.0};base[i]*(l.environment.diffuse[i]+diffuse)+spec+e[i]})
                        }
                    };
                    if !transparent{if let Some(base)=&mut transmission_capture{let depth=(-view.transform_point(point).map_err(|_|StudioError::InvalidScene)?.z).max(0.0);base[pixel]=capture_fog(color,tri.fog,style.fog,depth)?;}}
                    color=preview_tone(color,tri.model,tri.tone_mapped,style.display)?;
                    if tri.fog{if let Some(fog)=style.fog{let depth=(-view.transform_point(point).map_err(|_|StudioError::InvalidScene)?.z).max(0.0);let amount=fog.factor(depth).map_err(|_|StudioError::InvalidScene)?;let fc=fog.color().to_array();color=std::array::from_fn(|i|color[i]*(1.0-amount)+fc[i]*amount);}}
                    if transparent{if fragments.len()>=MAX_FRAGMENTS{return Err(StudioError::TooLarge);}fragments.push(Fragment{pixel,z,color,alpha});}
                    else{depths[pixel]=z;image.rgb[pixel*3..pixel*3+3].copy_from_slice(&color.map(encode));}
                }}
            }
        }
    }
    fragments.sort_by(|a,b|a.pixel.cmp(&b.pixel).then(a.z.total_cmp(&b.z)));
    for run in fragments.chunk_by(|a,b|a.pixel==b.pixel){
        let i=run[0].pixel*3;let mut dst=[decode_srgb(image.rgb[i]),decode_srgb(image.rgb[i+1]),decode_srgb(image.rgb[i+2])];
        for f in run{for(d,c)in dst.iter_mut().zip(f.color){*d=*d*(1.0-f.alpha)+c*f.alpha;}}
        image.rgb[i..i+3].copy_from_slice(&dst.map(encode));
    }
    let report = work_report(shadow, pixels, requested, limits, samples, visibility_samples,
        transmission_buffer.as_ref().map_or(0, TransmissionBuffer::taps));
    let result = StudioRenderResult { image, views: vec![report] };
    Ok(if settings.antialias { resolve_2x(result) } else { result })
}
