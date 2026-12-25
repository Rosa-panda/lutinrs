// Verification-only metadata ABI stub. No OS clipboard access.
package android.content;
public final class ClipDescription {
    private final String mime;
    private final long timestamp;
    public static boolean FAIL_SET_EXTRAS;
    private android.os.PersistableBundle extras;
    public void setExtras(android.os.PersistableBundle value) {
        if (FAIL_SET_EXTRAS) throw new IllegalStateException("synthetic clipboard metadata failure");
        extras = value;
    }
    public android.os.PersistableBundle fixtureExtras() { return extras; }
    public ClipDescription(String mime, long timestamp) {
        this.mime = mime;
        this.timestamp = timestamp;
    }
    public boolean hasMimeType(String expected) {
        if (!expected.equals("image/*")) throw new AssertionError("wrong probe MIME");
        return mime.startsWith("image/");
    }
    public long getTimestamp() {
        if (!mime.startsWith("image/")) throw new AssertionError("non-image timestamp queried");
        return timestamp;
    }
}
