// Host CheckJNI fixture only. Never opens or controls a call.
package android.telecom;
import android.os.OutcomeReceiver;
import java.util.concurrent.Executor;

public final class CallControl {
    public int idReads;
    public boolean throwOnReadId;
    public android.os.ParcelUuid getCallId() {
        idReads++;
        if (throwOnReadId) throw new IllegalArgumentException("synthetic ID failure");
        return new android.os.ParcelUuid(new java.util.UUID(0x8123456789ABCDEFL, 0xFEDCBA9876543210L));
    }
    public int activeRequests;
    public int inactiveRequests;
    public int routeRequests;
    public int answerRequests;
    public int lastAnswerType;
    public int disconnectRequests;
    public int lastDisconnectCode;
    public CallEndpoint lastRoute;
    public boolean throwAfterRequest;
    public CallException activationFailure;
    public CallException routeFailure;

    public void setActive(Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        activeRequests++;
        if (throwAfterRequest) throw new IllegalStateException("synthetic submission failure");
        if (activationFailure == null) executor.execute(() -> receiver.onResult(null));
        else executor.execute(() -> receiver.onError(activationFailure));
    }

    public void setInactive(Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        inactiveRequests++;
        executor.execute(() -> receiver.onError(new CallException()));
    }
    public void requestCallEndpointChange(
            CallEndpoint endpoint, Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        routeRequests++;
        lastRoute = endpoint;
        if (routeFailure == null) executor.execute(() -> receiver.onResult(null));
        else executor.execute(() -> receiver.onError(routeFailure));
    }
    public void disconnect(
            DisconnectCause cause, Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        disconnectRequests++;
        lastDisconnectCode = cause.getCode();
        executor.execute(() -> receiver.onResult(null));
    }
    public void answer(int type, Executor executor, OutcomeReceiver<Void, CallException> receiver) {
        answerRequests++;
        lastAnswerType = type;
        executor.execute(() -> receiver.onResult(null));
    }
}
