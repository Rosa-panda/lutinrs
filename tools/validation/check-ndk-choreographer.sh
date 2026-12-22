#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/choreographer.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
TYPE(AChoreographer_getInstance,AChoreographer*(*)(void));
TYPE(AChoreographer_postFrameCallback64,void(*)(AChoreographer*,void(*)(int64_t,void*),void*));
#if __LP64__
_Static_assert(sizeof(long)==8,"LP64 callback time");
TYPE(AChoreographer_postFrameCallback,void(*)(AChoreographer*,void(*)(long,void*),void*));
#endif
C
for triple in aarch64-linux-android29 armv7a-linux-androideabi29 i686-linux-android29 x86_64-linux-android29; do
 "$bin/$triple-clang" -x c -std=c11 -Wno-deprecated-declarations -fsyntax-only "$src"
 printf 'AChoreographer ABI matched: %s\n' "$triple"
done
