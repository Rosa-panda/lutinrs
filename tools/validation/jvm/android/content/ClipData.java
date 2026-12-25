// Verification-only clipboard ABI stub; never opens a provider.
package android.content;
public final class ClipData {
    private Item[] items;
    private final ClipDescription description;
    private final boolean rejectItemAccess;
    private ClipData(CharSequence value, android.net.Uri uri, ClipDescription description, boolean rejectItemAccess) {
        items = new Item[] {new Item(value, uri)};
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
    public static ClipData fixtureUriList(android.net.Uri... uris) {
        ClipData clip = new ClipData(null, null, null, false);
        clip.items = new Item[uris.length];
        for (int i = 0; i < uris.length; i++) clip.items[i] = new Item(null, uris[i]);
        return clip;
    }
    public int getItemCount() {
        if (rejectItemAccess) throw new AssertionError("item count read before metadata check");
        return items.length;
    }
    public Item getItemAt(int index) {
        if (rejectItemAccess || index < 0 || index >= items.length) throw new AssertionError("wrong clip item access");
        return items[index];
    }
    public static final class Item {
        private final CharSequence text;
        private final android.net.Uri uri;
        Item(CharSequence text, android.net.Uri uri) { this.text = text; this.uri = uri; }
        public CharSequence getText() { return text; }
        public android.net.Uri getUri() { return uri; }
    }
}
