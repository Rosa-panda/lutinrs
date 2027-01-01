//! A tiny authored model using only procedural primitives.
use lutinrs_three::*;

fn main()->Result<(),Box<dyn std::error::Error>> {
    let fur=MeshStandardMaterial {name:"fur_tint".into(),color:Color::hex(0xb86931),roughness:0.8,..Default::default()};
    let cream=MeshStandardMaterial {name:"cream".into(),color:Color::hex(0xffe6c6),..Default::default()};
    let mut fox=Group::new();fox.name="pose_a".into();
    let mut body=Mesh::new(SphereGeometry::new(0.65,32,16),fur.clone());
    body.position.set(0.0,0.65,0.0);body.scale.set(0.85,0.8,1.3);
    fox.add(body);
    let mut head=Mesh::new(SphereGeometry::new(0.45,32,16),fur.clone());
    head.position.set(0.0,1.15,0.66);fox.add(head);
    let mut muzzle=Mesh::new(SphereGeometry::new(0.24,24,12),cream);
    muzzle.position.set(0.0,1.04,0.96);muzzle.scale.set(1.0,0.65,1.2);fox.add(muzzle);
    for side in [-1.0,1.0] {
        let mut ear=Mesh::new(ConeGeometry::new(0.16,0.52,16,1,false),fur.clone());
        ear.position.set(side*0.28,1.58,0.66);ear.rotation.z=-side*0.25;fox.add(ear);
    }
    let mut scene=Scene::new();scene.add(fox);
    let path=std::env::args().nth(1).unwrap_or_else(||"model.glb".into());
    std::fs::write(&path,export_glb(&scene)?)?;
    println!("Wrote {path}");
    Ok(())
}
