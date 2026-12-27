//! Package the result-aware NativeActivity for a standalone cargo-apk debug app.
//! No Java compilation. The DEX and .so share a single native method contract.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("{} failed: {status}", cmd.get_program().to_string_lossy()).into());
    }
    Ok(())
}
fn tools(sdk: &Path) -> Result<PathBuf> {
    let mut versions = Vec::new();
    for entry in fs::read_dir(sdk.join("build-tools"))? {
        let entry = entry?;
        if let Ok(v) = entry
            .file_name()
            .to_string_lossy()
            .split('.')
            .map(str::parse::<u32>)
            .collect::<std::result::Result<Vec<_>, _>>()
        {
            if entry.path().join("lib/apksigner.jar").is_file() {
                versions.push((v, entry.path()));
            }
        }
    }
    Ok(versions
        .into_iter()
        .max()
        .ok_or("Android build-tools not installed")?
        .1)
}

pub fn build(target: &str) -> Result<()> {
    let abi = match target {
        "aarch64-linux-android" => "arm64-v8a",
        "x86_64-linux-android" => "x86_64",
        _ => return Err("ui-apk supports aarch64-linux-android and x86_64-linux-android".into()),
    };
    let root = env::current_dir()?;
    let cargo: toml::Value = toml::from_str(&fs::read_to_string(root.join("Cargo.toml"))?)?;
    let android = cargo
        .get("package")
        .and_then(|p| p.get("metadata"))
        .and_then(|m| m.get("android"))
        .ok_or("run in a standalone Android app directory")?;
    let sdk = PathBuf::from(env::var_os("ANDROID_HOME").ok_or("set ANDROID_HOME")?);
    let tools = tools(&sdk)?;
    let level = android
        .get("sdk")
        .and_then(|s| s.get("target_sdk_version"))
        .and_then(|s| s.as_integer())
        .ok_or("set target_sdk_version")?;
    let jar = sdk.join(format!("platforms/android-{level}/android.jar"));
    let store = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or("no home directory")?
        .join(".android/debug.keystore");
    let tool = |name: &str| Command::new(tools.join(format!("{name}{}", env::consts::EXE_SUFFIX)));
    run(Command::new("cargo")
        .env("CARGO_BUILD_BUILD_DIR", "target")
        .args(["apk", "build", "--target", target]))?;
    let apk = root.join("target/debug/apk");
    let manifest = fs::read_to_string(apk.join("AndroidManifest.xml"))?;
    const BASE: &str = "android:name=\"android.app.NativeActivity\"";
    const NO_CODE: &str = "android:hasCode=\"false\"";
    if manifest.matches(BASE).count() != 1 || manifest.matches(NO_CODE).count() != 1 {
        return Err("expected cargo-apk's single NativeActivity with hasCode=false".into());
    }
    let library = manifest
        .split_once("android:name=\"android.app.lib_name\" android:value=\"")
        .and_then(|(_, s)| s.split_once('"'))
        .map(|(name, _)| name)
        .ok_or("missing native library metadata")?;
    let dex = lutin_android_bridge::ui::activity_dex(library)?;
    let lib_path = format!("lib/{abi}/lib{library}.so");
    if !apk.join(&lib_path).is_file() {
        return Err("expected the cargo-apk native library for this ABI".into());
    }
    let dir = root.join("target/debug/ui-apk");
    fs::create_dir_all(&dir)?;
    let xml = manifest
        .replace(BASE, "android:name=\"dev.lutinrs.ui.ResultActivity\"")
        .replace(NO_CODE, "android:hasCode=\"true\"");
    let xml = if xml.contains("android:allowBackup=") {
        xml
    } else {
        xml.replacen(
            "<application ",
            "<application android:allowBackup=\"false\" ",
            1,
        )
    };
    let xml = if level >= 33 {
        xml.replacen(
            "<application ",
            "<application android:enableOnBackInvokedCallback=\"true\" ",
            1,
        )
    } else {
        xml
    };
    // Only a file manager needs a provider. It is not exported and accepts
    // explicit read-only URI grants for individual files only.
    let manager = manifest.contains("android:name=\"android.permission.MANAGE_EXTERNAL_STORAGE\"");
    let xml = if manager {
        let package = android
            .get("package")
            .and_then(|v| v.as_str())
            .ok_or("missing package")?;
        if !package
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_'))
        {
            return Err("invalid package name".into());
        }
        fs::write(dir.join("classes2.dex"), viewer_dex(library)?)?;
        xml.replacen("</application>",&format!(r#"<provider android:name="dev.lutinrs.ui.ViewerProvider" android:authorities="{package}.viewer" android:exported="false" android:grantUriPermissions="true"/></application>"#),1)
    } else {
        xml
    };
    fs::write(dir.join("AndroidManifest.xml"), xml)?;
    fs::write(dir.join("classes.dex"), dex)?;
    let unsigned = dir.join("unsigned.apk");
    let mut package = tool("aapt");
    package
        .args(["package", "-f", "-M"])
        .arg(dir.join("AndroidManifest.xml"))
        .arg("-I")
        .arg(jar)
        .arg("-F")
        .arg(&unsigned);
    for (key, flag) in [("resources", "-S"), ("assets", "-A")] {
        if let Some(folder) = android.get(key).and_then(|v| v.as_str()) {
            package.arg(flag).arg(root.join(folder));
        }
    }
    run(&mut package)?;
    run(tool("aapt")
        .current_dir(&dir)
        .arg("add")
        .arg(&unsigned)
        .arg("classes.dex"))?;
    if manager {
        run(tool("aapt")
            .current_dir(&dir)
            .arg("add")
            .arg(&unsigned)
            .arg("classes2.dex"))?;
    }
    run(tool("aapt")
        .current_dir(&apk)
        .arg("add")
        .arg(&unsigned)
        .arg(lib_path))?;
    let aligned = dir.join("aligned.apk");
    run(tool("zipalign")
        .args(["-f", "4"])
        .arg(unsigned)
        .arg(&aligned))?;
    let signer = tools.join("lib/apksigner.jar");
    let java = env::var_os("JAVA_HOME")
        .map(|home| {
            PathBuf::from(home)
                .join("bin")
                .join(format!("java{}", env::consts::EXE_SUFFIX))
        })
        .unwrap_or_else(|| PathBuf::from("java"));
    let output = dir.join(format!("{library}-{abi}.apk"));
    run(Command::new(&java)
        .arg("-jar")
        .arg(&signer)
        .args(["sign", "--ks"])
        .arg(store)
        .args(["--ks-pass", "pass:android", "--out"])
        .arg(&output)
        .arg(aligned))?;
    run(Command::new(&java)
        .arg("-jar")
        .arg(signer)
        .arg("verify")
        .arg(&output))?;
    println!("Result-aware debug APK: {}", output.display());
    Ok(())
}

fn viewer_dex(library: &str) -> Result<Vec<u8>> {
    use lutin_android_bridge::{manifest_class, Method};
    const URI: &str = "Landroid/net/Uri;";
    const VALUES: &str = "Landroid/content/ContentValues;";
    const STR: &str = "Ljava/lang/String;";
    const STRS: &str = "[Ljava/lang/String;";
    Ok(manifest_class(
        "Ldev/lutinrs/ui/ViewerProvider;",
        "Landroid/content/ContentProvider;",
        library,
        &[
            Method {
                name: "onCreate",
                params: &[],
                ret: "Z",
            },
            Method {
                name: "getType",
                params: &[URI],
                ret: STR,
            },
            Method {
                name: "query",
                params: &[URI, STRS, STR, STRS, STR],
                ret: "Landroid/database/Cursor;",
            },
            Method {
                name: "insert",
                params: &[URI, VALUES],
                ret: URI,
            },
            Method {
                name: "delete",
                params: &[URI, STR, STRS],
                ret: "I",
            },
            Method {
                name: "update",
                params: &[URI, VALUES, STR, STRS],
                ret: "I",
            },
            Method {
                name: "openFile",
                params: &[URI, STR],
                ret: "Landroid/os/ParcelFileDescriptor;",
            },
        ],
    )?)
}
