//! TOML is a host input format only; the bridge owns descriptor validation.
use lutin_android_bridge::{manifest_class, InterfaceSpec, Method};
use serde::Deserialize;
use std::{fs::File, io::Read, path::Path};

const SPEC_LIMIT: u64 = 256 * 1024;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum Spec {
    Interface {
        class: String,
        interface: String,
        methods: Vec<MethodSpec>,
    },
    ManifestClass {
        class: String,
        superclass: String,
        library: String,
        methods: Vec<MethodSpec>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MethodSpec {
    name: String,
    #[serde(default)]
    params: Vec<String>,
    ret: String,
}

pub fn emit(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut source = String::new();
    File::open(path)?
        .take(SPEC_LIMIT + 1)
        .read_to_string(&mut source)?;
    if source.len() as u64 > SPEC_LIMIT {
        return Err("declaration exceeds 256 KiB".into());
    }
    let spec: Spec = toml::from_str(&source)?;
    let declarations = match &spec {
        Spec::Interface { methods, .. } | Spec::ManifestClass { methods, .. } => methods,
    };
    let params: Vec<Vec<_>> = declarations
        .iter()
        .map(|m| m.params.iter().map(String::as_str).collect())
        .collect();
    let methods: Vec<_> = declarations
        .iter()
        .zip(&params)
        .map(|(m, p)| Method {
            name: &m.name,
            params: p,
            ret: &m.ret,
        })
        .collect();
    Ok(match &spec {
        Spec::Interface {
            class, interface, ..
        } => InterfaceSpec::new(class, interface, &methods).emit_dex()?,
        Spec::ManifestClass {
            class,
            superclass,
            library,
            ..
        } => manifest_class(class, superclass, library, &methods)?,
    })
}
