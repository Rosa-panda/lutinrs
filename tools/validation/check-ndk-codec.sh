#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <media/NdkMediaCodec.h>
#include <media/NdkMediaFormat.h>
#include <stddef.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " signature")
_Static_assert(offsetof(AMediaCodecBufferInfo,offset)==0 && offsetof(AMediaCodecBufferInfo,size)==4 && offsetof(AMediaCodecBufferInfo,presentationTimeUs)==8 && offsetof(AMediaCodecBufferInfo,flags)==16,"AMediaCodecBufferInfo offsets");
_Static_assert(AMEDIACODEC_CONFIGURE_FLAG_ENCODE==1 && AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG==2 && AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM==4 && AMEDIACODEC_INFO_TRY_AGAIN_LATER==-1 && AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED==-2 && AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED==-3,"codec constants");
TYPE(AMediaFormat_new,AMediaFormat*(*)(void));
TYPE(AMediaFormat_delete,media_status_t(*)(AMediaFormat*));
TYPE(AMediaFormat_setInt32,void(*)(AMediaFormat*,const char*,int32_t));
TYPE(AMediaFormat_setString,void(*)(AMediaFormat*,const char*,const char*));
TYPE(AMediaFormat_setBuffer,void(*)(AMediaFormat*,const char*,const void*,size_t));
TYPE(AMediaFormat_getInt32,bool(*)(AMediaFormat*,const char*,int32_t*));
TYPE(AMediaFormat_getBuffer,bool(*)(AMediaFormat*,const char*,void**,size_t*));
TYPE(AMediaCodec_createEncoderByType,AMediaCodec*(*)(const char*));
TYPE(AMediaCodec_createDecoderByType,AMediaCodec*(*)(const char*));
TYPE(AMediaCodec_delete,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_configure,media_status_t(*)(AMediaCodec*,const AMediaFormat*,ANativeWindow*,AMediaCrypto*,uint32_t));
TYPE(AMediaCodec_start,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_stop,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_dequeueInputBuffer,ssize_t(*)(AMediaCodec*,int64_t));
TYPE(AMediaCodec_getInputBuffer,uint8_t*(*)(AMediaCodec*,size_t,size_t*));
_Static_assert(sizeof(off_t)==sizeof(long),"default NDK offset ABI");
TYPE(AMediaCodec_queueInputBuffer,media_status_t(*)(AMediaCodec*,size_t,off_t,size_t,uint64_t,uint32_t));
TYPE(AMediaCodec_dequeueOutputBuffer,ssize_t(*)(AMediaCodec*,AMediaCodecBufferInfo*,int64_t));
TYPE(AMediaCodec_getOutputBuffer,uint8_t*(*)(AMediaCodec*,size_t,size_t*));
TYPE(AMediaCodec_getOutputFormat,AMediaFormat*(*)(AMediaCodec*));
TYPE(AMediaCodec_releaseOutputBuffer,media_status_t(*)(AMediaCodec*,size_t,bool));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'AMediaCodec ABI matched: %s\n' "$triple"
done
