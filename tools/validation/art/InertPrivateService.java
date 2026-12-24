package dev.lutinrs.bindingprobe;

import android.app.Service;
import android.content.Intent;
import android.os.IBinder;
import android.os.Binder;

/** Non-exported synthetic service with no application Binder operations. */
public final class InertPrivateService extends Service {
    @Override public IBinder onBind(Intent intent) {
        return new Binder();
    }
}
