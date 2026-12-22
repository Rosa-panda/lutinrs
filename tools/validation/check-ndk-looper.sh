#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/looper.h>
#define TYPE(fn, sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn), sig), #fn " prototype")
_Static_assert(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS==1,"prepare flag");
_Static_assert(ALOOPER_EVENT_INPUT==1&&ALOOPER_EVENT_OUTPUT==2&&ALOOPER_EVENT_ERROR==4&&ALOOPER_EVENT_HANGUP==8&&ALOOPER_EVENT_INVALID==16,"poll event bits");
_Static_assert(ALOOPER_POLL_WAKE==-1&&ALOOPER_POLL_CALLBACK==-2&&ALOOPER_POLL_TIMEOUT==-3&&ALOOPER_POLL_ERROR==-4,"poll results");
TYPE(ALooper_forThread,ALooper*(*)(void));
TYPE(ALooper_prepare,ALooper*(*)(int));
TYPE(ALooper_acquire,void(*)(ALooper*));
TYPE(ALooper_release,void(*)(ALooper*));
TYPE(ALooper_wake,void(*)(ALooper*));
TYPE(ALooper_pollOnce,int(*)(int,int*,int*,void**));
TYPE(ALooper_addFd,int(*)(ALooper*,int,int,int,ALooper_callbackFunc,void*));
TYPE(ALooper_removeFd,int(*)(ALooper*,int));
_Static_assert(__builtin_types_compatible_p(ALooper_callbackFunc,int(*)(int,int,void*)),"callback signature");
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
  "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
  printf 'ALooper ABI matched: %s\n' "$triple"
done
