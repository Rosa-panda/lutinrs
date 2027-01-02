//! Bounded CPU-only dependency and transient lifetime planner for caller-owned
//! ordinary graphics descriptors. No native handles, allocations, commands,
//! memory aliases, layout transitions, queue submissions or synchronization.
use crate::{BufferDescriptor, BufferUsage, TextureDescriptor, TextureUsage};
use crate::image::{ImageDescriptor, ImageUsage};
use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

pub const MAX_RESOURCES: usize = 512;
pub const MAX_PASSES: usize = 256;
pub const MAX_ACCESSES: usize = 4096;
pub const MAX_PASS_ACCESSES: usize = 64;
pub const MAX_INITIAL_REGIONS: usize = 4096;
pub const MAX_IMAGE_SUBRESOURCES: usize = 32768;
pub const MAX_GRAPH_SUBRESOURCES: usize = 262144;
pub const MAX_HAZARDS: usize = 65536;

/// Opaque logical index, local to the graph that issued it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(usize);
impl ResourceId { pub const fn index(self) -> usize { self.0 } }

/// Opaque logical index, local to the graph that issued it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PassId(usize);
impl PassId { pub const fn index(self) -> usize { self.0 } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceDescriptor {
    Buffer(BufferDescriptor),
    Texture(TextureDescriptor),
    Image(ImageDescriptor),
}
impl ResourceDescriptor {
    fn image_dimensions(self) -> Option<(u32,u32)> {
        match self {
            Self::Buffer(_) => None,
            Self::Texture(d) => Some((d.mip_levels(),1)),
            Self::Image(d) => Some((d.mips(), d.layers())),
        }
    }
    fn subresource_count(self) -> Option<usize> {
        match self.image_dimensions() {
            None => Some(0),
            Some((mips,layers)) => (mips as usize).checked_mul(layers as usize),
        }
    }
}

/// Nonempty half-open byte interval, validated against a buffer descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferRange { pub offset: u64, pub length: u64 }

/// Entire selected mip/layer subresources, not texel rectangles or depth
/// slices. Combined depth/stencil is conservatively treated as one unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureRange {
    pub base_mip: u32, pub mip_count: u32,
    pub base_layer: u32, pub layer_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region { Buffer(BufferRange), Texture(TextureRange) }
impl Region {
    /// Intersection of two nonempty valid intervals; no overlap for distinct
    /// region kinds. Overflowing or zero-sized input returns None.
    pub fn intersection(self, other: Self) -> Option<Self> {
        fn overlap_u64(a:u64, an:u64, b:u64, bn:u64) -> Option<(u64,u64)> {
            if an==0 || bn==0 { return None; }
            let start=a.max(b);
            let end=a.checked_add(an)?.min(b.checked_add(bn)?);
            (end>start).then(|| (start,end-start))
        }
        fn overlap_u32(a:u32, an:u32, b:u32, bn:u32) -> Option<(u32,u32)> {
            if an==0 || bn==0 { return None; }
            let start=a.max(b);
            let end=a.checked_add(an)?.min(b.checked_add(bn)?);
            (end>start).then(|| (start,end-start))
        }
        match (self,other) {
            (Self::Buffer(a),Self::Buffer(b)) => {
                let (offset,length)=overlap_u64(a.offset,a.length,b.offset,b.length)?;
                Some(Self::Buffer(BufferRange{offset,length}))
            }
            (Self::Texture(a),Self::Texture(b)) => {
                let (base_mip,mip_count)=overlap_u32(a.base_mip,a.mip_count,b.base_mip,b.mip_count)?;
                let (base_layer,layer_count)=overlap_u32(a.base_layer,a.layer_count,b.base_layer,b.layer_count)?;
                Some(Self::Texture(TextureRange{base_mip,mip_count,base_layer,layer_count}))
            }
            _ => None,
        }
    }
    fn valid_for(self, desc: ResourceDescriptor) -> bool {
        match (self,desc) {
            (Self::Buffer(r),ResourceDescriptor::Buffer(d)) => d.validate_range(r.offset,r.length).is_ok(),
            (Self::Texture(r),d) => d.image_dimensions().is_some_and(|(mips,layers)|
                r.mip_count!=0 && r.layer_count!=0
                && r.base_mip.checked_add(r.mip_count).is_some_and(|n| n<=mips)
                && r.base_layer.checked_add(r.layer_count).is_some_and(|n| n<=layers)),
            _ => false,
        }
    }
}

/// Imported data are caller declarations, not observations of device memory.
/// Region unions may describe only the imported portions actually initialized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InitialContents { Undefined, Full, Regions(Vec<Region>) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessMode { Read, Write, ReadWrite }
impl AccessMode {
    pub const fn reads(self)->bool { matches!(self,Self::Read|Self::ReadWrite) }
    pub const fn writes(self)->bool { matches!(self,Self::Write|Self::ReadWrite) }
}

/// Contents after a declared write. A partial/unknown write does not
/// establish new defined contents. Define promises a complete overwrite of
/// the whole declared region (all texels, samples and combined aspects).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WriteEffect {
    #[default] Preserve,
    Define,
    Discard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferAccess {
    Vertex, Index, Uniform, Indirect, CopySource, CopyDestination,
    Storage(AccessMode),
}
impl BufferAccess {
    pub const fn mode(self)->AccessMode {
        match self {
            Self::CopyDestination=>AccessMode::Write,
            Self::Storage(mode)=>mode,
            _=>AccessMode::Read,
        }
    }
    pub const fn required_usage(self)->BufferUsage {
        match self {
            Self::Vertex=>BufferUsage::VERTEX, Self::Index=>BufferUsage::INDEX,
            Self::Uniform=>BufferUsage::UNIFORM, Self::Indirect=>BufferUsage::INDIRECT,
            Self::CopySource=>BufferUsage::COPY_SOURCE, Self::CopyDestination=>BufferUsage::COPY_DESTINATION,
            Self::Storage(_)=>BufferUsage::STORAGE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureAccess {
    Sampled, CopySource, CopyDestination, Storage(AccessMode),
    ColorAttachment(AccessMode), DepthStencilAttachment(AccessMode),
}
impl TextureAccess {
    pub const fn mode(self)->AccessMode {
        match self {
            Self::CopyDestination=>AccessMode::Write,
            Self::Storage(mode)|Self::ColorAttachment(mode)|Self::DepthStencilAttachment(mode)=>mode,
            _=>AccessMode::Read,
        }
    }
    fn valid_texture(self,d:TextureDescriptor)->bool {
        let usage=match self {
            Self::Sampled=>TextureUsage::SAMPLED,
            Self::CopySource=>TextureUsage::COPY_SOURCE,
            Self::CopyDestination=>TextureUsage::COPY_DESTINATION,
            Self::Storage(_)=>TextureUsage::STORAGE,
            Self::ColorAttachment(_)=>{
                if d.format().is_depth() { return false; }
                TextureUsage::RENDER_ATTACHMENT
            }
            Self::DepthStencilAttachment(_)=>{
                if !d.format().is_depth() { return false; }
                TextureUsage::RENDER_ATTACHMENT
            }
        };
        d.usage().contains(usage)
    }
    fn valid_image(self,d:ImageDescriptor)->bool {
        let usage=match self {
            Self::Sampled=>ImageUsage::SAMPLED,
            Self::CopySource=>ImageUsage::COPY_SOURCE,
            Self::CopyDestination=>ImageUsage::COPY_DESTINATION,
            Self::Storage(_)=>ImageUsage::STORAGE,
            Self::ColorAttachment(_)=>ImageUsage::COLOR_ATTACHMENT,
            Self::DepthStencilAttachment(_)=>ImageUsage::DEPTH_STENCIL_ATTACHMENT,
        };
        d.usage().contains(usage)
    }
}

/// Pass access declarations. Resource/range and descriptor usage must agree.
/// Within a pass, overlapping declarations involving a write are rejected;
/// express a single read/write region instead of relying on internal ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Buffer { resource: ResourceId, range: BufferRange, kind: BufferAccess, effect: WriteEffect },
    Texture { resource: ResourceId, range: TextureRange, kind: TextureAccess, effect: WriteEffect },
}
impl Access {
    pub const fn resource(self)->ResourceId {
        match self { Self::Buffer{resource,..}|Self::Texture{resource,..}=>resource }
    }
    pub const fn region(self)->Region {
        match self { Self::Buffer{range,..}=>Region::Buffer(range),Self::Texture{range,..}=>Region::Texture(range) }
    }
    pub const fn mode(self)->AccessMode {
        match self { Self::Buffer{kind,..}=>kind.mode(),Self::Texture{kind,..}=>kind.mode() }
    }
    pub const fn effect(self)->WriteEffect {
        match self { Self::Buffer{effect,..}|Self::Texture{effect,..}=>effect }
    }
    fn valid_usage(self,d:ResourceDescriptor)->bool {
        match (self,d) {
            (Self::Buffer{kind,..},ResourceDescriptor::Buffer(d))=>d.usage().contains(kind.required_usage()),
            (Self::Texture{kind,..},ResourceDescriptor::Texture(d))=>kind.valid_texture(d),
            (Self::Texture{kind,..},ResourceDescriptor::Image(d))=>kind.valid_image(d),
            _=>false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameGraphError {
    Limit(&'static str), InvalidResource(ResourceId), InvalidPass(PassId),
    InvalidInitialRegion{resource:ResourceId,region:usize},
    InvalidRegion{pass:PassId,access:usize},
    UsageMismatch{pass:PassId,access:usize},
    InvalidEffect{pass:PassId,access:usize},
    IntraPassConflict{pass:PassId,first:usize,second:usize},
    UninitializedRead{pass:PassId,access:usize,resource:ResourceId},
    Cycle{blocked:Vec<PassId>},
}
impl fmt::Display for FrameGraphError {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result { write!(f,"frame graph: {self:?}") }
}
impl std::error::Error for FrameGraphError {}

#[derive(Clone, Debug)]
struct GraphResource { descriptor:ResourceDescriptor, transient:bool, initial:InitialContents }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPass { name:String, accesses:Vec<Access> }
impl GraphPass {
    pub fn name(&self)->&str { &self.name }
    pub fn accesses(&self)->&[Access] { &self.accesses }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HazardKinds { pub raw:bool, pub war:bool, pub waw:bool }
impl HazardKinds {
    fn between(earlier:AccessMode,later:AccessMode)->Self {
        Self{
            raw:earlier.writes()&&later.reads(),
            war:earlier.reads()&&later.writes(),
            waw:earlier.writes()&&later.writes(),
        }
    }
    fn any(self)->bool { self.raw||self.war||self.waw }
    fn include(&mut self,o:Self) { self.raw|=o.raw;self.war|=o.war;self.waw|=o.waw; }
}

/// Every declared overlapping access pair inducing at least one hazard.
/// This is a logical dependency, not a native stage/access/layout barrier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hazard {
    pub before:PassId, pub after:PassId, pub resource:ResourceId,
    pub before_access:usize, pub after_access:usize,
    pub overlap:Region, pub kinds:HazardKinds,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Edge { explicit:bool, hazards:HazardKinds }
impl Edge { fn any(self)->bool { self.explicit||self.hazards.any() } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dependency {
    pub before:PassId, pub after:PassId, pub explicit:bool, pub hazards:HazardKinds,
}

/// Indices in the plan's chosen serial order (inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceLifetime { pub first:usize, pub last:usize }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransientSlot {
    pub descriptor:ResourceDescriptor,
    /// Distinct logical resources ordered by their nonoverlapping lifetimes.
    pub resources:Vec<ResourceId>,
}
/// Consecutive occupants of a candidate storage slot. An eventual executor
/// must ensure completion of 'after' before 'before' begins and perform all
/// backend-specific lifetime/layout/synchronization work; not a native alias.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReuseBoundary {
    pub slot:usize, pub previous:ResourceId, pub next:ResourceId,
    pub after:PassId, pub before:PassId,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameGraphPlan {
    order:Vec<PassId>,
    dependencies:Vec<Dependency>,
    hazards:Vec<Hazard>,
    transient_slots:Vec<TransientSlot>,
    reuse_boundaries:Vec<ReuseBoundary>,
    lifetimes:Vec<Option<ResourceLifetime>>,
    slots:Vec<Option<usize>>,
}
impl FrameGraphPlan {
    pub fn order(&self)->&[PassId] { &self.order }
    pub fn dependencies(&self)->&[Dependency] { &self.dependencies }
    pub fn hazards(&self)->&[Hazard] { &self.hazards }
    pub fn transient_slots(&self)->&[TransientSlot] { &self.transient_slots }
    pub fn reuse_boundaries(&self)->&[ReuseBoundary] { &self.reuse_boundaries }
    pub fn lifetime(&self,resource:ResourceId)->Option<ResourceLifetime> {
        self.lifetimes.get(resource.0).copied().flatten()
    }
    pub fn transient_slot(&self,resource:ResourceId)->Option<usize> {
        self.slots.get(resource.0).copied().flatten()
    }
}

/// A graph of declared data dependencies. Resource hazards are ordered by
/// pass declaration order; explicit dependencies can additionally order
/// independent passes but cannot reverse a hazard without creating a cycle.
#[derive(Clone,Debug,Default)]
pub struct FrameGraph {
    resources:Vec<GraphResource>,
    passes:Vec<GraphPass>,
    explicit:BTreeSet<(PassId,PassId)>,
    access_count:usize,
    initial_regions:usize,
    subresources:usize,
}
impl FrameGraph {
    pub fn new()->Self { Self::default() }
    pub fn pass(&self,id:PassId)->Option<&GraphPass> { self.passes.get(id.0) }
    pub fn descriptor(&self,id:ResourceId)->Option<ResourceDescriptor> { self.resources.get(id.0).map(|r|r.descriptor) }

    pub fn add_transient(&mut self,descriptor:ResourceDescriptor)->Result<ResourceId,FrameGraphError> {
        self.add_resource(descriptor,true,InitialContents::Undefined)
    }
    pub fn import(&mut self,descriptor:ResourceDescriptor,initial:InitialContents)->Result<ResourceId,FrameGraphError> {
        self.add_resource(descriptor,false,initial)
    }
    fn add_resource(&mut self,descriptor:ResourceDescriptor,transient:bool,initial:InitialContents)->Result<ResourceId,FrameGraphError> {
        if self.resources.len()>=MAX_RESOURCES { return Err(FrameGraphError::Limit("resources")); }
        let count=descriptor.subresource_count().filter(|&n|n<=MAX_IMAGE_SUBRESOURCES)
            .ok_or(FrameGraphError::Limit("image subresources"))?;
        let total=self.subresources.checked_add(count).filter(|&n|n<=MAX_GRAPH_SUBRESOURCES)
            .ok_or(FrameGraphError::Limit("graph subresources"))?;
        let id=ResourceId(self.resources.len());
        let mut initial_count=self.initial_regions;
        if let InitialContents::Regions(regions)=&initial {
            initial_count=initial_count.checked_add(regions.len()).filter(|&n|n<=MAX_INITIAL_REGIONS)
                .ok_or(FrameGraphError::Limit("initial regions"))?;
            for (i,&region) in regions.iter().enumerate() {
                if !region.valid_for(descriptor) { return Err(FrameGraphError::InvalidInitialRegion{resource:id,region:i}); }
            }
        }
        self.resources.push(GraphResource{descriptor,transient,initial});
        self.subresources=total;
        self.initial_regions=initial_count;
        Ok(id)
    }

    /// Admission is transactional for ordinary validation errors. Names are
    /// diagnostics only; duplicate and empty names are allowed.
    pub fn add_pass(&mut self,name:impl Into<String>,accesses:Vec<Access>)->Result<PassId,FrameGraphError> {
        if self.passes.len()>=MAX_PASSES { return Err(FrameGraphError::Limit("passes")); }
        if accesses.len()>MAX_PASS_ACCESSES { return Err(FrameGraphError::Limit("pass accesses")); }
        let total=self.access_count.checked_add(accesses.len()).filter(|&n|n<=MAX_ACCESSES)
            .ok_or(FrameGraphError::Limit("graph accesses"))?;
        let name=name.into();
        if name.len()>256 { return Err(FrameGraphError::Limit("pass name bytes")); }
        let pass=PassId(self.passes.len());
        for (i,&a) in accesses.iter().enumerate() {
            let resource=self.resources.get(a.resource().0).ok_or(FrameGraphError::InvalidResource(a.resource()))?;
            if !a.region().valid_for(resource.descriptor) { return Err(FrameGraphError::InvalidRegion{pass,access:i}); }
            if !a.valid_usage(resource.descriptor) { return Err(FrameGraphError::UsageMismatch{pass,access:i}); }
            if !a.mode().writes() && a.effect()!=WriteEffect::Preserve { return Err(FrameGraphError::InvalidEffect{pass,access:i}); }
            for (j,&b) in accesses[..i].iter().enumerate() {
                if a.resource()==b.resource() && (a.mode().writes()||b.mode().writes())
                    && a.region().intersection(b.region()).is_some() {
                    return Err(FrameGraphError::IntraPassConflict{pass,first:j,second:i});
                }
            }
        }
        self.passes.push(GraphPass{name,accesses});
        self.access_count=total;
        Ok(pass)
    }
    /// Add a predecessor relation between two already admitted pass IDs.
    /// Duplicates are idempotent; self-edges and longer cycles are diagnosed
    /// by compile(). No graph mutation occurs on invalid IDs.
    pub fn depends_on(&mut self,pass:PassId,predecessor:PassId)->Result<(),FrameGraphError> {
        if self.pass(pass).is_none() { return Err(FrameGraphError::InvalidPass(pass)); }
        if self.pass(predecessor).is_none() { return Err(FrameGraphError::InvalidPass(predecessor)); }
        self.explicit.insert((predecessor,pass));
        Ok(())
    }

    pub fn compile(&self)->Result<FrameGraphPlan,FrameGraphError> {
        let count=self.passes.len();
        let mut edges=vec![Edge::default();count*count];
        for &(before,after) in &self.explicit { edges[before.0*count+after.0].explicit=true; }
        let mut hazards=Vec::new();
        // Enumerate each pair of accesses in declaration order. At most
        // MAX_ACCESSES squared comparisons; retained hazard details are capped.
        for (after,later) in self.passes.iter().enumerate() {
            for (before,earlier) in self.passes[..after].iter().enumerate() {
                for (i,&a) in earlier.accesses.iter().enumerate() {
                    for (j,&b) in later.accesses.iter().enumerate() {
                        if a.resource()!=b.resource() { continue; }
                        let kinds=HazardKinds::between(a.mode(),b.mode());
                        if !kinds.any() { continue; }
                        let Some(overlap)=a.region().intersection(b.region()) else { continue; };
                        if hazards.len()>=MAX_HAZARDS { return Err(FrameGraphError::Limit("hazard pairs")); }
                        edges[before*count+after].hazards.include(kinds);
                        hazards.push(Hazard{before:PassId(before),after:PassId(after),resource:a.resource(),
                            before_access:i,after_access:j,overlap,kinds});
                    }
                }
            }
        }
        let mut indegree=vec![0usize;count];
        let mut dependencies=Vec::new();
        for before in 0..count {
            for after in 0..count {
                let edge=edges[before*count+after];
                if edge.any() {
                    indegree[after]+=1;
                    dependencies.push(Dependency{before:PassId(before),after:PassId(after),explicit:edge.explicit,hazards:edge.hazards});
                }
            }
        }
        let mut ready:BTreeSet<usize>=(0..count).filter(|&i|indegree[i]==0).collect();
        let mut order=Vec::with_capacity(count);
        while let Some(before)=ready.pop_first() {
            order.push(PassId(before));
            for after in 0..count {
                if edges[before*count+after].any() {
                    indegree[after]-=1;
                    if indegree[after]==0 { ready.insert(after); }
                }
            }
        }
        if order.len()!=count {
            return Err(FrameGraphError::Cycle{blocked:(0..count).filter(|&i|indegree[i]!=0).map(PassId).collect()});
        }

        let mut initialized:Vec<_>=self.resources.iter().map(Initialized::new).collect();
        let mut lifetimes=vec![None;self.resources.len()];
        for (position,&pass) in order.iter().enumerate() {
            let accesses=&self.passes[pass.0].accesses;
            // No read in a pass can consume writes from that same pass.
            for (i,&a) in accesses.iter().enumerate() {
                let resource=a.resource();
                if a.mode().reads() && !initialized[resource.0].contains(a.region()) {
                    return Err(FrameGraphError::UninitializedRead{pass,access:i,resource});
                }
                let life=lifetimes[resource.0].get_or_insert(ResourceLifetime{first:position,last:position});
                life.last=position;
            }
            for &a in accesses {
                if a.mode().writes() {
                    let state=&mut initialized[a.resource().0];
                    match a.effect() {
                        WriteEffect::Preserve=>{},
                        WriteEffect::Define=>state.assign(a.region(),true),
                        WriteEffect::Discard=>state.assign(a.region(),false),
                    }
                }
            }
        }

        let mut candidates:Vec<_>=self.resources.iter().enumerate()
            .filter_map(|(i,r)| if r.transient { lifetimes[i].map(|l|(l.first,i,l)) } else { None }).collect();
        candidates.sort_unstable_by_key(|&(first,i,_)|(first,i));
        let mut transient_slots:Vec<TransientSlot>=Vec::new();
        let mut endings:Vec<(usize,ResourceId)>=Vec::new();
        let mut slots=vec![None;self.resources.len()];
        let mut reuse_boundaries=Vec::new();
        for (_,i,life) in candidates {
            let descriptor=self.resources[i].descriptor;
            let resource=ResourceId(i);
            if let Some(slot)=transient_slots.iter().enumerate().position(|(slot,s)|
                s.descriptor==descriptor && endings[slot].0<life.first) {
                let (last,previous)=endings[slot];
                reuse_boundaries.push(ReuseBoundary{slot,previous,next:resource,after:order[last],before:order[life.first]});
                transient_slots[slot].resources.push(resource);
                endings[slot]=(life.last,resource);
                slots[i]=Some(slot);
            } else {
                let slot=transient_slots.len();
                slots[i]=Some(slot);
                transient_slots.push(TransientSlot{descriptor,resources:vec![resource]});
                endings.push((life.last,resource));
            }
        }

        Ok(FrameGraphPlan{order,dependencies,hazards,transient_slots,reuse_boundaries,lifetimes,slots})
    }
}

/// Canonical union of disjoint ordered byte ranges, or bounded boolean
/// subresource state. All calls use admitted, nonempty descriptor ranges.
enum Initialized {
    Buffer(Vec<Range<u64>>),
    Texture{layers:usize,defined:Vec<bool>},
}
impl Initialized {
    fn new(resource:&GraphResource)->Self {
        let mut state=match resource.descriptor {
            ResourceDescriptor::Buffer(d)=>{
                let mut ranges=Vec::new();
                if resource.initial==InitialContents::Full { ranges.push(0..d.size()); }
                Self::Buffer(ranges)
            }
            d=>{
                let (mips,layers)=d.image_dimensions().expect("admitted image descriptor");
                Self::Texture{layers:layers as usize,defined:vec![resource.initial==InitialContents::Full;(mips as usize)*(layers as usize)]}
            }
        };
        if let InitialContents::Regions(regions)=&resource.initial {
            for &r in regions { state.assign(r,true); }
        }
        state
    }
    fn contains(&self,r:Region)->bool {
        match (self,r) {
            (Self::Buffer(ranges),Region::Buffer(r))=>{
                let i=ranges.partition_point(|x|x.end<=r.offset);
                ranges.get(i).is_some_and(|x|x.start<=r.offset && x.end>=r.offset+r.length)
            }
            (Self::Texture{layers,defined},Region::Texture(r))=>{
                for mip in r.base_mip..r.base_mip+r.mip_count {
                    let start=mip as usize * *layers + r.base_layer as usize;
                    let end=start+r.layer_count as usize;
                    if !defined[start..end].iter().all(|&v|v) { return false; }
                }
                true
            }
            _=>false,
        }
    }
    fn assign(&mut self,r:Region,value:bool) {
        match (self,r) {
            (Self::Buffer(ranges),Region::Buffer(r))=>{
                let start=r.offset;
                let end=start+r.length;
                if value {
                    let first=ranges.partition_point(|x|x.end<start);
                    let mut last=first;
                    let mut union=start..end;
                    while let Some(x)=ranges.get(last) {
                        if x.start>union.end { break; }
                        union.start=union.start.min(x.start);
                        union.end=union.end.max(x.end);
                        last+=1;
                    }
                    drop(ranges.splice(first..last,[union]));
                } else {
                    let first=ranges.partition_point(|x|x.end<=start);
                    let last=ranges.partition_point(|x|x.start<end);
                    if first<last {
                        let mut retained=Vec::with_capacity(2);
                        if ranges[first].start<start { retained.push(ranges[first].start..start); }
                        if end<ranges[last-1].end { retained.push(end..ranges[last-1].end); }
                        drop(ranges.splice(first..last,retained));
                    }
                }
            }
            (Self::Texture{layers,defined},Region::Texture(r))=>{
                for mip in r.base_mip..r.base_mip+r.mip_count {
                    let start=mip as usize * *layers+r.base_layer as usize;
                    let end=start+r.layer_count as usize;
                    defined[start..end].fill(value);
                }
            }
            _=>{} // unreachable after public admission; never invent coverage
        }
    }
}
