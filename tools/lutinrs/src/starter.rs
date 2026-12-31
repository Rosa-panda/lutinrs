//! `lutinrs new`: a UI application that runs as generated.
use crate::project::{checked_ids, write_new};
use std::{fs, path::Path};

const FILES: [(&str, &str); 7] = [
    ("Cargo.toml", include_str!("../starter/manifest.toml")),
    ("src/lib.rs", include_str!("../starter/app.rs")),
    ("AGENTS.md", include_str!("../starter/agents.md")),
    ("res/drawable/icon_mark.xml", include_str!("../starter/icon.xml")),
    ("res/mipmap-anydpi-v26/ic_launcher.xml", include_str!("../starter/launcher.xml")),
    ("res/values/colors.xml", include_str!("../starter/colors.xml")),
    (".gitignore", "/target/\n"),
];

/// Depend on `library` by path, or on a published commit when `rev` is given.
pub fn create(
    path: &Path, name: &str, package_id: Option<&str>, library: &Path, rev: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let id = checked_ids(name, rev, package_id)?;
    if !library.join("src/lib.rs").is_file() {
        return Err(format!("no LutinRS source in {}; pass its directory with --library", library.display()).into());
    }
    let library = plain(&fs::canonicalize(library)?);
    // Cargo reads every `.cargo/config.toml` from the app up to `/`. Inside the
    // LutinRS checkout the library's own string aliases apply too, and Cargo
    // refuses to load a string and a list under the same key (two lists would
    // be joined into one broken command), so the app writes the string form there.
    let parent = match path.parent() { Some(p) if !p.as_os_str().is_empty() => p, _ => Path::new(".") };
    let inside_library = fs::canonicalize(parent).map(|p| Path::new(&plain(&p)).starts_with(&library)).unwrap_or(false);
    if inside_library && library.contains(char::is_whitespace) {
        return Err(format!(
            "{} is inside the LutinRS checkout {library}, whose path has a space; Cargo cannot hold that path in \
             the checkout's aliases. Create the app next to the checkout instead, for example ../{}",
            path.display(), name
        ).into());
    }
    fs::create_dir(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    let source = match rev {
        Some(rev) => format!("git = \"https://github.com/Rosa-panda/lutinrs.git\", rev = {}", quoted(rev)),
        // Siblings can move together; anything else needs the full path.
        None => {
            let app = plain(&fs::canonicalize(path)?);
            match (app.rsplit_once('/'), library.rsplit_once('/')) {
                (Some((a, _)), Some((b, folder))) if a == b => format!("path = {}", quoted(&format!("../{folder}"))),
                _ => format!("path = {}", quoted(&library)),
            }
        }
    };
    let fill = |text: &str| {
        text.replace("@NAME@", name).replace("@PACKAGE@", &id).replace("@SOURCE@", &source).replace("@LIBRARY@", &library)
    };
    let aliases = if inside_library { string_aliases(&library) } else { aliases(&library) };
    for (file, text) in FILES.into_iter().chain([(".cargo/config.toml", aliases.as_str())]) {
        let file = path.join(file);
        if let Some(parent) = file.parent() { fs::create_dir_all(parent)?; }
        write_new(&file, fill(text).as_bytes())?;
    }
    Ok(())
}

/// `.cargo/config.toml` for the `cargo api` and `cargo lutinrs` aliases. The
/// list form keeps a library path with spaces in one argument; Cargo splits
/// the string form at every space.
fn aliases(library: &str) -> String {
    let manifest = format!("{library}/Cargo.toml");
    let alias = |args: &[&str]| format!("[{}]", args.iter().map(|a| quoted(a)).collect::<Vec<_>>().join(", "));
    format!(
        "# Update these paths if the library moves.\n[alias]\napi = {}\nlutinrs = {}\n",
        alias(&["run", "--quiet", "--release", "--manifest-path", &manifest, "-p", "lutinrs-api", "--"]),
        alias(&["run", "--quiet", "--manifest-path", &manifest, "-p", "lutinrs", "--"]),
    )
}
/// The string form, for an app inside the LutinRS checkout: the same type as the
/// checkout's own `.cargo/config.toml`, so the app's aliases replace the checkout's.
/// Only used when `library` has no whitespace.
fn string_aliases(library: &str) -> String {
    let manifest = format!("{library}/Cargo.toml");
    format!(
        "# Update these paths if the library moves.\n[alias]\napi = {}\nlutinrs = {}\n",
        quoted(&format!("run --quiet --release --manifest-path {manifest} -p lutinrs-api --")),
        quoted(&format!("run --quiet --manifest-path {manifest} -p lutinrs --")),
    )
}
/// A TOML string, escaped as needed.
fn quoted(text: &str) -> String {
    toml::Value::String(text.into()).to_string()
}

/// Forward slashes work everywhere and need no escaping in TOML.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.strip_prefix("//?/").map(String::from).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_keep_odd_library_paths_whole() {
        for library in ["/home/a/lutinrs", "C:/Users/Zhang San/lutin rs", "/tmp/quote\"back\\slash 'x'"] {
            let config: toml::Table = toml::from_str(&aliases(library)).unwrap();
            let manifest = format!("{library}/Cargo.toml");
            for (name, package) in [("api", "lutinrs-api"), ("lutinrs", "lutinrs")] {
                let args: Vec<&str> = config["alias"][name].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
                let at = args.iter().position(|a| *a == "--manifest-path").unwrap();
                assert_eq!(args[at + 1], manifest);
                assert_eq!(args[at + 2..], ["-p", package, "--"]);
            }
            if !library.contains(char::is_whitespace) {
                let config: toml::Table = toml::from_str(&string_aliases(library)).unwrap();
                let api = config["alias"]["api"].as_str().unwrap();
                assert!(api.contains(&format!("--manifest-path {manifest} -p lutinrs-api --")), "{api}");
            }
            let source: toml::Table = toml::from_str(&format!("path = {}", quoted(library))).unwrap();
            assert_eq!(source["path"].as_str(), Some(library));
        }
    }
}
