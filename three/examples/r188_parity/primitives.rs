use lutinrs_three::*;

pub fn geometry(id: &str) -> Option<BufferGeometryData> {
    Some(match id {
        "box" => BoxGeometry::new_grouped(2.0, 3.0, 4.0),
        "box-grid" => BoxGeometry::with_segments_grouped(1.5, 2.0, 3.5, 2, 3, 4).unwrap(),
        "plane" => PlaneGeometry::new(3.0, 2.0).to_typed().unwrap(),
        "plane-grid" => PlaneGeometry::with_segments(2.0, 3.0, 4, 3)
            .unwrap()
            .to_typed()
            .unwrap(),
        "sphere" => SphereGeometry::new(1.5, 9, 6).to_typed().unwrap(),
        "sphere-slice" => SphereGeometry::with_angles(1.0, 7, 4, 0.3, 3.6, 0.4, 1.8)
            .unwrap()
            .to_typed()
            .unwrap(),
        "circle" => CircleGeometry::new(1.5, 7).to_typed().unwrap(),
        "circle-slice" => CircleGeometry::with_angles(1.5, 8, -0.5, 2.5)
            .unwrap()
            .to_typed()
            .unwrap(),
        "ring" => RingGeometry::new(0.25, 1.5, 9, 3).to_typed().unwrap(),
        "ring-slice" => RingGeometry::with_angles(0.5, 1.25, 7, 2, 0.25, 3.5)
            .unwrap()
            .to_typed()
            .unwrap(),
        "cylinder" => CylinderGeometry::new_grouped(0.6, 1.0, 2.0, 8, 3, false),
        "cylinder-slice" => {
            CylinderGeometry::with_angles_grouped(0.9, 0.5, 2.0, 7, 3, false, 0.2, 4.5).unwrap()
        }
        "cylinder-open" => CylinderGeometry::new_grouped(0.8, 1.0, 2.0, 6, 2, true),
        "torus" => TorusGeometry::new(1.5, 0.4, 6, 11).to_typed().unwrap(),
        "torus-slice" => TorusGeometry::with_angles(1.0, 0.3, 5, 8, 3.5, 0.4, 2.1)
            .unwrap()
            .to_typed()
            .unwrap(),
        "cone" => ConeGeometry::try_new_grouped(0.75, 2.0, 7, 3, false).unwrap(),
        "capsule" => CapsuleGeometry::with_height_segments_typed(0.4, 1.3, 3, 8, 1).unwrap(),
        "capsule-grid" => CapsuleGeometry::with_height_segments_typed(1.0, 2.5, 5, 9, 4).unwrap(),
        "capsule-zero-height" => {
            CapsuleGeometry::with_height_segments_typed(0.75, 0.0, 3, 7, 2).unwrap()
        }
        "lathe" | "lathe-slice" => {
            let profile = [(0.0, -1.0), (0.8, -0.8), (1.0, 0.4), (0.3, 0.5), (0.0, 1.0)]
                .map(|(x, y)| Vector2::new(x, y));
            if id == "lathe" {
                LatheGeometry::try_new_typed(&profile, 9, 0.0, std::f32::consts::TAU).unwrap()
            } else {
                LatheGeometry::try_new_typed(&profile[1..4], 7, -0.5, 3.3).unwrap()
            }
        }
        "rounded-box" => RoundedBoxGeometry::try_new_typed(2.0, 1.0, 3.0, 3, 0.2).unwrap(),
        "rounded-box-clamp" => RoundedBoxGeometry::try_new_typed(1.0, 2.0, 3.0, 2, 0.9).unwrap(),
        "rounded-box-zero-segments" => {
            RoundedBoxGeometry::try_new_typed(2.0, 3.0, 4.0, 0, 0.2).unwrap()
        }
        "tetrahedron" => TetrahedronGeometry::new(1.25, 0).to_typed().unwrap(),
        "tetrahedron-grid" => TetrahedronGeometry::new(1.5, 3).to_typed().unwrap(),
        "octahedron" => OctahedronGeometry::new(0.75, 2).to_typed().unwrap(),
        "icosahedron" => IcosahedronGeometry::new(1.25, 2).to_typed().unwrap(),
        "icosahedron-grid" => IcosahedronGeometry::new(1.25, 3).to_typed().unwrap(),
        "dodecahedron" => DodecahedronGeometry::new(1.5, 0).to_typed().unwrap(),
        "dodecahedron-grid" => DodecahedronGeometry::new(1.25, 3).to_typed().unwrap(),
        "polyhedron" => {
            let vertices = [
                [1.0, 1.0, 1.0],
                [-2.0, -1.0, 1.0],
                [-1.0, 1.0, -1.0],
                [1.0, -1.0, -1.0],
            ]
            .map(|[x, y, z]| Vector3::new(x, y, z));
            PolyhedronGeometry::new(&vertices, &[2, 1, 0, 0, 3, 2, 1, 3, 0, 2, 3, 1], 1.5, 2)
                .to_typed()
                .unwrap()
        }
        _ => return None,
    })
}
