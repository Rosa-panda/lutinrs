//! Build the trusted app-owned ServiceConnection DEX ahead of launch.
use crate::project::{valid_package_id, write_new};
use lutin_android_bridge::private_service_connection_spec;
use std::path::Path;

pub fn emit(
    output: &Path,
    package: &str,
    class: Option<&str>,
) -> Result<String, Box<dyn std::error::Error>> {
    if !valid_package_id(package) {
        return Err("invalid Android package ID".into());
    }
    let default = format!("{package}.LutinRsPrivateServiceConnection");
    let class = class.unwrap_or(&default);
    if class.len() > 255
        || class.contains('/')
        || class
            .strip_prefix(package)
            .and_then(|name| name.strip_prefix('.'))
            .is_none_or(str::is_empty)
    {
        return Err("callback class must be fully qualified inside the app package".into());
    }
    let descriptor = format!("L{};", class.replace('.', "/"));
    let bytes = private_service_connection_spec(&descriptor).emit_dex()?;
    write_new(output, &bytes)?;
    Ok(class.to_owned())
}
