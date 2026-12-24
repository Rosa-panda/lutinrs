#!/usr/bin/env sh
# Compile-only NDK contract comparison, not a linked runtime shim.
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to a Linux-hosted Android NDK}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <aaudio/AAudio.h>
#include <dlfcn.h>
#include <stdint.h>
#include <time.h>
#define TYPE(fn, signature) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn), signature), #fn " prototype")
_Static_assert(AAUDIO_DIRECTION_OUTPUT == 0 && AAUDIO_FORMAT_PCM_I16 == 1 && AAUDIO_FORMAT_PCM_FLOAT == 2, "format/direction");
_Static_assert(AAUDIO_SHARING_MODE_EXCLUSIVE == 0 && AAUDIO_SHARING_MODE_SHARED == 1 && AAUDIO_PERFORMANCE_MODE_LOW_LATENCY == 12, "mix/performance");
_Static_assert(AAUDIO_USAGE_VOICE_COMMUNICATION == 2 && AAUDIO_CONTENT_TYPE_SPEECH == 1, "voice usage");
_Static_assert(AAUDIO_CALLBACK_RESULT_CONTINUE == 0 && AAUDIO_CALLBACK_RESULT_STOP == 1, "callback result");
_Static_assert(AAUDIO_ERROR_DISCONNECTED == -899 && AAUDIO_ERROR_INVALID_STATE == -895 && AAUDIO_ERROR_TIMEOUT == -885, "timestamp/disconnect/timeout status");
_Static_assert(CLOCK_MONOTONIC == 1, "native audio clock domain");
_Static_assert(AAUDIO_STREAM_STATE_UNINITIALIZED == 0 && AAUDIO_STREAM_STATE_OPEN == 2 && AAUDIO_STREAM_STATE_STARTING == 3 && AAUDIO_STREAM_STATE_STARTED == 4 && AAUDIO_STREAM_STATE_PAUSING == 5 && AAUDIO_STREAM_STATE_PAUSED == 6 && AAUDIO_STREAM_STATE_FLUSHING == 7 && AAUDIO_STREAM_STATE_FLUSHED == 8 && AAUDIO_STREAM_STATE_STOPPING == 9 && AAUDIO_STREAM_STATE_STOPPED == 10 && AAUDIO_STREAM_STATE_CLOSING == 11 && AAUDIO_STREAM_STATE_CLOSED == 12 && AAUDIO_STREAM_STATE_DISCONNECTED == 13, "state values");
#if defined(__LP64__)
_Static_assert(RTLD_NOW == 2, "LP64 dlopen flag");
#else
_Static_assert(RTLD_NOW == 0, "LP32 dlopen flag");
#endif
TYPE(AAudio_createStreamBuilder, int32_t (*)(AAudioStreamBuilder**));
TYPE(AAudioStreamBuilder_delete, int32_t (*)(AAudioStreamBuilder*));
TYPE(AAudioStreamBuilder_openStream, int32_t (*)(AAudioStreamBuilder*, AAudioStream**));
#define SET(fn) TYPE(fn, void (*)(AAudioStreamBuilder*, int32_t))
SET(AAudioStreamBuilder_setDirection);
SET(AAudioStreamBuilder_setDeviceId);
SET(AAudioStreamBuilder_setFormat);
SET(AAudioStreamBuilder_setChannelCount);
SET(AAudioStreamBuilder_setBufferCapacityInFrames);
SET(AAudioStreamBuilder_setFramesPerDataCallback);
SET(AAudioStreamBuilder_setSampleRate);
SET(AAudioStreamBuilder_setSharingMode);
SET(AAudioStreamBuilder_setPerformanceMode);
SET(AAudioStreamBuilder_setSharingMode);
SET(AAudioStreamBuilder_setUsage);
TYPE(AAudioStream_getUsage, aaudio_usage_t (*)(AAudioStream*));
_Static_assert(AAUDIO_UNSPECIFIED==0 && AAUDIO_USAGE_MEDIA==1 && AAUDIO_USAGE_VOICE_COMMUNICATION==2, "AAudio usage values");
SET(AAudioStreamBuilder_setContentType);
TYPE(AAudioStream_getContentType, aaudio_content_type_t (*)(AAudioStream*));
_Static_assert(AAUDIO_CONTENT_TYPE_SPEECH==1 && AAUDIO_CONTENT_TYPE_MUSIC==2 &&
               AAUDIO_CONTENT_TYPE_MOVIE==3 && AAUDIO_CONTENT_TYPE_SONIFICATION==4, "AAudio content type values");
SET(AAudioStreamBuilder_setSessionId);
TYPE(AAudioStream_getSessionId,int32_t (*)(AAudioStream*));
_Static_assert(AAUDIO_SESSION_ID_NONE == -1 && AAUDIO_SESSION_ID_ALLOCATE == 0, "audio effects allocation constants");
TYPE(AAudioStreamBuilder_setDataCallback, void (*)(AAudioStreamBuilder*, AAudioStream_dataCallback, void*));
TYPE(AAudioStreamBuilder_setErrorCallback, void (*)(AAudioStreamBuilder*, AAudioStream_errorCallback, void*));
_Static_assert(__builtin_types_compatible_p(AAudioStream_dataCallback, int32_t (*)(AAudioStream*, void*, void*, int32_t)), "data callback");
_Static_assert(__builtin_types_compatible_p(AAudioStream_errorCallback, void (*)(AAudioStream*, void*, int32_t)), "error callback");
#define CTRL(fn) TYPE(fn, int32_t (*)(AAudioStream*))
CTRL(AAudioStream_close);
#if __ANDROID_API__ >= 30
CTRL(AAudioStream_release);
#endif
CTRL(AAudioStream_requestStart);
CTRL(AAudioStream_requestPause);
CTRL(AAudioStream_requestFlush);
CTRL(AAudioStream_requestStop);
CTRL(AAudioStream_getState);
CTRL(AAudioStream_getFormat);
CTRL(AAudioStream_getChannelCount);
CTRL(AAudioStream_getSampleRate);
#if __ANDROID_API__ >= 34
CTRL(AAudioStream_getHardwareSampleRate);
CTRL(AAudioStream_getHardwareChannelCount);
CTRL(AAudioStream_getHardwareFormat);
_Static_assert(AAUDIO_FORMAT_INVALID == -1 && AAUDIO_FORMAT_UNSPECIFIED == 0 && AAUDIO_FORMAT_PCM_I24_PACKED == 3 && AAUDIO_FORMAT_PCM_I32 == 4 && AAUDIO_FORMAT_IEC61937 == 5, "hardware format codes");
#endif
CTRL(AAudioStream_getDirection);
CTRL(AAudioStream_getDeviceId);
CTRL(AAudioStream_getSharingMode);
CTRL(AAudioStream_getPerformanceMode);
CTRL(AAudioStream_getSharingMode);
CTRL(AAudioStream_getFramesPerBurst);
CTRL(AAudioStream_getBufferCapacityInFrames);
CTRL(AAudioStream_getFramesPerDataCallback);
CTRL(AAudioStream_getBufferSizeInFrames);
CTRL(AAudioStream_getXRunCount);
TYPE(AAudioStream_setBufferSizeInFrames, int32_t (*)(AAudioStream*, int32_t));
TYPE(AAudioStream_waitForStateChange, int32_t (*)(AAudioStream*, int32_t, int32_t*, int64_t));
#if __ANDROID_API__ >= 29
TYPE(AAudioStreamBuilder_setAllowedCapturePolicy, void (*)(AAudioStreamBuilder*,int32_t));
TYPE(AAudioStream_getAllowedCapturePolicy, int32_t (*)(AAudioStream*));
_Static_assert(AAUDIO_ALLOW_CAPTURE_BY_SYSTEM == 2 && AAUDIO_ALLOW_CAPTURE_BY_NONE == 3,
    "AAudio playback capture restriction values");
#endif
#if __ANDROID_API__ >= 32
TYPE(AAudioStreamBuilder_setChannelMask, void (*)(AAudioStreamBuilder*,uint32_t));
TYPE(AAudioStream_getChannelMask, uint32_t (*)(AAudioStream*));
_Static_assert(AAUDIO_CHANNEL_MONO == 0x01 && AAUDIO_CHANNEL_STEREO == 0x03 && AAUDIO_CHANNEL_QUAD == 0x33 &&
    AAUDIO_CHANNEL_5POINT1 == 0x3f && AAUDIO_CHANNEL_5POINT1_SIDE == 0x60f && AAUDIO_CHANNEL_7POINT1 == 0x63f,
    "AAudio positional channel masks");
#endif
TYPE(AAudioStream_getFramesWritten, int64_t (*)(AAudioStream*));
TYPE(AAudioStream_getFramesRead, int64_t (*)(AAudioStream*));
_Static_assert(CLOCK_MONOTONIC==1 && CLOCK_BOOTTIME==7,"AAudio timestamp clock IDs");
TYPE(AAudioStream_getTimestamp, int32_t (*)(AAudioStream*, clockid_t, int64_t*, int64_t*));
C
for api in 28 30 34; do
    for triple in aarch64-linux-android armv7a-linux-androideabi i686-linux-android x86_64-linux-android; do
        "$bin/$triple$api-clang" -x c -std=c11 -Werror=unguarded-availability -fsyntax-only "$src"
        printf 'AAudio ABI matched: %s%s\n' "$triple" "$api"
    done
done
