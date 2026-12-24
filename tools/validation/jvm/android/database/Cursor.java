package android.database;

/** Fixture-only ABI; a close error is intentionally different from a read error. */
public interface Cursor {
    boolean moveToFirst();
    boolean moveToNext();
    int getColumnIndex(String name);
    int getType(int column);
    long getLong(int column);
    void close();
}
