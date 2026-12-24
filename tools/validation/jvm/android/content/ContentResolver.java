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
    public int sizeScenario = -1;
    public int cursorCloses;
    public android.database.Cursor query(android.net.Uri uri, String[] projection,
                                        String selection, String[] args, String order) {
        if (!uri.text.equals("content://fixture/doc/1") || projection.length != 1
                || !projection[0].equals("_size") || selection != null || args != null || order != null)
            throw new AssertionError("unexpected metadata scope");
        final int scenario = sizeScenario;
        if (scenario == 8) return null;
        return new android.database.Cursor() {
            public boolean moveToFirst() { return scenario != 3; }
            public boolean moveToNext() { return scenario == 5; }
            public int getColumnIndex(String name) {
                if (!name.equals("_size")) throw new AssertionError("unexpected cursor column");
                return scenario == 7 ? -1 : 0;
            }
            public int getType(int column) {
                if (column != 0) throw new AssertionError("invalid column");
                return scenario == 6 ? 3 : scenario == 1 ? 0 : 1;
            }
            public long getLong(int column) {
                if (column != 0) throw new AssertionError("invalid column");
                if (scenario == 4) throw new IllegalStateException("primary size read");
                return scenario == 10 ? -1L : scenario == 0 ? 0L : 5_000_000_004L;
            }
            public void close() {
                cursorCloses++;
                if (scenario == 4 || scenario == 9) throw new IllegalArgumentException("cursor close");
            }
        };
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
