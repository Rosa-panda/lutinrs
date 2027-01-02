//! Static view planning for stable arena IDs, adapting ordinary r188
//! Object3D.frustumCulled semantics without modifying the Object3D runtime
//! representation. Caller owns conservative current world-space bounds.
use crate::{ArenaWorldSnapshot,ArenaWorldTransform,Box3,Frustum,FrustumArray,Layers,NodeId,Sphere};

/// Per-entry selection policy. Unknown and disabled bounds are always kept
/// after visibility/layer filtering. The caller must account for any
/// procedural, morph, instance, or billboard extents in the supplied bounds.
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum FrustumCullBounds{
    Disabled,
    Unknown,
    WorldBox(Box3),
    WorldSphere(Sphere),
}
impl FrustumCullBounds{
    fn valid_box(b:Box3)->bool{b.min.is_finite()&&b.max.is_finite()&&!b.is_empty()}
    fn valid_sphere(s:Sphere)->bool{s.center.is_finite()&&s.radius.is_finite()&&!s.is_empty()}
    fn visible_in(self,views:&[Frustum])->bool{
        // Bad/empty bounds are conservatively unknown, not a reason to
        // suppress rendering. A valid but empty camera list keeps the
        // explicitly disabled/unknown entries and has no known-bound hit.
        match self{
            Self::WorldBox(b) if Self::valid_box(b)=>views.iter().any(|f|f.intersects_box(b)),
            Self::WorldSphere(s) if Self::valid_sphere(s)=>views.iter().any(|f|f.intersects_sphere(s)),
            _=>true,
        }
    }
}
impl ArenaWorldSnapshot{
    /// Static r188-style frustum admission, in snapshot order. The callback
    /// runs only for currently visible entries on requested layers. A cull
    /// decision is per entry: rejecting a parent's bounds does not reject
    /// a separately visible descendant. The list may contain non-drawable
    /// objects, so it is a planning result, not a GPU render list.
    pub fn plan_frustum(
        &self,layers:Layers,frustum:&Frustum,
        bounds:impl FnMut(&ArenaWorldTransform)->FrustumCullBounds,
    )->Vec<NodeId>{
        self.plan_frusta(layers,std::slice::from_ref(frustum),bounds)
    }
    /// Same policy for an ArrayCamera's already prepared FrustumArray.
    pub fn plan_frustum_array(
        &self,layers:Layers,frusta:&FrustumArray,
        bounds:impl FnMut(&ArenaWorldTransform)->FrustumCullBounds,
    )->Vec<NodeId>{
        self.plan_frusta(layers,&frusta.frustums,bounds)
    }
    fn plan_frusta(
        &self,layers:Layers,views:&[Frustum],
        mut bounds:impl FnMut(&ArenaWorldTransform)->FrustumCullBounds,
    )->Vec<NodeId>{
        self.visible_on(layers).filter_map(|entry|
            bounds(entry).visible_in(views).then_some(entry.id)
        ).collect()
    }
}
