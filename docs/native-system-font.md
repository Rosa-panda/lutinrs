# Native Android system font fallback

`SystemFontMatcher` selects a system fallback face using Android's public
API 29 font matcher, without Java or rendering. The application passes
well-formed, bounded UTF-16 once. Each successful match returns an owned
face and a checked remainder within the original slice, so advancing
across native runs needs neither another encoding nor a text copy. A run
may not bisect a UTF-16 surrogate pair. Matchers and face handles stay on
their control thread and are each released exactly once.

The file path is metadata borrowed from the face; it stays valid after
the matcher is destroyed. Collection indices and variation axes are
read from the selected native face without parsing arbitrary files.
An Android fallback face may render a placeholder. This is not a text
shaper, rasterizer, language detector, or guarantee of glyph coverage.

References: [Android NDK font contract](https://developer.android.com/ndk/reference/group/font)
and [AOSP native system-font implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/system_fonts.cpp).
The emulator checks real matching of synthetic mixed-script and
supplementary-plane text, run coverage, and face lifetime after matcher
destruction. It does not draw or inspect the user's text.

## Bounded system font catalog (API 29+)

`SystemFontCatalog::open` takes a nonzero entry limit and yields owned
`SystemFontFace` values on its creation thread. It closes its native cursor
on exhaustion, at the caller limit, or on drop. A returned face remains
valid independently, so its path, collection index, reported weight/slant
and axes can be inspected after closing the cursor. Ordering is Android's,
not stable across installations, and reaching the limit does not prove the
full catalog was seen. No font files are read and no Rust catalog collection
is allocated by this API. Android may allocate its own cursor state.

[Android NDK font contracts](https://developer.android.com/ndk/reference/group/font)
document the ownership split; the
[AOSP system fonts header](https://android.googlesource.com/platform/frameworks/native/+/2d3a2148ae3797025f1bd7108ca60aa8db441fd9)
describes keeping an independently owned face after closing the iterator.
The API 35 test reads owned faces after both a budget stop and early cursor
drop, without opening fonts or assuming a specific system font name.
