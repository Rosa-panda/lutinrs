#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <android/hardware_buffer_jni.h>
#include <android/surface_texture.h>
#include <android/surface_texture_jni.h>
#include <stddef.h>
#include <errno.h>
#include <poll.h>
_Static_assert(EAGAIN==11 && EPIPE==32,"native descriptor results");
#include <android/trace.h>
#define TYPE(fn, sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn), sig), #fn " prototype")
TYPE(poll,int(*)(struct pollfd*,nfds_t,int));
_Static_assert(__builtin_types_compatible_p(nfds_t,unsigned int),"Bionic poll count ABI");
_Static_assert(sizeof(struct pollfd)==8&&offsetof(struct pollfd,revents)==6,"poll result layout");
_Static_assert(POLLIN==1&&POLLERR==8&&POLLHUP==16&&POLLNVAL==32,"poll result masks");
TYPE(ATrace_isEnabled,bool(*)(void));
TYPE(ATrace_beginSection,void(*)(const char*));
TYPE(ATrace_endSection,void(*)(void));
_Static_assert(WINDOW_FORMAT_RGBA_8888==1&&WINDOW_FORMAT_RGBX_8888==2&&WINDOW_FORMAT_RGB_565==4,"pixel formats");
_Static_assert(offsetof(ANativeWindow_Buffer,width)==0&&offsetof(ANativeWindow_Buffer,height)==4&&offsetof(ANativeWindow_Buffer,stride)==8&&offsetof(ANativeWindow_Buffer,format)==12,"buffer int fields");
_Static_assert(offsetof(ANativeWindow_Buffer,bits)==16,"buffer bits");
_Static_assert(offsetof(ANativeWindow_Buffer,reserved)==16+sizeof(void*),"buffer reserved");
_Static_assert(sizeof(ANativeWindow_Buffer)==40+sizeof(void*),"buffer size");
TYPE(ANativeWindow_acquire,void(*)(ANativeWindow*));
TYPE(ANativeWindow_release,void(*)(ANativeWindow*));
TYPE(ANativeWindow_getWidth,int32_t(*)(ANativeWindow*));
TYPE(ANativeWindow_toSurface,jobject(*)(JNIEnv*,ANativeWindow*));
#if __ANDROID_API__ >= 28
#include <android/data_space.h>
TYPE(ANativeWindow_setBuffersDataSpace,int32_t(*)(ANativeWindow*,int32_t));
TYPE(ANativeWindow_getBuffersDataSpace,int32_t(*)(ANativeWindow*));
_Static_assert(ADATASPACE_UNKNOWN==0 && ADATASPACE_SRGB==142671872
    && ADATASPACE_SRGB_LINEAR==138477568 && ADATASPACE_DISPLAY_P3==143261696
    && ADATASPACE_BT709==281083904 && ADATASPACE_BT2020_PQ==163971072,"window color values");
TYPE(ASurfaceTexture_fromSurfaceTexture,ASurfaceTexture*(*)(JNIEnv*,jobject));
TYPE(ASurfaceTexture_release,void(*)(ASurfaceTexture*));
TYPE(ASurfaceTexture_acquireANativeWindow,ANativeWindow*(*)(ASurfaceTexture*));
#endif
TYPE(ANativeWindow_getHeight,int32_t(*)(ANativeWindow*));
TYPE(ANativeWindow_getFormat,int32_t(*)(ANativeWindow*));
TYPE(ANativeWindow_setBuffersGeometry,int32_t(*)(ANativeWindow*,int32_t,int32_t,int32_t));
TYPE(ANativeWindow_setBuffersTransform,int32_t(*)(ANativeWindow*,int32_t));
_Static_assert(ANATIVEWINDOW_TRANSFORM_IDENTITY==0 && ANATIVEWINDOW_TRANSFORM_ROTATE_90==4 &&
    ANATIVEWINDOW_TRANSFORM_ROTATE_180==3 && ANATIVEWINDOW_TRANSFORM_ROTATE_270==7,"window rotation flags");
_Static_assert(sizeof(ARect)==16&&offsetof(ARect,left)==0&&offsetof(ARect,top)==4&&offsetof(ARect,right)==8&&offsetof(ARect,bottom)==12,"window damage layout");
TYPE(ANativeWindow_lock,int32_t(*)(ANativeWindow*,ANativeWindow_Buffer*,ARect*));
TYPE(ANativeWindow_unlockAndPost,int32_t(*)(ANativeWindow*));
#if __ANDROID_API__ >= 30
TYPE(ANativeWindow_tryAllocateBuffers,void(*)(ANativeWindow*));
#endif
#if __ANDROID_API__ >= 31
_Static_assert(ANATIVEWINDOW_FRAME_RATE_COMPATIBILITY_DEFAULT==0&&ANATIVEWINDOW_FRAME_RATE_COMPATIBILITY_FIXED_SOURCE==1,"frame rate compatibility");
_Static_assert(ANATIVEWINDOW_CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS==0&&ANATIVEWINDOW_CHANGE_FRAME_RATE_ALWAYS==1,"frame rate strategy");
#include <android/imagedecoder.h>
#include <android/bitmap.h>
#include <android/data_space.h>
_Static_assert(ANDROID_BITMAP_FORMAT_RGBA_8888==1 && ANDROID_BITMAP_FORMAT_RGBA_F16==9 && ANDROID_BITMAP_FORMAT_RGBA_1010102==10,"bitmap RGBA formats");
_Static_assert(sizeof(AndroidBitmapInfo)==20&&offsetof(AndroidBitmapInfo,flags)==16,"bitmap ABI");
_Static_assert(ANDROID_BITMAP_FLAGS_ALPHA_PREMUL==0&&ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE==1
    &&ANDROID_BITMAP_COMPRESS_FORMAT_PNG==1&&ANDROID_BITMAP_COMPRESS_FORMAT_JPEG==0
    &&ANDROID_BITMAP_COMPRESS_FORMAT_WEBP_LOSSY==3&&ANDROID_BITMAP_COMPRESS_FORMAT_WEBP_LOSSLESS==4
    &&ADATASPACE_SRGB==142671872&&ADATASPACE_DISPLAY_P3==143261696
    &&ADATASPACE_SCRGB_LINEAR==406913024&&ADATASPACE_SRGB_LINEAR==138477568,"Bitmap RGBA and decode data-space constants");
TYPE(AndroidBitmap_compress,int(*)(const AndroidBitmapInfo*,int32_t,const void*,int32_t,int32_t,void*,AndroidBitmap_CompressWriteFunc));
_Static_assert(__builtin_types_compatible_p(AndroidBitmap_CompressWriteFunc,bool(*)(void*,const void*,size_t)),"Bitmap write callback ABI");
TYPE(AImageDecoder_createFromBuffer,int(*)(const void*,size_t,AImageDecoder**));
TYPE(AImageDecoder_createFromAAsset,int(*)(struct AAsset*,AImageDecoder**));
TYPE(AImageDecoder_createFromFd,int(*)(int,AImageDecoder**));
TYPE(AImageDecoder_delete,void(*)(AImageDecoder*));
TYPE(AImageDecoder_getHeaderInfo,const AImageDecoderHeaderInfo*(*)(const AImageDecoder*));
TYPE(AImageDecoderHeaderInfo_getWidth,int32_t(*)(const AImageDecoderHeaderInfo*));
TYPE(AImageDecoderHeaderInfo_getHeight,int32_t(*)(const AImageDecoderHeaderInfo*));
TYPE(AImageDecoderHeaderInfo_getMimeType,const char*(*)(const AImageDecoderHeaderInfo*));
TYPE(AImageDecoderHeaderInfo_getAlphaFlags,int(*)(const AImageDecoderHeaderInfo*));
TYPE(AImageDecoderHeaderInfo_getAndroidBitmapFormat,int32_t(*)(const AImageDecoderHeaderInfo*));
TYPE(AImageDecoderHeaderInfo_getDataSpace,int32_t(*)(const AImageDecoderHeaderInfo*));
_Static_assert(ANDROID_BITMAP_FLAGS_ALPHA_PREMUL==0 && ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE==1,"header alpha flags");

TYPE(AImageDecoder_setAndroidBitmapFormat,int(*)(AImageDecoder*,int32_t));
TYPE(AImageDecoder_setUnpremultipliedRequired,int(*)(AImageDecoder*,bool));
TYPE(AImageDecoder_setDataSpace,int(*)(AImageDecoder*,int32_t));
TYPE(AImageDecoder_computeSampledSize,int(*)(const AImageDecoder*,int,int32_t*,int32_t*));
TYPE(AImageDecoder_setTargetSize,int(*)(AImageDecoder*,int32_t,int32_t));
_Static_assert(sizeof(ARect)==16&&_Alignof(ARect)==4&&offsetof(ARect,bottom)==12,"image crop ARect ABI");
TYPE(AImageDecoder_setCrop,int(*)(AImageDecoder*,ARect));
_Static_assert(ANDROID_IMAGE_DECODER_INVALID_CONVERSION==-3,"native decode conversion refusal");
TYPE(AImageDecoder_getMinimumStride,size_t(*)(AImageDecoder*));
TYPE(AImageDecoder_decodeImage,int(*)(AImageDecoder*,void*,size_t,size_t));
_Static_assert(ANDROID_IMAGE_DECODER_FINISHED==-10&&ANDROID_IMAGE_DECODER_INFINITE==INT32_MAX,"image animation statuses");
TYPE(AImageDecoder_isAnimated,bool(*)(AImageDecoder*));
TYPE(AImageDecoder_getRepeatCount,int32_t(*)(AImageDecoder*));
TYPE(AImageDecoder_advanceFrame,int(*)(AImageDecoder*));
TYPE(AImageDecoder_rewind,int(*)(AImageDecoder*));
TYPE(AImageDecoderFrameInfo_create,AImageDecoderFrameInfo*(*)(void));
TYPE(AImageDecoderFrameInfo_delete,void(*)(AImageDecoderFrameInfo*));
TYPE(AImageDecoder_getFrameInfo,int(*)(AImageDecoder*,AImageDecoderFrameInfo*));
TYPE(AImageDecoderFrameInfo_getDuration,int64_t(*)(const AImageDecoderFrameInfo*));
TYPE(ANativeWindow_setFrameRate,int32_t(*)(ANativeWindow*,float,int8_t));
TYPE(ANativeWindow_setFrameRateWithChangeStrategy,int32_t(*)(ANativeWindow*,float,int8_t,int8_t));
#endif
#if __ANDROID_API__ >= 34
TYPE(ANativeWindow_getBuffersDefaultDataSpace,int32_t(*)(ANativeWindow*));
#endif
TYPE(ANativeWindow_fromSurface,ANativeWindow*(*)(JNIEnv*,jobject));
_Static_assert(AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN==3UL&&AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN==(3UL<<4)&&AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE==(1UL<<8)&&AHARDWAREBUFFER_USAGE_GPU_COLOR_OUTPUT==(1UL<<9),"hardware usage bits");
_Static_assert(sizeof(AHardwareBuffer_Desc)==40&&offsetof(AHardwareBuffer_Desc,usage)==16&&offsetof(AHardwareBuffer_Desc,stride)==24&&offsetof(AHardwareBuffer_Desc,rfu1)==32,"hardware description layout");
TYPE(AHardwareBuffer_allocate,int(*)(const AHardwareBuffer_Desc*,AHardwareBuffer**));
TYPE(AHardwareBuffer_sendHandleToUnixSocket,int(*)(const AHardwareBuffer*,int));
TYPE(AHardwareBuffer_recvHandleFromUnixSocket,int(*)(int,AHardwareBuffer**));
TYPE(AHardwareBuffer_acquire,void(*)(AHardwareBuffer*));
TYPE(AHardwareBuffer_release,void(*)(AHardwareBuffer*));
TYPE(AHardwareBuffer_fromHardwareBuffer,AHardwareBuffer*(*)(JNIEnv*,jobject));
TYPE(AHardwareBuffer_toHardwareBuffer,jobject(*)(JNIEnv*,AHardwareBuffer*));
TYPE(AHardwareBuffer_describe,void(*)(const AHardwareBuffer*,AHardwareBuffer_Desc*));
#if __ANDROID_API__ >= 31
TYPE(AHardwareBuffer_getId,int(*)(const AHardwareBuffer*,uint64_t*));
#endif
TYPE(AHardwareBuffer_lock,int(*)(AHardwareBuffer*,uint64_t,int32_t,const ARect*,void**));
TYPE(AHardwareBuffer_unlock,int(*)(AHardwareBuffer*,int32_t*));
#if __ANDROID_API__ >= 29
TYPE(AHardwareBuffer_isSupported,int(*)(const AHardwareBuffer_Desc*));
TYPE(AHardwareBuffer_lockPlanes,int(*)(AHardwareBuffer*,uint64_t,int32_t,const ARect*,AHardwareBuffer_Planes*));
_Static_assert(offsetof(AHardwareBuffer_Plane,pixelStride)==sizeof(void*)&&offsetof(AHardwareBuffer_Plane,rowStride)==sizeof(void*)+4&&sizeof(AHardwareBuffer_Plane)==sizeof(void*)+8,"native image plane ABI");
_Static_assert(offsetof(AHardwareBuffer_Planes,planes)==sizeof(void*)&&sizeof(AHardwareBuffer_Planes)==sizeof(void*)+4*(sizeof(void*)+8),"native image plane array ABI");
_Static_assert(AHARDWAREBUFFER_FORMAT_YCbCr_P010==0x36&&AHARDWAREBUFFER_FORMAT_R10G10B10A2_UNORM==0x2b&&AHARDWAREBUFFER_FORMAT_R16G16B16A16_FLOAT==0x16,"hardware P010 format");

TYPE(AHardwareBuffer_lockAndGetInfo,int(*)(AHardwareBuffer*,uint64_t,int32_t,const ARect*,void**,int32_t*,int32_t*));
#endif
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 rate_triple=${triple%26}31
 "$bin/$rate_triple-clang" -x c -std=c11 -fsyntax-only "$src"
 "$bin/${triple%26}34-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'ANativeWindow/AHardwareBuffer ABI matched: %s (including API 31 rate hints)\n' "$triple"
done
