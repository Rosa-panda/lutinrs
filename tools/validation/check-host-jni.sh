#!/usr/bin/env sh
# Verification only: require a Linux host with rustc and a JDK.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rustc --edition=2021 --crate-type=cdylib -C panic=abort \
    "$root/tools/validation/jvm/native.rs" -o "$out/libjni_smoke.so"
if ! java -Xcheck:jni "$root/tools/validation/jvm/JniSmoke.java" \
    "$out/libjni_smoke.so" > "$out/jvm.log" 2>&1; then
    cat "$out/jvm.log"
    exit 1
fi
cat "$out/jvm.log"
grep -Fxq 'Direct JNI smoke passed' "$out/jvm.log"
! grep -Eq 'WARNING|FATAL ERROR' "$out/jvm.log" || exit 1
