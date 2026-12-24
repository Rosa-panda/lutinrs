#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/surface_control.h>
#include <android/sync.h>
#include <poll.h>
#include <fcntl.h>
#include <cstddef>
#include <type_traits>
#define TYPE(fn,sig) static_assert(std::is_same_v<decltype(&fn),sig>,#fn " prototype")
static_assert(sizeof(ASurfaceTransactionVisibility)==1);
static_assert(ASURFACE_TRANSACTION_VISIBILITY_SHOW==1 && ASURFACE_TRANSACTION_VISIBILITY_HIDE==0);
static_assert(std::is_same_v<ASurfaceTransaction_OnComplete, void(*)(void*,ASurfaceTransactionStats*)>);
TYPE(ASurfaceControl_createFromWindow,ASurfaceControl*(*)(ANativeWindow*,const char*));
TYPE(ASurfaceControl_release,void(*)(ASurfaceControl*));
TYPE(ASurfaceTransaction_create,ASurfaceTransaction*(*)(void));
TYPE(ASurfaceTransaction_delete,void(*)(ASurfaceTransaction*));
TYPE(ASurfaceTransaction_apply,void(*)(ASurfaceTransaction*));
TYPE(ASurfaceTransaction_reparent,void(*)(ASurfaceTransaction*,ASurfaceControl*,ASurfaceControl*));
TYPE(ASurfaceTransaction_setVisibility,void(*)(ASurfaceTransaction*,ASurfaceControl*,ASurfaceTransactionVisibility));
static_assert(sizeof(ARect)==16 && alignof(ARect)==alignof(int32_t));
static_assert(offsetof(ARect,left)==0 && offsetof(ARect,top)==4);
static_assert(offsetof(ARect,right)==8 && offsetof(ARect,bottom)==12);
static_assert(sizeof(ADataSpace)==sizeof(uint32_t), "ADataSpace ABI");
static_assert(ADATASPACE_SRGB==142671872 && ADATASPACE_SRGB_LINEAR==138477568
    && ADATASPACE_DISPLAY_P3==143261696 && ADATASPACE_BT709==281083904
    && ADATASPACE_BT2020_PQ==163971072);
TYPE(ASurfaceTransaction_setBufferAlpha,void(*)(ASurfaceTransaction*,ASurfaceControl*,float));
TYPE(ASurfaceTransaction_setBufferDataSpace,void(*)(ASurfaceTransaction*,ASurfaceControl*,ADataSpace));
TYPE(ASurfaceTransaction_setDamageRegion,void(*)(ASurfaceTransaction*,ASurfaceControl*,const ARect*,uint32_t));
TYPE(ASurfaceTransaction_setBuffer,void(*)(ASurfaceTransaction*,ASurfaceControl*,AHardwareBuffer*,int));
TYPE(ASurfaceTransaction_setOnComplete,void(*)(ASurfaceTransaction*,void*,ASurfaceTransaction_OnComplete));
#if __ANDROID_API__ >= 31
TYPE(ASurfaceTransaction_setPosition,void(*)(ASurfaceTransaction*,ASurfaceControl*,int32_t,int32_t));
TYPE(ASurfaceTransaction_setScale,void(*)(ASurfaceTransaction*,ASurfaceControl*,float,float));
TYPE(ASurfaceTransaction_setBufferTransform,void(*)(ASurfaceTransaction*,ASurfaceControl*,int32_t));
#endif
#if __ANDROID_API__ >= 33
static_assert(sizeof(AVsyncId)==8);
TYPE(ASurfaceTransaction_setFrameTimeline,void(*)(ASurfaceTransaction*,AVsyncId));
#endif
TYPE(ASurfaceTransactionStats_getLatchTime,int64_t(*)(ASurfaceTransactionStats*));
TYPE(ASurfaceTransactionStats_getPresentFenceFd,int(*)(ASurfaceTransactionStats*));
TYPE(ASurfaceTransactionStats_getASurfaceControls,void(*)(ASurfaceTransactionStats*,ASurfaceControl***,size_t*));
TYPE(ASurfaceTransactionStats_releaseASurfaceControls,void(*)(ASurfaceControl**));
TYPE(ASurfaceTransactionStats_getPreviousReleaseFenceFd,int(*)(ASurfaceTransactionStats*,ASurfaceControl*));
TYPE(sync_merge,int32_t(*)(const char*,int32_t,int32_t));
TYPE(sync_file_info,struct sync_file_info*(*)(int32_t));
TYPE(sync_file_info_free,void(*)(struct sync_file_info*));
TYPE(poll,int(*)(struct pollfd*,unsigned int,int));
static_assert(sizeof(struct pollfd)==8 && offsetof(struct pollfd,events)==4 && offsetof(struct pollfd,revents)==6);
static_assert(POLLIN==1 && POLLERR==8 && POLLHUP==16 && POLLNVAL==32);
static_assert(F_GETFD == 1 && FD_CLOEXEC == 1, "fence adoption fd flags");
static_assert(sizeof(struct sync_file_info)==56);
static_assert(offsetof(struct sync_file_info,status)==32);
static_assert(offsetof(struct sync_file_info,sync_fence_info)==48);
C
for triple in aarch64-linux-android29 armv7a-linux-androideabi29 i686-linux-android29 x86_64-linux-android29; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 timeline_triple=${triple%29}33
 "$bin/$timeline_triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'SurfaceControl ABI matched: %s (including API 33 frame timeline)\n' "$triple"
done
