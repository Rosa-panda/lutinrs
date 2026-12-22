#!/usr/bin/env sh
# Verification only: require a Linux host with rustc and a JDK.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rustc --edition=2021 --crate-type=cdylib -C panic=abort \
    "$root/tools/validation/jvm/native.rs" -o "$out/libjni_smoke.so"
# Compile only verification ABI stubs into the temporary host classpath.
if command -v javac >/dev/null 2>&1; then
    javac -d "$out" "$root/tools/validation/jvm/android/content/SharedPreferences.java" \
        "$root/tools/validation/jvm/android/content/Context.java"
else
    java "$root/tools/validation/jvm/CompileFixture.java" -d "$out" \
        "$root/tools/validation/jvm/android/content/SharedPreferences.java" \
        "$root/tools/validation/jvm/android/content/Context.java"
fi
if ! java -Xcheck:jni -cp "$out" "$root/tools/validation/jvm/JniSmoke.java" \
    "$out/libjni_smoke.so" > "$out/jvm.log" 2>&1; then
    cat "$out/jvm.log"
    exit 1
fi
cat "$out/jvm.log"
grep -Fxq 'Direct JNI smoke passed' "$out/jvm.log"
! grep -Eq 'WARNING|FATAL ERROR' "$out/jvm.log" || exit 1
