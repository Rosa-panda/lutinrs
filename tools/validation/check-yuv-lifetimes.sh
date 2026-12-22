#!/usr/bin/env sh
# Compile actual Android Rust types. Negative cases must fail for the exact
# aliasing reason, not because the crate or fixture failed to build.
set -eu
target=${1:?Android Rust target used by the consuming APK}
rlib=${2:?Path to the Android lutin-android-bridge rlib}
test -f "$rlib"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
compile() {
    rustc --target "$target" --edition=2021 --crate-type=lib --emit=metadata         --extern "lutin_android_bridge=$rlib" -L "dependency=$(dirname "$rlib")" "$1"
}
reject() {
    src=$1
    reason=$2
    if compile "$src" >stderr 2>&1; then
        echo "Unexpectedly compiled unsafe lifetime shape: $src" >&2
        return 1
    fi
    if ! grep -Fq "error[$reason]" stderr; then
        cat stderr >&2
        return 1
    fi
}

cat > allowed.rs <<'RS'
use lutin_android_bridge::native::AppYuvReader;
pub fn borrow_producer_and_consumer(owner: &mut AppYuvReader) {
    let (surface, mut consumer) = owner.split();
    if let Some(mut frame) = consumer.try_next().unwrap() {
        let view = frame.view().unwrap();
        let _ = view.sample(0, 0);
    }
    let _ = surface.as_raw();
    let _ = consumer.try_next();
}
RS
cat > double.rs <<'RS'
use lutin_android_bridge::native::AppYuvReader;
pub fn invalid(owner: &mut AppYuvReader) {
    let (_, mut consumer) = owner.split();
    let first = consumer.try_next().unwrap().unwrap();
    let _second = consumer.try_next();
    let _ = first.timestamp_nanos();
}
RS
cat > frame.rs <<'RS'
use lutin_android_bridge::native::AppYuvReader;
pub fn invalid(owner: &mut AppYuvReader) {
    let (_, mut consumer) = owner.split();
    let mut frame = consumer.try_next().unwrap().unwrap();
    let plane = frame.view().unwrap().planes().0;
    drop(frame);
    let _ = plane.sample(0, 0);
}
RS
cat > reader.rs <<'RS'
use lutin_android_bridge::native::AppYuvReader;
pub fn invalid(mut owner: AppYuvReader) {
    let (_, mut consumer) = owner.split();
    let frame = consumer.try_next().unwrap().unwrap();
    drop(owner);
    let _ = frame.timestamp_nanos();
}
RS

compile allowed.rs
reject double.rs E0499
reject frame.rs E0505
reject reader.rs E0505
printf 'Rust YUV owner lifetimes verified: %s\n' "$target"
