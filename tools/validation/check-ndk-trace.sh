#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/trace.h>
#include <type_traits>
#define TYPE(fn,sig) static_assert(std::is_same_v<decltype(&fn),sig>,#fn " prototype")
TYPE(ATrace_isEnabled,bool(*)(void));
TYPE(ATrace_beginSection,void(*)(const char*));
TYPE(ATrace_endSection,void(*)(void));
TYPE(ATrace_beginAsyncSection,void(*)(const char*,int32_t));
TYPE(ATrace_endAsyncSection,void(*)(const char*,int32_t));
TYPE(ATrace_setCounter,void(*)(const char*,int64_t));
C
for triple in aarch64-linux-android29 armv7a-linux-androideabi29 i686-linux-android29 x86_64-linux-android29; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'App trace ABI matched: %s\n' "$triple"
done
