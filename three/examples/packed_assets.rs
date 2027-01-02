//! Original small stylized tree poses and a floor-aligned animal, demonstrating
//! a single named mesh node with standard GLB multiple material primitives.
//! Run locally: cargo run -p lutinrs-three --example packed_assets -- output
use lutinrs_three::*;
use std::{error::Error,fs,path::PathBuf};

fn primitive(geometry:impl Into<BufferGeometry>,name:&str,color:u32)->Mesh{
    let mut geometry=geometry.into();
    geometry.colors=vec![Color::hex(color);geometry.positions.len()];
    let mut material=MeshStandardMaterial{color:Color::WHITE,vertex_colors:true,roughness:0.88,..Default::default()};
    material.name=name.into();
    if name=="glow"{material.emissive=Color::hex(0xcc7a28);material.emissive_intensity=0.8;}
    Mesh::new(geometry,material)
}
fn tree_pose(name:&str,lean:f32)->Result<MultiMesh,Box<dyn Error>>{
    let mut root=Group::new();root.name=name.into();
    let mut trunk=primitive(CylinderGeometry::new(0.13,0.22,1.8,20,2,false),"bark",0x66462c);trunk.position.y=0.9;root.add(trunk);
    let mut upper=Group::new();upper.position.set(0.0,1.52,0.0);upper.rotation.z=lean;
    let mut canopy=primitive(SphereGeometry::new(0.75,24,16),"leaf",0x3b824a);canopy.scale.set(0.95,0.8,0.92);canopy.position.y=0.4;upper.add(canopy);
    for (x,y,z) in [(-0.47,0.35,0.17),(0.43,0.24,-0.12),(0.12,0.71,0.18)]{
        let mut leaf=primitive(SphereGeometry::new(0.34,16,10),"tint",0x6aa64e);leaf.position.set(x,y,z);upper.add(leaf);
    }
    let mut pod=primitive(SphereGeometry::new(0.09,12,8),"glow",0xf7b34d);pod.position.set(0.38,0.2,0.52);upper.add(pod);
    root.add(upper);
    Ok(MultiMesh::pack_group(&root,true)?)
}
fn animal()->Result<MultiMesh,Box<dyn Error>>{
    let mut root=Group::new();root.name="animal".into();
    let mut torso=primitive(SphereGeometry::new(0.5,28,18),"fur",0xd7a36a);torso.scale.set(1.4,0.85,0.82);torso.position.y=0.73;root.add(torso);
    for x in [-0.37,0.37]{for z in [-0.2,0.2]{let mut foot=primitive(SphereGeometry::new(0.17,16,12),"paw",0x8b5a3c);foot.scale.y=1.25;foot.position.set(x,0.2125,z);root.add(foot);}}
    let mut head=primitive(SphereGeometry::new(0.32,20,14),"fur",0xd7a36a);head.position.set(0.63,0.95,0.0);root.add(head);
    let mut nose=primitive(SphereGeometry::new(0.08,12,8),"nose",0x34251c);nose.position.set(0.91,0.9,0.0);root.add(nose);
    Ok(MultiMesh::pack_group(&root,true)?)
}
fn main()->Result<(),Box<dyn Error>>{
    let out=PathBuf::from(std::env::args_os().nth(1).unwrap_or_else(||"packed-output".into()));fs::create_dir_all(&out)?;
    let mut trees=Scene::new();trees.add(tree_pose("pose_a",-0.08)?);trees.add(tree_pose("pose_b",0.14)?);
    fs::write(out.join("tree_poses.glb"),export_glb(&trees)?)?;
    let mut animals=Scene::new();animals.add(animal()?);fs::write(out.join("animal.glb"),export_glb(&animals)?)?;
    Ok(())
}
