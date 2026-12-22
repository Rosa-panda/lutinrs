// Verification-only resolver; never contacts any provider or network.
package android.content;
public final class ContentResolver {
    public int fd = -1;
    public android.os.ParcelFileDescriptor openFileDescriptor(android.net.Uri uri, String mode) {
        if (!uri.text.equals("content://fixture/doc/1") || !mode.equals("r") || fd < 0)
            throw new IllegalArgumentException("unexpected fixture URI or mode");
        var result = new android.os.ParcelFileDescriptor(fd);
        fd=-1;
        return result;
    }
}
