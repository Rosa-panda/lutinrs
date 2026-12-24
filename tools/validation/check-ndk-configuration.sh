#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/configuration.h>
#include <type_traits>
#define TYPE(fn,sig) static_assert(std::is_same_v<decltype(&fn),sig>,#fn " prototype")
TYPE(AConfiguration_new,AConfiguration*(*)(void));
TYPE(AConfiguration_delete,void(*)(AConfiguration*));
TYPE(AConfiguration_fromAssetManager,void(*)(AConfiguration*,AAssetManager*));
TYPE(AConfiguration_copy,void(*)(AConfiguration*,AConfiguration*));
TYPE(AConfiguration_diff,int32_t(*)(AConfiguration*,AConfiguration*));
TYPE(AConfiguration_match,int32_t(*)(AConfiguration*,AConfiguration*));
TYPE(AConfiguration_isBetterThan,int32_t(*)(AConfiguration*,AConfiguration*,AConfiguration*));
TYPE(AConfiguration_setLanguage,void(*)(AConfiguration*,const char*));
TYPE(AConfiguration_setCountry,void(*)(AConfiguration*,const char*));
TYPE(AConfiguration_setOrientation,void(*)(AConfiguration*,int32_t));
TYPE(AConfiguration_setUiModeNight,void(*)(AConfiguration*,int32_t));
TYPE(AConfiguration_setScreenWidthDp,void(*)(AConfiguration*,int32_t));
TYPE(AConfiguration_setScreenHeightDp,void(*)(AConfiguration*,int32_t));
TYPE(AConfiguration_setSmallestScreenWidthDp,void(*)(AConfiguration*,int32_t));
TYPE(AConfiguration_setDensity,void(*)(AConfiguration*,int32_t));
TYPE(AConfiguration_setLayoutDirection,void(*)(AConfiguration*,int32_t));
#define GET(fn) TYPE(fn,int32_t(*)(AConfiguration*))
GET(AConfiguration_getDensity);
GET(AConfiguration_getOrientation);
GET(AConfiguration_getScreenWidthDp);
GET(AConfiguration_getScreenHeightDp);
GET(AConfiguration_getSmallestScreenWidthDp);
GET(AConfiguration_getUiModeNight);
GET(AConfiguration_getLayoutDirection);
static_assert(ACONFIGURATION_ORIENTATION_ANY==0 && ACONFIGURATION_ORIENTATION_PORT==1 && ACONFIGURATION_ORIENTATION_LAND==2 && ACONFIGURATION_ORIENTATION_SQUARE==3);
static_assert(ACONFIGURATION_DENSITY_DEFAULT==0 && ACONFIGURATION_DENSITY_ANY==0xfffe && ACONFIGURATION_DENSITY_NONE==0xffff);
static_assert(ACONFIGURATION_UI_MODE_NIGHT_ANY==0 && ACONFIGURATION_UI_MODE_NIGHT_NO==1 && ACONFIGURATION_UI_MODE_NIGHT_YES==2);
static_assert(ACONFIGURATION_LAYOUTDIR_ANY==0 && ACONFIGURATION_LAYOUTDIR_LTR==1 && ACONFIGURATION_LAYOUTDIR_RTL==2);
static_assert(ACONFIGURATION_LOCALE==0x0004 && ACONFIGURATION_ORIENTATION==0x0080 && ACONFIGURATION_DENSITY==0x0100 && ACONFIGURATION_SCREEN_SIZE==0x0200 && ACONFIGURATION_SCREEN_LAYOUT==0x0800 && ACONFIGURATION_UI_MODE==0x1000 && ACONFIGURATION_SMALLEST_SCREEN_SIZE==0x2000 && ACONFIGURATION_LAYOUTDIR==0x4000);
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang++" -x c++ -std=c++17 -fsyntax-only "$src"
 printf 'Resource configuration ABI matched: %s\n' "$triple"
done
