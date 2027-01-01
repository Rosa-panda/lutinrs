use crate::{BufferGeometry, Color, Euler, Vector3};
use std::ops::{Deref, DerefMut};

/// Transform and authored name common to all scene nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Object3D {
    pub name: String,
    pub position: Vector3,
    pub rotation: Euler,
    pub scale: Vector3,
}
impl Default for Object3D {
    fn default() -> Self { Self { name: String::new(), position: Vector3::ZERO, rotation: Euler::default(), scale: Vector3::ONE } }
}
impl Object3D { pub fn new() -> Self { Self::default() } }

/// Metallic-roughness material data. The name is retained verbatim on GLB export.
/// Colors are linear; `opacity` is encoded as BLEND only when transparent is true.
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
}
impl Default for MeshStandardMaterial {
    fn default() -> Self {
        Self { name: String::new(), color: Color::WHITE, roughness: 1.0, metalness: 0.0,
            emissive: Color::BLACK, emissive_intensity: 1.0, opacity: 1.0, transparent: false, double_sided: false, vertex_colors: false }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub object: Object3D,
    pub geometry: BufferGeometry,
    pub material: MeshStandardMaterial,
}
impl Mesh {
    pub fn new(geometry: impl Into<BufferGeometry>, material: MeshStandardMaterial) -> Self {
        Self { object: Object3D::new(), geometry: geometry.into(), material }
    }
}
impl Deref for Mesh { type Target = Object3D; fn deref(&self)->&Object3D { &self.object } }
impl DerefMut for Mesh { fn deref_mut(&mut self)->&mut Object3D { &mut self.object } }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub object: Object3D,
    pub children: Vec<Node>,
}
impl Group {
    pub fn new() -> Self { Self::default() }
    /// Takes ownership; returns an editable reference rather than a shared mutable handle.
    pub fn add(&mut self, node: impl Into<Node>) -> &mut Node {
        self.children.push(node.into()); self.children.last_mut().expect("just inserted")
    }
}
impl Deref for Group { type Target = Object3D; fn deref(&self)->&Object3D { &self.object } }
impl DerefMut for Group { fn deref_mut(&mut self)->&mut Object3D { &mut self.object } }

#[derive(Clone, Debug, PartialEq)]
pub enum Node { Mesh(Mesh), Group(Group) }
impl From<Mesh> for Node { fn from(node:Mesh)->Self { Self::Mesh(node) } }
impl From<Group> for Node { fn from(node:Group)->Self { Self::Group(node) } }
impl Node {
    pub fn object(&self)->&Object3D {match self { Self::Mesh(n)=>&n.object,Self::Group(n)=>&n.object }}
    pub fn object_mut(&mut self)->&mut Object3D {match self { Self::Mesh(n)=>&mut n.object,Self::Group(n)=>&mut n.object }}
    pub fn as_mesh_mut(&mut self)->Option<&mut Mesh> {if let Self::Mesh(n)=self {Some(n)}else{None}}
    pub fn as_group_mut(&mut self)->Option<&mut Group> {if let Self::Group(n)=self {Some(n)}else{None}}
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene { pub children: Vec<Node> }
impl Scene {
    pub fn new()->Self {Self::default()}
    pub fn add(&mut self, node:impl Into<Node>)->&mut Node {
        self.children.push(node.into()); self.children.last_mut().expect("just inserted")
    }
}
