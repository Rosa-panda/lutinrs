//! Conservative native authored scene cleanup, adapting the ordinary
//! SceneOptimizer.removeEmptyNodes part of Three.js r188
//! examples/jsm/utils/SceneOptimizer.js. Batching/instancing/material
//! resource disposal are deliberately not implemented here.
use crate::{AdditionalObject,Group,MathError,Node,Object3D,Scene};

const MAX_NODES:usize=100_000;
const MAX_DEPTH:usize=128;

fn validate_tree(roots:&[Node])->Result<(),MathError>{
    let mut stack=Vec::new();
    if roots.len()>MAX_NODES{return Err(MathError::InvalidParameter);}
    stack.extend(roots.iter().rev().map(|n|(n,1usize)));
    let mut visited=0usize;
    while let Some((node,depth))=stack.pop(){
        visited+=1;
        if visited>MAX_NODES||depth>MAX_DEPTH{return Err(MathError::InvalidParameter);}
        let children=node.children();
        if visited.checked_add(stack.len()).and_then(|n|n.checked_add(children.len())).is_none_or(|n|n>MAX_NODES){return Err(MathError::InvalidParameter);}
        stack.extend(children.iter().rev().map(|n|(n,depth+1)));
    }
    Ok(())
}
fn prune_node(node:&mut Node,default:&Object3D)->usize{
    match node{
        Node::Group(g)=>prune_children(&mut g.children,default,true),
        Node::Additional(a)=>match a.as_mut(){
            // Preserve the direct LOD children because each is indexed by
            // a distance/hysteresis record; prune only their descendants.
            AdditionalObject::Lod(l)=>prune_children(&mut l.children,default,false),
            // Preserve the clipping group itself and all of its parameters.
            AdditionalObject::Clipping(c)=>prune_children(&mut c.children,default,true),
            _=>0,
        },
        _=>0,
    }
}
fn prune_children(children:&mut Vec<Node>,default:&Object3D,remove_here:bool)->usize{
    let mut removed=0usize;
    for child in children.iter_mut(){removed+=prune_node(child,default);}
    if remove_here{
        let before=children.len();
        children.retain(|n|!matches!(n,Node::Group(g) if g.children.is_empty()&&g.object==*default));
        removed+=before-children.len();
    }
    removed
}

/// Stateless entrypoints for explicit author-owned scene optimization.
pub struct SceneOptimizer;
impl SceneOptimizer{
    /// Postorder removal of empty *default* groups. In contrast to JS,
    /// native groups with names, user metadata, custom transforms, masks,
    /// render flags or any other non-default Object3D value are retained.
    /// Structured LOD level slots/clipping objects are always retained.
    /// Relative order of remaining siblings is unchanged. NodePath list
    /// indices may change; callers must rebuild positional path caches.
    /// An invalid depth/node budget is rejected before any mutation.
    #[doc(alias="removeEmptyNodes")]
    pub fn remove_empty_nodes(scene:&mut Scene)->Result<usize,MathError>{
        validate_tree(&scene.children)?;
        Ok(prune_children(&mut scene.children,&Object3D::default(),true))
    }
    /// Equivalent cleanup inside a root group without removing that root.
    pub fn remove_empty_nodes_in_group(group:&mut Group)->Result<usize,MathError>{
        validate_tree(&group.children)?;
        Ok(prune_children(&mut group.children,&Object3D::default(),true))
    }
}
