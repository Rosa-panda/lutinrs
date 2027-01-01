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
    // A pinned dependency can predate both App::clicked and Id. The generator
    // does not fetch it. Keep that shape usable without a second copy of the app.
    let legacy = rev.is_some() || !fs::read_to_string(library.join("src/ui.rs"))
        .is_ok_and(|ui| ui.lines().any(|line| line.trim_start().starts_with("fn clicked(&mut self, id: Id,")));
    let library = plain(&fs::canonicalize(library)?);
    // Cargo reads every `.cargo/config.toml` from the app up to `/` and merges
    // them. It refuses a string and a list under the same key, and joins two
    // lists into one broken command. So the app's aliases take the form that
    // the enclosing configs already use (a LutinRS checkout uses strings),
    // whichever checkout `--library` names.
    let parent = match path.parent() { Some(p) if !p.as_os_str().is_empty() => p, _ => Path::new(".") };
    let enclosing = fs::canonicalize(parent).map_err(|e| format!("cannot read {}: {e}", parent.display()))?;
    let strings = match inherited_aliases(&enclosing, cargo_home())? {
        Inherited::Nothing => false,
        Inherited::Strings(_) if library.contains(char::is_whitespace) => {
            return Err(format!(
                "{} is under a Cargo config that sets `cargo api` / `cargo lutinrs` as strings, and the LutinRS \
                 path {library} has a space, which a string alias cannot hold. Create the app outside that folder, \
                 for example next to the checkout",
                path.display()
            ).into());
        }
        Inherited::Strings(_) => true,
        Inherited::Lists(config) => {
            return Err(format!(
                "{} sets `cargo api` / `cargo lutinrs` as lists; Cargo would join them with the app's own into one \
                 broken command. Create the app outside that folder",
                config.display()
            ).into());
        }
    };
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
    // The starter uses only ui. An offline pin can predate the feature split;
    // use that revision's defaults rather than guessing its available names.
    let features = if rev.is_some() {
        ""
    } else if fs::read_to_string(format!("{library}/Cargo.toml"))
        .is_ok_and(|toml| toml.lines().any(|line| line.starts_with("ui = ")))
    {
        r#", default-features = false, features = ["ui"]"#
    } else {
        ", default-features = false"
    };
    let fill = |text: &str| {
        text.replace("@NAME@", name).replace("@PACKAGE@", &id).replace("@SOURCE@", &source).replace("@LIBRARY@", &library)
            .replace("@FEATURES@", features)
    };
    let aliases = if strings { string_aliases(&library) } else { aliases(&library) };
    for (file, text) in FILES.into_iter().chain([(".cargo/config.toml", aliases.as_str())]) {
        let mut contents = fill(text);
        if legacy && file == "src/lib.rs" {
            contents = contents.replace("App, Id, Node", "App, Node")
                .replace("Id = Id::new(\"status\")", "i32 = 1")
                .replace("Id = Id::new(\"start\")", "i32 = 2")
                .replace("Id = Id::new(\"cancel\")", "i32 = 3")
                .replace("fn clicked(&mut self, id: Id,", "fn click(&mut self, id: i32,");
        }
        let file = path.join(file);
        if let Some(parent) = file.parent() { fs::create_dir_all(parent)?; }
        write_new(&file, contents.as_bytes())?;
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
/// How the Cargo configs above a new app already define the two aliases.
#[derive(Debug, PartialEq)]
enum Inherited {
    Nothing,
    Strings(std::path::PathBuf),
    Lists(std::path::PathBuf),
}

/// Cargo's own home folder, whose config it also reads.
fn cargo_home() -> Option<std::path::PathBuf> {
    std::env::var_os("CARGO_HOME").map(std::path::PathBuf::from).or_else(|| {
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| Path::new(&h).join(".cargo"))
    })
}

/// Read `.cargo/config.toml` and the older `.cargo/config` in `dir` and every
/// folder above it, the way Cargo finds them, plus the one in `home`.
fn inherited_aliases(dir: &Path, home: Option<std::path::PathBuf>) -> Result<Inherited, Box<dyn std::error::Error>> {
    let mut configs: Vec<std::path::PathBuf> = dir.ancestors().map(|d| d.join(".cargo")).collect();
    if let Some(home) = home {
        if !configs.contains(&home) { configs.push(home); }
    }
    let mut found = Inherited::Nothing;
    for config in configs.iter().flat_map(|d| [d.join("config.toml"), d.join("config")]) {
        let Ok(text) = fs::read_to_string(&config) else { continue };
        let table: toml::Table = text.parse().map_err(|e| format!("cannot read {}: {e}", config.display()))?;
        let Some(alias) = table.get("alias").and_then(|a| a.as_table()) else { continue };
        for key in ["api", "lutinrs"] {
            match alias.get(key) {
                Some(toml::Value::Array(_)) => return Ok(Inherited::Lists(config)),
                Some(_) if found == Inherited::Nothing => found = Inherited::Strings(config.clone()),
                _ => {}
            }
        }
    }
    Ok(found)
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

    #[test]
    fn aliases_follow_the_configs_above_the_app_not_the_library() {
        let root = std::env::temp_dir().join(format!("lutinrs-alias-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let checkout = root.join("a");
        fs::create_dir_all(checkout.join(".cargo")).unwrap();
        fs::create_dir_all(checkout.join("apps")).unwrap();
        fs::create_dir_all(root.join("plain")).unwrap();
        let home = Some(root.join("home"));
        let found = |dir: &Path| inherited_aliases(dir, home.clone()).unwrap();
        fs::write(checkout.join(".cargo/config.toml"), "[alias]\napi = \"run -p lutinrs-api --\"\n").unwrap();
        assert!(matches!(found(&checkout.join("apps")), Inherited::Strings(_)));
        assert_eq!(found(&root.join("plain")), Inherited::Nothing);
        fs::write(checkout.join(".cargo/config.toml"), "[alias]\nlutinrs = [\"run\"]\n").unwrap();
        assert!(matches!(found(&checkout.join("apps")), Inherited::Lists(_)));
        fs::write(checkout.join(".cargo/config.toml"), "[alias]\nother = \"run\"\n").unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        fs::write(root.join("home/config.toml"), "[alias]\napi = \"run\"\n").unwrap();
        assert!(matches!(found(&root.join("plain")), Inherited::Strings(p) if p.starts_with(root.join("home"))));
        fs::remove_file(root.join("home/config.toml")).unwrap();
        assert_eq!(found(&checkout.join("apps")), Inherited::Nothing);
        fs::remove_dir_all(&root).unwrap();
    }
}
