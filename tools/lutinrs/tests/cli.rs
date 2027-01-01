use std::{
    fs,
    process::{Command, Output},
};
const PIN: &str = "0123456789abcdef0123456789abcdef01234567";

fn invoke(dir: &std::path::Path, args: &[&str]) -> Output {
    // A shared test binary can embed another worktree's target directory.
    let cli = std::env::var_os("CARGO_BIN_EXE_lutinrs")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_lutinrs").into());
    Command::new(cli)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn passing(o: Output) {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}
fn failing(o: Output) {
    assert!(!o.status.success());
}

#[test]
fn validates_and_emits_both_shapes_without_overwriting() {
    let tmp = tempfile::tempdir().unwrap();
    for (file, contents) in [
        ("interface", include_str!("../specs/runnable.toml")),
        ("manifest", include_str!("../specs/receiver.toml")),
        (
            "cloud-activity",
            include_str!("../specs/cloud-activity.toml"),
        ),
        (
            "cloud-receiver",
            include_str!("../specs/cloud-receiver.toml"),
        ),
    ] {
        let spec = format!("{file}.toml");
        let output = format!("{file}.dex");
        fs::write(tmp.path().join(&spec), contents).unwrap();
        passing(invoke(tmp.path(), &["validate", &spec]));
        assert!(!tmp.path().join(&output).exists());
        passing(invoke(tmp.path(), &["emit", &spec, "-o", &output]));
        let before = fs::read(tmp.path().join(&output)).unwrap();
        assert_eq!(&before[..4], b"dex\n");
        failing(invoke(tmp.path(), &["emit", &spec, "-o", &output]));
        assert_eq!(fs::read(tmp.path().join(&output)).unwrap(), before);
    }
}

#[test]
fn rejects_invalid_specs_without_leaving_output() {
    let tmp = tempfile::tempdir().unwrap();
    let spec = include_str!("../specs/runnable.toml");
    for bad in [
        spec.replace("ret = \"V\"", "ret = \"[V\""),
        format!("typo = 1\n{spec}"),
    ] {
        fs::write(tmp.path().join("bad.toml"), bad).unwrap();
        failing(invoke(tmp.path(), &["emit", "bad.toml", "-o", "bad.dex"]));
        assert!(!tmp.path().join("bad.dex").exists());
    }
}

#[test]
fn scaffold_is_independent_and_pins_both_dependency_roles() {
    let tmp = tempfile::tempdir().unwrap();
    passing(invoke(
        tmp.path(),
        &[
            "new",
            "demo-app",
            "--callback-only",
            "--rev",
            PIN,
            "--package-id",
            "dev.example.demo",
        ],
    ));
    let app = tmp.path().join("demo-app");
    let manifest = fs::read_to_string(app.join("Cargo.toml")).unwrap();
    assert_eq!(manifest.matches(PIN).count(), 2);
    assert!(!manifest.contains("../.."));
    assert!(manifest.contains("dev.example.demo"));
    assert!(fs::read_to_string(app.join("callback.rs"))
        .unwrap()
        .contains("Ldev/example/demo/Callback;"));
    let source = fs::read_to_string(app.join("src/lib.rs")).unwrap();
    assert!(source.contains("dev.example.demo"));
    assert!(!source.contains("dev.lutinrs.runnable"));
    assert!(!source.contains("CloudReceiver"));
    assert!(!source.contains("CloudActivity"));
    assert!(!source.contains("verify_app_preferences"));
    assert!(source.contains("binding::bind_embedded"));
    assert_eq!(
        fs::read(app.join("assets/lutinrs-smoke.txt")).unwrap(),
        b"LutinRS packaged asset fixture\n"
    );
    failing(invoke(tmp.path(), &["new", "demo-app", "--rev", PIN]));
    assert_eq!(
        fs::read_to_string(app.join("Cargo.toml")).unwrap(),
        manifest
    );
}

/// The starter is the first code anyone copies; it must follow API changes.
#[test]
fn starter_compiles_against_this_checkout() {
    let tmp = tempfile::tempdir().unwrap();
    passing(invoke(tmp.path(), &["new", "first-app"]));
    let app = tmp.path().join("first-app");
    for file in ["Cargo.toml", "AGENTS.md", ".cargo/config.toml", "res/values/colors.xml"] {
        let text = fs::read_to_string(app.join(file)).unwrap();
        assert!(["@NAME@", "@PACKAGE@", "@SOURCE@", "@LIBRARY@"].iter().all(|p| !text.contains(p)), "{file}");
    }
    let source = fs::read_to_string(app.join("src/lib.rs")).unwrap();
    assert!(source.contains("fn clicked(&mut self, id: Id,"));
    assert!(!source.contains("fn click("));
    failing(invoke(tmp.path(), &["new", "first-app"]));
    let check = Command::new(env!("CARGO")).current_dir(&app).args(["check", "--quiet"]).output().unwrap();
    passing(check);

    // Pinned code may predate Id and clicked. Generation must work offline.
    passing(invoke(tmp.path(), &["new", "pinned-app", "--rev", PIN]));
    let pinned = fs::read_to_string(tmp.path().join("pinned-app/src/lib.rs")).unwrap();
    assert!(pinned.contains("fn click(&mut self, id: i32,"));
    assert!(!pinned.contains("Id") && !pinned.contains("fn clicked("));
    for (name, value) in [("STATUS", 1), ("START", 2), ("CANCEL", 3)] {
        assert!(pinned.contains(&format!("const {name}: i32 = {value};")));
    }
}

#[test]
fn invalid_scaffold_inputs_do_not_create_directories() {
    let tmp = tempfile::tempdir().unwrap();
    failing(invoke(tmp.path(), &["new", "demo", "--rev", "main"]));
    failing(invoke(
        tmp.path(),
        &["new", "demo", "--rev", PIN, "--package-id", "no-dots"],
    ));
    failing(invoke(tmp.path(), &["new", "../outside", "--rev", PIN]));
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn capabilities_reports_explicit_android_api_and_abi_without_acting_on_a_device() {
    let tmp = tempfile::tempdir().unwrap();
    for (api, abi, frame, image) in [
        (
            "26",
            "arm64-v8a",
            "frame-timestamp\t24\tneeds-runtime-probe",
            "native-image-decode\t30\ttoo-old",
        ),
        (
            "26",
            "armeabi-v7a",
            "frame-timestamp\t29\ttoo-old",
            "native-image-decode\t30\ttoo-old",
        ),
        (
            "35",
            "x86_64",
            "frame-timestamp\t24\tneeds-runtime-probe",
            "native-image-decode\t30\tneeds-runtime-probe",
        ),
    ] {
        let result = invoke(tmp.path(), &["capabilities", "--api", api, "--abi", abi]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = String::from_utf8(result.stdout).unwrap();
        assert_eq!(
            output.lines().next(),
            Some("capability\tminimum_api\teligibility")
        );
        assert!(output.lines().any(|line| line == frame));
        assert!(output.lines().any(|line| line == image));
        assert!(output.lines().any(|line| line == "egl-frame-event-timestamps	26	needs-runtime-probe"));
        let layer_status = if api == "26" { "too-old" } else { "needs-runtime-probe" };
        assert!(output.lines().any(|line| line == format!("own-surface-layer-placement	31	{layer_status}")));
        assert!(output.lines().any(|line| line == format!("app-owned-voip-mute-observation	34	{layer_status}")));
        assert!(output
            .lines()
            .any(|line| line == "read-only-shared-snapshot\t26\tapi-eligible"));
        assert!(output
            .lines()
            .any(|line| line == "aaudio-playback-timestamp\t26\tneeds-runtime-probe"));
    }
    for api in [18, 19, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35] {
        let api_arg = api.to_string();
        let run = invoke(tmp.path(), &["capabilities", "--api", &api_arg, "--abi", "arm64-v8a"]);
        assert!(run.status.success());
        let output = String::from_utf8(run.stdout).unwrap();
        for (name, floor) in [
            ("app-device-protected-context", 24),
            ("app-private-preference-listener", 26),
            ("app-magnetic-field-queue", 26),
            ("system-font-catalog", 29),
            ("gallery-image-publication", 29),
            ("published-gallery-image-sharesheet", 29),
            ("window-preallocation-hint", 30),
            ("native-image-animation-metadata", 31),
            ("app-committed-back", 33),
            ("app-predictive-back", 34),
            ("native-image-crop", 30),
            ("native-image-straight-alpha", 30),
            ("native-image-half-float", 30),
            ("native-image-target-color-space", 30),
            ("adpf-scoped-workers", 33),
            ("adpf-worker-replacement", 34),
            ("native-jpeg-webp-encode", 30),
            ("native-image-animation", 31),
            ("app-owned-voip-disconnect-reason", 34),
            ("aaudio-exact-output-device", 26),
            ("aaudio-boottime-playback-timestamp", 26),
            ("created-document-write", 19),
            ("selected-document-open-cancellation", 19),
            ("selected-document-no-replace-publication", 30),
            ("selected-camera-availability", 24),
            ("selected-camera-availability-wake", 24),
            ("camera-dynamic-range-profiles", 33),
            ("own-dialer-role-observation", 29),
            ("app-owned-voip-admission", 34),
            ("native-motion-button-transition", 33),
            ("aaudio-reported-output-usage", 28),
            ("app-owned-voip-call-identity", 34),
            ("camera-lens-pose", 24),
        ] {
            let expected = if api < floor { "too-old" } else { "needs-runtime-probe" };
            let row = format!("{name}\t{floor}\t{expected}");
            assert_eq!(output.lines().filter(|line| *line == row).count(), 1);
        }
    }
    failing(invoke(
        tmp.path(),
        &["capabilities", "--api", "0", "--abi", "arm64-v8a"],
    ));
    failing(invoke(
        tmp.path(),
        &["capabilities", "--api", "35", "--abi", "host"],
    ));
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn private_service_callback_cli_emits_exact_app_dex_without_overwriting() {
    let tmp = tempfile::tempdir().unwrap();
    let file = "service.dex";
    passing(invoke(tmp.path(), &[
        "private-service-callback", "--package-id", "dev.example.owned", "--output", file,
    ]));
    let expected = lutin_android_bridge::private_service_connection_spec(
        "Ldev/example/owned/LutinRsPrivateServiceConnection;"
    ).emit_dex().unwrap();
    assert_eq!(fs::read(tmp.path().join(file)).unwrap(), expected);
    failing(invoke(tmp.path(), &[
        "private-service-callback", "--package-id", "dev.example.owned", "--output", file,
    ]));
    assert_eq!(fs::read(tmp.path().join(file)).unwrap(), expected);
    for wrong in ["dev.example.ownedX.Other", "dev.other.Other", "dev.example.owned.Bad/Name"] {
        failing(invoke(tmp.path(), &[
            "private-service-callback", "--package-id", "dev.example.owned",
            "--class", wrong, "--output", "refused.dex",
        ]));
        assert!(!tmp.path().join("refused.dex").exists());
    }
    passing(invoke(tmp.path(), &[
        "private-service-callback", "--package-id", "dev.example.owned",
        "--class", "dev.example.owned.Custom", "--output", "custom.dex",
    ]));
    let custom = lutin_android_bridge::private_service_connection_spec("Ldev/example/owned/Custom;")
        .emit_dex().unwrap();
    assert_eq!(fs::read(tmp.path().join("custom.dex")).unwrap(), custom);
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
}
