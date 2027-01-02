//! CPU-independent material descriptions following Three.js r188 class families.
//! The portable studio consumes the explicitly supported models; unsupported
//! shader/renderer-specific states remain typed data rather than silent fallbacks.
use crate::{Color, Matrix3, Matrix4, MeshStandardMaterial, Plane, Texture, Vector2, Vector3, Vector4};
use std::{collections::BTreeMap,ops::{Deref,DerefMut},sync::Arc};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum MaterialSide{#[default] Front,Back,Double}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Blending{None,#[default] Normal,Additive,Subtractive,Multiply,Custom}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum DepthFunction{Never,Always,Less,#[default] LessEqual,Equal,GreaterEqual,Greater,NotEqual}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum BlendEquation{#[default] Add,Subtract,ReverseSubtract,Min,Max}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum BlendFactor{Zero,One,SrcColor,OneMinusSrcColor,#[default] SrcAlpha,OneMinusSrcAlpha,DstAlpha,OneMinusDstAlpha,DstColor,OneMinusDstColor,SrcAlphaSaturate,ConstantColor,OneMinusConstantColor,ConstantAlpha,OneMinusConstantAlpha}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum StencilOperation{#[default] Keep,Zero,Replace,Increment,Decrement,IncrementWrap,DecrementWrap,Invert}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum NormalMapType{#[default] TangentSpace,ObjectSpace}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum WireframeCap{Butt,#[default] Round,Square}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum WireframeJoin{#[default] Round,Bevel,Miter}
/// Ordinary declared shader precision. A backend may not support the requested
/// level; this descriptor does not compile a shader or query hardware.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ShaderPrecision{Low,Medium,High}
/// Bounded JSON-compatible authored material metadata, independent of shader
/// execution or renderer resources.
#[derive(Clone,Debug,PartialEq)]
pub enum MaterialUserValue{
    Null,Bool(bool),Number(f64),String(String),Array(Vec<MaterialUserValue>),Object(BTreeMap<String,MaterialUserValue>),
}
fn validate_metadata(value:&MaterialUserValue,depth:usize,nodes:&mut usize,bytes:&mut usize)->Result<(),crate::MathError>{
    use MaterialUserValue::*;
    if depth>32{return Err(crate::MathError::InvalidParameter);}
    *nodes=nodes.checked_add(1).filter(|&n|n<=65_536).ok_or(crate::MathError::InvalidParameter)?;
    match value{
        Number(v) if !v.is_finite()=>return Err(crate::MathError::NonFinite),
        String(v)=>{*bytes=bytes.checked_add(v.len()).filter(|&n|n<=1024*1024).ok_or(crate::MathError::InvalidParameter)?;},
        Array(values)=>for v in values{validate_metadata(v,depth+1,nodes,bytes)?;},
        Object(values)=>for (key,v) in values{
            if key.len()>4096{return Err(crate::MathError::InvalidParameter);}
            *bytes=bytes.checked_add(key.len()).filter(|&n|n<=1024*1024).ok_or(crate::MathError::InvalidParameter)?;
            validate_metadata(v,depth+1,nodes,bytes)?;
        },
        _=>{}
    }Ok(())
}
#[derive(Clone,Debug,PartialEq)]
pub struct MaterialOptions{
    pub side:MaterialSide,pub blending:Blending,pub blend_src:BlendFactor,pub blend_dst:BlendFactor,pub blend_equation:BlendEquation,
    /// None inherits the corresponding RGB selector, as in r188 Material.
    pub blend_src_alpha:Option<BlendFactor>,pub blend_dst_alpha:Option<BlendFactor>,pub blend_equation_alpha:Option<BlendEquation>,
    pub blend_color:Color,pub blend_alpha:f32,
    pub shadow_side:Option<MaterialSide>,pub allow_override:bool,pub precision:Option<ShaderPrecision>,
    pub user_data:BTreeMap<String,MaterialUserValue>,
    pub depth_func:DepthFunction,pub depth_test:bool,pub depth_write:bool,pub color_write:bool,pub visible:bool,
    pub alpha_test:f32,pub alpha_hash:bool,pub premultiplied_alpha:bool,pub tone_mapped:bool,pub fog:bool,
    pub alpha_to_coverage:bool,pub force_single_pass:bool,pub version:u64,
    pub wireframe:bool,pub wireframe_linewidth:f32,pub wireframe_linecap:WireframeCap,pub wireframe_linejoin:WireframeJoin,pub dithering:bool,
    pub polygon_offset:bool,pub polygon_offset_factor:f32,pub polygon_offset_units:f32,
    pub stencil_write:bool,pub stencil_func:DepthFunction,pub stencil_ref:u32,pub stencil_write_mask:u32,pub stencil_func_mask:u32,
    pub stencil_fail:StencilOperation,pub stencil_z_fail:StencilOperation,pub stencil_z_pass:StencilOperation,
    pub clipping_planes:Vec<Plane>,pub clip_intersection:bool,pub clip_shadows:bool,
}
impl Default for MaterialOptions{
    fn default()->Self{Self{side:MaterialSide::Front,blending:Blending::Normal,blend_src:BlendFactor::SrcAlpha,blend_dst:BlendFactor::OneMinusSrcAlpha,blend_equation:BlendEquation::Add,blend_src_alpha:None,blend_dst_alpha:None,blend_equation_alpha:None,blend_color:Color::BLACK,blend_alpha:0.0,shadow_side:None,allow_override:true,precision:None,user_data:BTreeMap::new(),depth_func:DepthFunction::LessEqual,depth_test:true,depth_write:true,color_write:true,visible:true,alpha_test:0.0,alpha_hash:false,premultiplied_alpha:false,tone_mapped:true,fog:true,alpha_to_coverage:false,force_single_pass:false,version:0,wireframe:false,wireframe_linewidth:1.0,wireframe_linecap:WireframeCap::Round,wireframe_linejoin:WireframeJoin::Round,dithering:false,polygon_offset:false,polygon_offset_factor:0.0,polygon_offset_units:0.0,stencil_write:false,stencil_func:DepthFunction::Always,stencil_ref:0,stencil_write_mask:255,stencil_func_mask:255,stencil_fail:StencilOperation::Keep,stencil_z_fail:StencilOperation::Keep,stencil_z_pass:StencilOperation::Keep,clipping_planes:Vec::new(),clip_intersection:false,clip_shadows:false}}
}

impl MaterialOptions{
    pub fn set_user_data(&mut self,user_data:BTreeMap<String,MaterialUserValue>)->Result<&mut Self,crate::MathError>{
        Self::validate_user_data(&user_data)?;self.user_data=user_data;Ok(self)
    }
    pub(crate) fn validate_user_data(user_data:&BTreeMap<String,MaterialUserValue>)->Result<(),crate::MathError>{
        let(mut nodes,mut bytes)=(0usize,0usize);
        for(key,value)in user_data{
            if key.len()>4096{return Err(crate::MathError::InvalidParameter);}
            bytes=bytes.checked_add(key.len()).filter(|&n|n<=1024*1024).ok_or(crate::MathError::InvalidParameter)?;
            validate_metadata(value,1,&mut nodes,&mut bytes)?;
        }Ok(())
    }
    /// Explicit native revision notification, equivalent to r188 needsUpdate.
    #[doc(alias="needsUpdate")]
    pub fn mark_needs_update(&mut self)->Result<(),crate::MathError>{
        self.version=self.version.checked_add(1).ok_or(crate::MathError::InvalidParameter)?;Ok(())
    }
    /// r188 alphaTest changes shader specialization only when crossing zero.
    pub fn set_alpha_test(&mut self,value:f32)->Result<&mut Self,crate::MathError>{
        if !(0.0..=1.0).contains(&value){return Err(crate::MathError::InvalidParameter);}
        if (self.alpha_test>0.0)!=(value>0.0){self.mark_needs_update()?;}
        self.alpha_test=value;Ok(self)
    }
    /// r188 shadow-map material approximates alpha-to-coverage with an alpha
    /// cutoff of 0.5. Actual multisample coverage remains backend-owned.
    pub fn effective_shadow_alpha_test(&self)->f32{if self.alpha_to_coverage{0.5}else{self.alpha_test}}
    /// Explicit material precision overrides a backend/default request.
    pub fn effective_precision(&self,default:ShaderPrecision)->ShaderPrecision{self.precision.unwrap_or(default)}
    /// Resolve RGB and alpha equation/factors separately, matching r188
    /// WebGLState.setBlending and setMaterial. The return value contains
    /// [RGB, alpha] tuples of (equation, source factor, destination factor);
    /// None means blending disabled, not a default alpha blend.
    pub fn blend_components(&self,transparent:bool)->Result<Option<[(BlendEquation,BlendFactor,BlendFactor);2]>,crate::MathError>{
        use BlendEquation::Add;
        use BlendFactor::*;
        let pair=match self.blending{
            Blending::None=>return Ok(None),
            Blending::Normal if !transparent=>return Ok(None),
            Blending::Normal=>[(Add,if self.premultiplied_alpha{One}else{SrcAlpha},OneMinusSrcAlpha),(Add,One,OneMinusSrcAlpha)],
            Blending::Additive=>[(Add,if self.premultiplied_alpha{One}else{SrcAlpha},One),(Add,One,One)],
            Blending::Subtractive if self.premultiplied_alpha=>[(Add,Zero,OneMinusSrcColor),(Add,Zero,One)],
            Blending::Multiply if self.premultiplied_alpha=>[(Add,DstColor,OneMinusSrcAlpha),(Add,Zero,One)],
            Blending::Subtractive|Blending::Multiply=>return Err(crate::MathError::InvalidParameter),
            Blending::Custom=>[
                (self.blend_equation,self.blend_src,self.blend_dst),
                (self.blend_equation_alpha.unwrap_or(self.blend_equation),self.blend_src_alpha.unwrap_or(self.blend_src),self.blend_dst_alpha.unwrap_or(self.blend_dst)),
            ],
        };
        // Saturate is a source factor only. Native backends can impose
        // additional format/feature limitations when creating a pipeline.
        if pair.iter().any(|&(_,_,dst)|dst==SrcAlphaSaturate){return Err(crate::MathError::InvalidParameter);}
        Ok(Some(pair))
    }
    /// CPU reference for ordinary linear RGBA blending; does not apply
    /// tone mapping, depth/stencil, framebuffer quantization or multisampling.
    /// When premultiplied_alpha is set, source RGB must already be premultiplied.
    /// Alpha of source/destination is normalized, RGB and result are unclamped
    /// (a normalized framebuffer consumer clamps/quantizes after composition).
    pub fn composite_rgba(&self,source:[f32;4],destination:[f32;4],transparent:bool)->Result<[f32;4],crate::MathError>{
        if !source.into_iter().chain(destination).all(f32::is_finite){return Err(crate::MathError::NonFinite);}
        if !(0.0..=1.0).contains(&source[3])||!(0.0..=1.0).contains(&destination[3]){return Err(crate::MathError::InvalidParameter);}
        if !self.color_write{return Ok(destination);}
        let Some(components)=self.blend_components(transparent)? else{return Ok(source);};
        let constant=if self.blending==Blending::Custom{
            if !self.blend_color.is_finite()||!self.blend_alpha.is_finite(){return Err(crate::MathError::NonFinite);}
            [self.blend_color.r,self.blend_color.g,self.blend_color.b,self.blend_alpha].map(|v|v.clamp(0.0,1.0))
        }else{[0.0;4]};
        let factor=|f:BlendFactor,i:usize|->f32{
            use BlendFactor::*;
            match f{
                Zero=>0.0,One=>1.0,SrcColor=>source[i],OneMinusSrcColor=>1.0-source[i],
                SrcAlpha=>source[3],OneMinusSrcAlpha=>1.0-source[3],
                DstColor=>destination[i],OneMinusDstColor=>1.0-destination[i],
                DstAlpha=>destination[3],OneMinusDstAlpha=>1.0-destination[3],
                SrcAlphaSaturate=>if i==3{1.0}else{source[3].min(1.0-destination[3])},
                ConstantColor=>constant[i],OneMinusConstantColor=>1.0-constant[i],
                ConstantAlpha=>constant[3],OneMinusConstantAlpha=>1.0-constant[3],
            }
        };
        let result=std::array::from_fn(|i|{
            let (equation,sf,df)=components[usize::from(i==3)];
            use BlendEquation::*;
            match equation{
                Min=>source[i].min(destination[i]),Max=>source[i].max(destination[i]),
                Add=>source[i]*factor(sf,i)+destination[i]*factor(df,i),
                Subtract=>source[i]*factor(sf,i)-destination[i]*factor(df,i),
                ReverseSubtract=>destination[i]*factor(df,i)-source[i]*factor(sf,i),
            }
        });
        if !result.into_iter().all(f32::is_finite){return Err(crate::MathError::NonFinite);}Ok(result)
    }
}

#[derive(Clone,Debug,Default,PartialEq)]
pub struct MaterialTextures{
    pub map:Option<Arc<Texture>>,pub alpha_map:Option<Arc<Texture>>,pub light_map:Option<Arc<Texture>>,
    pub ao_map:Option<Arc<Texture>>,pub emissive_map:Option<Arc<Texture>>,pub bump_map:Option<Arc<Texture>>,
    pub normal_map:Option<Arc<Texture>>,pub displacement_map:Option<Arc<Texture>>,pub specular_map:Option<Arc<Texture>>,
    pub roughness_map:Option<Arc<Texture>>,pub metalness_map:Option<Arc<Texture>>,pub env_map:Option<Arc<Texture>>,
    pub gradient_map:Option<Arc<Texture>>,pub matcap:Option<Arc<Texture>>,pub clearcoat_map:Option<Arc<Texture>>,
    pub clearcoat_roughness_map:Option<Arc<Texture>>,pub clearcoat_normal_map:Option<Arc<Texture>>,
    pub transmission_map:Option<Arc<Texture>>,pub thickness_map:Option<Arc<Texture>>,pub sheen_color_map:Option<Arc<Texture>>,
    pub sheen_roughness_map:Option<Arc<Texture>>,pub diffuse_roughness_map:Option<Arc<Texture>>,pub iridescence_map:Option<Arc<Texture>>,pub iridescence_thickness_map:Option<Arc<Texture>>,
    pub anisotropy_map:Option<Arc<Texture>>,pub specular_intensity_map:Option<Arc<Texture>>,pub specular_color_map:Option<Arc<Texture>>,
}
impl MaterialTextures{
    pub fn standard_channels(&self)->impl Iterator<Item=u8>+'_ {
        [self.map.as_ref(),self.alpha_map.as_ref(),self.normal_map.as_ref(),self.light_map.as_ref(),self.bump_map.as_ref(),self.displacement_map.as_ref(),self.ao_map.as_ref(),self.roughness_map.as_ref(),self.metalness_map.as_ref(),self.emissive_map.as_ref(),self.clearcoat_map.as_ref(),self.clearcoat_roughness_map.as_ref(),self.clearcoat_normal_map.as_ref(),self.transmission_map.as_ref(),self.thickness_map.as_ref(),self.sheen_color_map.as_ref(),self.sheen_roughness_map.as_ref(),self.diffuse_roughness_map.as_ref(),self.iridescence_map.as_ref(),self.iridescence_thickness_map.as_ref(),self.anisotropy_map.as_ref(),self.specular_intensity_map.as_ref(),self.specular_color_map.as_ref()].into_iter().flatten().map(|t|t.channel)
    }
    pub fn has_any(&self)->bool{self.map.is_some()||self.alpha_map.is_some()||self.has_advanced()}
    pub fn has_advanced(&self)->bool{
        self.light_map.is_some()||self.ao_map.is_some()||self.emissive_map.is_some()||self.bump_map.is_some()||self.normal_map.is_some()||self.displacement_map.is_some()||self.specular_map.is_some()||self.roughness_map.is_some()||self.metalness_map.is_some()||self.env_map.is_some()||self.gradient_map.is_some()||self.matcap.is_some()||self.clearcoat_map.is_some()||self.clearcoat_roughness_map.is_some()||self.clearcoat_normal_map.is_some()||self.transmission_map.is_some()||self.thickness_map.is_some()||self.sheen_color_map.is_some()||self.sheen_roughness_map.is_some()||self.diffuse_roughness_map.is_some()||self.iridescence_map.is_some()||self.iridescence_thickness_map.is_some()||self.anisotropy_map.is_some()||self.specular_intensity_map.is_some()||self.specular_color_map.is_some()
    }
}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct PhysicalParameters{
    pub ior:f32,pub transmission:f32,pub thickness:f32,pub attenuation_distance:f32,pub attenuation_color:Color,
    pub sheen:f32,pub sheen_color:Color,pub sheen_roughness:f32,pub iridescence:f32,pub iridescence_ior:f32,pub iridescence_thickness_range:[f32;2],
    pub anisotropy:f32,pub anisotropy_rotation:f32,pub specular_intensity:f32,pub specular_color:Color,pub dispersion:f32,pub diffuse_roughness:f32,pub retroreflectivity:f32,
}
impl Default for PhysicalParameters{fn default()->Self{Self{ior:1.5,transmission:0.0,thickness:0.0,attenuation_distance:f32::INFINITY,attenuation_color:Color::WHITE,sheen:0.0,sheen_color:Color::BLACK,sheen_roughness:1.0,iridescence:0.0,iridescence_ior:1.3,iridescence_thickness_range:[100.0,400.0],anisotropy:0.0,anisotropy_rotation:0.0,specular_intensity:1.0,specular_color:Color::WHITE,dispersion:0.0,diffuse_roughness:0.0,retroreflectivity:0.0}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DepthPacking{Basic,Rgba,Rgb,Rg}
#[derive(Clone,Debug,PartialEq)]
pub enum UniformValue{Bool(bool),Float(f32),Int(i32),Vector2(Vector2),Vector3(Vector3),Vector4(Vector4),Color(Color),Matrix3(Matrix3),Matrix4(Matrix4),Texture(Arc<Texture>),FloatArray(Vec<f32>)}
#[derive(Clone,Debug,PartialEq)]
pub struct ShaderParameters{
    pub vertex_shader:String,pub fragment_shader:String,pub defines:BTreeMap<String,String>,pub uniforms:BTreeMap<String,UniformValue>,
    pub glsl_version:Option<String>,pub lights:bool,pub clipping:bool,
    /// CPU group descriptions; no shader backend buffer layout is implied.
    pub uniforms_groups:Vec<crate::UniformsGroup>,
    /// Fallback values for missing generic vertex attributes.
    pub default_attribute_values:BTreeMap<String,Vec<f32>>,
}
impl Default for ShaderParameters{
    fn default()->Self{
        let mut out=Self{vertex_shader:String::new(),fragment_shader:String::new(),defines:BTreeMap::new(),uniforms:BTreeMap::new(),glsl_version:None,lights:false,clipping:false,uniforms_groups:Vec::new(),default_attribute_values:BTreeMap::new()};
        out.reset_default_attribute_values();out
    }
}
impl ShaderParameters{
    /// r188 defaults for missing color, uv and secondary uv.
    pub fn reset_default_attribute_values(&mut self){
        self.default_attribute_values=BTreeMap::from([
            ("color".into(),vec![1.0,1.0,1.0]),("uv".into(),vec![0.0,0.0]),("uv1".into(),vec![0.0,0.0])
        ]);
    }
    pub fn set_default_attribute_value(&mut self,name:impl Into<String>,value:Vec<f32>)->Result<&mut Self,crate::MathError>{
        let name=name.into();
        if name.is_empty()||name.len()>4096||value.is_empty()||value.len()>4||value.iter().any(|v|!v.is_finite())||
            (!self.default_attribute_values.contains_key(&name)&&self.default_attribute_values.len()>=4096){return Err(crate::MathError::InvalidParameter);}
        self.default_attribute_values.insert(name,value);Ok(self)
    }
    pub fn default_attribute_value(&self,name:&str)->Option<&[f32]>{self.default_attribute_values.get(name).map(Vec::as_slice)}
    pub fn add_uniform_group(&mut self,group:crate::UniformsGroup)->Result<&mut Self,crate::RuntimeError>{
        if group.name.len()>4096||group.uniforms.len()>4096||self.uniforms_groups.len()>=4096{return Err(crate::RuntimeError::Limit);}
        self.uniforms_groups.push(group);Ok(self)
    }
    pub fn remove_uniform_group(&mut self,index:usize)->Option<crate::UniformsGroup>{
        if index>=self.uniforms_groups.len(){None}else{Some(self.uniforms_groups.remove(index))}
    }
    /// r188 ShaderMaterial.copy uses cloneUniforms and cloneUniformsGroups.
    /// Native explicit CPU copy creates independent texture descriptors,
    /// ordinary arrays and new groups while sharing immutable texture Source.
    pub fn clone_cpu(&self)->Result<Self,crate::RuntimeError>{
        Ok(Self{
            vertex_shader:self.vertex_shader.clone(),fragment_shader:self.fragment_shader.clone(),
            defines:self.defines.clone(),uniforms:crate::UniformsUtils::clone_uniforms(&self.uniforms)?,
            glsl_version:self.glsl_version.clone(),lights:self.lights,clipping:self.clipping,
            uniforms_groups:crate::UniformsUtils::clone_uniforms_groups(&self.uniforms_groups)?,
            default_attribute_values:self.default_attribute_values.clone(),
        })
    }
}
#[derive(Clone,Debug,Default,PartialEq)]
pub enum MaterialModel{
    #[default] Standard,Physical,Basic,Lambert,Phong{specular:Color,shininess:f32},Toon{steps:u8},Normal,Depth{packing:DepthPacking},Distance{reference:Vector3,near:f32,far:f32},Matcap,
    LineBasic{linewidth:f32},LineDashed{linewidth:f32,scale:f32,dash_size:f32,gap_size:f32},Points{size:f32,size_attenuation:bool},Sprite{rotation:f32,size_attenuation:bool},Shadow,
    Shader(Box<ShaderParameters>),RawShader(Box<ShaderParameters>),
}
/// Rust counterpart to Material.setValues. Missing options leave the value
/// unchanged; whole typed model/options/map groups are explicitly replaced.
/// A renderer still validates whether its backend supports the resulting state.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct MaterialPatch {
    pub name:Option<String>,
    pub color:Option<Color>,
    pub roughness:Option<f32>,
    pub metalness:Option<f32>,
    pub emissive:Option<Color>,
    pub emissive_intensity:Option<f32>,
    pub opacity:Option<f32>,
    pub transparent:Option<bool>,
    pub double_sided:Option<bool>,
    pub vertex_colors:Option<bool>,
    pub clearcoat:Option<f32>,
    pub clearcoat_roughness:Option<f32>,
    pub normal_scale:Option<Vector2>,
    pub clearcoat_normal_scale:Option<Vector2>,
    pub ao_map_intensity:Option<f32>,
    pub normal_map_type:Option<NormalMapType>,
    pub light_map_intensity:Option<f32>,
    pub env_map_intensity:Option<f32>,
    pub env_map_rotation:Option<crate::OrderedEuler>,
    pub bump_scale:Option<f32>,
    pub displacement_scale:Option<f32>,
    pub displacement_bias:Option<f32>,
    pub flat_shading:Option<bool>,
    pub model:Option<MaterialModel>,
    pub options:Option<MaterialOptions>,
    pub maps:Option<MaterialTextures>,
    pub physical:Option<PhysicalParameters>,
}
impl MeshStandardMaterial{
    /// r188 scene override policy: an opt-out keeps the authored material.
    pub fn effective_scene_material<'a>(&'a self,override_material:Option<&'a Self>)->&'a Self{
        if self.options.allow_override{override_material.unwrap_or(self)}else{self}
    }
    /// r188 transparent double-sided material normally draws the back side
    /// before the front side. forceSinglePass preserves one double-sided
    /// draw. This is a CPU-side pass plan, not a renderer invocation.
    pub fn draw_side_plan(&self)->Vec<MaterialSide>{
        let side=if self.double_sided{MaterialSide::Double}else{self.options.side};
        if self.transparent&&side==MaterialSide::Double&&!self.options.force_single_pass{
            vec![MaterialSide::Back,MaterialSide::Front]
        }else{vec![side]}
    }
    /// r188 WebGLShadowMap material face-side policy. Explicit shadowSide
    /// always wins; VSM keeps the ordinary side, other shadow maps invert
    /// front/back. This chooses metadata; no shadow map is rendered.
    pub fn effective_shadow_side(&self,variance_shadow_map:bool)->MaterialSide{
        if let Some(side)=self.options.shadow_side{return side;}
        let side=if self.double_sided{MaterialSide::Double}else{self.options.side};
        if variance_shadow_map{return side;}
        match side{MaterialSide::Front=>MaterialSide::Back,MaterialSide::Back=>MaterialSide::Front,MaterialSide::Double=>MaterialSide::Double}
    }
    #[doc(alias="setValues")]
    pub fn set_values(&mut self,patch:MaterialPatch)->Result<&mut Self,crate::MathError>{
        let mut next=self.clone();
        if let Some(v)=patch.name{next.name=v;}
        if let Some(v)=patch.color{next.color=v;}
        if let Some(v)=patch.roughness{next.roughness=v;}
        if let Some(v)=patch.metalness{next.metalness=v;}
        if let Some(v)=patch.emissive{next.emissive=v;}
        if let Some(v)=patch.emissive_intensity{next.emissive_intensity=v;}
        if let Some(v)=patch.opacity{next.opacity=v;}
        if let Some(v)=patch.transparent{next.transparent=v;}
        if let Some(v)=patch.double_sided{next.double_sided=v;}
        if let Some(v)=patch.vertex_colors{next.vertex_colors=v;}
        if let Some(v)=patch.clearcoat{next.clearcoat=v;}
        if let Some(v)=patch.clearcoat_roughness{next.clearcoat_roughness=v;}
        if let Some(v)=patch.normal_scale{next.normal_scale=v;}
        if let Some(v)=patch.clearcoat_normal_scale{next.clearcoat_normal_scale=v;}
        if let Some(v)=patch.ao_map_intensity{next.ao_map_intensity=v;}
        if let Some(v)=patch.normal_map_type{next.normal_map_type=v;}
        if let Some(v)=patch.light_map_intensity{next.light_map_intensity=v;}
        if let Some(v)=patch.env_map_intensity{next.env_map_intensity=v;}
        if let Some(v)=patch.env_map_rotation{next.env_map_rotation=v;}
        if let Some(v)=patch.bump_scale{next.bump_scale=v;}
        if let Some(v)=patch.displacement_scale{next.displacement_scale=v;}
        if let Some(v)=patch.displacement_bias{next.displacement_bias=v;}
        if let Some(v)=patch.flat_shading{next.flat_shading=v;}
        if let Some(v)=patch.model{next.model=v;}
        if let Some(v)=patch.options{next.options=v;}
        if let Some(v)=patch.maps{next.maps=v;}
        if let Some(v)=patch.physical{next.physical=v;}
        if next.name.len()>4096||!next.color.is_finite()||!next.emissive.is_finite()||!next.normal_scale.is_finite()||!next.clearcoat_normal_scale.is_finite()||!next.options.blend_color.is_finite()||!next.options.blend_alpha.is_finite(){return Err(crate::MathError::InvalidParameter);}
        if [next.roughness,next.metalness,next.opacity,next.clearcoat,next.clearcoat_roughness,next.options.alpha_test].iter().any(|&x|!(0.0..=1.0).contains(&x)){return Err(crate::MathError::InvalidParameter);}
        if [next.emissive_intensity,next.ao_map_intensity,next.light_map_intensity,next.env_map_intensity,next.options.wireframe_linewidth].iter().any(|x|!x.is_finite()||*x<0.0)||![next.options.polygon_offset_factor,next.options.polygon_offset_units,next.bump_scale,next.displacement_scale,next.displacement_bias].into_iter().all(f32::is_finite)||!next.env_map_rotation.angles.is_finite(){return Err(crate::MathError::NonFinite);}
        // Keep backend-specific validation separate: arbitrary shader and
        // physical parameters remain descriptions, not execution promises.
        MaterialOptions::validate_user_data(&next.options.user_data)?;
        // The revision is tied to this material, not the source options patch.
        next.options.version=self.options.version;
        if (next.options.alpha_test>0.0)!=(self.options.alpha_test>0.0){next.options.mark_needs_update()?;}
        *self=next;Ok(self)
    }
}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct Material{pub base:MeshStandardMaterial}
impl Material{pub fn new()->Self{Self::default()}}
impl Deref for Material{type Target=MeshStandardMaterial;fn deref(&self)->&MeshStandardMaterial{&self.base}}
impl DerefMut for Material{fn deref_mut(&mut self)->&mut MeshStandardMaterial{&mut self.base}}
impl From<Material> for MeshStandardMaterial{fn from(v:Material)->Self{v.base}}

macro_rules! material_class{
    ($name:ident,$model:expr)=>{
        #[derive(Clone,Debug,PartialEq)]pub struct $name{pub base:MeshStandardMaterial}
        impl Default for $name{fn default()->Self{let model=$model;let color=if matches!(&model,MaterialModel::Shadow){Color::BLACK}else{Color::WHITE};let transparent=matches!(&model,MaterialModel::Shadow|MaterialModel::Sprite{..});let force_single_pass=matches!(&model,MaterialModel::Shader(_)|MaterialModel::RawShader(_));Self{base:MeshStandardMaterial{model,color,transparent,options:MaterialOptions{force_single_pass,..Default::default()},..Default::default()}}}}
        impl $name{pub fn new(color:impl Into<Color>)->Self{let mut m=Self::default();m.base.color=color.into();m}}
        impl Deref for $name{type Target=MeshStandardMaterial;fn deref(&self)->&MeshStandardMaterial{&self.base}}
        impl DerefMut for $name{fn deref_mut(&mut self)->&mut MeshStandardMaterial{&mut self.base}}
        impl From<$name> for MeshStandardMaterial{fn from(v:$name)->Self{v.base}}
    };
}
material_class!(MeshBasicMaterial,MaterialModel::Basic);
material_class!(MeshLambertMaterial,MaterialModel::Lambert);
material_class!(MeshPhongMaterial,MaterialModel::Phong{specular:Color::hex(0x111111),shininess:30.0});
material_class!(MeshToonMaterial,MaterialModel::Toon{steps:3});
material_class!(MeshNormalMaterial,MaterialModel::Normal);
material_class!(MeshDepthMaterial,MaterialModel::Depth{packing:DepthPacking::Basic});
material_class!(MeshDistanceMaterial,MaterialModel::Distance{reference:Vector3::ZERO,near:0.0,far:1.0});
material_class!(MeshMatcapMaterial,MaterialModel::Matcap);
material_class!(LineBasicMaterial,MaterialModel::LineBasic{linewidth:1.0});
material_class!(LineDashedMaterial,MaterialModel::LineDashed{linewidth:1.0,scale:1.0,dash_size:3.0,gap_size:1.0});
material_class!(PointsMaterial,MaterialModel::Points{size:1.0,size_attenuation:true});
material_class!(SpriteMaterial,MaterialModel::Sprite{rotation:0.0,size_attenuation:true});
material_class!(ShadowMaterial,MaterialModel::Shadow);
material_class!(ShaderMaterial,MaterialModel::Shader(Box::default()));
material_class!(RawShaderMaterial,MaterialModel::RawShader(Box::default()));
impl MeshPhongMaterial{pub fn set_shininess(&mut self,shininess:f32){if let MaterialModel::Phong{shininess:s,..}=&mut self.base.model{*s=shininess;}}pub fn set_specular(&mut self,specular:Color){if let MaterialModel::Phong{specular:s,..}=&mut self.base.model{*s=specular;}}}
impl MeshToonMaterial{pub fn set_steps(&mut self,steps:u8){self.base.model=MaterialModel::Toon{steps};}}
impl ShaderMaterial{pub fn parameters_mut(&mut self)->Option<&mut ShaderParameters>{if let MaterialModel::Shader(p)=&mut self.base.model{Some(p)}else{None}}}
impl RawShaderMaterial{pub fn parameters_mut(&mut self)->Option<&mut ShaderParameters>{if let MaterialModel::RawShader(p)=&mut self.base.model{Some(p)}else{None}}}

impl ShaderMaterial {
    pub fn with_sources(vertex_shader:impl Into<String>,fragment_shader:impl Into<String>)->Self{
        let mut m=Self::default();if let Some(p)=m.parameters_mut(){p.vertex_shader=vertex_shader.into();p.fragment_shader=fragment_shader.into();}m
    }
}
impl RawShaderMaterial {
    pub fn with_sources(vertex_shader:impl Into<String>,fragment_shader:impl Into<String>)->Self{
        let mut m=Self::default();if let Some(p)=m.parameters_mut(){p.vertex_shader=vertex_shader.into();p.fragment_shader=fragment_shader.into();}m
    }
}

impl PhysicalParameters{
    /// Deprecated Three.js reflectivity view of dielectric IOR.
    pub fn reflectivity(self)->Result<f32,crate::MathError>{
        if !self.ior.is_finite()||self.ior<1.0{return Err(crate::MathError::InvalidParameter);}
        Ok((2.5*(self.ior-1.0)/(self.ior+1.0)).clamp(0.0,1.0))
    }
    pub fn set_reflectivity(&mut self,value:f32)->Result<&mut Self,crate::MathError>{
        if !(0.0..=1.0).contains(&value){return Err(crate::MathError::InvalidParameter);}
        let r=0.4*value;self.ior=(1.0+r)/(1.0-r);Ok(self)
    }
    /// Validate the conventional scalar glTF/Three.js physical ranges.
    pub fn validate(self)->Result<(),crate::MathError>{
        let unit=|v:f32|v.is_finite()&&(0.0..=1.0).contains(&v);
        let rgb=|c:Color|c.to_array().into_iter().all(unit);
        if !self.ior.is_finite()||self.ior<1.0||!self.iridescence_ior.is_finite()||self.iridescence_ior<1.0||!self.thickness.is_finite()||self.thickness<0.0||self.attenuation_distance.is_nan()||self.attenuation_distance<=0.0||!self.anisotropy_rotation.is_finite()||!self.dispersion.is_finite()||self.dispersion<0.0||!self.iridescence_thickness_range.into_iter().all(|v|v.is_finite()&&v>=0.0)||self.iridescence_thickness_range[0]>self.iridescence_thickness_range[1]||![self.transmission,self.sheen,self.sheen_roughness,self.iridescence,self.anisotropy,self.specular_intensity,self.diffuse_roughness,self.retroreflectivity].into_iter().all(unit)||!rgb(self.attenuation_color)||!rgb(self.sheen_color)||!rgb(self.specular_color){
            return Err(crate::MathError::InvalidParameter);
        }Ok(())
    }
}
