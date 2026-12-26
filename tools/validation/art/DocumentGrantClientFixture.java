package dev.lutinrs.runnable;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Non-exported CI-only Activity. Receives an actual cross-package result. */
public final class DocumentGrantClientFixture extends Activity {
    static final Uri DOCUMENT = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic");
    static final Uri IMAGE_HEADER = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-header-image");
    static final Uri IMAGE_FILE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-image-file");
    static final Uri IMAGE_PIPE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-image-pipe");
    static final Uri IMAGE_IDLE_PIPE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-idle-image-pipe");
    static final Uri IMAGE_ERROR_PIPE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-error-image-pipe");
    private static final String TREE_AUTH = "dev.lutinrs.document.fixture.tree";
    private static final Uri TREE_ROOT = android.provider.DocumentsContract.buildTreeDocumentUri(TREE_AUTH, "root");
    private static final Uri TREE_SIBLING = android.provider.DocumentsContract.buildTreeDocumentUri(TREE_AUTH, "sibling");
    private static final Uri TREE_CHILDREN = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(TREE_ROOT, "root");
    private static final Uri SIBLING_CHILDREN = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(TREE_SIBLING, "sibling");
    private static final String[] TREE_COLUMNS = {"document_id", "_display_name", "mime_type"};
    private static CountDownLatch destroyed;
    private static volatile int status;

    static void reset() {
        status = -100;
        destroyed = new CountDownLatch(1);
    }

    static int awaitFinished() throws InterruptedException {
        if (!destroyed.await(12, TimeUnit.SECONDS))
            throw new IllegalStateException("document grant Activity did not finish");
        return status;
    }

    static native int takeDocumentRead(android.content.Context context, Intent data, int resultCode);
    static native int readAndReleaseDocument(android.content.Context context);

    static native int inspectDeliveredImageMetadata(Intent data);
    static native int stageDeliveredImage(android.content.Context context, Intent data, boolean mainProbe, int pipeMode);

    static void requireNoImageGrant(android.content.Context context) {
        checkImageGrant(context, DOCUMENT, false);
    }

    static void requireNoImageHeaderGrant(android.content.Context context) {
        checkImageGrant(context, IMAGE_HEADER, false);
    }

    static void requireNoImageFileGrant(android.content.Context context) {
        checkImageGrant(context, IMAGE_FILE, false);
    }

    static void requireNoImagePipeGrant(android.content.Context context) {
        checkImageGrant(context, IMAGE_PIPE, false);
    }

    static void requireNoIdleImagePipeGrant(android.content.Context context) {
        checkImageGrant(context, IMAGE_IDLE_PIPE, false);
    }

    static void requireNoImageErrorPipeGrant(android.content.Context context) {
        checkImageGrant(context, IMAGE_ERROR_PIPE, false);
    }

    private static void checkImageGrant(android.content.Context context, Uri uri, boolean expectedRead) {
        int pid = android.os.Process.myPid(), uid = android.os.Process.myUid();
        boolean read = context.checkUriPermission(uri, pid, uid, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
        boolean write = context.checkUriPermission(uri, pid, uid, Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
        if (read != expectedRead || write) throw new IllegalStateException("incorrect temporary URI grant scope");
    }

    static native int listGrantedTree(android.content.Context context, Intent data, int resultCode);
    static native int preCancelGrantedTreeFile(android.content.Context context, Intent data, int resultCode);

    private static void requireDeniedTreeQuery(android.content.Context context, Uri uri) {
        checkImageGrant(context, uri, false);
        try (android.database.Cursor ignored = context.getContentResolver().query(uri, TREE_COLUMNS, null, null, null)) {
            throw new IllegalStateException("protected fixture query did not throw SecurityException");
        } catch (SecurityException expected) {
            // Android denied the query before synthetic metadata could be returned.
        }
    }

    static void requireNoTreeGrant(android.content.Context context) {
        requireDeniedTreeQuery(context, TREE_CHILDREN);
        requireDeniedTreeQuery(context, SIBLING_CHILDREN);
    }

    static final int PICKER_CANCEL = 104;
    static final int PICKER_SELECT = 105;
    private static volatile CountDownLatch pickerDone;
    private static volatile int pickerStatus;
    private int pendingPickerCode;

    static native int launchPickerTree(Activity activity, int requestCode);
    static native int checkPickerTree(android.content.Context context, Intent data, int requestCode, int resultCode);

    void beginPicker(int code) {
        pickerStatus = -100;
        pickerDone = new CountDownLatch(1);
        pendingPickerCode = code;
        if (launchPickerTree(this, code) != 0) throw new IllegalStateException("could not launch framework picker");
    }

    static void awaitPicker() throws InterruptedException {
        if (!pickerDone.await(12, TimeUnit.SECONDS) || pickerStatus != 0) {
            throw new IllegalStateException("unexpected tree picker result: " + pickerStatus);
        }
    }

    private static final String PHOTO_OWNER = "dev.lutinrs.photo.fixture";
    private static final int PHOTO_SEED_CODE = 112;
    private static final int PHOTO_CLEAN_CODE = 113;
    private static final int PHOTO_FAVORITE_A_CODE = 114;
    private static volatile long[] photoIds;

    static void resetPhotoOwner() {
        reset();
        photoIds = null;
    }

    static long[] takePhotoIds() {
        long[] captured = photoIds;
        photoIds = null;
        return captured;
    }

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        if (getIntent().getBooleanExtra("pickerTreeFixture", false)) return;
        String photoOwner = getIntent().getStringExtra("photoOwnerFixture");
        if ("seed".equals(photoOwner) || "clean".equals(photoOwner) || "favoriteA".equals(photoOwner)) {
            boolean seed = "seed".equals(photoOwner);
            boolean favoriteA = "favoriteA".equals(photoOwner);
            startActivityForResult(new Intent(PHOTO_OWNER + (seed ? ".SEED" : favoriteA ? ".FAVORITE_A" : ".CLEAN"))
                    .setComponent(new ComponentName(PHOTO_OWNER, PHOTO_OWNER + ".PhotoOwnerActivity")),
                    seed ? PHOTO_SEED_CODE : favoriteA ? PHOTO_FAVORITE_A_CODE : PHOTO_CLEAN_CODE);
            return;
        }
        if (getIntent().getBooleanExtra("treeGrantFixture", false)) {
            startActivityForResult(new Intent("dev.lutinrs.document.fixture.OFFER_SYNTHETIC_TREE")
                    .setComponent(new ComponentName("dev.lutinrs.document.fixture",
                            "dev.lutinrs.document.fixture.OfferActivity")), 44);
            return;
        }
        boolean image = getIntent().getBooleanExtra("imageMetadataFixture", false);
        boolean transfer = getIntent().getBooleanExtra("imageImportFixture", false);
        boolean pipe = getIntent().getBooleanExtra("imagePipeFixture", false);
        boolean idle = getIntent().getBooleanExtra("imageIdlePipeFixture", false);
        boolean cancel = getIntent().getBooleanExtra("imageCancelPipeFixture", false);
        boolean providerError = getIntent().getBooleanExtra("imageErrorPipeFixture", false);
        boolean withoutGrant = getIntent().getBooleanExtra("imageWithoutGrantFixture", false);
        boolean imageHeader = getIntent().getBooleanExtra("imageHeaderFixture", false);
        Intent request = new Intent(imageHeader ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_HEADER_IMAGE"
                : withoutGrant ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_WITHOUT_GRANT"
                : providerError ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_ERROR_IMAGE_PIPE"
                : (idle || cancel) ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IDLE_IMAGE_PIPE"
                : pipe ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_PIPE"
                : transfer ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_IMPORT"
                : image ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_METADATA"
                : "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_DOCUMENT")
                .setComponent(new ComponentName("dev.lutinrs.document.fixture",
                        "dev.lutinrs.document.fixture.OfferActivity"));
        if (imageHeader) requireNoImageHeaderGrant(this);
        else if (providerError) requireNoImageErrorPipeGrant(this);
        else if (idle || cancel) requireNoIdleImagePipeGrant(this);
        else if (pipe) requireNoImagePipeGrant(this);
        else if (transfer || withoutGrant) requireNoImageFileGrant(this);
        else if (image) requireNoImageGrant(this);
        startActivityForResult(request, imageHeader ? 39 : withoutGrant ? 38 : providerError ? 37 : cancel ? 36 : idle ? 35 : pipe ? 34 : transfer ? 33 : image ? 32 : 31);
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        String photoOwner = getIntent().getStringExtra("photoOwnerFixture");
        if ("seed".equals(photoOwner) || "clean".equals(photoOwner) || "favoriteA".equals(photoOwner)) {
            boolean seed = "seed".equals(photoOwner);
            int expected = seed ? PHOTO_SEED_CODE : "favoriteA".equals(photoOwner) ? PHOTO_FAVORITE_A_CODE : PHOTO_CLEAN_CODE;
            long[] ids = data == null ? null : data.getLongArrayExtra("lutinrs.fixture.photo_ids");
            if (requestCode == expected && resultCode == RESULT_OK && data != null
                    && data.getData() == null && data.getClipData() == null
                    && (data.getFlags() & (Intent.FLAG_GRANT_READ_URI_PERMISSION
                    | Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
                    | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)) == 0
                    && (seed ? ids != null && ids.length == 2 && ids[0] > 0
                    && ids[1] > 0 && ids[0] != ids[1] : ids == null)) {
                photoIds = ids;
                status = 0;
            } else {
                status = -103;
            }
            finish();
            return;
        }
        if (getIntent().getBooleanExtra("pickerTreeFixture", false)) {
            CountDownLatch receipt = pickerDone;
            if (receipt == null || pendingPickerCode == 0)
                throw new IllegalStateException("unsolicited picker result");
            int expected = pendingPickerCode;
            pendingPickerCode = 0;
            if (requestCode != expected || (expected == PICKER_CANCEL && resultCode != RESULT_CANCELED)
                    || (expected == PICKER_SELECT && resultCode != RESULT_OK)) {
                pickerStatus = -102;
                receipt.countDown();
                return;
            }
            new Thread(new Runnable() {
                @Override public void run() {
                    try {
                        pickerStatus = checkPickerTree(DocumentGrantClientFixture.this, data, requestCode, resultCode);
                    } catch (Exception failure) {
                        android.util.Log.e("LutinRSPickerTree", "picker result", failure);
                        pickerStatus = -101;
                    } finally {
                        receipt.countDown();
                    }
                }
            }, "lutinrs-picker-tree-worker").start();
            return;
        }
        if (requestCode == 44) {
            new Thread(new Runnable() {
                @Override public void run() {
                    try {
                        if (resultCode != RESULT_OK || data == null || !TREE_ROOT.equals(data.getData())) {
                            throw new IllegalStateException("unexpected temporary tree result");
                        }
                        checkImageGrant(DocumentGrantClientFixture.this, TREE_CHILDREN, true);
                        requireDeniedTreeQuery(DocumentGrantClientFixture.this, SIBLING_CHILDREN);
                        status = listGrantedTree(DocumentGrantClientFixture.this, data, resultCode);
                        if (status == 0) {
                            try {
                                int preCancel = preCancelGrantedTreeFile(DocumentGrantClientFixture.this, data, resultCode);
                                throw new IllegalStateException("pre-cancel did not preserve Android exception: " + preCancel);
                            } catch (android.os.OperationCanceledException expected) {
                                // Android's exact exception survived the worker JNI frame.
                            }
                        }
                    } catch (RuntimeException failure) {
                        android.util.Log.e("LutinRSTreeGrant", "protected tree receipt", failure);
                        status = -120;
                    } finally {
                        runOnUiThread(new Runnable() {
                            @Override public void run() { finish(); }
                        });
                    }
                }
            }, "lutinrs-disposable-tree-probe").start();
        } else if (requestCode == 31) {
            status = takeDocumentRead(this, data, resultCode);
            finish();
        } else if (requestCode == 32) {
            try {
                if (resultCode != RESULT_OK || data == null) {
                    status = -110;
                } else {
                    checkImageGrant(this, DOCUMENT, true);
                    status = inspectDeliveredImageMetadata(data);
                }
            } catch (RuntimeException failure) {
                status = -111;
            } finally {
                finish();
            }
        } else if (requestCode >= 33 && requestCode <= 39) {
            final int pipeMode = requestCode - 33;
            try {
                if (resultCode != RESULT_OK || data == null) throw new IllegalStateException("missing image import result");
                if (pipeMode == 6) {
                    checkImageGrant(this, IMAGE_HEADER, true);
                } else if (pipeMode == 5) {
                    checkImageGrant(this, IMAGE_FILE, false);
                } else {
                    checkImageGrant(this, pipeMode == 4 ? IMAGE_ERROR_PIPE
                            : pipeMode >= 2 ? IMAGE_IDLE_PIPE : pipeMode == 1 ? IMAGE_PIPE : IMAGE_FILE, true);
                }
                if (stageDeliveredImage(this, data, true, pipeMode) != 0) throw new IllegalStateException("provider import admitted UI");
                final Intent delivered = data;
                new Thread(new Runnable() {
                    @Override public void run() {
                        int result;
                        try {
                            result = stageDeliveredImage(DocumentGrantClientFixture.this, delivered, false, pipeMode);
                            if (pipeMode == 5 && result == 0) result = -122; // no exception is a failure
                        } catch (SecurityException denied) {
                            result = pipeMode == 5 ? 0 : -123;
                        } catch (RuntimeException failure) {
                            result = -121;
                        }
                        final int completion = result;
                        runOnUiThread(new Runnable() {
                            @Override public void run() {
                                status = completion;
                                finish();
                            }
                        });
                    }
                }, "fixture-image-worker").start();
            } catch (RuntimeException failure) {
                status = -120;
                finish();
            }
        }
    }

    @Override protected void onDestroy() {
        super.onDestroy();
        if (destroyed != null)
            destroyed.countDown();
    }
}
