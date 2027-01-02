use lutinrs_three::*;
use std::collections::HashMap;

fn outward(g: &BufferGeometry) {
    g.validate().unwrap();
    for t in g.indices.as_chunks::<3>().0 {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let face = (g.positions[b] - g.positions[a]).cross(g.positions[c] - g.positions[a]);
        assert!(face.length() > 1e-7, "degenerate triangle {t:?}");
        let normal = g.normals[a] + g.normals[b] + g.normals[c];
        assert!(face.dot(normal) > 0.0, "inverted triangle {t:?}");
    }
}
fn closed(g: &BufferGeometry) {
    // Seam and flat-shading vertices are duplicated in GPU geometry. Count
    // oriented edges by their exact positions, treating -0.0 as +0.0.
    let key = |p: Vector3| p.to_array().map(|v| if v == 0.0 { 0 } else { v.to_bits() });
    type Edge = ([u32; 3], [u32; 3]);
    let mut edges: HashMap<Edge, (u32, i32)> = HashMap::new();
    for t in g.indices.as_chunks::<3>().0 {
        let p = t
            .iter()
            .map(|&i| key(g.positions[i as usize]))
            .collect::<Vec<_>>();
        for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            let (lo, hi, sign) = if a < b { (a, b, 1) } else { (b, a, -1) };
            assert_ne!(lo, hi);
            let e = edges.entry((lo, hi)).or_default();
            e.0 += 1;
            e.1 += sign;
        }
    }
    assert!(edges
        .values()
        .all(|&(n, orientation)| n == 2 && orientation == 0));
}
#[test]
fn primitive_winding_and_closure() {
    let geometries: [BufferGeometry; 5] = [
        BoxGeometry::default().into(),
        SphereGeometry::new(1.0, 16, 8).into(),
        CylinderGeometry::new(0.6, 1.0, 2.0, 16, 3, false).into(),
        ConeGeometry::new(1.0, 2.0, 16, 2, false).into(),
        TorusGeometry::new(1.0, 0.25, 8, 24).into(),
    ];
    for g in geometries {
        outward(&g);
        closed(&g);
    }
    outward(&PlaneGeometry::default());
    outward(&CircleGeometry::new(1.0, 16));
}
#[test]
fn transforms_and_bounds() {
    let mut g: BufferGeometry = BoxGeometry::new(2.0, 4.0, 6.0).into();
    let b = g.compute_bounding_box().unwrap();
    assert_eq!(b.size(), Vector3::new(2.0, 4.0, 6.0));
    g.transform(
        Vector3::new(3.0, 0.0, 0.0),
        Euler::default(),
        Vector3::new(-2.0, 1.0, 1.0),
    )
    .unwrap();
    outward(&g);
    closed(&g);
    let b = g.compute_bounding_box().unwrap();
    assert_eq!(b.center(), Vector3::new(3.0, 0.0, 0.0));
    assert_eq!(b.size(), Vector3::new(4.0, 4.0, 6.0));
    let mut merged = BufferGeometry::new();
    merged.merge(&g).unwrap();
    assert_eq!(merged, g);
}
#[test]
fn look_at_separates_orientation_and_view() {
    let eye = Vector3::new(1.0, 2.0, 3.0);
    let target = Vector3::new(-2.0, 3.0, 0.0);
    let orientation = Matrix4::look_at(eye, target, Vector3::Y).unwrap();
    assert_eq!(orientation.transform_point(Vector3::ZERO).unwrap(), Vector3::ZERO);
    let view = Matrix4::look_at_view(eye, target, Vector3::Y).unwrap();
    assert!(view.transform_point(eye).unwrap().length() < 1e-5);
    let mut camera = Camera::new();
    camera.position = eye;
    camera.look_at(target).unwrap();
    assert!((camera.get_world_direction() + orientation.extract_basis()[2]).length() < 1e-5);
    assert!(Matrix4::look_at(eye, eye, Vector3::Y).unwrap() == Matrix4::new());
    camera.look_at(eye + Vector3::Y).unwrap();
    assert!(camera.get_world_direction().y > 0.999);
}
#[test]
fn input_validation() {
    assert!(SphereGeometry::try_new(f32::NAN, 32, 16).is_err());
    assert!(SphereGeometry::try_new(1.0, usize::MAX, 16).is_err());
    assert!(CylinderGeometry::try_new(0.0, 0.0, 1.0, 12, 1, false).is_err());
    let mut g: BufferGeometry = PlaneGeometry::default().into();
    g.indices[0] = u32::MAX;
    assert_eq!(g.validate(), Err(GeometryError::IndexOutOfRange));
}
#[test]
fn glb_layout_and_exact_names() {
    let mut scene = Scene::new();
    let material = MeshStandardMaterial {
        name: "leaf \"原名\"".into(),
        ..Default::default()
    };
    let mut group = Group::new();
    group.name = "pose_a".into();
    let mut mesh = Mesh::new(SphereGeometry::new(1.0, 8, 4), material.clone());
    mesh.name = "芽".into();
    group.add(mesh);
    scene.add(group);
    scene.add(Mesh::new(BoxGeometry::default(), material));
    let bytes = export_glb(&scene).unwrap();
    let u32at = |p: usize| u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(u32at(4), 2);
    assert_eq!(u32at(8), bytes.len());
    assert_eq!(&bytes[16..20], b"JSON");
    let json_end = 20 + u32at(12);
    assert_eq!(json_end % 4, 0);
    let json = std::str::from_utf8(&bytes[20..json_end]).unwrap();
    assert!(json.contains("\"name\":\"pose_a\""));
    assert!(json.contains("\"name\":\"芽\""));
    assert!(json.contains("leaf \\\"原名\\\""));
    assert_eq!(json.matches("\"pbrMetallicRoughness\"").count(), 1);
    assert_eq!(&bytes[json_end + 4..json_end + 8], b"BIN\0");
    assert_eq!(json_end + 8 + u32at(json_end), bytes.len());
    let mut bad = Scene::new();
    let mut mesh = Mesh::new(BoxGeometry::default(), MeshStandardMaterial::default());
    mesh.position.x = f32::INFINITY;
    bad.add(mesh);
    assert_eq!(export_glb(&bad), Err(ExportError::InvalidTransform));
    assert_eq!(export_glb(&scene).unwrap(), bytes);
}
#[test]
fn repeatable_rng_and_color() {
    let mut a = SeededRandom::new(123);
    let mut b = SeededRandom::new(123);
    for _ in 0..100 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
    assert!((0.0..1.0).contains(&a.next_f32()));
    assert!((Color::hex(0x808080).r - 0.21586).abs() < 0.0001);
}

#[test]
fn studio_depth_and_view() {
    let red = MeshStandardMaterial {
        color: Color::hex(0xff0000),
        ..Default::default()
    };
    let blue = MeshStandardMaterial {
        color: Color::hex(0x0000ff),
        ..Default::default()
    };
    let mut scene = Scene::new();
    let mut near = Mesh::new(BoxGeometry::default(), red);
    near.position.z = 2.0;
    let mut far = Mesh::new(BoxGeometry::default(), blue);
    far.position.z = -2.0;
    scene.add(near);
    scene.add(far);
    let front = render_studio(&scene, StudioView::Front, 64, 64).unwrap();
    let center = (32 * 64 + 32) * 3;
    assert!(
        front.rgb[center] > 100
            && u16::from(front.rgb[center]) > u16::from(front.rgb[center + 2]) + 50
    );
    let back = render_studio(&scene, StudioView::Back, 64, 64).unwrap();
    assert!(
        back.rgb[center + 2] > 100
            && u16::from(back.rgb[center + 2]) > u16::from(back.rgb[center]) + 50
    );
    scene.children.reverse();
    assert_eq!(
        render_studio(&scene, StudioView::Front, 64, 64).unwrap(),
        front
    );
    let ppm = front.to_ppm();
    assert!(ppm.starts_with(b"P6\n64 64\n255\n"));
    assert_eq!(ppm.len(), front.rgb.len() + b"P6\n64 64\n255\n".len());
}
#[test]
fn studio_errors_and_empty_scene() {
    let scene = Scene::new();
    assert_eq!(
        render_studio(&scene, StudioView::Front, 0, 10),
        Err(StudioError::InvalidSize)
    );
    assert_eq!(
        render_studio(&scene, StudioView::Front, 8, 8).unwrap().rgb,
        vec![235; 8 * 8 * 3]
    );
    let mut scene = Scene::new();
    let transparent = MeshStandardMaterial {
        transparent: true,
        opacity: 0.0,
        ..Default::default()
    };
    scene.add(Mesh::new(BoxGeometry::default(), transparent));
    assert_eq!(
        render_studio(&scene, StudioView::Front, 8, 8).unwrap().rgb,
        vec![235; 8 * 8 * 3]
    );
}

#[test]
fn import_export_round_trip() {
    let mut scene = Scene::new();
    let mut group = Group::new();
    group.name = "root_🐈".into();
    group.rotation.set(0.17, 0.24, -0.33);
    let mut mesh = Mesh::new(
        SphereGeometry::new(0.5, 16, 8),
        MeshStandardMaterial {
            name: "物体".into(),
            color: Color::hex(0xd06241),
            emissive: Color::hex(0x070503),
            emissive_intensity: 2.0,
            ..Default::default()
        },
    );
    mesh.name = "body".into();
    mesh.position.set(0.1, 0.3, 0.5);
    group.add(mesh);
    scene.add(group);
    let bytes = export_glb(&scene).unwrap();
    let restored = import_glb(&bytes).unwrap();
    let Node::Group(imported) = &restored.children[0] else {
        panic!("group expected")
    };
    let Node::Group(original) = &scene.children[0] else {
        panic!("group expected")
    };
    assert_eq!(imported.name, original.name);
    let Node::Mesh(m) = &imported.children[0] else {
        panic!("mesh expected")
    };
    let Node::Mesh(orig) = &original.children[0] else {
        panic!("mesh expected")
    };
    assert_eq!(m.geometry, orig.geometry);
    assert_eq!(m.material, orig.material);
    assert_eq!(m.name, orig.name);
    for v in [Vector3::X, Vector3::Y, Vector3::Z] {
        let a = Quaternion::from_euler(imported.rotation).rotate(v);
        let b = Quaternion::from_euler(original.rotation).rotate(v);
        assert!((a - b).length() < 1e-5);
    }
    assert!(export_glb(&restored).is_ok());
}
#[test]
fn import_rejects_malformed_containers() {
    let scene = Scene::new();
    let bytes = export_glb(&scene).unwrap();
    assert_eq!(import_glb(&bytes).unwrap(), scene);
    for n in 0..bytes.len() {
        assert!(import_glb(&bytes[..n]).is_err());
    }
    let mut wrong = bytes.clone();
    wrong[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(import_glb(&wrong).is_err());
}

#[test]
fn import_rejects_unsupported_or_invalid_scene_metadata() {
    fn container(json: &str) -> Vec<u8> {
        let mut j = json.as_bytes().to_vec();
        while !j.len().is_multiple_of(4) {
            j.push(b' ');
        }
        let mut glb = b"glTF".to_vec();
        glb.extend(2u32.to_le_bytes());
        glb.extend(((20 + j.len()) as u32).to_le_bytes());
        glb.extend((j.len() as u32).to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(j);
        glb
    }
    let cycle = container(
        r#"{"asset":{"version":"2.0"},"nodes":[{"children":[0]}],"scenes":[{"nodes":[0]}]}"#,
    );
    assert_eq!(import_glb(&cycle), Err(ImportError::InvalidScene));
    let uri = container(
        r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"external.bin","byteLength":4}],"scenes":[{}]}"#,
    );
    let unsupported = ImportError::UnsupportedFeature("uri".into());
    assert_eq!(import_glb(&uri), Err(unsupported));
    let missing = container(r#"{"asset":{"version":"2.0"},"nodes":[{}],"scenes":[{"nodes":[2]}]}"#);
    assert_eq!(import_glb(&missing), Err(ImportError::InvalidReference));
}

#[test]
fn studio_sheet_is_exact_four_independent_views() {
    let mut scene = Scene::new();
    scene.add(Mesh::new(
        BoxGeometry::default(),
        MeshStandardMaterial::default(),
    ));
    let sheet = render_four_views(&scene, 32, 24).unwrap();
    assert_eq!((sheet.width, sheet.height), (64, 48));
    for (i, v) in [
        StudioView::Front,
        StudioView::Right,
        StudioView::Back,
        StudioView::Isometric,
    ]
    .into_iter()
    .enumerate()
    {
        let direct = render_studio(&scene, v, 32, 24).unwrap();
        for (y, row) in direct.rgb.chunks(96).enumerate() {
            let start = ((i / 2) * 24 + y) * 192 + (i % 2) * 96;
            assert_eq!(&sheet.rgb[start..start + 96], row);
        }
    }
}

#[test]
fn diagnostics_detect_open_and_closed_meshes() {
    let cube = BoxGeometry::default();
    let closed = cube.topology_report().unwrap();
    assert!(closed.is_closed());
    assert_eq!(closed.triangles, 12);
    assert_eq!(closed.inverted_normal_triangles, 0);
    let open = PlaneGeometry::default().topology_report().unwrap();
    assert!(!open.is_closed());
    assert_eq!(open.boundary_edges, 4);
    let mut scene = Scene::new();
    scene.add(Mesh::new(cube, MeshStandardMaterial::default()));
    scene.add(Mesh::new(
        PlaneGeometry::default(),
        MeshStandardMaterial::default(),
    ));
    let report = inspect_studio(&scene).unwrap();
    assert_eq!(
        (
            report.meshes,
            report.closed_meshes,
            report.topology.triangles
        ),
        (2, 1, 14)
    );
}

#[test]
fn additional_primitives_are_oriented_and_closed() {
    let geometries: [BufferGeometry; 8] = [
        CapsuleGeometry::new(0.4, 1.0, 8, 16).into(),
        CapsuleGeometry::new(0.4, 0.0, 8, 16).into(),
        TetrahedronGeometry::new(1.0, 0).into(),
        OctahedronGeometry::new(1.0, 1).into(),
        IcosahedronGeometry::new(1.0, 1).into(),
        DodecahedronGeometry::new(1.0, 0).into(),
        TorusKnotGeometry::new(1.0, 0.12, 96, 12, 2, 3).into(),
        RoundedBoxGeometry::new(2.0, 1.0, 3.0, 3, 0.2).into(),
    ];
    for g in geometries {
        outward(&g);
        closed(&g);
    }
    outward(&RingGeometry::new(0.5, 1.0, 32, 3));
    assert_eq!(TetrahedronGeometry::default().indices.len() / 3, 4);
    assert_eq!(OctahedronGeometry::default().indices.len() / 3, 8);
    assert_eq!(IcosahedronGeometry::default().indices.len() / 3, 20);
    assert_eq!(DodecahedronGeometry::default().indices.len() / 3, 36);
}

#[test]
fn implicit_union_difference_and_intersection_are_closed() {
    let a = Sdf::sphere(Vector3::new(-0.35, 0.0, 0.0), 0.8, Color::hex(0xff3300)).unwrap();
    let b = Sdf::sphere(Vector3::new(0.35, 0.0, 0.0), 0.8, Color::hex(0x0033ff)).unwrap();
    let bounds = Bounds {
        min: Vector3::new(-1.5, -1.5, -1.5),
        max: Vector3::new(1.5, 1.5, 1.5),
    };
    let smooth = a.clone().smooth_union(b.clone(), 0.3).unwrap();
    let cut = a
        .clone()
        .difference(b.clone(), Color::hex(0x00ff00))
        .unwrap();
    let fields = [
        a.clone().union(b.clone()).unwrap(),
        a.intersection(b).unwrap(),
        cut,
        smooth,
    ];
    for (i, field) in fields.into_iter().enumerate() {
        let g = field.mesh(bounds, [28, 28, 28]).unwrap();
        if i == 2 {
            assert!(g.colors.contains(&Color::hex(0x00ff00)));
        }
        if i == 3 {
            assert!(g.colors.iter().any(|c| c.r > 0.02 && c.b > 0.02));
        }
        let r = g.topology_report().unwrap();
        assert!(r.is_closed());
        assert!(!g.colors.is_empty());
        assert_eq!(field.mesh(bounds, [28, 28, 28]).unwrap(), g);
    }
}
#[test]
fn implicit_rejects_clipped_surface_and_preserves_blend() {
    let a = Sdf::sphere(
        Vector3::new(-0.5, 0.0, 0.0),
        1.0,
        Color::linear(1.0, 0.0, 0.0),
    )
    .unwrap();
    let b = Sdf::sphere(
        Vector3::new(0.5, 0.0, 0.0),
        1.0,
        Color::linear(0.0, 0.0, 1.0),
    )
    .unwrap();
    let f = a.smooth_union(b, 0.4).unwrap();
    let center = f.sample(Vector3::ZERO);
    assert_eq!(center.color, Color::linear(0.5, 0.0, 0.5));
    assert!(center.distance < -0.5);
    let tiny = Bounds {
        min: Vector3::new(-0.5, -0.5, -0.5),
        max: Vector3::new(0.5, 0.5, 0.5),
    };
    assert_eq!(f.mesh(tiny, [10, 10, 10]), Err(SdfError::NotEnclosed));
}

#[test]
fn studio_roughness_and_metalness_affect_pixels() {
    let mut scene = Scene::new();
    let m = MeshStandardMaterial {
        color: Color::hex(0xd49a45),
        roughness: 0.9,
        metalness: 0.0,
        ..Default::default()
    };
    scene.add(Mesh::new(SphereGeometry::new(1.0, 32, 16), m));
    let diffuse = render_studio(&scene, StudioView::Front, 64, 64).unwrap();
    let material = &mut scene.children[0].as_mesh_mut().unwrap().material;
    material.roughness = 0.2;
    material.metalness = 1.0;
    let metal = render_studio(&scene, StudioView::Front, 64, 64).unwrap();
    assert_ne!(diffuse, metal);
    scene.children[0].as_mesh_mut().unwrap().material.roughness = f32::NAN;
    assert_eq!(
        render_studio(&scene, StudioView::Front, 64, 64),
        Err(StudioError::InvalidScene)
    );
}

#[test]
fn studio_contact_shadow_can_be_disabled() {
    let mut scene = Scene::new();
    scene.add(Mesh::new(
        SphereGeometry::new(1.0, 16, 8),
        MeshStandardMaterial::default(),
    ));
    let grounded = render_studio(&scene, StudioView::Front, 96, 96).unwrap();
    let flat = render_studio_with_settings(
        &scene,
        StudioView::Front,
        96,
        96,
        StudioSettings {
            contact_shadow: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_ne!(grounded, flat);
    assert_eq!(
        render_studio(&scene, StudioView::Top, 96, 96).unwrap(),
        render_studio_with_settings(
            &scene,
            StudioView::Top,
            96,
            96,
            StudioSettings {
                contact_shadow: false,
                ..Default::default()
            }
        )
        .unwrap()
    );
}

#[test]
fn path_extrusion_holes_and_bevel() {
    let mut shape = Shape::new();
    shape
        .move_to(-1.0, -1.0)
        .line_to(1.0, -1.0)
        .line_to(1.0, 1.0)
        .line_to(-1.0, 1.0)
        .close_path();
    let plain = ExtrudeGeometry::try_new(&shape, ExtrudeOptions { bevel_enabled: false, ..Default::default() }).unwrap();
    assert!(plain.topology_report().unwrap().is_closed());
    let bevel = ExtrudeGeometry::try_new(
        &shape,
        ExtrudeOptions {
            bevel_enabled: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(bevel.topology_report().unwrap().is_closed());
    let size = bevel.compute_bounding_box().unwrap().size();
    assert!((size - Vector3::new(2.2, 2.2, 1.4)).length() < 1e-5);
    let mut hole = Path::new();
    hole.move_to(-0.4, -0.4)
        .line_to(-0.4, 0.4)
        .line_to(0.4, 0.4)
        .line_to(0.4, -0.4)
        .close_path();
    shape.holes.push(hole);
    let ring = ExtrudeGeometry::try_new(&shape, ExtrudeOptions { bevel_enabled: false, ..Default::default() }).unwrap();
    assert!(ring.topology_report().unwrap().is_closed());
    // The +Z cap covers the square minus its hole, not the full square.
    let mut area = 0.0;
    for &[a, b, c] in ring.indices.as_chunks::<3>().0 {
        let [a, b, c] = [a, b, c].map(|i| ring.positions[i as usize]);
        if a.z == 1.0 && b.z == 1.0 && c.z == 1.0 {
            area += (b - a).cross(c - a).z * 0.5;
        }
    }
    assert!((area - 3.36).abs() < 1e-5);
    let beveled_ring = ExtrudeGeometry::try_new(
        &shape,
        ExtrudeOptions {
            bevel_enabled: true,
            ..Default::default()
        }
    )
    .unwrap();
    assert!(beveled_ring.topology_report().unwrap().is_closed());
}
#[test]
fn sampled_curves_preserve_endpoints() {
    let mut path = Path::new();
    path.move_to(0.0, 0.0)
        .quadratic_curve_to(1.0, 1.0, 2.0, 0.0)
        .bezier_curve_to(2.5, -1.0, 3.0, -1.0, 4.0, 0.0);
    let points = path.get_points(8).unwrap();
    assert_eq!(points.len(), 17);
    assert_eq!(points[8], Vector2::new(2.0, 0.0));
    assert_eq!(points[16], Vector2::new(4.0, 0.0));
    let mut circle = Path::new();
    circle.absarc(0.0, 0.0, 1.0, 0.0, std::f32::consts::TAU, false);
    let points = circle.get_points(16).unwrap();
    assert_eq!(points.first(), points.last());
}

#[test]
fn lathe_and_closed_tube_topology() {
    let profile = [
        Vector2::new(0.0, -1.0),
        Vector2::new(0.6, -0.8),
        Vector2::new(0.7, 0.0),
        Vector2::new(0.6, 0.8),
        Vector2::new(0.0, 1.0),
    ];
    let lathe = LatheGeometry::new(&profile, 32, 0.0, std::f32::consts::TAU);
    assert!(lathe.topology_report().unwrap().is_closed());
    let curve = CatmullRomCurve3::new(
        vec![
            Vector3::X,
            Vector3::Z,
            Vector3::X * (-1.0),
            Vector3::Z * (-1.0),
        ],
        true,
    );
    assert_eq!(curve.get_point(0.0).unwrap(), curve.get_point(1.0).unwrap());
    let tube = TubeGeometry::new(&curve, 48, 0.1, 12, true);
    assert!(tube.topology_report().unwrap().is_closed());
    outward(&tube);
    let line = CatmullRomCurve3::new(vec![Vector3::ZERO, Vector3::Y], false);
    assert_eq!(line.get_point(0.5).unwrap(), Vector3::new(0.0, 0.5, 0.0));
    let tube = TubeGeometry::new(&line, 8, 0.1, 12, false);
    assert_eq!(tube.topology_report().unwrap().boundary_edges, 24);
}

#[test]
fn shared_instances_export_once_and_render_like_expanded_meshes() {
    let geometry: BufferGeometry = SphereGeometry::new(0.4, 16, 8).into();
    let material = MeshStandardMaterial::default();
    let mut instanced = InstancedMesh::new(geometry.clone(), material.clone(), 3);
    instanced.name = "seeds".into();
    let mut expanded = Group::new();
    expanded.name = "seeds".into();
    for i in 0..3 {
        let transform = Object3D {
            name: format!("seed_{i}"),
            position: Vector3::new(i as f32 - 1.0, 0.0, 0.0),
            ..Default::default()
        };
        instanced.set_transform_at(i, transform.clone()).unwrap();
        let mut m = Mesh::new(geometry.clone(), material.clone());
        m.object = transform;
        expanded.add(m);
    }
    let mut scene = Scene::new();
    scene.add(instanced);
    let mut expected = Scene::new();
    expected.add(expanded);
    assert_eq!(
        inspect_studio(&scene).unwrap(),
        inspect_studio(&expected).unwrap()
    );
    assert_eq!(
        render_four_views(&scene, 64, 64).unwrap(),
        render_four_views(&expected, 64, 64).unwrap()
    );
    let bytes = export_glb(&scene).unwrap();
    let old = export_glb(&expected).unwrap();
    assert!(bytes.len() * 2 < old.len());
    let imported = import_glb(&bytes).unwrap();
    assert_eq!(
        render_four_views(&scene, 64, 64).unwrap(),
        render_four_views(&imported, 64, 64).unwrap()
    );
    assert!(scene
        .find_named_mut("seeds")
        .unwrap()
        .as_instanced_mut()
        .is_some());
}

#[test]
fn transparent_layers_depth_sort_and_opaque_occlusion() {
    let mut scene = Scene::new();
    let mut red = Mesh::new(
        PlaneGeometry::default(),
        MeshStandardMaterial {
            color: Color::hex(0xff0000),
            transparent: true,
            opacity: 0.5,
            ..Default::default()
        },
    );
    red.position.z = 1.0;
    let mut blue = Mesh::new(
        PlaneGeometry::default(),
        MeshStandardMaterial {
            color: Color::hex(0x0000ff),
            transparent: true,
            opacity: 0.5,
            ..Default::default()
        },
    );
    blue.position.z = 0.5;
    scene.add(red);
    scene.add(blue);
    let first = render_studio(&scene, StudioView::Front, 64, 64).unwrap();
    scene.children.reverse();
    assert_eq!(
        first,
        render_studio(&scene, StudioView::Front, 64, 64).unwrap()
    );
    let mut blocker = Mesh::new(
        PlaneGeometry::default(),
        MeshStandardMaterial {
            color: Color::hex(0x00ff00),
            ..Default::default()
        },
    );
    blocker.position.z = 2.0;
    scene.add(blocker);
    let blocked = render_studio(&scene, StudioView::Front, 64, 64).unwrap();
    let center = (32 * 64 + 32) * 3;
    assert!(
        blocked.rgb[center + 1] > blocked.rgb[center]
            && blocked.rgb[center + 1] > blocked.rgb[center + 2]
    );
    assert_ne!(
        first.rgb[center..center + 3],
        blocked.rgb[center..center + 3]
    );
}
#[test]
fn clearcoat_and_flat_shading_survive_glb() {
    let mut scene = Scene::new();
    let mat = MeshPhysicalMaterial {
        base: MeshStandardMaterial {
            color: Color::hex(0xa44819),
            flat_shading: true,
            ..Default::default()
        },
        clearcoat: 0.8,
        clearcoat_roughness: 0.12,
    };
    scene.add(Mesh::new(SphereGeometry::new(1.0, 16, 8), mat));
    let exported = export_glb(&scene).unwrap();
    let restored = import_glb(&exported).unwrap();
    let Node::Mesh(m) = &restored.children[0] else {
        panic!("mesh expected")
    };
    assert_eq!(m.material.clearcoat, 0.8);
    assert_eq!(m.material.clearcoat_roughness, 0.12);
    assert_eq!(m.geometry.positions.len(), m.geometry.indices.len());
    for n in m.geometry.normals.as_chunks::<3>().0 {
        assert_eq!(n[0], n[1]);
        assert_eq!(n[1], n[2]);
    }
    assert!(m.geometry.topology_report().unwrap().is_closed());
    assert!(render_studio(&restored, StudioView::Front, 32, 32).is_ok());
}

#[test]
fn optional_supersampling_preserves_output_dimensions() {
    let mut scene = Scene::new();
    let mut mesh = Mesh::new(BoxGeometry::default(), MeshStandardMaterial::default());
    mesh.rotation.set(0.21, 0.34, 0.41);
    scene.add(mesh);
    let plain = render_studio(&scene, StudioView::Front, 64, 64).unwrap();
    let aa = render_studio_with_settings(
        &scene,
        StudioView::Front,
        64,
        64,
        StudioSettings {
            antialias: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!((aa.width, aa.height), (64, 64));
    assert_ne!(aa, plain);
    let mut camera = PerspectiveCamera::default();
    camera.position.z = 3.0;
    let camera = CameraNode::Perspective(camera);
    let settings = CameraRenderSettings { antialias: true, ..Default::default() };
    let result = render_camera_with_settings(&scene, &camera, 64, 48, settings).unwrap();
    assert_eq!((result.image.width, result.image.height), (64, 48));
    assert_eq!(result.views[0].raster_pixels, 128 * 96);
    let plain = render_camera(&scene, &camera, 64, 48).unwrap();
    assert_ne!(result.image, plain);
    assert_eq!(plain, render_camera_with_settings(&scene, &camera, 64, 48, Default::default()).unwrap().image);
    assert!(matches!(render_camera_with_settings(&scene, &camera, u32::MAX, 1, settings), Err(StudioError::InvalidSize)));
    assert_eq!(
        render_four_views_with_settings(
            &scene,
            32,
            32,
            StudioSettings {
                antialias: true,
                ..Default::default()
            }
        )
        .unwrap()
        .rgb
        .len(),
        64 * 64 * 3
    );
}
