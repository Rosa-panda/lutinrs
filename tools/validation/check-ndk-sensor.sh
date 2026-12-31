#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <stddef.h>
#include <android/sensor.h>
_Static_assert(ASENSOR_TYPE_LIGHT==5 && ASENSOR_TYPE_PRESSURE==6 && ASENSOR_TYPE_RELATIVE_HUMIDITY==12 &&
               ASENSOR_TYPE_AMBIENT_TEMPERATURE==13 &&
               offsetof(ASensorEvent,light)==offsetof(ASensorEvent,distance) &&
               offsetof(ASensorEvent,pressure)==offsetof(ASensorEvent,distance) &&
               offsetof(ASensorEvent,relative_humidity)==offsetof(ASensorEvent,distance) &&
               offsetof(ASensorEvent,temperature)==offsetof(ASensorEvent,distance), "environmental scalar event ABI");
#include <stdbool.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(ASENSOR_TYPE_ACCELEROMETER==1&&ASENSOR_TYPE_GYROSCOPE==4,"sensor types");
_Static_assert(sizeof(ASensorEvent)==104&&offsetof(ASensorEvent,timestamp)==16&&offsetof(ASensorEvent,data)==24&&offsetof(ASensorEvent,flags)==88,"sensor event layout");
TYPE(ASensorManager_getInstanceForPackage,ASensorManager*(*)(const char*));
TYPE(ASensorManager_getDefaultSensor,ASensor const*(*)(ASensorManager*,int));
TYPE(ASensorManager_createEventQueue,ASensorEventQueue*(*)(ASensorManager*,ALooper*,int,ALooper_callbackFunc,void*));
TYPE(ASensorManager_destroyEventQueue,int(*)(ASensorManager*,ASensorEventQueue*));
#if __ANDROID_API__ >= 29
TYPE(ASensor_getHandle,int(*)(ASensor const*));
#endif
_Static_assert(ASENSOR_TYPE_MAGNETIC_FIELD == 2 && offsetof(ASensorEvent,magnetic) == 24,
 "calibrated magnetic vector ABI");
_Static_assert(__builtin_types_compatible_p(__typeof__(((ASensorEvent*)0)->magnetic),ASensorVector),
 "calibrated magnetic data is ASensorVector");
_Static_assert(sizeof(ASensorVector)==16 && offsetof(ASensorVector,status)==12,"motion vector accuracy offset");
_Static_assert(__builtin_types_compatible_p(__typeof__(((ASensorVector*)0)->status),int8_t),"signed motion precision status");
_Static_assert(ASENSOR_STATUS_NO_CONTACT==-1 && ASENSOR_STATUS_UNRELIABLE==0 &&
    ASENSOR_STATUS_ACCURACY_LOW==1 && ASENSOR_STATUS_ACCURACY_MEDIUM==2 &&
    ASENSOR_STATUS_ACCURACY_HIGH==3,"native motion accuracy constants");
TYPE(ASensorManager_createSharedMemoryDirectChannel,int(*)(ASensorManager*,int,size_t));
TYPE(ASensorManager_destroyDirectChannel,void(*)(ASensorManager*,int));
TYPE(ASensor_getMinDelay,int(*)(ASensor const*));
TYPE(ASensor_getResolution,float(*)(ASensor const*));
TYPE(ASensor_getReportingMode,int(*)(ASensor const*));
TYPE(ASensor_isWakeUpSensor,bool(*)(ASensor const*));
TYPE(ASensor_getHighestDirectReportRateLevel,int(*)(ASensor const*));
TYPE(ASensor_isDirectChannelTypeSupported,bool(*)(ASensor const*,int));
_Static_assert(AREPORTING_MODE_INVALID == -1 && AREPORTING_MODE_CONTINUOUS == 0 &&
 AREPORTING_MODE_ON_CHANGE == 1 && AREPORTING_MODE_ONE_SHOT == 2 && AREPORTING_MODE_SPECIAL_TRIGGER == 3, "reporting mode ABI");
_Static_assert(ASENSOR_DIRECT_RATE_STOP == 0 && ASENSOR_DIRECT_RATE_NORMAL == 1 &&
 ASENSOR_DIRECT_RATE_FAST == 2 && ASENSOR_DIRECT_RATE_VERY_FAST == 3, "direct rate ABI");
_Static_assert(ASENSOR_DIRECT_CHANNEL_TYPE_SHARED_MEMORY == 1 && ASENSOR_DIRECT_CHANNEL_TYPE_HARDWARE_BUFFER == 2, "direct channel ABI");
TYPE(ASensor_getFifoMaxEventCount,int(*)(ASensor const*));
TYPE(ASensor_getFifoReservedEventCount,int(*)(ASensor const*));
TYPE(ASensorEventQueue_registerSensor,int(*)(ASensorEventQueue*,ASensor const*,int32_t,int64_t));
TYPE(ASensorEventQueue_setEventRate,int(*)(ASensorEventQueue*,ASensor const*,int32_t));
_Static_assert(ASENSOR_TYPE_PROXIMITY == 8 && offsetof(ASensorEvent,distance) == 24, "proximity sample ABI");
_Static_assert(__builtin_types_compatible_p(__typeof__(((ASensorEvent*)0)->distance),float),"proximity distance scalar");
TYPE(ASensorEventQueue_enableSensor,int(*)(ASensorEventQueue*,ASensor const*));
TYPE(ASensorEventQueue_disableSensor,int(*)(ASensorEventQueue*,ASensor const*));
TYPE(ASensorEventQueue_getEvents,ssize_t(*)(ASensorEventQueue*,ASensorEvent*,size_t));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 "$bin/${triple%26}29-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'ASensorEventQueue ABI matched: %s\n' "$triple"
done
