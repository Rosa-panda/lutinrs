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
    static final Uri IMAGE_FILE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-image-file");
    static final String IMAGE_IMPORT_ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_IMPORT";
    static final Uri IMAGE_PIPE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-image-pipe");
    static final String IMAGE_PIPE_ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_PIPE";
    static final Uri IMAGE_IDLE_PIPE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-idle-image-pipe");
    static final String IMAGE_IDLE_PIPE_ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IDLE_IMAGE_PIPE";
    static final Uri IMAGE_ERROR_PIPE = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-error-image-pipe");
    static final Uri IMAGE_HEADER = Uri.parse("content://dev.lutinrs.document.fixture.provider/synthetic-header-image");
    static final String IMAGE_HEADER_ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_HEADER_IMAGE";
    static final String IMAGE_ERROR_PIPE_ACTION = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_ERROR_IMAGE_PIPE";

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if ("dev.lutinrs.runnable".equals(getCallingPackage())
                && "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_TREE".equals(getIntent().getAction())) {
            Uri root = android.provider.DocumentsContract.buildTreeDocumentUri("dev.lutinrs.document.fixture.tree", "root");
            setResult(RESULT_OK, new Intent().setData(root).addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION));
        } else if ("dev.lutinrs.runnable".equals(getCallingPackage())
                && ACTION.equals(getIntent().getAction())) {
            Intent offer = new Intent().setData(DOCUMENT).addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            setResult(RESULT_OK, offer);
        } else if ("dev.lutinrs.runnable".equals(getCallingPackage())
                && (IMAGE_ACTION.equals(getIntent().getAction())
                    || IMAGE_IMPORT_ACTION.equals(getIntent().getAction())
                    || IMAGE_PIPE_ACTION.equals(getIntent().getAction())
                    || IMAGE_IDLE_PIPE_ACTION.equals(getIntent().getAction())
                    || IMAGE_ERROR_PIPE_ACTION.equals(getIntent().getAction())
                    || IMAGE_HEADER_ACTION.equals(getIntent().getAction())
                    || "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_WITHOUT_GRANT".equals(getIntent().getAction()))) {
            final boolean withoutGrant = "dev.lutinrs.document.fixture.OFFER_SYNTHETIC_IMAGE_WITHOUT_GRANT".equals(getIntent().getAction());
            Uri image = IMAGE_HEADER_ACTION.equals(getIntent().getAction()) ? IMAGE_HEADER
                    : IMAGE_ERROR_PIPE_ACTION.equals(getIntent().getAction()) ? IMAGE_ERROR_PIPE
                    : IMAGE_IDLE_PIPE_ACTION.equals(getIntent().getAction()) ? IMAGE_IDLE_PIPE
                    : IMAGE_PIPE_ACTION.equals(getIntent().getAction()) ? IMAGE_PIPE
                    : (withoutGrant || IMAGE_IMPORT_ACTION.equals(getIntent().getAction())) ? IMAGE_FILE : DOCUMENT;
            Intent offer = new Intent(Intent.ACTION_SEND).setType("image/png")
                    .putExtra(Intent.EXTRA_STREAM, image);
            if (!withoutGrant) offer.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            offer.setClipData(android.content.ClipData.newRawUri("synthetic image metadata", image));
            setResult(RESULT_OK, offer);
        } else {
            setResult(RESULT_CANCELED);
        }
        finish();
    }
}
