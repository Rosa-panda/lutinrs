#!/usr/bin/env sh
set -eu
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/multinetwork.h>
#include <type_traits>
static_assert(std::is_same_v<net_handle_t,uint64_t>);
static_assert(std::is_same_v<decltype(&android_setsocknetwork),int(*)(uint64_t,int)>);
static_assert(NETWORK_UNSPECIFIED == uint64_t{0});
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'Per-socket routing ABI matched: %s\n' "$triple"
done
