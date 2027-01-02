//! Original nonconvex planar cut example. Intended for local acceptance only.
use lutinrs_three::*;
use std::{error::Error,fs,path::PathBuf};

fn main()->Result<(),Box<dyn Error>>{
    let output=std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(||PathBuf::from("mesh-cut-output"));
    fs::create_dir_all(&output)?;
    // Hollow annular section exercises two cap loops (outer + hole).
    let mut torus:BufferGeometry=TorusGeometry::try_new(1.0,0.32,24,48)?.into();
    torus.colors=torus.positions.iter().map(|p|Color::linear(0.45+0.18*p.x,0.65,0.85-0.12*p.y)).collect();
    let plane=MeshCutPlane::new(Vector3::new(0.0,0.0,0.08),Vector3::Z)?;
    let result=torus.cut_by_plane(plane,MeshCutOptions{epsilon:1e-6,source_material:0,cap_material:1,cap_color:Color::hex(0xffc060)})?;
    let materials=vec![
        MeshStandardMaterial{name:"original_surface".into(),vertex_colors:true,roughness:0.6,..Default::default()},
        MeshStandardMaterial{name:"cut_section".into(),vertex_colors:true,roughness:0.85,..Default::default()},
    ];
    let mut scene=Scene::new();
    for (name,part,x) in [("negative",result.negative,-1.5),("positive",result.positive,1.5)]{
        let part=part.ok_or("expected both nonempty cut halves")?;
        let report=part.geometry.topology_report()?;
        if !report.is_closed(){return Err("cut output not closed".into());}
        let mut mesh=TypedMesh::new(part.into_geometry_data()?,materials.clone())?;
        mesh.name=name.into();mesh.position.x=x;
        mesh.rotation.x=if x<0.0{-0.75}else{0.75};
        scene.add(mesh);
    }
    fs::write(output.join("mesh_cut.glb"),export_glb(&scene)?)?;
    fs::write(output.join("mesh_cut.png"),render_four_views(&scene,512,512)?.to_png()?)?;
    Ok(())
}
