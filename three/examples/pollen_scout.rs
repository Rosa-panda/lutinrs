//! Independent first-use example, authored from the public API documentation.
use lutinrs_three::*;
use std::{error::Error, fs, path::PathBuf};

fn mat(name: &str, hex: u32, roughness: f32, metalness: f32) -> MeshStandardMaterial {
    MeshStandardMaterial {
        name: name.into(),
        color: Color::hex(hex),
        roughness,
        metalness,
        ..Default::default()
    }
}
fn part(
    g: &mut Group,
    name: &str,
    geom: impl Into<BufferGeometry>,
    m: &MeshStandardMaterial,
    x: f32,
    y: f32,
    z: f32,
) {
    let mut mesh = Mesh::new(geom, m.clone());
    mesh.object.name = name.into();
    mesh.object.position.set(x, y, z);
    g.add(mesh);
}
fn group(name: &str, x: f32, y: f32, z: f32) -> Group {
    let mut g = Group::new();
    g.object.name = name.into();
    g.object.position.set(x, y, z);
    g
}
fn arm(
    side: &str,
    x: f32,
    shoulder_angle: f32,
    elbow_angle: f32,
    shell: &MeshStandardMaterial,
    joint: &MeshStandardMaterial,
) -> Group {
    let mut shoulder = group(&format!("{side} shoulder pivot"), x, 1.49, 0.0);
    shoulder.object.rotation.z = shoulder_angle;
    part(
        &mut shoulder,
        &format!("{side} shoulder ball"),
        SphereGeometry::new(0.145, 24, 12),
        joint,
        0.0,
        0.0,
        0.0,
    );
    part(
        &mut shoulder,
        &format!("{side} upper arm"),
        CapsuleGeometry::new(0.105, 0.28, 6, 20),
        shell,
        0.0,
        -0.22,
        0.0,
    );
    let mut elbow = group(&format!("{side} elbow pivot"), 0.0, -0.44, 0.0);
    elbow.object.rotation.z = elbow_angle;
    part(
        &mut elbow,
        &format!("{side} elbow ball"),
        SphereGeometry::new(0.115, 24, 12),
        joint,
        0.0,
        0.0,
        0.0,
    );
    part(
        &mut elbow,
        &format!("{side} forearm"),
        CapsuleGeometry::new(0.12, 0.17, 6, 20),
        shell,
        0.0,
        -0.19,
        0.0,
    );
    part(
        &mut elbow,
        &format!("{side} hand"),
        RoundedBoxGeometry::new(0.24, 0.20, 0.24, 3, 0.065),
        joint,
        0.0,
        -0.39,
        0.0,
    );
    shoulder.add(elbow);
    shoulder
}
fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("pollen-scout-output"));
    fs::create_dir_all(&output)?;
    let shell = mat("Honey enamel", 0xeab85c, 0.40, 0.08);
    let joint = mat("Graphite joints", 0x344d55, 0.58, 0.72);
    let base = mat("Sea-glass plinth", 0x346a6b, 0.70, 0.04);
    let visor = mat("Smoked visor", 0x152c38, 0.30, 0.25);
    let signal = MeshStandardMaterial {
        emissive: Color::hex(0x54ded1),
        emissive_intensity: 0.70,
        ..mat("Mint signal", 0x8cead7, 0.32, 0.0)
    };
    let mut figure = group("Pollen Scout", 0.0, 0.0, 0.0);
    part(
        &mut figure,
        "Display plinth",
        CylinderGeometry::new(1.04, 1.14, 0.18, 48, 1, false),
        &base,
        0.0,
        0.0,
        0.0,
    );
    for (side, x) in [("Left", -0.23), ("Right", 0.23)] {
        part(
            &mut figure,
            &format!("{side} boot"),
            RoundedBoxGeometry::new(0.34, 0.16, 0.55, 3, 0.05),
            &shell,
            x,
            0.17,
            0.08,
        );
        part(
            &mut figure,
            &format!("{side} leg"),
            CapsuleGeometry::new(0.11, 0.29, 6, 20),
            &joint,
            x,
            0.495,
            0.0,
        );
        part(
            &mut figure,
            &format!("{side} hip"),
            SphereGeometry::new(0.13, 24, 12),
            &joint,
            x,
            0.79,
            0.0,
        );
    }
    part(
        &mut figure,
        "Pelvis",
        RoundedBoxGeometry::new(0.72, 0.22, 0.46, 3, 0.07),
        &joint,
        0.0,
        0.85,
        0.0,
    );
    part(
        &mut figure,
        "Torso",
        RoundedBoxGeometry::new(0.86, 0.76, 0.58, 4, 0.13),
        &shell,
        0.0,
        1.27,
        0.0,
    );
    part(
        &mut figure,
        "Chest badge rim",
        TorusGeometry::new(0.16, 0.025, 12, 36),
        &joint,
        0.0,
        1.32,
        0.302,
    );
    part(
        &mut figure,
        "Chest signal",
        SphereGeometry::new(0.105, 24, 12),
        &signal,
        0.0,
        1.32,
        0.295,
    );
    part(
        &mut figure,
        "Neck",
        CylinderGeometry::new(0.16, 0.16, 0.26, 24, 1, false),
        &joint,
        0.0,
        1.72,
        0.0,
    );
    figure.add(arm("Left", -0.48, -0.16, -0.28, &shell, &joint));
    figure.add(arm("Right", 0.48, 0.48, 1.53, &shell, &joint));
    let mut head = group("Head pivot", 0.0, 2.08, 0.03);
    head.object.rotation.y = -0.12;
    part(
        &mut head,
        "Head shell",
        RoundedBoxGeometry::new(1.12, 0.76, 0.76, 5, 0.16),
        &shell,
        0.0,
        0.0,
        0.0,
    );
    part(
        &mut head,
        "Visor",
        RoundedBoxGeometry::new(0.86, 0.40, 0.085, 3, 0.035),
        &visor,
        0.0,
        0.0,
        0.376,
    );
    for (side, x) in [("Left", -0.20), ("Right", 0.20)] {
        part(
            &mut head,
            &format!("{side} eye"),
            SphereGeometry::new(0.074, 24, 12),
            &signal,
            x,
            0.035,
            0.425,
        );
    }
    part(
        &mut head,
        "Antenna stem",
        CylinderGeometry::new(0.036, 0.055, 0.29, 16, 1, false),
        &joint,
        0.23,
        0.47,
        0.0,
    );
    part(
        &mut head,
        "Antenna beacon",
        SphereGeometry::new(0.095, 24, 12),
        &signal,
        0.23,
        0.65,
        0.0,
    );
    figure.add(head);
    let mut scene = Scene::new();
    scene.add(figure);
    fs::write(output.join("pollen-scout.glb"), export_glb(&scene)?)?;
    let views = render_four_views_with_settings(
        &scene,
        512,
        512,
        StudioSettings {
            contact_shadow: true,
            antialias: true,
        },
    )?;
    fs::write(output.join("pollen-scout-views.png"), views.to_png()?)?;
    let report = inspect_studio(&scene)?;
    println!(
        "{} meshes; {} individually closed",
        report.meshes, report.closed_meshes
    );
    println!("Pollen Scout topology: {report:?}");
    assert_eq!(report.meshes, report.closed_meshes);
    assert_eq!(report.topology.inverted_normal_triangles, 0);
    Ok(())
}
