//! Build an explicitly non-exported app Service with a native onBind override.
use crate::project::{valid_package_id, write_new};
use lutin_android_bridge::private_app_service_class_with_binding_lifecycle;
use std::{fs, path::Path};

pub fn create(
    output: &Path,
    package: &str,
    service: Option<&str>,
    library: &str,
    binding_lifecycle: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    if !valid_package_id(package) {
        return Err("invalid Android package ID".into());
    }
    let default = format!("{package}.LutinRsPrivateService");
    let service = service.unwrap_or(&default);
    if service.len() > 255
        || service.contains('/')
        || service
            .strip_prefix(package)
            .and_then(|part| part.strip_prefix('.'))
            .is_none_or(str::is_empty)
    {
        return Err("private service class must be fully qualified inside the app package".into());
    }
    let descriptor = format!("L{};", service.replace('.', "/"));
    let dex = private_app_service_class_with_binding_lifecycle(&descriptor, library, binding_lifecycle)?;
    let overlay = format!(
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="{package}">
    <application>
        <service android:name="{service}" android:exported="false" />
    </application>
</manifest>
"#
    );
    fs::create_dir(output)?;
    write_new(&output.join("private-service.dex"), &dex)?;
    write_new(
        &output.join("AndroidManifest.private-service.xml"),
        overlay.as_bytes(),
    )?;
    Ok(service.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lutin_android_bridge::private_app_service_class;

    #[test]
    fn emits_only_owned_nonexported_service_with_exact_native_bind_contract() {
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("component");
        let class = create(
            &output,
            "dev.example.app",
            Some("dev.example.app.Worker"),
            "app_core",
            false,
        )
        .unwrap();
        assert_eq!(class, "dev.example.app.Worker");
        let dex = fs::read(output.join("private-service.dex")).unwrap();
        assert_eq!(
            dex,
            private_app_service_class("Ldev/example/app/Worker;", "app_core").unwrap()
        );
        for absent in ["onUnbind", "onRebind"] {
            assert!(!dex.windows(absent.len()).any(|bytes| bytes == absent.as_bytes()));
        }
        let lifecycle_dir = root.path().join("lifecycle");
        create(&lifecycle_dir, "dev.example.app", Some("dev.example.app.Worker"), "app_core", true)
            .unwrap();
        let lifecycle_dex = fs::read(lifecycle_dir.join("private-service.dex")).unwrap();
        for callback in ["onBind", "onUnbind", "onRebind"] {
            assert!(lifecycle_dex.windows(callback.len()).any(|bytes| bytes == callback.as_bytes()));
        }
        for value in [
            "Landroid/app/Service;",
            "onBind",
            "Landroid/content/Intent;",
            "Landroid/os/IBinder;",
        ] {
            assert!(dex
                .windows(value.len())
                .any(|bytes| bytes == value.as_bytes()));
        }
        let manifest =
            fs::read_to_string(output.join("AndroidManifest.private-service.xml")).unwrap();
        assert!(manifest.contains("android:exported=\"false\""));
        assert!(!manifest.contains("uses-permission"));
        assert!(!manifest.contains("intent-filter"));
        assert_eq!(fs::read_dir(&output).unwrap().count(), 2);
        assert!(create(&output, "dev.example.app", None, "app_core", false).is_err());
        assert_eq!(fs::read(output.join("private-service.dex")).unwrap(), dex);
    }

    #[test]
    fn rejects_invalid_component_or_library_before_creating_a_directory() {
        let root = tempfile::tempdir().unwrap();
        for class in [
            "dev.example.appX.Outside",
            "dev.other.Proxy",
            "dev.example.app.Bad/Name",
        ] {
            let output = root.path().join("missing");
            assert!(create(&output, "dev.example.app", Some(class), "app_core", false).is_err());
            assert!(!output.exists());
        }
        let output = root.path().join("missing");
        assert!(create(&output, "dev.example.app", None, "../unexpected", false).is_err());
        assert!(!output.exists());
    }
}
