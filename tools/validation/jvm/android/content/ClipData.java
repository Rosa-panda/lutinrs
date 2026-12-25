// Verification-only clipboard ABI stub; never opens a provider.
package android.content;
public final class ClipData {
    private final Item item;
    private final ClipDescription description;
    private final boolean rejectItemAccess;
    private ClipData(CharSequence value, android.net.Uri uri, ClipDescription description, boolean rejectItemAccess) {
        item = new Item(value, uri);
        this.description = description;
        this.rejectItemAccess = rejectItemAccess;
    }
    public static ClipData newPlainText(CharSequence label, CharSequence text) {
        return new ClipData(text, null, new ClipDescription("text/plain", 0), false);
    }
    public static ClipData newRawUri(CharSequence label, android.net.Uri uri) {
        return new ClipData(null, uri, new ClipDescription("text/uri-list", 0), false);
    }
    public static ClipData nonTextFixture() { return new ClipData(null, null, null, false); }
    public static ClipData uriFixture(String mime, long timestamp, String uri, boolean rejectItemAccess) {
        return new ClipData(null, uri == null ? null : android.net.Uri.parse(uri),
                new ClipDescription(mime, timestamp), rejectItemAccess);
    }
    public ClipDescription getDescription() { return description; }
    public int getItemCount() {
        if (rejectItemAccess) throw new AssertionError("item count read before metadata check");
        return 1;
    }
    public Item getItemAt(int index) {
        if (rejectItemAccess || index != 0) throw new AssertionError("wrong clipboard item access");
        return item;
    }
    public static final class Item {
        private final CharSequence text;
        private final android.net.Uri uri;
        Item(CharSequence text, android.net.Uri uri) { this.text = text; this.uri = uri; }
        public CharSequence getText() { return text; }
        public android.net.Uri getUri() { return uri; }
    }
}
