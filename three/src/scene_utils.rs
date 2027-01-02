//! Native static scene utilities following r188 examples/jsm/utils/SceneUtils.js.
//! No renderer or GPU instance storage is accessed. Native owned transforms
//! and typed static per-instance state are maintained together.
use crate::{BufferGeometry,Color,Group,InstancedMesh,Mesh,MeshStandardMaterial,Node,Object3D,ObjectError,TypedInstancedMesh};
use std::{cmp::Ordering,collections::BTreeMap};

const MAX_INSTANCES:usize=100_000;
fn permutation(count:usize,compare:impl FnMut(&usize,&usize)->Ordering)->Result<Vec<usize>,ObjectError>{
    if count>MAX_INSTANCES{return Err(ObjectError::TooLarge);}
    let mut order:Vec<usize>=(0..count).collect();order.sort_by(compare);
    // old index -> new index, used for transforms and every sparse row.
    let mut destination=vec![0usize;count];
    for(new,old)in order.into_iter().enumerate(){destination[old]=new;}
    Ok(destination)
}
fn permute_transforms(transforms:&mut[Object3D],destination:&[usize]){
    let mut remaining=destination.to_vec();
    for i in 0..remaining.len(){while remaining[i]!=i{let j=remaining[i];transforms.swap(i,j);remaining.swap(i,j);}}
}
fn permute_rows<T>(rows:&mut BTreeMap<usize,T>,destination:&[usize]){
    *rows=std::mem::take(rows).into_iter().map(|(old,row)|(destination[old],row)).collect();
}
fn verify_rows<T>(rows:&BTreeMap<usize,T>,count:usize)->Result<(),ObjectError>{
    if rows.keys().any(|&i|i>=count){Err(ObjectError::InvalidReference)}else{Ok(())}
}
fn expansion_budget(geometry:&BufferGeometry,count:usize)->Result<(),ObjectError>{
    geometry.validate()?;
    if count>MAX_INSTANCES||geometry.positions.len().checked_mul(count).is_none_or(|n|n>4_000_000)||
        geometry.indices.len().checked_mul(count).is_none_or(|n|n>12_000_000){return Err(ObjectError::TooLarge);}Ok(())
}

/// Depth-first pre-order iterator with one borrowed child-slice iterator per
/// active ancestor. A hidden node prunes its subtree when visible_only is set.
struct Traverse<'a>{first:Option<&'a Node>,pending:Vec<std::slice::Iter<'a,Node>>,visible_only:bool}
impl<'a> Iterator for Traverse<'a>{
    type Item=&'a Node;
    fn next(&mut self)->Option<Self::Item>{
        loop{
            let node=if let Some(node)=self.first.take(){node}else{
                loop{
                    let children=self.pending.last_mut()?;
                    if let Some(node)=children.next(){break node;}
                    let _=self.pending.pop();
                }
            };
            if self.visible_only&&!node.object().visible{continue;}
            if !node.children().is_empty(){self.pending.push(node.children().iter());}
            return Some(node)
        }
    }
}
pub struct SceneUtils;
impl SceneUtils{
    /// Stable reordering of source indices; transforms and sparse RGB factors
    /// are moved together, retaining native manual matrices without decomposition.
    #[doc(alias="sortInstancedMesh")]
    pub fn sort_instanced_mesh(mesh:&mut InstancedMesh,compare:impl FnMut(&usize,&usize)->Ordering)->Result<(),ObjectError>{
        let count=mesh.instances.len();verify_rows(&mesh.instance_colors,count)?;
        let destination=permutation(count,compare)?;
        permute_transforms(&mut mesh.instances,&destination);permute_rows(&mut mesh.instance_colors,&destination);Ok(())
    }
    /// Same operation for typed static instances, including the existing
    /// per-instance morph weight rows. Arbitrary GPU instanced attributes
    /// aren't represented by this owned data model.
    pub fn sort_typed_instanced_mesh(mesh:&mut TypedInstancedMesh,compare:impl FnMut(&usize,&usize)->Ordering)->Result<(),ObjectError>{
        let count=mesh.instances.len();verify_rows(&mesh.instance_colors,count)?;verify_rows(&mesh.morph_weights,count)?;
        let destination=permutation(count,compare)?;
        permute_transforms(&mut mesh.instances,&destination);permute_rows(&mut mesh.instance_colors,&destination);
        permute_rows(&mut mesh.morph_weights,&destination);Ok(())
    }
    /// Expand ordinary instances to independent native meshes. Preserve the
    /// parent transform, exact local instance transforms and color factors.
    /// Geometry is owned by each native Mesh, so validate an expansion budget.
    #[doc(alias="createMeshesFromInstancedMesh")]
    pub fn create_meshes_from_instanced_mesh(mesh:&InstancedMesh)->Result<Group,ObjectError>{
        let count=mesh.instances.len();expansion_budget(&mesh.geometry,count)?;verify_rows(&mesh.instance_colors,count)?;
        for (i,instance) in mesh.instances.iter().enumerate(){
            instance.local_matrix()?;
            let color=mesh.get_color_at(i)?;
            if !Color::linear(mesh.material.color.r*color.r,mesh.material.color.g*color.g,mesh.material.color.b*color.b).is_finite(){return Err(ObjectError::InvalidParameter);}
        }
        let mut group=Group::new();group.object=mesh.object.clone();
        for (i,instance) in mesh.instances.iter().enumerate(){
            let color=mesh.get_color_at(i)?;let mut material=mesh.material.clone();
            material.color=Color::linear(material.color.r*color.r,material.color.g*color.g,material.color.b*color.b);
            let mut child=Mesh::new(mesh.geometry.clone(),material);child.object=instance.clone();
            child.object.layers=mesh.object.layers;child.object.cast_shadow|=mesh.object.cast_shadow;child.object.receive_shadow|=mesh.object.receive_shadow;
            group.add(child);
        }Ok(group)
    }
    /// One native mesh per material, each covering the entire input geometry
    /// (not the per-material group-splitting operation).
    #[doc(alias="createMultiMaterialObject")]
    pub fn create_multi_material_object(geometry:&BufferGeometry,materials:&[MeshStandardMaterial])->Result<Group,ObjectError>{
        if materials.len()>4096{return Err(ObjectError::TooLarge);}expansion_budget(geometry,materials.len())?;
        let mut group=Group::new();
        for material in materials{group.add(Mesh::new(geometry.clone(),material.clone()));}Ok(group)
    }
    #[doc(alias="traverseGenerator")]
    pub fn traverse_generator(root:&Node)->impl Iterator<Item=&Node>{
        Traverse{first:Some(root),pending:Vec::new(),visible_only:false}
    }
    #[doc(alias="traverseVisibleGenerator")]
    pub fn traverse_visible_generator(root:&Node)->impl Iterator<Item=&Node>{
        Traverse{first:Some(root),pending:Vec::new(),visible_only:true}
    }
    /// Value-tree parent iterator; nearest ancestor first, without including
    /// the starting node or the separate native Scene container.
    #[doc(alias="traverseAncestorsGenerator")]
    pub fn traverse_ancestors_generator<'a>(scene:&'a crate::Scene,path:&crate::NodePath)->Result<impl Iterator<Item=&'a Node>+'a,ObjectError>{
        if scene.node_at(path).is_none(){return Err(ObjectError::InvalidReference);}
        let mut path=path.clone();Ok(std::iter::from_fn(move||{
            if path.0.len()<=1{return None;}let _=path.0.pop();scene.node_at(&path)
        }))
    }
}
