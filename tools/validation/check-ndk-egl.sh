#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <EGL/egl.h>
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
TYPE(eglMakeCurrent,EGLBoolean(*)(EGLDisplay,EGLSurface,EGLSurface,EGLContext));
TYPE(eglSwapBuffers,EGLBoolean(*)(EGLDisplay,EGLSurface));
TYPE(eglQuerySurface,EGLBoolean(*)(EGLDisplay,EGLSurface,EGLint,EGLint*));
TYPE(eglTerminate,EGLBoolean(*)(EGLDisplay));
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'EGL ABI matched: %s\n' "$triple"
done
