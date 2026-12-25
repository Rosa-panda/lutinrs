#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <android/font.h>
#include <android/font_matcher.h>
#include <android/system_fonts.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#define TYPE(fn,sig) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),sig),#fn " prototype")
TYPE(AFontMatcher_create,AFontMatcher*(*)(void));
TYPE(AFontMatcher_destroy,void(*)(AFontMatcher*));
TYPE(AFontMatcher_setStyle,void(*)(AFontMatcher*,uint16_t,bool));
TYPE(AFontMatcher_setLocales,void(*)(AFontMatcher*,const char*));
TYPE(AFontMatcher_setFamilyVariant,void(*)(AFontMatcher*,uint32_t));
TYPE(AFontMatcher_match,AFont*(*)(const AFontMatcher*,const char*,const uint16_t*,uint32_t,uint32_t*));
TYPE(ASystemFontIterator_open,ASystemFontIterator*(*)(void));
TYPE(ASystemFontIterator_next,AFont*(*)(ASystemFontIterator*));
TYPE(ASystemFontIterator_close,void(*)(ASystemFontIterator*));
TYPE(AFont_getWeight,uint16_t(*)(const AFont*));
TYPE(AFont_isItalic,bool(*)(const AFont*));
TYPE(AFont_close,void(*)(AFont*));
TYPE(AFont_getFontFilePath,const char*(*)(const AFont*));
TYPE(AFont_getCollectionIndex,size_t(*)(const AFont*));
TYPE(AFont_getAxisCount,size_t(*)(const AFont*));
TYPE(AFont_getAxisTag,uint32_t(*)(const AFont*,uint32_t));
TYPE(AFont_getAxisValue,float(*)(const AFont*,uint32_t));
_Static_assert(AFAMILY_VARIANT_DEFAULT == 0 && AFAMILY_VARIANT_COMPACT == 1 &&
    AFAMILY_VARIANT_ELEGANT == 2, "native family variant constants");
C
for triple in aarch64-linux-android29 armv7a-linux-androideabi29 i686-linux-android29 x86_64-linux-android29; do
 "$bin/$triple-clang" -x c -std=c11 -Werror=unguarded-availability -fsyntax-only "$src"
 printf 'Android system font ABI matched: %s\n' "$triple"
done
