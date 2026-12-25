package dev.lutinrs.document.fixture;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.provider.OpenableColumns;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.FileNotFoundException;
import java.io.IOException;

/** Private provider with a single fixed read-only synthetic byte stream. */
public final class SyntheticDocumentProvider extends ContentProvider {
    private static final byte[] PAYLOAD = {76, 85, 84, 73, 78};
    private static final byte[] IMAGE_FILE_PAYLOAD = {82, 85, 83, 84, 51, 50};
    // A fixed synthetic 2-by-1 RGBA PNG, not user data.
    private static final byte[] IMAGE_HEADER_PAYLOAD = android.util.Base64.decode("iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAFElEQVR4AQEJAPb/AA8cS/8PHEv/CicC64UW7XMAAAAASUVORK5CYII=", android.util.Base64.DEFAULT);

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) {
        if (OfferActivity.IMAGE_HEADER.equals(uri) || OfferActivity.IMAGE_FILE.equals(uri) || OfferActivity.IMAGE_PIPE.equals(uri)
                || OfferActivity.IMAGE_IDLE_PIPE.equals(uri) || OfferActivity.IMAGE_ERROR_PIPE.equals(uri)) return "image/png";
        return OfferActivity.DOCUMENT.equals(uri) ? "application/octet-stream" : null;
    }
    private ParcelFileDescriptor openSyntheticImageFile(byte[] payload) throws FileNotFoundException {
        java.io.File file = null;
        try {
            file = java.io.File.createTempFile("synthetic-image", ".fixture", getContext().getCacheDir());
            try (java.io.FileOutputStream out = new java.io.FileOutputStream(file)) {
                out.write(payload);
            }
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
        } catch (IOException failure) {
            FileNotFoundException error = new FileNotFoundException("could not create disposable regular file");
            error.initCause(failure);
            throw error;
        } finally {
            if (file != null) file.delete();
        }
    }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (OfferActivity.IMAGE_FILE.equals(uri) && "r".equals(mode)) return openSyntheticImageFile(IMAGE_FILE_PAYLOAD);
        if (OfferActivity.IMAGE_HEADER.equals(uri) && "r".equals(mode)) return openSyntheticImageFile(IMAGE_HEADER_PAYLOAD);
        if (OfferActivity.IMAGE_ERROR_PIPE.equals(uri) && "r".equals(mode)) {
            ParcelFileDescriptor[] pipe = null;
            try {
                pipe = ParcelFileDescriptor.createReliablePipe();
                // Os.write borrows the writer descriptor; closeWithError
                // then sends the synthetic provider status to the receiver.
                int count = android.system.Os.write(pipe[1].getFileDescriptor(), IMAGE_FILE_PAYLOAD, 0, 3);
                if (count != 3) throw new IOException("short synthetic fixture write");
                pipe[1].closeWithError("synthetic provider refused remaining bytes");
                return pipe[0];
            } catch (IOException | android.system.ErrnoException failure) {
                if (pipe != null) {
                    for (ParcelFileDescriptor fd : pipe) {
                        try { fd.close(); } catch (IOException ignored) { }
                    }
                }
                FileNotFoundException error = new FileNotFoundException("could not create error fixture pipe");
                error.initCause(failure);
                throw error;
            }
        }
        if (OfferActivity.IMAGE_IDLE_PIPE.equals(uri) && "r".equals(mode)) {
            ParcelFileDescriptor[] pipe = null;
            try {
                pipe = ParcelFileDescriptor.createReliablePipe();
                final ParcelFileDescriptor writer = pipe[1];
                // Keep the endpoint alive without producing any bytes. The
                // bounded delayed cleanup is only in the synthetic test app.
                boolean posted = new android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(
                        new Runnable() {
                            @Override public void run() {
                                try { writer.close(); } catch (IOException ignored) { }
                            }
                        }, 6000);
                if (!posted) throw new IOException("fixture cleanup could not be posted");
                return pipe[0];
            } catch (IOException failure) {
                if (pipe != null) {
                    for (ParcelFileDescriptor fd : pipe) {
                        try { fd.close(); } catch (IOException ignored) { }
                    }
                }
                FileNotFoundException error = new FileNotFoundException("could not create idle fixture pipe");
                error.initCause(failure);
                throw error;
            }
        }
        if (OfferActivity.IMAGE_PIPE.equals(uri) && "r".equals(mode)) {
            ParcelFileDescriptor readSide = null;
            try {
                ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createReliablePipe();
                readSide = pipe[0];
                try (ParcelFileDescriptor.AutoCloseOutputStream writer = new ParcelFileDescriptor.AutoCloseOutputStream(pipe[1])) {
                    writer.write(IMAGE_FILE_PAYLOAD);
                }
                return readSide;
            } catch (IOException failure) {
                if (readSide != null) {
                    try { readSide.close(); } catch (IOException ignored) { }
                }
                FileNotFoundException error = new FileNotFoundException("could not create reliable fixture pipe");
                error.initCause(failure);
                throw error;
            }
        }
        if (!OfferActivity.DOCUMENT.equals(uri) || !"r".equals(mode))
            throw new FileNotFoundException("fixture serves only the fixed document in read mode");
        ParcelFileDescriptor read = null;
        try {
            ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createPipe();
            read = pipe[0];
            try (ParcelFileDescriptor.AutoCloseOutputStream write = new ParcelFileDescriptor.AutoCloseOutputStream(pipe[1])) {
                write.write(PAYLOAD);
            }
            return read;
        } catch (IOException failure) {
            if (read != null) {
                try { read.close(); } catch (IOException ignored) { }
            }
            FileNotFoundException error = new FileNotFoundException("fixture could not produce fixed data");
            error.initCause(failure);
            throw error;
        }
    }

    @Override public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sort) {
        if (!OfferActivity.DOCUMENT.equals(uri) || projection == null || projection.length != 1
                || !OpenableColumns.SIZE.equals(projection[0]) || selection != null || args != null || sort != null)
            throw new UnsupportedOperationException("fixture only serves one exact size projection");
        MatrixCursor result = new MatrixCursor(projection, 1);
        result.addRow(new Object[] {Long.valueOf(PAYLOAD.length)});
        return result;
    }
    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String a, String[] b) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String a, String[] b) { throw new UnsupportedOperationException(); }
}
