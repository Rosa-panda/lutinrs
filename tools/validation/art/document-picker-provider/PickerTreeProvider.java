package dev.lutinrs.document.picker;

import android.database.Cursor;
import android.database.MatrixCursor;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;

/** Discoverable fixed-data fixture for the API 35 system picker, not used for direct grants. */
public final class PickerTreeProvider extends DocumentsProvider {
    private static final String ROOT = "fixture-root";
    private static final String PICK = "fixture-target";
    private static final String SIBLING = "fixture-sibling";
    private static final String FILE = "fixture-bytes";
    private static final byte[] BYTES = {82, 85, 83, 84, 33};
    private static final String[] ROOT_COLUMNS = {Root.COLUMN_ROOT_ID, Root.COLUMN_FLAGS,
            Root.COLUMN_TITLE, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_MIME_TYPES};
    private static final String[] DOCUMENT_COLUMNS = {Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS,
            Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED};

    @Override public boolean onCreate() { return true; }

    @Override public Cursor queryRoots(String[] projection) {
        String[] columns = projection == null ? ROOT_COLUMNS : projection;
        MatrixCursor cursor = new MatrixCursor(columns);
        MatrixCursor.RowBuilder row = cursor.newRow();
        for (String column : columns) {
            switch (column) {
                case Root.COLUMN_ROOT_ID: row.add("picker-fixture"); break;
                case Root.COLUMN_FLAGS: row.add(Root.FLAG_LOCAL_ONLY | Root.FLAG_SUPPORTS_IS_CHILD); break;
                case Root.COLUMN_TITLE: row.add("LutinRS Picker Fixture"); break;
                case Root.COLUMN_DOCUMENT_ID: row.add(ROOT); break;
                case Root.COLUMN_MIME_TYPES: row.add("*/*"); break;
                default: row.add(null);
            }
        }
        return cursor;
    }

    private static boolean known(String id) {
        return ROOT.equals(id) || PICK.equals(id) || SIBLING.equals(id) || FILE.equals(id);
    }

    private static void addDocument(MatrixCursor cursor, String[] columns, String id) {
        boolean file = FILE.equals(id);
        MatrixCursor.RowBuilder row = cursor.newRow();
        for (String column : columns) {
            switch (column) {
                case Document.COLUMN_DOCUMENT_ID: row.add(id); break;
                case Document.COLUMN_DISPLAY_NAME:
                    row.add(file ? "lutinrs-fixture.txt" : PICK.equals(id) ? "LutinRS Selected Folder"
                            : SIBLING.equals(id) ? "LutinRS Unselected Folder" : "LutinRS Picker Fixture");
                    break;
                case Document.COLUMN_MIME_TYPE: row.add(file ? "text/plain" : Document.MIME_TYPE_DIR); break;
                case Document.COLUMN_FLAGS: row.add(0); break;
                case Document.COLUMN_SIZE: row.add(file ? (long) BYTES.length : null); break;
                case Document.COLUMN_LAST_MODIFIED: row.add(0L); break;
                default: row.add(null);
            }
        }
    }

    @Override public Cursor queryDocument(String documentId, String[] projection) throws FileNotFoundException {
        if (!known(documentId)) throw new FileNotFoundException("unknown fixture document");
        String[] columns = projection == null ? DOCUMENT_COLUMNS : projection;
        MatrixCursor cursor = new MatrixCursor(columns);
        addDocument(cursor, columns, documentId);
        return cursor;
    }

    @Override public boolean isChildDocument(String parentId, String documentId) {
        if (ROOT.equals(parentId)) return PICK.equals(documentId) || SIBLING.equals(documentId) || FILE.equals(documentId);
        return PICK.equals(parentId) && FILE.equals(documentId);
    }

    @Override public Cursor queryChildDocuments(String parentId, String[] projection, String sortOrder)
            throws FileNotFoundException {
        if (!ROOT.equals(parentId) && !PICK.equals(parentId) && !SIBLING.equals(parentId)) {
            throw new FileNotFoundException("not a fixture directory");
        }
        String[] columns = projection == null ? DOCUMENT_COLUMNS : projection;
        MatrixCursor cursor = new MatrixCursor(columns);
        if (ROOT.equals(parentId)) {
            addDocument(cursor, columns, PICK);
            addDocument(cursor, columns, SIBLING);
        } else if (PICK.equals(parentId)) {
            addDocument(cursor, columns, FILE);
        }
        return cursor;
    }

    @Override public ParcelFileDescriptor openDocument(String documentId, String mode, CancellationSignal signal)
            throws FileNotFoundException {
        if (!FILE.equals(documentId) || !"r".equals(mode)) {
            throw new FileNotFoundException("only the fixed fixture bytes may be read");
        }
        if (signal != null) signal.throwIfCanceled();
        File file = null;
        try {
            file = File.createTempFile("picker-tree", ".fixture", getContext().getCacheDir());
            try (FileOutputStream out = new FileOutputStream(file)) { out.write(BYTES); }
            if (signal != null) signal.throwIfCanceled();
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
        } catch (IOException failure) {
            FileNotFoundException error = new FileNotFoundException("cannot open fixed picker fixture bytes");
            error.initCause(failure);
            throw error;
        } finally {
            if (file != null) file.delete();
        }
    }
}
