// Verification-only snapshot of one incoming grant.
package android.content;
public final class UriPermission {
    private final android.net.Uri uri;
    private final boolean read;
    public UriPermission(android.net.Uri uri, boolean read) {
        this.uri = uri;
        this.read = read;
    }
    public android.net.Uri getUri() { return uri; }
    public boolean isReadPermission() { return read; }
}
