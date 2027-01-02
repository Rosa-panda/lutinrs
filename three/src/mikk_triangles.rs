//! Native triangle-corner tangent space using the Mikkelsen grouping and
//! projected angle-weighting rules. Independent Rust implementation; no
//! third-party source vendoring and no claim of bit-for-bit C parity.
//! Algorithm reference: Morten S. Mikkelsen, MikkTSpace,
//! https://github.com/mmikk/MikkTSpace/tree/3e895b49d05ea07e4c2133156cfa94369e19e409
//! and bevy_mikktspace 1.0.0 at 9de78a281bca0505142da521eb5152146da28656.
use std::collections::{HashMap,VecDeque};
use crate::{AttributeError,TangentSpaceGenerator};
type V=[f64;3];
fn dot(a:V,b:V)->f64{a.into_iter().zip(b).map(|(x,y)|x*y).sum()}
fn sub(a:V,b:V)->V{std::array::from_fn(|i|a[i]-b[i])}
fn scale(a:V,s:f64)->V{a.map(|x|x*s)}
fn unit(a:V)->V{let n=dot(a,a).sqrt();if n>0.0&&n.is_finite(){scale(a,1.0/n)}else{[0.0;3]}}
fn projected(a:V,n:V)->V{unit(sub(a,scale(n,dot(n,a))))}
fn bits(x:f32)->u32{if x==0.0{0}else{x.to_bits()}}
#[derive(Clone,Copy)]
struct Face{
    ids:[usize;3],valid_uv:bool,collapsed:bool,orientation:Option<bool>,
}
#[derive(Clone,Copy)]
struct Projected{s:V,t:V,angle:f64,valid:bool}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct MikkTriangleTangentSpace{
    /// Angular compatibility between both projected derivative directions.
    /// The reference default is 180 degrees.
    pub angular_threshold_degrees:f32,
}
impl Default for MikkTriangleTangentSpace{fn default()->Self{Self{angular_threshold_degrees:180.0}}}
impl TangentSpaceGenerator for MikkTriangleTangentSpace{
    fn generate(&self,positions:&[[f32;3]],normals:&[[f32;3]],uvs:&[[f32;2]])->Result<Vec<[f32;4]>,AttributeError>{
        let count=positions.len();
        if count==0||count%3!=0||normals.len()!=count||uvs.len()!=count{return Err(AttributeError::InvalidLayout);}
        if count>1_000_000{return Err(AttributeError::Limit);}
        if !self.angular_threshold_degrees.is_finite()||!(0.0..=180.0).contains(&self.angular_threshold_degrees)||positions.iter().flatten().chain(normals.iter().flatten()).chain(uvs.iter().flatten()).any(|x|!x.is_finite()){return Err(AttributeError::InvalidValue);}
        let n:Vec<V>=normals.iter().map(|a|unit(a.map(f64::from))).collect();
        if n.iter().any(|x|*x==[0.0;3]){return Err(AttributeError::InvalidValue);}
        // Canonical corner identity includes original (not normalized) normals.
        // Two identical isolated vertices are only eligible to share a tangent
        // if the incident faces are also connected by opposite directed edges.
        let mut ids=Vec::with_capacity(count);
        let mut weld=HashMap::<[u32;8],usize>::new();
        for i in 0..count{
            let [x,y,z]=positions[i];let [nx,ny,nz]=normals[i];let [u,v]=uvs[i];
            let key=[x,y,z,nx,ny,nz,u,v].map(bits);let id=*weld.entry(key).or_insert(i);ids.push(id);
        }
        drop(weld);
        let mut faces=Vec::with_capacity(count/3);
        let mut projected_corners=Vec::<Projected>::with_capacity(count);
        for i in (0..count).step_by(3){
            let p:[V;3]=std::array::from_fn(|j|positions[i+j].map(f64::from));
            let uv=std::array::from_fn::<_,3,_>(|j|uvs[i+j].map(f64::from));
            let a=sub(p[1],p[0]);let b=sub(p[2],p[0]);let du=[uv[1][0]-uv[0][0],uv[1][1]-uv[0][1]];let dv=[uv[2][0]-uv[0][0],uv[2][1]-uv[0][1]];
            let det=du[0]*dv[1]-du[1]*dv[0];let positive=det>0.0;
            let sign=if positive{1.0}else{-1.0};
            let s=unit(scale(sub(scale(a,dv[1]),scale(b,du[1])),sign));
            let t=unit(scale(sub(scale(b,du[0]),scale(a,dv[0])),sign));
            // Position-collapsed triangles are removed from adjacency and
            // resolved by equivalent corners after noncollapsed evaluation.
            let collapsed=p[0]==p[1]||p[1]==p[2]||p[0]==p[2];
            let valid_uv=!collapsed&&det!=0.0&&s!=[0.0;3]&&t!=[0.0;3];
            faces.push(Face{ids:[ids[i],ids[i+1],ids[i+2]],valid_uv,collapsed,orientation:valid_uv.then_some(positive)});
            for k in 0..3{
                let normal=n[i+k];let s=projected(s,normal);let t=projected(t,normal);
                let a=projected(sub(p[(k+1)%3],p[k]),normal);let b=projected(sub(p[(k+2)%3],p[k]),normal);
                let angle=dot(a,b).clamp(-1.0,1.0).acos();
                projected_corners.push(Projected{s,t,angle,valid:valid_uv});
            }
        }
        // Sort implicit directed edges by first occurrence per undirected pair
        // using FIFO buckets. Each edge has at most one opposite neighbor;
        // nonmanifold fans are deterministically paired, not all welded.
        let mut adjacent=vec![[None;3];faces.len()];
        let mut edges=HashMap::<(usize,usize),VecDeque<(usize,usize)>>::new();
        for (fi,face) in faces.iter().enumerate(){
            if face.collapsed{continue;}
            for k in 0..3{
                let a=face.ids[k];let b=face.ids[(k+1)%3];if a==b{continue;}
                if let Some((other,edge))=edges.get_mut(&(b,a)).and_then(VecDeque::pop_front){
                    adjacent[fi][k]=Some((other,edge));adjacent[other][edge]=Some((fi,k));
                }else{edges.entry((a,b)).or_default().push_back((fi,k));}
            }
        }
        drop(edges);
        // A corner belongs to one edge-connected orientation subgroup.
        // UV-singular faces inherit orientation once from the first group
        // reaching them; they do not add a directional contribution.
        let mut assigned=vec![false;count];let mut output=vec![None;count];
        let mut work=0usize;let limit=64_000_000usize;
        let threshold=f64::from(self.angular_threshold_degrees).to_radians().cos();
        for seed in 0..count{
            let sf=seed/3;if assigned[seed]||!faces[sf].valid_uv{continue;}
            let orient=faces[sf].orientation.expect("valid face");let id=ids[seed];
            let mut stack=vec![seed];let mut group=Vec::new();
            while let Some(c)=stack.pop(){
                let f=c/3;let k=c%3;
                if assigned[c]||ids[c]!=id{continue;}
                if faces[f].orientation.is_some_and(|o|o!=orient){continue;}
                faces[f].orientation=Some(orient);assigned[c]=true;group.push(c);
                // Edges touching this corner: the outgoing and incoming
                // arrows. Reverse order push gives a stable traversal.
                for edge in [(k+2)%3,k]{
                    if let Some((other,oe))=adjacent[f][edge]{
                        let target=if edge==k{(oe+1)%3}else{oe};stack.push(other*3+target);
                    }
                }
            }
            group.sort_unstable();
            // Reference subgroups are pairwise angular filters of the same
            // connected group, not transitive clustering by derivative angle.
            // Cache common member sets, while capping worst-case high-valence work.
            let mut cached=HashMap::<Vec<usize>,[f32;4]>::new();
            for &corner in &group{
                work=work.checked_add(group.len()).filter(|&v|v<=limit).ok_or(AttributeError::Limit)?;
                let p=projected_corners[corner];
                let members:Vec<usize>=group.iter().copied().filter(|&c|{
                    let q=projected_corners[c];q.valid&&(!p.valid||c==corner||(dot(p.s,q.s)>threshold&&dot(p.t,q.t)>threshold))
                }).collect();
                if let Some(&value)=cached.get(&members){output[corner]=Some(value);continue;}
                let mut sum=[0.0;3];
                for &c in &members{let p=projected_corners[c];for (x,s) in sum.iter_mut().zip(p.s){*x+=s*p.angle;}}
                let s=projected(sum,n[corner]);
                // The reference may return a zero or default tangent for
                // unusable parameterizations. Our checked geometry adapter
                // rejects them rather than inventing a normal-map basis.
                if s==[0.0;3]{return Err(AttributeError::InvalidValue);}
                let value=[s[0]as f32,s[1]as f32,s[2]as f32,if orient{1.0}else{-1.0}];
                output[corner]=Some(value);
                // A quadratic-sized cache is not necessary for high valence.
                if group.len()<=128{cached.insert(members,value);}
            }
        }
        // Recover position-collapsed corners from identical authored
        // position/normal/UV corners in the already-evaluated mesh.
        let mut existing=HashMap::<usize,[f32;4]>::new();
        for (i,&value) in output.iter().enumerate(){if let Some(v)=value{existing.entry(ids[i]).or_insert(v);}}
        for (i,value) in output.iter_mut().enumerate(){
            if value.is_none()&&faces[i/3].collapsed{*value=existing.get(&ids[i]).copied();}
        }
        output.into_iter().map(|x|x.ok_or(AttributeError::InvalidValue)).collect()
    }
}
