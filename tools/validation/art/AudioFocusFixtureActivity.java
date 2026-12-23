package dev.lutinrs.runnable;

import android.app.Activity;
import android.os.Bundle;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Visible but empty, non-exported Activity only in the disposable CI APK. */
public final class AudioFocusFixtureActivity extends Activity {
    private final CountDownLatch focused = new CountDownLatch(1);

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
    }

    @Override public void onWindowFocusChanged(boolean active) {
        super.onWindowFocusChanged(active);
        if (active) focused.countDown();
    }

    boolean awaitWindowFocus() throws InterruptedException {
        return focused.await(6, TimeUnit.SECONDS);
    }
}
