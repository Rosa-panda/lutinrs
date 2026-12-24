#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include <GLES2/gl2ext.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
_Static_assert(sizeof(EGLBoolean)==4 && sizeof(EGLint)==4 && sizeof(EGLenum)==4,"EGL integer ABI");
_Static_assert(sizeof(EGLDisplay)==sizeof(void*) && sizeof(EGLContext)==sizeof(void*) && sizeof(EGLSurface)==sizeof(void*) && sizeof(EGLConfig)==sizeof(void*),"pointer ABI");
_Static_assert(EGL_NONE==0x3038 && EGL_SURFACE_TYPE==0x3033 && EGL_PBUFFER_BIT==1 && EGL_WINDOW_BIT==4 && EGL_RENDERABLE_TYPE==0x3040 && EGL_OPENGL_ES2_BIT==4 && EGL_OPENGL_ES_API==0x30a0 && EGL_CONTEXT_CLIENT_VERSION==0x3098 && EGL_WIDTH==0x3057 && EGL_HEIGHT==0x3056 && EGL_RED_SIZE==0x3024 && EGL_GREEN_SIZE==0x3023 && EGL_BLUE_SIZE==0x3022 && EGL_ALPHA_SIZE==0x3021 && EGL_NATIVE_VISUAL_ID==0x302e,"EGL constants");
TYPE(eglGetDisplay,EGLDisplay(*)(EGLNativeDisplayType));
TYPE(eglInitialize,EGLBoolean(*)(EGLDisplay,EGLint*,EGLint*));
TYPE(eglGetError,EGLint(*)(void));
TYPE(eglBindAPI,EGLBoolean(*)(EGLenum));
TYPE(eglQueryAPI,EGLenum(*)(void));
TYPE(eglChooseConfig,EGLBoolean(*)(EGLDisplay,const EGLint*,EGLConfig*,EGLint,EGLint*));
TYPE(eglGetConfigAttrib,EGLBoolean(*)(EGLDisplay,EGLConfig,EGLint,EGLint*));
TYPE(eglCreateContext,EGLContext(*)(EGLDisplay,EGLConfig,EGLContext,const EGLint*));
TYPE(eglDestroyContext,EGLBoolean(*)(EGLDisplay,EGLContext));
TYPE(eglCreatePbufferSurface,EGLSurface(*)(EGLDisplay,EGLConfig,const EGLint*));
TYPE(eglCreateWindowSurface,EGLSurface(*)(EGLDisplay,EGLConfig,EGLNativeWindowType,const EGLint*));
TYPE(eglDestroySurface,EGLBoolean(*)(EGLDisplay,EGLSurface));
TYPE(eglGetCurrentContext,EGLContext(*)(void));
TYPE(eglGetCurrentDisplay,EGLDisplay(*)(void));
TYPE(eglGetCurrentSurface,EGLSurface(*)(EGLint));
TYPE(eglSwapInterval,EGLBoolean(*)(EGLDisplay,EGLint));
_Static_assert(EGL_MIN_SWAP_INTERVAL==0x303b && EGL_MAX_SWAP_INTERVAL==0x303c
    && EGL_DRAW==0x3059,"window pacing ABI");
TYPE(eglMakeCurrent,EGLBoolean(*)(EGLDisplay,EGLSurface,EGLSurface,EGLContext));
TYPE(eglSwapBuffers,EGLBoolean(*)(EGLDisplay,EGLSurface));
_Static_assert(__builtin_types_compatible_p(PFNEGLSWAPBUFFERSWITHDAMAGEKHRPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint*,EGLint)),"KHR swap-with-damage ABI");
_Static_assert(__builtin_types_compatible_p(PFNEGLSWAPBUFFERSWITHDAMAGEEXTPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint*,EGLint)),"EXT swap-with-damage ABI");
_Static_assert(EGL_RECORDABLE_ANDROID==0x3142,"recordable EGL config");
_Static_assert(__builtin_types_compatible_p(PFNEGLPRESENTATIONTIMEANDROIDPROC,EGLBoolean(*)(EGLDisplay,EGLSurface,EGLnsecsANDROID)) && sizeof(EGLnsecsANDROID)==8,"presentation time ABI");
_Static_assert(__builtin_types_compatible_p(PFNEGLSETDAMAGEREGIONKHRPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint*,EGLint)),"KHR pre-render damage ABI");
_Static_assert(EGL_SWAP_BEHAVIOR==0x3093 && EGL_BUFFER_DESTROYED==0x3095,"partial update prerequisites");
_Static_assert(EGL_BUFFER_AGE_EXT==0x313D && EGL_BUFFER_AGE_KHR==0x313D,"age query ABI");
TYPE(eglQuerySurface,EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint,EGLint*));
TYPE(eglSurfaceAttrib,EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint,EGLint));
_Static_assert(EGL_COMPOSITE_DEADLINE_ANDROID==0x3431 && EGL_COMPOSITE_INTERVAL_ANDROID==0x3432
    && EGL_COMPOSITE_TO_PRESENT_LATENCY_ANDROID==0x3433,"compositor timing ABI values");
_Static_assert(__builtin_types_compatible_p(PFNEGLGETCOMPOSITORTIMINGSUPPORTEDANDROIDPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint)),"compositor timing support ABI");
_Static_assert(__builtin_types_compatible_p(PFNEGLGETCOMPOSITORTIMINGANDROIDPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint,const EGLint*,EGLnsecsANDROID*)),"compositor timing ABI");
_Static_assert(EGL_TIMESTAMPS_ANDROID==0x3430 && EGL_REQUESTED_PRESENT_TIME_ANDROID==0x3434
    && EGL_RENDERING_COMPLETE_TIME_ANDROID==0x3435 && EGL_COMPOSITION_LATCH_TIME_ANDROID==0x3436
    && EGL_DISPLAY_PRESENT_TIME_ANDROID==0x343A && EGL_TIMESTAMP_PENDING_ANDROID==-2
    && EGL_TIMESTAMP_INVALID_ANDROID==-1 && EGL_BAD_ACCESS==0x3002,"frame timestamp ABI values");
_Static_assert(__builtin_types_compatible_p(PFNEGLGETNEXTFRAMEIDANDROIDPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLuint64KHR*)) && sizeof(EGLuint64KHR)==8,"frame ID ABI");
_Static_assert(__builtin_types_compatible_p(PFNEGLGETFRAMETIMESTAMPSUPPORTEDANDROIDPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint)),"frame timestamp support ABI");
_Static_assert(__builtin_types_compatible_p(PFNEGLGETFRAMETIMESTAMPSANDROIDPROC,
    EGLBoolean(*)(EGLDisplay,EGLSurface,EGLuint64KHR,EGLint,const EGLint*,EGLnsecsANDROID*)),"frame timestamps ABI");
_Static_assert(EGL_NATIVE_BUFFER_ANDROID==0x3140 && EGL_IMAGE_PRESERVED_KHR==0x30d2 && EGL_EXTENSIONS==0x3055,"EGLImage constants");
_Static_assert(GL_EXTENSIONS==0x1f03 && GL_TEXTURE_2D==0x0de1 && GL_TEXTURE_BINDING_2D==0x8069 && GL_TEXTURE_MIN_FILTER==0x2801 && GL_TEXTURE_MAG_FILTER==0x2800 && GL_TEXTURE_WRAP_S==0x2802 && GL_TEXTURE_WRAP_T==0x2803 && GL_NEAREST==0x2600 && GL_CLAMP_TO_EDGE==0x812f,"texture constants");
_Static_assert(__builtin_types_compatible_p(PFNEGLGETNATIVECLIENTBUFFERANDROIDPROC,EGLClientBuffer(*)(const struct AHardwareBuffer*)),"get native client buffer");
_Static_assert(__builtin_types_compatible_p(PFNEGLCREATEIMAGEKHRPROC,EGLImageKHR(*)(EGLDisplay,EGLContext,EGLenum,EGLClientBuffer,const EGLint*)),"create image");
_Static_assert(__builtin_types_compatible_p(PFNEGLDESTROYIMAGEKHRPROC,EGLBoolean(*)(EGLDisplay,EGLImageKHR)),"destroy image");
_Static_assert(__builtin_types_compatible_p(PFNGLEGLIMAGETARGETTEXTURE2DOESPROC,void(*)(GLenum,GLeglImageOES)),"bind image texture");
TYPE(eglGetProcAddress,__eglMustCastToProperFunctionPointerType(*)(const char*));
TYPE(eglQueryString,const char*(*)(EGLDisplay,EGLint));
TYPE(glGetString,const GLubyte*(*)(GLenum));
TYPE(glGetError,GLenum(*)(void));
TYPE(glGetIntegerv,void(*)(GLenum,GLint*));
TYPE(glGenTextures,void(*)(GLsizei,GLuint*));
TYPE(glBindTexture,void(*)(GLenum,GLuint));
TYPE(glTexParameteri,void(*)(GLenum,GLenum,GLint));
TYPE(glDeleteTextures,void(*)(GLsizei,const GLuint*));
TYPE(glFinish,void(*)(void));
TYPE(glFlush,void(*)(void));
_Static_assert(EGL_SYNC_NATIVE_FENCE_ANDROID==0x3144 && EGL_SYNC_NATIVE_FENCE_FD_ANDROID==0x3145,"native fence type");
_Static_assert(__builtin_types_compatible_p(PFNEGLCREATESYNCKHRPROC,EGLSyncKHR(*)(EGLDisplay,EGLenum,const EGLint*)),"create sync");
_Static_assert(__builtin_types_compatible_p(PFNEGLDESTROYSYNCKHRPROC,EGLBoolean(*)(EGLDisplay,EGLSyncKHR)),"destroy sync");
_Static_assert(__builtin_types_compatible_p(PFNEGLDUPNATIVEFENCEFDANDROIDPROC,EGLint(*)(EGLDisplay,EGLSyncKHR)),"dup fence");
_Static_assert(__builtin_types_compatible_p(PFNEGLWAITSYNCKHRPROC,EGLint(*)(EGLDisplay,EGLSyncKHR,EGLint)),"GPU wait sync");
TYPE(eglTerminate,EGLBoolean(*)(EGLDisplay));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'EGL ABI matched: %s\n' "$triple"
done
