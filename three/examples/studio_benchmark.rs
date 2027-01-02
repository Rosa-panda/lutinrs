//! Release benchmark with approximately 100k original triangles.
use lutinrs_three::*;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new();
    for i in 0..12 {
        let mut mesh = Mesh::new(
            SphereGeometry::new(1.0, 64, 64),
            MeshStandardMaterial {
                color: Color::hex(0xd79b4c),
                roughness: 0.15 + 0.2 * (i % 4) as f32,
                metalness: (i % 3) as f32 * 0.5,
                ..Default::default()
            },
        );
        mesh.position
            .set((i % 4) as f32 * 2.25, (i / 4) as f32 * 2.25, 0.0);
        scene.add(mesh);
    }
    let report = inspect_studio(&scene)?;
    let separate = || {
        std::thread::scope(|scope| {
            let source = &scene;
            let jobs = [
                StudioView::Front,
                StudioView::Right,
                StudioView::Back,
                StudioView::Isometric,
            ]
            .map(|v| scope.spawn(move || render_studio(source, v, 512, 512)));
            jobs.into_iter()
                .map(|j| j.join().expect("render thread"))
                .collect::<Result<Vec<_>, _>>()
        })
    };
    // Warm up both paths. Independent path excludes sheet compositing;
    // shared path includes it, making the time comparison conservative.
    std::hint::black_box(separate()?);
    std::hint::black_box(render_four_views(&scene, 512, 512)?);
    let mut each = [0.0f64; 3];
    let mut shared = [0.0f64; 3];
    for i in 0..3 {
        let start = Instant::now();
        std::hint::black_box(separate()?);
        each[i] = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        std::hint::black_box(render_four_views(&scene, 512, 512)?);
        shared[i] = start.elapsed().as_secs_f64() * 1000.0;
    }
    let mut a = each;
    let mut b = shared;
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    println!("Studio benchmark: {} triangles, 4 x 512² views; separate {:?} ms, shared {:?} ms, median {:.3} vs {:.3} ms",report.topology.triangles,each,shared,a[1],b[1]);
    Ok(())
}
