#!/usr/bin/env sh
# Verify that scoped native owners cannot outlive their borrowed capability.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
target=${ANDROID_RUST_TARGET:-aarch64-linux-android}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir "$out/src"
# Escape an arbitrary absolute checkout path for a TOML quoted string.
escaped=$(printf '%s' "$root" | sed 's/\\/\\\\/g; s/"/\\"/g')
cat > "$out/Cargo.toml" <<MANIFEST
[package]
name = "lutinrs-worker-lifetime-probe"
version = "0.0.0"
edition = "2021"
[dependencies]
lutin-android-bridge = { path = "$escaped" }
MANIFEST
check() {
    CARGO_TARGET_DIR="$out/target" cargo check --quiet --offline --manifest-path "$out/Cargo.toml" --target "$target"
}
cat > "$out/src/main.rs" <<'RUST'
use lutin_android_bridge::native::{with_current_hint_worker, AppHintWorkerGroup};
use core::time::Duration;
fn main() {
    let _ = with_current_hint_worker(|worker| {
        let group = AppHintWorkerGroup::new(&[worker], Duration::from_millis(16));
        drop(group);
    });
}
RUST
check
cat > "$out/src/main.rs" <<'RUST'
use lutin_android_bridge::native::{with_current_hint_worker, AppHintWorker};
fn escape() -> AppHintWorker<'static> {
    with_current_hint_worker(|worker| worker).unwrap()
}
fn main() { let _ = escape(); }
RUST
if check > "$out/token.log" 2>&1; then
    echo "error: public worker token escaped its active scope" >&2
    exit 1
fi
grep -Fq 'lifetime may not live long enough' "$out/token.log" || { cat "$out/token.log"; exit 1; }
cat > "$out/src/main.rs" <<'RUST'
use lutin_android_bridge::native::{with_current_hint_worker, AppHintWorkerGroup};
use core::time::Duration;
fn escape() -> AppHintWorkerGroup<'static> {
    with_current_hint_worker(|worker| {
        AppHintWorkerGroup::new(&[worker], Duration::from_millis(16)).unwrap()
    }).unwrap()
}
fn main() { let _ = escape(); }
RUST
if check > "$out/group.log" 2>&1; then
    echo "error: native hint group escaped its worker capability scope" >&2
    exit 1
fi
grep -Fq 'lifetime may not live long enough' "$out/group.log" || { cat "$out/group.log"; exit 1; }
cat > "$out/src/main.rs" <<'RUST'
use lutin_android_bridge::native::SealedAppMemory;
fn escape() -> &'static [u8] {
    let data = SealedAppMemory::from_bytes(c"sealed", b"sample", 6).unwrap();
    let view = data.map_range(1, 2).unwrap();
    view.bytes()
}
fn main() { let _ = escape(); }
RUST
if check > "$out/map.log" 2>&1; then
    echo "error: private map bytes escaped their owner" >&2
    exit 1
fi
grep -Fq 'cannot return value referencing local variable' "$out/map.log" || { cat "$out/map.log"; exit 1; }
printf 'Scoped worker, group and sealed mapping escape checks passed: %s\n' "$target"
