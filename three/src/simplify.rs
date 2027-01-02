//! Conservative endpoint-only QEM simplification of ordinary triangle meshes.
//! Three r188 SimplifyModifier compared with meshoptimizer f098fa617d9e063e47b1729a05bd15ba6e1db9e7.
//! Independent algorithm using normalized Garland-Heckbert plane quadrics,
//! topology link checks and disjoint collapse batches; not meshopt parity.
use crate::{AttributeError,BufferGeometryData,DrawRange,GeometryGroup};
use std::collections::{HashMap,HashSet};
type V=[f64;3];
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn cross(a:V,b:V)->V{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn normal(p:&[V],t:[usize;3])->Option<(V,f64)>{
    let n=cross(sub(p[t[1]],p[t[0]]),sub(p[t[2]],p[t[0]]));let length=n[0].hypot(n[1]).hypot(n[2]);
    if !length.is_finite()||length==0.0{None}else{Some((n.map(|x|x/length),length))}
}
#[derive(Clone,Copy,Debug,Default)]
struct Quadric{matrix:[[f64;4];4],weight:f64}
impl Quadric{
    fn plane(n:V,p:V,w:f64)->Self{
        let h=[n[0],n[1],n[2],-dot(n,p)];
        Self{matrix:std::array::from_fn(|i|std::array::from_fn(|j|h[i]*h[j]*w)),weight:w}
    }
    fn add(self,b:Self)->Self{Self{matrix:std::array::from_fn(|i|std::array::from_fn(|j|self.matrix[i][j]+b.matrix[i][j])),weight:self.weight+b.weight}}
    fn error(self,p:V)->f64{
        if self.weight<=0.0{return f64::INFINITY;}
        let h=[p[0],p[1],p[2],1.0];let mut v=0.0;
        for i in 0..4{for j in 0..4{v+=h[i]*self.matrix[i][j]*h[j];}}
        (v/self.weight).max(0.0)
    }
}
#[derive(Clone,Copy)]
struct Face{v:[usize;3],source:usize,group:Option<usize>}
#[derive(Clone,Copy)]
struct Edge{a:usize,b:usize,first:usize,second:Option<usize>}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SimplifyModifier{
    /// RMS plane-quadric error (relative to longest input extent). Not a
    /// certified Hausdorff bound or a meshopt error metric.
    pub max_error:f64,
    pub max_normal_deviation:f64,
    /// Explicit topology passes, not a hidden unbounded convergence loop.
    pub max_passes:u8,
    pub weld_tolerance:f64,
}
impl Default for SimplifyModifier{fn default()->Self{Self{max_error:0.01,max_normal_deviation:std::f64::consts::FRAC_PI_4,max_passes:64,weld_tolerance:1e-4}}}
#[derive(Clone,Debug,PartialEq)]
pub struct SimplificationResult{
    pub geometry:BufferGeometryData,
    pub original_referenced_vertices:usize,
    pub output_vertices:usize,
    pub removed_vertices:usize,
    pub target_reached:bool,
    pub max_accepted_quadric_error:f64,
    pub passes:u8,
}
impl SimplifyModifier{
    pub fn new()->Self{Self::default()}
    /// Approximate number of referenced vertices to remove. Output references
    /// original endpoints and compacts all surviving raw attribute tuples.
    pub fn modify(&self,g:&BufferGeometryData,count:usize)->Result<BufferGeometryData,AttributeError>{Ok(self.modify_with_report(g,count)?.geometry)}
    pub fn modify_with_report(&self,g:&BufferGeometryData,count:usize)->Result<SimplificationResult,AttributeError>{
        g.validate()?;
        if !self.max_error.is_finite()||self.max_error<0.0||!(0.0..=std::f64::consts::PI).contains(&self.max_normal_deviation)||self.max_passes>128||!self.weld_tolerance.is_finite()||self.weld_tolerance<=0.0{return Err(AttributeError::InvalidValue);}
        if !g.morph_attributes.is_empty()||g.has_attribute("tangent"){return Err(AttributeError::UnsupportedLegacy);}
        // Nonindexed input is welded by complete authored vertex tuples.
        let base=if g.index.is_none(){crate::merge_vertices(g,self.weld_tolerance)?}else{g.clone()};
        let indices=base.index.as_ref().ok_or(AttributeError::InvalidLayout)?;
        let n=base.vertex_count()?;
        if indices.is_empty()||indices.len()%3!=0||base.draw_range.start!=0||base.draw_range.count.is_some_and(|x|x!=indices.len())||base.groups.iter().any(|x|x.start%3!=0||x.count%3!=0){return Err(AttributeError::InvalidLayout);}
        if indices.len()>1_000_000||n>1_000_000{return Err(AttributeError::Limit);}
        let pos=base.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
        let p:Vec<V>=(0..n).map(|i|Ok([pos.get_component(i,0)?,pos.get_component(i,1)?,pos.get_component(i,2)?])).collect::<Result<_,AttributeError>>()?;
        let mut used=vec![false;n];for &i in indices{used[i as usize]=true;}
        let original=used.iter().filter(|&&x|x).count();let goal=original.saturating_sub(count);
        let mut min=[f64::INFINITY;3];let mut max=[f64::NEG_INFINITY;3];
        for (p,&used) in p.iter().zip(&used){if used{for j in 0..3{min[j]=min[j].min(p[j]);max[j]=max[j].max(p[j]);}}}
        let extent=(0..3).map(|i|max[i]-min[i]).fold(0.0,f64::max);
        if !extent.is_finite()||extent<=0.0{return Err(AttributeError::InvalidValue);}
        let mut seam=vec![false;n];let mut locations=HashMap::<[u64;3],usize>::new();
        // Lock all authored position duplicates (hard normals, UV seams,
        // disconnected duplicate surfaces). No approximate cross-seam weld.
        for (i,p) in p.iter().enumerate(){if used[i]{
            let key=p.map(|x|if x==0.0{0}else{x.to_bits()});
            if let Some(&j)=locations.get(&key){seam[i]=true;seam[j]=true;}else{locations.insert(key,i);}
        }}
        drop(locations);
        let p:Vec<V>=p.into_iter().zip(used).map(|(p,used)|if used{std::array::from_fn(|i|(p[i]-min[i])/extent)}else{[0.0;3]}).collect();
        let mut group=vec![None;indices.len()/3];
        for (i,g) in base.groups.iter().enumerate(){for s in &mut group[g.start/3..(g.start+g.count)/3]{*s=Some(i);}}
        let mut faces=Vec::with_capacity(indices.len()/3);let mut quadrics=vec![Quadric::default();n];
        let mut unique=HashSet::new();
        for (i,t) in indices.chunks_exact(3).enumerate(){
            let v=[t[0] as usize,t[1] as usize,t[2] as usize];let mut key=v;key.sort_unstable();
            if !unique.insert(key){return Err(AttributeError::UnsupportedLegacy);}
            let(normal,area)=normal(&p,v).ok_or(AttributeError::InvalidValue)?;
            let q=Quadric::plane(normal,p[v[0]],area);
            for x in v{quadrics[x]=quadrics[x].add(q);}
            faces.push(Face{v,source:i,group:group[i]});
        }
        let mut removed=0usize;let mut passes=0u8;let mut max_error=0.0f64;let mut work=0usize;
        let max_cos=self.max_normal_deviation.cos();
        while passes<self.max_passes&&original-removed>goal{
            // Work budget includes full mesh sweeps plus per-candidate local
            // comparisons; sorting is O(E log E) on the bounded edge count.
            work=work.checked_add(faces.len()*12).filter(|&n|n<=64_000_000).ok_or(AttributeError::Limit)?;
            let mut incident=vec![Vec::<usize>::new();n];let mut neighbors=vec![Vec::<usize>::new();n];let mut edge_map=HashMap::<(usize,usize),Edge>::new();
            for (i,t) in faces.iter().enumerate(){
                for k in 0..3{
                    let a=t.v[k];let b=t.v[(k+1)%3];incident[a].push(i);neighbors[a].push(b);neighbors[b].push(a);
                    let key=(a.min(b),a.max(b));
                    if let Some(e)=edge_map.get_mut(&key){
                        if e.second.is_some()||e.a!=b||e.b!=a{return Err(AttributeError::UnsupportedLegacy);}
                        e.second=Some(i);
                    }else{edge_map.insert(key,Edge{a,b,first:i,second:None});}
                }
            }
            for v in &mut neighbors{v.sort_unstable();v.dedup();}
            let mut locked=seam.clone();
            // Preserve geometric boundaries and authored material/group
            // boundaries exactly, even if adjacent groups share a material.
            for e in edge_map.values(){
                if e.second.is_none_or(|i|faces[i].group!=faces[e.first].group){locked[e.a]=true;locked[e.b]=true;}
            }
            // Reject collapse on interior bow-tie vertices: verify one link
            // cycle (the other two vertices from each incident face).
            for i in 0..n{if locked[i]||incident[i].is_empty(){continue;}
                let mut ring=HashMap::<usize,Vec<usize>>::new();
                for &fi in &incident[i]{let t=faces[fi].v;let mut pair=t.into_iter().filter(|&v|v!=i);let a=pair.next().expect("triangle");let b=pair.next().expect("triangle");
                    ring.entry(a).or_default().push(b);ring.entry(b).or_default().push(a);}
                if ring.values().any(|x|x.len()!=2){locked[i]=true;continue;}
                let mut visited=HashSet::new();let mut stack=vec![neighbors[i][0]];
                while let Some(v)=stack.pop(){if visited.insert(v){if let Some(a)=ring.get(&v){stack.extend(a);}}}
                if visited.len()!=ring.len(){locked[i]=true;}
            }
            let mut candidates=Vec::new();
            for e in edge_map.values(){
                let Some(f2)=e.second else{continue;};if locked[e.a]||locked[e.b]{continue;}
                // Full triangle-mesh link condition: common one-ring is
                // exactly the two opposite vertices of this interior edge.
                let x=faces[e.first].v.into_iter().find(|&v|v!=e.a&&v!=e.b).expect("triangle");
                let y=faces[f2].v.into_iter().find(|&v|v!=e.a&&v!=e.b).expect("triangle");
                if x==y{continue;}
                let (a,b)=(&neighbors[e.a],&neighbors[e.b]);
                work=work.checked_add(a.len()+b.len()).filter(|&n|n<=64_000_000).ok_or(AttributeError::Limit)?;
                let(mut i,mut j,mut common,mut bad)=(0,0,0,false);
                while i<a.len()&&j<b.len(){match a[i].cmp(&b[j]){std::cmp::Ordering::Less=>i+=1,std::cmp::Ordering::Greater=>j+=1,std::cmp::Ordering::Equal=>{common+=1;bad|=a[i]!=x&&a[i]!=y;i+=1;j+=1;}}}
                if bad||common!=2{continue;}
                // Tetrahedral link has an extra link edge: opposite faces
                // with identical remaining triangles would become duplicates.
                if neighbors[x].binary_search(&y).is_ok(){
                    let has=|v:usize|incident[v].iter().any(|&i|{let t=faces[i].v;t.contains(&x)&&t.contains(&y)});
                    if has(e.a)&&has(e.b){continue;}
                }
                let q=quadrics[e.a].add(quadrics[e.b]);
                for (from,to) in [(e.a,e.b),(e.b,e.a)]{
                    let error=q.error(p[to]);if error.is_finite()&&error.sqrt()<=self.max_error{candidates.push((error,from,to));}
                }
            }
            candidates.sort_unstable_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
            let mut touched=vec![false;n];let mut remap=(0..n).collect::<Vec<_>>();let mut chosen=0;
            for (error,from,to) in candidates{
                if original-removed-chosen<=goal{break;}
                if touched[from]||touched[to]||neighbors[from].iter().chain(&neighbors[to]).any(|&v|touched[v]){continue;}
                work=work.checked_add(incident[from].len()).filter(|&n|n<=64_000_000).ok_or(AttributeError::Limit)?;
                let acceptable=incident[from].iter().all(|&i|{
                    let old=faces[i].v;if old.contains(&to){return true;}
                    let new=old.map(|v|if v==from{to}else{v});
                    match(normal(&p,old),normal(&p,new)){(Some((a,_)),Some((b,area)))=>area>0.0&&dot(a,b)>=max_cos,_=>false}
                });
                if !acceptable{continue;}
                remap[from]=to;quadrics[to]=quadrics[to].add(quadrics[from]);chosen+=1;
                max_error=max_error.max(error.sqrt());touched[from]=true;touched[to]=true;
                for &v in neighbors[from].iter().chain(&neighbors[to]){touched[v]=true;}
            }
            if chosen==0{break;}
            removed+=chosen;passes+=1;
            faces.retain_mut(|f|{f.v=f.v.map(|v|remap[v]);f.v[0]!=f.v[1]&&f.v[1]!=f.v[2]&&f.v[2]!=f.v[0]});
        }
        let mut map=vec![None;n];let mut gather=Vec::new();let mut indices=Vec::with_capacity(faces.len()*3);
        let mut prefix=vec![0usize;base.index.as_ref().expect("indexed").len()/3+1];
        for f in faces{
            prefix[f.source+1]=3;
            for v in f.v{let i=if let Some(i)=map[v]{i}else{let i=gather.len() as u32;gather.push(v as u32);map[v]=Some(i);i};indices.push(i);}
        }
        if indices.is_empty(){return Err(AttributeError::InvalidValue);}
        for i in 1..prefix.len(){prefix[i]+=prefix[i-1];}
        let mut out=BufferGeometryData::new();
        for (name,a) in &base.attributes{out.set_attribute(name.clone(),a.gather(&gather)?)?;}
        out.index=Some(indices);out.groups=base.groups.iter().map(|g|GeometryGroup{start:prefix[g.start/3],count:prefix[(g.start+g.count)/3]-prefix[g.start/3],material_index:g.material_index}).collect();out.draw_range=DrawRange{start:0,count:None};
        out.validate()?;let output_vertices=gather.len();
        Ok(SimplificationResult{geometry:out,original_referenced_vertices:original,output_vertices,removed_vertices:original-output_vertices,target_reached:output_vertices<=goal,max_accepted_quadric_error:max_error,passes})
    }
}
