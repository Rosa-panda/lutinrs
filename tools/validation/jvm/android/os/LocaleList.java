// Verification ABI stub only. No actual app/system locale mutation.
package android.os;
public final class LocaleList {
    private final String tags;
    public LocaleList() { this("en-US,zh-Hant-TW"); }
    private LocaleList(String tags) { this.tags=tags; }
    public static LocaleList forLanguageTags(String input) {
        var unique = new java.util.LinkedHashSet<String>();
        if (!input.isEmpty()) for (String token : input.split(","))
            unique.add(java.util.Locale.forLanguageTag(token).toLanguageTag());
        return new LocaleList(String.join(",", unique));
    }
    public String toLanguageTags() { return tags; }
}
