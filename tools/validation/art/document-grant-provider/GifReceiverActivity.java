package dev.lutinrs.document.fixture;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Bundle;
import android.os.Process;
import android.util.Base64;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/** Synthetic lab receiver for the real system Sharesheet, without media permissions. */
public final class GifReceiverActivity extends Activity {
    private static final String TAG = "LutinRSGifReceiver";
    private static final String BASELINE = "dev.lutinrs.document.fixture.GIF_BASELINE";
    private static final String EXPECTED = "R0lGODlhBAADAIEAAP8AAAAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwECAAAh+QQEDAAAACwAAAAABAADAAAICAABCBxIUGBAACH5BA0WAAIALAEAAQABAAEAgf8AAAAA/wAAAAAAAAgEAAMEBAAh+QQFIgACACwDAAIAAQABAIH/AAAA/wAAAAAAAAAIBAADBAQAOw==";

    private static boolean testImageUri(Uri uri) {
        return uri != null && uri.toString().matches("content://media/external_primary/images/media/[1-9][0-9]*");
    }

    private byte[] readFixture(Uri uri) throws IOException {
        try (InputStream stream = getContentResolver().openInputStream(uri)) {
            if (stream == null) throw new IOException("no fixture stream");
            ByteArrayOutputStream output = new ByteArrayOutputStream();
            byte[] buffer = new byte[64];
            int count;
            while ((count = stream.read(buffer)) >= 0) {
                if (count == 0 || output.size() + count > 512) throw new IOException("fixture byte budget exceeded");
                output.write(buffer, 0, count);
            }
            return output.toByteArray();
        }
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (!"ranchu".equals(android.os.Build.HARDWARE) && !"goldfish".equals(android.os.Build.HARDWARE)) {
            finish();
            return;
        }
        Intent intent = getIntent();
        int uid = Process.myUid();
        int pid = Process.myPid();
        try {
            if (BASELINE.equals(intent.getAction())) {
                String text = intent.getStringExtra("fixture_uri_text");
                Uri uri = text == null ? null : Uri.parse(text);
                if (!testImageUri(uri)) throw new IllegalStateException("bad baseline URI");
                if (checkUriPermission(uri, pid, uid, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        != PackageManager.PERMISSION_DENIED)
                    throw new IllegalStateException("unexpected pre-existing temporary URI grant");
                try {
                    readFixture(uri);
                    throw new IllegalStateException("receiver could read before chooser grant");
                } catch (SecurityException expected) {
                    Log.i(TAG, "DENIED " + uid + " " + uri);
                }
                return;
            }
            if (!Intent.ACTION_SEND.equals(intent.getAction()) || !"image/gif".equals(intent.getType()))
                throw new IllegalStateException("wrong receiver action or MIME");
            Uri uri = intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri.class);
            ClipData clip = intent.getClipData();
            int mask = Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                    | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION;
            if (!testImageUri(uri) || clip == null || clip.getItemCount() != 1
                    || !uri.equals(clip.getItemAt(0).getUri())
                    || (intent.getFlags() & mask) != Intent.FLAG_GRANT_READ_URI_PERMISSION
                    || checkUriPermission(uri, pid, uid, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        != PackageManager.PERMISSION_GRANTED
                    || checkUriPermission(uri, pid, uid, Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                        != PackageManager.PERMISSION_DENIED)
                throw new IllegalStateException("wrong receiver grant, ClipData or URI");
            if (!EXPECTED.equals(Base64.encodeToString(readFixture(uri), Base64.NO_WRAP)))
                throw new IllegalStateException("receiver did not read the exact synthetic GIF");
            Log.i(TAG, "DELIVERED " + uid + " " + uri + " image/gif exact-bytes");
        } catch (Exception failure) {
            Log.e(TAG, "RECEIVER_ERROR " + failure.getClass().getSimpleName());
        } finally {
            finish();
        }
    }
}
