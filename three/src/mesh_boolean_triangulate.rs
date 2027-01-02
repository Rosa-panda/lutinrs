//! Finite constrained triangulation inside one source triangle.
//! A shared geometric-node registry owns vertex/edge/face contact identity;
//! this module never extends a segment beyond its endpoints. Point insertion
//! splits accepted edge fans, then each finite constraint replaces precisely
//! the strip of triangles it traverses with two bounded ear triangulations.
use super::{Nodes,MAX_FACE_FRAGMENTS,E};
use crate::mesh_boolean_predicates::{P,R,Triangle,Work,sub,cross,dot,orient2_value};
use std::collections::{BTreeMap,BTreeSet};

type Q=[f64;2];
type Face=[usize;3];
type Edge=(usize,usize);
fn edge(a:usize,b:usize)->Edge{(a.min(b),a.max(b))}
fn sub2(a:Q,b:Q)->Q{[a[0]-b[0],a[1]-b[1]]}
fn dot2(a:Q,b:Q)->f64{a[0]*b[0]+a[1]*b[1]}
fn dist2(a:Q,b:Q)->f64{let d=sub2(a,b);d[0].hypot(d[1])}
fn orient(a:Q,b:Q,c:Q)->f64{orient2_value(a,b,c)}
fn interpolate(a:Q,b:Q,t:f64)->Q{[a[0]+(b[0]-a[0])*t,a[1]+(b[1]-a[1])*t]}

struct Planar{
    coords:BTreeMap<usize,Q>,rounded:BTreeMap<usize,Q>,boundary:BTreeMap<usize,BTreeSet<Edge>>,faces:Vec<Face>,protected:BTreeSet<Edge>,tol:f64,
}
impl Planar{
    fn q(&self,id:usize)->Q{self.coords[&id]}
    fn side_id(&self,a:usize,b:usize,id:usize)->f64{
        if id==a||id==b{return 0.0;}
        if let (Some(x),Some(y),Some(z))=(self.boundary.get(&a),self.boundary.get(&b),self.boundary.get(&id)){
            if x.iter().any(|e|y.contains(e)&&z.contains(e)){return 0.0;}
        }
        orient(self.q(a),self.q(b),self.q(id))
    }
    fn triangle(&self,face:Face)->R<Face>{
        let [a,b,c]=face.map(|id|self.q(id));
        let area=orient(a,b,c);
        // Temporary triangulation is allowed to contain thin positive
        // faces; protected-edge improvement and final represented geometry
        // validation decide whether the output is usable.
        if !area.is_finite()||area<=0.0{return Err(E::Precision);}
        Ok(face)
    }
    fn insert(&mut self,id:usize,work:&mut Work)->R<()>{
        if self.faces.iter().any(|f|f.contains(&id)){return Ok(());}
        let mut candidate=None;
        for (i,&face) in self.faces.iter().enumerate(){
            work.take(1)?;
            let sides:[f64;3]=std::array::from_fn(|k|self.side_id(face[k],face[(k+1)%3],id));
            if sides.into_iter().all(|v|v>=0.0){
                let zeroes=sides.iter().filter(|&&v|v==0.0).count();
                if zeroes>1{return Err(E::Precision);}
                let on=sides.iter().position(|&v|v==0.0).map(|k|edge(face[k],face[(k+1)%3]));
                candidate=Some((i,on));break;
            }
        }
        let Some((i,on))=candidate else{return Err(E::Precision);};
        if let Some((a,b))=on{
            let mut next=Vec::with_capacity(self.faces.len()+2);
            for &face in &self.faces{
                work.take(1)?;
                if face.contains(&a)&&face.contains(&b){
                    let j=(0..3).find(|&j|edge(face[j],face[(j+1)%3])==(a,b)).ok_or(E::NonManifold)?;
                    let [u,v,w]=[face[j],face[(j+1)%3],face[(j+2)%3]];
                    next.push(self.triangle([u,id,w])?);next.push(self.triangle([id,v,w])?);
                }else{next.push(face);}
            }
            self.faces=next;
        }else{
            let [a,b,c]=self.faces[i];
            let next=[self.triangle([a,b,id])?,self.triangle([b,c,id])?,self.triangle([c,a,id])?];
            self.faces[i]=next[0];self.faces.extend_from_slice(&next[1..]);
        }
        if self.faces.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}
        Ok(())
    }
    fn has_edge(&self,e:Edge)->bool{
        self.faces.iter().any(|f|(0..3).any(|i|edge(f[i],f[(i+1)%3])==e))
    }
    fn constraint(&mut self,u:usize,v:usize,work:&mut Work)->R<()>{
        if u==v{return Ok(());}
        let a=self.q(u);let b=self.q(v);let delta=sub2(b,a);let den=dot2(delta,delta);
        if den<=self.tol*self.tol{return Err(E::Precision);}
        let mut split=vec![(0.0,u),(1.0,v)];
        work.take(self.coords.len())?;
        for (&id,&p) in &self.coords{
            if id==u||id==v{continue;}
            let t=dot2(sub2(p,a),delta)/den;
            if t>0.0&&t<1.0&&dist2(p,interpolate(a,b,t))<=self.tol{split.push((t,id));}
        }
        split.sort_unstable_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for pair in split.windows(2){self.constraint_piece(pair[0].1,pair[1].1,work)?;}
        Ok(())
    }
    /// Find the positive-length portion of a segment strictly inside a
    /// triangle. Points on a coincident existing edge do not remove faces.
    fn crosses(&self,face:Face,u:usize,v:usize)->bool{
        let (a,b)=(self.q(u),self.q(v));let(mut lo,mut hi)=(0.0f64,1.0f64);
        for k in 0..3{
            let (i,j)=(face[k],face[(k+1)%3]);let (p,q)=(self.q(i),self.q(j));
            // Endpoints known by topological identity have exactly zero
            // orientation on incident edges. Else use the represented
            // adaptive determinant, not the face insertion tolerance.
            let da=if i==u||j==u{0.0}else{orient(p,q,a)};
            let db=if i==v||j==v{0.0}else{orient(p,q,b)};
            if !da.is_finite()||!db.is_finite()||da<0.0&&db<0.0||da==0.0&&db==0.0{return false;}
            if da<0.0{lo=lo.max(da/(da-db));}
            if db<0.0{hi=hi.min(da/(da-db));}
        }
        hi-lo>64.0*f64::EPSILON
    }
    fn proper_cross(&self,u:usize,v:usize,a:usize,b:usize)->bool{
        if u==a||u==b||v==a||v==b{return false;}
        let signs=[orient(self.q(u),self.q(v),self.q(a)),orient(self.q(u),self.q(v),self.q(b)),orient(self.q(a),self.q(b),self.q(u)),orient(self.q(a),self.q(b),self.q(v))];
        let opposite=|a:f64,b:f64|(a<0.0&&b>0.0)||(a>0.0&&b<0.0);
        opposite(signs[0],signs[1])&&opposite(signs[2],signs[3])
    }
    // Remove only a diagonal truly crossed by the segment. This avoids
    // cavity strips enclosing unrelated protected edges around a concave fan.
    fn flip_towards(&mut self,u:usize,v:usize,work:&mut Work)->R<bool>{
        let mut edges=BTreeMap::<Edge,Vec<(usize,usize,usize,usize)>>::new();
        work.take(self.faces.len().checked_mul(3).ok_or(E::Limit)?)?;
        for (i,f) in self.faces.iter().enumerate(){for k in 0..3{let(a,b,c)=(f[k],f[(k+1)%3],f[(k+2)%3]);edges.entry(edge(a,b)).or_default().push((i,a,b,c));}}
        for (&key,faces) in &edges{
            if !self.proper_cross(u,v,key.0,key.1)||self.protected.contains(&key)||faces.len()!=2{continue;}
            let (i,a,b,c)=faces[0];let(j,bb,aa,d)=faces[1];
            if a!=aa||b!=bb||c==d||edges.contains_key(&edge(c,d))||self.proper_cross(u,v,c,d){continue;}
            if let(Ok(x),Ok(y))=(self.triangle([c,d,b]),self.triangle([d,c,a])){
                self.faces[i]=x;self.faces[j]=y;return Ok(true);
            }
        }
        Ok(false)
    }
    fn constraint_piece(&mut self,u:usize,v:usize,work:&mut Work)->R<()>{
        let target=edge(u,v);
        if self.has_edge(target){self.protected.insert(target);return Ok(());}
        work.take(self.faces.len())?;
        let before=self.faces.clone();
        match self.cavity(u,v,work){
            Ok(())=>return Ok(()),
            Err(E::Precision)|Err(E::NonManifold)=>self.faces=before,
            Err(e)=>return Err(e),
        }
        for _ in 0..self.faces.len(){
            if self.has_edge(target){self.protected.insert(target);return Ok(());}
            if !self.flip_towards(u,v,work)?{break;}
        }
        self.cavity(u,v,work)
    }
    fn cavity(&mut self,u:usize,v:usize,work:&mut Work)->R<()>{
        let target=edge(u,v);if self.has_edge(target){self.protected.insert(target);return Ok(());}
        let mut removed=Vec::new();
        work.take(self.faces.len())?;
        for (i,&face) in self.faces.iter().enumerate(){if self.crosses(face,u,v){removed.push(i);}
        }
        if removed.is_empty(){return Err(E::Precision);}
        let mut boundary=BTreeMap::<Edge,(usize,usize,u8)>::new();
        for &i in &removed{
            for k in 0..3{
                let a=self.faces[i][k];let b=self.faces[i][(k+1)%3];let key=edge(a,b);
                if let Some(e)=boundary.get_mut(&key){
                    if e.0!=b||e.1!=a||e.2!=1||self.protected.contains(&key){return Err(E::Precision);}
                    e.2=2;
                }else{boundary.insert(key,(a,b,1));}
            }
        }
        let mut next=BTreeMap::new();let mut incoming=BTreeSet::new();
        for (a,b,count) in boundary.into_values(){
            if count==1&&(next.insert(a,b).is_some()||!incoming.insert(b)){return Err(E::NonManifold);}
        }
        if !next.contains_key(&u)||!next.contains_key(&v)||next.len()!=incoming.len(){return Err(E::Precision);}
        let mut ring=vec![u];let mut cur=u;
        for _ in 0..next.len(){
            cur=*next.get(&cur).ok_or(E::NonManifold)?;
            if cur==u{break;}
            ring.push(cur);
        }
        if cur!=u||ring.len()!=next.len(){return Err(E::NonManifold);}
        let cut=ring.iter().position(|&id|id==v).ok_or(E::Precision)?;
        // Retain nodes enclosed by the removed cavity, not just its ring.
        let ring_nodes=ring.iter().copied().collect::<BTreeSet<_>>();
        let interior=removed.iter().flat_map(|&i|self.faces[i]).filter(|id|!ring_nodes.contains(id)).collect::<BTreeSet<_>>();
        let first=ring[..=cut].to_vec();let mut second=ring[cut..].to_vec();second.push(u);
        let mut replacement=self.ears(first,work)?;replacement.extend(self.ears(second,work)?);
        let removed=removed.into_iter().collect::<BTreeSet<_>>();
        let mut faces=Vec::with_capacity(self.faces.len()+replacement.len());
        for (i,&face) in self.faces.iter().enumerate(){if !removed.contains(&i){faces.push(face);}}
        faces.extend(replacement);if faces.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}
        self.faces=faces;
        for id in interior{self.insert(id,work)?;}
        if !self.has_edge(target){return Err(E::Precision);}
        self.protected.insert(target);Ok(())
    }
    fn quality(&self,face:Face,nodes:&Nodes,normal:P)->f64{
        // A sliver may still project positively after f32 rounding while
        // its 3D orientation reverses. Prefer a valid unprotected diagonal
        // over any such face, even if its projected quality looks worse.
        let [p,q,r]=face.map(|id|sub(nodes.stored[id].to_array().map(f64::from),nodes.origin));
        if dot(cross(sub(q,p),sub(r,p)),normal)<=0.0{return f64::NEG_INFINITY;}
        let [a,b,c]=face.map(|id|self.rounded[&id]);
        let span=dist2(a,b).max(dist2(b,c)).max(dist2(c,a));
        if span==0.0{return f64::NEG_INFINITY;}
        orient(a,b,c)/(span*span)
    }
    /// Improve the rounded representation without changing any finite
    /// intersection edge or source boundary. A nonprotected diagonal lies
    /// wholly in one region of this source face, so an admissible flip
    /// preserves the partition while removing avoidable skinny ears.
    fn improve(&mut self,nodes:&Nodes,normal:P,work:&mut Work)->R<()> {
        let max_passes=self.faces.len().saturating_mul(4).min(MAX_FACE_FRAGMENTS);
        for _ in 0..max_passes{
            let mut edges=BTreeMap::<Edge,Vec<(usize,usize,usize,usize)>>::new();
            work.take(self.faces.len()*3)?;
            for (i,&face) in self.faces.iter().enumerate(){for j in 0..3{
                let(a,b,c)=(face[j],face[(j+1)%3],face[(j+2)%3]);
                edges.entry(edge(a,b)).or_default().push((i,a,b,c));
            }}
            let mut changed=false;
            for (e,adjacent) in edges{
                if self.protected.contains(&e){continue;}
                let [(i,a,b,c),(j,x,y,d)]=adjacent.as_slice()else{continue;};
                if a!=y||b!=x||c==d{continue;}
                work.take(1)?;
                // Old faces are [a,b,c] and [b,a,d], with opposite
                // vertices c,d. New diagonal is c-d; both new triangles
                // must remain positive in the original planar arrangement.
                let first=[*c,*d,*b];let second=[*d,*c,*a];
                if self.triangle(first).is_err()||self.triangle(second).is_err(){continue;}
                let before=self.quality(self.faces[*i],nodes,normal).min(self.quality(self.faces[*j],nodes,normal));
                let after=self.quality(first,nodes,normal).min(self.quality(second,nodes,normal));
                if after.is_finite()&&after>before+1e-12&&after>0.0{
                    self.faces[*i]=first;self.faces[*j]=second;changed=true;break;
                }
            }
            if !changed{break;}
        }
        Ok(())
    }
    fn ears(&self,mut ring:Vec<usize>,work:&mut Work)->R<Vec<Face>>{
        let mut out=Vec::new();
        if ring.len()<3{return Ok(out);}
        while ring.len()>3{
            let mut picked=None;
            for i in 0..ring.len(){
                work.take(1)?;
                let n=ring.len();let f=[ring[(i+n-1)%n],ring[i],ring[(i+1)%n]];
                if self.triangle(f).is_err(){continue;}
                let mut blocked=false;
                for &id in &ring{
                    if f.contains(&id){continue;}
                    work.take(1)?;
                    if (0..3).all(|k|self.side_id(f[k],f[(k+1)%3],id)>=0.0){blocked=true;break;}
                }
                if !blocked{picked=Some((i,f));break;}
            }
            let (i,f)=picked.ok_or(E::Precision)?;
            out.push(f);ring.remove(i);
        }
        out.push(self.triangle([ring[0],ring[1],ring[2]])?);Ok(out)
    }
}
pub(super) fn triangulate(face:Triangle,which:usize,original:[usize;3],points:&BTreeSet<usize>,segments:&BTreeSet<Edge>,nodes:&Nodes,work:&mut Work)->R<(Vec<Face>,BTreeSet<Edge>)>{
    if points.len()>MAX_FACE_FRAGMENTS||segments.len()>MAX_FACE_FRAGMENTS{return Err(E::Limit);}
    let axis=(0..3).max_by(|&a,&b|face.normal[a].abs().total_cmp(&face.normal[b].abs())).ok_or(E::Precision)?;
    let sign=if face.normal[axis]>0.0{1.0}else{-1.0};
    let project=|p:P|{let q=sub(p,face.p[0]);[q[(axis+1)%3],q[(axis+2)%3]*sign]};
    let mut coords=BTreeMap::new();let mut rounded=BTreeMap::new();
    for id in original.into_iter().chain(points.iter().copied()){
        coords.insert(id,project(nodes.points[id]));
        let p=nodes.stored[id];rounded.insert(id,project(sub(p.to_array().map(f64::from),nodes.origin)));
    }
    // Original mesh boundary membership is known from shared source-edge
    // identity. Align only these local projected points to the corresponding
    // edge; the global intersection position is not modified. Interior
    // constraints use adaptive orientation, not a distance-to-ear tolerance.
    let mut boundary=BTreeMap::<usize,BTreeSet<Edge>>::new();
    for k in 0..3{
        let j=(k+1)%3;let u=original[k];let v=original[j];let key=edge(u,v);
        boundary.entry(u).or_default().insert(key);boundary.entry(v).or_default().insert(key);
        if let Some(ids)=nodes.edge_points[which].get(&edge(face.ids[k],face.ids[j])){
            for &id in ids{
                if id==u||id==v||!coords.contains_key(&id){continue;}
                let a=coords[&u];let b=coords[&v];let d=sub2(b,a);
                let t=(dot2(sub2(coords[&id],a),d)/dot2(d,d)).clamp(0.0,1.0);
                coords.insert(id,interpolate(a,b,t));boundary.entry(id).or_default().insert(key);
            }
        }
    }
    let mut planar=Planar{coords,rounded,boundary,faces:vec![original],protected:BTreeSet::new(),tol:nodes.t.weld()};
    planar.triangle(original)?;
    // Insert all real endpoints before introducing any constraints. A
    // shared original edge point is thereby present on both source faces.
    for &id in points{planar.insert(id,work)?;}
    for &(u,v) in segments{planar.constraint(u,v,work)?;}
    planar.improve(nodes,face.normal,work)?;
    // Every protected segment must still be represented by a mesh edge.
    // Build the final set once, also bounding the additional linear work.
    work.take(planar.faces.len().checked_mul(3).ok_or(E::Limit)?)?;
    let edges=planar.faces.iter().flat_map(|f|(0..3).map(move |i|edge(f[i],f[(i+1)%3]))).collect::<BTreeSet<_>>();
    if !planar.protected.is_subset(&edges){return Err(E::Precision);}
    Ok((planar.faces,planar.protected))
}

