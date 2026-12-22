#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/input.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(AINPUT_EVENT_TYPE_KEY==1&&AINPUT_EVENT_TYPE_MOTION==2,"input type");
_Static_assert(AMOTION_EVENT_ACTION_MASK==0xff&&AMOTION_EVENT_ACTION_POINTER_INDEX_MASK==0xff00&&AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT==8,"motion action packing");
TYPE(AInputEvent_getType,int32_t(*)(const AInputEvent*));
TYPE(AInputEvent_getSource,int32_t(*)(const AInputEvent*));
TYPE(AKeyEvent_getAction,int32_t(*)(const AInputEvent*));
TYPE(AKeyEvent_getKeyCode,int32_t(*)(const AInputEvent*));
TYPE(AKeyEvent_getMetaState,int32_t(*)(const AInputEvent*));
TYPE(AKeyEvent_getRepeatCount,int32_t(*)(const AInputEvent*));
TYPE(AKeyEvent_getDownTime,int64_t(*)(const AInputEvent*));
TYPE(AKeyEvent_getEventTime,int64_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getAction,int32_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getPointerCount,size_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getPointerId,int32_t(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getX,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getY,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getPressure,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getEventTime,int64_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getHistorySize,size_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getHistoricalEventTime,int64_t(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getHistoricalX,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AMotionEvent_getHistoricalY,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AMotionEvent_getHistoricalPressure,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AInputQueue_hasEvents,int32_t(*)(AInputQueue*));
TYPE(AInputQueue_getEvent,int32_t(*)(AInputQueue*,AInputEvent**));
TYPE(AInputQueue_preDispatchEvent,int32_t(*)(AInputQueue*,AInputEvent*));
TYPE(AInputQueue_finishEvent,void(*)(AInputQueue*,AInputEvent*,int));
TYPE(AInputQueue_attachLooper,void(*)(AInputQueue*,ALooper*,int,ALooper_callbackFunc,void*));
TYPE(AInputQueue_detachLooper,void(*)(AInputQueue*));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'AInputQueue/AInputEvent ABI matched: %s\n' "$triple"
done
