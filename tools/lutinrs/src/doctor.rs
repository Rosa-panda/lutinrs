//! Say what the Android build is missing and the command that fixes it.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const EXE: &str = env::consts::EXE_SUFFIX;

fn succeeds(command: &mut Command) -> bool {
    command.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

const NDK_KEYS: [&str; 4] = ["ANDROID_NDK_ROOT", "ANDROID_NDK_PATH", "ANDROID_NDK_HOME", "NDK_HOME"];

/// The newest NDK installed inside the SDK, where sdkmanager puts it.
fn bundled_ndk() -> Option<PathBuf> {
    let sdk = PathBuf::from(env::var_os("ANDROID_HOME")?);
    entries(&sdk.join("ndk")).into_iter().filter(|p| p.join("toolchains/llvm").is_dir()).max_by_key(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        name.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>()
    })
}

/// `level` is the application's target SDK. Returns one line per problem.
pub fn problems(target: &str, level: i64) -> Vec<String> {
    let mut out = Vec::new();
    if !succeeds(Command::new("cargo").args(["apk", "--help"])) {
        out.push("cargo-apk is missing: cargo install cargo-apk --locked".into());
    }
    let std_ready = Command::new("rustc").args(["--print", "target-libdir", "--target", target]).output()
        .is_ok_and(|o| Path::new(String::from_utf8_lossy(&o.stdout).trim()).is_dir());
    if !std_ready { out.push(format!("Rust target is missing: rustup target add {target}")); }

    let java = env::var_os("JAVA_HOME").map(|h| PathBuf::from(h).join("bin").join(format!("java{EXE}")));
    match java {
        Some(java) if !java.is_file() => out.push(format!("JAVA_HOME is wrong, {} does not exist: set it to a JDK 17 directory", java.display())),
        None if !succeeds(Command::new("java").arg("-version")) => {
            out.push("Java is missing (only for signing): install JDK 17 and set JAVA_HOME to its directory".into());
        }
        _ => {}
    }

    let Some(sdk) = env::var_os("ANDROID_HOME").map(PathBuf::from).filter(|p| p.is_dir()) else {
        let usual = env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Android/Sdk"))
            .into_iter().chain(env::var_os("HOME").map(|d| PathBuf::from(d).join("Android/Sdk"))).find(|p| p.is_dir());
        out.push(match usual {
            Some(found) => format!("ANDROID_HOME is not set: set it to the SDK found at {}", found.display()),
            None => "Android SDK is missing: install https://developer.android.com/studio#command-line-tools-only and set ANDROID_HOME to its directory".into(),
        });
        return out;
    };
    let mut packages = Vec::new();
    if !entries(&sdk.join("build-tools")).iter().any(|p| p.join("lib/apksigner.jar").is_file()) {
        packages.push("build-tools;36.0.0".to_string());
    }
    if !sdk.join(format!("platforms/android-{level}/android.jar")).is_file() {
        packages.push(format!("platforms;android-{level}"));
    }
    let ndk = NDK_KEYS.iter().find_map(|k| Some((k, PathBuf::from(env::var_os(k)?))));
    match ndk {
        Some((key, dir)) if !dir.is_dir() => out.push(format!("{key} points to {}, which does not exist: correct or unset it", dir.display())),
        None if bundled_ndk().is_none() => packages.push("ndk;28.2.13676358".into()),
        _ => {}
    }
    if !packages.is_empty() {
        let list = packages.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(" ");
        out.push(format!("packages are missing from the SDK at {}: sdkmanager {list}", sdk.display()));
    }
    out
}

/// The target SDK declared by the application in the current directory.
pub fn target_sdk(dir: &Path) -> Result<i64, Box<dyn std::error::Error>> {
    let file = dir.join("Cargo.toml");
    let text = fs::read_to_string(&file)
        .map_err(|_| format!("{} does not exist: run this in an application directory, or create one with `cargo lutinrs new`", file.display()))?;
    let cargo: toml::Value = toml::from_str(&text)?;
    let at = |keys: &[&str]| keys.iter().try_fold(&cargo, |v, k| v.get(k)).cloned();
    if at(&["package", "metadata", "android"]).is_none() {
        return Err(format!("{} has no [package.metadata.android]: this is not an Android application", file.display()).into());
    }
    at(&["package", "metadata", "android", "sdk", "target_sdk_version"]).and_then(|v| v.as_integer())
        .ok_or_else(|| "add target_sdk_version = 35 under [package.metadata.android.sdk]".into())
}

pub fn require(target: &str, level: i64) -> Result<(), Box<dyn std::error::Error>> {
    let problems = problems(target, level);
    if problems.is_empty() {
        // cargo-apk only looks at these variables, not inside the SDK.
        if NDK_KEYS.iter().all(|k| env::var_os(k).is_none()) {
            if let Some(ndk) = bundled_ndk() { env::set_var(NDK_KEYS[0], ndk); }
        }
        return Ok(());
    }
    Err(format!("{} problem(s) in the Android build environment:\n  - {}", problems.len(), problems.join("\n  - ")).into())
}
