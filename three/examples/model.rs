//! Consumer example: original fox and tree models with no imported assets.
use lutinrs_three::*;
use std::{error::Error, path::Path};

fn tinted(name:&str, rgb:u32)->MeshStandardMaterial {
    MeshStandardMaterial {name:name.into(),color:Color::hex(rgb),roughness:0.8,..Default::default()}
}
fn ellipsoid(name:&str, position:Vector3, scale:Vector3, material:&MeshStandardMaterial)->Mesh {
    let mut mesh=Mesh::new(SphereGeometry::new(1.0,32,16),material.clone());
    mesh.name=name.into();mesh.position=position;mesh.scale=scale;mesh
}
fn fox()->Scene {
    let fur=tinted("fox_fur",0xb86931);
    let cream=tinted("cream",0xffe6c6);
    let dark=tinted("nose_paws_eyes",0x32241c);
    let mut fox=Group::new();fox.name="pose_a".into();
    fox.add(ellipsoid("body",Vector3::new(0.0,0.65,0.0),Vector3::new(0.50,0.48,0.83),&fur));
    fox.add(ellipsoid("head",Vector3::new(0.0,1.15,0.66),Vector3::new(0.43,0.46,0.49),&fur));
    fox.add(ellipsoid("muzzle",Vector3::new(0.0,1.04,0.96),Vector3::new(0.26,0.16,0.32),&cream));
    fox.add(ellipsoid("nose",Vector3::new(0.0,1.08,1.24),Vector3::new(0.11,0.08,0.08),&dark));
    fox.add(ellipsoid("chest",Vector3::new(0.0,0.70,0.54),Vector3::new(0.34,0.43,0.27),&cream));
    for side in [-1.0,1.0] {
        let mut ear=Mesh::new(ConeGeometry::new(0.16,0.52,16,1,false),fur.clone());
        ear.name="ear".into();ear.position.set(side*0.28,1.58,0.66);ear.rotation.z=-side*0.25;fox.add(ear);
        fox.add(ellipsoid("eye",Vector3::new(side*0.25,1.28,1.0),Vector3::new(0.065,0.08,0.05),&dark));
        for z in [-0.49,0.49] {
            fox.add(ellipsoid("leg",Vector3::new(side*0.31,0.34,z),Vector3::new(0.14,0.34,0.16),&fur));
            fox.add(ellipsoid("paw",Vector3::new(side*0.31,0.11,z+0.03),Vector3::new(0.14,0.11,0.20),&dark));
        }
    }
    let mut tail=ellipsoid("tail",Vector3::new(0.33,0.83,-0.95),Vector3::new(0.27,0.26,0.78),&fur);
    tail.rotation.set(0.35,-0.47,0.0);fox.add(tail);
    let mut tip=ellipsoid("tail_tip",Vector3::new(0.59,1.04,-1.46),Vector3::new(0.21,0.21,0.31),&cream);
    tip.rotation.set(0.35,-0.47,0.0);fox.add(tip);
    let mut scene=Scene::new();scene.add(fox);scene
}
fn tree()->Scene {
    let bark=tinted("bark",0x68442b);
    let leaves=[tinted("deep_leaf",0x486d32),tinted("leaf",0x70a342),tinted("sun_leaf",0x99b95b)];
    let mut tree=Group::new();tree.name="spring_tree".into();
    let mut trunk=Mesh::new(CylinderGeometry::new(0.15,0.28,2.5,16,4,false),bark.clone());
    trunk.name="trunk".into();trunk.position.y=1.25;tree.add(trunk);
    let mut rng=SeededRandom::new(42);
    for i in 0..5 {
        let a=i as f32*std::f32::consts::TAU/5.0;
        let (s,c)=a.sin_cos();
        let mut branch=Mesh::new(CylinderGeometry::new(0.055,0.12,1.05,12,1,false),bark.clone());
        branch.name="branch".into();branch.position.set(s*0.39,1.93,c*0.39);
        // local Y points outward, rotating about X then Z.
        branch.rotation.set(c*0.60,0.0,-s*0.60);tree.add(branch);
        for j in 0..3 {
            let offset=(rng.next_f32()-0.5)*0.22;
            let r=0.44+rng.next_f32()*0.2;
            tree.add(ellipsoid("leaf_cluster",Vector3::new(s*(0.55+j as f32*0.12)+offset,2.45+rng.next_f32()*0.42,c*(0.55+j as f32*0.12)),Vector3::new(r,0.52,r),&leaves[(i+j)%3]));
        }
    }
    tree.add(ellipsoid("crown",Vector3::new(0.0,3.0,0.0),Vector3::new(0.75,0.69,0.75),&leaves[2]));
    let mut scene=Scene::new();scene.add(tree);scene
}
fn write_model(folder:&Path,name:&str,scene:&Scene)->Result<(),Box<dyn Error>> {
    let glb=export_glb(scene)?;
    let restored=import_glb(&glb)?;
    assert_eq!(&glb[..4],b"glTF");
    std::fs::write(folder.join(format!("{name}.glb")),&glb)?;
    println!("{name}.glb: {} bytes",glb.len());
    println!("{name} topology: {:?}",inspect_studio(&restored)?);
    for (label,view) in [("front",StudioView::Front),("side",StudioView::Right),("back",StudioView::Back),("isometric",StudioView::Isometric)] {
        let image=render_studio(&restored,view,256,256)?;
        assert!(image.rgb.as_chunks::<3>().0.iter().any(|p|*p != [235,235,235]));
        std::fs::write(folder.join(format!("{name}_{label}.png")),image.to_png()?)?;
        // Small monochrome silhouette from actual raster pixels for CI logs.
        println!("{name}/{label}:");
        for y in 0..24 {
            let mut line=String::new();
            for x in 0..48 {
                let sample=((y*256/24+5)*256+x*256/48+2)*3;
                let pixel=&image.rgb[sample..sample+3];
                line.push(if pixel==[235,235,235] {' '}else{let lum=(u16::from(pixel[0])+u16::from(pixel[1])+u16::from(pixel[2]))/3; if lum<100 {'#'}else if lum<180 {'+'}else{'.'}});
            }
            println!("|{line}|");
        }
    }
    let sheet=render_four_views(&restored,512,512)?;
    std::fs::write(folder.join(format!("{name}_studio.png")),sheet.to_png()?)?;
    Ok(())
}
fn main()->Result<(),Box<dyn Error>> {
    let path=std::env::args_os().nth(1).unwrap_or_else(||"model-output".into());
    let folder=Path::new(&path);std::fs::create_dir_all(folder)?;
    write_model(folder,"fox",&fox())?;
    write_model(folder,"tree",&tree())?;
    Ok(())
}
