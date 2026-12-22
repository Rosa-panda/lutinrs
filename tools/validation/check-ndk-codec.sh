#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <media/NdkMediaCodec.h>
#include <media/NdkMediaFormat.h>
#include <media/NdkMediaExtractor.h>
#include <media/NdkMediaDataSource.h>
#include <media/NdkMediaMuxer.h>
#include <stddef.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " signature")
_Static_assert(offsetof(AMediaCodecBufferInfo,offset)==0 && offsetof(AMediaCodecBufferInfo,size)==4 && offsetof(AMediaCodecBufferInfo,presentationTimeUs)==8 && offsetof(AMediaCodecBufferInfo,flags)==16,"AMediaCodecBufferInfo offsets");
_Static_assert(AMEDIACODEC_CONFIGURE_FLAG_ENCODE==1 && AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG==2 && AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM==4 && AMEDIACODEC_INFO_TRY_AGAIN_LATER==-1 && AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED==-2 && AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED==-3,"codec constants");
TYPE(AMediaFormat_new,AMediaFormat*(*)(void));
TYPE(AMediaFormat_delete,media_status_t(*)(AMediaFormat*));
TYPE(AMediaFormat_setInt32,void(*)(AMediaFormat*,const char*,int32_t));
TYPE(AMediaFormat_setString,void(*)(AMediaFormat*,const char*,const char*));
TYPE(AMediaFormat_setBuffer,void(*)(AMediaFormat*,const char*,const void*,size_t));
TYPE(AMediaFormat_getString,bool(*)(AMediaFormat*,const char*,const char**));
TYPE(AMediaFormat_getInt32,bool(*)(AMediaFormat*,const char*,int32_t*));
TYPE(AMediaFormat_getBuffer,bool(*)(AMediaFormat*,const char*,void**,size_t*));
TYPE(AMediaCodec_createEncoderByType,AMediaCodec*(*)(const char*));
TYPE(AMediaCodec_createDecoderByType,AMediaCodec*(*)(const char*));
TYPE(AMediaCodec_delete,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_configure,media_status_t(*)(AMediaCodec*,const AMediaFormat*,ANativeWindow*,AMediaCrypto*,uint32_t));
TYPE(AMediaCodec_start,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_setOutputSurface,media_status_t(*)(AMediaCodec*,ANativeWindow*));
TYPE(AMediaCodec_setParameters,media_status_t(*)(AMediaCodec*,const AMediaFormat*));
TYPE(AMediaCodec_createInputSurface,media_status_t(*)(AMediaCodec*,ANativeWindow**));
TYPE(AMediaCodec_signalEndOfInputStream,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_stop,media_status_t(*)(AMediaCodec*));
TYPE(AMediaCodec_dequeueInputBuffer,ssize_t(*)(AMediaCodec*,int64_t));
TYPE(AMediaCodec_getInputBuffer,uint8_t*(*)(AMediaCodec*,size_t,size_t*));
_Static_assert(sizeof(off_t)==sizeof(long),"default NDK offset ABI");
TYPE(AMediaCodec_queueInputBuffer,media_status_t(*)(AMediaCodec*,size_t,off_t,size_t,uint64_t,uint32_t));
TYPE(AMediaCodec_dequeueOutputBuffer,ssize_t(*)(AMediaCodec*,AMediaCodecBufferInfo*,int64_t));
TYPE(AMediaCodec_getOutputBuffer,uint8_t*(*)(AMediaCodec*,size_t,size_t*));
TYPE(AMediaCodec_getOutputFormat,AMediaFormat*(*)(AMediaCodec*));
TYPE(AMediaCodec_releaseOutputBuffer,media_status_t(*)(AMediaCodec*,size_t,bool));
TYPE(AMediaCodec_releaseOutputBufferAtTime,media_status_t(*)(AMediaCodec*,size_t,int64_t));
TYPE(AMediaCodec_flush,media_status_t(*)(AMediaCodec*));
TYPE(AMediaExtractor_seekTo,media_status_t(*)(AMediaExtractor*,int64_t,SeekMode));
_Static_assert(AMEDIAEXTRACTOR_SEEK_PREVIOUS_SYNC==0 && AMEDIAEXTRACTOR_SEEK_NEXT_SYNC==1 && AMEDIAEXTRACTOR_SEEK_CLOSEST_SYNC==2,"extractor seek modes");
_Static_assert(AMEDIAMUXER_OUTPUT_FORMAT_MPEG_4==0 && AMEDIAEXTRACTOR_SAMPLE_FLAG_SYNC==1 && AMEDIAEXTRACTOR_SAMPLE_FLAG_ENCRYPTED==2,"media container constants");
_Static_assert(sizeof(off64_t)==8 && sizeof(OutputFormat)==4,"container offset and enum ABI");
TYPE(AMediaMuxer_new,AMediaMuxer*(*)(int,OutputFormat));
TYPE(AMediaMuxer_delete,media_status_t(*)(AMediaMuxer*));
TYPE(AMediaMuxer_addTrack,ssize_t(*)(AMediaMuxer*,const AMediaFormat*));
TYPE(AMediaMuxer_start,media_status_t(*)(AMediaMuxer*));
TYPE(AMediaMuxer_stop,media_status_t(*)(AMediaMuxer*));
TYPE(AMediaMuxer_writeSampleData,media_status_t(*)(AMediaMuxer*,size_t,const uint8_t*,const AMediaCodecBufferInfo*));
TYPE(AMediaExtractor_new,AMediaExtractor*(*)(void));
TYPE(AMediaExtractor_delete,media_status_t(*)(AMediaExtractor*));
TYPE(AMediaExtractor_setDataSourceFd,media_status_t(*)(AMediaExtractor*,int,off64_t,off64_t));
TYPE(AMediaExtractor_getTrackCount,size_t(*)(AMediaExtractor*));
TYPE(AMediaExtractor_getTrackFormat,AMediaFormat*(*)(AMediaExtractor*,size_t));
TYPE(AMediaExtractor_selectTrack,media_status_t(*)(AMediaExtractor*,size_t));
TYPE(AMediaExtractor_getSampleTrackIndex,int(*)(AMediaExtractor*));
TYPE(AMediaExtractor_getSampleTime,int64_t(*)(AMediaExtractor*));
TYPE(AMediaExtractor_getSampleFlags,uint32_t(*)(AMediaExtractor*));
TYPE(AMediaExtractor_readSampleData,ssize_t(*)(AMediaExtractor*,uint8_t*,size_t));
TYPE(AMediaExtractor_advance,bool(*)(AMediaExtractor*));
#if __ANDROID_API__ >= 33
_Static_assert(__builtin_types_compatible_p(AMediaCodecOnFrameRendered,
 void(*)(AMediaCodec*,void*,int64_t,int64_t)), "codec render notification ABI");
TYPE(AMediaCodec_setOnFrameRenderedCallback,
 media_status_t(*)(AMediaCodec*,AMediaCodecOnFrameRendered,void*));
#endif
#if __ANDROID_API__ >= 28
TYPE(AMediaCodec_getInputFormat,AMediaFormat*(*)(AMediaCodec*));
TYPE(AMediaCodec_getBufferFormat,AMediaFormat*(*)(AMediaCodec*,size_t));
TYPE(AMediaCodec_getName,media_status_t(*)(AMediaCodec*,char**));
TYPE(AMediaCodec_releaseName,void(*)(AMediaCodec*,char*));
_Static_assert(__builtin_types_compatible_p(AMediaDataSourceReadAt,
 ssize_t(*)(void*,off64_t,void*,size_t)), "custom media read callback ABI");
_Static_assert(__builtin_types_compatible_p(AMediaDataSourceGetSize,
 ssize_t(*)(void*)), "custom media size callback ABI");
_Static_assert(__builtin_types_compatible_p(AMediaDataSourceClose,
 void(*)(void*)), "custom media close callback ABI");
TYPE(AMediaDataSource_new,AMediaDataSource*(*)(void));
TYPE(AMediaDataSource_delete,void(*)(AMediaDataSource*));
TYPE(AMediaDataSource_setUserdata,void(*)(AMediaDataSource*,void*));
TYPE(AMediaDataSource_setReadAt,void(*)(AMediaDataSource*,AMediaDataSourceReadAt));
TYPE(AMediaDataSource_setGetSize,void(*)(AMediaDataSource*,AMediaDataSourceGetSize));
TYPE(AMediaDataSource_setClose,void(*)(AMediaDataSource*,AMediaDataSourceClose));
TYPE(AMediaExtractor_setDataSourceCustom,media_status_t(*)(AMediaExtractor*,AMediaDataSource*));
TYPE(AMediaExtractor_getSampleSize,ssize_t(*)(AMediaExtractor*));
#endif

#if __ANDROID_API__ >= 29
_Static_assert(__builtin_types_compatible_p(AMediaDataSourceGetAvailableSize,
 ssize_t(*)(void*,off64_t)), "custom media available callback ABI");
TYPE(AMediaDataSource_setGetAvailableSize,void(*)(AMediaDataSource*,AMediaDataSourceGetAvailableSize));
#endif

C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26 aarch64-linux-android28 armv7a-linux-androideabi28 i686-linux-android28 x86_64-linux-android28 aarch64-linux-android33 armv7a-linux-androideabi33 i686-linux-android33 x86_64-linux-android33; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'AMediaCodec ABI matched: %s\n' "$triple"
done
