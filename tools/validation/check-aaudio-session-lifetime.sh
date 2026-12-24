#!/usr/bin/env sh
# Verify the platform-targeted Rust type, including the reason for rejection.
set -eu
target=${1:?Android target}
rlib=${2:?Native bridge rlib}
test -f "$rlib"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
cat > allowed.rs <<'RS'
use lutin_android_bridge::audio::AudioOutputStream;
pub fn finish(output: AudioOutputStream<i16>) {
    let session = output.effect_session().unwrap();
    let _ = session.as_android_id();
    let _ = output.close();
}
RS
cat > reject.rs <<'RS'
use lutin_android_bridge::audio::AudioOutputStream;
pub fn invalid(output: AudioOutputStream<i16>) {
    let session = output.effect_session().unwrap();
    let _ = output.release_resources();
    let _ = session.as_android_id();
}
RS
compile() {
    rustc --target "$target" --edition=2021 --crate-type=lib --emit=metadata \
        --extern "lutin_android_bridge=$rlib" -L "dependency=$(dirname "$rlib")" "$1"
}
compile allowed.rs
if compile reject.rs >stderr 2>&1; then
    echo 'Effect session unexpectedly outlived the audio stream owner.' >&2
    exit 1
fi
if ! grep -Fq 'error[E0505]' stderr; then cat stderr >&2; exit 1; fi
printf 'Rust audio effects session lifetime verified: %s\n' "$target"
