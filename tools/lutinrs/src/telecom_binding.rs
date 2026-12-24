//! Emit an opt-in inert service class and its protected manifest overlay.
use crate::project::{valid_package_id, write_new};
use std::{fs, path::Path};

pub fn create(
    output: &Path,
    package: &str,
    service_class: Option<&str>,
) -> Result<String, Box<dyn std::error::Error>> {
    if !valid_package_id(package) {
        return Err("invalid Android package ID".into());
    }
    let default_class = format!("{package}.LutinRsTelecomBindingService");
    let service = service_class.unwrap_or(&default_class);
    if service
        .strip_prefix(package)
        .and_then(|suffix| suffix.strip_prefix('.'))
        .is_none_or(str::is_empty)
        || service.contains('/')
        || service.len() > 255
    {
        return Err("service class must be fully qualified within the app package".into());
    }
    let descriptor = format!("L{};", service.replace('.', "/"));
    // The DEX descriptor grammar also rejects non-identifier/XML characters.
    let dex = lutin_android_bridge::telecom_binding_class(&descriptor)?;
    let overlay = format!(
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="{package}">
    <application>
        <service android:name="{service}"
                 android:exported="true"
                 android:permission="android.permission.BIND_TELECOM_CONNECTION_SERVICE">
            <intent-filter>
                <action android:name="android.telecom.ConnectionService" />
            </intent-filter>
        </service>
    </application>
</manifest>
"#
    );
    // This operation only creates a new directory; it never edits an
    // existing manifest or grants MANAGE_OWN_CALLS to any application.
    fs::create_dir(output)?;
    write_new(&output.join("telecom-binding.dex"), &dex)?;
    write_new(
        &output.join("AndroidManifest.telecom.xml"),
        overlay.as_bytes(),
    )?;
    Ok(service.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_only_a_protected_own_service_without_a_permission_grant() {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("new");
        let service = create(&directory, "dev.example.voice", None).unwrap();
        assert_eq!(service, "dev.example.voice.LutinRsTelecomBindingService");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
        let manifest = fs::read_to_string(directory.join("AndroidManifest.telecom.xml")).unwrap();
        assert!(manifest.contains("package=\"dev.example.voice\""));
        assert!(manifest.contains(&format!("android:name=\"{service}\"")));
        assert!(manifest.contains("android:exported=\"true\""));
        assert!(manifest
            .contains("android:permission=\"android.permission.BIND_TELECOM_CONNECTION_SERVICE\""));
        assert!(manifest.contains("android:name=\"android.telecom.ConnectionService\""));
        assert!(!manifest.contains("<uses-permission"));
        let dex = fs::read(directory.join("telecom-binding.dex")).unwrap();
        assert_eq!(
            dex,
            lutin_android_bridge::telecom_binding_class(
                "Ldev/example/voice/LutinRsTelecomBindingService;"
            )
            .unwrap()
        );
        assert!(create(
            &directory,
            "dev.example.voice",
            Some("dev.example.voice.Other")
        )
        .is_err());
        assert_eq!(
            fs::read(directory.join("telecom-binding.dex")).unwrap(),
            dex
        );
    }

    #[test]
    fn rejects_foreign_and_markup_bearing_classes_before_writing() {
        let scratch = tempfile::tempdir().unwrap();
        for service in [
            "dev.example.voice",
            "dev.example.voiceX.Other",
            "dev.other.Foreign",
            "dev.example.voice.\"<x",
            "dev.example.voice.Outer/Inner",
        ] {
            let output = scratch.path().join("should-not-exist");
            assert!(create(&output, "dev.example.voice", Some(service)).is_err());
            assert!(!output.exists());
        }
    }
}
