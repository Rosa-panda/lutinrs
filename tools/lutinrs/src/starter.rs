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
    fs::create_dir(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    let source = match rev {
        Some(rev) => format!("git = \"https://github.com/Rosa-panda/lutinrs.git\", rev = \"{rev}\""),
        // Siblings can move together; anything else needs the full path.
        None => {
            let app = plain(&fs::canonicalize(path)?);
            match (app.rsplit_once('/'), library.rsplit_once('/')) {
                (Some((a, _)), Some((b, folder))) if a == b => format!("path = \"../{folder}\""),
                _ => format!("path = \"{library}\""),
            }
        }
    };
    let fill = |text: &str| {
        text.replace("@NAME@", name).replace("@PACKAGE@", &id).replace("@SOURCE@", &source).replace("@LIBRARY@", &library)
    };
    let aliases = format!(
        "# Update these paths if the library moves.\n[alias]\n\
         api = \"run --quiet --release --manifest-path {library}/Cargo.toml -p lutinrs-api --\"\n\
         lutinrs = \"run --quiet --manifest-path {library}/Cargo.toml -p lutinrs --\"\n"
    );
    for (file, text) in FILES.into_iter().chain([(".cargo/config.toml", aliases.as_str())]) {
        let file = path.join(file);
        if let Some(parent) = file.parent() { fs::create_dir_all(parent)?; }
        write_new(&file, fill(text).as_bytes())?;
    }
    Ok(())
}

/// Forward slashes work everywhere and need no escaping in TOML.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.strip_prefix("//?/").map(String::from).unwrap_or(text)
}
