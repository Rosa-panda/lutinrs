package dev.lutinrs.runnable;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Activity;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Rect;
import android.os.Build;
import android.os.SystemClock;
import android.view.accessibility.AccessibilityNodeInfo;
import java.util.ArrayList;
import java.util.List;

/** Drives only the pinned API 35 CI permission picker and its two synthetic color tiles. */
final class PhotoReselectionFixture {
    private static final int RED = 0xffb92332;
    private static final int BLUE = 0xff2478cb;
    private static final String IMAGE = "android.permission.READ_MEDIA_IMAGES";
    private static final String PARTIAL = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED";

    private PhotoReselectionFixture() {}
    private static native int request(Activity activity, int number);
    private static native int stage();
    private static native int readVisualSnapshot(Context context);
    private static native int visibleRustIds(Context context, long first, long second);
    static native int rememberMediaGeneration(Context context, int stage);
    private static native int visibleRustChanges(Context context, long first, long second, boolean later);
    static native void clearMediaGenerations();

    private static native int readListedFixture(Context context, long id, byte[] reference, int length);
    private static native int preCancelListedOpen(Context context, long id);
    private static native boolean takeListedOpenCancellationReceipt();

    private static void checkPreCancelledOpen(Context context, long id) {
        try {
            int status = preCancelListedOpen(context, id);
            throw new IllegalStateException("pre-cancelled media open did not throw: " + status);
        } catch (android.os.OperationCanceledException expected) {
            if (!takeListedOpenCancellationReceipt())
                throw new IllegalStateException("Rust did not observe original open cancellation before its byte callback");
        }
    }

    private static native int readListedIndexedSize(Context context, long id, long bytes, long width, long height);

    private static void checkIndexedSize(Context context, long id) {
        android.net.Uri collection = android.provider.MediaStore.Images.Media.getContentUri(
                android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY);
        android.net.Uri item = android.content.ContentUris.withAppendedId(collection, id);
        String[] projection = {
            android.provider.MediaStore.MediaColumns.SIZE,
            android.provider.MediaStore.MediaColumns.WIDTH,
            android.provider.MediaStore.MediaColumns.HEIGHT
        };
        try (android.database.Cursor cursor = context.getContentResolver().query(
                item, projection, null, null, null)) {
            if (cursor == null || !cursor.moveToFirst())
                throw new IllegalStateException("SDK indexed-size fixture has no row");
            long[] expected = new long[3];
            for (int i = 0; i < expected.length; i++) {
                int column = cursor.getColumnIndexOrThrow(projection[i]);
                if (cursor.isNull(column)) {
                    expected[i] = -1;
                } else {
                    if (cursor.getType(column) != android.database.Cursor.FIELD_TYPE_INTEGER)
                        throw new IllegalStateException("SDK indexed-size fixture field is not numeric");
                    expected[i] = cursor.getLong(column);
                    if (expected[i] < 0)
                        throw new IllegalStateException("SDK indexed-size fixture field is negative");
                }
            }
            if (expected[0] <= 0 || cursor.moveToNext())
                throw new IllegalStateException("SDK fixture size/row count is wrong");
            int status = readListedIndexedSize(context, id, expected[0], expected[1], expected[2]);
            if (status != 0)
                throw new IllegalStateException("Rust indexed size differs from the SDK row: " + status);
        }
    }

    private static native int readListedThumbnail(Context context, long id, int width, int height, int argb);
    private static native int preCancelThumbnail(Context context, long id);
    private static native boolean takeThumbnailCancellationReceipt();

    private static void checkPreCancelledThumbnail(Context context, long id) {
        try {
            int status = preCancelThumbnail(context, id);
            throw new IllegalStateException("pre-cancel did not throw Android's original exception: " + status);
        } catch (android.os.OperationCanceledException expected) {
            if (!takeThumbnailCancellationReceipt())
                throw new IllegalStateException("Rust did not observe pre-cancel without entering its pixel callback");
        }
    }


    private static void checkListedThumbnail(Context context, long id, int expectedColor) {
        android.net.Uri collection = android.provider.MediaStore.Images.Media.getContentUri(
                android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY);
        android.net.Uri item = android.content.ContentUris.withAppendedId(collection, id);
        try {
            Bitmap reference = context.getContentResolver().loadThumbnail(item, new android.util.Size(16, 16), null);
            try {
                int width = reference.getWidth();
                int height = reference.getHeight();
                int pixel = reference.getPixel(width / 2, height / 2);
                android.graphics.ColorSpace space = reference.getColorSpace();
                String sample = "source=0x" + Integer.toHexString(expectedColor)
                        + " preview=0x" + Integer.toHexString(pixel)
                        + " " + width + "x" + height + " " + space;
                android.util.Log.i("LutinrsPhotoFixture", "Synthetic thumbnail " + sample);
                // A platform preview may be JPEG-compressed. Only the fixture identity
                // permits tolerance; Rust's comparison with this actual SDK sample is exact.
                if ((pixel >>> 24) != 255 || space == null || !space.isSrgb()
                        || !closeColor(pixel, expectedColor)) {
                    throw new IllegalStateException("SDK thumbnail did not match fixture identity: " + sample);
                }
                int status = readListedThumbnail(context, id, width, height, pixel);
                if (status != 0)
                    throw new IllegalStateException("listed Rust preview differs from SDK: " + status);
            } finally {
                reference.recycle();
            }
        } catch (java.io.IOException failure) {
            throw new IllegalStateException("SDK fixture thumbnail failed", failure);
        }
    }


    private static void checkListedFixture(Context context, long id) {
        android.net.Uri collection = android.provider.MediaStore.Images.Media.getContentUri(
                android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY);
        android.net.Uri item = android.content.ContentUris.withAppendedId(collection, id);
        try (java.io.InputStream stream = context.getContentResolver().openInputStream(item)) {
            if (stream == null) throw new IllegalStateException("no SDK stream for fixture");
            byte[] bytes = new byte[4097];
            int length = 0;
            while (length < bytes.length) {
                int count = stream.read(bytes, length, bytes.length - length);
                if (count < 0) break;
                if (count == 0) throw new IllegalStateException("SDK stream did not advance");
                length += count;
            }
            if (length < 8 || length >= bytes.length || (bytes[0] & 0xff) != 0x89
                    || bytes[1] != 0x50 || bytes[2] != 0x4e || bytes[3] != 0x47) {
                throw new IllegalStateException("not a bounded PNG fixture");
            }
            int status = readListedFixture(context, id, bytes, length);
            if (status != 0)
                throw new IllegalStateException("listed Rust slice differs from SDK: " + status);
        } catch (java.io.IOException failure) {
            throw new IllegalStateException("SDK fixture read failed", failure);
        }
    }


    private static boolean isPermissionController(String pkg) {
        return "com.android.permissioncontroller".equals(pkg) || "com.google.android.permissioncontroller".equals(pkg);
    }

    private static boolean isPicker(String pkg) {
        return "com.android.providers.media.module".equals(pkg) || "com.google.android.providers.media.module".equals(pkg)
                || "com.android.providers.media".equals(pkg) || "com.google.android.providers.media".equals(pkg);
    }

    private static String packageOf(AccessibilityNodeInfo root) {
        return root == null || root.getPackageName() == null ? "" : root.getPackageName().toString();
    }

    private static void flatten(AccessibilityNodeInfo n, int depth, int[] budget, List<AccessibilityNodeInfo> out) {
        if (n == null || depth > 24 || budget[0] <= 0) return;
        budget[0]--;
        if (n.isVisibleToUser()) out.add(n);
        for (int i = 0; i < n.getChildCount() && budget[0] > 0; i++) flatten(n.getChild(i), depth + 1, budget, out);
    }

    private static List<AccessibilityNodeInfo> nodes(AccessibilityNodeInfo root) {
        List<AccessibilityNodeInfo> out = new ArrayList<>();
        flatten(root, 0, new int[] {430}, out);
        return out;
    }

    private static boolean label(AccessibilityNodeInfo node, String value) {
        return node.getText() != null && value.equalsIgnoreCase(node.getText().toString());
    }

    private static boolean resource(AccessibilityNodeInfo node, String name) {
        return node.getViewIdResourceName() != null && node.getViewIdResourceName().endsWith(":id/" + name);
    }

    private static boolean click(AccessibilityNodeInfo node) {
        return node.isEnabled() && node.isClickable() && node.performAction(AccessibilityNodeInfo.ACTION_CLICK);
    }

    private static void awaitPicker(UiAutomation ui, boolean allowPermissionButton) throws InterruptedException {
        long end = SystemClock.uptimeMillis() + 9000;
        boolean selected = false;
        do {
            AccessibilityNodeInfo root = ui.getRootInActiveWindow();
            String pkg = packageOf(root);
            if (isPicker(pkg)) return;
            if (allowPermissionButton && !selected && isPermissionController(pkg)) {
                List<AccessibilityNodeInfo> candidates = new ArrayList<>();
                for (AccessibilityNodeInfo n : nodes(root)) {
                    if (n.isClickable() && n.isEnabled() && (resource(n, "permission_allow_selected_button")
                            || label(n, "Select photos and videos") || label(n, "Select photos"))) candidates.add(n);
                }
                if (candidates.size() == 1) selected = click(candidates.get(0));
            }
            Thread.sleep(100);
        } while (SystemClock.uptimeMillis() < end);
        throw new IllegalStateException("selected-media system picker did not open; foreground="
                + packageOf(ui.getRootInActiveWindow()));
    }

    private static boolean closeColor(int rgb, int expected) {
        for (int shift : new int[] {0, 8, 16}) {
            if (Math.abs(((rgb >> shift) & 255) - ((expected >> shift) & 255)) > 28) return false;
        }
        return true;
    }

    private static boolean matchesTile(Bitmap frame, Rect rect, int color) {
        if (rect.width() < 40 || rect.height() < 40 || rect.width() > 800 || rect.height() > 800
                || rect.left < 0 || rect.top < 0 || rect.right > frame.getWidth() || rect.bottom > frame.getHeight())
            return false;
        int good = 0;
        for (int y = 3; y <= 7; y += 2) for (int x = 3; x <= 7; x += 2) {
            int sample = frame.getPixel(rect.left + rect.width() * x / 10,
                    rect.top + rect.height() * y / 10);
            if (closeColor(sample, color)) good++;
        }
        return good >= 8;
    }

    private static void selectFixedTile(UiAutomation ui, int color) throws InterruptedException {
        long end = SystemClock.uptimeMillis() + 9000;
        do {
            AccessibilityNodeInfo root = ui.getRootInActiveWindow();
            String pkg = packageOf(root);
            if (isPicker(pkg)) {
                Bitmap shot = ui.takeScreenshot();
                if (shot != null) {
                    Bitmap frame = shot;
                    try {
                        if (shot.getConfig() == Bitmap.Config.HARDWARE) {
                            frame = shot.copy(Bitmap.Config.ARGB_8888, false);
                            if (frame == null) throw new IllegalStateException("picker screenshot could not be read");
                        }
                        AccessibilityNodeInfo target = null;
                        boolean ambiguous = false;
                        for (AccessibilityNodeInfo n : nodes(root)) {
                            if (!pkg.equals(packageOf(n))) continue;
                            CharSequence desc = n.getContentDescription();
                            boolean tile = resource(n, "icon_thumbnail") || (n.isClickable() && desc != null
                                    && desc.toString().startsWith("Photo"));
                            if (!tile) continue;
                            Rect bounds = new Rect();
                            n.getBoundsInScreen(bounds);
                            if (!matchesTile(frame, bounds, color)) continue;
                            AccessibilityNodeInfo action = n;
                            for (int level = 0; action != null && !action.isClickable() && level < 3; level++)
                                action = action.getParent();
                            if (action == null || !action.isClickable() || !pkg.equals(packageOf(action))) continue;
                            if (target == null) target = action;
                            else if (!target.equals(action)) ambiguous = true;
                        }
                        if (!ambiguous && target != null && pkg.equals(packageOf(ui.getRootInActiveWindow()))
                                && click(target)) return;
                    } finally {
                        if (frame != null && frame != shot) frame.recycle();
                        shot.recycle();
                    }
                }
            }
            Thread.sleep(100);
        } while (SystemClock.uptimeMillis() < end);
        throw new IllegalStateException("could not identify one synthetic picker tile");
    }

    private static void confirm(UiAutomation ui, int phase) throws InterruptedException {
        long end = SystemClock.uptimeMillis() + 7000;
        do {
            AccessibilityNodeInfo root = ui.getRootInActiveWindow();
            if (isPicker(packageOf(root))) {
                List<AccessibilityNodeInfo> buttons = new ArrayList<>();
                for (AccessibilityNodeInfo n : nodes(root)) {
                    // Never select the generic permission-controller full-access button.
                    boolean expectedCount = label(n, "Allow (1)") || label(n, "Add (1)")
                            || (phase == 2 && (label(n, "Allow (2)") || label(n, "Add (2)")));
                    if (n.isClickable() && n.isEnabled() && expectedCount) buttons.add(n);
                }
                if (buttons.size() == 1 && click(buttons.get(0))) return;
            }
            Thread.sleep(100);
        } while (SystemClock.uptimeMillis() < end);
        throw new IllegalStateException("picker confirmation with expected count not found");
    }

    static int visibleIds(Context context, long[] ids) {
        String id = android.provider.MediaStore.Images.Media._ID;
        android.net.Uri uri = android.provider.MediaStore.Images.Media.getContentUri(
                android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY);
        int bits = 0;
        // This is the ordinary readable set, not MediaStore's latest-selection-only option.
        try (android.database.Cursor cursor = context.getContentResolver().query(uri,
                new String[] {id}, id + " IN (?, ?)", new String[] {Long.toString(ids[0]), Long.toString(ids[1])}, null)) {
            if (cursor == null) throw new IllegalStateException("ordinary fixture query returned no cursor");
            while (cursor.moveToNext()) {
                long value = cursor.getLong(0);
                int bit = value == ids[0] ? 1 : value == ids[1] ? 2 : 0;
                if (bit == 0 || (bits & bit) != 0) throw new IllegalStateException("invalid fixture row");
                bits |= bit;
            }
        }
        return bits;
    }

    private static void requirePartial(Context context) {
        if (context.checkSelfPermission(IMAGE) != android.content.pm.PackageManager.PERMISSION_DENIED
                || context.checkSelfPermission(PARTIAL) != android.content.pm.PackageManager.PERMISSION_GRANTED
                || readVisualSnapshot(context) != 1)
            throw new IllegalStateException("live image scope is not partial in Android and Rust");
    }

    interface FavoriteA { void update() throws InterruptedException; }

    private static long itemGeneration(Context context, long id) {
        android.net.Uri collection = android.provider.MediaStore.Images.Media.getContentUri(
                android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY);
        android.net.Uri item = android.content.ContentUris.withAppendedId(collection, id);
        String field = android.provider.MediaStore.MediaColumns.GENERATION_MODIFIED;
        try (android.database.Cursor cursor = context.getContentResolver().query(
                item, new String[]{field}, null, null, null)) {
            if (cursor == null || !cursor.moveToFirst() || cursor.getType(0) != android.database.Cursor.FIELD_TYPE_INTEGER)
                throw new IllegalStateException("SDK fixture generation missing");
            long value = cursor.getLong(0);
            if (value < 0 || cursor.moveToNext()) throw new IllegalStateException("invalid SDK fixture generation");
            return value;
        }
    }

    static void run(Instrumentation runner, Context context, long[] ids, FavoriteA favoriteA)
            throws InterruptedException {
        // The shell runner validates emulator identity before launching instrumentation.
        if (Build.VERSION.SDK_INT != 35) throw new IllegalStateException("requires the API 35 fixture");
        if (context.checkSelfPermission(IMAGE) != android.content.pm.PackageManager.PERMISSION_DENIED
                || context.checkSelfPermission(PARTIAL) != android.content.pm.PackageManager.PERMISSION_DENIED
                || readVisualSnapshot(context) != 0)
            throw new IllegalStateException("permission fixture did not start ungranted in Android and Rust");
        if (visibleIds(context, ids) != 0 || visibleRustIds(context, ids[0], ids[1]) != 0)
            throw new IllegalStateException("fixture rows visible before selection");
        int ungrantedChanges = visibleRustChanges(context, ids[0], ids[1], false);
        if (ungrantedChanges != 0)
            throw new IllegalStateException("generation window exposed ungranted fixtures: " + ungrantedChanges);
        final Activity activity = runner.startActivitySync(new android.content.Intent()
                .setClassName(context, "dev.lutinrs.runnable.CloudPermissionActivity")
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
        UiAutomation ui = runner.getUiAutomation();
        if (ui == null) throw new IllegalStateException("picker UI driver unavailable");
        AccessibilityServiceInfo config = ui.getServiceInfo();
        if (config == null) throw new IllegalStateException("picker accessibility configuration unavailable");
        int original = config.flags;
        config.flags |= AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
        ui.setServiceInfo(config);
        try {
            for (int i = 1; i <= 2; i++) {
                final int phase = i;
                long newerLower = -1;
                String volume = android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY;
                if (i == 2) {
                    newerLower = android.provider.MediaStore.getGeneration(context, volume);
                    if (rememberMediaGeneration(context, 2) != 0)
                        throw new IllegalStateException("Rust later lower bound missing");
                }
                final int[] launch = {-1};
                runner.runOnMainSync(new Runnable() {
                    @Override public void run() { launch[0] = request(activity, phase); }
                });
                if (launch[0] != 0) throw new IllegalStateException("Rust request " + i + " failed: " + launch[0]);
                awaitPicker(ui, true);
                selectFixedTile(ui, i == 1 ? RED : BLUE);
                confirm(ui, phase);
                long end = SystemClock.uptimeMillis() + 8000;
                int waiting = 2 * i - 1;
                while (stage() == waiting && SystemClock.uptimeMillis() < end) Thread.sleep(40);
                if (stage() != 2 * i) throw new IllegalStateException("unexpected Rust permission callback: " + stage());
                requirePartial(context);
                int expected = i == 1 ? 1 : 3;
                if (visibleIds(context, ids) != expected)
                    throw new IllegalStateException("ordinary media IDs did not match confirmed selection " + i);
                int fromRust = visibleRustIds(context, ids[0], ids[1]);
                if (fromRust != expected)
                    throw new IllegalStateException("Rust ID pages did not match confirmed selection " + i + ": " + fromRust);
                int changes = visibleRustChanges(context, ids[0], ids[1], false);
                if (changes != expected)
                    throw new IllegalStateException("Rust generation window did not match confirmed selection " + i + ": " + changes);
                checkIndexedSize(context, ids[0]);
                checkListedFixture(context, ids[0]);
                checkPreCancelledOpen(context, ids[0]);
                checkListedThumbnail(context, ids[0], RED);
                checkPreCancelledThumbnail(context, ids[0]);
                if (i == 2) {
                    checkIndexedSize(context, ids[1]);
                    checkListedFixture(context, ids[1]);
                    checkListedThumbnail(context, ids[1], BLUE);
                    favoriteA.update();
                    long newerUpper = android.provider.MediaStore.getGeneration(context, volume);
                    if (rememberMediaGeneration(context, 3) != 0)
                        throw new IllegalStateException("Rust later upper bound missing");
                    long a = itemGeneration(context, ids[0]);
                    long b = itemGeneration(context, ids[1]);
                    int newer = visibleRustChanges(context, ids[0], ids[1], true);
                    if (a <= newerLower || a > newerUpper || b > newerLower || newer != 1
                            || visibleRustIds(context, ids[0], ids[1]) != 3)
                        throw new IllegalStateException("visibility and modification were not independent: "
                                + newerLower + "/" + newerUpper + " A=" + a + " B=" + b + " Rust=" + newer);
                }
            }
        } finally {
            config.flags = original;
            ui.setServiceInfo(config);
            runner.runOnMainSync(new Runnable() {
                @Override public void run() { activity.finish(); }
            });
        }
    }
}
