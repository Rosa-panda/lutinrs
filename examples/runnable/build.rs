use lutin_android_bridge::{interface, Method};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let bytes = interface(
        "Ldev/lutinrs/runnable/Callback;",
        "Ljava/lang/Runnable;",
        &[Method {
            name: "run",
            params: &[],
            ret: "V",
        }],
    )
    .expect("emit app-owned Runnable DEX");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    std::fs::write(out.join("callback.dex"), bytes).expect("write Android callback asset");
}
