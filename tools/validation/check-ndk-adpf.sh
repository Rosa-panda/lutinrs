#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/thermal.h>
#include <android/api-level.h>
#include <cstddef>
#include <dlfcn.h>
#include <android/performance_hint.h>
#include <unistd.h>
#include <type_traits>
#define TYPE(fn,sig) static_assert(std::is_same_v<decltype(&fn),sig>,#fn " prototype")
static_assert(sizeof(AThermalStatus)==4 && ATHERMAL_STATUS_ERROR==-1 && ATHERMAL_STATUS_NONE==0 && ATHERMAL_STATUS_LIGHT==1 && ATHERMAL_STATUS_MODERATE==2 && ATHERMAL_STATUS_SEVERE==3 && ATHERMAL_STATUS_CRITICAL==4 && ATHERMAL_STATUS_EMERGENCY==5 && ATHERMAL_STATUS_SHUTDOWN==6,"thermal status");
static_assert(std::is_same_v<AThermal_StatusCallback,void(*)(void*,AThermalStatus)>,"thermal callback");
static_assert(sizeof(Dl_info)==4*sizeof(void*) && RTLD_NOLOAD==4);
static_assert(RTLD_NOW==(sizeof(void*)==8?2:0));
TYPE(dladdr,int(*)(const void*,Dl_info*));
TYPE(AThermal_acquireManager,AThermalManager*(*)(void));
TYPE(AThermal_releaseManager,void(*)(AThermalManager*));
TYPE(AThermal_getCurrentThermalStatus,AThermalStatus(*)(AThermalManager*));
TYPE(AThermal_registerThermalStatusListener,int(*)(AThermalManager*,AThermal_StatusCallback,void*));
TYPE(AThermal_unregisterThermalStatusListener,int(*)(AThermalManager*,AThermal_StatusCallback,void*));
#if __ANDROID_API__ >= 31
TYPE(AThermal_getThermalHeadroom,float(*)(AThermalManager*,int));
#if __ANDROID_API__ >= 35
TYPE(android_get_device_api_level,int(*)(void));
TYPE(AThermal_getThermalHeadroomThresholds,int(*)(AThermalManager*,const AThermalHeadroomThreshold**,size_t*));
TYPE(AWorkDuration_create,AWorkDuration*(*)(void));
TYPE(AWorkDuration_release,void(*)(AWorkDuration*));
TYPE(AWorkDuration_setWorkPeriodStartTimestampNanos,void(*)(AWorkDuration*,int64_t));
TYPE(AWorkDuration_setActualTotalDurationNanos,void(*)(AWorkDuration*,int64_t));
TYPE(AWorkDuration_setActualCpuDurationNanos,void(*)(AWorkDuration*,int64_t));
TYPE(AWorkDuration_setActualGpuDurationNanos,void(*)(AWorkDuration*,int64_t));
TYPE(APerformanceHint_setPreferPowerEfficiency,int(*)(APerformanceHintSession*,bool));
TYPE(APerformanceHint_reportActualWorkDuration2,int(*)(APerformanceHintSession*,AWorkDuration*));
static_assert(sizeof(AThermalHeadroomThreshold)==8 && offsetof(AThermalHeadroomThreshold,thermalStatus)==4);
#endif
#endif
#if __ANDROID_API__ >= 33
TYPE(APerformanceHint_getManager,APerformanceHintManager*(*)(void));
TYPE(APerformanceHint_createSession,APerformanceHintSession*(*)(APerformanceHintManager*,const int32_t*,size_t,int64_t));
TYPE(APerformanceHint_getPreferredUpdateRateNanos,int64_t(*)(APerformanceHintManager*));
TYPE(APerformanceHint_updateTargetWorkDuration,int(*)(APerformanceHintSession*,int64_t));
TYPE(APerformanceHint_reportActualWorkDuration,int(*)(APerformanceHintSession*,int64_t));
TYPE(APerformanceHint_closeSession,void(*)(APerformanceHintSession*));
#if __ANDROID_API__ >= 34
TYPE(APerformanceHint_setThreads,int(*)(APerformanceHintSession*,const int32_t*,size_t));
#endif
TYPE(gettid,pid_t(*)(void));
#endif
C
for triple in aarch64-linux-android30 armv7a-linux-androideabi30 i686-linux-android30 x86_64-linux-android30 aarch64-linux-android33 armv7a-linux-androideabi33 i686-linux-android33 x86_64-linux-android33; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 "$bin/${triple%??}35-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'Thermal / ADPF ABI matched: %s (and API 35 thresholds)\n' "$triple"
done
