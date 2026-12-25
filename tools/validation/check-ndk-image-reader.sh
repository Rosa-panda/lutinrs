#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <media/NdkImageReader.h>
#include <android/hardware_buffer.h>
#include <android/native_window.h>
#include <android/data_space.h>
#if __ANDROID_API__ >= 31
#include <stdbool.h>
#include <android/imagedecoder.h>
#endif
#include <stddef.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(AIMAGE_FORMAT_RGBA_8888==1 && AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN==3 && AMEDIA_IMGREADER_NO_BUFFER_AVAILABLE==-30001,"image queue constants");
_Static_assert(sizeof(AImageCropRect)==16 && offsetof(AImageCropRect,left)==0 && offsetof(AImageCropRect,top)==4 && offsetof(AImageCropRect,right)==8 && offsetof(AImageCropRect,bottom)==12,"image crop layout");
TYPE(AImageReader_newWithUsage,media_status_t(*)(int32_t,int32_t,int32_t,uint64_t,int32_t,AImageReader**));
TYPE(AImageReader_delete,void(*)(AImageReader*));
TYPE(AImageReader_setImageListener,media_status_t(*)(AImageReader*,AImageReader_ImageListener*));
_Static_assert(__builtin_types_compatible_p(AImageReader_ImageCallback,void(*)(void*,AImageReader*)),"image listener callback");
_Static_assert(sizeof(AImageReader_ImageListener)==2*sizeof(void*) && offsetof(AImageReader_ImageListener,context)==0 && offsetof(AImageReader_ImageListener,onImageAvailable)==sizeof(void*),"image listener layout");
TYPE(AImageReader_setBufferRemovedListener,media_status_t(*)(AImageReader*,AImageReader_BufferRemovedListener*));
_Static_assert(__builtin_types_compatible_p(AImageReader_BufferRemovedCallback,void(*)(void*,AImageReader*,AHardwareBuffer*)),"buffer-removal listener callback");
_Static_assert(sizeof(AImageReader_BufferRemovedListener)==2*sizeof(void*) && offsetof(AImageReader_BufferRemovedListener,context)==0 && offsetof(AImageReader_BufferRemovedListener,onBufferRemoved)==sizeof(void*),"buffer-removal listener layout");
TYPE(AImageReader_getWindow,media_status_t(*)(AImageReader*,ANativeWindow**));
TYPE(AImageReader_acquireNextImage,media_status_t(*)(AImageReader*,AImage**));
TYPE(AImageReader_acquireNextImageAsync,media_status_t(*)(AImageReader*,AImage**,int*));
TYPE(dup3,int(*)(int,int,int));
TYPE(__errno,int*(*)(void));
_Static_assert(O_CLOEXEC==0x80000 && EINTR==4 && EBADF==9 && ENOMEM==12 && ENFILE==23 && EMFILE==24,"acquire fence descriptor ABI");
TYPE(AImageReader_acquireLatestImage,media_status_t(*)(AImageReader*,AImage**));
TYPE(AImage_delete,void(*)(AImage*));
TYPE(AImage_deleteAsync,void(*)(AImage*,int));
TYPE(AImage_getHardwareBuffer,media_status_t(*)(const AImage*,AHardwareBuffer**));
TYPE(AImage_getWidth,media_status_t(*)(const AImage*,int32_t*));
TYPE(AImage_getHeight,media_status_t(*)(const AImage*,int32_t*));
TYPE(AImage_getFormat,media_status_t(*)(const AImage*,int32_t*));
TYPE(AImage_getNumberOfPlanes,media_status_t(*)(const AImage*,int32_t*));
_Static_assert(AIMAGE_FORMAT_YUV_420_888==0x23,"YUV420 format");
TYPE(AImage_getCropRect,media_status_t(*)(const AImage*,AImageCropRect*));
TYPE(AImage_getTimestamp,media_status_t(*)(const AImage*,int64_t*));
#if __ANDROID_API__ >= 31
_Static_assert(sizeof(ARect)==16 && _Alignof(ARect)==4 && offsetof(ARect,bottom)==12,"animation ARect ABI");
TYPE(AImageDecoderFrameInfo_getFrameRect,ARect(*)(const AImageDecoderFrameInfo*));
TYPE(AImageDecoderFrameInfo_hasAlphaWithinBounds,bool(*)(const AImageDecoderFrameInfo*));
TYPE(AImageDecoderFrameInfo_getBlendOp,int32_t(*)(const AImageDecoderFrameInfo*));
TYPE(AImageDecoderFrameInfo_getDisposeOp,int32_t(*)(const AImageDecoderFrameInfo*));
_Static_assert(ANDROID_IMAGE_DECODER_DISPOSE_OP_NONE==1 && ANDROID_IMAGE_DECODER_DISPOSE_OP_BACKGROUND==2 &&
    ANDROID_IMAGE_DECODER_DISPOSE_OP_PREVIOUS==3 && ANDROID_IMAGE_DECODER_BLEND_OP_SRC==1 &&
    ANDROID_IMAGE_DECODER_BLEND_OP_SRC_OVER==2,"animation policy ABI");
#endif
#if __ANDROID_API__ >= 34
TYPE(AImageReader_newWithDataSpace,media_status_t(*)(int32_t,int32_t,uint64_t,int32_t,uint32_t,int32_t,AImageReader**));
TYPE(ANativeWindow_setBuffersDataSpace,int32_t(*)(ANativeWindow*,int32_t));
TYPE(ANativeWindow_getBuffersDataSpace,int32_t(*)(ANativeWindow*));
TYPE(ANativeWindow_getBuffersDefaultDataSpace,int32_t(*)(ANativeWindow*));
TYPE(AImage_getDataSpace,media_status_t(*)(const AImage*,int32_t*));
_Static_assert(STANDARD_MASK==(63 << 16) && TRANSFER_MASK==(31 << 22) && RANGE_MASK==(7 << 27),"native dataspace field masks");
_Static_assert(ADATASPACE_JFIF==146931712 && ADATASPACE_BT2020_ITU_HLG==302383104 &&
    ADATASPACE_BT2020_ITU_PQ==298188800,"native YUV dataspace codes");
_Static_assert(ADATASPACE_UNKNOWN==0 && ADATASPACE_SRGB==142671872 &&
    ADATASPACE_SRGB_LINEAR==138477568 && ADATASPACE_DISPLAY_P3==143261696,"RGBA dataspace constants");
#endif
TYPE(AImage_getPlaneData,media_status_t(*)(const AImage*,int,uint8_t**,int*));
TYPE(AImage_getPlaneRowStride,media_status_t(*)(const AImage*,int,int32_t*));
TYPE(AImage_getPlanePixelStride,media_status_t(*)(const AImage*,int,int32_t*));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 "$bin/${triple%26}34-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'AImageReader ABI matched: %s (API 26 and 34)\n' "$triple"
done
