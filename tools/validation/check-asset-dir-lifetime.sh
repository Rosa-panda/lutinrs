#!/usr/bin/env sh
set -eu
target=${1:?Android target}
rlib=${2:?Native bridge rlib}
test -f "$rlib"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
cat > allowed.rs <<'RS'
use lutin_android_bridge::raw::android::AppAssetDir;
pub fn allowed(dir: &mut AppAssetDir<'_>) {
    let borrowed = dir.next_name().unwrap();
    let _ = borrowed.to_bytes().len();
    dir.rewind();
    let _ = dir.next_name();
}
RS
cat > reject.rs <<'RS'
use lutin_android_bridge::raw::android::AppAssetDir;
pub fn invalid(dir: &mut AppAssetDir<'_>) {
    let borrowed = dir.next_name().unwrap();
    dir.rewind();
    let _ = borrowed.to_bytes().len();
}
RS
compile() {
 rustc --target "$target" --edition=2021 --crate-type=lib --emit=metadata \
   --extern "lutin_android_bridge=$rlib" -L "dependency=$(dirname "$rlib")" "$1"
}
compile allowed.rs
if compile reject.rs >stderr 2>&1; then
 echo 'APK asset iterator unexpectedly invalidated a live filename borrow' >&2
 exit 1
fi
if ! grep -Fq 'error[E0499]' stderr; then cat stderr >&2; exit 1; fi
printf 'Rust APK asset filename lifetime verified: %s\n' "$target"
