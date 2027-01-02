//! Local mesh surface distribution for ordinary modeling/asset placement.
//! Pinned Three.js r188 examples/jsm/math/MeshSurfaceSampler.js.
//! Native explicit RNG, borrowed immutable geometry, bounded f64 distribution.
use crate::{AttributeData,AttributeError,BufferGeometryData,Color,Vector2,Vector3};

const MAX_FACES:usize=1_000_000;
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SurfaceSample{
    pub face_index:usize,pub vertex_indices:[u32;3],pub barycentric:[f64;3],
    pub position:Vector3,pub normal:Vector3,pub color:Option<Color>,pub alpha:Option<f32>,pub uv:Option<Vector2>,
}
/// One-time O(n) build, O(log n) face lookup, constant-space per sample.
/// The borrowed geometry cannot be changed while this distribution exists.
/// Samples are local-space positions; transforms are explicitly caller-owned.
#[derive(Debug)]
pub struct MeshSurfaceSampler<'a>{
    geometry:&'a BufferGeometryData,weight_name:Option<String>,
    distribution:Vec<(f64,usize)>,total:f64,
}
fn point(a:&AttributeData,i:usize)->Result<[f64;3],AttributeError>{Ok([a.get_component(i,0)?,a.get_component(i,1)?,a.get_component(i,2)?])}
fn cross(a:[f64;3],b:[f64;3])->[f64;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn length(a:[f64;3])->f64{let scale=a.iter().fold(0.0f64,|m,&v|m.max(v.abs()));if scale==0.0{return 0.0;}if !scale.is_finite(){return f64::INFINITY;}let x=a.map(|v|v/scale);(x.iter().map(|v|v*v).sum::<f64>()).sqrt()*scale}
fn face_cross(a:[f64;3],b:[f64;3],c:[f64;3])->Result<([f64;3],f64),AttributeError>{
    let x=std::array::from_fn::<_,3,_>(|i|b[i]-a[i]);let y=std::array::from_fn::<_,3,_>(|i|c[i]-a[i]);
    if x.iter().chain(&y).any(|v|!v.is_finite()){return Err(AttributeError::InvalidValue);}
    let scale=x.iter().chain(&y).fold(0.0f64,|s,&v|s.max(v.abs()));
    if scale==0.0{return Ok(([0.0;3],0.0));}
    let n=cross(x.map(|v|v/scale),y.map(|v|v/scale));let d=length(n);
    if d==0.0{return Ok(([0.0;3],0.0));}
    let area=(d*0.5*scale)*scale;if !area.is_finite()||area==0.0{return Err(AttributeError::InvalidValue);}
    Ok((n.map(|v|v/d),area))
}
fn value3(v:[f64;3])->Result<Vector3,AttributeError>{let p=Vector3::new(v[0]as f32,v[1]as f32,v[2]as f32);if !p.is_finite(){return Err(AttributeError::InvalidValue);}Ok(p)}
fn unit(v:[f64;3])->Result<Vector3,AttributeError>{
    let scale=v.iter().fold(0.0f64,|m,&v|m.max(v.abs()));if !scale.is_finite()||scale==0.0{return Err(AttributeError::InvalidValue);}
    let q=v.map(|v|v/scale);let d=length(q);value3(q.map(|x|x/d))
}
impl<'a> MeshSurfaceSampler<'a>{
    pub fn new(geometry:&'a BufferGeometryData)->Self{Self{geometry,weight_name:None,distribution:Vec::new(),total:0.0}}
    #[doc(alias="setWeightAttribute")]
    pub fn set_weight_attribute(&mut self,name:Option<&str>)->Result<&mut Self,AttributeError>{
        if let Some(name)=name{if name.is_empty()||name.len()>1024||!self.geometry.has_attribute(name){return Err(AttributeError::InvalidLayout);}}
        self.weight_name=name.map(str::to_owned);self.distribution.clear();self.total=0.0;Ok(self)
    }
    fn indices(&self,face:usize)->Result<[u32;3],AttributeError>{
        let start=face.checked_mul(3).ok_or(AttributeError::Limit)?;
        let end=start.checked_add(3).ok_or(AttributeError::Limit)?;
        if let Some(index)=&self.geometry.index{
            let ids=index.get(start..end).ok_or(AttributeError::OutOfBounds)?;Ok([ids[0],ids[1],ids[2]])
        }else if end<=self.geometry.vertex_count()?{Ok([start as u32,start as u32+1,start as u32+2])}else{Err(AttributeError::OutOfBounds)}
    }
    /// Only a complete triangle draw is admitted, as in the original sampler's
    /// whole-mesh contract. Use an explicit geometry extraction before sampling
    /// subsets. Faces of zero area or zero total weight are omitted.
    pub fn build(&mut self)->Result<&mut Self,AttributeError>{
        let g=self.geometry;g.validate()?;
        if !g.morph_attributes.is_empty(){return Err(AttributeError::UnsupportedLegacy);}
        let count=g.index.as_ref().map_or(g.vertex_count()?,Vec::len);
        if count==0||count%3!=0||count/3>MAX_FACES||g.draw_range.start!=0||g.draw_range.count.is_some_and(|n|n!=count){return Err(AttributeError::InvalidLayout);}
        let p=g.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
        if g.get_attribute("normal").is_some_and(|a|a.item_size()!=3)||g.get_attribute("color").is_some_and(|a|!matches!(a.item_size(),3|4))||g.get_attribute("uv").is_some_and(|a|a.item_size()!=2){return Err(AttributeError::InvalidLayout);}
        let weights=if let Some(name)=&self.weight_name{Some(g.get_attribute(name).ok_or(AttributeError::InvalidLayout)?)}else{None};
        let mut dist=Vec::with_capacity(count/3);let mut total=0.0;let mut compensation=0.0;
        for face in 0..count/3{
            let [a,b,c]=self.indices(face)?.map(|i|i as usize);let (_,area)=face_cross(point(p,a)?,point(p,b)?,point(p,c)?)?;
            let weight=if let Some(w)=weights{
                let mut sum=0.0;for i in [a,b,c]{let v=w.get_component(i,0)?;if !v.is_finite()||v<0.0{return Err(AttributeError::InvalidValue);}sum+=v;}
                sum
            }else{1.0};
            let mass=area*weight;
            if !mass.is_finite()||mass<0.0{return Err(AttributeError::InvalidValue);}
            if mass==0.0{if area>0.0&&weight>0.0{return Err(AttributeError::InvalidValue);}continue;}
            // Compensated cumulative sum. Refuse a weight that becomes
            // unrepresentable in the distribution rather than silently omit it.
            let corrected=mass-compensation;let next=total+corrected;
            if !next.is_finite()||next<=total{return Err(AttributeError::InvalidValue);}
            compensation=(next-total)-corrected;total=next;dist.push((total,face));
        }
        if dist.is_empty(){return Err(AttributeError::InvalidValue);}
        self.distribution=dist;self.total=total;Ok(self)
    }
    pub fn total_weight(&self)->Option<f64>{(self.total>0.0).then_some(self.total)}
    pub fn positive_face_count(&self)->usize{self.distribution.len()}
    /// Native explicit random variates in [0,1); no process-global random state.
    pub fn sample(&self,face_random:f64,u:f64,v:f64)->Result<SurfaceSample,AttributeError>{
        if !face_random.is_finite()||!(0.0..1.0).contains(&face_random)||self.distribution.is_empty(){return Err(AttributeError::InvalidValue);}
        let target=face_random*self.total;
        let i=self.distribution.partition_point(|(weight,_)|*weight<=target).min(self.distribution.len()-1);
        self.sample_face(self.distribution[i].1,u,v)
    }
    pub fn sample_with(&self,mut random:impl FnMut()->f64)->Result<SurfaceSample,AttributeError>{self.sample(random(),random(),random())}
    pub fn sample_face(&self,face_index:usize,mut u:f64,mut v:f64)->Result<SurfaceSample,AttributeError>{
        if self.distribution.is_empty()||!u.is_finite()||!v.is_finite()||!(0.0..1.0).contains(&u)||!(0.0..1.0).contains(&v){return Err(AttributeError::InvalidValue);}
        if u+v>1.0{u=1.0-u;v=1.0-v;}
        let barycentric=[u,v,(1.0-u-v).max(0.0)];
        let ids=self.indices(face_index)?;let a=ids[0]as usize;let b=ids[1]as usize;let c=ids[2]as usize;
        let p=self.geometry.get_attribute("position").ok_or(AttributeError::MissingPosition)?;
        let (face_normal,area)=face_cross(point(p,a)?,point(p,b)?,point(p,c)?)?;if area==0.0{return Err(AttributeError::InvalidValue);}
        let interpolate=|attribute:&AttributeData,i:usize|->Result<f64,AttributeError>{
            let v=attribute.get_component(a,i)?*barycentric[0]+attribute.get_component(b,i)?*barycentric[1]+attribute.get_component(c,i)?*barycentric[2];
            if !v.is_finite(){return Err(AttributeError::InvalidValue);}Ok(v)
        };
        let tuple=|a:&AttributeData|->Result<[f64;3],AttributeError>{Ok([interpolate(a,0)?,interpolate(a,1)?,interpolate(a,2)?])};
        let position=value3(tuple(p)?)?;
        let normal=if let Some(n)=self.geometry.get_attribute("normal"){unit(tuple(n)?)?}else{value3(face_normal)?};
        let (color,alpha)=if let Some(c)=self.geometry.get_attribute("color"){
            let v=value3(tuple(c)?)?;let alpha=if c.item_size()==4{let x=interpolate(c,3)?as f32;if !x.is_finite(){return Err(AttributeError::InvalidValue);}Some(x)}else{None};
            (Some(Color::linear(v.x,v.y,v.z)),alpha)
        }else{(None,None)};
        let uv=if let Some(uv)=self.geometry.get_attribute("uv"){
            let v=Vector2::new(interpolate(uv,0)? as f32,interpolate(uv,1)? as f32);if !v.is_finite(){return Err(AttributeError::InvalidValue);}Some(v)
        }else{None};
        Ok(SurfaceSample{face_index,vertex_indices:ids,barycentric,position,normal,color,alpha,uv})
    }
}
