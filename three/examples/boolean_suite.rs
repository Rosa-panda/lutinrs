//! Deterministic synthetic finite mesh Boolean acceptance. No external assets.
//! Run: cargo run --release -p lutinrs-three --example boolean_suite -- all
use lutinrs_three::*;
use std::{collections::BTreeMap,time::Instant};

fn volume(g:&BufferGeometry)->f64{
    g.indices.chunks_exact(3).map(|t|{
        let [a,b,c]=[g.positions[t[0]as usize],g.positions[t[1]as usize],g.positions[t[2]as usize]].map(|p|[p.x as f64,p.y as f64,p.z as f64]);
        (a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6.0
    }).sum()
}
fn shape(kind:usize)->BufferGeometry{match kind{
    0=>BoxGeometry::new(1.,1.,1.).into(),
    1=>SphereGeometry::new(0.68,16,10).into(),
    2=>CylinderGeometry::new(0.6,0.6,1.,16,2,false).into(),
    _=>TorusGeometry::new(0.56,0.24,10,20).into(),
}}
struct Random(u64);
impl Random{fn next(&mut self)->f32{self.0=self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);((self.0>>40)as u32 as f32)/16777216.0}fn range(&mut self,a:f32,b:f32)->f32{a+(b-a)*self.next()}}
const OPERATIONS:[MeshBooleanOperation;3]=[MeshBooleanOperation::Union,MeshBooleanOperation::Intersection,MeshBooleanOperation::Difference];
fn check(g:&BufferGeometry)->Result<f64,String>{
    let report=g.topology_report().map_err(|e|format!("topology:{e:?}"))?;
    if !report.is_closed(){return Err(format!("bad topology:{report:?}"));}
    let v=volume(g);if !v.is_finite()||v<=0.{return Err(format!("bad volume {v}"));}Ok(v)
}
struct Case{volumes:[Option<f64>;3],errors:[Option<String>;3],triangles:usize,collapses:usize,identity:Option<f64>}
fn run_case(a:&BufferGeometry,b:&BufferGeometry)->Case{
    let va=volume(a);let vb=volume(b);let mut out=Case{volumes:[None;3],errors:[None,None,None],triangles:0,collapses:0,identity:None};
    for (i,op) in OPERATIONS.into_iter().enumerate(){
        match a.boolean_with(b,op,MeshBooleanOptions::default()){
            Ok(r)=>{out.collapses+=r.stats.quantized_edge_collapses;
                if let Some(m)=r.mesh{match check(&m.geometry){Ok(v)=>{out.volumes[i]=Some(v);out.triangles+=m.geometry.indices.len()/3;},Err(e)=>out.errors[i]=Some(e)}}else{out.volumes[i]=Some(0.0);}
            }
            Err(e)=>out.errors[i]=Some(format!("{e:?}")),
        }
    }
    if let [Some(u),Some(i),Some(d)]=out.volumes{
        let error=(u+i-va-vb).abs().max((d+i-va).abs());
        let tolerance=1e-5*(va+vb).max(f64::MIN_POSITIVE);
        if error<=tolerance{out.identity=Some(error);}else{out.errors[0]=Some(format!("volume identity {error:e} > {tolerance:e}"));}
    }
    out
}
fn random_cases(n:usize)->bool{
    let mut rng=Random(0x7c5f_94c8_35da_b2a1);let start=Instant::now();let mut pass=true;
    for (kind,name) in ["box","sphere","cylinder","torus"].into_iter().enumerate(){
        let mut successes=0;let mut operations=[0usize;3];let mut errors=BTreeMap::<String,usize>::new();let mut max_identity=0f64;let mut triangles=0;let mut collapses=0;
        for index in 0..n{
            let mut a=shape(kind);let mut b=shape(kind);
            let angles=[rng.range(-1.2,1.2),rng.range(-1.2,1.2),rng.range(-1.2,1.2)];let other=[rng.range(-1.2,1.2),rng.range(-1.2,1.2),rng.range(-1.2,1.2)];let offset=[rng.range(0.15,0.75),rng.range(-0.55,0.55),rng.range(-0.55,0.55)];
            a.rotate_x(angles[0]).unwrap().rotate_y(angles[1]).unwrap().rotate_z(angles[2]).unwrap();b.rotate_x(other[0]).unwrap().rotate_y(other[1]).unwrap().rotate_z(other[2]).unwrap().translate(offset[0],offset[1],offset[2]).unwrap();
            let result=run_case(&a,&b);triangles+=result.triangles;collapses+=result.collapses;
            for i in 0..3{if let Some(error)=&result.errors[i]{eprintln!("{name} case={index} op={:?} angles={angles:?} other={other:?} offset={offset:?}: {error}",OPERATIONS[i]);*errors.entry(format!("{:?}:{error}",OPERATIONS[i])).or_default()+=1;}else if result.volumes[i].is_some(){operations[i]+=1;}}
            if let Some(e)=result.identity{successes+=1;max_identity=max_identity.max(e);}
        }
        println!("{name}: complete={successes}/{n}; operations union/intersection/difference={operations:?}; triangles={triangles}; quantized edge collapses={collapses}; max identity error={max_identity:e}; errors={errors:?}; elapsed={:?}",start.elapsed());
        pass&=successes*100>=n*99;
    }
    pass
}
fn cascade(n:usize,overlap:bool)->bool{
    let start=Instant::now();let mut g:BufferGeometry=BoxGeometry::new(8.,8.,8.).into();let mut last=volume(&g);let mut ok=0;let mut rng=Random(0x58af_d31b_92c0_aa17);let mut collapses=0;
    for i in 0..n{
        let radius=if overlap{0.55}else{0.45};let mut cutter:BufferGeometry=SphereGeometry::new(radius,16,10).into();
        let (x,y,z)=if overlap{
            cutter.rotate_x(rng.range(-0.35,0.35)).unwrap().rotate_y(rng.range(-0.35,0.35)).unwrap();
            (((i%8)as f32-3.5)*0.83+rng.range(-0.03,0.03),((i/8)as f32-2.0)*0.86+rng.range(-0.03,0.03),3.8+rng.range(-0.025,0.025))
        }else{((i%8)as f32-3.5,(i/8)as f32-2.0,3.82)};cutter.translate(x,y,z).unwrap();
        match g.boolean_with(&cutter,MeshBooleanOperation::Difference,MeshBooleanOptions::default()){
            Ok(r)=>{let Some(m)=r.mesh else{println!("cascade empty at {i}");break};let next=m.geometry;let Ok(v)=check(&next)else{println!("cascade invalid topology/volume at {i}");break;};if v>=last{println!("cascade volume did not decrease at {i}: {v}");break;}last=v;g=next;ok+=1;collapses+=r.stats.quantized_edge_collapses;println!("cascade overlap={overlap} {ok}/{n}: triangles={} volume={v:.8} work={} edge collapses={} near={} discarded conflicting slivers={}",g.indices.len()/3,r.stats.work,r.stats.quantized_edge_collapses,r.stats.rounding_near_edge_collapses,r.stats.discarded_conflicting_slivers);},
            Err(e)=>{println!("cascade error {i}: {e:?}");break;}
        }
    }println!("cascade overlap={overlap} success {ok}/{n}, edge collapses={collapses}, elapsed={:?}",start.elapsed());ok==n
}
fn dense()->bool{
    let a:BufferGeometry=SphereGeometry::new(1.,200,130).into();let mut b:BufferGeometry=SphereGeometry::new(0.24,16,10).into();b.translate(0.94,0.07,0.03).unwrap();let start=Instant::now();
    match a.boolean_with(&b,MeshBooleanOperation::Difference,MeshBooleanOptions::default()){
        Ok(r)=>{let Some(m)=r.mesh else{return false;};let valid=check(&m.geometry).is_ok_and(|v|v<volume(&a));println!("dense input={} cutter={} stats={:?} valid={valid} elapsed={:?}",a.indices.len()/3,b.indices.len()/3,r.stats,start.elapsed());valid}
        Err(e)=>{println!("dense failed: {e:?}");false}
    }
}
fn minimal()->bool{
    let mut a:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();a.rotate_x(0.4).unwrap().rotate_y(0.4).unwrap();let mut b:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();b.translate(0.5,0.45,0.4).unwrap();
    let r=run_case(&a,&b);println!("rotated box volumes={:?} identity={:?} errors={:?}",r.volumes,r.identity,r.errors);
    let boxg:BufferGeometry=BoxGeometry::new(2.,2.,2.).into();let mut sphere:BufferGeometry=SphereGeometry::new(0.75,24,12).into();sphere.translate(0.75,0.18,0.1).unwrap();
    let cut=boxg.boolean_with(&sphere,MeshBooleanOperation::Difference,MeshBooleanOptions::default());let valid=cut.as_ref().is_ok_and(|r|r.mesh.as_ref().is_some_and(|m|check(&m.geometry).is_ok()));println!("sphere cut valid={valid} stats={:?}",cut.map(|r|r.stats));
    // A different cutter touches the top box face at exactly one isolated
    // surface point; the result would pinch two boundary sheets at a point.
    let mut tangent:BufferGeometry=SphereGeometry::new(0.75,24,12).into();tangent.translate(0.75,0.25,0.1).unwrap();let rejected=boxg.boolean_with(&tangent,MeshBooleanOperation::Difference,MeshBooleanOptions::default()).is_err();println!("nonmanifold single-point tangent rejected={rejected}");
    r.identity.is_some()&&valid&&rejected
}
fn fixtures()->bool{
    let a:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();let mut ok=true;
    for (name,offset,size) in [("identical",[0.,0.,0.],1.),("disjoint",[1.8,0.,0.],1.),("face touch",[1.,0.,0.],1.),("coplanar overlap",[0.45,0.3,0.],1.),("nested",[0.1,0.,0.],0.5)]{
        let mut b:BufferGeometry=BoxGeometry::new(size,size,size).into();b.translate(offset[0],offset[1],offset[2]).unwrap();let r=run_case(&a,&b);println!("fixture {name}: volumes={:?} identity={:?} errors={:?}",r.volumes,r.identity,r.errors);ok&=r.identity.is_some();
    }ok
}
fn ground_cascade(elevated:bool)->bool{
    let mut total=0;
    for seed in 0..8u64{
        let start=Instant::now();let mut rng=Random(0x91e10da5c79e7b1du64.wrapping_add(seed.wrapping_mul(0x9e3779b97f4a7c15)));
        let mut current:BufferGeometry=BoxGeometry::new(4.,1.,4.).into();
        let mut last=volume(&current);let mut ok=0;let mut noops=0;let mut errors=BTreeMap::new();
        for step in 0..40{
            let radius=rng.range(0.25,0.5);let x=rng.range(-1.5,1.5);let z=rng.range(-1.5,1.5);
            let y=if elevated{0.53}else{0.5};let mut cutter:BufferGeometry=SphereGeometry::new(radius,16,8).into();cutter.translate(x,y,z).unwrap();
            let t=Instant::now();
            match current.boolean_with(&cutter,MeshBooleanOperation::Difference,MeshBooleanOptions::default()){
                Ok(r)=>{
                    if let Some(m)=r.mesh{
                        if let Ok(v)=check(&m.geometry){
                            if v<=last+1e-6{
                                if (last-v).abs()<=1e-8{noops+=1;}
                                last=v;current=m.geometry;ok+=1;
                                println!("ground elevated={elevated} seed={seed} step={step} OK r={radius:.8} x={x:.8} z={z:.8} triangles={} volume={v:.10} work={} exact={} near={} elapsed={:?}",current.indices.len()/3,r.stats.work,r.stats.quantized_edge_collapses,r.stats.rounding_near_edge_collapses,t.elapsed());
                                continue;
                            }
                        }
                    }
                    *errors.entry("invalid output".to_owned()).or_insert(0)+=1;
                    println!("ground elevated={elevated} seed={seed} step={step} INVALID r={radius:.8} x={x:.8} z={z:.8}");
                }
                Err(e)=>{*errors.entry(format!("{e:?}")).or_insert(0)+=1;println!("ground elevated={elevated} seed={seed} step={step} ERR {e:?} r={radius:.8} x={x:.8} z={z:.8} triangles={} volume={last:.10} elapsed={:?}",current.indices.len()/3,t.elapsed());}
            }
            // Keep the last validated public f32 mesh, never replace it with
            // rejected output, and count this exact attempted cut as failed.
        }
        total+=ok;println!("GROUND seed={seed} elevated={elevated} pass={ok}/40 noops={noops} errors={errors:?} elapsed={:?}",start.elapsed());
    }
    println!("GROUND total={total}/320 elevated={elevated}");
    total*100>=320*99
}
fn coplanar_holes()->bool{
    let a:BufferGeometry=BoxGeometry::new(1.,1.,1.).into();let mut passed=0;
    for n in 3..=64{
        let b:BufferGeometry=CylinderGeometry::new(0.3,0.3,1.,n,1,false).into();
        match a.boolean_with(&b,MeshBooleanOperation::Difference,MeshBooleanOptions::default()){
            Ok(r) if r.mesh.as_ref().is_some_and(|m|check(&m.geometry).is_ok_and(|v|(v-(volume(&a)-volume(&b))).abs()<1e-5))=>{passed+=1;println!("hole sides={n} OK {:?}",r.stats);}
            other=>println!("hole sides={n} ERR {:?}",other.map(|r|r.stats)),
        }
    }println!("coplanar holes {passed}/62");passed==62
}
fn small_boxes()->bool{
    let a:BufferGeometry=BoxGeometry::new(0.005,0.005,0.005).into();let mut b=a.clone();b.translate(0.002,0.001,0.001).unwrap();let r=run_case(&a,&b);println!("small boxes volumes={:?} identity={:?} errors={:?}",r.volumes,r.identity,r.errors);
    r.identity.is_some()
}

fn main(){let mut args=std::env::args().skip(1);let mode=args.next().unwrap_or_else(||"all".into());let n=args.next().and_then(|s|s.parse().ok());let valid=match mode.as_str(){"ground-cascade"=>ground_cascade(false),"ground-elevated"=>ground_cascade(true),"coplanar-holes"=>coplanar_holes(),"small-boxes"=>small_boxes(),"minimal"=>minimal(),"fixtures"=>fixtures(),"random"=>random_cases(n.unwrap_or(100)),"cascade"=>cascade(n.unwrap_or(40),true),"cascade-disjoint"=>cascade(n.unwrap_or(40),false),"dense"=>dense(),_=>{let a=minimal();let b=fixtures();let c=random_cases(100);let d=cascade(40,false);let e=cascade(40,true);let f=dense();let g=ground_cascade(false);let h=ground_cascade(true);let i=coplanar_holes();let j=small_boxes();a&&b&&c&&d&&e&&f&&g&&h&&i&&j}};if !valid{std::process::exit(1);}}
