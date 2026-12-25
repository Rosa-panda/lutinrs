package dev.lutinrs.runnable;

import android.app.Activity;
import android.os.Bundle;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Visible but empty, non-exported Activity only in the disposable CI APK. */
public final class AudioFocusFixtureActivity extends Activity {
    private final CountDownLatch focused = new CountDownLatch(1);
    private final CountDownLatch destroyed = new CountDownLatch(1);
    RuntimeException backDropFixtureError;
    boolean captureOwnAttachmentChooser;
    android.content.Intent capturedOwnAttachmentChooser;

    @Override public void startActivity(android.content.Intent intent) {
        if (!captureOwnAttachmentChooser) {
            super.startActivity(intent);
            return;
        }
        if (capturedOwnAttachmentChooser != null)
            throw new IllegalStateException("duplicate attachment chooser fixture launch");
        capturedOwnAttachmentChooser = intent;
    }

    @Override public void setTitle(CharSequence title) {
        if (backDropFixtureError != null && "lutinrs-back-drop-fixture".contentEquals(title)) {
            throw backDropFixtureError;
        }
        super.setTitle(title);
    }

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
    }

    @Override public void onWindowFocusChanged(boolean active) {
        super.onWindowFocusChanged(active);
        if (active) focused.countDown();
    }

    @Override protected void onDestroy() {
        super.onDestroy();
        destroyed.countDown();
    }

    private final CountDownLatch permissionCompletion = new CountDownLatch(1);
    private int permissionCompletions;
    private int permissionDecodeStatus = -1;

    private native int requestAlreadyGrantedNotification();
    private static native int decodeNotificationPermission(int code, String[] names, int[] states);

    int startNotificationPermissionFixture() {
        return requestAlreadyGrantedNotification();
    }

    @Override public void onRequestPermissionsResult(int code, String[] names, int[] states) {
        super.onRequestPermissionsResult(code, names, states);
        ++permissionCompletions;
        permissionDecodeStatus = decodeNotificationPermission(code, names, states);
        permissionCompletion.countDown();
    }

    boolean awaitNotificationPermission() throws InterruptedException {
        return permissionCompletion.await(6, TimeUnit.SECONDS);
    }

    boolean notificationPermissionMatches() {
        return permissionCompletions == 1 && permissionDecodeStatus == 0
                && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                        == android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    boolean awaitDestroyed() throws InterruptedException {
        return destroyed.await(5, TimeUnit.SECONDS);
    }

    boolean awaitWindowFocus() throws InterruptedException {
        return focused.await(6, TimeUnit.SECONDS);
    }

    boolean captureDirectoryPicker;
    android.content.Intent capturedDirectoryPicker;
    int capturedDirectoryRequestCode;

    @Override public void startActivityForResult(android.content.Intent intent, int requestCode) {
        if (captureDirectoryPicker) {
            capturedDirectoryPicker = intent;
            capturedDirectoryRequestCode = requestCode;
        } else {
            super.startActivityForResult(intent, requestCode);
        }
    }
}
