// Verification ABI fixture only, not Android framework code.
package android.telecom;

public final class CallEndpoint {
    private final int kind;

    public CallEndpoint(int kind) {
        this.kind = kind;
    }

    public int getEndpointType() {
        return kind;
    }
}
