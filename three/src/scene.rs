use crate::{BufferGeometry, Color, Euler, GeometryError, Layers, MaterialModel, MaterialOptions, MaterialTextures, MathError, Matrix4, PhysicalParameters, Quaternion, Vector3};
use std::ops::{Deref, DerefMut};

/// Transform and authored name common to all scene nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Object3D {
    pub name: String,
    pub position: Vector3,
    pub rotation: Euler,
    pub scale: Vector3,
    pub pivot: Option<Vector3>,
    pub visible: bool,
    pub layers: Layers,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub render_order: i32,
    pub matrix_auto_update: bool,
    pub matrix: Matrix4,
    pub up: Vector3,
    pub user_data: std::collections::BTreeMap<String, String>,
}
impl Default for Object3D {
    fn default() -> Self {
        Self {
            name: String::new(),
            position: Vector3::ZERO,
            rotation: Euler::default(),
            scale: Vector3::ONE,
            pivot: None,
            visible: true,
            layers: Layers::default(),
            cast_shadow: false,
            receive_shadow: false,
            render_order: 0,
            matrix_auto_update: true,
            matrix: Matrix4::new(),
            up: Vector3::Y,
            user_data: std::collections::BTreeMap::new(),
        }
    }
}
impl Object3D {
    pub fn new() -> Self {
        Self::default()
    }
    /// Set an optional local-space pivot for TRS rotations/scales. Manual
    /// matrix mode retains the authoritative matrix independently of pivot.
    pub fn set_pivot(&mut self,pivot:Option<Vector3>)->Result<&mut Self,MathError>{
        if pivot.is_some_and(|p|!p.is_finite()){return Err(MathError::NonFinite);}
        self.pivot=pivot;Ok(self)
    }
    pub(crate) fn composed_matrix(&self)->Matrix4{
        let mut matrix=Matrix4::from_trs(self.position,Quaternion::from_euler(self.rotation),self.scale);
        if let Some(p)=self.pivot{
            let e=&mut matrix.elements;
            let dx=p.x-e[0]*p.x-e[4]*p.y-e[8]*p.z;
            let dy=p.y-e[1]*p.x-e[5]*p.y-e[9]*p.z;
            let dz=p.z-e[2]*p.x-e[6]*p.y-e[10]*p.z;
            e[12]+=dx;e[13]+=dy;e[14]+=dz;
        }
        matrix
    }
    pub(crate) fn authored_position_from_matrix(&self,matrix:Matrix4,translation:Vector3)->Result<Vector3,MathError>{
        let p=if let Some(pivot)=self.pivot{matrix.transform_point(pivot)?-pivot}else{translation};
        if !p.is_finite(){return Err(MathError::NonFinite);}Ok(p)
    }
    /// Actual origin after an authored pivot has been applied.
    pub fn effective_position(&self)->Result<Vector3,MathError>{self.local_matrix()?.transform_point(Vector3::ZERO)}
    #[doc(alias="updateMatrix")]
    pub fn update_matrix(&mut self) {
        self.matrix=self.composed_matrix();
    }
    pub fn local_matrix(&self) -> Result<Matrix4,MathError> {
        let matrix=if self.matrix_auto_update { self.composed_matrix() } else { self.matrix };
        if matrix.elements.iter().all(|v|v.is_finite()) { Ok(matrix) } else { Err(MathError::NonFinite) }
    }
    pub fn apply_matrix4(&mut self,matrix:Matrix4)->Result<(),MathError> {
        let result=matrix.multiplied(self.local_matrix()?);
        let (p,q,s)=result.decompose()?;
        let p=self.authored_position_from_matrix(result,p)?;
        self.position=p;self.rotation=Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);self.scale=s;self.matrix=result;Ok(())
    }
}

impl Object3D{
    pub fn quaternion(&self)->Quaternion{Quaternion::from_euler(self.rotation)}
    #[doc(alias="applyQuaternion")]
    pub fn apply_quaternion(&mut self,q:Quaternion)->Result<&mut Self,MathError>{
        let next=q.multiplied(self.quaternion());self.set_rotation_from_quaternion(next)
    }
    #[doc(alias="setRotationFromEuler")]
    pub fn set_rotation_from_euler(&mut self,euler:Euler)->Result<&mut Self,MathError>{
        if !self.matrix_auto_update{return Err(MathError::UnsupportedFeature("manual matrix rotation"));}
        if !euler.is_finite(){return Err(MathError::NonFinite);}self.rotation=euler;Ok(self)
    }
    pub fn set_rotation_from_ordered_euler(&mut self,euler:crate::OrderedEuler)->Result<&mut Self,MathError>{
        self.set_rotation_from_quaternion(euler.quaternion()?)
    }
    #[doc(alias="setRotationFromMatrix")]
    pub fn set_rotation_from_matrix(&mut self,matrix:Matrix4)->Result<&mut Self,MathError>{
        let (_,q,_)=matrix.decompose()?;self.set_rotation_from_quaternion(q)
    }
    /// Parentless object world axis. For a nested object use Scene's
    /// rotate_on_world_axis_at, which accounts for the actual affine parent.
    #[doc(alias="rotateOnWorldAxis")]
    pub fn rotate_on_world_axis(&mut self,axis:Vector3,angle:f32)->Result<&mut Self,MathError>{
        self.rotate_on_parent_axis(axis,angle)
    }
    pub fn set_rotation_from_quaternion(&mut self,q:Quaternion)->Result<&mut Self,MathError>{
        if !self.matrix_auto_update{return Err(MathError::UnsupportedFeature("manual matrix rotation"));}
        if !q.to_array().into_iter().all(f32::is_finite)||q.dot(q)<=0.0{return Err(MathError::InvalidParameter);}
        self.rotation=Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);Ok(self)
    }
    pub fn set_rotation_from_axis_angle(&mut self,axis:Vector3,angle:f32)->Result<&mut Self,MathError>{self.set_rotation_from_quaternion(Quaternion::from_axis_angle(axis,angle)?)}
    pub fn rotate_on_axis(&mut self,axis:Vector3,angle:f32)->Result<&mut Self,MathError>{let q=self.quaternion().multiplied(Quaternion::from_axis_angle(axis,angle)?);self.set_rotation_from_quaternion(q)}
    /// Uses the parent's coordinate axes; Scene world paths are needed when
    /// a rotated parent changes the true world frame.
    pub fn rotate_on_parent_axis(&mut self,axis:Vector3,angle:f32)->Result<&mut Self,MathError>{let q=Quaternion::from_axis_angle(axis,angle)?.multiplied(self.quaternion());self.set_rotation_from_quaternion(q)}
    pub fn rotate_x(&mut self,a:f32)->Result<&mut Self,MathError>{self.rotate_on_axis(Vector3::X,a)}
    pub fn rotate_y(&mut self,a:f32)->Result<&mut Self,MathError>{self.rotate_on_axis(Vector3::Y,a)}
    pub fn rotate_z(&mut self,a:f32)->Result<&mut Self,MathError>{self.rotate_on_axis(Vector3::Z,a)}
    pub fn translate_on_axis(&mut self,axis:Vector3,distance:f32)->Result<&mut Self,MathError>{
        if !self.matrix_auto_update{return Err(MathError::UnsupportedFeature("manual matrix translation"));}
        let axis=axis.normalized();if axis==Vector3::ZERO||!distance.is_finite(){return Err(MathError::InvalidParameter);}
        let position=self.position+self.quaternion().rotate(axis)*distance;
        if !position.is_finite(){return Err(MathError::InvalidParameter);}self.position=position;Ok(self)
    }
    pub fn translate_x(&mut self,d:f32)->Result<&mut Self,MathError>{self.translate_on_axis(Vector3::X,d)}
    pub fn translate_y(&mut self,d:f32)->Result<&mut Self,MathError>{self.translate_on_axis(Vector3::Y,d)}
    pub fn translate_z(&mut self,d:f32)->Result<&mut Self,MathError>{self.translate_on_axis(Vector3::Z,d)}
    /// Ordinary object +Z look direction in the parent's frame.
    pub fn look_at(&mut self,target:Vector3)->Result<&mut Self,MathError>{
        let z=(target-self.effective_position()?).normalized();let x=self.up.cross(z).normalized();let y=z.cross(x);
        if z==Vector3::ZERO||x==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        let q=Quaternion::from_rotation_matrix(crate::Matrix3::from_array([x.x,x.y,x.z,y.x,y.y,y.z,z.x,z.y,z.z]))?;
        self.set_rotation_from_quaternion(q)
    }
}
/// Metallic-roughness material data. The name is retained verbatim on GLB export.
/// Colors are linear; `opacity` is encoded as BLEND only when transparent is true.
/// Metallic-roughness material plus clearcoat. Uses the same underlying
/// scene material storage so GPU and GLB consumers have one data model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshPhysicalMaterial {
    pub base: MeshStandardMaterial,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
}
impl From<MeshPhysicalMaterial> for MeshStandardMaterial {
    fn from(value: MeshPhysicalMaterial) -> Self {
        Self {
            clearcoat: value.clearcoat,
            clearcoat_roughness: value.clearcoat_roughness,
            model: MaterialModel::Physical,
            ..value.base
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct MeshStandardMaterial {
    pub name: String,
    pub color: Color,
    pub roughness: f32,
    pub metalness: f32,
    pub emissive: Color,
    pub emissive_intensity: f32,
    pub opacity: f32,
    pub transparent: bool,
    pub double_sided: bool,
    pub vertex_colors: bool,
    /// Optional clearcoat layer; the physical-material wrapper sets these.
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub normal_scale:crate::Vector2,
    pub clearcoat_normal_scale:crate::Vector2,
    pub ao_map_intensity:f32,
    pub normal_map_type:crate::NormalMapType,
    pub light_map_intensity:f32,pub env_map_intensity:f32,pub env_map_rotation:crate::OrderedEuler,
    pub bump_scale:f32,pub displacement_scale:f32,pub displacement_bias:f32,
    /// Use geometric face normals instead of interpolated vertex normals.
    pub flat_shading: bool,
    pub model: MaterialModel,
    pub options: MaterialOptions,
    pub maps: MaterialTextures,
    pub physical: PhysicalParameters,
}
impl Default for MeshStandardMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            color: Color::WHITE,
            roughness: 1.0,
            metalness: 0.0,
            emissive: Color::BLACK,
            emissive_intensity: 1.0,
            opacity: 1.0,
            transparent: false,
            double_sided: false,
            vertex_colors: false,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            normal_scale:crate::Vector2::new(1.0,1.0),clearcoat_normal_scale:crate::Vector2::new(1.0,1.0),ao_map_intensity:1.0,
            normal_map_type:crate::NormalMapType::TangentSpace,light_map_intensity:1.0,env_map_intensity:1.0,env_map_rotation:crate::OrderedEuler::default(),
            bump_scale:1.0,displacement_scale:1.0,displacement_bias:0.0,
            flat_shading: false,
            model: MaterialModel::Standard,
            options: MaterialOptions::default(),
            maps: MaterialTextures::default(),
            physical: PhysicalParameters::default(),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub object: Object3D,
    pub geometry: BufferGeometry,
    pub material: MeshStandardMaterial,
}
impl Mesh {
    #[doc(alias = "getVertexPosition")]
    pub fn get_vertex_position(&self,index:usize)->Result<Vector3,GeometryError>{
        let p=self.geometry.positions.get(index).copied().ok_or(GeometryError::IndexOutOfRange)?;
        if !p.is_finite(){return Err(GeometryError::NonFinite);}Ok(p)
    }
    #[doc(alias = "getVertexAttribute")]
    pub fn get_vertex_attribute(&self,name:&str,index:usize)->Result<Vec<f32>,GeometryError>{
        let missing=GeometryError::IndexOutOfRange;
        let values=match name{
            "position"=>self.get_vertex_position(index)?.to_array().to_vec(),
            "normal"=>self.geometry.normals.get(index).ok_or(missing)?.to_array().to_vec(),
            "uv"=>{let uv=self.geometry.uvs.get(index).ok_or(missing)?;vec![uv.x,uv.y]},
            "color"=>self.geometry.colors.get(index).ok_or(missing)?.to_array().to_vec(),
            _=>return Err(GeometryError::InvalidParameter),
        };
        if values.iter().any(|v|!v.is_finite()){return Err(GeometryError::NonFinite);}Ok(values)
    }
    pub fn new(
        geometry: impl Into<BufferGeometry>,
        material: impl Into<MeshStandardMaterial>,
    ) -> Self {
        Self {
            object: Object3D::new(),
            geometry: geometry.into(),
            material: material.into(),
        }
    }
}
impl Deref for Mesh {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}
impl DerefMut for Mesh {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

/// A single shared geometry and material with owned local instance transforms.
/// Exports as ordinary glTF nodes sharing one mesh (no extension required).
#[derive(Clone, Debug, PartialEq)]
pub struct InstancedMesh {
    pub object: Object3D,
    pub geometry: BufferGeometry,
    pub material: MeshStandardMaterial,
    pub instances: Vec<Object3D>,
    /// Sparse linear RGB instance factors; absent entries are white.
    pub instance_colors: std::collections::BTreeMap<usize, Color>,
}
impl InstancedMesh {
    pub fn new(
        geometry: impl Into<BufferGeometry>,
        material: impl Into<MeshStandardMaterial>,
        count: usize,
    ) -> Self {
        Self::try_new(geometry, material, count).expect("valid instanced mesh")
    }
    pub fn try_new(
        geometry: impl Into<BufferGeometry>,
        material: impl Into<MeshStandardMaterial>,
        count: usize,
    ) -> Result<Self, GeometryError> {
        if count > 100_000 {
            return Err(GeometryError::TooManyVertices);
        }
        let geometry = geometry.into();
        geometry.validate()?;
        Ok(Self {
            object: Object3D::new(),
            geometry,
            material: material.into(),
            instances: vec![Object3D::new(); count],
            instance_colors: std::collections::BTreeMap::new(),
        })
    }
    /// Number of authored instance matrices.
    pub fn count(&self) -> usize { self.instances.len() }
    /// Resize within the existing bounded CPU instance contract.
    pub fn set_count(&mut self, count: usize) -> Result<(), GeometryError> {
        if count > 100_000 { return Err(GeometryError::TooManyVertices); }
        self.instances.resize(count, Object3D::new());
        self.instance_colors.retain(|index, _| *index < count);
        Ok(())
    }
    pub fn get_matrix_at(&self, index: usize) -> Result<Matrix4, MathError> {
        self.instances.get(index).ok_or(MathError::InvalidParameter)?.local_matrix()
    }
    /// Preserve the exact authored affine matrix, including shear.
    pub fn set_matrix_at(&mut self, index: usize, matrix: Matrix4) -> Result<(), MathError> {
        if !matrix.elements.iter().all(|v| v.is_finite()) { return Err(MathError::NonFinite); }
        let a = matrix.elements;
        if a[3] != 0.0 || a[7] != 0.0 || a[11] != 0.0 || a[15] != 1.0 {
            return Err(MathError::InvalidParameter);
        }
        let object = self.instances.get_mut(index).ok_or(MathError::InvalidParameter)?;
        object.matrix = matrix;
        object.matrix_auto_update = false;
        Ok(())
    }
    pub fn get_color_at(&self, index: usize) -> Result<Color, GeometryError> {
        if index >= self.instances.len() { return Err(GeometryError::IndexOutOfRange); }
        let color = self.instance_colors.get(&index).copied().unwrap_or(Color::WHITE);
        if !color.is_finite() { return Err(GeometryError::NonFinite); }
        Ok(color)
    }
    pub fn set_color_at(&mut self, index: usize, color: impl Into<Color>) -> Result<(), GeometryError> {
        if index >= self.instances.len() { return Err(GeometryError::IndexOutOfRange); }
        let color = color.into();
        if !color.is_finite() { return Err(GeometryError::NonFinite); }
        if color == Color::WHITE { self.instance_colors.remove(&index); }
        else { self.instance_colors.insert(index, color); }
        Ok(())
    }
    /// Local instance bounds, independent of the containing object's transform.
    pub fn compute_bounding_box(&self) -> Result<Option<crate::Box3>, MathError> {
        let Some(bounds) = self.geometry.compute_bounding_box() else { return Ok(None); };
        if self.instances.is_empty() { return Ok(None); }
        let bounds = crate::Box3::new(bounds.min, bounds.max);
        let mut out = crate::Box3::default();
        for instance in &self.instances {
            out.union(bounds.transformed(instance.local_matrix()?)?);
        }
        Ok(Some(out))
    }
    /// Conservative bound of all transformed instance vertices.
    pub fn compute_bounding_sphere(&self)->Result<Option<crate::Sphere>,MathError>{
        let Some(bounds)=self.compute_bounding_box()? else{return Ok(None);};
        let c=bounds.center();let r=bounds.size().length()*0.5;
        if !c.is_finite()||!r.is_finite(){return Err(MathError::NonFinite);}
        Ok(Some(crate::Sphere::new(c,r)))
    }
    /// Edit local TRS directly instead of supplying a JavaScript Matrix4.
    pub fn instance_mut(&mut self, index: usize) -> Option<&mut Object3D> {
        self.instances.get_mut(index)
    }
    pub fn set_transform_at(
        &mut self,
        index: usize,
        transform: Object3D,
    ) -> Result<(), GeometryError> {
        let dst = self
            .instance_mut(index)
            .ok_or(GeometryError::IndexOutOfRange)?;
        if !transform.position.is_finite()
            || !transform.rotation.is_finite()
            || !transform.scale.is_finite()
        {
            return Err(GeometryError::NonFinite);
        }
        *dst = transform;
        Ok(())
    }
}
impl Deref for InstancedMesh {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}
impl DerefMut for InstancedMesh {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub object: Object3D,
    pub children: Vec<Node>,
}
impl Group {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn remove(&mut self,index:usize)->Option<Node>{if index<self.children.len(){Some(self.children.remove(index))}else{None}}
    pub fn clear(&mut self)->Vec<Node>{std::mem::take(&mut self.children)}
    /// Takes ownership; returns an editable reference rather than a shared mutable handle.
    pub fn add(&mut self, node: impl Into<Node>) -> &mut Node {
        self.children.push(node.into());
        self.children.last_mut().expect("just inserted")
    }
}
impl Deref for Group {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.object
    }
}
impl DerefMut for Group {
    fn deref_mut(&mut self) -> &mut Object3D {
        &mut self.object
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Mesh(Mesh),
    Group(Group),
    Instanced(InstancedMesh),
    Light(crate::Light),
    Camera(Box<crate::CameraNode>),
    Additional(Box<crate::AdditionalObject>),
}
impl From<Mesh> for Node {
    fn from(node: Mesh) -> Self {
        Self::Mesh(node)
    }
}
impl From<Group> for Node {
    fn from(node: Group) -> Self {
        Self::Group(node)
    }
}
impl From<InstancedMesh> for Node {
    fn from(node: InstancedMesh) -> Self {
        Self::Instanced(node)
    }
}
impl From<crate::Light> for Node {
    fn from(node: crate::Light) -> Self {
        Self::Light(node)
    }
}
impl Node {
    pub fn object(&self) -> &Object3D {
        match self {
            Self::Mesh(n) => &n.object,
            Self::Group(n) => &n.object,
            Self::Instanced(n) => &n.object,
            Self::Light(n) => &n.object,
            Self::Camera(n) => &n.camera().object,
            Self::Additional(n) => n.object(),
        }
    }
    pub fn object_mut(&mut self) -> &mut Object3D {
        match self {
            Self::Mesh(n) => &mut n.object,
            Self::Group(n) => &mut n.object,
            Self::Instanced(n) => &mut n.object,
            Self::Light(n) => &mut n.object,
            Self::Camera(n) => &mut n.camera_mut().object,
            Self::Additional(n) => n.object_mut(),
        }
    }
    pub fn as_mesh_mut(&mut self) -> Option<&mut Mesh> {
        if let Self::Mesh(n) = self {
            Some(n)
        } else {
            None
        }
    }
    pub fn as_group_mut(&mut self) -> Option<&mut Group> {
        if let Self::Group(n) = self {
            Some(n)
        } else {
            None
        }
    }
    pub fn as_instanced_mut(&mut self) -> Option<&mut InstancedMesh> {
        if let Self::Instanced(n) = self {
            Some(n)
        } else {
            None
        }
    }
    pub fn children(&self)->&[Node]{match self{Self::Group(g)=>&g.children,Self::Additional(a)=>match a.as_ref(){crate::AdditionalObject::Lod(l)=>&l.children,crate::AdditionalObject::Clipping(c)=>&c.children,_=>&[]},_=>&[]}}
    pub fn children_mut(&mut self)->Option<&mut Vec<Node>>{match self{Self::Group(g)=>Some(&mut g.children),Self::Additional(a)=>match a.as_mut(){crate::AdditionalObject::Lod(l)=>Some(&mut l.children),crate::AdditionalObject::Clipping(c)=>Some(&mut c.children),_=>None},_=>None}}
    pub fn as_camera_mut(&mut self) -> Option<&mut crate::CameraNode> {
        if let Self::Camera(camera) = self {
            Some(camera)
        } else {
            None
        }
    }
    pub fn as_light_mut(&mut self) -> Option<&mut crate::Light> {
        if let Self::Light(light) = self {
            Some(light)
        } else {
            None
        }
    }
    /// First matching authored node name in depth-first order, to depth 128.
    /// Individual instance transforms are accessed through instance_mut.
    pub fn find_named_mut(&mut self, name: &str) -> Option<&mut Self> {
        self.find_named_depth(name, 0)
    }
    fn find_named_depth(&mut self, name: &str, depth: u8) -> Option<&mut Self> {
        if depth >= 128 {
            return None;
        }
        if self.object().name == name {
            return Some(self);
        }
        self.children_mut()?.iter_mut().find_map(|n|n.find_named_depth(name,depth+1))
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub ambient_occlusion:Option<AmbientOcclusion>,
    pub children: Vec<Node>,
    pub background:Option<Color>,
    pub background_texture:Option<std::sync::Arc<crate::Texture>>,
    pub fog:Option<crate::FogMode>,
    pub environment:Option<std::sync::Arc<crate::Texture>>,
    pub override_material:Option<MeshStandardMaterial>,
    pub background_intensity:f32,
    pub environment_intensity:f32,
    pub background_blurriness:f32,
    pub background_rotation:Euler,
    pub environment_rotation:Euler,
}
impl Default for Scene{fn default()->Self{Self{ambient_occlusion:None,children:Vec::new(),background:None,background_texture:None,fog:None,environment:None,override_material:None,background_intensity:1.0,environment_intensity:1.0,background_blurriness:0.0,background_rotation:Euler::default(),environment_rotation:Euler::default()}}}
impl Scene {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn find_named_mut(&mut self, name: &str) -> Option<&mut Node> {
        self.children
            .iter_mut()
            .find_map(|n| n.find_named_mut(name))
    }
    pub fn add(&mut self, node: impl Into<Node>) -> &mut Node {
        self.children.push(node.into());
        self.children.last_mut().expect("just inserted")
    }
}

/// Optional static studio extension; no Three.js scene API parity claim.
/// Occlusion affects the ambient/environment term for receiving meshes.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct AmbientOcclusion{pub radius:f32,pub strength:f32,pub samples:u8}
impl AmbientOcclusion{
    pub fn validate(self)->Result<(),MathError>{
        if !self.radius.is_finite()||self.radius<=0.0||!(0.0..=1.0).contains(&self.strength)||!(1..=32).contains(&self.samples){return Err(MathError::InvalidParameter);}Ok(())
    }
}
