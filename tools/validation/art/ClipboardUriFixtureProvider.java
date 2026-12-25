package dev.lutinrs.runnable;

// Disposable CI fixture. This provider has no data and serves no files.
import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.FileNotFoundException;
import java.util.concurrent.atomic.AtomicInteger;

public final class ClipboardUriFixtureProvider extends ContentProvider {
    static final Uri URI = Uri.parse("content://dev.lutinrs.runnable.fixture.clipboard/one-synthetic-uri");
    static final AtomicInteger OPENS = new AtomicInteger();
    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) { return URI.equals(uri) ? "image/png" : null; }
    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        OPENS.incrementAndGet();
        throw new FileNotFoundException("clipboard fixture has no data");
    }
    @Override public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sort) {
        throw new UnsupportedOperationException("no fixture rows");
    }
    @Override public Uri insert(Uri uri, ContentValues values) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri uri, ContentValues values, String selection, String[] args) {
        throw new UnsupportedOperationException();
    }
    @Override public int delete(Uri uri, String selection, String[] args) { throw new UnsupportedOperationException(); }
}
