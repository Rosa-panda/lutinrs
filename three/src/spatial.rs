//! Portable triangle BVH for modeling queries, CPU shadow rays and visibility.
//! Median split and finite affine geometry. No external dependencies.
use crate::{Box3,MathError,Ray,Triangle,Vector3};

#[derive(Clone,Copy,Debug,PartialEq)]
struct Node{bounds:Box3,start:usize,count:usize,children:Option<[usize;2]>}
#[derive(Clone,Debug,Default,PartialEq)]
pub struct TriangleBvh{triangles:Vec<Triangle>,order:Vec<usize>,nodes:Vec<Node>}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct SpatialHit{pub triangle_index:usize,pub distance:f32,pub point:Vector3}
impl TriangleBvh{
    pub fn new(triangles:Vec<Triangle>)->Result<Self,MathError>{
        if triangles.len()>1_000_000{return Err(MathError::InvalidParameter);}
        for tri in &triangles{
            if !tri.a.is_finite()||!tri.b.is_finite()||!tri.c.is_finite()||tri.normal()==Vector3::ZERO{return Err(MathError::InvalidParameter);}
        }
        let order=(0..triangles.len()).collect();let mut out=Self{triangles,order,nodes:Vec::new()};
        if !out.triangles.is_empty(){out.build(0,out.triangles.len());}
        Ok(out)
    }
    pub fn len(&self)->usize{self.triangles.len()}
    pub fn is_empty(&self)->bool{self.triangles.is_empty()}
    fn build(&mut self,start:usize,end:usize)->usize{
        let mut bounds=Box3::default();let mut centroids=Box3::default();
        for &i in &self.order[start..end]{let t=self.triangles[i];for v in [t.a,t.b,t.c]{bounds.expand_by_point(v);}centroids.expand_by_point(t.a*(1.0/3.0)+t.b*(1.0/3.0)+t.c*(1.0/3.0));}
        let node=self.nodes.len();self.nodes.push(Node{bounds,start,count:end-start,children:None});
        if end-start<=8{return node;}
        let span=centroids.max-centroids.min;let axis=if span.x>=span.y&&span.x>=span.z{0}else if span.y>=span.z{1}else{2};
        let tris=&self.triangles;
        let mid=start+(end-start)/2;
        self.order[start..end].select_nth_unstable_by(mid-start,|&a,&b|{
            let center=|i:usize|{let t=tris[i];let v=t.a*(1.0/3.0)+t.b*(1.0/3.0)+t.c*(1.0/3.0);v.to_array()[axis]};
            center(a).total_cmp(&center(b)).then(a.cmp(&b))
        });
        let left=self.build(start,mid);let right=self.build(mid,end);
        self.nodes[node].children=Some([left,right]);node
    }
    fn slab(bounds:Box3,ray:Ray,min:f32,max:f32)->Option<f32>{
        let mut lo=min;let mut hi=max;let a=bounds.min.to_array();let b=bounds.max.to_array();let o=ray.origin.to_array();let d=ray.direction.to_array();
        for i in 0..3{
            if d[i]==0.0{if o[i]<a[i]||o[i]>b[i]{return None;}}
            else{let t0=(a[i]-o[i])/d[i];let t1=(b[i]-o[i])/d[i];lo=lo.max(t0.min(t1));hi=hi.min(t0.max(t1));if hi<lo{return None;}}
        }Some(lo)
    }
    /// Nearest ray/triangle hit within a view-independent positive range.
    /// work_limit bounds node/triangle intersection work, not wall time.
    pub fn intersect(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize)->Result<Option<SpatialHit>,MathError>{Ok(self.query(ray,min_distance,max_distance,work_limit,false)?.0)}
    pub fn occluded(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize)->Result<bool,MathError>{Ok(self.query(ray,min_distance,max_distance,work_limit,true)?.0.is_some())}
    pub(crate) fn occluded_with_work(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize)->Result<(bool,usize),MathError>{let(hit,work)=self.query(ray,min_distance,max_distance,work_limit,true)?;Ok((hit.is_some(),work))}
    fn query(&self,ray:Ray,min_distance:f32,max_distance:f32,work_limit:usize,first:bool)->Result<(Option<SpatialHit>,usize),MathError>{
        if !ray.origin.is_finite()||!ray.direction.is_finite()||(ray.direction.length()-1.0).abs()>0.001||!min_distance.is_finite()||min_distance<0.0||max_distance.is_nan()||max_distance<min_distance||work_limit==0{return Err(MathError::InvalidParameter);}
        if self.nodes.is_empty(){return Ok((None,0));}
        let mut stack=[0usize;64];let mut n=1usize;let mut work=0usize;let mut closest=max_distance;let mut result=None;
        while n>0{
            n-=1;let index=stack[n];work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
            let node=self.nodes[index];if Self::slab(node.bounds,ray,min_distance,closest).is_none(){continue;}
            if let Some([a,b])=node.children{
                let left=Self::slab(self.nodes[a].bounds,ray,min_distance,closest);
                let right=Self::slab(self.nodes[b].bounds,ray,min_distance,closest);
                match(left,right){(Some(l),Some(r))=>{if n+2>stack.len(){return Err(MathError::InvalidParameter);}let(first,second)=if l<=r{(a,b)}else{(b,a)};stack[n]=second;stack[n+1]=first;n+=2;},(Some(_),None)=>{stack[n]=a;n+=1;},(None,Some(_))=>{stack[n]=b;n+=1;},_=>{}}
            }else{
                for &i in &self.order[node.start..node.start+node.count]{
                    work+=1;if work>work_limit{return Err(MathError::InvalidParameter);}
                    if let Some(point)=ray.intersect_triangle(self.triangles[i],false){
                        let distance=(point-ray.origin).dot(ray.direction);if distance>=min_distance&&distance<=closest{
                            let hit=SpatialHit{triangle_index:i,distance,point};if first{return Ok((Some(hit),work));}closest=distance;result=Some(hit);
                        }
                    }
                }
            }
        }
        Ok((result,work))
    }
}
