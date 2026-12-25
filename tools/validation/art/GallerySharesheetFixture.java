package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.util.Base64;
import android.view.KeyEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;

/** Disposable API 35 system UI acceptance. Never choose an arbitrary sharesheet target. */
final class GallerySharesheetFixture {
    private static final String LABEL = "LutinRS Disposable GIF Recipient";
    private static final String RECIPIENT = "dev.lutinrs.document.fixture";
    private static final String RESOLVER = "com.android.intentresolver";
    private static final String GOOGLE_RESOLVER = "com.google.android.intentresolver";
    private static final String NAME = "lutinrs-chooser-fixture.gif";
    private static final String ALBUM = "Pictures/LutinRS Chooser CI/";
    private static final byte[] GIF = Base64.decode("R0lGODlhBAADAIEAAP8AAAAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwECAAAh+QQEDAAAACwAAAAABAADAAAICAABCBxIUGBAACH5BA0WAAIALAEAAQABAAEAgf8AAAAA/wAAAAAAAAgEAAMEBAAh+QQFIgACACwDAAIAAQABAIH/AAAA/wAAAAAAAAAIBAADBAQAOw==", Base64.DEFAULT);
    private static native int publishGif(Context context, byte[] gif, int length, byte[] output);
    private static native int offerGif(Activity activity, boolean last);
    private static native void clearGifReceipt();

    private GallerySharesheetFixture() {}

    static void run(Instrumentation owner) throws Exception {
        Context context = owner.getTargetContext();
        UiAutomation automation = owner.getUiAutomation();
        if (automation == null) throw new IllegalStateException("system chooser requires UiAutomation");
        Activity foreground = null;
        Uri owned = null;
        try {
            foreground = owner.startActivitySync(new Intent(context, AudioFocusFixtureActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            awaitPackage(automation, context.getPackageName());
            byte[] output = new byte[16384];
            int count = publishGif(context, GIF, GIF.length, output);
            if (count <= 0) throw new IllegalStateException("could not create disposable GIF, status " + count);
            owned = Uri.parse(new String(output, 0, count, StandardCharsets.UTF_8));
            if (!owned.toString().matches("content://media/external_primary/images/media/[1-9][0-9]*"))
                throw new IllegalStateException("unexpected gallery fixture item URI");
            verifySoleSavedRow(context, owned);

            final Activity sender = foreground;
            final Uri item = owned;
            owner.runOnMainSync(new Runnable() {
                @Override public void run() {
                    Intent baseline = new Intent("dev.lutinrs.document.fixture.GIF_BASELINE")
                            .setComponent(new ComponentName(RECIPIENT, RECIPIENT + ".GifReceiverActivity"))
                            .putExtra("fixture_uri_text", item.toString());
                    // Baseline is a plain string extra. No URI or ClipData grant.
                    sender.startActivity(baseline);
                }
            });
            String denial = awaitReceipt(automation, "DENIED", owned);
            int recipientUid = Integer.parseInt(denial.split(" ")[1]);
            if (recipientUid == Process.myUid()) throw new IllegalStateException("fixture was not cross-UID");
            awaitPackage(automation, context.getPackageName());

            offer(owner, foreground, false);
            awaitPackage(automation, RESOLVER);
            long down = SystemClock.uptimeMillis();
            if (!automation.injectInputEvent(new KeyEvent(down, down, KeyEvent.ACTION_DOWN,
                    KeyEvent.KEYCODE_BACK, 0), true)
                    || !automation.injectInputEvent(new KeyEvent(down, SystemClock.uptimeMillis(),
                        KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BACK, 0), true))
                throw new IllegalStateException("could not dismiss disposable sharesheet");
            awaitPackage(automation, context.getPackageName());
            if (findReceipt(automation, "DELIVERED", owned) != null)
                throw new IllegalStateException("a canceled chooser delivered the GIF");
            verifySoleSavedRow(context, owned);

            offer(owner, foreground, true);
            awaitPackage(automation, RESOLVER);
            clickOnlyFixtureTarget(automation);
            String delivered = awaitReceipt(automation, "DELIVERED", owned);
            if (!delivered.equals("DELIVERED " + recipientUid + " " + owned + " image/gif exact-bytes"))
                throw new IllegalStateException("unexpected receiving UID or payload receipt");
            verifySoleSavedRow(context, owned);
        } finally {
            clearGifReceipt();
            try {
                if (owned != null && context.getContentResolver().delete(owned, null, null) != 1)
                    throw new IllegalStateException("failed to remove exact disposable image");
            } finally {
                if (foreground != null) {
                    final Activity cleanup = foreground;
                    owner.runOnMainSync(new Runnable() {
                        @Override public void run() { cleanup.finish(); }
                    });
                }
            }
        }
    }

    private static void offer(Instrumentation owner, final Activity activity, final boolean last) {
        final int[] status = {-1};
        owner.runOnMainSync(new Runnable() {
            @Override public void run() { status[0] = offerGif(activity, last); }
        });
        if (status[0] != 0) throw new IllegalStateException("production gallery chooser rejected receipt " + status[0]);
    }

    private static void verifySoleSavedRow(Context context, Uri uri) throws IOException {
        ContentResolver resolver = context.getContentResolver();
        long id = android.content.ContentUris.parseId(uri);
        try (Cursor row = resolver.query(MediaStore.Images.Media.getContentUri("external_primary"),
                new String[] {"_id", "is_pending", "mime_type"}, "relative_path=? AND _display_name=?",
                new String[] {ALBUM, NAME}, null)) {
            if (row == null || !row.moveToFirst() || row.getLong(0) != id || row.getInt(1) != 0
                    || !"image/gif".equals(row.getString(2)) || row.moveToNext())
                throw new IllegalStateException("saved GIF was duplicated, changed or unpublished");
        }
        try (InputStream stream = resolver.openInputStream(uri)) {
            if (stream == null) throw new IOException("saved GIF could not be opened");
            for (byte expected : GIF)
                if (stream.read() != (expected & 255)) throw new IllegalStateException("saved GIF bytes changed");
            if (stream.read() != -1) throw new IllegalStateException("saved GIF gained trailing bytes");
        }
    }

    private static void awaitPackage(UiAutomation automation, String expected) {
        long deadline = SystemClock.uptimeMillis() + 9000;
        while (SystemClock.uptimeMillis() < deadline) {
            AccessibilityNodeInfo root = automation.getRootInActiveWindow();
            if (root != null && (RESOLVER.equals(expected)
                    ? isResolver(root.getPackageName()) : eq(expected, root.getPackageName()))) return;
            SystemClock.sleep(100);
        }
        throw new IllegalStateException("active window did not become " + expected);
    }

    private static void clickOnlyFixtureTarget(UiAutomation automation) {
        long deadline = SystemClock.uptimeMillis() + 9000;
        while (SystemClock.uptimeMillis() < deadline) {
            AccessibilityNodeInfo root = automation.getRootInActiveWindow();
            if (root != null && isResolver(root.getPackageName())) {
                for (AccessibilityNodeInfo match : root.findAccessibilityNodeInfosByText(LABEL)) {
                    if (!eq(LABEL, match.getText()) && !eq(LABEL, match.getContentDescription())) continue;
                    for (AccessibilityNodeInfo node = match; node != null; node = node.getParent()) {
                        if (!isResolver(node.getPackageName())) break;
                        if (node.isVisibleToUser() && node.isClickable()
                                && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return;
                    }
                }
                scrollResolver(root, 0);
            }
            SystemClock.sleep(200);
        }
        throw new IllegalStateException("unique fixture target not available in the system chooser");
    }

    private static boolean scrollResolver(AccessibilityNodeInfo node, int depth) {
        if (depth > 8 || !isResolver(node.getPackageName())) return false;
        for (int i = 0; i < node.getChildCount(); ++i) {
            AccessibilityNodeInfo child = node.getChild(i);
            if (child != null && scrollResolver(child, depth + 1)) return true;
        }
        return node.isScrollable() && node.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD);
    }

    private static boolean isResolver(CharSequence name) {
        return eq(RESOLVER, name) || eq(GOOGLE_RESOLVER, name);
    }

    private static boolean eq(String expected, CharSequence actual) {
        return actual != null && expected.contentEquals(actual);
    }

    private static String awaitReceipt(UiAutomation automation, String status, Uri uri) throws IOException {
        long deadline = SystemClock.uptimeMillis() + 9000;
        while (SystemClock.uptimeMillis() < deadline) {
            String value = findReceipt(automation, status, uri);
            if (value != null) return value;
            SystemClock.sleep(120);
        }
        throw new IllegalStateException("fixture did not issue expected " + status + " receipt");
    }

    private static String findReceipt(UiAutomation automation, String status, Uri uri) throws IOException {
        ParcelFileDescriptor log = automation.executeShellCommand("logcat -d -v raw -t 1500 -s LutinRSGifReceiver:I");
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(
                new ParcelFileDescriptor.AutoCloseInputStream(log), StandardCharsets.UTF_8))) {
            for (int i = 0; i < 128; ++i) {
                String line = reader.readLine();
                if (line == null) return null;
                String[] parts = line.split(" ");
                if (parts.length >= 3 && status.equals(parts[0]) && uri.toString().equals(parts[2])) return line;
                if (line.startsWith("RECEIVER_ERROR ")) throw new IllegalStateException(line);
            }
            throw new IOException("too many fixture log receipts");
        }
    }
}
