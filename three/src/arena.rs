//! Optional owned scene arena for stable generational object handles.
//! Separates hierarchy from payload (no Rc/RefCell, raw pointers or cyclic
//! shared ownership). The simpler Scene/Group value tree remains available.
use crate::{Group,MathError,Matrix4,Node,Scene};
use std::{collections::BTreeMap,fmt};

const MAX_NODES:usize=100_000;
const MAX_DEPTH:usize=128;
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,PartialOrd,Ord)]
pub struct NodeId{slot:u32,generation:u32}
impl NodeId{pub fn slot(self)->u32{self.slot}pub fn generation(self)->u32{self.generation}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ArenaError{InvalidHandle,InvalidParent,Cycle,TooLarge,Unsupported(&'static str),Math(MathError)}
impl fmt::Display for ArenaError{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{write!(f,"scene arena error: {self:?}")}}
impl std::error::Error for ArenaError{}
impl From<MathError> for ArenaError{fn from(e:MathError)->Self{Self::Math(e)}}
#[derive(Clone,Debug)]
struct Record{node:Node,parent:Option<NodeId>,children:Vec<NodeId>}
#[derive(Clone,Debug)]
struct Slot{generation:u32,record:Option<Record>}
/// Immutable world-space result for one generational scene arena entry.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ArenaWorldTransform{
    pub id:NodeId,pub parent:Option<NodeId>,pub matrix:Matrix4,
    pub depth:usize,pub visible:bool,pub layers:crate::Layers,
}
/// One traversal snapshot. Handles resolve in O(1) by slot and generation;
/// after scene edits this remains a historical value snapshot, not a live cache.
#[derive(Clone,Debug,Default)]
pub struct ArenaWorldSnapshot{
    entries:Vec<ArenaWorldTransform>,by_slot:Vec<Option<(u32,usize)>>,
}
impl ArenaWorldSnapshot{
    pub fn entries(&self)->&[ArenaWorldTransform]{&self.entries}
    pub fn get(&self,id:NodeId)->Option<&ArenaWorldTransform>{
        let (generation,index)=self.by_slot.get(id.slot as usize).copied().flatten()?;
        if generation!=id.generation{return None;}self.entries.get(index)
    }
    /// Calculate the Three.js Object3D model-view matrix for a snapshot entry
    /// using an explicit world-to-view matrix. No camera/renderer state changes.
    /// The handle resolves against this historical snapshot, not the live arena.
    pub fn model_view_matrix(&self,id:NodeId,view:Matrix4)->Result<Matrix4,ArenaError>{
        let entry=self.get(id).ok_or(ArenaError::InvalidHandle)?;
        if view.elements.iter().any(|v|!v.is_finite()){return Err(ArenaError::Math(MathError::NonFinite));}
        let matrix=view.multiplied(entry.matrix);
        if matrix.elements.iter().any(|v|!v.is_finite()){return Err(ArenaError::Math(MathError::NonFinite));}
        Ok(matrix)
    }
    /// Inverse transpose of the model-view upper 3x3. Singular transforms
    /// return the existing checked math error; no render cache is created.
    pub fn normal_matrix(&self,id:NodeId,view:Matrix4)->Result<crate::Matrix3,ArenaError>{
        let matrix=crate::Matrix3::normal_matrix(self.model_view_matrix(id,view)?)?;
        if matrix.elements.iter().any(|v|!v.is_finite()){return Err(ArenaError::Math(MathError::NonFinite));}
        Ok(matrix)
    }
    pub fn visible_on(&self,layers:crate::Layers)->impl Iterator<Item=&ArenaWorldTransform>+'_{
        self.entries.iter().filter(move |entry|entry.visible&&entry.layers.test(layers))
    }
}
#[derive(Clone,Debug,Default)]
pub struct SceneArena{slots:Vec<Slot>,free:Vec<u32>,roots:Vec<NodeId>,len:usize,settings:Scene}
impl SceneArena{
    pub fn new()->Self{Self::default()}
    pub fn len(&self)->usize{self.len}
    pub fn is_empty(&self)->bool{self.len==0}
    pub fn roots(&self)->&[NodeId]{&self.roots}
    pub fn scene_settings(&self)->&Scene{&self.settings}
    pub fn set_scene_settings(&mut self,settings:Scene)->Result<(),ArenaError>{if !settings.children.is_empty(){return Err(ArenaError::InvalidParent);}self.settings=settings;Ok(())}
    fn record(&self,id:NodeId)->Result<&Record,ArenaError>{
        let slot=self.slots.get(id.slot as usize).ok_or(ArenaError::InvalidHandle)?;
        if slot.generation!=id.generation{return Err(ArenaError::InvalidHandle);}slot.record.as_ref().ok_or(ArenaError::InvalidHandle)
    }
    fn record_mut(&mut self,id:NodeId)->Result<&mut Record,ArenaError>{
        let slot=self.slots.get_mut(id.slot as usize).ok_or(ArenaError::InvalidHandle)?;
        if slot.generation!=id.generation{return Err(ArenaError::InvalidHandle);}slot.record.as_mut().ok_or(ArenaError::InvalidHandle)
    }
    pub fn get(&self,id:NodeId)->Option<&Node>{self.record(id).ok().map(|r|&r.node)}
    /// Object value editing is allowed, but hierarchy must use arena methods.
    /// Nested children added directly to the payload are rejected on export.
    pub fn get_mut(&mut self,id:NodeId)->Option<&mut Node>{self.record_mut(id).ok().map(|r|&mut r.node)}
    pub fn parent(&self,id:NodeId)->Result<Option<NodeId>,ArenaError>{Ok(self.record(id)?.parent)}
    pub fn children(&self,id:NodeId)->Result<&[NodeId],ArenaError>{Ok(&self.record(id)?.children)}
    fn is_lod(node:&Node)->bool{matches!(node,Node::Additional(a) if matches!(a.as_ref(),crate::AdditionalObject::Lod(_)))}
    fn ancestry(&self,id:NodeId)->Result<Vec<NodeId>,ArenaError>{
        let mut path=Vec::new();let mut current=Some(id);
        while let Some(i)=current{if path.len()>=MAX_DEPTH{return Err(ArenaError::TooLarge);}path.push(i);current=self.parent(i)?;}Ok(path)
    }
    fn subtree_depth(&self,id:NodeId)->Result<usize,ArenaError>{
        let mut pending=vec![(id,1usize)];let mut max=0;
        while let Some((id,depth))=pending.pop(){max=max.max(depth);if depth>MAX_DEPTH{return Err(ArenaError::TooLarge);}for &c in self.children(id)?{pending.push((c,depth+1));}}
        Ok(max)
    }
    fn parent_ok(&self,parent:Option<NodeId>)->Result<usize,ArenaError>{
        if let Some(id)=parent{if Self::is_lod(&self.record(id)?.node){return Err(ArenaError::Unsupported("LOD level metadata requires object-specific ownership"));}Ok(self.ancestry(id)?.len())}else{Ok(0)}
    }
    pub fn insert(&mut self,parent:Option<NodeId>,node:impl Into<Node>)->Result<NodeId,ArenaError>{
        let node=node.into();if !node.children().is_empty()||Self::is_lod(&node){return Err(ArenaError::Unsupported("insert an empty ordinary arena payload"));}
        if self.len>=MAX_NODES||self.parent_ok(parent)?+1>MAX_DEPTH{return Err(ArenaError::TooLarge);}
        let slot=if let Some(s)=self.free.pop(){s}else{if self.slots.len()>=u32::MAX as usize{return Err(ArenaError::TooLarge);}let s=self.slots.len()as u32;self.slots.push(Slot{generation:0,record:None});s};
        let generation=self.slots[slot as usize].generation;let id=NodeId{slot,generation};
        self.slots[slot as usize].record=Some(Record{node,parent,children:Vec::new()});
        if let Some(p)=parent{self.record_mut(p)?.children.push(id);}else{self.roots.push(id);}
        self.len+=1;Ok(id)
    }
    pub fn world_matrix(&self,id:NodeId)->Result<Matrix4,ArenaError>{
        let path=self.ancestry(id)?;let mut m=Matrix4::new();
        for id in path.into_iter().rev(){m.multiply(self.record(id)?.node.object().local_matrix()?);}Ok(m)
    }
    /// Resolve every world matrix in authored child order, multiplying each
    /// parent-child transform once instead of walking its ancestry per query.
    /// Visibility is inherited; layers remain per object (Three.js contract).
    pub fn snapshot_world_transforms(&self)->Result<ArenaWorldSnapshot,ArenaError>{
        self.snapshot_world_transforms_with(|_|None)
    }
    /// Resolve a historical snapshot with caller-supplied world transforms.
    /// Each supplied matrix replaces that object's calculated world matrix;
    /// descendants inherit it unless they also have an explicit override.
    /// This is the static counterpart of Three.js `matrixWorldAutoUpdate = false`,
    /// not a persistent dirty flag, live transform cache or mutation of the arena.
    /// All handles must still be live and every supplied matrix must be finite.
    pub fn snapshot_world_transforms_with_overrides(&self,overrides:&BTreeMap<NodeId,Matrix4>)->Result<ArenaWorldSnapshot,ArenaError>{
        for (&id,matrix) in overrides{
            self.record(id)?;
            if matrix.elements.iter().any(|v|!v.is_finite()){return Err(ArenaError::Math(MathError::NonFinite));}
        }
        self.snapshot_world_transforms_with(|id|overrides.get(&id).copied())
    }
    fn snapshot_world_transforms_with(&self,mut override_matrix:impl FnMut(NodeId)->Option<Matrix4>)->Result<ArenaWorldSnapshot,ArenaError>{
        if self.len>MAX_NODES||self.slots.len()>MAX_NODES{return Err(ArenaError::TooLarge);}
        let mut result=ArenaWorldSnapshot{entries:Vec::with_capacity(self.len),by_slot:vec![None;self.slots.len()]};
        let mut pending:Vec<_>=self.roots.iter().rev().map(|&id|(id,None,Matrix4::new(),0usize,true)).collect();
        while let Some((id,parent,parent_matrix,depth,parent_visible))=pending.pop(){
            if depth>=MAX_DEPTH||result.entries.len()>=self.len{return Err(ArenaError::TooLarge);}
            let record=self.record(id)?;
            if record.parent!=parent||result.by_slot[id.slot as usize].is_some(){return Err(ArenaError::InvalidHandle);}
            let object=record.node.object();let matrix=match override_matrix(id){Some(matrix)=>matrix,None=>parent_matrix.multiplied(object.local_matrix()?)};
            if matrix.elements.iter().any(|v|!v.is_finite()){return Err(ArenaError::Math(MathError::NonFinite));}
            let visible=parent_visible&&object.visible;let index=result.entries.len();
            result.by_slot[id.slot as usize]=Some((id.generation,index));
            result.entries.push(ArenaWorldTransform{id,parent,matrix,depth,visible,layers:object.layers});
            pending.extend(record.children.iter().rev().map(|&child|(child,Some(id),matrix,depth+1,visible)));
        }
        if result.entries.len()!=self.len{return Err(ArenaError::InvalidHandle);}Ok(result)
    }
    pub fn find_name(&self,name:&str)->Option<NodeId>{
        let mut pending:Vec<_>=self.roots.iter().rev().copied().collect();
        while let Some(id)=pending.pop(){let r=self.record(id).ok()?;if r.node.object().name==name{return Some(id);}pending.extend(r.children.iter().rev().copied());}None
    }
    /// Three.js Object3D.traverse: include this object and all descendants
    /// in authored preorder. With no root, traverse the entire arena.
    #[doc(alias="traverse")]
    pub fn visit_subtree(&self,root:Option<NodeId>,mut visit:impl FnMut(NodeId,&Node))->Result<(),ArenaError>{
        let mut pending=if let Some(id)=root{self.record(id)?;vec![id]}else{self.roots.iter().rev().copied().collect()};
        while let Some(id)=pending.pop(){let r=self.record(id)?;visit(id,&r.node);pending.extend(r.children.iter().rev().copied());}Ok(())
    }
    /// Three.js Object3D.traverseVisible: a hidden object prunes its whole
    /// branch. A supplied subtree root is treated as the traversal origin.
    #[doc(alias="traverseVisible")]
    pub fn visit_visible_subtree(&self,root:Option<NodeId>,mut visit:impl FnMut(NodeId,&Node))->Result<(),ArenaError>{
        let mut pending=if let Some(id)=root{self.record(id)?;vec![id]}else{self.roots.iter().rev().copied().collect()};
        while let Some(id)=pending.pop(){let r=self.record(id)?;if !r.node.object().visible{continue;}visit(id,&r.node);pending.extend(r.children.iter().rev().copied());}Ok(())
    }
    /// Visit the direct parent first, then each successive ancestor.
    #[doc(alias="traverseAncestors")]
    pub fn visit_ancestors(&self,id:NodeId,mut visit:impl FnMut(NodeId,&Node))->Result<(),ArenaError>{
        for ancestor in self.ancestry(id)?.into_iter().skip(1){visit(ancestor,&self.record(ancestor)?.node);}Ok(())
    }
    /// Typed Rust equivalent of Object3D.getObjectByProperty: return the
    /// first matching object, including the requested root itself.
    #[doc(alias="getObjectByProperty")]
    pub fn find_in_subtree(&self,root:Option<NodeId>,mut matches:impl FnMut(&Node)->bool)->Result<Option<NodeId>,ArenaError>{
        let mut pending=if let Some(id)=root{self.record(id)?;vec![id]}else{self.roots.iter().rev().copied().collect()};
        while let Some(id)=pending.pop(){let r=self.record(id)?;if matches(&r.node){return Ok(Some(id));}pending.extend(r.children.iter().rev().copied());}Ok(None)
    }
    /// Typed Rust equivalent of Object3D.getObjectsByProperty, in preorder.
    #[doc(alias="getObjectsByProperty")]
    pub fn find_all_in_subtree(&self,root:Option<NodeId>,mut matches:impl FnMut(&Node)->bool)->Result<Vec<NodeId>,ArenaError>{
        let mut result=Vec::new();self.visit_subtree(root,|id,node|{if matches(node){result.push(id);}})?;Ok(result)
    }
    #[doc(alias="localToWorld")]
    pub fn local_to_world(&self,id:NodeId,point:crate::Vector3)->Result<crate::Vector3,ArenaError>{
        Ok(self.world_matrix(id)?.transform_point(point)?)
    }
    #[doc(alias="worldToLocal")]
    pub fn world_to_local(&self,id:NodeId,point:crate::Vector3)->Result<crate::Vector3,ArenaError>{
        Ok(self.world_matrix(id)?.inverted()?.transform_point(point)?)
    }
    #[doc(alias="getWorldPosition")]
    pub fn world_position(&self,id:NodeId)->Result<crate::Vector3,ArenaError>{
        self.local_to_world(id,crate::Vector3::ZERO)
    }
    #[doc(alias="getWorldQuaternion")]
    pub fn world_quaternion(&self,id:NodeId)->Result<crate::Quaternion,ArenaError>{
        let (_,q,_)=self.world_matrix(id)?.decompose()?;Ok(q)
    }
    #[doc(alias="getWorldScale")]
    pub fn world_scale(&self,id:NodeId)->Result<crate::Vector3,ArenaError>{
        let (_,_,scale)=self.world_matrix(id)?.decompose()?;Ok(scale)
    }
    /// Ordinary objects face +Z; the camera subclass faces -Z.
    #[doc(alias="getWorldDirection")]
    pub fn world_direction(&self,id:NodeId)->Result<crate::Vector3,ArenaError>{
        let axis=if matches!(&self.record(id)?.node,Node::Camera(_)){crate::Vector3::Z*(-1.0)}else{crate::Vector3::Z};
        Ok(self.world_matrix(id)?.transform_direction(axis).normalized())
    }
    /// Object3D.removeFromParent equivalent. Detached objects remain owned
    /// by this arena as roots, retain their local transforms and keep IDs.
    #[doc(alias="removeFromParent")]
    pub fn remove_from_parent(&mut self,id:NodeId)->Result<(),ArenaError>{self.reparent(id,None,false)}
    /// Object3D.clear detaches children; it does not dispose of them.
    /// Preserve handles and child order as newly detached arena roots.
    #[doc(alias="clear")]
    pub fn detach_children(&mut self,id:NodeId)->Result<Vec<NodeId>,ArenaError>{
        for &child in self.children(id)?{if self.parent(child)?!=Some(id){return Err(ArenaError::InvalidHandle);}}
        let children=std::mem::take(&mut self.record_mut(id)?.children);
        for &child in &children{self.record_mut(child)?.parent=None;}
        self.roots.extend_from_slice(&children);Ok(children)
    }
    /// Clone an object (and optionally descendants) with fresh identities,
    /// matching Object3D.clone(recursive). Payloads use native Rust Clone:
    /// owned geometry data are copied and Arc-backed resources stay shared.
    /// Validate the entire clone plan before editing the arena.
    #[doc(alias="clone")]
    pub fn clone_subtree(&mut self,source:NodeId,parent:Option<NodeId>,recursive:bool)->Result<NodeId,ArenaError>{
        let parent_depth=self.parent_ok(parent)?;
        let mut pending=vec![(source,None,1usize)];
        let mut plan=Vec::new();
        while let Some((id,parent_index,depth))=pending.pop(){
            if parent_depth+depth>MAX_DEPTH||plan.len()>=MAX_NODES-self.len{return Err(ArenaError::TooLarge);}
            let record=self.record(id)?;
            if !record.node.children().is_empty()||Self::is_lod(&record.node){return Err(ArenaError::Unsupported("arena clone requires ordinary hierarchy payload"));}
            let index=plan.len();plan.push((record.node.clone(),parent_index));
            if recursive{pending.extend(record.children.iter().rev().map(|&child|(child,Some(index),depth+1)));}
        }
        // Generational slots that were exhausted are retired, not reusable.
        let new_slots=plan.len().saturating_sub(self.free.len());
        if new_slots>u32::MAX as usize-self.slots.len(){return Err(ArenaError::TooLarge);}
        let mut ids=Vec::with_capacity(plan.len());
        for (node,parent_index) in plan{
            let destination=parent_index.map(|i|ids[i]).or(parent);
            ids.push(self.insert(destination,node)?);
        }
        ids.first().copied().ok_or(ArenaError::InvalidHandle)
    }
    /// Copy ordinary same-native-type payload data into an existing handle.
    /// This is the nonrecursive counterpart of Object3D.copy: target identity,
    /// parent and authored child ordering are preserved. The source remains
    /// unchanged; native owned data are cloned and Arc resources stay shared.
    /// LOD and directly nested payload children are not supported by this arena.
    /// Type, source and target validation precede any mutation.
    #[doc(alias="copy")]
    pub fn copy_payload_from(&mut self,target:NodeId,source:NodeId)->Result<(),ArenaError>{
        let src=&self.record(source)?.node;
        let dst=&self.record(target)?.node;
        if !src.children().is_empty()||!dst.children().is_empty()||Self::is_lod(src)||Self::is_lod(dst){
            return Err(ArenaError::Unsupported("arena copy requires ordinary hierarchy payload"));
        }
        use std::mem::discriminant;
        let same_type=match (src,dst){
            (Node::Light(a),Node::Light(b))=>discriminant(&a.kind)==discriminant(&b.kind),
            (Node::Camera(a),Node::Camera(b))=>discriminant(a.as_ref())==discriminant(b.as_ref()),
            (Node::Additional(a),Node::Additional(b))=>discriminant(a.as_ref())==discriminant(b.as_ref()),
            _=>discriminant(src)==discriminant(dst),
        };
        if !same_type{return Err(ArenaError::Unsupported("arena copy requires matching native object types"));}
        if target==source{return Ok(());}
        let payload=src.clone();
        self.record_mut(target)?.node=payload;
        Ok(())
    }
    fn detach_edge(&mut self,id:NodeId,parent:Option<NodeId>)->Result<(),ArenaError>{
        let children=if let Some(p)=parent{&mut self.record_mut(p)?.children}else{&mut self.roots};
        let i=children.iter().position(|&x|x==id).ok_or(ArenaError::InvalidHandle)?;children.remove(i);Ok(())
    }
    /// Reparent without changing identity. Optional world-affine preservation
    /// uses manual matrix mode (TRS may not represent sheared transformations).
    pub fn reparent(&mut self,id:NodeId,parent:Option<NodeId>,keep_world:bool)->Result<(),ArenaError>{
        let old=self.parent(id)?;if old==parent{return Ok(());}
        let depth=self.parent_ok(parent)?;
        if let Some(p)=parent{if self.ancestry(p)?.contains(&id){return Err(ArenaError::Cycle);}}
        if depth+self.subtree_depth(id)?>MAX_DEPTH{return Err(ArenaError::TooLarge);}
        let transform=if keep_world{
            let world=self.world_matrix(id)?;let p=if let Some(id)=parent{self.world_matrix(id)?}else{Matrix4::new()};let m=p.inverted()?.multiplied(world);if m.elements.into_iter().any(|v|!v.is_finite()){return Err(ArenaError::Math(MathError::NonFinite));}Some(m)
        }else{None};
        self.detach_edge(id,old)?;
        if let Some(p)=parent{self.record_mut(p)?.children.push(id);}else{self.roots.push(id);}
        let record=self.record_mut(id)?;record.parent=parent;
        if let Some(m)=transform{
            let o=record.node.object_mut();o.matrix=m;o.matrix_auto_update=false;
            if let Ok((p,q,s))=m.decompose(){o.position=o.authored_position_from_matrix(m,p).unwrap_or(p);o.rotation=crate::Euler::from_quaternion_order(q,crate::EulerOrder::XYZ);o.scale=s;}
        }Ok(())
    }
    /// Remove a subtree and invalidate all its generational handles. Reusable
    /// slots never match an old handle; generation overflow retires that slot.
    pub fn remove_subtree(&mut self,id:NodeId)->Result<usize,ArenaError>{
        let parent=self.parent(id)?;let mut pending=vec![id];let mut order=Vec::new();
        while let Some(x)=pending.pop(){order.push(x);pending.extend_from_slice(self.children(x)?);}
        self.detach_edge(id,parent)?;
        for handle in order.iter().rev(){
            let slot=&mut self.slots[handle.slot as usize];slot.record=None;
            if let Some(next)=slot.generation.checked_add(1){slot.generation=next;self.free.push(handle.slot);}
        }
        self.len-=order.len();Ok(order.len())
    }
    /// Import ordinary owned scene hierarchy, preserving payload transforms.
    /// Structured LODs are deliberately not flattened into unrelated arena
    /// children; callers keep those in the value-tree API.
    pub fn from_scene(mut scene:Scene)->Result<Self,ArenaError>{
        fn visit(arena:&mut SceneArena,mut node:Node,parent:Option<NodeId>,depth:usize)->Result<(),ArenaError>{
            if depth>=MAX_DEPTH||SceneArena::is_lod(&node){return Err(ArenaError::Unsupported("LOD or over-depth tree"));}
            let children=node.children_mut().map(std::mem::take).unwrap_or_default();let id=arena.insert(parent,node)?;
            for child in children{visit(arena,child,Some(id),depth+1)?;}Ok(())
        }
        let children=std::mem::take(&mut scene.children);let mut out=Self::new();out.settings=scene;for node in children{visit(&mut out,node,None,0)?;}Ok(out)
    }
    /// Convert arena roots to a value-tree copy. A mesh with children uses a
    /// Group transform wrapper plus identity-local mesh because the legacy
    /// Node::Mesh has no child list. Named leaf meshes remain unchanged.
    pub fn to_scene(&self)->Result<Scene,ArenaError>{
        fn visit(arena:&SceneArena,id:NodeId,depth:usize)->Result<Node,ArenaError>{
            if depth>=MAX_DEPTH{return Err(ArenaError::TooLarge);}
            let r=arena.record(id)?;let mut node=r.node.clone();if !node.children().is_empty(){return Err(ArenaError::Unsupported("mutated nested payload children"));}
            if r.children.is_empty(){return Ok(node);}
            let children=r.children.iter().map(|&id|visit(arena,id,depth+1)).collect::<Result<Vec<_>,_>>()?;
            if let Some(c)=node.children_mut(){*c=children;return Ok(node);}
            let mut group=Group::new();group.object=node.object().clone();let mut local=crate::Object3D::new();local.name=group.object.name.clone();local.layers=group.object.layers;local.cast_shadow=group.object.cast_shadow;local.receive_shadow=group.object.receive_shadow;local.render_order=group.object.render_order;*node.object_mut()=local;
            group.children.push(node);group.children.extend(children);Ok(group.into())
        }
        let mut scene=self.settings.clone();for &root in &self.roots{scene.add(visit(self,root,0)?);}Ok(scene)
    }
}
