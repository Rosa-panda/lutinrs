//! Game Boolean regression on the repository's original procedural models.
//! cargo run --release -p lutinrs-three --example boolean_model_suite
use lutinrs_three::*;
#[allow(dead_code)]
#[path="model.rs"]
mod original_models;
use std::{collections::BTreeMap,time::Instant};
struct Random(u64);
impl Random{
    fn next(&mut self)->f32{self.0=self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);((self.0>>40)as u32 as f32)/16777216.0}
    fn range(&mut self,a:f32,b:f32)->f32{a+(b-a)*self.next()}
}
fn volume(g:&BufferGeometry)->f64{
    g.indices.chunks_exact(3).map(|t|{
        let [a,b,c]=[g.positions[t[0]as usize],g.positions[t[1]as usize],g.positions[t[2]as usize]].map(|p|p.to_array().map(f64::from));
        (a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6.
    }).sum()
}
fn extract(mut scene:Scene,name:&str)->BufferGeometry{
    let Some(Node::Mesh(mesh))=scene.find_named_mut(name)else{panic!("missing original model {name}")};
    let mut g=mesh.geometry.clone();g.apply_matrix4(mesh.object.local_matrix().unwrap()).unwrap();g
}
fn run(name:&str,g:&BufferGeometry,seed:u64,radius:[f32;2],n:usize)->bool{
    let start=Instant::now();let mut rng=Random(seed);let mut ok=0;let mut failures=BTreeMap::new();let base=volume(g);
    let info=g.topology_report().unwrap();println!("MODEL {name} triangles={} closed={} volume={base:.10} seed={seed:#x}",g.indices.len()/3,info.is_closed());
    if !info.is_closed()||!base.is_finite()||base<=0.0{return false;}
    for case in 0..n{
        let face=(rng.next()*(g.indices.len()/3) as f32) as usize;
        let tri=&g.indices[face*3..face*3+3];
        let [a,b,c]=[g.positions[tri[0]as usize],g.positions[tri[1]as usize],g.positions[tri[2]as usize]];
        let cross=(b-a).cross(c-a);let normal=cross/cross.length();
        // Uniform barycentrics in this selected source triangle, then
        // radius-scaled normal offset. Every cut intersects the surface.
        let u=rng.next().sqrt();let v=rng.next();let center=a*(1.0-u)+b*(u*(1.0-v))+c*(u*v);
        let radius=rng.range(radius[0],radius[1]);let center=center+normal*radius*rng.range(-0.2,0.5);
        let mut cutter:BufferGeometry=SphereGeometry::new(radius,16,8).into();cutter.rotate_x(rng.range(-0.7,0.7)).unwrap().rotate_y(rng.range(-0.7,0.7)).unwrap().translate(center.x,center.y,center.z).unwrap();
        let t=Instant::now();
        match g.boolean_with(&cutter,MeshBooleanOperation::Difference,MeshBooleanOptions::default()){
            Ok(result)=>{
                if let Some(m)=result.mesh{
                    let v=volume(&m.geometry);
                    if m.geometry.topology_report().unwrap().is_closed()&&v.is_finite()&&v>0.&&v<base{
                        ok+=1;println!("MODEL {name} case={case} OK face={face} center={center:?} r={radius} triangles={} removed={:.10} work={} exact={} near={} elapsed={:?}",m.geometry.indices.len()/3,base-v,result.stats.work,result.stats.quantized_edge_collapses,result.stats.rounding_near_edge_collapses,t.elapsed());continue;
                    }
                }
                *failures.entry("invalid output".to_owned()).or_insert(0)+=1;
                println!("MODEL {name} case={case} INVALID face={face} center={center:?} r={radius}");
            }
            Err(e)=>{*failures.entry(format!("{e:?}")).or_insert(0)+=1;println!("MODEL {name} case={case} ERR {e:?} face={face} center={center:?} r={radius} elapsed={:?}",t.elapsed());}
        }
    }
    println!("MODEL {name} success {ok}/{n} errors={failures:?} elapsed={:?}",start.elapsed());ok*100>=n*95
}
fn main(){
    let mode=std::env::args().nth(1).unwrap_or_else(||"all".into());
    let n=std::env::args().nth(2).and_then(|s|s.parse().ok()).unwrap_or(40usize);assert!((1..=100).contains(&n));
    let mut ok=true;
    if mode=="all"||mode=="fox"{ok&=run("fox_body",&extract(original_models::fox().unwrap(),"fur"),0x78ad2212,[0.08,0.18],n);}
    if mode=="all"||mode=="tree"{let scene=original_models::tree().unwrap();ok&=run("tree_leaves",&extract(scene.clone(),"leaf"),0x78ad2213,[0.12,0.25],n);ok&=run("tree_trunk",&extract(scene,"wood"),0x78ad2214,[0.05,0.15],n);}
    if mode=="all"||mode=="vase"{ok&=run("vase",&extract(original_models::desk_study().unwrap(),"vase"),0x78ad2215,[0.07,0.15],n);}
    if !ok{std::process::exit(1);}
}
