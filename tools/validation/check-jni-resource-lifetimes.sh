#!/usr/bin/env sh
# Verify owned/borrowed distinctions on the actual Android Rust target.
set -eu
target=${1:?Android target}
rlib=${2:?Canonical Android bridge library}
test -f "$rlib"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
compile() {
    rustc --target "$target" --edition=2021 --crate-type=lib --emit=metadata \
        --extern "lutin_android_bridge=$rlib" -L "dependency=$(dirname "$rlib")" "$1"
}
must_reject() {
    if compile "$1" >stderr 2>&1; then
        printf 'Unexpectedly accepted invalid JNI resource lifetime: %s\n' "$1" >&2
        exit 1
    fi
    if ! grep -Fq 'error[E0505]' stderr; then cat stderr >&2; exit 1; fi
}
cat > allowed.rs <<'RS'
use lutin_android_bridge::native::{AppMotionSnapshot, JavaSharedMemory};
use lutin_android_bridge::raw::android::AppSurfaceTextureProducer;
pub fn motion(owner: AppMotionSnapshot) {
    let view = owner.event();
    let _ = view.event_type();
    drop(owner);
}
pub fn texture(owner: AppSurfaceTextureProducer<'_, '_>) {
    let window = owner.window();
    let _ = window.dimensions();
    drop(owner);
}
pub unsafe fn memory(owner: JavaSharedMemory) {
    let mapping = unsafe { owner.map_read().unwrap() };
    let _ = mapping.size();
    drop(mapping);
    drop(owner);
}
RS
cat > motion.rs <<'RS'
use lutin_android_bridge::native::AppMotionSnapshot;
pub fn invalid(owner: AppMotionSnapshot) {
    let view = owner.event();
    drop(owner);
    let _ = view.event_type();
}
RS
cat > texture.rs <<'RS'
use lutin_android_bridge::raw::android::AppSurfaceTextureProducer;
pub fn invalid(owner: AppSurfaceTextureProducer<'_, '_>) {
    let producer = owner.window();
    drop(owner);
    let _ = producer.dimensions();
}
RS
cat > memory.rs <<'RS'
use lutin_android_bridge::native::JavaSharedMemory;
pub unsafe fn invalid(owner: JavaSharedMemory) {
    let mapping = unsafe { owner.map_read().unwrap() };
    drop(owner);
    let _ = mapping.size();
}
RS
compile allowed.rs
must_reject motion.rs
must_reject texture.rs
must_reject memory.rs
printf 'Rust JNI app resource lifetimes verified: %s\n' "$target"
