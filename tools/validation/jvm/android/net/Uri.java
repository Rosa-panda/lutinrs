// Verification-only Uri representation; no real provider resolution.
package android.net;
public final class Uri implements android.os.Parcelable {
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
    @Override public String toString() { return text; }
    public String getPath() {
        return java.net.URI.create(text).getPath();
    }
    public String getScheme() {
        int colon = text.indexOf(':');
        return colon < 0 ? null : text.substring(0, colon);
    }
    public boolean isOpaque() {
        int colon = text.indexOf(':');
        return colon >= 0 && !text.substring(colon + 1).startsWith("/");
    }
    public String getEncodedFragment() {
        int hash = text.indexOf('#');
        return hash < 0 ? null : text.substring(hash + 1);
    }
    public String getEncodedSchemeSpecificPart() {
        int colon = text.indexOf(':');
        int hash = text.indexOf('#');
        return text.substring(colon + 1, hash < 0 ? text.length() : hash);
    }
    public String getSchemeSpecificPart() {
        String encoded = getEncodedSchemeSpecificPart().replace("+", "%2B");
        try {
            return java.net.URLDecoder.decode(encoded, java.nio.charset.StandardCharsets.UTF_8);
        } catch (IllegalArgumentException invalid) {
            return "\ufffd";
        }
    }
}
