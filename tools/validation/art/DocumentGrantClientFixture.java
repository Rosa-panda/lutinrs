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

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        Intent request = new Intent("dev.lutinrs.document.fixture.OFFER_SYNTHETIC_DOCUMENT")
                .setComponent(new ComponentName("dev.lutinrs.document.fixture",
                        "dev.lutinrs.document.fixture.OfferActivity"));
        startActivityForResult(request, 31);
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == 31) {
            status = takeDocumentRead(this, data, resultCode);
            finish();
        }
    }

    @Override protected void onDestroy() {
        super.onDestroy();
        if (destroyed != null)
            destroyed.countDown();
    }
}
