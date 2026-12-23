# App-provided text and native font fallback runs

Use `SystemFontMatcher::match_runs` on validated caller-owned UTF-16
(API 29+). It lazily asks Android for a candidate face for each native
prefix. Each result includes the absolute half-open code-unit range and
a borrowed slice of the original UTF-16; the returned face owns its
native reference and may outlive the matcher. Use `remaining` when
processing text in batches. An invalid native run returns an error and
stops iteration without skipping the unconsumed text.

Font fallback is not text shaping, bidi resolution, layout or a guarantee
of glyph coverage; Android can return a placeholder face. The bridge
does not read font files. The emulator tests mixed Chinese/Japanese text
and an emoji, compares the first result to a direct platform prefix
match, and verifies exact ranges, scalar boundaries and owned font
lifetime. See [NDK font matching](https://developer.android.com/ndk/reference/group/font)
and [AOSP Android 14 native Minikin integration](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/system_fonts.cpp).

For Rust strings, `match_utf8_runs` encodes UTF-16 into caller scratch
before asking Android to match. A short buffer returns the required
number of UTF-16 units and leaves scratch untouched. Each result maps
the native range back to a checked byte range and borrowed original
`&str`; mapping walks each consumed scalar once and does not allocate
an offset table. This follows Rust's
[UTF-16 encoding contract](https://doc.rust-lang.org/std/primitive.str.html#method.encode_utf16).
