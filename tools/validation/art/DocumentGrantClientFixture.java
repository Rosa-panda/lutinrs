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

    static void requireNoImageGrant(android.content.Context context) {
        checkImageGrant(context, false);
    }

    private static void checkImageGrant(android.content.Context context, boolean expectedRead) {
        int pid = android.os.Process.myPid(), uid = android.os.Process.myUid();
        boolean read = context.checkUriPermission(DOCUMENT, pid, uid, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
        boolean write = context.checkUriPermission(DOCUMENT, pid, uid, Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
        if (read != expectedRead || write) throw new IllegalStateException("incorrect temporary URI grant scope");
    }

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        boolean image = getIntent().getBooleanExtra("imageMetadataFixture", false);
        Intent request = new Intent(image ? "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_METADATA"
                : "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_DOCUMENT")
                .setComponent(new ComponentName("dev.lutinrs.document.fixture",
                        "dev.lutinrs.document.fixture.OfferActivity"));
        if (image) requireNoImageGrant(this);
        startActivityForResult(request, image ? 32 : 31);
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == 31) {
            status = takeDocumentRead(this, data, resultCode);
            finish();
        } else if (requestCode == 32) {
            try {
                if (resultCode != RESULT_OK || data == null) {
                    status = -110;
                } else {
                    checkImageGrant(this, true);
                    status = inspectDeliveredImageMetadata(data);
                }
            } catch (RuntimeException failure) {
                status = -111;
            } finally {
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
