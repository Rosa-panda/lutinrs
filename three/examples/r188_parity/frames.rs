use lutinrs_three::{
    BufferGeometry, CatmullRomCurve3, CubicBezierCurve3, Curve3Ext, LineCurve3, TorusKnotGeometry,
    TubeGeometry, Vector2, Vector3,
};

pub fn geometry(id: &str) -> Option<BufferGeometry> {
    let v = Vector3::new;
    let path = |closed| {
        CatmullRomCurve3::new(
            vec![
                v(1., 0., 0.),
                v(2., 1., 2.),
                v(-1., 3., 1.),
                v(-2., 0., -1.),
                v(0., -1., 1.),
            ],
            closed,
        )
    };
    Some(match id {
        "frames-closed" => {
            // One triangle in each normal/binormal plane, including the last frame.
            let f = path(true).compute_frenet_frames(27, true).unwrap();
            let mut g = BufferGeometry::new();
            for i in 0..f.tangents.len() {
                g.positions
                    .extend([Vector3::ZERO, f.normals[i], f.binormals[i]]);
                g.normals.extend([f.tangents[i]; 3]);
                g.uvs.extend([
                    Vector2::new(0., 0.),
                    Vector2::new(1., 0.),
                    Vector2::new(0., 1.),
                ]);
                let j = 3 * i as u32;
                g.indices.extend([j, j + 1, j + 2]);
            }
            g
        }
        "tube-default" => TubeGeometry::default().into(),
        "tube-line" => TubeGeometry::try_from_curve(
            &LineCurve3::new(Vector3::ZERO, Vector3::X),
            3,
            0.25,
            4,
            false,
        )
        .unwrap()
        .into(),
        "tube-cubic" => TubeGeometry::try_from_curve(
            &CubicBezierCurve3::new(v(-1., 0., 0.), v(0., 2., 1.), v(2., 1., -2.), v(3., 0., 1.)),
            13,
            0.25,
            7,
            false,
        )
        .unwrap()
        .into(),
        "tube-catmull-open" => TubeGeometry::new(&path(false), 19, 0.125, 6, false).into(),
        "tube-catmull-closed" => TubeGeometry::new(&path(true), 27, 0.25, 9, true).into(),
        "torus-link" => TorusKnotGeometry::new(1., 0.25, 32, 5, 2, 4).into(),
        "torus-knot-default" => TorusKnotGeometry::default().into(),
        "torus-knot-3-5" => TorusKnotGeometry::new(2., 0.25, 37, 7, 3, 5).into(),
        _ => return None,
    })
}
