package dev.lutinrs.document.fixture;

import android.database.Cursor;
import android.database.MatrixCursor;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsProvider;
import java.io.FileNotFoundException;

/** Fixed metadata only, in the separate disposable CI APK. */
public final class SyntheticDocumentTreeProvider extends DocumentsProvider {
    private static final String[] COLUMNS = {Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE};

    @Override public boolean onCreate() { return true; }

    @Override public Cursor queryRoots(String[] projection) {
        return new MatrixCursor(projection == null
                ? new String[] {android.provider.DocumentsContract.Root.COLUMN_ROOT_ID} : projection);
    }

    @Override public Cursor queryDocument(String documentId, String[] projection) throws FileNotFoundException {
        throw new FileNotFoundException("fixture only allows immediate child metadata");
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
        throw new FileNotFoundException("the tree fixture never exposes content");
    }
}
