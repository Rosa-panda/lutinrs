// Verification-only Uri representation; no real provider resolution.
package android.net;
public final class Uri {
    public final String text;
    private Uri(String text) { this.text=text; }
    public static Uri parse(String text) { return new Uri(text); }
    public static Uri fromParts(String scheme, String part, String fragment) {
        if (fragment != null) throw new AssertionError("fixture expects no fragment");
        return new Uri(scheme + ":" + part);
    }
    @Override public boolean equals(Object other) {
        return other instanceof Uri && text.equals(((Uri)other).text);
    }
    @Override public int hashCode() { return text.hashCode(); }
    public String getScheme() { return text.substring(0, text.indexOf(':')); }
    public String getSchemeSpecificPart() { return text.substring(text.indexOf(':') + 1); }
}
