#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/input.h>
#include <jni.h>
#include <errno.h>
_Static_assert(EINTR==4 && EAGAIN==11,"input queue status values");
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
TYPE(AMotionEvent_getToolType,int32_t(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getButtonState,int32_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getFlags,int32_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getEdgeFlags,int32_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getMetaState,int32_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getDownTime,int64_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getXPrecision,float(*)(const AInputEvent*));
TYPE(AMotionEvent_getYPrecision,float(*)(const AInputEvent*));
TYPE(AMotionEvent_getAxisValue,float(*)(const AInputEvent*,int32_t,size_t));
TYPE(AMotionEvent_getHistoricalAxisValue,float(*)(const AInputEvent*,int32_t,size_t,size_t));
_Static_assert(AMOTION_EVENT_TOOL_TYPE_UNKNOWN==0&&AMOTION_EVENT_TOOL_TYPE_FINGER==1&&AMOTION_EVENT_TOOL_TYPE_STYLUS==2&&AMOTION_EVENT_TOOL_TYPE_MOUSE==3&&AMOTION_EVENT_TOOL_TYPE_ERASER==4,"pointer tools");
_Static_assert(AMOTION_EVENT_AXIS_X==0&&AMOTION_EVENT_AXIS_Y==1&&AMOTION_EVENT_AXIS_PRESSURE==2&&AMOTION_EVENT_AXIS_SIZE==3&&AMOTION_EVENT_AXIS_TOUCH_MAJOR==4&&AMOTION_EVENT_AXIS_TOUCH_MINOR==5&&AMOTION_EVENT_AXIS_TOOL_MAJOR==6&&AMOTION_EVENT_AXIS_TOOL_MINOR==7&&AMOTION_EVENT_AXIS_ORIENTATION==8,"touch axes");
_Static_assert(AMOTION_EVENT_AXIS_VSCROLL==9&&AMOTION_EVENT_AXIS_HSCROLL==10&&AMOTION_EVENT_AXIS_Z==11&&AMOTION_EVENT_AXIS_RX==12&&AMOTION_EVENT_AXIS_RY==13&&AMOTION_EVENT_AXIS_RZ==14,"scroll and rotation axes");
_Static_assert(AMOTION_EVENT_AXIS_HAT_X==15&&AMOTION_EVENT_AXIS_HAT_Y==16&&AMOTION_EVENT_AXIS_LTRIGGER==17&&AMOTION_EVENT_AXIS_RTRIGGER==18&&AMOTION_EVENT_AXIS_THROTTLE==19&&AMOTION_EVENT_AXIS_RUDDER==20&&AMOTION_EVENT_AXIS_WHEEL==21&&AMOTION_EVENT_AXIS_GAS==22&&AMOTION_EVENT_AXIS_BRAKE==23,"controller axes");
_Static_assert(AMOTION_EVENT_AXIS_DISTANCE==24&&AMOTION_EVENT_AXIS_TILT==25&&AMOTION_EVENT_AXIS_SCROLL==26&&AMOTION_EVENT_AXIS_RELATIVE_X==27&&AMOTION_EVENT_AXIS_RELATIVE_Y==28,"stylus and relative axes");
TYPE(AMotionEvent_getX,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getY,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getRawX,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getRawY,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getPressure,float(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getEventTime,int64_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getHistorySize,size_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getHistoricalEventTime,int64_t(*)(const AInputEvent*,size_t));
TYPE(AMotionEvent_getHistoricalX,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AMotionEvent_getHistoricalRawX,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AMotionEvent_getHistoricalRawY,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AMotionEvent_getHistoricalY,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AMotionEvent_getHistoricalPressure,float(*)(const AInputEvent*,size_t,size_t));
TYPE(AInputQueue_hasEvents,int32_t(*)(AInputQueue*));
TYPE(AInputQueue_getEvent,int32_t(*)(AInputQueue*,AInputEvent**));
TYPE(AInputQueue_preDispatchEvent,int32_t(*)(AInputQueue*,AInputEvent*));
TYPE(AInputQueue_finishEvent,void(*)(AInputQueue*,AInputEvent*,int));
TYPE(AInputQueue_attachLooper,void(*)(AInputQueue*,ALooper*,int,ALooper_callbackFunc,void*));
#if __ANDROID_API__ >= 31
TYPE(AMotionEvent_fromJava,const AInputEvent*(*)(JNIEnv*,jobject));
TYPE(AInputEvent_release,void(*)(const AInputEvent*));
#endif
#if __ANDROID_API__ >= 33
TYPE(AMotionEvent_getClassification,int32_t(*)(const AInputEvent*));
TYPE(AMotionEvent_getActionButton,int32_t(*)(const AInputEvent*));
_Static_assert(AMOTION_EVENT_ACTION_BUTTON_PRESS==11&&AMOTION_EVENT_ACTION_BUTTON_RELEASE==12&&
  AMOTION_EVENT_BUTTON_PRIMARY==1&&AMOTION_EVENT_BUTTON_STYLUS_SECONDARY==64,"motion button ABI");
_Static_assert(AMOTION_EVENT_CLASSIFICATION_NONE==0&&AMOTION_EVENT_CLASSIFICATION_AMBIGUOUS_GESTURE==1&&AMOTION_EVENT_CLASSIFICATION_DEEP_PRESS==2&&AMOTION_EVENT_CLASSIFICATION_TWO_FINGER_SWIPE==3&&AMOTION_EVENT_CLASSIFICATION_MULTI_FINGER_SWIPE==4&&AMOTION_EVENT_CLASSIFICATION_PINCH==5,"motion classification values");
#endif
TYPE(AInputQueue_detachLooper,void(*)(AInputQueue*));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26 aarch64-linux-android31 armv7a-linux-androideabi31 i686-linux-android31 x86_64-linux-android31 aarch64-linux-android33 armv7a-linux-androideabi33 i686-linux-android33 x86_64-linux-android33; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'AInputQueue/AInputEvent ABI matched: %s\n' "$triple"
done
