package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Context;
import android.os.Bundle;

/** Independent ACCESS_NETWORK_STATE-only instrumentation. Sends no traffic. */
public final class NetworkDeliveryProbe extends Instrumentation {
    private static native int observe(Context context, ClassLoader loader);

    @Override public void onCreate(Bundle extras) {
        super.onCreate(extras);
        start();
    }

    @Override public void onStart() {
        Bundle output = new Bundle();
        int result = Activity.RESULT_CANCELED;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            Context context = getTargetContext();
            int status = observe(context, context.getClassLoader());
            if (status == 0) {
                output.putString("lutinrs_network_delivery", "received Android default-network capabilities and unregistered on ART");
                output.putString("lutinrs_network_policy", "received Android app default-network policy on ART");
                result = Activity.RESULT_OK;
            } else {
                output.putInt("lutinrs_network_delivery_failure", status);
            }
        } catch (RuntimeException | LinkageError exception) {
            output.putString("lutinrs_network_delivery_failure", exception.getClass().getSimpleName());
        }
        finish(result, output);
    }
}
