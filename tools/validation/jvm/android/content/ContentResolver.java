// Verification-only resolver; never contacts any provider or network.
package android.content;
public final class ContentResolver {
    public boolean denyPersist;
    public int takes, releases;
    private boolean persisted;
    public void takePersistableUriPermission(android.net.Uri uri, int flags) {
        if (denyPersist || flags != 1 || !uri.text.equals("content://fixture/doc/1"))
            throw new SecurityException("fixture rejected read persist");
        takes++;
        persisted = true;
    }
    public void releasePersistableUriPermission(android.net.Uri uri, int flags) {
        if (!persisted || flags != 1 || !uri.text.equals("content://fixture/doc/1"))
            throw new SecurityException("fixture rejected read release");
        releases++;
        persisted = false;
    }
    public java.util.List<UriPermission> getPersistedUriPermissions() {
        var list = new java.util.ArrayList<UriPermission>();
        list.add(new UriPermission(android.net.Uri.parse("content://fixture/doc/write-only"), false));
        list.add(new UriPermission(android.net.Uri.parse("content://fixture/doc/other"), true));
        if (persisted)
            list.add(new UriPermission(android.net.Uri.parse("content://fixture/doc/1"), true));
        return list;
    }
    public int fd = -1;
    public int writeScenario = -1;
    public android.os.ParcelFileDescriptor lastWrite;
    public android.os.ParcelFileDescriptor openFileDescriptor(android.net.Uri uri, String mode) {
        if (uri.text.equals("content://fixture/doc/1") && mode.equals("r") && fd >= 0) {
            var result = new android.os.ParcelFileDescriptor(fd, -1);
            fd = -1;
            return result;
        }
        if (!uri.text.equals("content://fixture/new/1") || !mode.equals("wt") || fd < 0 || writeScenario < 0)
            throw new IllegalArgumentException("unexpected fixture URI or mode");
        try {
            if (writeScenario == 4) return null;
            lastWrite = new android.os.ParcelFileDescriptor(fd, writeScenario);
            return lastWrite;
        } finally {
            fd = -1;
        }
    }
}
