package dev.lutinrs.bindingprobe;

import android.app.Service;
import android.content.Intent;
import android.os.IBinder;

/** Non-exported synthetic service used only for metadata resolution. */
public final class InertPrivateService extends Service {
    @Override public IBinder onBind(Intent intent) {
        return null;
    }
}
