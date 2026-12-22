package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Context;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.Network;
import android.os.Bundle;

/** Traffic-free isolated observer; optionally marks one unconnected socket. */
public final class NetworkDeliveryProbe extends Instrumentation {
    private static native int observe(Context context, ClassLoader loader);
    private static native int verifySocketBinding(Network network);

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
                if (context.checkSelfPermission(android.Manifest.permission.INTERNET)
                        == PackageManager.PERMISSION_GRANTED) {
                    ConnectivityManager manager = context.getSystemService(ConnectivityManager.class);
                    int socketStatus = verifySocketBinding(manager.getActiveNetwork());
                    if (socketStatus != 0) {
                        output.putInt("lutinrs_network_socket_failure", socketStatus);
                        finish(result, output);
                        return;
                    }
                    output.putString("lutinrs_network_socket", "bound and cleared one idle app socket through the NDK");
                }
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
