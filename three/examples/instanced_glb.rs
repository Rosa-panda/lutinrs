//! Local acceptance example; no cloud execution implied.
use lutinrs_three::*;
use std::{error::Error,fs};

fn main()->Result<(),Box<dyn Error>>{
    let mut scene=Scene::new();
    let mut mesh=InstancedMesh::try_new(
        SphereGeometry::try_new(0.16,12,8)?,
        MeshStandardMaterial{color:Color::hex(0x76a64d),roughness:0.8,..Default::default()},
        64,
    )?;
    mesh.name="seed-orchard".to_owned();
    for index in 0..mesh.count(){
        let column=(index%8) as f32;let row=(index/8) as f32;
        let o=mesh.instance_mut(index).ok_or("missing instance")?;
        o.position=Vector3::new(column*0.45,0.16+0.025*row,row*0.45);
        o.rotation.y=index as f32*0.2;
        o.scale=Vector3::new(0.8+0.04*column,1.0,1.0);
    }
    scene.add(mesh);
    let ordinary=export_glb(&scene)?;let compact=export_glb_with_gpu_instances(&scene)?;
    let imported=import_glb(&compact)?;
    match imported.children.first(){
        Some(Node::Instanced(m)) if m.count()==64=>{
            println!("{} instances; ordinary {} bytes, compact {} bytes",m.count(),ordinary.len(),compact.len());
        }
        _=>return Err("expected shared native instanced mesh".into()),
    }
    if let Some(path)=std::env::args_os().nth(1){fs::write(path,&compact)?;}
    Ok(())
}
