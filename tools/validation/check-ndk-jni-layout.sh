#!/usr/bin/env sh
# Verification only: compile header assertions, not a runtime dependency.
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to a Linux-hosted Android NDK}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <stddef.h>
#include <jni.h>
_Static_assert(sizeof(jint) == 4, "JNI integer width");
_Static_assert(sizeof(jboolean) == 1, "JNI boolean width");
_Static_assert(offsetof(struct JNINativeInterface, GetVersion) == 4 * sizeof(void *), "GetVersion slot");
_Static_assert(offsetof(struct JNINativeInterface, ExceptionCheck) == 228 * sizeof(void *), "ExceptionCheck slot");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->GetVersion), jint (*)(JNIEnv*)), "GetVersion type");
_Static_assert(__builtin_types_compatible_p(__typeof__(((struct JNINativeInterface*)0)->ExceptionCheck), jboolean (*)(JNIEnv*)), "ExceptionCheck type");
C
for target in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
    "$bin/$target-clang" -x c -std=c11 -fsyntax-only "$src"
    printf 'JNI ABI matched: %s\n' "$target"
done
