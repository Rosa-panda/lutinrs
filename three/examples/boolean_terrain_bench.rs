//! Fixed local terrain Boolean benchmark. Original synthetic 8000-triangle
//! block; no files or external model assets. Timings are Boolean calls only.
use lutinrs_three::*;
use std::time::Instant;
fn hash(result:&MeshBooleanResult)->u64{
    let mesh=result.mesh.as_ref().unwrap();let g=&mesh.geometry;
    let mut h=0xcbf29ce484222325u64;
    let mut add=|v:u64|{for b in v.to_le_bytes(){h=(h^u64::from(b)).wrapping_mul(0x100000001b3);}};
    for n in [g.positions.len(),g.normals.len(),g.uvs.len(),g.colors.len(),g.indices.len(),mesh.groups.len(),result.corners.len()]{add(n as u64);}
    for p in g.positions.iter().chain(&g.normals){for x in p.to_array(){add(u64::from(x.to_bits()));}}
    for p in &g.uvs{add(u64::from(p.x.to_bits()));add(u64::from(p.y.to_bits()));}
    for c in &g.colors{for x in c.to_array(){add(u64::from(x.to_bits()));}}
    for &i in &g.indices{add(u64::from(i));}
    for group in &mesh.groups{add(group.start as u64);add(group.count as u64);add(group.material_index as u64);}
    for corner in &result.corners{add(match corner.operand{MeshBooleanOperand::Left=>0,MeshBooleanOperand::Right=>1});add(corner.face as u64);for x in corner.barycentric{add(x.to_bits());}add(u64::from(corner.flipped));add(u64::from(corner.cut));}
    h
}
fn main(){
    let repeats=std::env::args().nth(1).and_then(|s|s.parse::<usize>().ok()).unwrap_or(5);assert!((1..=100).contains(&repeats));
    let base:BufferGeometry=BoxGeometry::with_segments(4.,1.,4.,40,5,40).unwrap().into();
    let mut cutter:BufferGeometry=SphereGeometry::new(0.4,16,8).into();cutter.translate(0.17,0.5,-0.23).unwrap();
    let options=MeshBooleanOptions::default();let mut expected=None;let mut elapsed=Vec::new();
    for i in 0..=repeats{
        let start=Instant::now();let result=base.boolean_with(&cutter,MeshBooleanOperation::Difference,options).expect("terrain cut");
        let duration=start.elapsed();let mesh=result.mesh.as_ref().unwrap();assert!(mesh.geometry.topology_report().unwrap().is_closed());
        let digest=hash(&result);if let Some(v)=expected{assert_eq!(digest,v);}expected=Some(digest);
        if i>0{elapsed.push(duration);}
        println!("terrain iteration={i} input={} cutter={} digest={digest:016x} elapsed={duration:?} stats={:?}",base.indices.len()/3,cutter.indices.len()/3,result.stats);
    }
    elapsed.sort_unstable();println!("terrain median={:?} samples={repeats} (one uncounted warmup)",elapsed[repeats/2]);
}
