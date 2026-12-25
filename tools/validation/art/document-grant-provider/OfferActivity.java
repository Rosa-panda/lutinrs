package dev.lutinrs.document.fixture;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;

/** Disposable fixture only. Returns only fixed synthetic data to the CI client. */
public final class OfferActivity extends Activity {
    static final Uri DOCUMENT = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic");
    static final String ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_DOCUMENT";
    static final String IMAGE_ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_METADATA";

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if ("dev.lutinrs.runnable".equals(getCallingPackage())
                && ACTION.equals(getIntent().getAction())) {
            Intent offer = new Intent().setData(DOCUMENT).addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            setResult(RESULT_OK, offer);
        } else if ("dev.lutinrs.runnable".equals(getCallingPackage())
                && IMAGE_ACTION.equals(getIntent().getAction())) {
            Intent offer = new Intent(Intent.ACTION_SEND).setType("image/png")
                    .putExtra(Intent.EXTRA_STREAM, DOCUMENT)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            offer.setClipData(android.content.ClipData.newRawUri("synthetic image metadata", DOCUMENT));
            setResult(RESULT_OK, offer);
        } else {
            setResult(RESULT_CANCELED);
        }
        finish();
    }
}
