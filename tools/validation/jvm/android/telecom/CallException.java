// Host CheckJNI exception fixture only, not Android framework code.
package android.telecom;
public final class CallException extends RuntimeException {
    private final int code;
    public CallException() { this(null, 1); }
    public CallException(String message, int code) {
        super(message);
        this.code = code;
    }
    public int getCode() { return code; }
}
