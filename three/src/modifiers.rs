//! Native ordinary geometry modifiers; r188 addon API comparison.
//! All data is caller-owned. No browser or renderer dependency.
use crate::{AttributeData,AttributeError,BufferGeometryData,DrawRange,GeometryGroup};

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct TessellateModifier{pub max_edge_length:f64,pub max_iterations:u8}
impl Default for TessellateModifier{fn default()->Self{Self{max_edge_length:0.1,max_iterations:6}}}
#[derive(Clone,Debug,PartialEq)]
pub struct TessellationResult{
    pub geometry:BufferGeometryData,
    pub original_triangles:usize,pub output_triangles:usize,
    /// Number of output triangles with an edge still above the requested
    /// length (for example, when the iteration cap is reached).
    pub remaining_long_triangles:usize,
}
#[derive(Clone,Copy)]
struct Corner{p:[f64;3],w:[f64;3]}
#[derive(Clone,Copy)]
struct Tri{v:[Corner;3],source:[u32;3]}
fn midpoint(a:Corner,b:Corner)->Corner{
    Corner{p:std::array::from_fn(|i|a.p[i]*0.5+b.p[i]*0.5),w:std::array::from_fn(|i|a.w[i]*0.5+b.w[i]*0.5)}
}
fn length(a:[f64;3],b:[f64;3])->f64{(a[0]-b[0]).hypot(a[1]-b[1]).hypot(a[2]-b[2])}
fn position(a:&AttributeData,i:usize)->Result<[f64;3],AttributeError>{Ok([a.get_component(i,0)?,a.get_component(i,1)?,a.get_component(i,2)?])}
impl TessellateModifier{
    pub fn new(max_edge_length:f64,max_iterations:u8)->Self{Self{max_edge_length,max_iterations}}
    pub fn modify(&self,geometry:&BufferGeometryData)->Result<BufferGeometryData,AttributeError>{Ok(self.modify_with_report(geometry)?.geometry)}
    /// The source addon breaks a longest edge per face. Here all edges above
    /// threshold are split in each round, so identical adjacent geometric
    /// edges share the same dyadic subdivision (including UV seams).
    /// Returns nonindexed triangles, with complete scalar attributes and
    /// groups; tangent attributes and morphs require a separate recompute.
    pub fn modify_with_report(&self,g:&BufferGeometryData)->Result<TessellationResult,AttributeError>{
        g.validate()?;
        if !self.max_edge_length.is_finite()||self.max_edge_length<=0.0||self.max_iterations>16{return Err(AttributeError::InvalidValue);}
        if g.has_attribute("tangent")||!g.morph_attributes.is_empty(){return Err(AttributeError::UnsupportedLegacy);}
        let count=g.index.as_ref().map_or(g.vertex_count()?,Vec::len);
        if count==0||count%3!=0||g.draw_range.start!=0||g.draw_range.count.is_some_and(|n|n!=count)||g.groups.iter().any(|x|x.start%3!=0||x.count%3!=0){return Err(AttributeError::InvalidLayout);}
        let stride=g.attributes.values().try_fold(0usize,|n,a|n.checked_add(a.item_size()).ok_or(AttributeError::Limit))?;
        let limit=(16_777_216usize/stride.max(1)/3).min(333_333);
        if count/3>limit{return Err(AttributeError::Limit);}
        for a in g.attributes.values(){
            if !matches!(a,AttributeData::F16(_)|AttributeData::F32(_)|AttributeData::F64(_))&&!a.normalized(){return Err(AttributeError::UnsupportedLegacy);}
        }
        let pos=g.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
        if !matches!(pos,AttributeData::F32(_)|AttributeData::F64(_)){return Err(AttributeError::UnsupportedLegacy);}
        let mut result=Vec::<Tri>::new();let mut prefix=Vec::with_capacity(count/3+1);prefix.push(0usize);
        for i in (0..count).step_by(3){
            let src=std::array::from_fn(|k|g.index.as_ref().map_or((i+k) as u32,|v|v[i+k]));
            let mut v=[Corner{p:[0.0;3],w:[0.0;3]};3];
            for k in 0..3{v[k].p=position(pos,src[k] as usize)?;v[k].w[k]=1.0;}
            let mut stack=vec![(Tri{v,source:src},0u8)];
            while let Some((tri,depth))=stack.pop(){
                let [a,b,c]=tri.v;let flags=[length(a.p,b.p),length(b.p,c.p),length(c.p,a.p)].map(|d|d>self.max_edge_length);
                let n=flags.iter().filter(|&&x|x).count();
                if depth==self.max_iterations||n==0{
                    if result.len()>=limit{return Err(AttributeError::Limit);}result.push(tri);continue;
                }
                let mut child=[[a,b,c];4];
                let n_child=match n{
                    1=>{
                        let k=flags.iter().position(|x|*x).expect("one");let a=tri.v[k];let b=tri.v[(k+1)%3];let c=tri.v[(k+2)%3];let m=midpoint(a,b);
                        child[0]=[a,m,c];child[1]=[m,b,c];2
                    },
                    2=>{
                        // Rotate so AB / BC are split and CA is unchanged.
                        let k=(flags.iter().position(|x|!*x).expect("one unsplit")+1)%3;
                        let a=tri.v[k];let b=tri.v[(k+1)%3];let c=tri.v[(k+2)%3];let u=midpoint(a,b);let v=midpoint(b,c);
                        child[0]=[u,b,v];
                        // Pick the shorter of the two interior diagonals.
                        if length(a.p,v.p)<=length(u.p,c.p){child[1]=[a,u,v];child[2]=[a,v,c];}
                        else{child[1]=[a,u,c];child[2]=[u,v,c];}3
                    },
                    _=>{
                        let u=midpoint(a,b);let v=midpoint(b,c);let w=midpoint(c,a);
                        child=[[a,u,w],[u,b,v],[w,v,c],[u,v,w]];4
                    }
                };
                if result.len()+stack.len()+n_child>limit{return Err(AttributeError::Limit);}
                for v in child[..n_child].iter().rev(){stack.push((Tri{source:tri.source,v:*v},depth+1));}
            }prefix.push(result.len()*3);
        }
        // Gather original raw tuples (no rounding of authored corners);
        // generated tuples are interpolated directly from source corners.
        let mut gather=Vec::with_capacity(result.len()*3);
        for tri in &result{for v in tri.v{let k=v.w.iter().position(|&x|x==1.0).unwrap_or(0);gather.push(tri.source[k]);}}
        let mut out=BufferGeometryData::new();
        for (name,attr) in &g.attributes{
            let mut dst=attr.gather(&gather)?;
            for (i,tri) in result.iter().enumerate(){for (k,v) in tri.v.iter().enumerate(){
                if v.w.contains(&1.0){continue;}
                let at=i*3+k;
                for j in 0..attr.item_size(){
                    let value=if name=="position"{v.p[j]}else{
                        let mut sum=0.0;
                        for l in 0..3{sum+=v.w[l]*attr.get_component(tri.source[l] as usize,j)?;}sum
                    };
                    if !value.is_finite(){return Err(AttributeError::InvalidValue);}
                    dst.set_component(at,j,value)?;
                }
            }}
            out.set_attribute(name.clone(),dst)?;
        }
        out.draw_range=DrawRange{start:0,count:None};
        out.groups=g.groups.iter().map(|x|GeometryGroup{start:prefix[x.start/3],count:prefix[(x.start+x.count)/3]-prefix[x.start/3],material_index:x.material_index}).collect();
        out.validate()?;
        // Report after scalar conversion, not solely from the ideal f64 work
        // triangles; a tight threshold can be affected by f32 rounding.
        let p=out.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
        let mut remaining=0;
        for i in (0..result.len()*3).step_by(3){
            let a=position(p,i)?;let b=position(p,i+1)?;let c=position(p,i+2)?;
            if [length(a,b),length(b,c),length(c,a)].iter().any(|&x|x>self.max_edge_length){remaining+=1;}
        }
        Ok(TessellationResult{geometry:out,original_triangles:count/3,output_triangles:result.len(),remaining_long_triangles:remaining})
    }
}

/// Native sharp-edge vertex splitter, based on geometric face normals and
/// edge-connected smooth fans rather than a global positional normal average.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct EdgeSplitModifier{pub weld_tolerance:f64}
impl Default for EdgeSplitModifier{fn default()->Self{Self{weld_tolerance:1e-4}}}
impl EdgeSplitModifier{
    pub fn new()->Self{Self::default()}
    pub fn modify(&self,g:&BufferGeometryData,cut_off_angle:f64,try_keep_normals:bool)->Result<BufferGeometryData,AttributeError>{
        g.validate()?;
        if !(0.0..=std::f64::consts::PI).contains(&cut_off_angle)||!self.weld_tolerance.is_finite()||self.weld_tolerance<=0.0{return Err(AttributeError::InvalidValue);}
        if g.has_attribute("tangent")||!g.morph_attributes.is_empty(){return Err(AttributeError::UnsupportedLegacy);}
        let had_normal=g.has_attribute("normal");
        let mut base=g.clone();
        let was_indexed=base.index.is_some();
        if !was_indexed{
            // Normals are not weld keys for a newly split nonindexed mesh.
            base.delete_attribute("normal");
            base=crate::merge_vertices(&base,self.weld_tolerance)?;
        }
        let source=base.index.as_ref().ok_or(AttributeError::InvalidLayout)?;
        let count=source.len();let vertices=base.vertex_count()?;
        if count==0||count%3!=0||count>1_000_000||base.draw_range.start!=0||base.draw_range.count.is_some_and(|n|n!=count)||base.groups.iter().any(|x|x.start%3!=0||x.count%3!=0){return Err(AttributeError::InvalidLayout);}
        let positions=base.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
        let mut face_area=Vec::with_capacity(count/3);
        let mut face_unit=Vec::with_capacity(count/3);
        for corners in source.chunks_exact(3){
            let a=position(positions,corners[0] as usize)?;let b=position(positions,corners[1] as usize)?;let c=position(positions,corners[2] as usize)?;
            // Cap f64 coordinates before differences/cross accumulation.
            if a.into_iter().chain(b).chain(c).any(|p|p.abs()>1e147){return Err(AttributeError::InvalidValue);}
            let u:[f64;3]=std::array::from_fn(|i|b[i]-a[i]);let v:[f64;3]=std::array::from_fn(|i|c[i]-a[i]);
            let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
            let size=n[0].hypot(n[1]).hypot(n[2]);if !size.is_finite()||size==0.0{return Err(AttributeError::InvalidValue);}
            face_area.push(n);face_unit.push(n.map(|x|x/size));
        }
        struct Union{parent:Vec<usize>,size:Vec<usize>}
        impl Union{
            fn root(&mut self,mut n:usize)->usize{
                while self.parent[n]!=n{let p=self.parent[n];self.parent[n]=self.parent[p];n=self.parent[n];}n
            }
            fn join(&mut self,a:usize,b:usize){let(mut a,mut b)=(self.root(a),self.root(b));if a==b{return;}if self.size[a]<self.size[b]{std::mem::swap(&mut a,&mut b);}
                self.parent[b]=a;self.size[a]+=self.size[b];
            }
        }
        let mut sets=Union{parent:(0..count).collect(),size:vec![1;count]};
        let mut pending=std::collections::HashMap::<(u32,u32),std::collections::VecDeque<usize>>::new();
        let next=|i:usize|i/3*3+(i+1)%3;
        let cutoff=cut_off_angle.cos();
        for corner in 0..count{
            let a=source[corner];let b=source[next(corner)];if a==b{return Err(AttributeError::InvalidValue);}
            // Pair opposite halfedges once, including nonmanifold edges.
            if let Some(other)=pending.get_mut(&(b,a)).and_then(std::collections::VecDeque::pop_front){
                let x=face_unit[corner/3];let y=face_unit[other/3];
                let cosine=x.into_iter().zip(y).map(|(a,b)|a*b).sum::<f64>().clamp(-1.0,1.0);
                if cosine>=cutoff{sets.join(corner,next(other));sets.join(next(corner),other);}
            }else{pending.entry((a,b)).or_default().push_back(corner);}
        }
        drop(pending);
        // First fan of an authored vertex retains its original index; later
        // fans append exact raw copies. Unreferenced attributes stay intact.
        let stride=base.attributes.values().try_fold(if had_normal&&!base.has_attribute("normal"){3}else{0usize},|n,a|n.checked_add(a.item_size()).ok_or(AttributeError::Limit))?;
        let limit=(16_777_216usize-count)/stride.max(1);
        if vertices>limit{return Err(AttributeError::Limit);}
        let mut gather=(0..vertices as u32).collect::<Vec<_>>();
        let mut first=vec![false;vertices];let mut split=vec![false;vertices];let mut roots=vec![None;count];let mut indices=Vec::with_capacity(count);
        for (i,&vertex) in source.iter().enumerate(){
            let root=sets.root(i);let at=vertex as usize;
            let mapped=if let Some(index)=roots[root]{index}else{
                let index=if first[at]{if gather.len()>=limit{return Err(AttributeError::Limit);}let n=gather.len() as u32;gather.push(vertex);split[at]=true;n}else{first[at]=true;vertex};
                roots[root]=Some(index);index
            };indices.push(mapped);
        }
        let mut out=BufferGeometryData::new();
        for (name,a) in &base.attributes{if name!="normal"{out.set_attribute(name.clone(),a.gather(&gather)?)?;}}
        // Match source addon: if input lacks normals, only split topology.
        if had_normal{
            let mut sums=vec![[0.0f64;3];gather.len()];
            for (i,&x) in indices.iter().enumerate(){for (s,a) in sums[x as usize].iter_mut().zip(face_area[i/3]){*s+=a;}}
            let mut normals=if let Some(a)=base.get_attribute("normal"){
                if a.item_size()!=3{return Err(AttributeError::InvalidLayout);}a.gather(&gather)?
            }else{AttributeData::F32(crate::BufferAttribute::new(vec![0.0;gather.len()*3],3,false)?)};
            for (i,v) in sums.into_iter().enumerate(){
                // Only unsplit original indexed vertices keep authored raw
                // normals; duplicated fans receive new area-weighted normals.
                if try_keep_normals&&was_indexed&&!split[gather[i] as usize]{continue;}
                let size=v[0].hypot(v[1]).hypot(v[2]);
                let n=if size==0.0{if first[gather[i] as usize]{return Err(AttributeError::InvalidValue);}else{[0.0;3]}}else{v.map(|x|x/size)};
                for (j,x) in n.into_iter().enumerate(){normals.set_component(i,j,x)?;}
            }
            out.set_attribute("normal",normals)?;
        }
        out.index=Some(indices);out.groups=base.groups;out.draw_range=base.draw_range;
        out.validate()?;Ok(out)
    }
}
