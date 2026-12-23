package dev.lutinrs.runnable;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Context;
import android.os.Bundle;

/** Read-only positive preflight. Never registers an account, binds a Service or places a call. */
public final class TelecomBindingProbe extends Instrumentation {
    private static native int checkProtectedBinding(Context context);

    @Override public void onCreate(Bundle extras) {
        super.onCreate(extras);
        start();
    }

    @Override public void onStart() {
        Bundle output = new Bundle();
        int result = Activity.RESULT_CANCELED;
        try {
            System.loadLibrary("lutinrs_runnable_demo");
            int status = checkProtectedBinding(getTargetContext());
            if (status == 0) {
                output.putString("lutinrs_binding", "verified own protected Telecom service resolution on ART");
                output.putString("lutinrs_private_service", "verified exact own non-exported service preflight without binding");
                output.putString("lutinrs_own_account", "verified absent prepared own Telecom account on ART");
                result = Activity.RESULT_OK;
            } else {
                output.putInt("lutinrs_binding_failure", status);
            }
        } catch (RuntimeException | LinkageError exception) {
            output.putString("lutinrs_binding_failure", exception.getClass().getSimpleName());
        }
        finish(result, output);
    }
}
