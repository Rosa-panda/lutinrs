//! Ordinary native material JSON with explicit texture UUID references.
//! Reference: pinned r188 Material.toJSON and MaterialLoader.parse texture
//! map fields. The existing scalar/userData serializer stays authoritative;
//! this adapter only adds registered opaque texture identities, not renderer,
//! shader, node graph or external resources.
use crate::{MaterialModel,MaterialTextures,MeshStandardMaterial,Texture,ThreeJsonError};
use std::{collections::{BTreeMap,HashMap},sync::Arc};

const MAX_TEXTURES:usize=4096;
const MAX_ID_BYTES:usize=4096;
const MAX_BYTES:usize=32*1024*1024;

fn checked_id(id:&str)->Result<(),ThreeJsonError>{
    if id.is_empty()||id.len()>MAX_ID_BYTES{Err(ThreeJsonError::Invalid)}else{Ok(())}
}

pub(crate) fn registered_texture_ids(
    textures:&BTreeMap<String,Arc<Texture>>,
)->Result<HashMap<usize,&str>,ThreeJsonError>{
    if textures.len()>MAX_TEXTURES{return Err(ThreeJsonError::TooLarge);}
    let mut identities=HashMap::<usize,&str>::with_capacity(textures.len());
    for (id,texture) in textures{
        checked_id(id)?;
        let key=Arc::as_ptr(texture)as usize;
        if identities.insert(key,id.as_str()).is_some(){
            return Err(ThreeJsonError::UnsupportedFeature("ambiguous native texture UUID identity"));
        }
    }
    Ok(identities)
}

impl MeshStandardMaterial{
    /// Output an ordinary standalone material record with native map slots
    /// represented by the explicit caller-provided texture UUID table.
    /// Arc identity, not pixel equality, selects the reference. Unknown maps
    /// and two IDs for the same Arc reject rather than silently choose one.
    /// Referenced texture/source records must be serialized separately.
    pub fn to_three_json_record_with_textures(
        &self,uuid:&str,textures:&BTreeMap<String,Arc<Texture>>,
    )->Result<String,ThreeJsonError>{
        let identities=registered_texture_ids(textures)?;
        self.to_three_json_record_with_texture_ids(uuid,&identities)
    }

    pub(crate) fn to_three_json_record_with_texture_ids(
        &self,uuid:&str,identities:&HashMap<usize,&str>,
    )->Result<String,ThreeJsonError>{
        checked_id(uuid)?;
        if matches!(&self.model,MaterialModel::Shader(_)|MaterialModel::RawShader(_)){
            return Err(ThreeJsonError::UnsupportedFeature("shader material texture record"));
        }
        let slots=[
            ("map",&self.maps.map),("alphaMap",&self.maps.alpha_map),
            ("lightMap",&self.maps.light_map),("aoMap",&self.maps.ao_map),
            ("emissiveMap",&self.maps.emissive_map),("bumpMap",&self.maps.bump_map),
            ("normalMap",&self.maps.normal_map),("displacementMap",&self.maps.displacement_map),
            ("specularMap",&self.maps.specular_map),("roughnessMap",&self.maps.roughness_map),
            ("metalnessMap",&self.maps.metalness_map),("envMap",&self.maps.env_map),
            ("gradientMap",&self.maps.gradient_map),("matcap",&self.maps.matcap),
            ("clearcoatMap",&self.maps.clearcoat_map),("clearcoatRoughnessMap",&self.maps.clearcoat_roughness_map),
            ("clearcoatNormalMap",&self.maps.clearcoat_normal_map),("transmissionMap",&self.maps.transmission_map),
            ("thicknessMap",&self.maps.thickness_map),("sheenColorMap",&self.maps.sheen_color_map),
            ("sheenRoughnessMap",&self.maps.sheen_roughness_map),("diffuseRoughnessMap",&self.maps.diffuse_roughness_map),
            ("iridescenceMap",&self.maps.iridescence_map),("iridescenceThicknessMap",&self.maps.iridescence_thickness_map),
            ("anisotropyMap",&self.maps.anisotropy_map),("specularIntensityMap",&self.maps.specular_intensity_map),
            ("specularColorMap",&self.maps.specular_color_map),
        ];
        // The existing serializer validates ordinary material options,
        // physical values and recursive userData. Clear maps only on a
        // temporary value so that its previous refusal does not lose scalar
        // state; the original material remains unchanged.
        let mut plain=self.clone();plain.maps=MaterialTextures::default();
        let mut out=plain.to_three_json_record(uuid)?;
        if !out.ends_with('}'){return Err(ThreeJsonError::Invalid);}
        out.pop();
        for (name,map) in slots{
            if let Some(texture)=map{
                let key=Arc::as_ptr(texture)as usize;
                let id=identities.get(&key).ok_or(ThreeJsonError::UnsupportedFeature("material texture not registered"))?;
                let name=crate::three_json::quote(name);let id=crate::three_json::quote(id);
                let added=name.len().checked_add(id.len()).and_then(|n|n.checked_add(2)).ok_or(ThreeJsonError::TooLarge)?;
                if out.len().checked_add(added).and_then(|n|n.checked_add(1)).is_none_or(|n|n>MAX_BYTES){
                    return Err(ThreeJsonError::TooLarge);
                }
                out.push(',');out.push_str(&name);out.push(':');out.push_str(&id);
            }
        }
        out.push('}');
        if out.len()>MAX_BYTES{return Err(ThreeJsonError::TooLarge);}
        Ok(out)
    }
}
