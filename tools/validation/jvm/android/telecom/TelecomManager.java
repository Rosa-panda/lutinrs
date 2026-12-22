// Host-only call recorder. No service access, registration, call or signaling.
package android.telecom;
import android.os.OutcomeReceiver;
import java.util.concurrent.Executor;
public final class TelecomManager {
    public int submissions;
    public int ownAccountQueries;
    public java.util.List<PhoneAccountHandle> ownAccounts = java.util.List.of();
    public java.util.List<PhoneAccountHandle> getOwnSelfManagedPhoneAccounts() {
        ownAccountQueries++;
        return ownAccounts;
    }
    public CallAttributes attributes;
    public Executor executor;
    public OutcomeReceiver<CallControl, CallException> receiver;
    public CallControlCallback handshakes;
    public CallEventCallback events;
    public boolean throwAfterSubmission;
    public void addCall(CallAttributes attrs, Executor executor,
            OutcomeReceiver<CallControl, CallException> result, CallControlCallback handshakes,
            CallEventCallback events) {
        submissions++;
        attributes=attrs; this.executor=executor; receiver=result;
        this.handshakes=handshakes; this.events=events;
        if (throwAfterSubmission) throw new IllegalStateException("synthetic admission dispatch");
    }
}
