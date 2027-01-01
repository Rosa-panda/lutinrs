//! Release benchmark with approximately 100k original triangles.
use lutinrs_three::*;
use std::time::Instant;

fn main()->Result<(),Box<dyn std::error::Error>>{
    let mut scene=Scene::new();
    for i in 0..12{
        let mut mesh=Mesh::new(SphereGeometry::new(1.0,64,64),MeshStandardMaterial{
            color:Color::hex(0xd79b4c),roughness:0.15+0.2*(i%4)as f32,metalness:(i%3)as f32*0.5,..Default::default()
        });
        mesh.position.set((i%4)as f32*2.25,(i/4)as f32*2.25,0.0);
        scene.add(mesh);
    }
    let report=inspect_studio(&scene)?;
    let start=Instant::now();
    let image=render_four_views(&scene,512,512)?;
    println!("Studio benchmark: {} triangles, 4 x 512² views, {:.3} ms (render only), {} RGB bytes",report.topology.triangles,start.elapsed().as_secs_f64()*1000.0,image.rgb.len());
    Ok(())
}
