// Verification ABI fixture only, not Android framework code.
package android.telecom;

public final class CallEndpoint {
    private static final java.util.concurrent.atomic.AtomicLong NEXT =
            new java.util.concurrent.atomic.AtomicLong();
    private final int kind;
    private final android.os.ParcelUuid identifier;

    public CallEndpoint(int kind) {
        this(kind, new android.os.ParcelUuid(new java.util.UUID(0, NEXT.incrementAndGet())));
    }

    public CallEndpoint(int kind, android.os.ParcelUuid identifier) {
        this.kind = kind;
        this.identifier = identifier;
    }

    public android.os.ParcelUuid getIdentifier() { return identifier; }

    public int getEndpointType() {
        return kind;
    }
}
