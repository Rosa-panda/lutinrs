//! Reuse the Runnable build files with a minimal application template.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

const MANIFEST: &str = include_str!("../../../examples/runnable/Cargo.toml");
const BUILD: &str = include_str!("../templates/build.rs");
const CALLBACK: &str = include_str!("../../../examples/runnable/callback.rs");
const APP: &str = include_str!("../templates/app.rs");
const EXISTING_HOST: &str = include_str!("../templates/host_android_activity.rs");
const DIRECT_HOST: &str = include_str!("../templates/host_direct_native.rs");
const VISIBLE_DIRECT_HOST: &str = include_str!("../templates/host_direct_visible.rs");
const ACTIVITY_DEP: &str = "android-activity = { version = \"0.6.2\", features = [\"native-activity\"] }\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityHost {
    AndroidActivity,
    DirectNative,
    DirectNativeVisible,
}
const ASSET: &[u8] = include_bytes!("../../../examples/runnable/assets/lutinrs-smoke.txt");
const OLD_ID: &str = "dev.lutinrs.runnable";
const OLD_CLASS: &str = "Ldev/lutinrs/runnable/Callback;";

pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

pub fn valid_package_id(id: &str) -> bool {
    id.len() <= 150
        && id.contains('.')
        && id.split('.').all(|s| {
            s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

/// Validate the name, revision and package before touching the disk.
pub fn checked_ids(
    name: &str,
    rev: Option<&str>,
    package_id: Option<&str>,
) -> Result<String, Box<dyn std::error::Error>> {
    let valid_name = (1..=64).contains(&name.len())
        && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !valid_name {
        return Err("project name must start with a-z and contain only a-z, digits, underscores or hyphens (64 bytes max)".into());
    }
    if rev.is_some_and(|rev| rev.len() != 40 || !rev.bytes().all(|c| c.is_ascii_hexdigit())) {
        return Err("rev must be one exact 40-character Git commit".into());
    }
    let default_id = format!("dev.lutinrs.{}", name.replace('-', "_"));
    let id = package_id.unwrap_or(&default_id);
    if !valid_package_id(id) {
        return Err(
            "package ID requires dot-separated ASCII identifiers starting with a letter".into(),
        );
    }
    Ok(id.into())
}

pub fn create(
    path: &Path,
    name: &str,
    rev: &str,
    package_id: Option<&str>,
    host: ActivityHost,
) -> Result<(), Box<dyn std::error::Error>> {
    let id = &checked_ids(name, Some(rev), package_id)?;

    if MANIFEST.matches("path = \"../..\"").count() != 2
        || CALLBACK.matches(OLD_CLASS).count() != 1
        || MANIFEST.matches(OLD_ID).count() != 1
        || APP.matches(OLD_ID).count() != 1
        || MANIFEST.matches(ACTIVITY_DEP).count() != 1
    {
        return Err("starter template layout changed; update the generator".into());
    }
    let pin = format!("git = \"https://github.com/Rosa-panda/lutinrs.git\", rev = \"{rev}\"");
    // The callback starter uses only the core. Do not propagate the runnable
    // fixture's optional capabilities into either role of a pinned dependency.
    let dependency = format!("lutin-android-bridge = {{ {pin}, default-features = false }}");
    let mut manifest = String::new();
    for line in MANIFEST.lines() {
        manifest.push_str(if line.starts_with("lutin-android-bridge = ") { &dependency } else { line });
        manifest.push('\n');
    }
    let manifest = manifest
        .replace("lutinrs-runnable-demo", name)
        .replace("LutinRS callback demo", name)
        .replace(OLD_ID, id);
    let (manifest, host_source, host_name) = match host {
        ActivityHost::AndroidActivity => (manifest, EXISTING_HOST, "android-activity host"),
        ActivityHost::DirectNative => (
            manifest.replace(ACTIVITY_DEP, ""),
            DIRECT_HOST,
            "LutinRS direct NativeActivity host",
        ),
        ActivityHost::DirectNativeVisible => (
            manifest.replace(ACTIVITY_DEP, ""),
            VISIBLE_DIRECT_HOST,
            "LutinRS direct NativeActivity host with one visible frame",
        ),
    };
    let class = format!("L{}/Callback;", id.replace('.', "/"));
    let callback = CALLBACK.replace(OLD_CLASS, &class);
    let app = format!("{}\n{host_source}", APP.replace(OLD_ID, id));
    let mut readme = format!("# {name}\n\nStandalone ARM64 Android Runnable smoke app ({host_name}). Bridge revision: `{rev}`.\n\nWith Android SDK/NDK and cargo-apk installed, run `cargo apk build`. On an Android 15+ device start package `{id}` and check `adb logcat -s lutinrs-demo:I` for the callback line.\n");
    if host == ActivityHost::DirectNativeVisible {
        readme.push_str("\nThe starter draws an amber vertical stripe on a dark window at create, resize or redraw. Each buffer and window ref stays inside its native callback; there is no display loop or Java glue. A successful native post is not by itself proof of screen presentation.\n");
    }

    // Atomic refusal if the destination already exists, including empty directories.
    fs::create_dir(path)?;
    fs::create_dir(path.join("src"))?;
    fs::create_dir(path.join("assets"))?;
    write_new(&path.join("assets/lutinrs-smoke.txt"), ASSET)?;
    for (name, content) in [
        ("Cargo.toml", manifest.as_str()),
        ("build.rs", BUILD),
        ("callback.rs", callback.as_str()),
        ("src/lib.rs", app.as_str()),
        ("README.md", readme.as_str()),
        (".gitignore", "/target/\n*.apk\n"),
    ] {
        write_new(&path.join(name), content.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_host_changes_only_lifecycle_dependency_and_entry() {
        let root = tempfile::tempdir().unwrap();
        let rev = "0123456789abcdef0123456789abcdef01234567";
        let package = "dev.example.smoke";
        for (name, host) in [
            ("bridge", ActivityHost::AndroidActivity),
            ("direct", ActivityHost::DirectNative),
            ("visible", ActivityHost::DirectNativeVisible),
        ] {
            let dir = root.path().join(name);
            create(&dir, name, rev, Some(package), host).unwrap();
            let app = fs::read_to_string(dir.join("src/lib.rs")).unwrap();
            let manifest = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            assert_eq!(manifest.matches(rev).count(), 2);
            assert!(app.contains(package));
            assert!(app.contains("Android delivered Runnable.run() to Rust"));
            assert_eq!(manifest.contains("android-activity ="), host == ActivityHost::AndroidActivity);
            assert_eq!(app.contains("rust_native_activity!(DirectConsumer)"), host != ActivityHost::AndroidActivity);
            assert_eq!(app.contains("Native first-frame submitted"), host == ActivityHost::DirectNativeVisible);
            assert!(create(&dir, name, rev, Some(package), host).is_err());
        }
    }
}
