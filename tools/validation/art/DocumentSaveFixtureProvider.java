package dev.lutinrs.runnable;

// A non-exported ART fixture. Both ends of this synthetic pipe belong to the test app.
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;

import java.io.ByteArrayOutputStream;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

public final class DocumentSaveFixtureProvider extends ContentProvider {
    private static final Uri URI = Uri.parse("content://dev.lutinrs.runnable.fixture.save/synthetic");
    private static final String EXPECTED_ERROR = "Rust document write did not complete";
    private static final byte[] PAYLOAD = "LutinRS pipe fixture".getBytes(StandardCharsets.UTF_8);
    private static final byte[] PARTIAL = "LutinRS pipe".getBytes(StandardCharsets.UTF_8);
    private static final AtomicReference<Probe> ACTIVE = new AtomicReference<>();

    private static final class Probe {
        final AtomicBoolean opened = new AtomicBoolean();
        volatile ParcelFileDescriptor readSide;
        volatile FutureTask<Receipt> reader;
    }

    private static final class Receipt {
        final byte[] bytes;
        final IOException error;
        Receipt(byte[] bytes, IOException error) { this.bytes = bytes; this.error = error; }
    }

    private static native int writeFixture(Context context, Intent result, boolean fail);

    static void verify(Context context, boolean fail) {
        Probe probe = new Probe();
        if (!ACTIVE.compareAndSet(null, probe)) throw new IllegalStateException("fixture already active");
        try {
            // User picker is synthetic: no picker, URI grant or real file is involved.
            Intent data = new Intent().setData(URI);
            int status = writeFixture(context, data, fail);
            if (status != 0 || !probe.opened.get() || probe.reader == null) {
                throw new IllegalStateException("document fixture did not write: " + status);
            }
            Receipt receipt = probe.reader.get(5, TimeUnit.SECONDS);
            if (!Arrays.equals(receipt.bytes, fail ? PARTIAL : PAYLOAD)) {
                throw new IllegalStateException("provider pipe received unexpected bytes");
            }
            if (fail) {
                if (receipt.error == null || !String.valueOf(receipt.error.getMessage()).contains(EXPECTED_ERROR)) {
                    throw new IllegalStateException("provider did not observe Rust's reliable write error");
                }
            } else if (receipt.error != null) {
                throw new IllegalStateException("successful save produced a pipe error", receipt.error);
            }
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("document reader interrupted", error);
        } catch (java.util.concurrent.ExecutionException | java.util.concurrent.TimeoutException error) {
            throw new IllegalStateException("document reader did not finish", error);
        } finally {
            ACTIVE.compareAndSet(probe, null);
            FutureTask<Receipt> reader = probe.reader;
            ParcelFileDescriptor readSide = probe.readSide;
            if (readSide != null && (reader == null || !reader.isDone())) {
                try { readSide.close(); } catch (IOException ignored) { }
            }
        }
    }

    @Override public boolean onCreate() { return true; }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        Probe probe = ACTIVE.get();
        if (!URI.equals(uri) || !"wt".equals(mode) || probe == null || !probe.opened.compareAndSet(false, true)) {
            throw new FileNotFoundException("not an active test save");
        }
        try {
            ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createReliablePipe();
            probe.readSide = pipe[0];
            // android.jar is the Java 8 bootclasspath for this test; use an
            // explicit Callable so javac doesn't require LambdaMetafactory.
            probe.reader = new FutureTask<>(new java.util.concurrent.Callable<Receipt>() {
                @Override public Receipt call() throws IOException {
                    return readFixture(pipe[0]);
                }
            });
            Thread thread = new Thread(probe.reader, "lutinrs-save-fixture");
            thread.setDaemon(true);
            thread.start();
            return pipe[1];
        } catch (IOException error) {
            FileNotFoundException problem = new FileNotFoundException("cannot open synthetic pipe");
            problem.initCause(error);
            throw problem;
        }
    }

    private static Receipt readFixture(ParcelFileDescriptor readSide) throws IOException {
        ByteArrayOutputStream collected = new ByteArrayOutputStream();
        IOException pipeError = null;
        try (ParcelFileDescriptor.AutoCloseInputStream input = new ParcelFileDescriptor.AutoCloseInputStream(readSide)) {
            byte[] chunk = new byte[32];
            try {
                for (int count; (count = input.read(chunk)) != -1;) {
                    if (collected.size() + count > 64) throw new IOException("unexpected oversized test payload");
                    collected.write(chunk, 0, count);
                }
                readSide.checkError();
            } catch (IOException error) {
                pipeError = error;
            }
        }
        return new Receipt(collected.toByteArray(), pipeError);
    }

    @Override public String getType(Uri uri) { return URI.equals(uri) ? "application/octet-stream" : null; }
    @Override public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sortOrder) {
        throw new UnsupportedOperationException("fixture is pipe-only");
    }
    @Override public Uri insert(Uri uri, ContentValues values) { throw new UnsupportedOperationException("fixture"); }
    @Override public int delete(Uri uri, String selection, String[] args) { throw new UnsupportedOperationException("fixture"); }
    @Override public int update(Uri uri, ContentValues values, String selection, String[] args) {
        throw new UnsupportedOperationException("fixture");
    }
}
