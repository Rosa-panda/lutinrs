//! Local material-library authoring and explicit resource binding for OBJ.
//! Pinned Three.js r188 MTLLoader.js conventions; no implicit file/URL load.
use crate::{Color,ColorManagement,ColorSpace,Loader,LoaderError,MaterialModel,MeshStandardMaterial,ObjDocument,ObjMixedDocument,Texture,TextureError,Vector2,Vector3,Wrapping};
use std::{collections::BTreeMap,fmt,sync::Arc};
const MAX_BYTES:usize=16*1024*1024;
const MAX_MATERIALS:usize=4096;
const MAX_NAME:usize=4096;
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum MtlError{Invalid{line:usize},Unsupported{line:usize},TooLarge,MissingMaterial(String),MissingTexture(String),Texture(TextureError),Geometry(LoaderError)}
impl fmt::Display for MtlError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"MTL error: {self:?}")}}
impl std::error::Error for MtlError{}
impl From<TextureError> for MtlError{fn from(v:TextureError)->Self{Self::Texture(v)}}
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub enum MtlMapKind{Diffuse,Specular,Emissive,Normal,Bump,Displacement,Alpha}
/// Opaque caller resource key and map transform. No URL or path resolution.
#[derive(Clone,Debug,PartialEq)]
pub struct MtlMap{pub key:String,pub scale:Vector3,pub offset:Vector3,pub clamp:bool,pub bump_scale:Option<f32>,pub displacement:Option<[f32;2]>}
#[derive(Clone,Debug,PartialEq)]
pub struct MtlMaterial{
    pub name:String,pub diffuse:Color,pub specular:Color,pub emissive:Color,
    pub ambient:Option<Color>,pub shininess:f32,pub opacity:f32,pub optical_density:Option<f32>,pub illumination:Option<u32>,
    pub maps:BTreeMap<MtlMapKind,MtlMap>,
}
impl MtlMaterial{
    fn new(name:String)->Self{
        Self{name,diffuse:Color::WHITE,specular:Color::hex(0x111111),emissive:Color::BLACK,
            ambient:None,shininess:30.0,opacity:1.0,optical_density:None,illumination:None,maps:BTreeMap::new()}
    }
    /// Native Phong material, matching the pinned loader's material model.
    /// Ambient/illumination/optical density metadata does not imply a separate
    /// legacy illumination solver. The caller must supply all referenced textures.
    pub fn build(&self,textures:&BTreeMap<String,Arc<Texture>>)->Result<MeshStandardMaterial,MtlError>{
        let mut m=MeshStandardMaterial{name:self.name.clone(),color:self.diffuse,emissive:self.emissive,
            opacity:self.opacity,transparent:self.opacity<1.0,model:MaterialModel::Phong{specular:self.specular,shininess:self.shininess},..Default::default()};
        if !m.color.is_finite()||!m.emissive.is_finite()||!self.specular.is_finite()||!m.opacity.is_finite()||!(0.0..=1.0).contains(&m.opacity)||!self.shininess.is_finite()||self.shininess<0.0{return Err(MtlError::Invalid{line:0});}
        for (kind,map) in &self.maps{
            if !map.scale.is_finite()||!map.offset.is_finite(){return Err(MtlError::Invalid{line:0});}
            if map.scale.z!=1.0||map.offset.z!=0.0{return Err(MtlError::Unsupported{line:0});}
            let mut t=textures.get(&map.key).ok_or_else(||MtlError::MissingTexture(map.key.clone()))?.as_ref().clone();
            let [_,_,depth]=t.source.get_size()?;
            if depth!=1{return Err(MtlError::Unsupported{line:0});}
            t.repeat=Vector2::new(map.scale.x,map.scale.y);t.offset=Vector2::new(map.offset.x,map.offset.y);
            t.center=Vector2::new(0.0,0.0);t.rotation=0.0;t.matrix_auto_update=true;t.update_matrix()?;
            let wrap=if map.clamp{Wrapping::ClampToEdge}else{Wrapping::Repeat};t.wrap_s=wrap;t.wrap_t=wrap;
            t.color_space=if matches!(kind,MtlMapKind::Diffuse|MtlMapKind::Emissive){ColorSpace::Srgb}else{ColorSpace::NoColorSpace};
            let slot=match kind{
                MtlMapKind::Diffuse=>&mut m.maps.map,MtlMapKind::Specular=>&mut m.maps.specular_map,
                MtlMapKind::Emissive=>&mut m.maps.emissive_map,MtlMapKind::Normal=>&mut m.maps.normal_map,
                MtlMapKind::Bump=>{if let Some(v)=map.bump_scale{if !v.is_finite(){return Err(MtlError::Invalid{line:0});}m.bump_scale=v;}&mut m.maps.bump_map}
                MtlMapKind::Displacement=>{if let Some([bias,scale])=map.displacement{if !bias.is_finite()||!scale.is_finite(){return Err(MtlError::Invalid{line:0});}m.displacement_bias=bias;m.displacement_scale=scale;}&mut m.maps.displacement_map}
                MtlMapKind::Alpha=>{m.transparent=true;&mut m.maps.alpha_map}
            };
            *slot=Some(Arc::new(t));
        }Ok(m)
    }
}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct MtlDocument{pub materials:BTreeMap<String,MtlMaterial>,pub order:Vec<String>}
impl MtlDocument{
    pub fn build_material(&self,name:&str,textures:&BTreeMap<String,Arc<Texture>>)->Result<MeshStandardMaterial,MtlError>{
        self.materials.get(name).ok_or_else(||MtlError::MissingMaterial(name.to_owned()))?.build(textures)
    }
    /// Resolve material slots in the order of the native OBJ document. The
    /// unnamed slot gets the documented default Phong material; unresolved
    /// named slots error instead of silently substituting an arbitrary material.
    pub fn materials_for_obj(&self,obj:&ObjDocument,textures:&BTreeMap<String,Arc<Texture>>)->Result<Vec<MeshStandardMaterial>,MtlError>{
        if obj.material_names.len()>MAX_MATERIALS{return Err(MtlError::TooLarge);}
        obj.material_names.iter().map(|name|{let mut m=match name{Some(name)=>self.build_material(name,textures),None=>MtlMaterial::new(String::new()).build(textures)}?;m.vertex_colors=!obj.geometry.colors.is_empty();Ok(m)}).collect()
    }
    /// Bind an ordinary mixed OBJ's original material slots. Primitive-
    /// specific line/point adaptation occurs in the mixed document builder.
    pub fn materials_for_mixed_obj(&self,obj:&ObjMixedDocument,textures:&BTreeMap<String,Arc<Texture>>)->Result<Vec<MeshStandardMaterial>,MtlError>{
        if obj.material_names.len()>MAX_MATERIALS{return Err(MtlError::TooLarge);}
        obj.material_names.iter().map(|name|match name{
            Some(name)=>self.build_material(name,textures),
            None=>MtlMaterial::new(String::new()).build(textures),
        }).collect()
    }
    /// Build faces, line segments and points together in authored record order.
    /// Caller-supplied local MTL and texture data only; no resource I/O.
    pub fn into_mixed_obj_group(&self,obj:ObjMixedDocument,textures:&BTreeMap<String,Arc<Texture>>)->Result<crate::Group,MtlError>{
        let materials=self.materials_for_mixed_obj(&obj,textures)?;
        obj.into_named_group(&materials).map_err(MtlError::Geometry)
    }
    /// Complete local OBJ/MTL composition. This is an explicit owned group,
    /// retaining authored object/part names and material slots.
    pub fn into_obj_group(&self,obj:ObjDocument,textures:&BTreeMap<String,Arc<Texture>>)->Result<crate::Group,MtlError>{
        let materials=self.materials_for_obj(&obj,textures)?;
        obj.into_named_group(&materials).map_err(MtlError::Geometry)
    }
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct MtlOptions{pub normalize_rgb_255:bool,pub ignore_zero_rgb:bool,pub invert_tr:bool}
#[derive(Clone,Copy,Debug,Default)]
pub struct MTLLoader{pub options:MtlOptions}
fn finite(s:&str,line:usize)->Result<f32,MtlError>{let n=s.parse::<f32>().map_err(|_|MtlError::Invalid{line})?;if !n.is_finite(){return Err(MtlError::Invalid{line});}Ok(n)}
fn color(s:&str,line:usize,options:MtlOptions)->Result<Option<Color>,MtlError>{
    let mut t=s.split_whitespace();let mut v=[0.0;3];for x in &mut v{*x=finite(t.next().ok_or(MtlError::Invalid{line})?,line)?;}
    if t.next().is_some(){return Err(MtlError::Invalid{line});}
    if options.ignore_zero_rgb&&v==[0.0;3]{return Ok(None);}
    if options.normalize_rgb_255{v=v.map(|x|x/255.0);}
    let c=ColorManagement::convert(Color::linear(v[0],v[1],v[2]),ColorSpace::Srgb,ColorSpace::LinearSrgb);
    if !c.is_finite(){return Err(MtlError::Invalid{line});}Ok(Some(c))
}
fn map(s:&str,line:usize,kind:MtlMapKind)->Result<MtlMap,MtlError>{
    let mut tokens=s.split_whitespace().peekable();let mut out=MtlMap{key:String::new(),scale:Vector3::new(1.0,1.0,1.0),offset:Vector3::new(0.0,0.0,0.0),clamp:false,bump_scale:None,displacement:None};
    let mut seen=std::collections::BTreeSet::new();
    while tokens.peek().is_some_and(|v|v.starts_with('-')){
        let option=tokens.next().ok_or(MtlError::Invalid{line})?;if !seen.insert(option){return Err(MtlError::Invalid{line});}
        match option{
            "-s"|"-o"=>{
                let mut v=if option=="-s"{[1.0;3]}else{[0.0;3]};
                // As in the r188 transform contract use exactly three values.
                for x in &mut v{*x=finite(tokens.next().ok_or(MtlError::Invalid{line})?,line)?;}
                let v=Vector3::new(v[0],v[1],v[2]);if option=="-s"{out.scale=v;}else{out.offset=v;}
            }
            "-bm" if kind==MtlMapKind::Bump=>{out.bump_scale=Some(finite(tokens.next().ok_or(MtlError::Invalid{line})?,line)?);}
            "-mm" if kind==MtlMapKind::Displacement=>{let a=finite(tokens.next().ok_or(MtlError::Invalid{line})?,line)?;let b=finite(tokens.next().ok_or(MtlError::Invalid{line})?,line)?;out.displacement=Some([a,b]);}
            "-clamp"=>{out.clamp=match tokens.next(){Some("on")=>true,Some("off")=>false,_=>return Err(MtlError::Invalid{line})};}
            _=>return Err(MtlError::Unsupported{line}),
        }
    }
    out.key=tokens.collect::<Vec<_>>().join(" ");
    if out.key.is_empty()||out.key.len()>MAX_NAME{return Err(MtlError::Invalid{line});}
    Ok(out)
}
impl MTLLoader{
    pub fn new()->Self{Self::default()}
    pub fn set_material_options(&mut self,options:MtlOptions)->&mut Self{self.options=options;self}
    pub fn parse(&self,bytes:&[u8])->Result<MtlDocument,MtlError>{
        if bytes.len()>MAX_BYTES{return Err(MtlError::TooLarge);}
        let mut doc=MtlDocument::default();let mut current=None::<String>;
        let text=std::str::from_utf8(bytes).map_err(|_|MtlError::Invalid{line:0})?;
        for (i,line) in text.lines().enumerate(){
            let number=i+1;let line=line.split('#').next().unwrap_or("").trim();if line.is_empty(){continue;}
            let mut fields=line.splitn(2,char::is_whitespace);let key=fields.next().unwrap_or("").to_ascii_lowercase();let rest=fields.next().unwrap_or("").trim();
            if key=="newmtl"{
                if doc.materials.len()>=MAX_MATERIALS{return Err(MtlError::TooLarge);}
                if rest.is_empty()||rest.len()>MAX_NAME||doc.materials.contains_key(rest){return Err(MtlError::Invalid{line:number});}
                let name=rest.to_owned();doc.order.push(name.clone());doc.materials.insert(name.clone(),MtlMaterial::new(name.clone()));current=Some(name);continue;
            }
            let target=doc.materials.get_mut(current.as_ref().ok_or(MtlError::Invalid{line:number})?).ok_or(MtlError::Invalid{line:number})?;
            match key.as_str(){
                "kd"|"ka"|"ks"|"ke"=>{if let Some(c)=color(rest,number,self.options)?{match key.as_str(){"kd"=>target.diffuse=c,"ka"=>target.ambient=Some(c),"ks"=>target.specular=c,_=>target.emissive=c}}}
                "ns"=>{let v=finite(rest,number)?;if v<0.0{return Err(MtlError::Invalid{line:number});}target.shininess=v;}
                "d"|"tr"=>{let mut v=finite(rest,number)?;if !(0.0..=1.0).contains(&v){return Err(MtlError::Invalid{line:number});}if key=="tr"&&!self.options.invert_tr{v=1.0-v;}target.opacity=v;}
                "ni"=>{let v=finite(rest,number)?;if v<=0.0{return Err(MtlError::Invalid{line:number});}target.optical_density=Some(v);}
                "illum"=>{target.illumination=Some(rest.parse().map_err(|_|MtlError::Invalid{line:number})?);}
                "map_kd"|"map_ks"|"map_ke"|"norm"|"map_bump"|"bump"|"disp"|"map_d"=>{
                    let kind=match key.as_str(){"map_kd"=>MtlMapKind::Diffuse,"map_ks"=>MtlMapKind::Specular,"map_ke"=>MtlMapKind::Emissive,"norm"=>MtlMapKind::Normal,"map_bump"|"bump"=>MtlMapKind::Bump,"disp"=>MtlMapKind::Displacement,_=>MtlMapKind::Alpha};
                    let m=map(rest,number,kind)?;target.maps.entry(kind).or_insert(m);
                }
                _=>return Err(MtlError::Unsupported{line:number}),
            }
        }
        if doc.order.is_empty(){return Err(MtlError::Invalid{line:0});}Ok(doc)
    }
}
impl Loader for MTLLoader{
    type Output=MtlDocument;
    fn parse(&self,bytes:&[u8])->Result<Self::Output,LoaderError>{MTLLoader::parse(self,bytes).map_err(|e|match e{MtlError::TooLarge=>LoaderError::Limit,MtlError::Unsupported{line}=>LoaderError::Unsupported{line},MtlError::Invalid{line}=>LoaderError::Malformed{line},_=>LoaderError::Malformed{line:0}})}
}

/// Native counterpart of r188 MTLLoader.MaterialCreator, with explicitly
/// owned authoring records and caller-provided texture resources. Creation
/// is lazy, stable by name, and returns shared immutable materials. No file
/// lookup, URL resolution, hidden global cache, or renderer work.
#[derive(Clone, Debug)]
pub struct MaterialCreator {
    document: MtlDocument,
    textures: BTreeMap<String, Arc<Texture>>,
    indices: BTreeMap<String, usize>,
    cache: BTreeMap<String, Arc<MeshStandardMaterial>>,
}
impl MaterialCreator {
    pub fn new(
        document: MtlDocument,
        textures: BTreeMap<String, Arc<Texture>>,
    ) -> Result<Self, MtlError> {
        if document.materials.len() > MAX_MATERIALS || textures.len() > MAX_MATERIALS {
            return Err(MtlError::TooLarge);
        }
        if document.order.len() != document.materials.len() {
            return Err(MtlError::Invalid { line: 0 });
        }
        let mut indices = BTreeMap::new();
        for (index, name) in document.order.iter().enumerate() {
            if name.is_empty() || name.len() > MAX_NAME
                || !document.materials.contains_key(name)
                || indices.insert(name.clone(), index).is_some()
            {
                return Err(MtlError::Invalid { line: 0 });
            }
        }
        if textures.keys().any(|name| name.is_empty() || name.len() > MAX_NAME) {
            return Err(MtlError::Invalid { line: 0 });
        }
        Ok(Self { document, textures, indices, cache: BTreeMap::new() })
    }

    pub fn document(&self) -> &MtlDocument {
        &self.document
    }

    /// Return the same Arc for repeated queries until cache clearing.
    pub fn create(&mut self, name: &str) -> Result<Arc<MeshStandardMaterial>, MtlError> {
        if let Some(material) = self.cache.get(name) {
            return Ok(Arc::clone(material));
        }
        let material = Arc::new(self.document.build_material(name, &self.textures)?);
        self.cache.insert(name.to_owned(), Arc::clone(&material));
        Ok(material)
    }

    /// Build all named materials. Failed builds do not replace the existing
    /// cache; the temporary map is bounded by the validated document.
    pub fn preload(&mut self) -> Result<&mut Self, MtlError> {
        let mut next = self.cache.clone();
        for name in &self.document.order {
            if !next.contains_key(name) {
                let material = Arc::new(self.document.build_material(name, &self.textures)?);
                next.insert(name.clone(), material);
            }
        }
        self.cache = next;
        Ok(self)
    }

    pub fn get_index(&self, name: &str) -> Option<usize> {
        self.indices.get(name).copied()
    }

    /// Material array in authored newmtl order, not map key order.
    pub fn get_as_array(&mut self) -> Result<Vec<Arc<MeshStandardMaterial>>, MtlError> {
        self.preload()?;
        self.document.order.iter().map(|name| {
            self.cache.get(name).cloned()
                .ok_or_else(|| MtlError::MissingMaterial(name.clone()))
        }).collect()
    }

    /// Return the already-parsed map transform and opaque resource name.
    pub fn get_texture_params(&self, name: &str, kind: MtlMapKind) -> Option<&MtlMap> {
        self.document.materials.get(name)?.maps.get(&kind)
    }

    pub fn clear_cache(&mut self) -> &mut Self {
        self.cache.clear();
        self
    }
}

impl MTLLoader {
    pub fn parse_creator(
        &self,
        bytes: &[u8],
        textures: BTreeMap<String, Arc<Texture>>,
    ) -> Result<MaterialCreator, MtlError> {
        MaterialCreator::new(self.parse(bytes)?, textures)
    }
}
