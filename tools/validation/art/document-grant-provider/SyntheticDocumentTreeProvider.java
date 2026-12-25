package dev.lutinrs.document.fixture;

import android.database.Cursor;
import android.database.MatrixCursor;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsProvider;
import java.io.FileNotFoundException;

/** Fixed metadata and a five-byte read-only payload in a separate disposable CI APK. */
public final class SyntheticDocumentTreeProvider extends DocumentsProvider {
    private static final String[] COLUMNS = {Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE};

    @Override public boolean onCreate() { return true; }

    @Override public Cursor queryRoots(String[] projection) {
        return new MatrixCursor(projection == null
                ? new String[] {android.provider.DocumentsContract.Root.COLUMN_ROOT_ID} : projection);
    }

    @Override public Cursor queryDocument(String documentId, String[] projection) throws FileNotFoundException {
        if (!"image".equals(documentId)) throw new FileNotFoundException("unknown fixture document");
        String[] columns = projection == null ? COLUMNS : projection;
        MatrixCursor cursor = new MatrixCursor(columns);
        MatrixCursor.RowBuilder row = cursor.newRow();
        for (String column : columns) {
            if (Document.COLUMN_DOCUMENT_ID.equals(column)) row.add("image");
            else if (Document.COLUMN_MIME_TYPE.equals(column)) row.add("image/png");
            else if (Document.COLUMN_DISPLAY_NAME.equals(column)) row.add("示例.png");
            else if (Document.COLUMN_SIZE.equals(column)) row.add(5L);
            else if (Document.COLUMN_FLAGS.equals(column)) row.add(0);
            else row.add(null);
        }
        return cursor;
    }

    @Override public boolean isChildDocument(String rootId, String childId) {
        return "root".equals(rootId) && ("folder".equals(childId) || "image".equals(childId));
    }

    @Override public Cursor queryChildDocuments(String parentId, String[] projection, String sortOrder)
            throws FileNotFoundException {
        if (!"root".equals(parentId) && !"sibling".equals(parentId)) {
            throw new FileNotFoundException("unknown synthetic parent");
        }
        if (sortOrder != null || !java.util.Arrays.equals(COLUMNS, projection)) {
            throw new IllegalArgumentException("unexpected tree query projection");
        }
        MatrixCursor cursor = new MatrixCursor(COLUMNS);
        if ("root".equals(parentId)) {
            cursor.addRow(new String[] {"folder", "示例", Document.MIME_TYPE_DIR});
            cursor.addRow(new String[] {"image", "示例.png", "image/png"});
        }
        return cursor;
    }

    @Override public ParcelFileDescriptor openDocument(String documentId, String mode, CancellationSignal signal)
            throws FileNotFoundException {
        if (!"image".equals(documentId) || !"r".equals(mode)) {
            throw new FileNotFoundException("fixture permits only the listed file, read-only");
        }
        if (signal != null) signal.throwIfCanceled();
        java.io.File file = null;
        try {
            file = java.io.File.createTempFile("synthetic-tree-read", ".fixture", getContext().getCacheDir());
            try (java.io.FileOutputStream out = new java.io.FileOutputStream(file)) {
                out.write(new byte[] {82, 85, 83, 84, 33});
            }
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
        } catch (java.io.IOException failure) {
            FileNotFoundException error = new FileNotFoundException("cannot open fixed tree fixture bytes");
            error.initCause(failure);
            throw error;
        } finally {
            if (file != null) file.delete();
        }
    }
}
