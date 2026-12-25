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
    private static final Uri SLICE_URI = Uri.parse("content://dev.lutinrs.runnable.fixture.save/slice");
    private static final AtomicReference<SliceProbe> SLICE = new AtomicReference<>();
    private static final Uri META_URI = Uri.parse("content://dev.lutinrs.runnable.fixture.save/metadata");
    private static final AtomicReference<MetadataProbe> META = new AtomicReference<>();
    private static final Uri MIME_URI = Uri.parse("content://dev.lutinrs.runnable.fixture.save/mime");
    private static final AtomicReference<MimeProbe> MIME = new AtomicReference<>();
    private static final Uri TREE_ROOT = Uri.parse("content://dev.lutinrs.runnable.fixture.save/tree/root");
    private static final Uri TREE_CHILDREN = Uri.parse("content://dev.lutinrs.runnable.fixture.save/tree/root/document/root/children");
    private static final AtomicReference<TreeChildrenProbe> TREE_LISTING = new AtomicReference<>();

    private static final class TreeChildrenProbe {
        final int scenario;
        int queries, closes, reads, opens;
        TreeChildrenProbe(int scenario) { this.scenario = scenario; }
    }

    private static native void announceTreeQuery();
    private static native int listTreeChildrenFixture(Context context, Intent result, int scenario);

    static void verifyTreeChildren(Context context) {
        for (int scenario = 0; scenario < 8; ++scenario) {
            TreeChildrenProbe probe = new TreeChildrenProbe(scenario);
            if (!TREE_LISTING.compareAndSet(null, probe)) throw new IllegalStateException("tree fixture already active");
            try {
                Intent result = new Intent().setData(TREE_ROOT).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                boolean expectsCancellation = scenario >= 6;
                int status;
                try {
                    status = listTreeChildrenFixture(context, result, scenario);
                    if (expectsCancellation) throw new IllegalStateException("query did not preserve cancellation: " + status);
                } catch (android.os.OperationCanceledException expected) {
                    if (!expectsCancellation) throw expected;
                    status = 0;
                }
                int queryCount = (scenario == 3 || scenario == 6) ? 0 : 1;
                int closeCount = (scenario <= 2 || scenario == 5) ? 1 : 0;
                if (status != 0 || probe.queries != queryCount || probe.closes != closeCount || probe.opens != 0
                        || ((scenario == 0 || scenario == 5) && probe.reads != 6)
                        || (expectsCancellation && probe.reads != 0))
                    throw new IllegalStateException("tree children fixture case " + scenario + " status "
                            + status + " query=" + probe.queries + " close=" + probe.closes
                            + " reads=" + probe.reads + " opens=" + probe.opens);
            } finally {
                TREE_LISTING.compareAndSet(probe, null);
            }
        }
    }

    private static Cursor fixtureTreeChildren(
            final TreeChildrenProbe probe, String[] projection, String selection, String[] args, String sortOrder) {
        if (!Arrays.equals(projection, new String[] {"document_id", "_display_name", "mime_type"})
                || selection != null || args != null || sortOrder != null || ++probe.queries != 1)
            throw new IllegalStateException("unexpected tree child query shape");
        if (probe.scenario == 4) return null;
        android.database.MatrixCursor cursor = new android.database.MatrixCursor(
                new String[] {"mime_type", "_display_name", "document_id"}) {
            @Override public String getString(int column) {
                ++probe.reads;
                return super.getString(column);
            }
            @Override public void close() {
                super.close();
                ++probe.closes;
            }
        };
        cursor.addRow(new Object[] {"vnd.android.document/directory", "相册", "dir-id"});
        cursor.addRow(new Object[] {"image/png", "界.png", probe.scenario == 2 ? 42 : "image-id"});
        cursor.addRow(new Object[] {"text/plain", "must-not-read-third-row", "third-id"});
        return cursor;
    }

    private static final class MimeProbe {
        final int scenario;
        final java.util.concurrent.atomic.AtomicInteger gets = new java.util.concurrent.atomic.AtomicInteger();
        final java.util.concurrent.atomic.AtomicInteger queries = new java.util.concurrent.atomic.AtomicInteger();
        final java.util.concurrent.atomic.AtomicInteger opens = new java.util.concurrent.atomic.AtomicInteger();
        MimeProbe(int scenario) { this.scenario = scenario; }
    }

    private static native int readMimeFixture(Context context, Intent result, int scenario);

    static void verifyMime(Context context) {
        for (int scenario = 0; scenario < 5; scenario++) {
            MimeProbe probe = new MimeProbe(scenario);
            if (!MIME.compareAndSet(null, probe)) throw new IllegalStateException("MIME fixture already active");
            try {
                int status = readMimeFixture(context, new Intent().setData(MIME_URI), scenario);
                if (status != 0 || probe.gets.get() != 1 || probe.queries.get() != 0 || probe.opens.get() != 0) {
                    throw new IllegalStateException("MIME fixture " + scenario + ": " + status);
                }
            } finally {
                MIME.compareAndSet(probe, null);
            }
        }
    }

    private static final class MetadataProbe {
        final int scenario;
        int queries;
        int closes;
        int contentOpens;
        MetadataProbe(int scenario) { this.scenario = scenario; }
    }

    private static native int readMetadataFixture(Context context, Intent result, int scenario);

    static void verifyMetadata(Context context) {
        verifyMetadataCases(context, 0, 10);
    }

    static void verifyMetadataBudget(Context context) {
        verifyMetadataCases(context, 11, 17);
    }

    static void verifyMetadataScratch(Context context) {
        verifyMetadataCases(context, 18, 20);
    }

    private static void verifyMetadataCases(Context context, int first, int last) {
        for (int scenario = first; scenario <= last; scenario++) {
            MetadataProbe probe = new MetadataProbe(scenario);
            if (!META.compareAndSet(null, probe)) throw new IllegalStateException("metadata fixture already active");
            try {
                try {
                    int status = readMetadataFixture(context, new Intent().setData(META_URI), scenario);
                    if (status != 0 || scenario == 6) {
                        throw new IllegalStateException("metadata fixture " + scenario + ": " + status);
                    }
                } catch (IllegalArgumentException expected) {
                    if (scenario != 6 || !"fixture metadata read failed".equals(expected.getMessage())) {
                        throw expected;
                    }
                }
                if (probe.queries != 1 || probe.closes != (scenario == 9 ? 0 : 1) || probe.contentOpens != 0) {
                    throw new IllegalStateException("metadata fixture did not do exactly one scoped query");
                }
            } finally {
                META.compareAndSet(probe, null);
            }
        }
    }

    private static final class SliceProbe {
        final java.io.File file;
        final boolean unknown;
        final java.util.concurrent.atomic.AtomicInteger opens = new java.util.concurrent.atomic.AtomicInteger();
        final java.util.concurrent.CountDownLatch closed = new java.util.concurrent.CountDownLatch(1);
        SliceProbe(java.io.File file, boolean unknown) { this.file = file; this.unknown = unknown; }
    }
    private static final String EXPECTED_ERROR = "Rust document write did not complete";
    private static final byte[] PAYLOAD = "LutinRS pipe fixture".getBytes(StandardCharsets.UTF_8);
    private static final byte[] PARTIAL = "LutinRS pipe".getBytes(StandardCharsets.UTF_8);
    private static final byte[] IMPORT_BYTES = "LutinRS import fixture".getBytes(StandardCharsets.UTF_8);
    private static final AtomicReference<Probe> ACTIVE = new AtomicReference<>();

    private static final class Probe {
        final AtomicBoolean opened = new AtomicBoolean();
        final AtomicBoolean pending = new AtomicBoolean();
        final String mode;
        final int importScenario;
        final java.util.concurrent.CountDownLatch releaseWriter = new java.util.concurrent.CountDownLatch(1);
        final java.util.concurrent.CountDownLatch payloadReady = new java.util.concurrent.CountDownLatch(1);
        volatile ParcelFileDescriptor workerSide;
        java.io.File shrinkWriteSource;
        volatile FutureTask<Receipt> reader;
        volatile FutureTask<Boolean> importWriter;
        Probe(String mode, int importScenario) {
            this.mode = mode;
            this.importScenario = importScenario;
        }
    }

    private static final class Receipt {
        final byte[] bytes;
        final IOException error;
        Receipt(byte[] bytes, IOException error) { this.bytes = bytes; this.error = error; }
    }

    private static native int writeFixture(Context context, Intent result, boolean fail);
    private static native int writeFileRangeFixture(Context context, Intent result, int fd, int scenario);
    private static native int readFixture(Context context, Intent result, int scenario);
    private static native void announcePendingOpen();
    private static native int readSliceFixture(Context context, Intent result, int scenario);

    static void verifySlices(Context context) {
        final java.io.File backing;
        try {
            backing = java.io.File.createTempFile("lutinrs-provider-slice-", ".bin", context.getCacheDir());
        } catch (IOException failure) {
            throw new IllegalStateException("cannot create the synthetic provider file", failure);
        }
        try {
            try (java.io.FileOutputStream output = new java.io.FileOutputStream(backing)) {
                output.write("pre!abcdef!post".getBytes(StandardCharsets.UTF_8));
            }
            for (int scenario : new int[] {0, 1, 2, 3, 4, 5, 6, 8}) {
                SliceProbe probe = new SliceProbe(backing, scenario == 2 || scenario == 8);
                if (!SLICE.compareAndSet(null, probe)) throw new IllegalStateException("slice already open");
                try {
                    int status = readSliceFixture(context, new Intent().setData(SLICE_URI), scenario);
                    if (scenario == 6 || status != 0 || !probe.closed.await(2, TimeUnit.SECONDS)
                            || probe.opens.get() != 1) {
                        throw new IllegalStateException("document slice status " + status + ", scenario " + scenario);
                    }
                } catch (android.os.OperationCanceledException expected) {
                    if (scenario != 6 || probe.opens.get() != 0) throw expected;
                } finally {
                    SLICE.compareAndSet(probe, null);
                }
            }
        } catch (InterruptedException failure) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("provider slice wait interrupted", failure);
        } catch (IOException failure) {
            throw new IllegalStateException("synthetic provider I/O failed", failure);
        } finally {
            if (!backing.delete()) throw new IllegalStateException("could not clean the synthetic provider file");
        }
    }

    @Override public android.content.res.AssetFileDescriptor openAssetFile(Uri uri, String mode)
            throws FileNotFoundException {
        MetadataProbe meta = META.get();
        if (META_URI.equals(uri) && meta != null) meta.contentOpens++;
        MimeProbe mime = MIME.get();
        if (MIME_URI.equals(uri) && mime != null) mime.opens.incrementAndGet();
        if (!SLICE_URI.equals(uri)) return super.openAssetFile(uri, mode);
        final SliceProbe probe = SLICE.get();
        if (!"r".equals(mode) || probe == null) throw new FileNotFoundException("absent synthetic read window");
        probe.opens.incrementAndGet();
        try {
            ParcelFileDescriptor file = ParcelFileDescriptor.open(probe.file,
                    ParcelFileDescriptor.MODE_READ_ONLY, new android.os.Handler(android.os.Looper.getMainLooper()),
                    new ParcelFileDescriptor.OnCloseListener() {
                        @Override public void onClose(IOException failure) {
                            if (failure == null) probe.closed.countDown();
                        }
                    });
            return new android.content.res.AssetFileDescriptor(file,
                    probe.unknown ? 0 : 4,
                    probe.unknown ? android.content.res.AssetFileDescriptor.UNKNOWN_LENGTH : 6);
        } catch (IOException failure) {
            throw new FileNotFoundException(failure.toString());
        }
    }

    static void verify(Context context, boolean fail) {
        Probe probe = new Probe("wt", -1);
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
            ParcelFileDescriptor readSide = probe.workerSide;
            if (readSide != null && (reader == null || !reader.isDone())) {
                try { readSide.close(); } catch (IOException ignored) { }
            }
        }
    }

    static void verifySavedFileRanges(Context context) throws IOException {
        java.io.File backing = java.io.File.createTempFile("lutinrs-doc-export-", ".bin", context.getCacheDir());
        try {
            for (int scenario = 0; scenario < 5; ++scenario) {
                try (java.io.FileOutputStream file = new java.io.FileOutputStream(backing)) {
                    file.write("pre!ABCDEFGHIJ!post".getBytes(StandardCharsets.UTF_8));
                }
                final Probe probe = new Probe("wt", -1);
                if (scenario == 1) probe.shrinkWriteSource = backing;
                if (!ACTIVE.compareAndSet(null, probe)) throw new IllegalStateException("fixture already active");
                try (ParcelFileDescriptor source = ParcelFileDescriptor.open(backing, ParcelFileDescriptor.MODE_READ_ONLY)) {
                    android.system.Os.lseek(source.getFileDescriptor(), 1, android.system.OsConstants.SEEK_SET);
                    int status = writeFileRangeFixture(context, new Intent().setData(URI), source.getFd(), scenario);
                    if (status != 0 || android.system.Os.lseek(
                            source.getFileDescriptor(), 0, android.system.OsConstants.SEEK_CUR) != 1)
                        throw new IllegalStateException("native file range fixture case " + scenario + " status " + status);
                    if (scenario == 2 || scenario == 4) {
                        if (probe.opened.get() || probe.reader != null)
                            throw new IllegalStateException("invalid source opened document provider");
                        continue;
                    }
                    if (!probe.opened.get() || probe.reader == null)
                        throw new IllegalStateException("valid file range did not reach provider");
                    Receipt receipt = probe.reader.get(5, TimeUnit.SECONDS);
                    byte[] expected = (scenario == 0 ? "ABCDEFGHIJ" : scenario == 1 ? "ABCDEF" : "")
                            .getBytes(StandardCharsets.UTF_8);
                    if (!Arrays.equals(receipt.bytes, expected))
                        throw new IllegalStateException("unexpected part sent to provider");
                    if (scenario == 1) {
                        if (receipt.error == null || !String.valueOf(receipt.error.getMessage()).contains(EXPECTED_ERROR))
                            throw new IllegalStateException("short source did not notify reliable provider");
                    } else if (receipt.error != null) {
                        throw new IllegalStateException("valid range reported a write error", receipt.error);
                    }
                } catch (InterruptedException failure) {
                    Thread.currentThread().interrupt();
                    throw new IOException("range provider wait interrupted", failure);
                } catch (android.system.ErrnoException | java.util.concurrent.ExecutionException
                        | java.util.concurrent.TimeoutException failure) {
                    throw new IOException("range provider did not finish", failure);
                } finally {
                    ACTIVE.compareAndSet(probe, null);
                    if (probe.workerSide != null && (probe.reader == null || !probe.reader.isDone())) {
                        try { probe.workerSide.close(); } catch (IOException ignored) { }
                    }
                }
            }
        } finally {
            if (!backing.delete()) throw new IOException("could not remove synthetic range source");
        }
    }

    static void verifyImports(Context context) {
        for (int scenario = 0; scenario <= 5; scenario++) {
            if (scenario == 4) continue; // Pre-cancel is checked separately below.
            Probe probe = new Probe("r", scenario);
            if (!ACTIVE.compareAndSet(null, probe)) throw new IllegalStateException("fixture already active");
            try {
                int status = readFixture(context, new Intent().setData(URI), scenario);
                if (status != 0 || !probe.opened.get() || probe.importWriter == null
                        || !probe.importWriter.get(5, TimeUnit.SECONDS)) {
                    throw new IllegalStateException("atomic read fixture failed: case " + scenario + " code " + status);
                }
            } catch (InterruptedException error) {
                Thread.currentThread().interrupt();
                throw new IllegalStateException("import fixture interrupted", error);
            } catch (java.util.concurrent.ExecutionException | java.util.concurrent.TimeoutException error) {
                throw new IllegalStateException("import fixture writer did not finish", error);
            } finally {
                ACTIVE.compareAndSet(probe, null);
                if (probe.workerSide != null && (probe.importWriter == null || !probe.importWriter.isDone())) {
                    try { probe.workerSide.close(); } catch (IOException ignored) { }
                }
            }
        }
    }

    static void verifyPipeReads(Context context) {
        for (int scenario = 7; scenario <= 12; scenario++) {
            Probe probe = new Probe("r", scenario);
            if (!ACTIVE.compareAndSet(null, probe)) throw new IllegalStateException("fixture already active");
            try {
                int status = readFixture(context, new Intent().setData(URI), scenario);
                if (status != 0 || !probe.opened.get() || probe.importWriter == null) {
                    throw new IllegalStateException("reliable pipe fixture failed: case " + scenario + " code " + status);
                }
                if (scenario >= 10 && probe.importWriter.isDone()) {
                    throw new IllegalStateException("reader must return while the exact-limit provider writer remains open");
                }
                probe.releaseWriter.countDown();
                if (!probe.importWriter.get(5, TimeUnit.SECONDS)) {
                    throw new IllegalStateException("provider could not complete synthetic pipe cleanup");
                }
            } catch (InterruptedException error) {
                Thread.currentThread().interrupt();
                throw new IllegalStateException("pipe fixture interrupted", error);
            } catch (java.util.concurrent.ExecutionException | java.util.concurrent.TimeoutException error) {
                throw new IllegalStateException("pipe fixture writer did not finish", error);
            } finally {
                probe.releaseWriter.countDown();
                ACTIVE.compareAndSet(probe, null);
                if (probe.workerSide != null && (probe.importWriter == null || !probe.importWriter.isDone())) {
                    try { probe.workerSide.close(); } catch (IOException ignored) { }
                }
            }
        }
    }

    static void verifyPreCanceledOpen(Context context) {
        Probe probe = new Probe("r", 4);
        if (!ACTIVE.compareAndSet(null, probe)) throw new IllegalStateException("fixture already active");
        try {
            int status = readFixture(context, new Intent().setData(URI), 4);
            throw new IllegalStateException("pre-canceled provider open did not throw: " + status);
        } catch (android.os.OperationCanceledException expected) {
            if (probe.opened.get() || probe.importWriter != null) {
                throw new IllegalStateException("pre-canceled request reached provider");
            }
        } finally {
            ACTIVE.compareAndSet(probe, null);
        }
    }

    static void verifyPendingOpenCancel(Context context) {
        verifyPendingOpenCancel(context, false);
    }

    static void verifyPendingSliceOpenCancel(Context context) {
        verifyPendingOpenCancel(context, true);
    }

    private static void verifyPendingOpenCancel(Context context, boolean slice) {
        Probe probe = new Probe("r", 6);
        if (!ACTIVE.compareAndSet(null, probe)) throw new IllegalStateException("fixture already active");
        try {
            Intent selected = new Intent().setData(URI);
            int status = slice ? readSliceFixture(context, selected, 7) : readFixture(context, selected, 6);
            throw new IllegalStateException("pending provider open did not cancel: " + status);
        } catch (android.os.OperationCanceledException expected) {
            if (!probe.pending.get() || probe.opened.get() || probe.importWriter != null) {
                throw new IllegalStateException("cancel must reach the waiting provider before any fd is created");
            }
        } finally {
            ACTIVE.compareAndSet(probe, null);
        }
    }

    @Override public android.content.res.AssetFileDescriptor openTypedAssetFile(
            Uri uri, String mime, android.os.Bundle opts, android.os.CancellationSignal signal)
            throws FileNotFoundException {
        Probe probe = ACTIVE.get();
        if (probe == null || probe.importScenario != 6) {
            return super.openTypedAssetFile(uri, mime, opts, signal);
        }
        if (!URI.equals(uri) || signal == null || !probe.pending.compareAndSet(false, true)) {
            throw new IllegalStateException("invalid waiting provider open");
        }
        java.util.concurrent.CountDownLatch canceled = new java.util.concurrent.CountDownLatch(1);
        signal.setOnCancelListener(new android.os.CancellationSignal.OnCancelListener() {
            @Override public void onCancel() { canceled.countDown(); }
        });
        try {
            announcePendingOpen(); // Signal is installed before the Rust control thread can cancel.
            if (!canceled.await(5, TimeUnit.SECONDS)) {
                throw new IllegalStateException("provider never received cancellation");
            }
            signal.throwIfCanceled();
            throw new IllegalStateException("provider cancellation callback without canceled signal");
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("pending provider fixture was interrupted", error);
        } finally {
            signal.setOnCancelListener(null);
        }
    }

    @Override public boolean onCreate() { return true; }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        TreeChildrenProbe tree = TREE_LISTING.get();
        if (tree != null) ++tree.opens;
        MetadataProbe meta = META.get();
        if (META_URI.equals(uri) && meta != null) meta.contentOpens++;
        MimeProbe mime = MIME.get();
        if (MIME_URI.equals(uri) && mime != null) mime.opens.incrementAndGet();
        Probe probe = ACTIVE.get();
        if (!URI.equals(uri) || probe == null || !probe.mode.equals(mode)
                || !probe.opened.compareAndSet(false, true)) {
            throw new FileNotFoundException("not an active test save");
        }
        try {
            if (probe.shrinkWriteSource != null) {
                try (java.io.RandomAccessFile source = new java.io.RandomAccessFile(probe.shrinkWriteSource, "rw")) {
                    // Force a short source after preflight but before the first provider write.
                    source.setLength(10);
                }
            }
            ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createReliablePipe();
            if ("r".equals(probe.mode)) {
                probe.workerSide = pipe[1];
                probe.importWriter = new FutureTask<>(new java.util.concurrent.Callable<Boolean>() {
                    @Override public Boolean call() throws IOException {
                        boolean fail = probe.importScenario == 1 || probe.importScenario == 9;
                        int length = fail ? 7 : IMPORT_BYTES.length;
                        try {
                            int offset = 0;
                            while (offset < length) {
                                int count = android.system.Os.write(pipe[1].getFileDescriptor(),
                                        IMPORT_BYTES, offset, length - offset);
                                if (count <= 0) throw new IOException("synthetic import writer made no progress");
                                offset += count;
                            }
                        } catch (android.system.ErrnoException | IOException error) {
                            try { pipe[1].closeWithError("synthetic import fixture write failed"); }
                            catch (IOException close) { error.addSuppressed(close); }
                            throw new IOException("synthetic import provider could not write", error);
                        }
                        if (probe.importScenario >= 10) {
                            probe.payloadReady.countDown();
                            try {
                                if (!probe.releaseWriter.await(6, TimeUnit.SECONDS)) {
                                    pipe[1].closeWithError("fixture timed out waiting for the reader");
                                    return Boolean.FALSE;
                                }
                            } catch (InterruptedException error) {
                                Thread.currentThread().interrupt();
                                pipe[1].closeWithError("fixture writer interrupted");
                                throw new IOException("interrupted fixture writer", error);
                            }
                        }
                        if (fail) {
                            pipe[1].closeWithError("synthetic import aborted after prefix");
                        } else {
                            pipe[1].close();
                        }
                        return Boolean.TRUE;
                    }
                });
                Thread writer = new Thread(probe.importWriter, "lutinrs-import-fixture");
                writer.setDaemon(true);
                writer.start();
                if (probe.importScenario >= 10) {
                    // Tiny fixture bytes fit the pipe. Don't let a slow
                    // scheduler test "nothing has arrived" instead of
                    // the intended exact-limit stall.
                    try {
                        if (!probe.payloadReady.await(3, TimeUnit.SECONDS)) {
                            probe.releaseWriter.countDown();
                            pipe[0].close();
                            throw new IOException("fixture payload was not ready");
                        }
                    } catch (InterruptedException error) {
                        Thread.currentThread().interrupt();
                        probe.releaseWriter.countDown();
                        try { pipe[0].close(); } catch (IOException close) { error.addSuppressed(close); }
                        throw new IOException("interrupted before fixture payload", error);
                    }
                }
                return pipe[0];
            }
            probe.workerSide = pipe[0];
            // android.jar is the Java 8 bootclasspath for this test; use an
            // explicit Callable so javac doesn't require LambdaMetafactory.
            probe.reader = new FutureTask<>(new java.util.concurrent.Callable<Receipt>() {
                @Override public Receipt call() throws IOException {
                    return readPipeReceipt(pipe[0]);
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

    private static Receipt readPipeReceipt(ParcelFileDescriptor readSide) throws IOException {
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

    @Override public String getType(Uri uri) {
        MimeProbe probe = MIME.get();
        if (!MIME_URI.equals(uri) || probe == null) {
            return URI.equals(uri) || SLICE_URI.equals(uri) ? "application/octet-stream" : null;
        }
        probe.gets.incrementAndGet();
        switch (probe.scenario) {
            case 0: return "application/vnd.lutinrs+json";
            case 1: return null;
            case 2: return "text/*";
            case 3: return "text/plain; charset=utf-8";
            case 4:
                char[] value = new char[271];
                Arrays.fill(value, 'a');
                return "text/" + new String(value);
            default: throw new IllegalStateException("unknown MIME scenario");
        }
    }
    @Override public Cursor query(Uri uri, String[] projection, android.os.Bundle args,
            android.os.CancellationSignal signal) {
        TreeChildrenProbe tree = TREE_LISTING.get();
        if (!TREE_CHILDREN.equals(uri) || tree == null || tree.scenario != 7) {
            return super.query(uri, projection, args, signal);
        }
        if (signal == null || !Arrays.equals(projection, new String[] {"document_id", "_display_name", "mime_type"})
                || (args != null && !args.isEmpty()) || ++tree.queries != 1) {
            throw new IllegalStateException("unexpected cancellable tree child query");
        }
        java.util.concurrent.CountDownLatch canceled = new java.util.concurrent.CountDownLatch(1);
        signal.setOnCancelListener(new android.os.CancellationSignal.OnCancelListener() {
            @Override public void onCancel() { canceled.countDown(); }
        });
        try {
            announceTreeQuery();
            if (!canceled.await(5, TimeUnit.SECONDS)) {
                throw new IllegalStateException("tree provider did not receive cancellation");
            }
            signal.throwIfCanceled();
            throw new IllegalStateException("tree signal callback without canceled signal");
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("tree provider interrupted", error);
        } finally {
            signal.setOnCancelListener(null);
        }
    }

    @Override public Cursor query(Uri uri, String[] projection, String selection, String[] args, String sortOrder) {
        TreeChildrenProbe tree = TREE_LISTING.get();
        if (TREE_CHILDREN.equals(uri) && tree != null) return fixtureTreeChildren(tree, projection, selection, args, sortOrder);
        final MetadataProbe probe = META.get();
        MimeProbe mime = MIME.get();
        if (MIME_URI.equals(uri) && mime != null) mime.queries.incrementAndGet();
        if (!META_URI.equals(uri) || probe == null || selection != null || args != null
                || sortOrder != null || projection == null || projection.length != 2
                || !"_size".equals(projection[0]) || !"_display_name".equals(projection[1])) {
            throw new UnsupportedOperationException("unexpected fixture metadata query");
        }
        probe.queries++;
        if (probe.scenario == 9) return null;
        String[] columns = probe.scenario == 2 ? new String[] {"_size"}
                : new String[] {"_display_name", "_size"}; // Reverse the requested columns.
        android.database.MatrixCursor rows = new android.database.MatrixCursor(columns) {
            @Override public String getString(int column) {
                if (probe.scenario == 6) throw new IllegalArgumentException("fixture metadata read failed");
                return super.getString(column);
            }
            @Override public void close() {
                super.close();
                probe.closes++;
                if (probe.scenario == 6) throw new IllegalStateException("fixture metadata close also failed");
            }
        };
        switch (probe.scenario) {
            case 0: rows.addRow(new Object[] {"报告🚀.txt", 0L}); break;
            case 1: rows.addRow(new Object[] {null, null}); break;
            case 2: rows.addRow(new Object[] {6L}); break;
            case 3: rows.addRow(new Object[] {"名🚀", null}); break;
            case 4: rows.addRow(new Object[] {4L, 7L}); break;
            case 5:
                rows.addRow(new Object[] {"first", 1L});
                rows.addRow(new Object[] {"extra", 2L});
                break;
            case 6: rows.addRow(new Object[] {"fault", 6L}); break;
            case 7: break;
            case 8: rows.addRow(new Object[] {String.valueOf((char) 0xd800), null}); break;
            case 10: rows.addRow(new Object[] {"known", -1L}); break;
            case 11:
                char[] longName = new char[4200];
                Arrays.fill(longName, 'x');
                rows.addRow(new Object[] {new String(longName), 4500000000L});
                break;
            case 12: rows.addRow(new Object[] {null, 9L}); break;
            case 13: rows.addRow(new Object[] {"🚀", 11L}); break;
            case 14: rows.addRow(new Object[] {"🚀", 0L}); break;
            case 15:
                rows.addRow(new Object[] {"🚀", 3L});
                rows.addRow(new Object[] {"extra", 4L});
                break;
            case 16: rows.addRow(new Object[] {String.valueOf((char) 0xd800), 2L}); break;
            case 17: rows.addRow(new Object[] {"🚀", "bad numeric field"}); break;
            case 18:
            case 19:
            case 20:
                char[] suffix = new char[probe.scenario == 18 ? 128 : 129];
                Arrays.fill(suffix, 'q');
                suffix[suffix.length - 2] = (char) 0xd83d;
                if (probe.scenario != 20) suffix[suffix.length - 1] = (char) 0xde80;
                rows.addRow(new Object[] {new String(suffix), 17L});
                break;
            default: throw new IllegalStateException("unknown metadata scenario");
        }
        return rows;
    }
    @Override public Uri insert(Uri uri, ContentValues values) { throw new UnsupportedOperationException("fixture"); }
    @Override public int delete(Uri uri, String selection, String[] args) { throw new UnsupportedOperationException("fixture"); }
    @Override public int update(Uri uri, ContentValues values, String selection, String[] args) {
        throw new UnsupportedOperationException("fixture");
    }
}
