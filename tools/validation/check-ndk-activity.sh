#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/native_activity.h>
#include <stddef.h>
#define FIELD(structure, name, index) _Static_assert(offsetof(structure,name)==index*sizeof(void*),#name " offset")
#define CB(name,signature) _Static_assert(__builtin_types_compatible_p(__typeof__(((ANativeActivityCallbacks*)0)->name),signature),#name " callback")
_Static_assert(sizeof(ANativeActivity)==10*sizeof(void*),"Activity layout");
FIELD(ANativeActivity,callbacks,0); FIELD(ANativeActivity,vm,1); FIELD(ANativeActivity,env,2); FIELD(ANativeActivity,clazz,3); FIELD(ANativeActivity,internalDataPath,4); FIELD(ANativeActivity,externalDataPath,5); FIELD(ANativeActivity,sdkVersion,6); FIELD(ANativeActivity,instance,7); FIELD(ANativeActivity,assetManager,8); FIELD(ANativeActivity,obbPath,9);
_Static_assert(sizeof(ANativeActivityCallbacks)==16*sizeof(void*),"callback layout");
FIELD(ANativeActivityCallbacks,onStart,0); FIELD(ANativeActivityCallbacks,onResume,1); FIELD(ANativeActivityCallbacks,onSaveInstanceState,2); FIELD(ANativeActivityCallbacks,onPause,3); FIELD(ANativeActivityCallbacks,onStop,4); FIELD(ANativeActivityCallbacks,onDestroy,5); FIELD(ANativeActivityCallbacks,onWindowFocusChanged,6); FIELD(ANativeActivityCallbacks,onNativeWindowCreated,7); FIELD(ANativeActivityCallbacks,onNativeWindowResized,8); FIELD(ANativeActivityCallbacks,onNativeWindowRedrawNeeded,9); FIELD(ANativeActivityCallbacks,onNativeWindowDestroyed,10); FIELD(ANativeActivityCallbacks,onInputQueueCreated,11); FIELD(ANativeActivityCallbacks,onInputQueueDestroyed,12); FIELD(ANativeActivityCallbacks,onContentRectChanged,13); FIELD(ANativeActivityCallbacks,onConfigurationChanged,14); FIELD(ANativeActivityCallbacks,onLowMemory,15);
CB(onStart,void(*)(ANativeActivity*)); CB(onResume,void(*)(ANativeActivity*)); CB(onSaveInstanceState,void*(*)(ANativeActivity*,size_t*)); CB(onPause,void(*)(ANativeActivity*)); CB(onStop,void(*)(ANativeActivity*)); CB(onDestroy,void(*)(ANativeActivity*)); CB(onWindowFocusChanged,void(*)(ANativeActivity*,int)); CB(onNativeWindowCreated,void(*)(ANativeActivity*,ANativeWindow*)); CB(onNativeWindowResized,void(*)(ANativeActivity*,ANativeWindow*)); CB(onNativeWindowRedrawNeeded,void(*)(ANativeActivity*,ANativeWindow*)); CB(onNativeWindowDestroyed,void(*)(ANativeActivity*,ANativeWindow*)); CB(onInputQueueCreated,void(*)(ANativeActivity*,AInputQueue*)); CB(onInputQueueDestroyed,void(*)(ANativeActivity*,AInputQueue*)); CB(onContentRectChanged,void(*)(ANativeActivity*,const ARect*)); CB(onConfigurationChanged,void(*)(ANativeActivity*)); CB(onLowMemory,void(*)(ANativeActivity*));
_Static_assert(__builtin_types_compatible_p(ANativeActivity_createFunc,void(ANativeActivity*,void*,size_t)),"entry ABI");
_Static_assert(__builtin_types_compatible_p(__typeof__(&ANativeActivity_finish),void(*)(ANativeActivity*)),"finish ABI");
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'ANativeActivity ABI matched: %s\n' "$triple"
done
