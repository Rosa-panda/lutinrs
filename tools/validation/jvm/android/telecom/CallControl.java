// Host CheckJNI fixture only. Never opens or controls a call.
package android.telecom;
import android.os.OutcomeReceiver;
import java.util.concurrent.Executor;

public final class CallControl {
    public int activeRequests;
    public int inactiveRequests;
    public boolean throwAfterRequest;

    public void setActive(Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        activeRequests++;
        if (throwAfterRequest) throw new IllegalStateException("synthetic submission failure");
        executor.execute(() -> receiver.onResult(null));
    }

    public void setInactive(Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        inactiveRequests++;
        executor.execute(() -> receiver.onError(new CallException()));
    }
}
