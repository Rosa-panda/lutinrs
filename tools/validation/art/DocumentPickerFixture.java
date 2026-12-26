package dev.lutinrs.runnable;

import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.SystemClock;
import android.provider.DocumentsContract;
import android.view.KeyEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.accessibilityservice.AccessibilityServiceInfo;
import java.util.ArrayList;
import java.util.List;

/** Drives only an isolated CI emulator's system picker and the uniquely named fixture. */
final class DocumentPickerFixture {
    private static final String AUTH = "dev.lutinrs.document.picker.tree";
    private static final String TARGET = "fixture-target";
    private static final String SIBLING = "fixture-sibling";
    private static final String ROOT_TEXT = "LutinRS Picker Fixture";
    private static final String FOLDER_TEXT = "LutinRS Selected Folder";
    private static final String FILE_TEXT = "lutinrs-fixture.txt";

    private DocumentPickerFixture() {}

    private static boolean systemPicker(CharSequence name) {
        return "com.android.documentsui".contentEquals(name)
                || "com.google.android.documentsui".contentEquals(name);
    }

    private interface Selector { boolean test(AccessibilityNodeInfo node); }

    private static final Selector FOREGROUND = new Selector() {
        @Override public boolean test(AccessibilityNodeInfo node) { return true; }
    };

    private static Selector text(final String value) {
        return new Selector() {
            @Override public boolean test(AccessibilityNodeInfo node) {
                CharSequence name = node.getText();
                return name != null && value.equalsIgnoreCase(name.toString());
            }
        };
    }

    private static void launch(Instrumentation runner, DocumentGrantClientFixture activity, int code) {
        runner.runOnMainSync(new Runnable() {
            @Override public void run() { activity.beginPicker(code); }
        });
    }

    private static void collect(AccessibilityNodeInfo n, Selector match,
            List<AccessibilityNodeInfo> hits, int depth, int[] budget) {
        if (n == null || depth > 25 || budget[0]-- == 0 || budget[0] < 0) return;
        if (n.isVisibleToUser() && match.test(n)) hits.add(n);
        for (int i = 0; i < n.getChildCount() && budget[0] > 0; i++) {
            collect(n.getChild(i), match, hits, depth + 1, budget);
        }
    }

    private static List<AccessibilityNodeInfo> find(UiAutomation ui, Selector selector) {
        List<AccessibilityNodeInfo> hits = new ArrayList<>();
        AccessibilityNodeInfo root = ui.getRootInActiveWindow();
        if (root != null && root.getPackageName() != null && systemPicker(root.getPackageName()))
            collect(root, selector, hits, 0, new int[] {400});
        return hits;
    }

    private static void waitFor(UiAutomation ui, Selector selector, String stage)
            throws InterruptedException {
        long deadline = SystemClock.uptimeMillis() + 8000;
        do {
            if (!find(ui, selector).isEmpty()) return;
            Thread.sleep(100);
        } while (SystemClock.uptimeMillis() < deadline);
        throw new IllegalStateException("system picker did not show " + stage);
    }

    private static boolean click(UiAutomation ui, Selector selector) {
        List<AccessibilityNodeInfo> hits = find(ui, selector);
        if (hits.size() != 1) return false;
        AccessibilityNodeInfo n = hits.get(0);
        for (int level = 0; n != null && level < 4; level++, n = n.getParent()) {
            if (n.isClickable() && n.isEnabled())
                return n.performAction(AccessibilityNodeInfo.ACTION_CLICK);
        }
        return false;
    }

    private static void clickWhenAvailable(UiAutomation ui, Selector selector,
            String stage) throws InterruptedException {
        long deadline = SystemClock.uptimeMillis() + 8000;
        do {
            if (click(ui, selector)) return;
            Thread.sleep(100);
        } while (SystemClock.uptimeMillis() < deadline);
        throw new IllegalStateException("could not click " + stage);
    }

    private static void back(UiAutomation ui) {
        long now = SystemClock.uptimeMillis();
        if (!ui.injectInputEvent(new KeyEvent(now, now, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK, 0), true)
                || !ui.injectInputEvent(new KeyEvent(now, SystemClock.uptimeMillis(), KeyEvent.ACTION_UP,
                KeyEvent.KEYCODE_BACK, 0), true)) throw new IllegalStateException("back input failed");
    }

    private static void requireDenied(Context context, String directory) {
        android.content.pm.ProviderInfo provider = context.getPackageManager().resolveContentProvider(AUTH, 0);
        if (provider == null || !"dev.lutinrs.document.picker".equals(provider.packageName)) {
            throw new IllegalStateException("picker fixture provider is not visible: " + directory);
        }
        Uri tree = DocumentsContract.buildTreeDocumentUri(AUTH, directory);
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, directory);
        if (context.checkUriPermission(children, android.os.Process.myPid(), android.os.Process.myUid(),
                Intent.FLAG_GRANT_READ_URI_PERMISSION) != android.content.pm.PackageManager.PERMISSION_DENIED) {
            throw new IllegalStateException("unexpected picker read grant: " + directory);
        }
        try (Cursor cursor = context.getContentResolver().query(children,
                new String[] {"document_id"}, null, null, null)) {
            throw new IllegalStateException((cursor == null ? "no provider cursor or security denial: "
                    : "unexpected picker directory cursor: ") + directory);
        } catch (SecurityException denied) {
            // Authorization is enforced by the Android resolver/provider, not by mock results.
        }
    }

    private static void requireNoPersistedGrant(Context context) {
        for (android.content.UriPermission grant : context.getContentResolver().getPersistedUriPermissions()) {
            if (AUTH.equals(grant.getUri().getAuthority()))
                throw new IllegalStateException("a persistable offer was taken unexpectedly");
        }
    }

    static void run(Instrumentation instrumentation) throws InterruptedException {
        Context context = instrumentation.getTargetContext();
        requireNoPersistedGrant(context);
        requireDenied(context, TARGET);
        DocumentGrantClientFixture receiver = (DocumentGrantClientFixture) instrumentation.startActivitySync(
                new Intent(context, DocumentGrantClientFixture.class).putExtra("pickerTreeFixture", true)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        UiAutomation ui = instrumentation.getUiAutomation();
        if (ui == null) throw new IllegalStateException("UI automation is unavailable");
        AccessibilityServiceInfo config = ui.getServiceInfo();
        if (config == null) throw new IllegalStateException("missing accessibility configuration");
        int originalFlags = config.flags;
        config.flags |= AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
        ui.setServiceInfo(config);
        try {
            launch(instrumentation, receiver, DocumentGrantClientFixture.PICKER_CANCEL);
            waitFor(ui, FOREGROUND, "foreground before cancellation");
            // In a fresh launch the root drawer can already be open, so a first back may close it.
            back(ui);
            if (stillInPicker(ui)) back(ui);
            DocumentGrantClientFixture.awaitPicker();
            requireDenied(context, TARGET);
            requireNoPersistedGrant(context);

            launch(instrumentation, receiver, DocumentGrantClientFixture.PICKER_SELECT);
            waitFor(ui, FOREGROUND, "foreground before selection");
            openFixtureRoot(ui);
            clickWhenAvailable(ui, text(FOLDER_TEXT), "fixture folder");
            waitFor(ui, text(FILE_TEXT), "fixture file before confirmation");
            clickWhenAvailable(ui, text("Use this folder"), "Use this folder");
            waitFor(ui, new Selector() {
                @Override public boolean test(AccessibilityNodeInfo node) {
                    return node.getText() != null && node.getText().toString().contains(FOLDER_TEXT);
                }
            }, "confirmation naming fixture folder");
            clickWhenAvailable(ui, new Selector() {
                @Override public boolean test(AccessibilityNodeInfo node) {
                    return text("Allow").test(node) && "android:id/button1".equals(node.getViewIdResourceName());
                }
            }, "Allow on fixture confirmation");
            DocumentGrantClientFixture.awaitPicker();
            requireDenied(context, SIBLING);
            requireNoPersistedGrant(context);
        } finally {
            config.flags = originalFlags;
            ui.setServiceInfo(config);
            instrumentation.runOnMainSync(new Runnable() {
                @Override public void run() { receiver.finish(); }
            });
        }
    }

    private static void openFixtureRoot(UiAutomation ui) throws InterruptedException {
        Selector root = text(ROOT_TEXT);
        Selector drawer = new Selector() {
            @Override public boolean test(AccessibilityNodeInfo node) {
                CharSequence desc = node.getContentDescription();
                return desc != null && "Show roots".equalsIgnoreCase(desc.toString());
            }
        };
        boolean openedDrawer = false;
        long deadline = SystemClock.uptimeMillis() + 8000;
        do {
            if (click(ui, root)) return;
            if (!openedDrawer && click(ui, drawer)) openedDrawer = true;
            Thread.sleep(100);
        } while (SystemClock.uptimeMillis() < deadline);
        throw new IllegalStateException("picker did not expose the unique fixture root");
    }

    private static boolean stillInPicker(UiAutomation ui) {
        // Back transitions are asynchronous. Bound the wait rather than inject into a different app.
        try { ui.waitForIdle(200, 1500); } catch (java.util.concurrent.TimeoutException ignored) { }
        AccessibilityNodeInfo root = ui.getRootInActiveWindow();
        return root != null && root.getPackageName() != null && systemPicker(root.getPackageName());
    }

    static void requireReleased(Context context) {
        requireDenied(context, TARGET);
        requireDenied(context, SIBLING);
        requireNoPersistedGrant(context);
    }
}
