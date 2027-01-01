//! Package the result-aware NativeActivity for a standalone cargo-apk app,
//! debug-signed by default or release-signed with the developer's own key.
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

/// Where cargo, and cargo-apk with it, puts build output: `./target`, unless
/// `CARGO_TARGET_DIR` or `build.target-dir` moves it.
fn target_dir(root: &Path) -> Result<PathBuf> {
    let out = Command::new("cargo")
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !out.status.success() {
        return Err(format!("cargo metadata failed: {}", out.status).into());
    }
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let dir = metadata["target_directory"]
        .as_str()
        .ok_or("cargo metadata did not report target_directory")?;
    Ok(PathBuf::from(dir))
}

// The host tool can have different features from the app. Ask Cargo for the
// target's resolved normal dependencies, including defaults and forwarded
// features, but not host build dependencies, proc macros or tests.
fn require_vpn(root: &Path, target: &str) -> Result<()> {
    let out = Command::new("cargo")
        .current_dir(root)
        .args(["tree", "--target", target, "--edges", "normal,no-proc-macro",
               "--prefix", "none", "--format", "{p}\t{f}", "--color", "never"])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !out.status.success() {
        return Err(format!("cargo tree failed: {}", out.status).into());
    }
    if !String::from_utf8(out.stdout)?.lines().any(|line| {
        line.starts_with("lutin-android-bridge ") && line.rsplit_once('\t').is_some_and(|(_, features)| {
            features.split(',').any(|f| f == "vpn")
        })
    }) {
        return Err("vpn = true requires feature `vpn` on the app's lutin-android-bridge dependency".into());
    }
    Ok(())
}

pub fn build(target: &str, release: bool) -> Result<()> {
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
    let enabled = |key: &str| -> Result<bool> {
        match android.get(key) {
            None => Ok(false),
            Some(v) => v
                .as_bool()
                .ok_or_else(|| format!("{key} must be a boolean").into()),
        }
    };
    let vpn = enabled("vpn")?;
    if vpn {
        require_vpn(&root, target)?;
    }
    let packages = enabled("query_all_packages")?;
    let list = |key: &str| -> Result<Vec<&str>> {
        let Some(value) = android.get(key) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for v in value
            .as_array()
            .ok_or_else(|| format!("{key} must be a string array"))?
        {
            let item = v
                .as_str()
                .ok_or_else(|| format!("expected string in {key}"))?;
            if out.contains(&item) {
                return Err(format!("duplicate {key} entry: {item}").into());
            }
            out.push(item);
        }
        Ok(out)
    };
    // Absent: Android's default. A value is written as android:allowBackup.
    let backup = match android.get("allow_backup") {
        None => None,
        Some(v) => Some(v.as_bool().ok_or("allow_backup must be a boolean")?),
    };
    let services = list("foreground_services")?;
    let helpers = list("helpers")?;
    for name in &helpers {
        if name.is_empty()
            || name.starts_with('-')
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(format!("invalid helper name: {name}").into());
        }
    }
    let sdk = PathBuf::from(env::var_os("ANDROID_HOME").ok_or("set ANDROID_HOME")?);
    let tools = tools(&sdk)?;
    let sdk_table = android.get("sdk");
    let level = sdk_table
        .and_then(|s| s.get("target_sdk_version"))
        .and_then(|s| s.as_integer())
        .ok_or("set target_sdk_version")?;
    supported_min_sdk(sdk_table.and_then(|s| s.get("min_sdk_version")).and_then(|s| s.as_integer()))?;
    let jar = sdk.join(format!("platforms/android-{level}/android.jar"));
    let profile = if release { "release" } else { "debug" };
    let debug_key = debug_keystore(
        env::var_os("ANDROID_SDK_HOME").map(PathBuf::from),
        env::var_os("ANDROID_USER_HOME").map(PathBuf::from),
        env::var_os("USERPROFILE")
            .or_else(|| env::var_os("HOME"))
            .map(PathBuf::from),
    )
    .ok_or("no home directory")?;
    let key = if release {
        // cargo-apk signs its own intermediate APK before this tool repackages
        // it, and ndk-build passes that password on apksigner's command line.
        // It gets the debug key instead; the real key signs only the final APK.
        if !debug_key.is_file() {
            return Err(format!(
                "debug keystore not found at {}: run `cargo lutinrs apk` once without --release to create it",
                debug_key.display()
            )
            .into());
        }
        release_key(&root, android)?
    } else {
        (debug_key.clone(), DEBUG_PASSWORD.to_owned())
    };
    for key_dir in ["assets", "resources"] {
        if let Some(folder) = android.get(key_dir).and_then(|v| v.as_str()) {
            outside_package(&key.0, &root.join(folder))?;
        }
    }
    let tool = |name: &str| Command::new(tools.join(format!("{name}{}", env::consts::EXE_SUFFIX)));
    // Read cargo-apk's output where it really is: with CARGO_TARGET_DIR set, an
    // old ./target would otherwise be packaged without any error.
    let output_dir = target_dir(&root)?;
    // cargo-apk's apk/ and the ui-apk/ intermediates are shared by every ABI of
    // a profile, so builds of one profile run one at a time.
    fs::create_dir_all(output_dir.join(profile))?;
    let lock = fs::File::create(output_dir.join(profile).join(".lutinrs-apk.lock"))?;
    lock.lock()?;
    let mut build = cargo_apk(&debug_key);
    build.args(["apk", "build", "--target", target]);
    if release {
        // cargo-apk then also sets android:debuggable="false". It signs its
        // intermediate APK with the debug key from cargo_apk(); only the
        // manifest and the .so are taken from it.
        build.arg("--release");
    }
    if !helpers.is_empty() {
        build.arg("--lib");
    }
    run(&mut build)?;
    let apk = output_dir.join(profile).join("apk");
    let manifest = fs::read_to_string(apk.join("AndroidManifest.xml"))?;
    if release {
        not_debuggable(&manifest)?;
    }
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
    let dir = output_dir.join(profile).join("ui-apk");
    fs::create_dir_all(&dir)?;
    let xml = manifest
        .replace(BASE, "android:name=\"dev.lutinrs.ui.ResultActivity\"")
        .replace(NO_CODE, "android:hasCode=\"true\"");
    let xml = with_backup(xml, backup)?;
    // The library redraws through App::configuration_changed. A change missing
    // here makes Android recreate the Activity and lose the application state.
    let mut handled = String::from(
        "mcc|mnc|locale|touchscreen|keyboard|keyboardHidden|navigation|orientation|\
         screenLayout|uiMode|screenSize|smallestScreenSize|layoutDirection|colorMode|\
         density|fontScale",
    );
    if level >= 31 {
        handled.push_str("|fontWeightAdjustment");
    }
    // Android 14 recreates the Activity when the user picks a grammatical gender.
    if level >= 34 {
        handled.push_str("|grammaticalGender");
    }
    let xml = match xml.split_once("android:configChanges=\"") {
        Some((head, rest)) => {
            let (_, tail) = rest.split_once('"').ok_or("malformed configChanges")?;
            format!("{head}android:configChanges=\"{handled}\"{tail}")
        }
        None => xml.replacen(
            "<activity ",
            &format!("<activity android:configChanges=\"{handled}\" "),
            1,
        ),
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
    let mut xml = xml;
    if let Some(label) = android.get("process_text") {
        let label = label.as_str().ok_or("process_text must be a string, the menu label")?;
        let label = label.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
        // The same screen under a second name, with the platform's text contract.
        // NativeActivity looks for its library in the metadata of the name it was started by.
        xml = xml.replacen("</application>", &format!(r#"<activity-alias android:name="dev.lutinrs.ui.ProcessText"
            android:targetActivity="dev.lutinrs.ui.ResultActivity" android:exported="true" android:label="{label}">
            <meta-data android:name="android.app.lib_name" android:value="{library}"/>
            <intent-filter><action android:name="android.intent.action.PROCESS_TEXT"/>
            <category android:name="android.intent.category.DEFAULT"/><data android:mimeType="text/plain"/></intent-filter>
        </activity-alias></application>"#), 1);
    }
    if !helpers.is_empty() {
        if xml.contains("android:extractNativeLibs=") {
            xml = xml.replace(
                r#"android:extractNativeLibs="false""#,
                r#"android:extractNativeLibs="true""#,
            );
        } else {
            xml = xml.replacen(
                "<application ",
                r#"<application android:extractNativeLibs="true" "#,
                1,
            );
        }
    }
    let mut permission = |name: &str| {
        let attr = format!(r#"android:name="android.permission.{name}""#);
        if !xml.contains(&attr) {
            xml = xml.replacen(
                "<application ",
                &format!("<uses-permission {attr}/><application "),
                1,
            );
        }
    };
    if packages {
        permission("QUERY_ALL_PACKAGES");
    }
    if vpn || !services.is_empty() {
        permission("FOREGROUND_SERVICE");
        permission("POST_NOTIFICATIONS");
    }
    for kind in &services {
        permission(match *kind {
            "dataSync" => "FOREGROUND_SERVICE_DATA_SYNC",
            "specialUse" => "FOREGROUND_SERVICE_SPECIAL_USE",
            "mediaPlayback" => "FOREGROUND_SERVICE_MEDIA_PLAYBACK",
            "microphone" => "FOREGROUND_SERVICE_MICROPHONE",
            _ => return Err(format!("unsupported foreground service: {kind}").into()),
        });
    }
    let mut dex_count = 1 + usize::from(manager);
    if vpn {
        permission("INTERNET");
        permission("ACCESS_NETWORK_STATE");
        permission("FOREGROUND_SERVICE_SYSTEM_EXEMPTED");
        // An authorized VPN is eligible for systemExempted on Android 14+.
        // Only the system can bind; always-on cannot restore a Rust closure.
        xml = xml.replacen("</application>", r#"<service android:name="dev.lutinrs.ui.TunnelService"
            android:permission="android.permission.BIND_VPN_SERVICE" android:exported="true"
            android:stopWithTask="false" android:foregroundServiceType="systemExempted">
            <intent-filter><action android:name="android.net.VpnService"/></intent-filter>
            <meta-data android:name="android.net.VpnService.SUPPORTS_ALWAYS_ON" android:value="false"/>
        </service></application>"#, 1);
        dex_count += 1;
        fs::write(
            dir.join(format!("classes{dex_count}.dex")),
            service_dex(library, true)?,
        )?;
    }
    if !services.is_empty() {
        // Android 14+ wants a reason next to specialUse, shown to store reviewers.
        let reason = if services.contains(&"specialUse") {
            r#"<property android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE" android:value="user-started long-running work"/>"#
        } else {
            ""
        };
        xml = xml.replacen("</application>",&format!(r#"<service android:name="dev.lutinrs.ui.WorkerService" android:exported="false" android:stopWithTask="false" android:foregroundServiceType="{}">{reason}</service></application>"#, services.join("|")),1);
        dex_count += 1;
        fs::write(
            dir.join(format!("classes{dex_count}.dex")),
            service_dex(library, false)?,
        )?;
    }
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
    for i in 2..=dex_count {
        run(tool("aapt")
            .current_dir(&dir)
            .arg("add")
            .arg(&unsigned)
            .arg(format!("classes{i}.dex")))?;
    }
    for name in helpers {
        let entry = format!("lib/{abi}/lib{name}.so");
        if entry.eq_ignore_ascii_case(&lib_path) {
            return Err("helper conflicts with app library".into());
        }
        // cargo-apk's passthrough supplies the same NDK linker, target and
        // minimum SDK, but leaves the bin target as a PIE executable.
        let mut helper = cargo_apk(&debug_key);
        helper.args(["apk", "--", "build", "--target", target, "--bin", name]);
        if release {
            helper.arg("--release");
        }
        run(&mut helper)?;
        fs::create_dir_all(dir.join("lib").join(abi))?;
        fs::copy(
            output_dir.join(target).join(profile).join(name),
            dir.join(&entry),
        )?;
        run(tool("aapt")
            .current_dir(&dir)
            .arg("add")
            .arg(&unsigned)
            .arg(entry))?;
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
    // The password goes through the environment, not the command line.
    run(Command::new(&java)
        .env(PASSWORD_ENV, &key.1)
        .arg("-jar")
        .arg(&signer)
        .args(["sign", "--ks"])
        .arg(&key.0)
        .args(["--ks-pass", &format!("env:{PASSWORD_ENV}"), "--out"])
        .arg(&output)
        .arg(aligned))?;
    run(Command::new(&java)
        .arg("-jar")
        .arg(signer)
        .arg("verify")
        .arg(&output))?;
    println!("Result-aware {profile} APK: {}", output.display());
    Ok(())
}

const PASSWORD_ENV: &str = "LUTINRS_APKSIGNER_PASSWORD";

/// LutinRS targets devices that ship with Android 15; the library has no
/// code paths for older releases, so an older minimum would install an app
/// that fails at run time.
const MIN_SDK: i64 = 35;

fn supported_min_sdk(declared: Option<i64>) -> Result<()> {
    match declared {
        Some(level) if level >= MIN_SDK => Ok(()),
        _ => Err(format!(
            "set min_sdk_version = {MIN_SDK} (Android 15) under [package.metadata.android.sdk]; \
             LutinRS does not support older devices"
        )
        .into()),
    }
}
const DEBUG_PASSWORD: &str = "android";

/// The debug keystore where cargo-apk 0.10 keeps it: `ANDROID_SDK_HOME/.android`,
/// else `ANDROID_USER_HOME`, else `.android` in the home directory.
fn debug_keystore(
    sdk_home: Option<PathBuf>,
    user_home: Option<PathBuf>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    sdk_home
        .map(|h| h.join(".android"))
        .or(user_home)
        .or_else(|| home.map(|h| h.join(".android")))
        .map(|dir| dir.join("debug.keystore"))
}

/// A cargo command for cargo-apk. It never sees the real release keystore or
/// its password: they are replaced with the debug key, which cargo-apk uses
/// for the intermediate APK that this tool takes apart. Build scripts of
/// dependencies run in this environment too.
fn cargo_apk(debug_key: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    for (name, value) in upstream_signing(debug_key) {
        cmd.env(name, value);
    }
    cmd.env("CARGO_BUILD_BUILD_DIR", "target");
    cmd
}

fn upstream_signing(debug_key: &Path) -> [(&'static str, std::ffi::OsString); 2] {
    [
        ("CARGO_APK_RELEASE_KEYSTORE", debug_key.as_os_str().to_owned()),
        ("CARGO_APK_RELEASE_KEYSTORE_PASSWORD", DEBUG_PASSWORD.into()),
    ]
}

/// cargo-apk writes android:debuggable="false" for the release profile unless
/// the app's own manifest table sets it. A release package must not be debuggable.
fn not_debuggable(manifest: &str) -> Result<()> {
    if manifest.contains("android:debuggable=\"false\"")
        && !manifest.contains("android:debuggable=\"true\"")
    {
        Ok(())
    } else {
        Err("a --release package must not be debuggable: remove debuggable = true from [package.metadata.android.application]".into())
    }
}

/// The keystore must not sit in a folder that is packaged into the APK.
fn outside_package(keystore: &Path, folder: &Path) -> Result<()> {
    let (Ok(key), Ok(folder)) = (keystore.canonicalize(), folder.canonicalize()) else {
        return Ok(()); // a missing folder packages nothing
    };
    if key.starts_with(&folder) {
        return Err(format!(
            "the signing keystore is inside {}, which is packaged into the APK; move it out",
            folder.display()
        )
        .into());
    }
    Ok(())
}

/// Writes `allow_backup` as android:allowBackup. None leaves Android's default.
/// A value that differs from one already in the manifest is an error.
fn with_backup(xml: String, backup: Option<bool>) -> Result<String> {
    let Some(on) = backup else { return Ok(xml) };
    let attr = format!("android:allowBackup=\"{on}\"");
    if xml.contains("android:allowBackup=") {
        return if xml.contains(&attr) {
            Ok(xml)
        } else {
            Err("allow_backup differs from android:allowBackup already in the manifest".into())
        };
    }
    if !xml.contains("<application ") {
        return Err("expected <application in the cargo-apk manifest".into());
    }
    Ok(xml.replacen("<application ", &format!("<application {attr} "), 1))
}

/// The developer's release keystore, found the way cargo-apk 0.10 finds it:
/// `CARGO_APK_RELEASE_KEYSTORE` with `CARGO_APK_RELEASE_KEYSTORE_PASSWORD`,
/// else `[package.metadata.android.signing.release]` `path` (relative to the
/// app directory) with `keystore_password`. The keystore holds one key.
fn release_key(root: &Path, android: &toml::Value) -> Result<(PathBuf, String)> {
    resolve_release_key(
        root,
        android,
        env::var_os("CARGO_APK_RELEASE_KEYSTORE").map(PathBuf::from),
        env::var("CARGO_APK_RELEASE_KEYSTORE_PASSWORD").ok(),
    )
}

fn resolve_release_key(
    root: &Path,
    android: &toml::Value,
    path: Option<PathBuf>,
    password: Option<String>,
) -> Result<(PathBuf, String)> {
    const MISSING: &str = "--release signs with your own keystore: set CARGO_APK_RELEASE_KEYSTORE \
         and CARGO_APK_RELEASE_KEYSTORE_PASSWORD, or path and keystore_password under \
         [package.metadata.android.signing.release]";
    let (path, password) = match (path, password) {
        (Some(path), Some(password)) => (path, password),
        (Some(_), None) => return Err(MISSING.into()),
        (None, _) => {
            let table = android
                .get("signing")
                .and_then(|s| s.get("release"))
                .ok_or(MISSING)?;
            let path = table.get("path").and_then(|v| v.as_str()).ok_or(MISSING)?;
            let password = table
                .get("keystore_password")
                .and_then(|v| v.as_str())
                .ok_or(MISSING)?;
            (root.join(path), password.to_owned())
        }
    };
    if !path.is_file() {
        return Err(format!("release keystore not found: {}", path.display()).into());
    }
    Ok((path, password))
}

fn service_dex(library: &str, vpn: bool) -> Result<Vec<u8>> {
    use lutin_android_bridge::{manifest_class, Method};
    let mut methods = vec![
        Method {
            name: "onStartCommand",
            params: &["Landroid/content/Intent;", "I", "I"],
            ret: "I",
        },
        Method {
            name: "onDestroy",
            params: &[],
            ret: "V",
        },
    ];
    let (class, parent) = if vpn {
        methods.push(Method {
            name: "onRevoke",
            params: &[],
            ret: "V",
        });
        ("Ldev/lutinrs/ui/TunnelService;", "Landroid/net/VpnService;")
    } else {
        methods.push(Method {
            name: "onBind",
            params: &["Landroid/content/Intent;"],
            ret: "Landroid/os/IBinder;",
        });
        methods.push(Method {
            name: "onTimeout",
            params: &["I", "I"],
            ret: "V",
        });
        ("Ldev/lutinrs/ui/WorkerService;", "Landroid/app/Service;")
    };
    Ok(manifest_class(class, parent, library, &methods)?)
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

#[cfg(test)]
mod tests {
    #[test]
    fn target_dir_follows_cargo_configuration() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
        std::fs::create_dir_all(root.join(".cargo")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "").unwrap();
        std::fs::write(root.join(".cargo/config.toml"), "[build]\ntarget-dir = \"elsewhere\"\n").unwrap();
        // Both sides exist and are canonicalized: on Windows cargo reports a
        // plain drive path while canonicalize() adds the \\?\ prefix.
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        // CARGO_TARGET_DIR, when the test itself runs with one, wins over the file.
        let expected = std::env::var_os("CARGO_TARGET_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| root.join("elsewhere"));
        let actual = super::target_dir(root).unwrap();
        assert_eq!(actual.canonicalize().unwrap(), expected.canonicalize().unwrap());
    }

    #[test]
    fn a_keystore_in_a_packaged_folder_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let assets = tmp.path().join("assets");
        std::fs::create_dir_all(assets.join("keys")).unwrap();
        std::fs::write(assets.join("keys/app.jks"), b"").unwrap();
        std::fs::write(tmp.path().join("app.jks"), b"").unwrap();
        assert!(super::outside_package(&assets.join("keys/app.jks"), &assets).is_err());
        // Through a `..` path too.
        let sneaky = tmp.path().join("assets/keys/../keys/app.jks");
        assert!(super::outside_package(&sneaky, &assets).is_err());
        assert!(super::outside_package(&tmp.path().join("app.jks"), &assets).is_ok());
        assert!(super::outside_package(&tmp.path().join("app.jks"), &tmp.path().join("none")).is_ok());
    }

    #[test]
    fn allow_backup_is_written_only_when_set() {
        let xml = "<manifest><application android:label=\"a\">".to_owned();
        assert_eq!(super::with_backup(xml.clone(), None).unwrap(), xml);
        for on in [false, true] {
            let out = super::with_backup(xml.clone(), Some(on)).unwrap();
            assert!(out.contains(&format!("<application android:allowBackup=\"{on}\" ")));
            assert_eq!(super::with_backup(out.clone(), Some(on)).unwrap(), out);
            assert!(super::with_backup(out, Some(!on)).is_err());
        }
    }

    #[test]
    fn release_key_comes_from_the_environment_or_the_manifest_table() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("app.jks"), b"").unwrap();
        let table: toml::Value =
            toml::from_str("[signing.release]\npath = \"app.jks\"\nkeystore_password = \"secret\"\n").unwrap();
        let empty: toml::Value = toml::from_str("").unwrap();
        let resolve = super::resolve_release_key;
        assert_eq!(
            resolve(root, &table, None, None).unwrap(),
            (root.join("app.jks"), "secret".to_owned())
        );
        let env_path = root.join("app.jks");
        assert_eq!(
            resolve(root, &empty, Some(env_path.clone()), Some("env".into())).unwrap(),
            (env_path.clone(), "env".to_owned())
        );
        // A keystore without its password is refused, as cargo-apk refuses it.
        assert!(resolve(root, &table, Some(env_path), None).is_err());
        assert!(resolve(root, &empty, None, None).is_err());
        assert!(resolve(root, &empty, Some(root.join("missing.jks")), Some("x".into())).is_err());
    }

    #[test]
    fn cargo_apk_never_sees_the_release_password() {
        use std::path::PathBuf;
        let debug = PathBuf::from("/home/me/.android/debug.keystore");
        let cmd = super::cargo_apk(&debug);
        let envs: Vec<_> = cmd.get_envs().collect();
        // Both variables are replaced, so the inherited release ones and the
        // manifest table (read only when the variable is absent) are not used.
        assert!(envs.contains(&(
            std::ffi::OsStr::new("CARGO_APK_RELEASE_KEYSTORE"),
            Some(debug.as_os_str())
        )));
        assert!(envs.contains(&(
            std::ffi::OsStr::new("CARGO_APK_RELEASE_KEYSTORE_PASSWORD"),
            Some(std::ffi::OsStr::new("android"))
        )));
    }

    #[test]
    fn the_debug_keystore_is_found_where_cargo_apk_keeps_it() {
        use std::path::PathBuf;
        let p = |s: &str| Some(PathBuf::from(s));
        let find = super::debug_keystore;
        assert_eq!(find(p("/sdk"), p("/user"), p("/home")), p("/sdk/.android/debug.keystore"));
        assert_eq!(find(None, p("/user"), p("/home")), p("/user/debug.keystore"));
        assert_eq!(find(None, None, p("/home")), p("/home/.android/debug.keystore"));
        assert_eq!(find(None, None, None), None);
    }

    #[test]
    fn the_minimum_sdk_is_android_15() {
        assert!(super::supported_min_sdk(Some(35)).is_ok());
        assert!(super::supported_min_sdk(Some(36)).is_ok());
        assert!(super::supported_min_sdk(Some(26)).is_err());
        assert!(super::supported_min_sdk(None).is_err());
    }

    #[test]
    fn a_debuggable_release_manifest_is_refused() {
        let ok = "<application android:debuggable=\"false\" android:label=\"a\">";
        assert!(super::not_debuggable(ok).is_ok());
        assert!(super::not_debuggable("<application android:debuggable=\"true\">").is_err());
        assert!(super::not_debuggable("<application android:label=\"a\">").is_err());
    }
}
