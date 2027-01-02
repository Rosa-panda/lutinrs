//! Consumer example: original fox and tree models with no imported assets.
use lutinrs_three::*;
use std::{error::Error, path::Path};

fn tinted(name: &str, rgb: u32) -> MeshStandardMaterial {
    MeshStandardMaterial {
        name: name.into(),
        color: Color::hex(rgb),
        roughness: 0.8,
        ..Default::default()
    }
}
fn ellipsoid(
    name: &str,
    position: Vector3,
    scale: Vector3,
    material: &MeshStandardMaterial,
) -> Mesh {
    let mut mesh = Mesh::new(SphereGeometry::new(1.0, 32, 16), material.clone());
    mesh.name = name.into();
    mesh.position = position;
    mesh.scale = scale;
    mesh
}
fn field_mesh(
    name: &str,
    field: &Sdf,
    min: Vector3,
    max: Vector3,
    cells: [usize; 3],
) -> Result<Mesh, SdfError> {
    let mut mesh = Mesh::new(
        field.mesh(Bounds { min, max }, cells)?,
        MeshStandardMaterial {
            name: format!("{name}_tint"),
            vertex_colors: true,
            roughness: 0.75,
            ..Default::default()
        },
    );
    mesh.name = name.into();
    Ok(mesh)
}
pub(crate) fn fox() -> Result<Scene, Box<dyn Error>> {
    let fur = tinted("fox_fur", 0xb86931);
    let cream = tinted("cream", 0xffe6c6);
    let dark = tinted("nose_paws_eyes", 0x32241c);
    let mut fox = Group::new();
    fox.name = "pose_a".into();
    // Build the animal as a continuous implicit body, with smooth mantle,
    // cream chest/muzzle and tail transitions rather than intersecting spheres.
    let mut body = Sdf::ellipsoid(
        Vector3::new(0.0, 0.67, 0.0),
        Vector3::new(0.49, 0.43, 0.80),
        fur.color,
    )?
    .smooth_union(
        Sdf::ellipsoid(
            Vector3::new(0.0, 1.13, 0.65),
            Vector3::new(0.43, 0.45, 0.48),
            fur.color,
        )?,
        0.24,
    )?
    .smooth_union(
        Sdf::ellipsoid(
            Vector3::new(0.0, 0.79, 0.53),
            Vector3::new(0.32, 0.38, 0.32),
            cream.color,
        )?,
        0.20,
    )?
    .smooth_union(
        Sdf::ellipsoid(
            Vector3::new(0.0, 1.02, 0.95),
            Vector3::new(0.27, 0.18, 0.32),
            cream.color,
        )?,
        0.18,
    )?
    .smooth_union(
        Sdf::capsule(
            Vector3::new(0.12, 0.72, -0.61),
            Vector3::new(0.58, 1.00, -1.39),
            0.23,
            fur.color,
        )?,
        0.18,
    )?
    .smooth_union(
        Sdf::ellipsoid(
            Vector3::new(0.60, 1.02, -1.46),
            Vector3::new(0.23, 0.23, 0.31),
            cream.color,
        )?,
        0.14,
    )?;
    fox.add(ellipsoid(
        "nose",
        Vector3::new(0.0, 1.08, 1.24),
        Vector3::new(0.11, 0.08, 0.08),
        &dark,
    ));
    for side in [-1.0, 1.0] {
        let mut ear = Mesh::new(ConeGeometry::new(0.16, 0.52, 16, 1, false), fur.clone());
        ear.name = "ear".into();
        ear.position.set(side * 0.28, 1.58, 0.66);
        ear.rotation.z = -side * 0.25;
        fox.add(ear);
        fox.add(ellipsoid(
            "eye",
            Vector3::new(side * 0.25, 1.28, 1.0),
            Vector3::new(0.065, 0.08, 0.05),
            &dark,
        ));
        for z in [-0.49, 0.49] {
            body = body
                .smooth_union(
                    Sdf::capsule(
                        Vector3::new(side * 0.30, 0.20, z),
                        Vector3::new(side * 0.31, 0.58, z),
                        0.14,
                        fur.color,
                    )?,
                    0.11,
                )?
                .smooth_union(
                    Sdf::ellipsoid(
                        Vector3::new(side * 0.30, 0.13, z + 0.035),
                        Vector3::new(0.14, 0.12, 0.19),
                        dark.color,
                    )?,
                    0.075,
                )?;
        }
    }
    fox.add(field_mesh(
        "fur",
        &body,
        Vector3::new(-0.85, -0.20, -1.95),
        Vector3::new(1.0, 1.9, 1.5),
        [48, 54, 80],
    )?);
    let mut scene = Scene::new();
    scene.add(fox);
    Ok(scene)
}
pub(crate) fn tree() -> Result<Scene, Box<dyn Error>> {
    let bark = tinted("bark", 0x68442b);
    let leaves = [
        tinted("deep_leaf", 0x486d32),
        tinted("leaf", 0x70a342),
        tinted("sun_leaf", 0x99b95b),
    ];
    let mut tree = Group::new();
    tree.name = "spring_tree".into();
    let mut wood = Sdf::capsule(
        Vector3::new(0.0, 0.21, 0.0),
        Vector3::new(0.0, 2.5, 0.0),
        0.18,
        bark.color,
    )?;
    let mut canopy = Sdf::ellipsoid(
        Vector3::new(0.0, 3.0, 0.0),
        Vector3::new(0.75, 0.69, 0.75),
        leaves[2].color,
    )?;
    let mut rng = SeededRandom::new(42);
    for i in 0..5 {
        let a = i as f32 * std::f32::consts::TAU / 5.0;
        let (s, c) = a.sin_cos();
        wood = wood
            .smooth_union(
                Sdf::capsule(
                    Vector3::new(s * 0.1, 1.50, c * 0.1),
                    Vector3::new(s * 0.77, 2.55, c * 0.77),
                    0.11,
                    bark.color,
                )?,
                0.18,
            )?
            .smooth_union(
                Sdf::capsule(
                    Vector3::new(s * 0.04, 0.30, c * 0.04),
                    Vector3::new(
                        s * (0.64 + rng.next_f32() * 0.22),
                        0.10,
                        c * (0.64 + rng.next_f32() * 0.22),
                    ),
                    0.095,
                    bark.color,
                )?,
                0.16,
            )?;
        for j in 0..3 {
            let offset = (rng.next_f32() - 0.5) * 0.22;
            let r = 0.44 + rng.next_f32() * 0.2;
            canopy = canopy.smooth_union(
                Sdf::ellipsoid(
                    Vector3::new(
                        s * (0.55 + j as f32 * 0.12) + offset,
                        2.45 + rng.next_f32() * 0.42,
                        c * (0.55 + j as f32 * 0.12),
                    ),
                    Vector3::new(r, 0.52, r),
                    leaves[(i + j) % 3].color,
                )?,
                0.16,
            )?;
        }
    }
    tree.add(field_mesh(
        "wood",
        &wood,
        Vector3::new(-1.5, -0.2, -1.5),
        Vector3::new(1.5, 2.9, 1.5),
        [56, 64, 56],
    )?);
    tree.add(field_mesh(
        "leaf",
        &canopy,
        Vector3::new(-1.7, 1.6, -1.7),
        Vector3::new(1.7, 4.0, 1.7),
        [54, 40, 54],
    )?);
    let mut scene = Scene::new();
    scene.add(tree);
    Ok(scene)
}
fn material_reference() -> Scene {
    let mut scene = Scene::new();
    for (x, metalness) in [0.0, 0.5, 1.0].into_iter().enumerate() {
        for (y, roughness) in [0.1, 0.45, 0.9].into_iter().enumerate() {
            let label = format!("metal_{metalness}_rough_{roughness}");
            let material = MeshStandardMaterial {
                name: label.clone(),
                color: Color::hex(0xd79b4c),
                roughness,
                metalness,
                ..Default::default()
            };
            let mut mesh = Mesh::new(SphereGeometry::new(0.42, 32, 16), material);
            mesh.name = label;
            mesh.position.set(x as f32 - 1.0, y as f32 + 0.42, 0.0);
            scene.add(mesh);
        }
    }
    scene
}
pub(crate) fn desk_study() -> Result<Scene, Box<dyn Error>> {
    let mut scene = Scene::new();
    let jade = MeshPhysicalMaterial {
        base: tinted("ceramic", 0x3f8a84),
        clearcoat: 0.7,
        clearcoat_roughness: 0.18,
    };
    let brass = MeshStandardMaterial {
        name: "brass".into(),
        color: Color::hex(0xc99845),
        metalness: 0.8,
        roughness: 0.38,
        ..Default::default()
    };
    let mut profile = lutinrs_three::Path::new();
    profile
        .move_to(0.0, 0.0)
        .line_to(0.44, 0.0)
        .quadratic_curve_to(0.58, 0.06, 0.56, 0.20)
        .bezier_curve_to(0.56, 0.45, 0.38, 1.10, 0.33, 1.45)
        .quadratic_curve_to(0.33, 1.52, 0.40, 1.55)
        .line_to(0.32, 1.55)
        .quadratic_curve_to(0.26, 1.52, 0.26, 1.45)
        .bezier_curve_to(0.31, 1.05, 0.43, 0.45, 0.43, 0.20)
        .line_to(0.0, 0.20);
    let profile = profile.get_points(8)?;
    let mut vase = Mesh::new(
        LatheGeometry::try_new(&profile, 48, 0.0, std::f32::consts::TAU)?,
        jade,
    );
    vase.name = "vase".into();
    vase.position.set(-1.25, 0.0, -0.65);
    scene.add(vase);
    let mut tag = Shape::new();
    tag.move_to(-0.52, -0.50)
        .line_to(0.52, -0.50)
        .line_to(0.52, 0.18)
        .quadratic_curve_to(0.50, 0.58, 0.0, 0.60)
        .quadratic_curve_to(-0.50, 0.58, -0.52, 0.18)
        .close_path();
    let mut hole = lutinrs_three::Path::new();
    hole.absarc(0.0, 0.20, 0.20, 0.0, std::f32::consts::TAU, false);
    tag.holes.push(hole);
    let mut pendant = Mesh::new(
        ExtrudeGeometry::try_new(
            &tag,
            ExtrudeOptions {
                depth: 0.12,
                curve_segments: 16,
                ..Default::default()
            },
        )?,
        brass.clone(),
    );
    pendant.name = "pendant".into();
    pendant.position.y = 0.5;
    pendant.position.z = 0.10;
    scene.add(pendant);
    let mut stand = Shape::new();
    stand
        .move_to(-0.58, -0.36)
        .line_to(0.58, -0.36)
        .line_to(0.58, 0.36)
        .line_to(-0.58, 0.36)
        .close_path();
    let mut base = Mesh::new(
        ExtrudeGeometry::try_new(
            &stand,
            ExtrudeOptions {
                depth: 0.18,
                bevel_enabled: true,
                bevel_size: 0.06,
                bevel_thickness: 0.06,
                ..Default::default()
            },
        )?,
        tinted("wood", 0x8c5535),
    );
    base.name = "wire_stand".into();
    base.rotation.x = -std::f32::consts::FRAC_PI_2;
    base.position.set(1.25, 0.0, 0.65);
    scene.add(base);
    // Shared little decorative ceramic beads, all one geometry/material in GLB.
    let mut beads = InstancedMesh::new(
        SphereGeometry::new(0.06, 16, 8),
        tinted("bead", 0xe0c69a),
        5,
    );
    beads.name = "beads".into();
    for (i, instance) in beads.instances.iter_mut().enumerate() {
        instance.name = format!("bead_{i}");
        instance.position.set(-0.38 + i as f32 * 0.19, 0.10, 0.35);
    }
    scene.add(beads);
    // A small tinted translucent orb shows the sorted alpha path.
    let mut orb = Mesh::new(
        SphereGeometry::new(0.17, 32, 16),
        MeshPhysicalMaterial {
            base: MeshStandardMaterial {
                name: "tinted_glass".into(),
                color: Color::hex(0x54a8cf),
                transparent: true,
                opacity: 0.42,
                roughness: 0.15,
                double_sided: true,
                ..Default::default()
            },
            clearcoat: 0.8,
            clearcoat_roughness: 0.08,
        },
    );
    orb.name = "glass_orb".into();
    orb.position.set(0.52, 0.17, -0.2);
    scene.add(orb);
    let curve = CatmullRomCurve3::try_new(
        vec![
            Vector3::new(0.0, 0.25, 0.0),
            Vector3::new(-0.4, 0.75, 0.12),
            Vector3::new(0.0, 1.45, 0.0),
            Vector3::new(0.4, 0.75, -0.12),
        ],
        true,
    )?;
    let mut wire = Mesh::new(TubeGeometry::try_new(&curve, 64, 0.055, 12, true)?, brass);
    wire.name = "wire_sculpture".into();
    wire.position.set(1.25, 0.0, 0.65);
    scene.add(wire);
    Ok(scene)
}
fn write_model(folder: &Path, name: &str, scene: &Scene) -> Result<(), Box<dyn Error>> {
    let glb = export_glb(scene)?;
    let restored = import_glb(&glb)?;
    assert_eq!(&glb[..4], b"glTF");
    std::fs::write(folder.join(format!("{name}.glb")), &glb)?;
    println!("{name}.glb: {} bytes", glb.len());
    let report = inspect_studio(&restored)?;
    println!("{name} topology: {report:?}");
    assert_eq!(report.closed_meshes, report.meshes);
    assert_eq!(report.topology.inverted_normal_triangles, 0);
    for (label, view) in [
        ("front", StudioView::Front),
        ("side", StudioView::Right),
        ("back", StudioView::Back),
        ("isometric", StudioView::Isometric),
    ] {
        let image = render_studio(&restored, view, 256, 256)?;
        assert!(image
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .any(|p| *p != [235, 235, 235]));
        std::fs::write(folder.join(format!("{name}_{label}.png")), image.to_png()?)?;
        // Small monochrome silhouette from actual raster pixels for CI logs.
        println!("{name}/{label}:");
        for y in 0..24 {
            let mut line = String::new();
            for x in 0..48 {
                let sample = ((y * 256 / 24 + 5) * 256 + x * 256 / 48 + 2) * 3;
                let pixel = &image.rgb[sample..sample + 3];
                line.push(if pixel == [235, 235, 235] {
                    ' '
                } else {
                    let lum = (u16::from(pixel[0]) + u16::from(pixel[1]) + u16::from(pixel[2])) / 3;
                    if lum < 100 {
                        '#'
                    } else if lum < 180 {
                        '+'
                    } else {
                        '.'
                    }
                });
            }
            println!("|{line}|");
        }
    }
    let sheet = render_four_views_with_settings(
        &restored,
        512,
        512,
        StudioSettings {
            antialias: true,
            ..Default::default()
        },
    )?;
    std::fs::write(folder.join(format!("{name}_studio.png")), sheet.to_png()?)?;
    Ok(())
}
fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "model-output".into());
    let folder = Path::new(&path);
    std::fs::create_dir_all(folder)?;
    write_model(folder, "fox", &fox()?)?;
    write_model(folder, "tree", &tree()?)?;
    write_model(folder, "material_reference", &material_reference())?;
    write_model(folder, "desk_study", &desk_study()?)?;
    Ok(())
}
