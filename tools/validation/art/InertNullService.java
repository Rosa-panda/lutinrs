package dev.lutinrs.bindingprobe;

import android.app.Service;
import android.content.Intent;
import android.os.IBinder;

/** Separate non-exported synthetic service that never supplies a Binder. */
public final class InertNullService extends Service {
    @Override public IBinder onBind(Intent intent) {
        return null;
    }
}
